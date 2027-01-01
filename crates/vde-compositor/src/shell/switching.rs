use vde_core::{Point, Rect, Size};
use vde_protocol::server::vde_switching_v1::{self, VdeSwitchingV1};
use vde_wm::WindowId;
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, backend::ClientId};

use super::{Placed, Shell, overview::clipped};

#[derive(Debug)]
pub struct Switching {
    latest_first: Vec<(WindowId, bool)>,
    at: usize,
}

impl Switching {
    fn arranged(&self, chosen: Option<usize>) -> Vec<(WindowId, bool)> {
        let chosen = chosen.map(|at| (self.latest_first[at].0, false));

        self.latest_first
            .iter()
            .rev()
            .copied()
            .filter(|(window, _)| chosen.is_none_or(|(chosen, _)| chosen != *window))
            .chain(chosen)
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

        let arranged = switching.arranged(Some(switching.at));
        let at = switching.at as u32;

        if begins {
            self.tell_what_there_is_to_switch_to();
        }

        for switcher in &self.switchers {
            switcher.chosen(at);
        }

        self.rearrange(arranged);
    }

    fn tell_what_there_is_to_switch_to(&mut self) {
        self.listed.clear();

        let Some(switching) = &self.switching else {
            return;
        };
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
            self.focus();
            self.look_who_is_seen();
        } else {
            self.rearrange(switching.arranged(None));
        }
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

        let arranged = switching.arranged(Some(at));

        self.rearrange(arranged);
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
        let window = self
            .switching
            .as_ref()
            .and_then(|switching| switching.latest_first.get(at));

        if let Some((window, _)) = window {
            self.listed.retain(|(listed, _)| listed != window);
            self.listed.push((*window, place));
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

    fn rearrange(&mut self, lowest_first: Vec<(WindowId, bool)>) {
        self.desktop.arrange(lowest_first);
        self.is_stale = true;
        self.tell_windows();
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
        if let vde_switching_v1::Request::Show {
            window,
            x,
            y,
            width,
            height,
        } = request
        {
            shell.lists(
                window as usize,
                Rect::new(x, y, width.max(1), height.max(1)),
            );
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &VdeSwitchingV1, (): &()) {
        shell.switchers.retain(|switcher| switcher != raw);
    }
}
