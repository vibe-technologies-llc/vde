use std::{os::fd::AsFd, time::Duration};

use vde_core::{Edge, Point, Rect, Size};
use vde_protocol::server::vde_switching_v1::{self, VdeSwitchingV1};
use vde_wm::WindowId;
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, backend::ClientId};

use super::{
    Placed, Shell,
    icons::{SENT_ICON, held},
    overview::clipped,
    parts::Station,
};

const LEFT: u16 = 0x110;
const MIDDLE: u16 = 0x112;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stride {
    Along { is_backwards: bool },
    Toward(Edge),
}

#[derive(Debug)]
pub struct Switching {
    latest_first: Vec<WindowId>,
    at: usize,
    only_of: Option<String>,
    pointer_was_at: Option<(f64, f64)>,
    below_the_pointer: Option<usize>,
    strides_again: Option<(Stride, Duration)>,
    scrolled_by: f64,
}

pub(super) fn whole_notches(scrolled_by: &mut f64, notches: f64) -> i32 {
    if notches.signum() != scrolled_by.signum() {
        *scrolled_by = 0.0;
    }

    *scrolled_by += notches;

    let whole = scrolled_by.trunc();

    *scrolled_by -= whole;
    whole as i32
}

impl Shell {
    pub fn switch_windows(&mut self, is_backwards: bool) {
        self.switch_among(None, is_backwards);
    }

    pub fn switch_windows_of_the_program(&mut self, is_backwards: bool) {
        let program = self
            .desktop
            .focused()
            .map(|window| window.id)
            .or_else(|| Some(self.desktop.latest_first_here().first()?.0))
            .and_then(|window| self.toplevels.get(&window))
            .map(|toplevel| toplevel.app_id.clone());

        self.switch_among(program, is_backwards);
    }

    pub const fn is_switching(&self) -> bool {
        self.switching.is_some()
    }

    fn switch_among(&mut self, only_of: Option<String>, is_backwards: bool) {
        self.close_the_overlay();
        self.leave_the_overview();
        self.stop_following_the_pointer();

        if self.switching.is_some() {
            self.stride_along(is_backwards);
            return;
        }

        let latest_first = self.windows_to_switch_to(only_of.as_deref());

        if latest_first.is_empty() {
            return;
        }

        self.switching = Some(Switching {
            latest_first,
            at: 0,
            only_of,
            pointer_was_at: self.seat.place(),
            below_the_pointer: None,
            strides_again: None,
            scrolled_by: 0.0,
        });
        self.tell_what_there_is_to_switch_to();

        if self.desktop.focused().is_some() {
            self.stride_along(is_backwards);
        } else {
            self.choose_the_switched(0);
        }

        self.focus();
    }

    fn windows_to_switch_to(&self, only_of: Option<&str>) -> Vec<WindowId> {
        self.desktop
            .latest_first_here()
            .into_iter()
            .map(|(window, _)| window)
            .filter(|window| !self.desktop.is_kept_waiting(*window))
            .filter(|window| {
                self.toplevels.get(window).is_none_or(|toplevel| {
                    toplevel.ruled.in_the_switcher != Some(false)
                        && only_of.is_none_or(|program| toplevel.app_id == program)
                })
            })
            .collect()
    }

    fn stride_along(&mut self, is_backwards: bool) {
        if let Some(switching) = &self.switching {
            let count = switching.latest_first.len();
            let by = if is_backwards { count - 1 } else { 1 };

            self.choose_the_switched((switching.at + by) % count);
        }
    }

    fn choose_the_switched(&mut self, at: usize) {
        if let Some(switching) = &mut self.switching {
            switching.at = at;
            self.is_stale = true;

            for switcher in &self.switchers {
                switcher.chosen(at as u32);
            }
        }
    }

    pub fn stride(&mut self, stride: Stride) {
        match stride {
            Stride::Along { is_backwards } => self.stride_along(is_backwards),

            Stride::Toward(edge) => match self.switched_toward(edge) {
                Some(at) => self.choose_the_switched(at),

                None if matches!(edge, Edge::Left | Edge::Right) => {
                    self.stride_along(edge == Edge::Left);
                }

                None => {}
            },
        }
    }

    fn switched_toward(&self, edge: Edge) -> Option<usize> {
        let switching = self.switching.as_ref()?;
        let place_of = |window: WindowId| {
            self.listed
                .iter()
                .find(|(listed, _)| *listed == window)
                .map(|(_, place)| *place)
        };
        let middle = |place: Rect| {
            (
                place.origin.x + place.size.width / 2,
                place.origin.y + place.size.height / 2,
            )
        };

        let from = place_of(switching.latest_first[switching.at])?;
        let (x, y) = middle(from);

        switching
            .latest_first
            .iter()
            .enumerate()
            .filter_map(|(at, window)| Some((at, place_of(*window)?)))
            .filter(|(_, place)| match edge {
                Edge::Left | Edge::Right => false,
                Edge::Top => place.bottom() <= from.origin.y,
                Edge::Bottom => place.origin.y >= from.bottom(),
            })
            .min_by_key(|(_, place)| {
                let (other_x, other_y) = middle(*place);

                ((other_y - y).abs(), (other_x - x).abs())
            })
            .map(|(at, _)| at)
    }

    pub fn strides_on_while_held(&mut self, stride: Stride) {
        let (_, after) = self.seat.repeating();
        let at = self.now + Duration::from_millis(after.into());

        if let Some(switching) = &mut self.switching {
            switching.strides_again = (after > 0).then_some((stride, at));
        }
    }

    pub(super) fn strides_no_further(&mut self) {
        if let Some(switching) = &mut self.switching {
            switching.strides_again = None;
        }
    }

    pub(super) fn strides_again_at(&self) -> Option<Duration> {
        self.switching.as_ref()?.strides_again.map(|(_, at)| at)
    }

    pub(super) fn stride_again_when_due(&mut self) {
        const AS_FAST_AS_IS_FOLLOWED: Duration = Duration::from_millis(90);

        let now = self.now;
        let (a_second, _) = self.seat.repeating();
        let every = Duration::from_secs(1)
            .checked_div(a_second)
            .map(|every| every.max(AS_FAST_AS_IS_FOLLOWED));
        let due = self
            .switching
            .as_mut()
            .and_then(|switching| switching.strides_again.take_if(|(_, at)| *at <= now));

        if let Some((stride, _)) = due {
            self.stride(stride);

            if let Some(switching) = &mut self.switching {
                switching.strides_again = every.map(|every| (stride, now + every));
            }
        }
    }

    pub(super) fn scroll_the_switched(&mut self, notches: f64) {
        let Some(switching) = &mut self.switching else {
            return;
        };

        let whole = whole_notches(&mut switching.scrolled_by, notches);

        for _ in 0..whole.unsigned_abs() {
            self.stride_along(whole < 0);
        }
    }

    pub(super) fn click_the_switched(&mut self, code: u16) -> bool {
        if self.switching.is_none() || !self.parts.iter().any(|part| part.station == Station::List)
        {
            self.stop_switching(true);
            return false;
        }

        let is_on_the_list = self.seat.pointed_at.is_some_and(|surface| {
            let root = self.root_of(surface);

            self.parts
                .iter()
                .any(|part| part.surface == root && part.station == Station::List)
        });
        let pressed = self
            .switching
            .as_ref()
            .and_then(|switching| switching.below_the_pointer)
            .filter(|_| is_on_the_list);

        match (code, pressed) {
            (LEFT, Some(at)) => {
                self.choose_the_switched(at);
                self.stop_switching(true);
            }

            (MIDDLE, Some(at)) => {
                self.choose_the_switched(at);
                self.close_the_switched();
            }

            _ if is_on_the_list => {}
            _ => self.stop_switching(false),
        }

        true
    }

    pub fn close_the_switched(&mut self) {
        if let Some(window) = self.the_switched() {
            self.ask_to_close(window);
        }
    }

    fn the_switched(&self) -> Option<WindowId> {
        self.switching
            .as_ref()
            .map(|switching| switching.latest_first[switching.at])
    }

    pub(super) fn keep_the_switched_true(&mut self) {
        let Some(only_of) = self
            .switching
            .as_ref()
            .map(|switching| switching.only_of.clone())
        else {
            return;
        };
        let there_are = self.windows_to_switch_to(only_of.as_deref());
        let Some(switching) = &mut self.switching else {
            return;
        };

        let is_true = there_are.len() == switching.latest_first.len()
            && there_are
                .iter()
                .all(|window| switching.latest_first.contains(window));

        if is_true {
            return;
        }

        if there_are.is_empty() {
            self.stop_switching(false);
            return;
        }

        let chosen = switching.latest_first[switching.at];
        let gone_before = switching.latest_first[..switching.at]
            .iter()
            .filter(|window| !there_are.contains(window))
            .count();

        switching
            .latest_first
            .retain(|window| there_are.contains(window));

        let come: Vec<WindowId> = there_are
            .into_iter()
            .filter(|window| !switching.latest_first.contains(window))
            .collect();

        switching.latest_first.extend(come);
        switching.below_the_pointer = None;

        let at = switching
            .latest_first
            .iter()
            .position(|window| *window == chosen)
            .unwrap_or_else(|| (switching.at - gone_before).min(switching.latest_first.len() - 1));

        self.tell_what_there_is_to_switch_to();
        self.choose_the_switched(at);
    }

    fn chooses_by_the_pointer(&mut self, at: usize) {
        let place = self.seat.place();
        let Some(switching) = self
            .switching
            .as_mut()
            .filter(|switching| at < switching.latest_first.len())
        else {
            return;
        };

        switching.below_the_pointer = Some(at);

        if at != switching.at && switching.pointer_was_at != place {
            self.choose_the_switched(at);
        }
    }

    pub(super) fn icon_changed(&mut self, window: WindowId) {
        if self
            .switching
            .as_ref()
            .is_some_and(|switching| switching.latest_first.contains(&window))
        {
            self.tell_what_there_is_to_switch_to();
        }
    }

    fn tell_what_there_is_to_switch_to(&mut self) {
        let Some(switching) = &self.switching else {
            return;
        };

        self.to_be_listed.clone_from(&switching.latest_first);
        self.listed
            .retain(|(window, _)| switching.latest_first.contains(window));

        let room = self.screen_in_use().map_or(Size::default(), |screen| {
            screen.shown.scale.covered(self.free_on(screen).size)
        });

        for switcher in &self.switchers {
            for window in &switching.latest_first {
                let toplevel = self.toplevels.get(window);
                let (title, app_id) = toplevel
                    .map(|toplevel| {
                        let title = self.says_how_it_stands(*window, &toplevel.title);

                        (title, toplevel.app_id.clone())
                    })
                    .unwrap_or_default();

                switcher.window(title, app_id);

                if let Some(icon) = toplevel.and_then(|toplevel| toplevel.icon.as_ref()) {
                    if let Some(name) = &icon.name {
                        switcher.icon_name(name.clone());
                    }

                    if let Some(picture) = icon.best_for(SENT_ICON) {
                        match held(&picture) {
                            Ok(memory) => switcher.icon(
                                picture.size.width,
                                picture.size.height,
                                memory.as_fd(),
                                icon.is_a_last_resort.into(),
                            ),

                            Err(error) => tracing::warn!(
                                error = &error as &dyn std::error::Error,
                                "an icon could not be sent to the switcher"
                            ),
                        }
                    }
                }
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

        self.listed.clear();

        if takes_the_window {
            let chosen = switching.latest_first[switching.at];
            let head = self.desktop.head_of(chosen);
            let family = self
                .toplevels
                .keys()
                .copied()
                .filter(|window| self.desktop.head_of(*window) == head);

            self.moving.are_there_at_once(family);
            self.bring(chosen);
            self.turns_away_from_what_waits();
        }

        self.is_stale = true;
        self.focus();
        self.look_who_is_seen();
    }

    pub(super) fn windows_switched(&self) -> Option<(Vec<WindowId>, usize)> {
        let switching = self.switching.as_ref()?;

        Some((switching.latest_first.clone(), switching.at))
    }

    pub(super) fn takes_the_switched(&mut self, window: WindowId) {
        let Some(switching) = &mut self.switching else {
            return;
        };
        let Some(at) = switching
            .latest_first
            .iter()
            .position(|known| *known == window)
        else {
            return;
        };

        switching.at = at;
        self.stop_switching(true);
    }

    pub fn close_the_focused(&mut self) {
        if self.switching.is_some() {
            self.close_the_switched();
        } else if let Some(window) = self.desktop.focused().map(|window| window.id) {
            self.ask_to_close(window);
        }
    }

    pub(super) fn ask_to_close(&mut self, window: WindowId) {
        if let Some(toplevel) = self.toplevels.get(&window) {
            let surface = toplevel.surface;

            let is_silent = self.is_silent(window);

            if let Some(toplevel) = self.toplevels.get_mut(&window) {
                toplevel.is_asked_to_close = true;

                if !is_silent {
                    toplevel.ask_to_close();
                }
            }

            self.feel_the_pulse_unless_felt_within(Duration::ZERO, surface);
            self.ask_about_those_asked_to_close();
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
