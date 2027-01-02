use std::{
    io,
    net::{Shutdown, SocketAddr, TcpStream},
    time::Duration,
};

use parking_lot::Mutex;
use rustix::net::sockopt::{
    set_socket_keepalive, set_socket_send_buffer_size, set_tcp_keepcnt, set_tcp_keepidle,
    set_tcp_keepintvl, set_tcp_nodelay,
};
use smol::{
    Async, Timer,
    future::or,
    io::{AsyncReadExt as _, AsyncWriteExt as _},
};
use thiserror::Error;

use crate::{
    sealed::{Broken, LENGTH, LONGEST_RECORD, Sealed, first_record},
    shake::{LONGEST_MESSAGE, Mishap},
};

const ROOM: usize = 4 * (LENGTH + LONGEST_RECORD);

#[derive(Debug, Error)]
pub(crate) enum Gone {
    #[error("the connection broke")]
    Broke(#[from] io::Error),
    #[error("the other side hung up")]
    HungUp,
    #[error("the other side is silent")]
    Silent,
    #[error("a record was not theirs: {0}")]
    NotTheirs(#[from] Broken),
    #[error(transparent)]
    Mishap(#[from] Mishap),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Carries {
    Words,
    Files,
    Browse,
}

pub(crate) struct Stream {
    tcp: Async<TcpStream>,
    read: Read,
}

struct Read {
    bytes: Vec<u8>,
    begins: usize,
    ends: usize,
}

pub(crate) struct Reading<'a> {
    tcp: &'a Async<TcpStream>,
    read: &'a mut Read,
}

#[derive(Clone, Copy)]
pub(crate) struct Writing<'a> {
    tcp: &'a Async<TcpStream>,
}

pub(crate) struct Line {
    pub(crate) stream: Stream,
    pub(crate) sealed: Mutex<Sealed>,
    pub(crate) first: Option<Vec<u8>>,
}

impl Read {
    fn whole_record(&self) -> Option<&[u8]> {
        first_record(&self.bytes[self.begins..self.ends]).map(|(record, _)| record)
    }

    fn skip_record(&mut self) {
        if let Some((_, length)) = first_record(&self.bytes[self.begins..self.ends]) {
            self.begins += length;
        }
    }

    async fn fill(&mut self, mut tcp: &Async<TcpStream>) -> Result<(), Gone> {
        if self.begins == self.ends {
            self.begins = 0;
            self.ends = 0;
        } else if self.bytes.len() - self.ends < self.bytes.len() / 2 {
            self.bytes.copy_within(self.begins..self.ends, 0);
            self.ends -= self.begins;
            self.begins = 0;
        }

        if self.ends == self.bytes.len() {
            return Err(Broken::TooLong.into());
        }

        match tcp.read(&mut self.bytes[self.ends..]).await? {
            0 => Err(Gone::HungUp),

            length => {
                self.ends += length;
                Ok(())
            }
        }
    }
}

impl Reading<'_> {
    pub(crate) fn whole_record(&self) -> Option<&[u8]> {
        self.read.whole_record()
    }

    pub(crate) fn skip_record(&mut self) {
        self.read.skip_record();
    }

    pub(crate) async fn fill(&mut self) -> Result<(), Gone> {
        self.read.fill(self.tcp).await
    }
}

impl Writing<'_> {
    pub(crate) async fn write(self, bytes: &[u8]) -> Result<(), Gone> {
        let mut tcp = self.tcp;

        tcp.write_all(bytes).await?;
        Ok(())
    }
}

impl Stream {
    pub(crate) fn new(tcp: Async<TcpStream>) -> Self {
        let _ = set_tcp_nodelay(&tcp, true);

        Self {
            tcp,
            read: Read {
                bytes: vec![0; LENGTH + LONGEST_MESSAGE],
                begins: 0,
                ends: 0,
            },
        }
    }

    pub(crate) const fn halves(&mut self) -> (Reading<'_>, Writing<'_>) {
        (
            Reading {
                tcp: &self.tcp,
                read: &mut self.read,
            },
            Writing { tcp: &self.tcp },
        )
    }

    pub(crate) async fn message(&mut self) -> Result<Vec<u8>, Gone> {
        loop {
            if let Some(message) = self.read.whole_record() {
                let message = message.to_vec();

                self.read.skip_record();
                return Ok(message);
            }

            self.read.fill(&self.tcp).await?;
        }
    }

    pub(crate) async fn exactly<const COUNT: usize>(&mut self) -> Result<[u8; COUNT], Gone> {
        loop {
            let Read {
                bytes,
                begins,
                ends,
            } = &mut self.read;

            if let Some(found) = bytes[*begins..*ends].first_chunk::<COUNT>() {
                let found = *found;

                *begins += COUNT;
                return Ok(found);
            }

            self.read.fill(&self.tcp).await?;
        }
    }

    pub(crate) async fn write(&self, bytes: &[u8]) -> Result<(), Gone> {
        Writing { tcp: &self.tcp }.write(bytes).await
    }

    fn carries(&mut self, carries: Carries) {
        self.read.bytes.resize(ROOM, 0);
        tuned(&self.tcp, carries);
    }
}

impl Line {
    pub(crate) fn new(mut stream: Stream, sealed: Sealed, carries: Carries) -> Self {
        stream.carries(carries);

        Self {
            stream,
            sealed: Mutex::new(sealed),
            first: None,
        }
    }

    pub(crate) async fn first_frame(&mut self) -> Result<(), Gone> {
        let mut plain = Box::new([0; LONGEST_RECORD]);
        let record = self.stream.message().await?;

        let frame = self.sealed.lock().open(&record, &mut plain)?.to_vec();

        self.first = Some(frame);
        Ok(())
    }

    pub(crate) async fn hangs_up(&mut self, patience: Duration) {
        let _ = self.stream.tcp.get_ref().shutdown(Shutdown::Write);

        let _ = within(patience, async {
            loop {
                self.stream.read.begins = self.stream.read.ends;
                self.stream.read.fill(&self.stream.tcp).await?;
            }

            #[expect(unreachable_code, reason = "it ends with the line")]
            Ok(())
        })
        .await;
    }
}

pub(crate) async fn within<T>(
    time: Duration,
    work: impl Future<Output = Result<T, Gone>>,
) -> Result<T, Gone> {
    or(work, async {
        Timer::after(time).await;
        Err(Gone::Silent)
    })
    .await
}

pub(crate) fn plain(address: SocketAddr) -> SocketAddr {
    SocketAddr::new(address.ip().to_canonical(), address.port())
}

fn tuned(tcp: &Async<TcpStream>, carries: Carries) {
    const LITTLE: usize = 64 << 10;
    const PROBED_AFTER: Duration = Duration::from_secs(15);
    const PROBED_EVERY: Duration = Duration::from_secs(5);
    const PROBES: u32 = 4;

    system::set_user_timeout(tcp, carries == Carries::Browse);

    if matches!(carries, Carries::Files | Carries::Browse) {
        let _ = set_socket_keepalive(tcp, true);
        let _ = set_tcp_keepidle(tcp, PROBED_AFTER);
        let _ = set_tcp_keepintvl(tcp, PROBED_EVERY);
        let _ = set_tcp_keepcnt(tcp, PROBES);
    } else {
        let _ = set_socket_send_buffer_size(tcp, LITTLE);

        system::set_urgent(tcp);
    }
}

#[cfg(unix)]
mod system {
    use std::{
        io,
        net::{IpAddr, Ipv4Addr, Ipv6Addr, TcpListener, TcpStream},
    };

    use rustix::net::sockopt::{set_ip_tos, set_ipv6_tclass};
    use smol::Async;

    pub(crate) fn bind_listeners(port: u16) -> io::Result<(u16, Vec<Async<TcpListener>>)> {
        let first = match TcpListener::bind((Ipv6Addr::UNSPECIFIED, port)) {
            Err(error) if error.kind() != io::ErrorKind::AddrInUse => {
                TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))?
            }

            bound => bound?,
        };
        let port = first.local_addr()?.port();
        let other = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).ok();

        let listeners = [first]
            .into_iter()
            .chain(other)
            .map(Async::new)
            .collect::<io::Result<_>>()?;

        Ok((port, listeners))
    }

    pub(super) fn set_user_timeout(tcp: &Async<TcpStream>, is_browse: bool) {
        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            let unconfirmed_ms: u32 = if is_browse { 6_000 } else { 15_000 };

            let _ = rustix::net::sockopt::set_tcp_user_timeout(tcp, unconfirmed_ms);
        }

        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        let _ = (tcp, is_browse);
    }

    pub(super) fn set_urgent(tcp: &Async<TcpStream>) {
        const QUICKLY: u8 = 34 << 2;

        match tcp.get_ref().local_addr().map(|address| address.ip()) {
            Ok(IpAddr::V4(_)) => {
                let _ = set_ip_tos(tcp, QUICKLY);
            }

            Ok(IpAddr::V6(_)) => {
                let _ = set_ipv6_tclass(tcp, QUICKLY.into());
                let _ = set_ip_tos(tcp, QUICKLY);
            }

            Err(_) => {}
        }
    }
}

#[cfg(windows)]
mod system {
    use std::{
        io,
        net::{Ipv4Addr, Ipv6Addr, TcpListener, TcpStream},
    };

    use smol::Async;

    pub(crate) fn bind_listeners(port: u16) -> io::Result<(u16, Vec<Async<TcpListener>>)> {
        let first = match TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)) {
            Err(error) if error.kind() != io::ErrorKind::AddrInUse => {
                TcpListener::bind((Ipv6Addr::UNSPECIFIED, port))?
            }

            bound => bound?,
        };
        let port = first.local_addr()?.port();
        let other = TcpListener::bind((Ipv6Addr::UNSPECIFIED, port)).ok();

        let listeners = [first]
            .into_iter()
            .chain(other)
            .map(Async::new)
            .collect::<io::Result<_>>()?;

        Ok((port, listeners))
    }

    pub(super) const fn set_user_timeout(_: &Async<TcpStream>, _: bool) {}

    pub(super) const fn set_urgent(_: &Async<TcpStream>) {}
}

pub(crate) use self::system::bind_listeners;
