use std::net::{IpAddr, SocketAddr};

use crate::{
    coding::{Few, Text, picked, said},
    powers::Powers,
};

picked! {
    pub enum Kind {
        1 Phone,
        2 Tablet,
        3 Computer,
        4 Laptop,
    } else Unknown
}

said! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Who {
        1 name: Text<64>,
        2 kind: Kind,
        3 system: Text<64>,
        4 version: Text<32>,
        5 can: Powers,
        6 allows: Powers,
        7 places: Few<Place, 16>,
    }
}

said! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct Place {
        1 address: IpAddr,
        2 port: u16,
    }
}

impl From<Place> for SocketAddr {
    fn from(Place { address, port }: Place) -> Self {
        Self::new(address, port)
    }
}

impl From<SocketAddr> for Place {
    fn from(place: SocketAddr) -> Self {
        Self {
            address: place.ip(),
            port: place.port(),
        }
    }
}
