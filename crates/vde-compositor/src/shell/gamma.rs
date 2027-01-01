use std::{
    collections::HashMap,
    fs::File,
    io,
    os::{fd::OwnedFd, unix::fs::FileExt},
    sync::Arc,
};

use wayland_protocols_wlr::gamma_control::v1::server::{
    zwlr_gamma_control_manager_v1::{self, ZwlrGammaControlManagerV1},
    zwlr_gamma_control_v1::{self, ZwlrGammaControlV1},
};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, Resource, backend::ClientId};

use super::Shell;

pub type Table = Arc<[[u16; 3]]>;

#[derive(Debug)]
struct GammaControl {
    raw: ZwlrGammaControlV1,
    screen: String,
    length: usize,
    table: Option<Table>,
}

#[derive(Debug, Default)]
pub struct Gamma {
    controls: Vec<GammaControl>,
    lengths: HashMap<String, usize>,
}

impl Gamma {
    fn control_of(&self, screen: &str) -> Option<&GammaControl> {
        self.controls
            .iter()
            .find(|control| control.screen == screen)
    }

    fn fails_where(&mut self, is_over: impl Fn(&GammaControl) -> bool) {
        for over in self.controls.extract_if(.., |control| is_over(control)) {
            over.raw.failed();
        }
    }
}

impl Shell {
    pub fn takes_tables(&mut self, screen: &str, length: Option<usize>) {
        let gamma = &mut self.gamma;

        if gamma.lengths.get(screen).copied() == length {
            return;
        }

        match length {
            Some(length) => gamma.lengths.insert(screen.to_owned(), length),
            None => gamma.lengths.remove(screen),
        };

        gamma.fails_where(|control| control.screen == screen);
    }

    pub fn table_lent_to(&self, screen: &str) -> Option<&Table> {
        self.gamma.control_of(screen)?.table.as_ref()
    }

    pub(super) fn tables_without_gone_screens(&mut self) {
        let is_here = |name: &str| self.screens.iter().any(|screen| screen.shown.name == name);

        self.gamma.lengths.retain(|name, _| is_here(name));
        self.gamma.fails_where(|control| !is_here(&control.screen));
    }

    pub(super) fn take_back_the_tables(&mut self) {
        let controls = std::mem::take(&mut self.gamma.controls);
        let (kept, refused): (Vec<GammaControl>, Vec<GammaControl>) = controls
            .into_iter()
            .partition(|control| self.still_lets::<ZwlrGammaControlManagerV1>(&control.raw));

        self.gamma.controls = kept;

        for control in refused {
            control.raw.failed();
        }
    }
}

impl Dispatch<ZwlrGammaControlManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        _: &ZwlrGammaControlManagerV1,
        request: zwlr_gamma_control_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let zwlr_gamma_control_manager_v1::Request::GetGammaControl { id, output } = request else {
            return;
        };
        let raw = data.init(id, ());
        let wanted = output.data::<String>().cloned();

        shell.gives_or_asks::<ZwlrGammaControlManagerV1>(client, move |shell, may| {
            if !raw.is_alive() {
                return;
            }

            let free = wanted
                .filter(|_| may)
                .filter(|screen| shell.gamma.control_of(screen).is_none())
                .and_then(|screen| {
                    let length = *shell.gamma.lengths.get(&screen)?;

                    Some((screen, length))
                });

            match free {
                Some((screen, length)) => {
                    raw.gamma_size(u32::try_from(length).unwrap_or(u32::MAX));
                    shell.gamma.controls.push(GammaControl {
                        raw,
                        screen,
                        length,
                        table: None,
                    });
                }

                None => raw.failed(),
            }
        });
    }
}

impl Dispatch<ZwlrGammaControlV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &ZwlrGammaControlV1,
        request: zwlr_gamma_control_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let zwlr_gamma_control_v1::Request::SetGamma { fd } = request else {
            return;
        };
        let Some(control) = shell
            .gamma
            .controls
            .iter_mut()
            .find(|control| control.raw == *raw)
        else {
            return;
        };

        match read(fd, control.length) {
            Ok(table) => control.table = Some(table),

            Err(error) => raw.post_error(
                zwlr_gamma_control_v1::Error::InvalidGamma,
                format!("the table cannot be read: {error}"),
            ),
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwlrGammaControlV1, (): &()) {
        shell.gamma.controls.retain(|control| control.raw != *raw);
    }
}

fn read(memory: OwnedFd, length: usize) -> io::Result<Table> {
    let memory = File::from(memory);

    if !memory.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    let mut bytes = vec![0; length * size_of::<[u16; 3]>()];

    memory.read_exact_at(&mut bytes, 0)?;

    let (steps, _) = bytes.as_chunks::<2>();
    let step = |at: usize| u16::from_ne_bytes(steps[at]);

    Ok((0..length)
        .map(|at| [step(at), step(length + at), step(2 * length + at)])
        .collect())
}
