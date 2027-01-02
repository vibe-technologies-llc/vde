use vde_connections::{
    bluetooth::{self, Teeth},
    network::{self, Air},
    sound,
};
use vde_status::{Around, Bluetooth, Link, Mixer, Network, Of, Peer, Sound, Told};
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
    is_sound_known: bool,
    network: Option<Network>,
    is_network_known: bool,
    is_network_heard: bool,
    wanted_at: Option<String>,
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
    #[cfg(test)]
    pub fn see_the_headphones(&mut self, bluetooth: Bluetooth, wanted: Option<&Peer>) {
        let mut teeth = Teeth::default();

        teeth.take(bluetooth::Asked::Heard(Told::State(Some(bluetooth))));
        self.teeth = Some(teeth);
        self.wanted_at = wanted.and_then(Peer::address);
    }

    #[cfg(test)]
    pub fn wish(&mut self, wifi: bool, tunnel: &str) {
        self.air = Air::wishing(wifi, tunnel);
    }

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
        self.wanted_at = None;

        match connection {
            Some(Connection::Sound) => self.look_at_the_sound(post),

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
                self.watch_the_teeth(post).turned(true);
            }

            None => {}
        }
    }

    pub fn look_at_the_sound(&mut self, post: &Post<Message>) {
        self.mixer.get_or_insert_with(|| {
            let post = post.clone();

            Mixer::watched(move |sound| post.send(Message::Heard(Heard::Sound(sound))))
        });
        self.watch_the_teeth(post);
    }

    fn watch_the_teeth(&mut self, post: &Post<Message>) -> &mut Teeth {
        self.teeth.get_or_insert_with(|| {
            let mut teeth = Teeth::default();

            teeth.watch(post);
            teeth
        })
    }

    pub const fn air(&self) -> &Air {
        &self.air
    }

    pub const fn sound(&self) -> Option<&Sound> {
        self.sound.as_ref()
    }

    pub const fn is_sound_known(&self) -> bool {
        self.is_sound_known
    }

    pub const fn can_measure(&self) -> bool {
        self.mixer.is_some()
    }

    pub fn bluetooth(&self) -> Option<&Bluetooth> {
        self.teeth.as_ref().and_then(Teeth::state)
    }

    pub fn fault_of(&self, peer: &Peer) -> Option<String> {
        self.teeth.as_ref()?.fault_of(peer)
    }

    pub fn is_connecting(&self, peer: &Peer) -> bool {
        let is_joining = self.teeth.as_ref().and_then(Teeth::joining) == Some(peer.name.as_str());

        is_joining || (self.wanted_at.is_some() && self.wanted_at == peer.address())
    }

    pub const fn has_no_network_service(&self) -> bool {
        self.is_network_known && self.network.is_none()
    }

    pub fn connect_the_headphones(&mut self, peer: Peer) {
        self.wanted_at = peer.address();

        if peer.is_joined {
            self.give_the_headphones_their_sound(&peer);
        } else if let Some(teeth) = &mut self.teeth {
            teeth.take(bluetooth::Asked::Join(Box::new(peer)));
        }
    }

    fn give_the_headphones_their_sound(&self, peer: &Peer) {
        let written = peer.address().map(|address| address.replace(':', "_"));
        let (Some(written), Some(sound), Some(mixer)) = (written, &self.sound, &self.mixer) else {
            return;
        };

        let card = sound.cards.iter().find(|card| card.id.contains(&written));
        let way = card.and_then(|card| card.ways.iter().find(|way| way.id.starts_with("a2dp")));

        if let (Some(card), Some(way)) = (card, way) {
            mixer.set_the_card(card.index, way.id.clone());
        }
    }

    fn choose_what_was_waited_for(&mut self) {
        let Some(sound) = self.sound.as_ref().filter(|_| self.wanted_at.is_some()) else {
            return;
        };
        let came = sound
            .outputs
            .iter()
            .find(|output| output.wireless_at == self.wanted_at);

        if let Some(output) = came {
            if let Some(mixer) = self.mixer.as_ref().filter(|_| !output.is_chosen) {
                mixer.choose(Of::Output(output.index));
            }

            self.wanted_at = None;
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

    pub fn name_of_the_network(&self) -> Option<&str> {
        self.network
            .as_ref()
            .filter(|_| self.is_joined())
            .map(|network| network.name.as_str())
    }

    pub const fn knows_the_network(&self) -> bool {
        self.network.is_some()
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
            Heard::Sound(sound) => {
                self.sound = sound;
                self.is_sound_known = true;
                self.choose_what_was_waited_for();
            }

            Heard::Network(network) => {
                self.air
                    .hear_of_the_wifi(network.as_ref().and_then(|network| network.radios.wifi));
                self.network = network;
                self.is_network_known = true;
            }
        }
    }

    pub fn of_the_network(&mut self, asked: network::Asked, post: &Post<Message>) {
        self.air.take(asked, post);
    }

    pub fn of_bluetooth(&mut self, asked: bluetooth::Asked) {
        let is_given_up = matches!(
            &asked,
            bluetooth::Asked::Heard(Told::Ended(peer, _))
                if !peer.is_joined && peer.address() == self.wanted_at
        );

        if is_given_up {
            self.wanted_at = None;
        }

        if let Some(teeth) = &mut self.teeth {
            teeth.take(asked);
        }
    }

    pub fn of_sound(&self, asked: sound::Asked) {
        if let Some(mixer) = &self.mixer {
            asked.of(mixer);
        }
    }

    pub fn view_of_the_network(&self) -> Element<Message> {
        self.air.view(self.network.as_ref())
    }

    pub const fn teeth(&self) -> Option<&Teeth> {
        self.teeth.as_ref()
    }
}
