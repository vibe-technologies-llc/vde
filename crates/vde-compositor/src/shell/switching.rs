use std::time::Duration;

use vde_config::Switcher;
use vde_core::{Edge, Point, Rect, Size};
use vde_protocol::server::vde_switching_v1::{self, VdeSwitchingV1};
use vde_wm::WindowId;
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle};

use super::{
    Piece, Placed, Round, Shell,
    board::{self, Board},
    overview::{Fill, Laid, Plate, clipped},
    surface::SurfaceId,
};

const LEFT: u16 = 0x110;
const MIDDLE: u16 = 0x112;
const SHADOW_OF_THE_SWITCHER: i32 = 22;
const SEEN_AT_LEAST: Duration = Duration::from_millis(150);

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
    screen: String,
    first_row: usize,
    began: Duration,
    pointer_was_at: Option<(f64, f64)>,
    pointed: Option<Pointed>,
    strides_again: Option<(Stride, Duration)>,
    scrolled_by: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pointed {
    at: usize,
    is_at_the_cross: bool,
}

#[derive(Debug)]
pub struct Lingering {
    switching: Switching,
    until: Duration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Switched {
    pub window: WindowId,
    pub frame: SurfaceId,
    pub title: String,
    pub desk: Option<u32>,
    pub is_put_away: bool,
}

#[derive(Clone, Debug)]
pub struct SeenSwitcher {
    pub board: Board,
    pub windows: Vec<Switched>,
    pub chosen: usize,
    pub pointed: Option<usize>,
    pub is_cross_pointed: bool,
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

        self.lingering = None;

        if latest_first.is_empty() {
            return;
        }

        self.switching = Some(Switching {
            latest_first,
            at: 0,
            only_of,
            screen: self.name_of_the_screen_in_use(),
            first_row: 0,
            began: self.now,
            pointer_was_at: self.seat.place(),
            pointed: None,
            strides_again: None,
            scrolled_by: 0.0,
        });

        if self.desktop.focused().is_some() {
            self.stride_along(is_backwards);
        } else {
            self.choose_the_switched(0);
        }

        self.focus();
        self.look_below_the_pointer(0);
        self.look_at_the_switched_below_the_pointer();
        self.look_who_is_seen();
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
            self.keep_the_chosen_in_sight();
        }
    }

    fn keep_the_chosen_in_sight(&mut self) {
        let first_row = self.board().map_or(0, |board| board.first_row);
        let Some(switching) = &mut self.switching else {
            return;
        };

        if switching.first_row != first_row {
            switching.first_row = first_row;
            self.look_who_is_seen();
        }
    }

    fn shown_switching(&self) -> Option<&Switching> {
        self.switching
            .as_ref()
            .or_else(|| Some(&self.lingering.as_ref()?.switching))
            .filter(|_| !self.is_locked())
    }

    pub(super) const fn has_a_switcher(&self) -> bool {
        self.switching.is_some() || self.lingering.is_some()
    }

    pub fn switches_by(&mut self, kind: Switcher) {
        if self.switched_by != kind {
            self.switched_by = kind;
            self.is_stale = true;
            self.ask_for_icons();
        }
    }

    fn board(&self) -> Option<Board> {
        let switching = self.shown_switching()?;
        let screen = self
            .screen_named(&switching.screen)
            .or_else(|| self.screen_in_use())?;
        let windows: Vec<Option<Size>> = switching
            .latest_first
            .iter()
            .map(|window| self.size_to_picture(*window))
            .collect();

        Some(Board::of(&board::Wished {
            kind: self.switched_by,
            room: self.free_on(screen),
            line: self.measured_by().plain.height.ceil() as i32,
            windows: &windows,
            chosen: switching.at,
            first_row: switching.first_row,
        }))
    }

    fn size_to_picture(&self, window: WindowId) -> Option<Size> {
        let window = self
            .desktop
            .window(window)
            .filter(|window| !self.is_minimized(window.id))?;

        self.where_a_window_lies(window)
            .map(|lies| lies.size)
            .filter(|size| size.width > 0 && size.height > 0)
    }

    fn is_minimized(&self, window: WindowId) -> bool {
        self.desktop
            .window(self.desktop.head_of(window))
            .is_some_and(|head| head.is_minimized)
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
        self.board()?.toward(self.switching.as_ref()?.at, edge)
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
        let Some(board) = self.board().filter(|_| self.switching.is_some()) else {
            self.stop_switching(true);
            return false;
        };

        self.look_at_the_switched_below_the_pointer();

        let pressed = self
            .switching
            .as_ref()
            .and_then(|switching| switching.pointed);
        let is_on_the_card = self
            .pointer()
            .is_some_and(|pointer| board.card.holds(pointer.at));

        match (code, pressed) {
            (LEFT, Some(pressed)) if pressed.is_at_the_cross => {
                self.ask_to_close_the_switched(pressed.at);
            }

            (LEFT, Some(pressed)) => {
                self.choose_the_switched(pressed.at);
                self.stop_switching(true);
            }

            (MIDDLE, Some(pressed)) => self.ask_to_close_the_switched(pressed.at),
            _ if is_on_the_card => {}
            _ => self.stop_switching(false),
        }

        true
    }

    fn ask_to_close_the_switched(&mut self, at: usize) {
        self.choose_the_switched(at);
        self.close_the_switched();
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

        let at = switching
            .latest_first
            .iter()
            .position(|window| *window == chosen)
            .unwrap_or_else(|| (switching.at - gone_before).min(switching.latest_first.len() - 1));

        self.choose_the_switched(at);
        self.look_at_the_switched_below_the_pointer();
        self.look_who_is_seen();
    }

    fn look_at_the_switched_below_the_pointer(&mut self) {
        let pointed = self.pointer().and_then(|pointer| {
            let board = self.board()?;
            let tile = board.below(pointer.at)?;

            Some(Pointed {
                at: tile.at,
                is_at_the_cross: tile
                    .shows
                    .is_some_and(|shows| shows.close.holds(pointer.at)),
            })
        });
        let Some(switching) = &mut self.switching else {
            return;
        };

        self.is_stale |= switching.pointed != pointed;
        switching.pointed = pointed;
    }

    pub(super) fn point_at_the_switched(&mut self) {
        self.look_at_the_switched_below_the_pointer();

        let place = self.seat.place();
        let Some(switching) = self
            .switching
            .as_mut()
            .filter(|switching| switching.pointer_was_at != place)
        else {
            return;
        };

        self.is_stale |= switching.pointer_was_at.take().is_some();

        if let Some(pointed) = switching
            .pointed
            .filter(|pointed| pointed.at != switching.at)
        {
            self.choose_the_switched(pointed.at);
        }
    }

    pub(super) fn is_over_the_switcher(&self) -> bool {
        self.switching.is_some()
            && self
                .board()
                .zip(self.pointer())
                .is_some_and(|(board, pointer)| board.card.holds(pointer.at))
    }

    pub fn stop_switching(&mut self, takes_the_window: bool) {
        let Some(switching) = self.switching.take() else {
            return;
        };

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
            self.linger(switching);
        }

        self.is_stale = true;
        self.focus();
        self.look_below_the_pointer(0);
        self.look_who_is_seen();
    }

    fn linger(&mut self, switching: Switching) {
        let until = switching.began + SEEN_AT_LEAST;

        self.lingering = (self.now < until).then_some(Lingering {
            switching: Switching {
                pointed: None,
                ..switching
            },
            until,
        });
    }

    pub(super) fn lingers_until(&self) -> Option<Duration> {
        self.lingering.as_ref().map(|lingering| lingering.until)
    }

    pub(super) fn linger_no_longer_when_due(&mut self) {
        let now = self.now;

        if self
            .lingering
            .take_if(|lingering| lingering.until <= now)
            .is_some()
        {
            self.is_stale = true;
            self.look_who_is_seen();
        }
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

    pub fn switcher(&self) -> Option<SeenSwitcher> {
        let switching = self.shown_switching()?;
        let board = self.board()?;
        let desk = self.desktop.shown_on(&switching.screen);
        let pointed = switching
            .pointed
            .filter(|_| switching.pointer_was_at.is_none());

        let windows = switching
            .latest_first
            .iter()
            .map(|window| self.switched(*window, desk))
            .collect::<Option<Vec<Switched>>>()?;

        Some(SeenSwitcher {
            board,
            windows,
            chosen: switching.at,
            pointed: pointed.map(|pointed| pointed.at),
            is_cross_pointed: pointed.is_some_and(|pointed| pointed.is_at_the_cross),
        })
    }

    fn switched(&self, window: WindowId, shown: u32) -> Option<Switched> {
        Some(Switched {
            window,
            frame: self.toplevels.get(&window)?.frame,
            title: self.title_told_of(window)?,
            desk: self.desktop.desk_of(window).filter(|desk| *desk != shown),
            is_put_away: self.size_to_picture(window).is_none(),
        })
    }

    pub fn title_of_frame(&self, frame: SurfaceId) -> Option<String> {
        self.title_told_of(self.window_framed_by(frame)?)
    }

    fn title_told_of(&self, window: WindowId) -> Option<String> {
        let toplevel = self.toplevels.get(&window)?;
        let title = if toplevel.title.trim().is_empty() {
            &toplevel.app_id
        } else {
            &toplevel.title
        };

        Some(self.says_how_it_stands(window, title))
    }

    pub(super) fn pictured_while_switching(&self) -> Vec<(WindowId, Rect)> {
        let (Some(switching), Some(board)) = (self.shown_switching(), self.board()) else {
            return Vec::new();
        };

        board
            .seen()
            .filter_map(|tile| Some((switching.latest_first[tile.at], tile.shows?.picture)))
            .filter(|(window, _)| self.size_to_picture(*window).is_some())
            .collect()
    }

    pub(super) fn screen_of_the_switcher(&self) -> Option<&str> {
        self.shown_switching()
            .map(|switching| switching.screen.as_str())
    }

    pub(super) fn lay_the_switcher(&self, laid: &mut Vec<Laid>) {
        let Some(board) = self.board() else {
            return;
        };

        laid.push(Laid::Plate(Plate {
            area: board.card.inset(-SHADOW_OF_THE_SWITCHER),
            fill: Fill::Switcher,
            opacity: 1.0,
        }));

        for (window, within) in self.pictured_while_switching() {
            self.lay_a_switched_window(window, within, laid);
        }
    }

    fn lay_a_switched_window(&self, window: WindowId, within: Rect, laid: &mut Vec<Laid>) {
        const CORNER: f32 = 5.0;

        let Some((window, lies)) = self
            .desktop
            .window(window)
            .and_then(|window| Some((window, self.where_a_window_lies(window)?)))
        else {
            return;
        };
        let goes = from_its_top(lies.size, within);

        laid.extend(
            self.pictures_of(window)
                .into_iter()
                .filter(|piece| {
                    matches!(
                        piece.piece,
                        Piece::Picture | Piece::Bar | Piece::Empty | Piece::Veil
                    )
                })
                .map(|piece| piece.carried(lies, goes))
                .filter_map(|piece| clipped(piece, within))
                .map(|piece| {
                    Laid::of(Placed {
                        round: Some(Round {
                            area: if piece.piece == Piece::Bar {
                                goes
                            } else {
                                within
                            },
                            corner: CORNER,
                        }),
                        is_a_miniature: true,
                        ..piece
                    })
                }),
        );
    }
}

fn from_its_top(size: Size, within: Rect) -> Rect {
    let share = |most: i32, length: i32| f64::from(most) / f64::from(length.max(1));
    let share = share(within.size.width, size.width).max(share(within.size.height, size.height));
    let long = |length: i32, least: i32| ((f64::from(length) * share).round() as i32).max(least);
    let size = Size {
        width: long(size.width, within.size.width),
        height: long(size.height, within.size.height),
    };

    Rect {
        origin: Point {
            x: within.origin.x + (within.size.width - size.width) / 2,
            y: within.origin.y,
        },
        size,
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
        _: &mut Self,
        _: &Client,
        _: &VdeSwitchingV1,
        _: vde_switching_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}
