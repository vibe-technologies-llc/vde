use std::{
    io,
    net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs},
    time::{Duration, Instant},
};

use rustls::pki_types::ServerName;
use smol::{Async, Timer, future::FutureExt};

use super::{
    auth::basic,
    client::{Client, within},
    first::{HeadTrouble, read_head, reason_of},
    line::Line,
    proxy::{Proxy, Speaks},
};
use crate::{Address, Garbled, Reason, SignIn};

const HEAD_START: Duration = Duration::from_millis(250);
const PATIENCE: Duration = Duration::from_secs(15);
const NAMES_KEPT: Duration = Duration::from_secs(60);

impl Client {
    pub(super) async fn open(&self, address: &Address) -> Result<Line, Reason> {
        let proxy = self.proxies.for_address(address)?;
        let host = proxy
            .as_ref()
            .map_or(address.bare_host(), |proxy| proxy.host.as_str());

        within(PATIENCE, host, self.open_slowly(address, proxy.as_ref())).await
    }

    async fn open_slowly(&self, address: &Address, proxy: Option<&Proxy>) -> Result<Line, Reason> {
        let socket = match proxy {
            None => self.dial(address.bare_host(), address.port()).await?,

            Some(proxy) => {
                let socket = self.dial(&proxy.host, proxy.port).await?;

                match proxy.speaks {
                    Speaks::Http if address.is_secure() => {
                        through_http(socket, proxy, address).await?
                    }

                    Speaks::Http => socket,
                    Speaks::Socks5 => through_socks(socket, proxy, address).await?,
                }
            }
        };

        if !address.is_secure() {
            return Ok(Line::Plain(socket));
        }

        let host = address.bare_host();
        let config = self.truster.config(host)?;
        let name = ServerName::try_from(host.to_owned()).map_err(|_| Reason::HostNotFound {
            host: host.to_owned(),
        })?;

        Line::encrypted(socket, config, name)
            .await
            .map_err(|trouble| reason_of(host, &trouble))
    }

    pub(super) async fn dial(&self, host: &str, port: u16) -> Result<Async<TcpStream>, Reason> {
        let addresses = self.resolve(host, port).await?;
        let (told, heard) = smol::channel::unbounded();
        let mut attempts = Vec::new();
        let mut left = addresses.len();
        let mut ahead = addresses.into_iter();

        let last = loop {
            if let Some(address) = ahead.next() {
                let told = told.clone();

                attempts.push(self.crew.spawn(async move {
                    let _ = told.send(Async::<TcpStream>::connect(address).await).await;
                }));
            }

            let pause = async {
                if ahead.len() == 0 {
                    std::future::pending::<()>().await;
                }

                Timer::after(HEAD_START).await;

                None
            };

            match heard
                .recv()
                .or(async { pause.await.ok_or(smol::channel::RecvError) })
                .await
            {
                Ok(Ok(socket)) => {
                    let _ = socket.get_ref().set_nodelay(true);

                    return Ok(socket);
                }

                Ok(Err(trouble)) => {
                    left -= 1;

                    if left == 0 {
                        break trouble.kind();
                    }
                }

                Err(_) => {}
            }
        };

        let host = host.to_owned();

        Err(if last == io::ErrorKind::ConnectionRefused {
            Reason::ConnectionRefused { host }
        } else {
            Reason::HostUnreachable { host }
        })
    }

    pub(crate) async fn resolve(&self, host: &str, port: u16) -> Result<Vec<SocketAddr>, Reason> {
        if let Ok(address) = host.parse::<IpAddr>() {
            return Ok(vec![SocketAddr::new(address, port)]);
        }

        let key = (host.to_owned(), port);

        if let Some((addresses, since)) = self.names.lock().get(&key)
            && since.elapsed() < NAMES_KEPT
        {
            return Ok(addresses.clone());
        }

        let asked = key.clone();
        let found: Vec<SocketAddr> =
            smol::unblock(move || (asked.0.as_str(), asked.1).to_socket_addrs())
                .await
                .map(Iterator::collect)
                .unwrap_or_default();

        if found.is_empty() {
            return Err(Reason::HostNotFound {
                host: host.to_owned(),
            });
        }

        let addresses = taking_turns(found);
        let mut names = self.names.lock();

        names.retain(|_, (_, since)| since.elapsed() < NAMES_KEPT);
        names.insert(key, (addresses.clone(), Instant::now()));

        Ok(addresses)
    }
}

fn taking_turns(found: Vec<SocketAddr>) -> Vec<SocketAddr> {
    let first_is_new = found.first().is_some_and(SocketAddr::is_ipv6);
    let (leading, following): (Vec<_>, Vec<_>) = found
        .into_iter()
        .partition(|address| address.is_ipv6() == first_is_new);
    let mut following = following.into_iter();
    let mut ordered = Vec::new();

    for address in leading {
        ordered.push(address);
        ordered.extend(following.next());
    }

    ordered.extend(following);
    ordered
}

async fn through_http(
    socket: Async<TcpStream>,
    proxy: &Proxy,
    address: &Address,
) -> Result<Async<TcpStream>, Reason> {
    let target = format!("{}:{}", address.host(), address.port());
    let mut request = format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n");

    if let Some(SignIn::Password { user, password }) = &proxy.sign_in {
        request.push_str(&format!(
            "Proxy-Authorization: {}\r\n",
            basic(user, password.reveal())
        ));
    }

    request.push_str("\r\n");

    let mut line = Line::Plain(socket);

    line.write_all(request.as_bytes())
        .await
        .map_err(|trouble| reason_of(&proxy.host, &trouble))?;

    let mut carry = Vec::new();

    let (head, end) = read_head(&mut line, &mut carry)
        .await
        .map_err(|trouble| match trouble {
            HeadTrouble::Line(trouble) => reason_of(&proxy.host, &trouble),
            HeadTrouble::Garbled(what) => garbled(proxy, what),
        })?;

    if !(200..300).contains(&head.status) {
        return Err(Reason::ProxyRefused {
            proxy: proxy.name(),
            status: head.status,
        });
    }

    match line {
        Line::Plain(socket) if end == carry.len() => Ok(socket),
        _ => Err(garbled(proxy, Garbled::Head)),
    }
}

async fn through_socks(
    socket: Async<TcpStream>,
    proxy: &Proxy,
    address: &Address,
) -> Result<Async<TcpStream>, Reason> {
    let mut line = Line::Plain(socket);
    let lost = |trouble: io::Error| reason_of(&proxy.host, &trouble);
    let refused = |status: u8| Reason::ProxyRefused {
        proxy: proxy.name(),
        status: u16::from(status),
    };
    let known = match &proxy.sign_in {
        Some(SignIn::Password { user, password }) => Some((user, password)),
        _ => None,
    };

    line.write_all(if known.is_some() {
        &[5, 2, 0, 2]
    } else {
        &[5, 1, 0]
    })
    .await
    .map_err(lost)?;

    let mut answer = [0; 2];

    exactly(&mut line, &mut answer).await.map_err(lost)?;

    match (answer, known) {
        ([5, 0], _) => {}

        ([5, 2], Some((user, password))) => {
            let mut message = vec![1];

            for text in [user.as_str(), password.reveal()] {
                message.push(u8::try_from(text.len()).map_err(|_| refused(u8::MAX))?);
                message.extend_from_slice(text.as_bytes());
            }

            line.write_all(&message).await.map_err(lost)?;
            exactly(&mut line, &mut answer).await.map_err(lost)?;

            if answer[1] != 0 {
                return Err(refused(answer[1]));
            }
        }

        _ => return Err(refused(answer[1])),
    }

    let host = address.bare_host();
    let mut message = vec![5, 1, 0];

    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(address)) => {
            message.push(1);
            message.extend_from_slice(&address.octets());
        }

        Ok(IpAddr::V6(address)) => {
            message.push(4);
            message.extend_from_slice(&address.octets());
        }

        Err(_) => {
            message.push(3);
            message.push(host.len() as u8);
            message.extend_from_slice(host.as_bytes());
        }
    }

    message.extend_from_slice(&address.port().to_be_bytes());
    line.write_all(&message).await.map_err(lost)?;

    let mut answer = [0; 5];

    exactly(&mut line, &mut answer).await.map_err(lost)?;

    if answer[1] != 0 {
        return Err(refused(answer[1]));
    }

    let rest = match answer[3] {
        1 => 3 + 2,
        4 => 15 + 2,
        3 => usize::from(answer[4]) + 2,
        _ => return Err(garbled(proxy, Garbled::Head)),
    };

    exactly(&mut line, &mut vec![0; rest]).await.map_err(lost)?;

    match line {
        Line::Plain(socket) => Ok(socket),
        Line::Encrypted(_) => Err(garbled(proxy, Garbled::Encryption)),
    }
}

async fn exactly(line: &mut Line, mut room: &mut [u8]) -> io::Result<()> {
    while !room.is_empty() {
        let read = line.read(room).await?;

        if read == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }

        room = &mut room[read..];
    }

    Ok(())
}

fn garbled(proxy: &Proxy, what: Garbled) -> Reason {
    Reason::Garbled {
        host: proxy.host.clone(),
        what,
    }
}
