use vde_connections::{
    bluetooth::{self, Teeth},
    network::{self, Air},
    sound,
};
use vde_status::{Around, Link, Mixer, Network, Sound};
use vde_toolkit::{Awaited, Element, Post};

use crate::Message;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Connection {
    Sound,
    Network,
    Bluetooth,
}

#[derive(Clone, Debug)]
pub enum Heard {
    Sound(Option<Sound>),
    Network(Option<Network>),
}

#[derive(Default)]
pub struct Connections {
    open: Option<Connection>,
    air: Air,
    teeth: Option<Teeth>,
    mixer: Option<Mixer>,
    sound: Option<Sound>,
    network: Option<Network>,
    is_network_heard: bool,
}

impl From<network::Asked> for Message {
    fn from(asked: network::Asked) -> Self {
        Self::Network(asked)
    }
}

impl From<bluetooth::Asked> for Message {
    fn from(asked: bluetooth::Asked) -> Self {
        Self::Bluetooth(asked)
    }
}

impl From<sound::Asked> for Message {
    fn from(asked: sound::Asked) -> Self {
        Self::Sound(asked)
    }
}

impl Connections {
    pub fn turn_to(&mut self, connection: Option<Connection>, post: &Post<Message>) {
        match self.open.take() {
            Some(Connection::Network) => self.air.end(),

            Some(Connection::Bluetooth) => {
                if let Some(teeth) = &mut self.teeth {
                    teeth.turned(false);
                }
            }

            Some(Connection::Sound) | None => {}
        }

        self.open = connection;

        match connection {
            Some(Connection::Sound) => {
                let post = post.clone();

                self.mixer.get_or_insert_with(|| {
                    Mixer::watched(move |sound| post.send(Message::Heard(Heard::Sound(sound))))
                });
            }

            Some(Connection::Network) => {
                self.air.begin(post);

                if !std::mem::replace(&mut self.is_network_heard, true) {
                    let post = post.clone();

                    Network::watched(move |network| {
                        post.send(Message::Heard(Heard::Network(network)))
                    });
                }
            }

            Some(Connection::Bluetooth) => {
                let teeth = self.teeth.get_or_insert_with(|| {
                    let mut teeth = Teeth::default();

                    teeth.watch(post);
                    teeth
                });

                teeth.turned(true);
            }

            None => {}
        }
    }

    pub const fn around(&self) -> Option<&Around> {
        self.air.around()
    }

    pub fn tunnel(&self, name: &str) -> Awaited {
        self.air.tunnel(name)
    }

    pub fn tunnel_failed(&self) -> Option<&str> {
        self.air.tunnel_failed()
    }

    pub fn is_joined(&self) -> bool {
        self.network
            .as_ref()
            .is_some_and(|network| matches!(network.link, Link::Wired | Link::Wireless { .. }))
    }

    pub fn could_join_a_network(&self) -> bool {
        let has_an_antenna = self
            .air
            .around()
            .is_some_and(|around| around.has_an_antenna);

        has_an_antenna && self.network.is_some() && !self.is_joined()
    }

    pub fn hear(&mut self, heard: Heard) {
        match heard {
            Heard::Sound(sound) => self.sound = sound,

            Heard::Network(network) => {
                self.air
                    .hear_of_the_wifi(network.as_ref().and_then(|network| network.radios.wifi));
                self.network = network;
            }
        }
    }

    pub fn of_the_network(&mut self, asked: network::Asked, post: &Post<Message>) {
        self.air.take(asked, post);
    }

    pub fn of_bluetooth(&mut self, asked: bluetooth::Asked) {
        if let Some(teeth) = &mut self.teeth {
            teeth.take(asked);
        }
    }

    pub fn of_sound(&self, asked: sound::Asked) {
        if let Some(mixer) = &self.mixer {
            asked.of(mixer);
        }
    }

    pub fn view(&self, connection: Connection) -> Option<Element<Message>> {
        Some(match connection {
            Connection::Sound => {
                let of_the_cards = self
                    .sound
                    .as_ref()
                    .map_or_else(Vec::new, |sound| sound::cards(&sound.cards));
                let whole = [sound::view(self.sound.as_ref(), |_| None)];

                Element::column(whole.into_iter().chain(of_the_cards).collect())
            }

            Connection::Network => self.air.view(self.network.as_ref()),
            Connection::Bluetooth => self.teeth.as_ref()?.view(),
        })
    }
}
