use std::{mem, os::fd::AsFd, time::Duration};

use vde_core::{Point, Rect};
use vde_input::{Change, Input, Modifiers};
use vde_protocol::server::vde_elsewhere_v1::{self, VdeElsewhereV1};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, backend::ClientId};

use super::Shell;

const KEYBOARD: u32 = 1;
const POINTER: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    Upright { x: i32, top: i32, bottom: i32 },
    Level { y: i32, left: i32, right: i32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Passed {
    at: (f64, f64),
    returns_to: (f64, f64),
    beyond: Point,
}

struct Across {
    at: f64,
    returns_to: f64,
    beyond: i32,
}

#[derive(Clone, Copy, Debug)]
struct Barrier {
    number: u32,
    line: Line,
}

#[derive(Debug)]
struct Taker {
    raw: VdeElsewhereV1,
    devices: u32,
    named: Vec<Barrier>,
    barriers: Vec<Barrier>,
    is_enabled: bool,
}

#[derive(Debug)]
struct Taken {
    raw: VdeElsewhereV1,
    devices: u32,
    activation: u32,
    returns_to: (f64, f64),
    keys: Vec<u32>,
    buttons: Vec<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Back {
    Unasked,
    Asked(Option<(f64, f64)>),
    Gone,
}

#[derive(Debug, Default)]
pub struct Elsewhere {
    takers: Vec<Taker>,
    taken: Option<Taken>,
    activations: u32,
    screens: Vec<Rect>,
    zone_set: u32,
}

impl Line {
    fn through((x1, y1): (i32, i32), (x2, y2): (i32, i32)) -> Option<Self> {
        if x1 == x2 {
            Some(Self::Upright {
                x: x1,
                top: y1.min(y2),
                bottom: y1.max(y2),
            })
        } else if y1 == y2 {
            Some(Self::Level {
                y: y1,
                left: x1.min(x2),
                right: x1.max(x2),
            })
        } else {
            None
        }
    }

    fn passed(self, from: (f64, f64), to: (f64, f64)) -> Option<Passed> {
        match self {
            Self::Upright { x, top, bottom } => {
                let (across, along) = pushed((from.0, from.1), (to.0, to.1), x, (top, bottom))?;

                Some(Passed {
                    at: (across.at, to.1),
                    returns_to: (across.returns_to, along),
                    beyond: Point {
                        x: across.beyond,
                        y: along.floor() as i32,
                    },
                })
            }

            Self::Level { y, left, right } => {
                let (across, along) = pushed((from.1, from.0), (to.1, to.0), y, (left, right))?;

                Some(Passed {
                    at: (to.0, across.at),
                    returns_to: (along, across.returns_to),
                    beyond: Point {
                        x: along.floor() as i32,
                        y: across.beyond,
                    },
                })
            }
        }
    }
}

impl Elsewhere {
    fn taker(&mut self, raw: &VdeElsewhereV1) -> Option<&mut Taker> {
        self.takers.iter_mut().find(|taker| taker.raw == *raw)
    }

    fn is_taken_by(&self, raw: &VdeElsewhereV1) -> bool {
        self.taken.as_ref().is_some_and(|taken| taken.raw == *raw)
    }
}

impl Taken {
    fn frames(&self, at: Duration) {
        let microseconds = at.as_micros() as u64;

        self.raw
            .frame((microseconds >> 32) as u32, microseconds as u32);
    }

    fn holds(&self, modifiers: Modifiers) {
        self.raw.modifiers(
            modifiers.pressed,
            modifiers.latched,
            modifiers.locked,
            modifiers.group,
        );
    }

    fn lets_go(&mut self, locked: Modifiers) {
        for code in mem::take(&mut self.keys).into_iter().rev() {
            self.raw.key(code, 0);
        }

        for button in mem::take(&mut self.buttons) {
            self.raw.button(button.into(), 0);
        }

        if self.devices & KEYBOARD != 0 {
            self.holds(Modifiers {
                pressed: 0,
                latched: 0,
                ..locked
            });
        }
    }
}

impl Shell {
    pub fn is_sent_elsewhere(&self) -> bool {
        self.elsewhere.taken.is_some()
    }

    pub fn bring_the_input_back(&mut self) {
        self.brings_back(Back::Unasked);
    }

    pub(super) fn goes_elsewhere(&mut self, input: Input, at: Duration) -> bool {
        if self.elsewhere.takers.is_empty() {
            return false;
        }

        if self.elsewhere.taken.is_none() {
            let Input::Moved { right, down, .. } = input else {
                return false;
            };

            return self.passes_a_barrier((right, down), at);
        }

        if self.is_shut_to_elsewhere() {
            self.bring_the_input_back();
            return false;
        }

        self.sends(input, at)
    }

    pub(super) fn heed_the_gates_of_elsewhere(&mut self) {
        if self.is_sent_elsewhere() && self.is_shut_to_elsewhere() {
            self.bring_the_input_back();
        }
    }

    pub(super) fn lets_the_input_go(&mut self, raw: VdeElsewhereV1, devices: u32) {
        const MOST_TAKERS: usize = 8;

        if self.elsewhere.takers.len() >= MOST_TAKERS {
            return;
        }

        self.elsewhere.takers.push(Taker {
            raw: raw.clone(),
            devices,
            named: Vec::new(),
            barriers: Vec::new(),
            is_enabled: false,
        });
        self.tell_a_taker_of_the_desk(&raw);
    }

    pub(super) fn tell_the_takers_of_the_desk(&mut self) {
        let screens = self.screen_areas();

        if screens != self.elsewhere.screens {
            self.bring_the_input_back();
            self.elsewhere.screens = screens;
            self.elsewhere.zone_set = self.elsewhere.zone_set.wrapping_add(1);

            for taker in &mut self.elsewhere.takers {
                taker.barriers.clear();
                taker.named.clear();
            }
        }

        for taker in &self.elsewhere.takers {
            self.tell_a_taker_of_the_desk(&taker.raw);
        }
    }

    fn screen_areas(&self) -> Vec<Rect> {
        self.screens.iter().map(|screen| screen.area).collect()
    }

    fn tell_a_taker_of_the_desk(&self, raw: &VdeElsewhereV1) {
        if self.screens.is_empty() {
            return;
        }

        for area in self.screen_areas() {
            raw.screen(
                area.origin.x,
                area.origin.y,
                area.size.width,
                area.size.height,
            );
        }

        let (keymap, size) = self.seat.keymap();

        raw.keymap(keymap.as_fd(), size);
        raw.done(self.elsewhere.zone_set);
    }

    fn is_shut_to_elsewhere(&self) -> bool {
        self.is_shut_to_remotes() || self.is_a_secret_typed()
    }

    fn is_the_pointer_in_use(&self) -> bool {
        self.seat.is_pressed()
            || self.grabs().is_some()
            || self.is_dragging()
            || self.is_the_pointer_held()
            || self.touches.is_steering()
            || self.is_seen_from_above()
    }

    fn is_on_no_screen(&self, point: Point) -> bool {
        !self.screens.iter().any(|screen| screen.area.holds(point))
    }

    fn passes_a_barrier(&mut self, (right, down): (f64, f64), at: Duration) -> bool {
        let Some(from) = self.seat.place() else {
            return false;
        };
        let to = (from.0 + right, from.1 + down);

        let passed = self
            .elsewhere
            .takers
            .iter()
            .filter(|taker| taker.is_enabled)
            .flat_map(|taker| {
                taker.barriers.iter().filter_map(move |barrier| {
                    Some((taker, barrier, barrier.line.passed(from, to)?))
                })
            })
            .find(|(.., passed)| self.is_on_no_screen(passed.beyond))
            .map(|(taker, barrier, passed)| {
                (taker.raw.clone(), taker.devices, barrier.number, passed)
            });
        let Some((raw, devices, barrier, passed)) = passed else {
            return false;
        };

        if self.is_shut_to_elsewhere() || self.is_the_pointer_in_use() {
            return false;
        }

        self.let_go_of_keys();
        self.elsewhere.activations = self.elsewhere.activations.wrapping_add(1).max(1);

        let taken = Taken {
            raw,
            devices,
            activation: self.elsewhere.activations,
            returns_to: passed.returns_to,
            keys: Vec::new(),
            buttons: Vec::new(),
        };

        taken
            .raw
            .activated(taken.activation, barrier, passed.at.0, passed.at.1);

        if devices & KEYBOARD != 0 {
            taken.holds(self.seat.held_modifiers());
        }

        taken.frames(at);
        self.elsewhere.taken = Some(taken);
        self.the_input_has_moved();
        true
    }

    fn sends(&mut self, input: Input, at: Duration) -> bool {
        let Some(mut taken) = self.elsewhere.taken.take() else {
            return false;
        };
        let is_pointed = taken.devices & POINTER != 0;

        let is_taken = match input {
            Input::Moved { right, down, .. } => {
                if is_pointed {
                    taken.raw.motion(right, down);
                    taken.frames(at);
                }

                true
            }

            Input::Button { code, is_pressed } => {
                let was_held = taken.buttons.contains(&code);

                taken.buttons.retain(|held| *held != code);

                if is_pressed {
                    taken.buttons.push(code);
                }

                if is_pointed && (is_pressed || was_held) {
                    taken.raw.button(code.into(), is_pressed.into());
                    taken.frames(at);
                }

                true
            }

            Input::Scrolled { right, down, .. } => {
                if is_pointed {
                    taken.raw.notches(right, down);
                    taken.frames(at);
                }

                true
            }

            Input::Glided { right, down, .. } => {
                if is_pointed {
                    taken.raw.scroll(right, down);
                    taken.frames(at);
                }

                true
            }

            Input::GlideEnds(_) => {
                if is_pointed {
                    taken.raw.scroll_ends();
                    taken.frames(at);
                }

                true
            }

            Input::Key { code, is_pressed } => {
                let changes = self.hears_a_key_for_elsewhere(code, is_pressed);

                if taken.devices & KEYBOARD != 0 {
                    self.sends_keys(&mut taken, changes, at);
                }

                true
            }

            Input::PointedAt { .. }
            | Input::PointedInAWindow(_)
            | Input::MovedInAWindow(_)
            | Input::Gesture(_) => true,
            Input::Touch(_) | Input::Pen(_) | Input::Pad(_) => false,
        };

        self.elsewhere.taken = Some(taken);
        is_taken
    }

    fn sends_keys(&self, taken: &mut Taken, changes: Vec<Change>, at: Duration) {
        if changes.is_empty() {
            return;
        }

        for change in changes {
            match change {
                Change::Key { code, is_pressed } => {
                    let was_held = taken.keys.contains(&code);

                    taken.keys.retain(|held| *held != code);

                    if is_pressed {
                        taken.keys.push(code);
                    }

                    if is_pressed || was_held {
                        taken.raw.key(code, is_pressed.into());
                    }
                }

                Change::Modifiers => taken.holds(self.seat.held_modifiers()),
            }
        }

        taken.frames(at);
    }

    fn brings_back(&mut self, back: Back) {
        let Some(mut taken) = self.elsewhere.taken.take() else {
            return;
        };

        if back != Back::Gone {
            taken.lets_go(self.seat.held_modifiers());
            taken.frames(self.now);
        }

        if back == Back::Unasked {
            taken
                .raw
                .deactivated(taken.activation, taken.returns_to.0, taken.returns_to.1);
        }

        let wanted = match back {
            Back::Asked(Some(place)) => place,
            Back::Unasked | Back::Asked(None) | Back::Gone => taken.returns_to,
        };

        self.forget_the_keys_held();

        if let Some(place) = self.on_a_screen(wanted) {
            self.seat.put(place);
        }

        self.the_input_has_moved();
    }

    fn the_input_has_moved(&mut self) {
        self.has_the_pointer_moved = true;
        self.is_stale = true;
        self.focus();
        self.look_below_the_pointer(0);
        self.tell_the_watchers();
    }

    fn lose_a_taker(&mut self, raw: &VdeElsewhereV1) {
        self.elsewhere.takers.retain(|taker| taker.raw != *raw);

        if self.elsewhere.is_taken_by(raw) {
            self.brings_back(Back::Gone);
        }
    }
}

impl Dispatch<VdeElsewhereV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &VdeElsewhereV1,
        request: vde_elsewhere_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        const MOST_BARRIERS: usize = 64;

        match request {
            vde_elsewhere_v1::Request::Barrier {
                barrier,
                x1,
                y1,
                x2,
                y2,
            } => {
                let line = Line::through((x1, y1), (x2, y2));

                if let Some((taker, line)) = shell.elsewhere.taker(raw).zip(line)
                    && barrier != 0
                    && taker.named.len() < MOST_BARRIERS
                {
                    taker.named.push(Barrier {
                        number: barrier,
                        line,
                    });
                }
            }

            vde_elsewhere_v1::Request::BarriersAreSet { zone_set } => {
                let is_of_these_screens = zone_set == shell.elsewhere.zone_set;

                if let Some(taker) = shell.elsewhere.taker(raw) {
                    let named = mem::take(&mut taker.named);

                    taker.barriers = if is_of_these_screens {
                        named
                    } else {
                        Vec::new()
                    };
                    taker.is_enabled = false;
                }

                if shell.elsewhere.is_taken_by(raw) {
                    shell.bring_the_input_back();
                }
            }

            vde_elsewhere_v1::Request::Enable => {
                if let Some(taker) = shell.elsewhere.taker(raw) {
                    taker.is_enabled = true;
                }
            }

            vde_elsewhere_v1::Request::Disable => {
                if let Some(taker) = shell.elsewhere.taker(raw) {
                    taker.is_enabled = false;
                }

                if shell.elsewhere.is_taken_by(raw) {
                    shell.brings_back(Back::Asked(None));
                }
            }

            vde_elsewhere_v1::Request::Release {
                activation,
                has_place,
                x,
                y,
            } => {
                let is_meant = shell.elsewhere.taken.as_ref().is_some_and(|taken| {
                    taken.raw == *raw && (activation == 0 || activation == taken.activation)
                });

                if is_meant {
                    shell.brings_back(Back::Asked((has_place != 0).then_some((x, y))));
                }
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &VdeElsewhereV1, (): &()) {
        shell.lose_a_taker(raw);
    }
}

fn pushed(
    (from, from_along): (f64, f64),
    (to, to_along): (f64, f64),
    edge: i32,
    (first, last): (i32, i32),
) -> Option<(Across, f64)> {
    const LEFT_WITHIN: f64 = 8.0;

    let line = f64::from(edge);
    let is_outward_to_the_far_side = from < line;

    let is_passed = if is_outward_to_the_far_side {
        to >= line || from >= line - 1.0 && to > from
    } else {
        to < line
    };

    if !is_passed {
        return None;
    }

    let share = if (to - from).abs() > f64::EPSILON {
        ((line - from) / (to - from)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let along = from_along + share * (to_along - from_along);

    if !(first..=last).contains(&(along.floor() as i32)) {
        return None;
    }

    let across = if is_outward_to_the_far_side {
        Across {
            at: to.max(line),
            returns_to: line - LEFT_WITHIN,
            beyond: edge,
        }
    } else {
        Across {
            at: to,
            returns_to: line + LEFT_WITHIN,
            beyond: edge.saturating_sub(1),
        }
    };

    Some((across, along))
}
