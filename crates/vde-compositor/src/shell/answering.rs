mod looks;

use std::{collections::HashMap, time::Duration};

use rustix::process::{Pid, Signal, kill_process};
use vde_protocol::x11::server::vde_x11_window_v1::VdeX11WindowV1;
use vde_wm::WindowId;
use wayland_protocols::xdg::shell::server::xdg_wm_base::XdgWmBase;
use wayland_server::{
    Client, Resource,
    backend::{ClientId, DisconnectReason},
};

pub use self::looks::is_the_computer_busy;
use super::{Shell, surface::SurfaceId};

const PATIENCE: Duration = Duration::from_secs(5);
const QUICK_ENOUGH: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum Whose {
    Program(ClientId),
    Window(WindowId),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stands {
    #[default]
    Answers,
    Hangs,
    IsPaused,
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
    until: Duration,
    is_looked_at_once_more: bool,
    stands: Stands,
    pictures: u32,
    untold: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Judged {
    WaitsAnew,
    WaitsUntil(Duration),
    LooksOnceMore,
    Stands(Stands),
}

#[derive(Debug)]
pub struct Pulses {
    of: HashMap<Whose, Pulse>,
    pub(super) is_busy: fn() -> bool,
    pub(super) is_stopped: fn(i32) -> bool,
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
            until: Duration::ZERO,
            is_looked_at_once_more: false,
            stands: Stands::Answers,
            pictures: 0,
            untold: 0,
        }
    }

    const fn is_waited_for(&self) -> bool {
        self.awaited.is_some() && matches!(self.stands, Stands::Answers)
    }

    fn gives_up_at(&self) -> Option<Duration> {
        self.is_waited_for().then_some(self.until)
    }

    fn is_slow(&self, now: Duration) -> bool {
        self.awaited.is_some() && self.felt.is_some_and(|felt| now > felt + QUICK_ENOUGH)
    }

    fn waits_anew(&mut self, now: Duration) {
        self.felt = Some(now);
        self.until = now + PATIENCE;
        self.is_looked_at_once_more = false;
        self.pictures = 0;
    }

    fn asks(&mut self, serial: u32, now: Duration) {
        self.waits_anew(now);
        self.awaited = Some(serial);
        self.heart.ping(serial);
    }
}

impl Default for Pulses {
    fn default() -> Self {
        Self {
            of: HashMap::new(),
            is_busy: || false,
            is_stopped: looks::is_stopped,
        }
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

    pub(super) fn wait_anew(&mut self, now: Duration) {
        for pulse in self.of.values_mut().filter(|pulse| pulse.is_waited_for()) {
            pulse.waits_anew(now);
        }
    }
}

impl Shell {
    pub const fn learns_how_busy_the_computer_is(&mut self, from: fn() -> bool) {
        self.pulses.is_busy = from;
    }

    pub fn was_busy_until(&mut self, now: Duration) {
        const TOO_LONG: Duration = Duration::from_millis(500);

        if now.saturating_sub(self.now) > TOO_LONG {
            self.pulses.wait_anew(now);
        }
    }

    fn whose_is(&self, surface: SurfaceId) -> Option<Whose> {
        let toplevel = self
            .window_of(surface)
            .and_then(|window| Some((window, self.toplevels.get(&window)?)));

        if let Some((window, _)) = toplevel.filter(|(_, toplevel)| toplevel.is_of_x11()) {
            return Some(Whose::Window(window));
        }

        let surface = toplevel.map_or(surface, |(_, toplevel)| toplevel.surface);
        let client = self.surfaces.get(&surface)?.raw.client()?;

        Some(Whose::Program(client.id()))
    }

    fn whose_pulse(&mut self, surface: SurfaceId) -> Option<Whose> {
        let whose = self.whose_is(surface)?;

        if let Whose::Window(window) = whose
            && let Some(raw) = self.toplevels.get(&window)?.of_x11()
        {
            self.pulses
                .of
                .entry(whose.clone())
                .or_insert_with(|| Pulse::of(Heart::X11(raw.clone())));
        }

        Some(whose)
    }

    pub(super) fn stands(&self, window: WindowId) -> Stands {
        self.toplevels
            .get(&window)
            .and_then(|toplevel| self.whose_is(toplevel.surface))
            .and_then(|whose| self.pulses.of.get(&whose))
            .map_or(Stands::Answers, |pulse| pulse.stands)
    }

    pub(super) fn is_unanswering(&self, window: WindowId) -> bool {
        self.stands(window) == Stands::Hangs
    }

    pub(super) fn is_slow_to_answer(&self, surface: SurfaceId) -> bool {
        self.whose_is(surface)
            .and_then(|whose| self.pulses.of.get(&whose))
            .is_some_and(|pulse| pulse.is_slow(self.now))
    }

    pub(super) fn hears_of_motion(&mut self, surface: SurfaceId) -> bool {
        const MANY: u32 = 2048;

        let Some(whose) = self.whose_is(surface) else {
            return true;
        };
        let (serial, now) = (self.next_serial(), self.now);
        let Some(pulse) = self.pulses.of.get_mut(&whose) else {
            return true;
        };

        if pulse.awaited.is_some() {
            return !pulse.is_slow(now);
        }

        pulse.untold += 1;

        if pulse.untold > MANY {
            pulse.untold = 0;
            pulse.asks(serial, now);
        }

        true
    }

    pub(super) fn feel_the_pulse_of(&mut self, surface: SurfaceId) {
        const BETWEEN_TWO: Duration = Duration::from_secs(1);

        self.feel_the_pulse_unless_felt_within(BETWEEN_TWO, surface);
    }

    pub(super) fn feel_the_pulse_unless_felt_within(
        &mut self,
        recently: Duration,
        surface: SurfaceId,
    ) {
        let Some(whose) = self.whose_pulse(surface) else {
            return;
        };

        if let Some(toplevel) = self
            .window_of(surface)
            .and_then(|window| self.toplevels.get_mut(&window))
        {
            toplevel.is_tried = true;
        }

        let (serial, now) = (self.next_serial(), self.now);
        let goes_on = self.stands_of(&whose) == Stands::IsPaused && !self.is_stopped(&whose);
        let Some(pulse) = self.pulses.of.get_mut(&whose) else {
            return;
        };

        let is_fresh = pulse.felt.is_some_and(|felt| now < felt + recently);

        if pulse.awaited.is_none() && !is_fresh {
            pulse.asks(serial, now);
        } else if goes_on {
            pulse.stands = Stands::Answers;
            pulse.waits_anew(now);
            self.stands_otherwise();
        } else if pulse.stands != Stands::Answers {
            self.veil_those_that_hang();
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

        let was_slow = pulse.is_slow(self.now);

        pulse.awaited = None;
        pulse.untold = 0;

        self.is_alive(whose);

        if was_slow {
            self.point_where_it_is();
        }
    }

    fn is_alive(&mut self, whose: &Whose) {
        let Some(pulse) = self.pulses.of.get_mut(whose) else {
            return;
        };
        let is_news = std::mem::take(&mut pulse.stands) != Stands::Answers;

        let theirs: Vec<WindowId> = self
            .toplevels
            .iter()
            .filter(|(_, toplevel)| toplevel.is_tried || toplevel.is_asked_to_close)
            .filter(|(_, toplevel)| self.whose_is(toplevel.surface).as_ref() == Some(whose))
            .map(|(window, _)| *window)
            .collect();

        for window in theirs {
            if let Some(toplevel) = self.toplevels.get_mut(&window) {
                toplevel.is_tried = false;
                toplevel.is_asked_to_close = false;
            }
        }

        if is_news {
            self.stands_otherwise();
        }
    }

    pub(super) fn shows_a_sign_of_life(&mut self, surface: SurfaceId) {
        const AT_LEAST: u32 = 3;

        let is_anybody_awaited = self.pulses.of.values().any(|pulse| pulse.awaited.is_some());

        if !is_anybody_awaited {
            return;
        }

        let is_resized = self
            .window_of(surface)
            .and_then(|window| self.toplevels.get(&window))
            .is_some_and(|toplevel| toplevel.is_resized);
        let Some(whose) = self.whose_is(surface).filter(|_| !is_resized) else {
            return;
        };
        let now = self.now;
        let Some(pulse) = self
            .pulses
            .of
            .get_mut(&whose)
            .filter(|pulse| pulse.awaited.is_some())
        else {
            return;
        };

        pulse.pictures += 1;

        if pulse.pictures < AT_LEAST {
            return;
        }

        match pulse.stands {
            Stands::Answers => pulse.waits_anew(now),
            Stands::IsPaused => {}

            Stands::Hangs => {
                pulse.awaited = None;
                self.is_alive(&whose);
            }
        }
    }

    fn stands_of(&self, whose: &Whose) -> Stands {
        self.pulses
            .of
            .get(whose)
            .map_or(Stands::Answers, |pulse| pulse.stands)
    }

    fn process_behind(&self, whose: &Whose) -> Option<i32> {
        match whose {
            Whose::Window(window) => self.x11.process_of(*window),

            Whose::Program(client) => self
                .handle
                .backend_handle()
                .get_client_credentials(client.clone())
                .ok()
                .map(|known| known.pid),
        }
    }

    fn is_stopped(&self, whose: &Whose) -> bool {
        self.process_behind(whose)
            .is_some_and(|process| (self.pulses.is_stopped)(process))
    }

    fn is_known_to_play(&self, whose: &Whose) -> bool {
        self.toplevels.values().any(|toplevel| {
            self.is_a_game(toplevel.surface)
                && self.whose_is(toplevel.surface).as_ref() == Some(whose)
        })
    }

    fn judged(&self, whose: &Whose, pulse: &Pulse) -> Judged {
        const LATE: Duration = Duration::from_millis(250);
        const WITH_A_GAME: Duration = Duration::from_secs(30);
        const WHILE_ALL_IS_SLOW: Duration = Duration::from_secs(15);

        let now = self.now;

        if now > pulse.until + LATE {
            return Judged::WaitsAnew;
        }

        if !pulse.is_looked_at_once_more {
            return Judged::LooksOnceMore;
        }

        if self.is_stopped(whose) {
            return Judged::Stands(Stands::IsPaused);
        }

        let patience = if self.is_known_to_play(whose) {
            WITH_A_GAME
        } else if (self.pulses.is_busy)() {
            WHILE_ALL_IS_SLOW
        } else {
            PATIENCE
        };
        let until = pulse.felt.unwrap_or_default() + patience;

        if now < until {
            Judged::WaitsUntil(until.min(now + PATIENCE))
        } else {
            Judged::Stands(Stands::Hangs)
        }
    }

    pub(super) fn give_up_on_the_silent(&mut self) {
        const ONCE_MORE: Duration = Duration::from_millis(100);

        let now = self.now;
        let judged: Vec<(Whose, Judged)> = self
            .pulses
            .of
            .iter()
            .filter(|(_, pulse)| pulse.gives_up_at().is_some_and(|until| until <= now))
            .map(|(whose, pulse)| (whose.clone(), self.judged(whose, pulse)))
            .collect();
        let mut is_news = false;

        for (whose, judged) in judged {
            let Some(pulse) = self.pulses.of.get_mut(&whose) else {
                continue;
            };

            match judged {
                Judged::WaitsAnew => pulse.waits_anew(now),

                Judged::WaitsUntil(until) => {
                    pulse.until = until;
                    pulse.is_looked_at_once_more = false;
                }

                Judged::LooksOnceMore => {
                    pulse.until = now + ONCE_MORE;
                    pulse.is_looked_at_once_more = true;
                }

                Judged::Stands(stands) => {
                    pulse.stands = stands;
                    pulse.pictures = 0;
                    is_news = true;
                }
            }
        }

        if is_news {
            self.stands_otherwise();
        }
    }

    fn stands_otherwise(&mut self) {
        self.is_stale = true;
        self.veil_those_that_hang();
        self.ask_about_those_asked_to_close();
        self.close_what_hangs_at_those_that_answer();
        self.tell_the_watchers();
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

        if let Some(process) = process
            && let Err(errno) = kill_process(process, Signal::KILL)
        {
            tracing::warn!(%errno, "a program that does not answer was not ended");
        }

        self.handle
            .backend_handle()
            .kill_client(client.id(), DisconnectReason::ConnectionClosed);
    }
}
