use std::{
    io,
    net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6, UdpSocket},
    sync::Arc,
    time::Duration,
};

use rustix::net::{
    AddressFamily, SocketFlags, SocketType, bind, socket_with, sockopt::set_ipv6_v6only,
};
use smol::{
    Async, Timer,
    channel::{Receiver, Sender, bounded},
    future::FutureExt,
};

use crate::http::Crew;

const LARGEST: usize = 8192;
const DHT_WAITING: usize = 256;
const UTP_WAITING: usize = 1024;
const LOOKS_WHETHER_STILL_NEEDED: Duration = Duration::from_secs(5);

type Arrived = (Vec<u8>, SocketAddr);

pub(crate) struct Datagrams {
    socket: Async<UdpSocket>,
    to_dht: Sender<Arrived>,
    for_dht: Receiver<Arrived>,
    to_utp: Sender<Arrived>,
    for_utp: Receiver<Arrived>,
}

impl Datagrams {
    fn start(crew: &Crew, socket: Async<UdpSocket>) -> Arc<Self> {
        let (to_dht, for_dht) = bounded(DHT_WAITING);
        let (to_utp, for_utp) = bounded(UTP_WAITING);

        let datagrams = Arc::new(Self {
            socket,
            to_dht,
            for_dht,
            to_utp,
            for_utp,
        });
        let listening = Arc::downgrade(&datagrams);

        crew.spawn(async move {
            let mut room = vec![0; LARGEST];

            while let Some(datagrams) = listening.upgrade() {
                let heard = datagrams
                    .socket
                    .recv_from(&mut room)
                    .or(async {
                        Timer::after(LOOKS_WHETHER_STILL_NEEDED).await;

                        Err(io::ErrorKind::TimedOut.into())
                    })
                    .await;

                if let Ok((length, from)) = heard {
                    datagrams.sort(&room[..length], from);
                }
            }
        })
        .detach();

        datagrams
    }

    fn sort(&self, bytes: &[u8], from: SocketAddr) {
        let speaks_dht = bytes.first() == Some(&b'd');
        let to = if speaks_dht {
            &self.to_dht
        } else {
            &self.to_utp
        };

        let _ = to.try_send((bytes.to_vec(), from));
    }

    pub(crate) const fn socket(&self) -> &Async<UdpSocket> {
        &self.socket
    }

    pub(crate) const fn for_dht(&self) -> &Receiver<Arrived> {
        &self.for_dht
    }

    pub(crate) const fn for_utp(&self) -> &Receiver<Arrived> {
        &self.for_utp
    }

    fn port(&self) -> Option<u16> {
        self.socket
            .get_ref()
            .local_addr()
            .ok()
            .map(|address| address.port())
    }
}

pub(crate) struct Ports {
    pub(crate) v4: Option<Arc<Datagrams>>,
    pub(crate) v6: Option<Arc<Datagrams>>,
}

impl Ports {
    pub(crate) fn open(crew: &Crew, port: u16, allow_v6: bool) -> Self {
        let v4 = open_v4(port).map(|socket| Datagrams::start(crew, socket));
        let v6_port = v4
            .as_ref()
            .and_then(|datagrams| datagrams.port())
            .unwrap_or(port);
        let v6 = allow_v6
            .then(|| open_v6(v6_port))
            .flatten()
            .map(|socket| Datagrams::start(crew, socket));

        Self { v4, v6 }
    }

    pub(crate) fn port(&self) -> Option<u16> {
        [&self.v4, &self.v6]
            .into_iter()
            .flatten()
            .find_map(|datagrams| datagrams.port())
    }
}

fn open_v4(port: u16) -> Option<Async<UdpSocket>> {
    Async::<UdpSocket>::bind(SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)))
        .or_else(|_| Async::<UdpSocket>::bind(SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0))))
        .ok()
}

fn open_v6(port: u16) -> Option<Async<UdpSocket>> {
    open_v6_on(port).or_else(|| (port != 0).then(|| open_v6_on(0)).flatten())
}

pub(crate) fn open_v6_on(port: u16) -> Option<Async<UdpSocket>> {
    let fd = socket_with(
        AddressFamily::INET6,
        SocketType::DGRAM,
        SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
        None,
    )
    .ok()?;

    set_ipv6_v6only(&fd, true).ok()?;
    bind(&fd, &SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, port, 0, 0)).ok()?;

    Async::new(UdpSocket::from(fd)).ok()
}
