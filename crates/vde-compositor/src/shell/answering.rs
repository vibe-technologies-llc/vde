use std::{collections::HashMap, time::Duration};

use rustix::process::{Pid, Signal, kill_process};
use vde_protocol::x11::server::vde_x11_window_v1::VdeX11WindowV1;
use vde_wm::WindowId;
use wayland_protocols::xdg::shell::server::xdg_wm_base::XdgWmBase;
use wayland_server::{
    Client, Resource,
    backend::{ClientId, DisconnectReason},
};

use super::{Shell, surface::SurfaceId};

const PATIENCE: Duration = Duration::from_secs(6);

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum Whose {
    Program(ClientId),
    Window(WindowId),
}

#[derive(Debug)]
enum Heart {
    Wayland(XdgWmBase),
    X11(VdeX11WindowV1),
}

#[derive(Debug)]
struct Pulse {
    heart: Heart,
    felt: Option<Duration>,
    awaited: Option<u32>,
    is_hung: bool,
}

#[derive(Debug, Default)]
pub struct Pulses {
    of: HashMap<Whose, Pulse>,
}

impl Heart {
    fn ping(&self, serial: u32) {
        match self {
            Self::Wayland(base) => base.ping(serial),
            Self::X11(window) => window.ping(serial),
        }
    }
}

impl Pulse {
    const fn of(heart: Heart) -> Self {
        Self {
            heart,
            felt: None,
            awaited: None,
            is_hung: false,
        }
    }

    fn gives_up_at(&self) -> Option<Duration> {
        self.awaited
            .and(self.felt)
            .filter(|_| !self.is_hung)
            .map(|felt| felt + PATIENCE)
    }
}

impl Pulses {
    pub fn meet(&mut self, client: &Client, base: &XdgWmBase) {
        self.of
            .entry(Whose::Program(client.id()))
            .or_insert_with(|| Pulse::of(Heart::Wayland(base.clone())));
    }

    pub fn part_with(&mut self, client: &ClientId, base: &XdgWmBase) {
        let whose = Whose::Program(client.clone());
        let is_its_own = self
            .of
            .get(&whose)
            .is_some_and(|pulse| matches!(&pulse.heart, Heart::Wayland(known) if known == base));

        if is_its_own {
            self.of.remove(&whose);
        }
    }

    pub fn forget(&mut self, window: WindowId) {
        self.of.remove(&Whose::Window(window));
    }

    pub fn gives_up_at(&self) -> Option<Duration> {
        self.of.values().filter_map(Pulse::gives_up_at).min()
    }
}

impl Shell {
    fn whose_pulse(&mut self, surface: SurfaceId) -> Option<Whose> {
        let of_x11 = self.window_of(surface).and_then(|window| {
            let raw = self.toplevels.get(&window)?.of_x11()?;

            Some((Whose::Window(window), raw))
        });

        if let Some((whose, raw)) = of_x11 {
            self.pulses
                .of
                .entry(whose.clone())
                .or_insert_with(|| Pulse::of(Heart::X11(raw.clone())));

            return Some(whose);
        }

        let client = self.surfaces.get(&surface)?.raw.client()?;

        Some(Whose::Program(client.id()))
    }

    pub(super) fn is_unanswering(&self, window: WindowId) -> bool {
        let Some(toplevel) = self.toplevels.get(&window) else {
            return false;
        };
        let whose = if toplevel.of_x11().is_some() {
            Some(Whose::Window(window))
        } else {
            self.surfaces
                .get(&toplevel.surface)
                .and_then(|surface| surface.raw.client())
                .map(|client| Whose::Program(client.id()))
        };

        whose
            .and_then(|whose| self.pulses.of.get(&whose))
            .is_some_and(|pulse| pulse.is_hung)
    }

    pub(super) fn feel_the_pulse_of(&mut self, surface: SurfaceId) {
        const BETWEEN_TWO: Duration = Duration::from_secs(1);

        let Some(whose) = self.whose_pulse(surface) else {
            return;
        };
        let (serial, now) = (self.next_serial(), self.now);
        let Some(pulse) = self.pulses.of.get_mut(&whose) else {
            return;
        };

        let is_fresh = pulse.felt.is_some_and(|felt| now < felt + BETWEEN_TWO);

        if pulse.awaited.is_none() && !is_fresh {
            pulse.felt = Some(now);
            pulse.awaited = Some(serial);
            pulse.heart.ping(serial);
        }
    }

    pub(super) fn asks_for_a_sign_of_life(&mut self, surface: SurfaceId) -> Option<u32> {
        let whose = self.whose_pulse(surface)?;
        let serial = self.next_serial();

        self.pulses.of.get(&whose)?.heart.ping(serial);
        Some(serial)
    }

    pub(super) fn has_answered(&mut self, whose: &Whose, serial: u32) {
        self.paste_once_it_is_awake(serial);

        let Some(pulse) = self
            .pulses
            .of
            .get_mut(whose)
            .filter(|pulse| pulse.awaited == Some(serial))
        else {
            return;
        };

        pulse.awaited = None;

        if std::mem::take(&mut pulse.is_hung) {
            self.is_stale = true;
            self.tell_the_watchers();
        }
    }

    pub(super) fn give_up_on_the_silent(&mut self) {
        let mut is_news = false;

        for pulse in self.pulses.of.values_mut() {
            if pulse.gives_up_at().is_some_and(|until| until <= self.now) {
                pulse.is_hung = true;
                is_news = true;
            }
        }

        if is_news {
            let hung: Vec<WindowId> = self
                .toplevels
                .keys()
                .copied()
                .filter(|window| self.is_unanswering(*window))
                .collect();

            for window in hung {
                if let Some(toplevel) = self.toplevels.get_mut(&window) {
                    toplevel.has_hung = true;
                }
            }

            self.is_stale = true;
            self.tell_the_watchers();
        }
    }

    pub(super) fn end(&self, window: WindowId) {
        let Some(toplevel) = self.toplevels.get(&window) else {
            return;
        };

        if let Some(raw) = toplevel.of_x11() {
            raw.end();
            return;
        }

        let surface = toplevel.surface;
        let Some(client) = self
            .surfaces
            .get(&surface)
            .and_then(|surface| surface.raw.client())
        else {
            return;
        };
        let process = self
            .process_of(surface)
            .and_then(Pid::from_raw)
            .filter(|process| *process != rustix::process::getpid());

        if process.is_none_or(|process| kill_process(process, Signal::KILL).is_err()) {
            self.handle
                .backend_handle()
                .kill_client(client.id(), DisconnectReason::ConnectionClosed);
        }
    }
}
