use std::{
    fs::File,
    io,
    os::{
        fd::{AsFd, OwnedFd},
        unix::fs::FileExt,
    },
    thread,
};

use rustix::fs::{MemfdFlags, memfd_create};
use vde_core::{Picture, Pixels, Size};
use vde_protocol::client::{
    vde_icons_v1::{self, VdeIconsV1},
    vde_shell_v1::VdeShellV1,
};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    protocol::wl_registry::{self, WlRegistry},
};

use crate::{
    Result,
    hearing::{Offers, Queue},
    summons::Reached,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WindowIcon {
    pub name: Option<String>,
    pub picture: Option<Picture>,
    pub is_a_last_resort: bool,
}

#[derive(Clone, Debug)]
pub struct IconsLookElse {
    raw: VdeIconsV1,
    connection: Connection,
}

#[derive(Debug)]
pub struct IconsWanted {
    queue: Queue<Heard>,
    raw: VdeIconsV1,
}

pub trait KnowsPrograms: Send + 'static {
    fn icon(&mut self, app_id: &str, side: u32) -> Option<Pixels>;

    fn is_a_game(&self, app_id: &str) -> bool;
}

struct Heard {
    knows: Box<dyn KnowsPrograms>,
}

impl WindowIcon {
    pub fn chosen(
        &self,
        by_name: impl FnOnce(&str) -> Option<Picture>,
        of_the_program: Option<Picture>,
    ) -> Option<Picture> {
        let own = || {
            self.name
                .as_deref()
                .and_then(by_name)
                .or_else(|| self.picture.clone())
        };

        if self.is_a_last_resort {
            of_the_program.or_else(own)
        } else {
            own().or(of_the_program)
        }
    }
}

impl IconsLookElse {
    pub fn say(&self) {
        self.raw.forget();

        let _ = self.connection.flush();
    }
}

impl IconsWanted {
    pub fn watched() -> Result<Self> {
        let Reached { queue, shell, .. } = Reached::new()?;

        let raw = shell.get_icons(&queue.handle(), ());

        shell.destroy();
        Ok(Self { queue, raw })
    }

    pub fn answer(mut self, knows: impl KnowsPrograms) -> IconsLookElse {
        let look_else = IconsLookElse {
            raw: self.raw,
            connection: self.queue.connection().clone(),
        };
        let mut heard = Heard {
            knows: Box::new(knows),
        };

        thread::spawn(move || while self.queue.hear(&mut heard).is_ok() {});
        look_else
    }
}

fn held(pixels: &Pixels) -> io::Result<File> {
    let memory = File::from(memfd_create("icon", MemfdFlags::CLOEXEC)?);

    memory.write_all_at(&pixels.bytes, 0)?;
    Ok(memory)
}

pub(crate) fn read_icon(memory: OwnedFd, size: Size) -> io::Result<Option<Picture>> {
    const LARGEST: i32 = 512;

    let within = 1..=LARGEST;

    if !within.contains(&size.width) || !within.contains(&size.height) {
        return Ok(None);
    }

    let mut pixels = Pixels::clear(size);

    File::from(memory).read_exact_at(&mut pixels.bytes, 0)?;
    Ok(Some(pixels.into()))
}

impl Dispatch<WlRegistry, Offers> for Heard {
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

delegate_noop!(Heard: VdeShellV1);

impl Dispatch<VdeIconsV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        raw: &VdeIconsV1,
        event: vde_icons_v1::Event,
        (): &(),
        connection: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            vde_icons_v1::Event::Wanted { app_id, side } => {
                let found = heard
                    .knows
                    .icon(&app_id, side)
                    .and_then(|pixels| Some((pixels.size, held(&pixels).ok()?)));

                match found {
                    Some((size, memory)) => {
                        raw.show(app_id, side, size.width, size.height, memory.as_fd());
                    }

                    None => raw.show_none(app_id, side),
                }
            }

            vde_icons_v1::Event::Met { app_id } if heard.knows.is_a_game(&app_id) => {
                raw.is_a_game(app_id);
            }

            _ => return,
        }

        let _ = connection.flush();
    }
}
