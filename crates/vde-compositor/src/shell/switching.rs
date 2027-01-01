use vde_core::{Point, Rect, Size};
use vde_protocol::server::vde_switching_v1::{self, VdeSwitchingV1};
use vde_wm::WindowId;
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, backend::ClientId};

use super::{Placed, Shell, overview::clipped};

#[derive(Debug)]
pub struct Switching {
    latest_first: Vec<(WindowId, bool)>,
    at: usize,
    pointer_was_at: Option<(f64, f64)>,
}

impl Switching {
    fn with_the_chosen_in_front(&self) -> Vec<(WindowId, bool)> {
        let (chosen, _) = self.latest_first[self.at];

        self.latest_first
            .iter()
            .rev()
            .copied()
            .filter(|(window, _)| *window != chosen)
            .chain([(chosen, false)])
            .collect()
    }
}

impl Shell {
    pub fn switch_windows(&mut self, is_backwards: bool) {
        self.close_the_overlay();
        self.leave_the_overview();
        self.stop_following_the_pointer();

        let has_a_focus = self.desktop.focused().is_some();
        let mut latest_first = self.desktop.latest_first_here();

        latest_first.retain(|(window, _)| {
            self.toplevels
                .get(window)
                .is_none_or(|toplevel| toplevel.ruled.in_the_switcher != Some(false))
        });

        let begins = self.switching.is_none();
        let switching = self.switching.get_or_insert(Switching {
            latest_first,
            at: 0,
            pointer_was_at: self.seat.place(),
        });
        let count = switching.latest_first.len();

        if count == 0 {
            self.switching = None;
            return;
        }

        if has_a_focus {
            switching.at = if is_backwards {
                switching.at + count - 1
            } else {
                switching.at + 1
            } % count;
        }

        let at = switching.at as u32;

        if begins {
            self.tell_what_there_is_to_switch_to();
        }

        for switcher in &self.switchers {
            switcher.chosen(at);
        }

        self.is_stale = true;
        self.focus();
    }

    fn chooses_by_the_pointer(&mut self, at: usize) {
        let place = self.seat.place();
        let Some(switching) = self.switching.as_mut().filter(|switching| {
            at < switching.latest_first.len()
                && at != switching.at
                && switching.pointer_was_at != place
        }) else {
            return;
        };

        switching.at = at;

        for switcher in &self.switchers {
            switcher.chosen(at as u32);
        }

        self.is_stale = true;
    }

    fn tell_what_there_is_to_switch_to(&mut self) {
        self.listed.clear();

        let Some(switching) = &self.switching else {
            return;
        };

        self.to_be_listed = switching
            .latest_first
            .iter()
            .map(|(window, _)| *window)
            .collect();

        let room = self.screen_in_use().map_or(Size::default(), |screen| {
            screen.shown.scale.covered(self.free_on(screen).size)
        });

        for switcher in &self.switchers {
            for (window, _) in &switching.latest_first {
                let (title, app_id) = self
                    .toplevels
                    .get(window)
                    .map(|toplevel| (toplevel.title.clone(), toplevel.app_id.clone()))
                    .unwrap_or_default();

                switcher.window(title, app_id);
            }

            switcher.begins(room.width, room.height);
        }
    }

    pub fn stop_switching(&mut self, takes_the_window: bool) {
        let Some(switching) = self.switching.take() else {
            return;
        };

        for switcher in &self.switchers {
            switcher.ends();
        }

        if takes_the_window {
            let (chosen, _) = switching.latest_first[switching.at];
            let head = self.desktop.head_of(chosen);
            let family = self
                .toplevels
                .keys()
                .copied()
                .filter(|window| self.desktop.head_of(*window) == head);

            self.moving.are_there_at_once(family);
            self.turns_away_from_what_waits();
            self.desktop.arrange(switching.with_the_chosen_in_front());
            self.tell_windows();
        }

        self.is_stale = true;
        self.focus();
        self.look_who_is_seen();
    }

    pub(super) fn windows_switched(&self) -> Option<(Vec<WindowId>, usize)> {
        let switching = self.switching.as_ref()?;
        let windows = switching
            .latest_first
            .iter()
            .map(|(window, _)| *window)
            .collect();

        Some((windows, switching.at))
    }

    pub(super) fn takes_the_switched(&mut self, window: WindowId) {
        let Some(switching) = &mut self.switching else {
            return;
        };
        let Some(at) = switching
            .latest_first
            .iter()
            .position(|(known, _)| *known == window)
        else {
            return;
        };

        switching.at = at;
        self.stop_switching(true);
    }

    pub fn close_the_focused(&mut self) {
        if let Some(window) = self.desktop.focused().map(|window| window.id) {
            self.ask_to_close(window);
        }
    }

    pub(super) fn ask_to_close(&mut self, window: WindowId) {
        if let Some(toplevel) = self.toplevels.get(&window) {
            let surface = toplevel.surface;

            toplevel.ask_to_close();
            self.feel_the_pulse_of(surface);
        }
    }

    fn lists(&mut self, at: usize, place: Rect) {
        if let Some(window) = self.to_be_listed.get(at).copied() {
            self.listed.retain(|(listed, _)| *listed != window);
            self.listed.push((window, place));
            self.is_stale = true;
            self.look_who_is_seen();
        }
    }

    pub(super) fn place_the_listed(&self, origin: Point, placed: &mut Vec<Placed>) {
        for (window, place) in &self.listed {
            let Some(window) = self.desktop.window(*window) else {
                continue;
            };
            let within = Rect {
                origin: Point {
                    x: origin.x + place.origin.x,
                    y: origin.y + place.origin.y,
                },
                size: place.size,
            };
            let lies = self.area_of_window(window);

            let goes = as_large_as_fits(lies.size, within);

            placed.extend(
                self.pictures_of(window)
                    .into_iter()
                    .map(|placed| placed.carried(lies, goes))
                    .filter_map(|placed| clipped(placed, within)),
            );
        }
    }
}

pub(super) fn as_large_as_fits(size: Size, within: Rect) -> Rect {
    let share = |most: i32, length: i32| f64::from(most) / f64::from(length.max(1));
    let share = share(within.size.width, size.width).min(share(within.size.height, size.height));
    let long = |length: i32| ((f64::from(length) * share).round() as i32).max(1);
    let size = Size {
        width: long(size.width),
        height: long(size.height),
    };

    Rect {
        origin: Point {
            x: within.origin.x + (within.size.width - size.width) / 2,
            y: within.origin.y + (within.size.height - size.height) / 2,
        },
        size,
    }
}

impl Dispatch<VdeSwitchingV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &VdeSwitchingV1,
        request: vde_switching_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match request {
            vde_switching_v1::Request::Show {
                window,
                x,
                y,
                width,
                height,
            } => shell.lists(
                window as usize,
                Rect::new(x, y, width.max(1), height.max(1)),
            ),

            vde_switching_v1::Request::Choose { window } => {
                shell.chooses_by_the_pointer(window as usize);
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &VdeSwitchingV1, (): &()) {
        shell.switchers.retain(|switcher| switcher != raw);
    }
}
