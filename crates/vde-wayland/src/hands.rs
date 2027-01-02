use std::{
    fs::File,
    os::{fd::OwnedFd, unix::fs::FileExt},
};

use vde_protocol::client::vde_hands_v1::{self, VdeHandsV1};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum,
    protocol::wl_registry::{self, WlRegistry},
};

use crate::{
    Error, Result,
    hearing::{Globals, Offers, Queue},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Click {
    #[default]
    Left,
    Right,
    Double,
    Drag,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WritesInto {
    #[default]
    NothingTold,
    Text,
    ASecret,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForTheHands {
    Keymap(Vec<u8>),
    Layout {
        layout: u32,
        locked: u32,
    },
    WritesInto(WritesInto),
    Laid {
        name: String,
        across: u32,
        down: u32,
    },
    ClicksNext {
        click: Click,
        is_holding: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Strikes {
    raw: VdeHandsV1,
    connection: Connection,
}

#[derive(Debug)]
pub struct Hands {
    queue: Queue<Told>,
    told: Told,
    strikes: Strikes,
}

#[derive(Debug, Default)]
struct Told(Vec<ForTheHands>);

impl Strikes {
    pub fn strike(&self, code: u32, is_pressed: bool) {
        self.raw.strike(code, u32::from(is_pressed));

        let _ = self.connection.flush();
    }

    pub fn write(&self, text: &str) {
        self.raw.write(text.to_owned());

        let _ = self.connection.flush();
    }

    pub fn click_next(&self, click: Click) {
        self.raw.click_next(match click {
            Click::Left => vde_hands_v1::Click::Left,
            Click::Right => vde_hands_v1::Click::Right,
            Click::Double => vde_hands_v1::Click::Double,
            Click::Drag => vde_hands_v1::Click::Drag,
        });

        let _ = self.connection.flush();
    }
}

impl Hands {
    pub fn taken() -> Result<Self> {
        let connection =
            Connection::connect_to_env().map_err(|source| Error::NoCompositor { source })?;
        let (globals, queue) =
            Globals::offered::<Told>(&connection).map_err(|source| Error::NoRegistry { source })?;

        let raw = globals
            .bind(&queue.handle(), 1..=1, ())
            .map_err(|_| Error::NotOffered {
                interface: VdeHandsV1::interface().name,
            })?;

        Ok(Self {
            queue,
            told: Told::default(),
            strikes: Strikes { raw, connection },
        })
    }

    pub fn strikes(&self) -> Strikes {
        self.strikes.clone()
    }

    pub fn wait(&mut self) -> Result<Vec<ForTheHands>> {
        while self.told.0.is_empty() {
            self.queue
                .hear(&mut self.told)
                .map_err(|source| Error::NotUnderstood {
                    source: Box::new(source),
                })?;
        }

        Ok(std::mem::take(&mut self.told.0))
    }
}

fn read(keymap: OwnedFd, size: u32) -> Option<Vec<u8>> {
    const LARGEST: u32 = 1 << 20;

    let mut text = vec![0; size.min(LARGEST) as usize];

    File::from(keymap).read_exact_at(&mut text, 0).ok()?;
    text.truncate(
        text.iter()
            .position(|byte| *byte == 0)
            .unwrap_or(text.len()),
    );
    Some(text)
}

impl Dispatch<WlRegistry, Offers> for Told {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &Offers,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<VdeHandsV1, ()> for Told {
    fn event(
        told: &mut Self,
        _: &VdeHandsV1,
        event: vde_hands_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        told.0.push(match event {
            vde_hands_v1::Event::Keymap { fd, size } => match read(fd, size) {
                Some(keymap) => ForTheHands::Keymap(keymap),
                None => return,
            },

            vde_hands_v1::Event::Layout { layout, locked } => {
                ForTheHands::Layout { layout, locked }
            }

            vde_hands_v1::Event::WritesInto { what } => ForTheHands::WritesInto(match what {
                WEnum::Value(vde_hands_v1::Writes::Text) => WritesInto::Text,
                WEnum::Value(vde_hands_v1::Writes::NothingTold) => WritesInto::NothingTold,
                _ => WritesInto::ASecret,
            }),

            vde_hands_v1::Event::Laid { name, across, down } => {
                ForTheHands::Laid { name, across, down }
            }

            vde_hands_v1::Event::ClicksNext { click, is_holding } => ForTheHands::ClicksNext {
                click: match click {
                    WEnum::Value(vde_hands_v1::Click::Right) => Click::Right,
                    WEnum::Value(vde_hands_v1::Click::Double) => Click::Double,
                    WEnum::Value(vde_hands_v1::Click::Drag) => Click::Drag,
                    _ => Click::Left,
                },
                is_holding: is_holding != 0,
            },

            _ => return,
        });
    }
}

#[cfg(test)]
mod tests {
    use std::{fs::File, io::Write};

    use rustix::fs::{MemfdFlags, memfd_create};

    use super::read;

    #[test]
    fn a_keymap_is_read_by_everybody_it_is_shared_with() {
        let mut keymap = File::from(memfd_create("keymap", MemfdFlags::CLOEXEC).unwrap());

        keymap.write_all(b"xkb_keymap {};\0").unwrap();

        for _ in 0..2 {
            let shared = keymap.try_clone().unwrap().into();

            assert_eq!(read(shared, 15).as_deref(), Some(&b"xkb_keymap {};"[..]));
        }
    }
}
