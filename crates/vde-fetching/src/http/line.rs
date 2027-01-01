use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream},
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, ready},
};

use rustls::{ClientConfig, ClientConnection, pki_types::ServerName};
use smol::{
    Async,
    io::{AsyncRead, AsyncWrite},
};

pub(crate) enum Line {
    Plain(Async<TcpStream>),
    Encrypted(Box<Encrypted>),
}

pub(crate) struct Encrypted {
    socket: Async<TcpStream>,
    tls: ClientConnection,
}

struct Polled<'a, 'b> {
    socket: &'a mut Async<TcpStream>,
    context: &'a mut Context<'b>,
}

impl Line {
    pub(crate) async fn encrypted(
        socket: Async<TcpStream>,
        config: Arc<ClientConfig>,
        name: ServerName<'static>,
    ) -> io::Result<Self> {
        let tls = ClientConnection::new(config, name).map_err(io::Error::other)?;
        let mut line = Box::new(Encrypted { socket, tls });

        std::future::poll_fn(|context| line.poll_greeting(context)).await?;

        Ok(Self::Encrypted(line))
    }

    pub(crate) fn speaks_second_version(&self) -> bool {
        match self {
            Self::Plain(_) => false,
            Self::Encrypted(line) => line.tls.alpn_protocol() == Some(b"h2"),
        }
    }

    pub(crate) const fn is_encrypted(&self) -> bool {
        matches!(self, Self::Encrypted(_))
    }

    pub(crate) fn peer(&self) -> Option<SocketAddr> {
        self.socket().get_ref().peer_addr().ok()
    }

    pub(crate) fn is_still_good(&self) -> bool {
        match self.socket().get_ref().peek(&mut [0]) {
            Ok(0) => false,
            Ok(_) => self.is_encrypted(),
            Err(trouble) => trouble.kind() == io::ErrorKind::WouldBlock,
        }
    }

    pub(crate) async fn read(&mut self, room: &mut [u8]) -> io::Result<usize> {
        std::future::poll_fn(|context| self.poll_read(context, room)).await
    }

    pub(crate) async fn write_all(&mut self, mut bytes: &[u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            let written = std::future::poll_fn(|context| self.poll_write(context, bytes)).await?;

            if written == 0 {
                return Err(io::ErrorKind::WriteZero.into());
            }

            bytes = &bytes[written..];
        }

        std::future::poll_fn(|context| self.poll_flush(context)).await
    }

    const fn socket(&self) -> &Async<TcpStream> {
        match self {
            Self::Plain(socket) => socket,
            Self::Encrypted(line) => &line.socket,
        }
    }

    fn poll_read(&mut self, context: &mut Context<'_>, room: &mut [u8]) -> Poll<io::Result<usize>> {
        match self {
            Self::Plain(socket) => Pin::new(socket).poll_read(context, room),
            Self::Encrypted(line) => line.poll_read(context, room),
        }
    }

    fn poll_write(&mut self, context: &mut Context<'_>, bytes: &[u8]) -> Poll<io::Result<usize>> {
        match self {
            Self::Plain(socket) => Pin::new(socket).poll_write(context, bytes),

            Self::Encrypted(line) => {
                let written = line.tls.writer().write(bytes)?;

                match line.poll_send(context) {
                    Poll::Ready(Err(trouble)) => Poll::Ready(Err(trouble)),
                    Poll::Pending if written == 0 => Poll::Pending,
                    _ => Poll::Ready(Ok(written)),
                }
            }
        }
    }

    fn poll_flush(&mut self, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self {
            Self::Plain(socket) => Pin::new(socket).poll_flush(context),
            Self::Encrypted(line) => line.poll_send(context),
        }
    }
}

impl Encrypted {
    fn poll_greeting(&mut self, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        loop {
            ready!(self.poll_send(context))?;

            if !self.tls.is_handshaking() {
                return Poll::Ready(Ok(()));
            }

            if ready!(self.poll_receive(context))? == 0 {
                return Poll::Ready(Err(io::ErrorKind::UnexpectedEof.into()));
            }
        }
    }

    fn poll_send(&mut self, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        while self.tls.wants_write() {
            let sent = self.tls.write_tls(&mut Polled {
                socket: &mut self.socket,
                context,
            });

            match sent {
                Ok(0) => return Poll::Ready(Err(io::ErrorKind::WriteZero.into())),
                Ok(_) => {}

                Err(trouble) if trouble.kind() == io::ErrorKind::WouldBlock => {
                    return Poll::Pending;
                }

                Err(trouble) => return Poll::Ready(Err(trouble)),
            }
        }

        Poll::Ready(Ok(()))
    }

    fn poll_receive(&mut self, context: &mut Context<'_>) -> Poll<io::Result<usize>> {
        let received = match self.tls.read_tls(&mut Polled {
            socket: &mut self.socket,
            context,
        }) {
            Ok(received) => received,
            Err(trouble) if trouble.kind() == io::ErrorKind::WouldBlock => return Poll::Pending,
            Err(trouble) => return Poll::Ready(Err(trouble)),
        };

        if let Err(trouble) = self.tls.process_new_packets() {
            let _ = self.poll_send(context);

            return Poll::Ready(Err(io::Error::new(io::ErrorKind::InvalidData, trouble)));
        }

        Poll::Ready(Ok(received))
    }

    fn poll_read(&mut self, context: &mut Context<'_>, room: &mut [u8]) -> Poll<io::Result<usize>> {
        let mut filled = 0;

        loop {
            match self.tls.reader().read(&mut room[filled..]) {
                Ok(0) => return Poll::Ready(Ok(filled)),

                Ok(more) => {
                    filled += more;

                    if filled == room.len() {
                        return Poll::Ready(Ok(filled));
                    }
                }

                Err(trouble) if trouble.kind() == io::ErrorKind::WouldBlock => {
                    if self.tls.wants_write()
                        && let Poll::Ready(Err(trouble)) = self.poll_send(context)
                    {
                        return Poll::Ready(Err(trouble));
                    }

                    match self.poll_receive(context) {
                        Poll::Pending if filled > 0 => return Poll::Ready(Ok(filled)),
                        Poll::Pending => return Poll::Pending,
                        Poll::Ready(Err(_)) if filled > 0 => return Poll::Ready(Ok(filled)),
                        Poll::Ready(Err(trouble)) => return Poll::Ready(Err(trouble)),
                        Poll::Ready(Ok(_)) => {}
                    }
                }

                Err(_) if filled > 0 => return Poll::Ready(Ok(filled)),
                Err(trouble) => return Poll::Ready(Err(trouble)),
            }
        }
    }
}

impl Read for Polled<'_, '_> {
    fn read(&mut self, room: &mut [u8]) -> io::Result<usize> {
        match Pin::new(&mut *self.socket).poll_read(self.context, room) {
            Poll::Ready(result) => result,
            Poll::Pending => Err(io::ErrorKind::WouldBlock.into()),
        }
    }
}

impl Write for Polled<'_, '_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        match Pin::new(&mut *self.socket).poll_write(self.context, bytes) {
            Poll::Ready(result) => result,
            Poll::Pending => Err(io::ErrorKind::WouldBlock.into()),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl tokio::io::AsyncRead for Line {
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        room: &mut tokio::io::ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let read = ready!(Self::poll_read(
            self.get_mut(),
            context,
            room.initialize_unfilled()
        ))?;

        room.advance(read);

        Poll::Ready(Ok(()))
    }
}

impl tokio::io::AsyncWrite for Line {
    fn poll_write(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        Self::poll_write(self.get_mut(), context, bytes)
    }

    fn poll_flush(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Self::poll_flush(self.get_mut(), context)
    }

    fn poll_shutdown(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        let line = self.get_mut();

        if let Self::Encrypted(encrypted) = line {
            encrypted.tls.send_close_notify();
        }

        Self::poll_flush(line, context)
    }
}
