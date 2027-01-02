use std::time::Duration;

use vde_core::{Point, Rect, Size};
use vde_input::Change;
use vde_protocol::server::vde_press_v1::{self, FindStatus, PressFailure, VdePressV1};
use vde_wm::{Placement, WindowId};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, WEnum, backend::ClientId};

use super::{
    Fill, Laid, Piece, Plate, Shell, Subject,
    letters::{LetterPool, alphabet_from, letter_of_code},
    seat::LEFT,
    surface::SurfaceId,
};

const RIGHT: u16 = 0x111;
const ESCAPE: u16 = 1;
const BACKSPACE: u16 = 14;
const MOST_EXTENT: i32 = 32_768;
const NOTICE_DURATION: Duration = Duration::from_millis(2200);
const FADE_DURATION: Duration = Duration::from_millis(90);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PressWord {
    NoControls,
    NoAccessibility,
    JustEnabled,
    Gone,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeenBadge {
    pub target: u32,
    pub area: Rect,
    pub label: String,
    pub typed_chars: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SeenPress {
    pub window: Rect,
    pub badges: Vec<SeenBadge>,
    pub notice: Option<PressWord>,
    pub opacity: f32,
}

#[derive(Debug)]
struct Active {
    request: u32,
    surface: SurfaceId,
    window: Option<WindowId>,
    origin: Point,
    bounds: Rect,
    is_x11: bool,
    pool: LetterPool,
    pending: Vec<(u32, Rect)>,
    typed: String,
    shown_at: Duration,
    awaiting_press: bool,
    finished_scan: bool,
}

#[derive(Clone, Copy, Debug)]
struct Notice {
    word: PressWord,
    window: Rect,
    shown_at: Duration,
}

#[derive(Debug)]
pub struct Press {
    listener: Option<VdePressV1>,
    enabled: bool,
    next_request: u32,
    active: Option<Active>,
    notice: Option<Notice>,
    swallowed: Vec<u16>,
}

impl Default for Press {
    fn default() -> Self {
        Self {
            listener: None,
            enabled: true,
            next_request: 1,
            active: None,
            notice: None,
            swallowed: Vec::new(),
        }
    }
}

impl Press {
    pub fn is_heard_by(&mut self, raw: VdePressV1) {
        self.listener = Some(raw);
    }

    pub const fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub const fn is_active(&self) -> bool {
        self.active.is_some()
    }
}

impl Shell {
    pub fn set_press_by_letters_enabled(&mut self, enabled: bool) {
        self.press.set_enabled(enabled);

        if !enabled {
            self.cancel_press_by_letters();
        }
    }

    pub const fn is_pressing_by_letters(&self) -> bool {
        self.press.is_active()
    }

    pub fn press_by_letters(&mut self, start_code: u16) {
        if self.press.is_active() {
            if start_code != 0 && !self.press.swallowed.contains(&start_code) {
                self.press.swallowed.push(start_code);
            }

            self.cancel_press_by_letters();
            return;
        }

        if !self.press.enabled || !self.can_start_press_by_letters() {
            return;
        }

        let Some((surface, window, pid, origin, bounds, is_x11)) = self.press_target_window()
        else {
            return;
        };

        let Some(listener) = self.press.listener.clone() else {
            self.show_press_notice(PressWord::NoAccessibility, bounds);
            return;
        };

        let request = self.press.next_request;

        self.press.next_request = self.press.next_request.wrapping_add(1).max(1);

        let alphabet = alphabet_from(self.seat.keys());

        if start_code != 0 && !self.press.swallowed.contains(&start_code) {
            self.press.swallowed.push(start_code);
        }

        self.press.notice = None;
        self.press.active = Some(Active {
            request,
            surface,
            window,
            origin,
            bounds,
            is_x11,
            pool: LetterPool::new(alphabet),
            pending: Vec::new(),
            typed: String::new(),
            shown_at: self.now,
            awaiting_press: false,
            finished_scan: false,
        });

        let (width, height) = self.query_size_for(surface, bounds.size, is_x11);

        listener.find(request, pid, width, height);
        self.is_stale = true;
    }

    pub fn cancel_press_by_letters(&mut self) {
        if let Some(active) = self.press.active.take() {
            if let Some(listener) = &self.press.listener {
                listener.cancel(active.request);
            }

            self.is_stale = true;
        }
    }

    pub fn check_press_state(&mut self) {
        if let Some(notice) = self.press.notice
            && self.now.saturating_sub(notice.shown_at) >= NOTICE_DURATION
        {
            self.press.notice = None;
            self.is_stale = true;
        }

        let Some(active) = &self.press.active else {
            return;
        };

        if !self.can_start_press_by_letters() {
            self.cancel_press_by_letters();
            return;
        }

        let still_same =
            self.press_target_window()
                .is_some_and(|(surface, window, _, origin, bounds, _)| {
                    surface == active.surface
                        && window == active.window
                        && origin == active.origin
                        && bounds == active.bounds
                });

        if !still_same {
            self.cancel_press_by_letters();
        }
    }

    pub fn heed_a_press_key(&mut self, code: u16, is_pressed: bool, time: u32) -> bool {
        if !self.press.is_active() {
            if !is_pressed && take_swallowed(&mut self.press.swallowed, code) {
                let changes = self.seat.keys_mut().heard(code, false);
                let mod_changes: Vec<Change> = changes
                    .into_iter()
                    .filter(|change| *change == Change::Modifiers)
                    .collect();

                if !mod_changes.is_empty() {
                    self.type_(mod_changes, time);
                }

                return true;
            }

            if is_pressed {
                take_swallowed(&mut self.press.swallowed, code);
            }

            return false;
        }

        self.check_press_state();

        if !self.press.is_active() {
            return self.heed_a_press_key(code, is_pressed, time);
        }

        let changes = self.seat.keys_mut().heard(code, is_pressed);

        if !is_pressed {
            let was_swallowed = take_swallowed(&mut self.press.swallowed, code);

            let forwarded: Vec<Change> = if was_swallowed {
                changes
                    .into_iter()
                    .filter(|change| *change == Change::Modifiers)
                    .collect()
            } else {
                changes
            };

            self.type_(forwarded, time);
            return true;
        }

        let mod_changes: Vec<Change> = changes
            .into_iter()
            .filter(|change| *change == Change::Modifiers)
            .collect();

        if !mod_changes.is_empty() {
            self.type_(mod_changes, time);
        }

        if !self.press.swallowed.contains(&code) {
            self.press.swallowed.push(code);
        }

        if code == ESCAPE {
            self.cancel_press_by_letters();
            return true;
        }

        let awaiting = self
            .press
            .active
            .as_ref()
            .is_some_and(|active| active.awaiting_press);

        if awaiting {
            return true;
        }

        if code == BACKSPACE {
            if let Some(active) = &mut self.press.active
                && active.typed.pop().is_some()
            {
                self.is_stale = true;
            }

            return true;
        }

        let Some(letter) = letter_of_code(self.seat.keys(), code) else {
            return true;
        };
        let is_secondary = self.seat.is_shift_held();

        let matched = {
            let Some(active) = &mut self.press.active else {
                return true;
            };
            let mut candidate = active.typed.clone();

            candidate.push(letter);

            if let Some(exact) = active
                .pool
                .assigned()
                .iter()
                .find(|entry| entry.label == candidate)
            {
                active.typed = candidate;
                active.awaiting_press = true;
                Some((active.request, exact.target))
            } else if active
                .pool
                .assigned()
                .iter()
                .any(|entry| entry.label.starts_with(&candidate))
            {
                active.typed = candidate;
                self.is_stale = true;
                None
            } else {
                None
            }
        };

        if let Some((request, target)) = matched {
            if let Some(listener) = &self.press.listener {
                listener.press(request, target, u32::from(is_secondary));
            } else {
                self.cancel_press_by_letters();
            }

            self.is_stale = true;
        }

        true
    }

    pub fn seen_press(&self) -> Option<SeenPress> {
        if let Some(active) = &self.press.active {
            let typed_chars = active.typed.chars().count();
            let badges: Vec<SeenBadge> = active
                .pool
                .assigned()
                .iter()
                .filter(|entry| entry.label.starts_with(&active.typed))
                .map(|entry| SeenBadge {
                    target: entry.target,
                    area: entry.area,
                    label: entry.label.clone(),
                    typed_chars,
                })
                .collect();

            if badges.is_empty() {
                return None;
            }

            let wished = self.moving.wished();
            let opacity = if !wished.is_on || wished.is_reduced() {
                1.0
            } else {
                (self.now.saturating_sub(active.shown_at).as_secs_f32()
                    / FADE_DURATION.as_secs_f32())
                .clamp(0.0, 1.0)
            };

            return Some(SeenPress {
                window: active.bounds,
                badges,
                notice: None,
                opacity,
            });
        }

        self.press.notice.map(|notice| SeenPress {
            window: notice.window,
            badges: Vec::new(),
            notice: Some(notice.word),
            opacity: 1.0,
        })
    }

    pub(super) fn lay_the_press(&self, laid: &mut Vec<Laid>) {
        if let Some(seen) = self.seen_press() {
            laid.push(Laid::Plate(Plate {
                area: seen.window,
                fill: Fill::Press,
                opacity: seen.opacity,
            }));
        }
    }

    fn can_start_press_by_letters(&self) -> bool {
        !self.is_out_of_reach()
            && !self.is_a_question_asked()
            && !self.is_a_secret_typed()
            && !self.is_seen_from_above()
            && !self.has_a_switcher()
            && !self.is_dragging()
    }

    fn press_target_window(&self) -> Option<(SurfaceId, Option<WindowId>, i32, Point, Rect, bool)> {
        let surface = self.seat.typed_into?;
        let root = self.root_of(surface);

        if let Some(window_id) = self.window_of(root) {
            let raw = &self.surfaces.get(&root)?.raw;
            let is_x11 = self.x11.is_of_the_server(raw);
            let owner = if is_x11 {
                self.x11.process_of(window_id)?
            } else {
                self.process_of(root)?
            };
            let window = self.desktop.window(window_id)?;
            let toplevel = self.toplevels.get(&window_id)?;
            let whole = self.where_a_window_lies(window)?;

            let lies = (window.placement == Placement::Arranged)
                .then(|| self.area_of_window(window))
                .filter(|place| !place.contains(&whole))
                .and_then(|place| whole.shared_with(&place))
                .unwrap_or(whole);
            let picture = Rect {
                origin: self.picture_stays_at(window, whole),
                size: self.size_drawn(toplevel).unwrap_or(whole.size),
            };

            let bounds = picture.shared_with(&lies)?;

            return Some((
                surface,
                Some(window_id),
                owner,
                picture.origin,
                bounds,
                is_x11,
            ));
        }

        let owner = self.process_of(surface)?;
        let area = self
            .placed_of(Subject::AllAtRest)
            .into_iter()
            .find(|placed| placed.surface == surface && placed.piece == Piece::Picture)?
            .area;

        Some((surface, None, owner, area.origin, area, false))
    }

    fn query_size_for(&self, surface: SurfaceId, size: Size, is_x11: bool) -> (i32, i32) {
        if !is_x11 {
            return (size.width, size.height);
        }

        let root = self.root_of(surface);
        let density = self
            .surfaces
            .get(&root)
            .map(|entry| self.x11.density_for(&entry.raw));

        match density {
            Some(density) => {
                let pixels = density.size_in_pixels(size);

                (pixels.width, pixels.height)
            }

            None => (size.width, size.height),
        }
    }

    fn place_target(
        &self,
        active: &Active,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> Option<Rect> {
        let is_valid = width > 0
            && height > 0
            && (-MOST_EXTENT..=MOST_EXTENT).contains(&x)
            && (-MOST_EXTENT..=MOST_EXTENT).contains(&y)
            && width <= MOST_EXTENT
            && height <= MOST_EXTENT;

        if !is_valid {
            return None;
        }

        let relative = if active.is_x11 {
            let root = self.root_of(active.surface);
            let density = self
                .surfaces
                .get(&root)
                .map(|entry| self.x11.density_for(&entry.raw));

            match density {
                Some(density) => density.within(Rect::new(x, y, width, height)),
                None => Rect::new(x, y, width, height),
            }
        } else {
            Rect::new(x, y, width, height)
        };

        let left = active.origin.x.checked_add(relative.origin.x)?;
        let top = active.origin.y.checked_add(relative.origin.y)?;

        let on_screen = Rect::new(left, top, relative.size.width, relative.size.height);
        let cut = on_screen.shared_with(&active.bounds)?;

        (cut.size.width >= 2 && cut.size.height >= 2).then_some(cut)
    }

    fn show_press_notice(&mut self, word: PressWord, window: Rect) {
        self.press.notice = Some(Notice {
            word,
            window,
            shown_at: self.now,
        });
        self.is_stale = true;
    }

    fn handle_press_click(
        &mut self,
        request: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        is_secondary: bool,
    ) {
        self.check_press_state();

        let Some(active) = self.press.active.as_ref().filter(|a| a.request == request) else {
            return;
        };
        let bounds = active.bounds;
        let Some(rect) = self.place_target(active, x, y, width, height) else {
            self.press.active = None;
            self.show_press_notice(PressWord::Gone, bounds);
            return;
        };

        self.press.active = None;
        self.is_stale = true;

        let cx = f64::from(rect.origin.x) + f64::from(rect.size.width) / 2.0;
        let cy = f64::from(rect.origin.y) + f64::from(rect.size.height) / 2.0;
        let time = self.now.as_millis() as u32;
        let button = if is_secondary { RIGHT } else { LEFT };

        self.point_at((cx, cy), time);
        self.click(button, true, time);
        self.click(button, false, time);
    }
}

fn take_swallowed(swallowed: &mut Vec<u16>, code: u16) -> bool {
    if let Some(pos) = swallowed.iter().position(|&known| known == code) {
        swallowed.swap_remove(pos);
        true
    } else {
        false
    }
}

impl Dispatch<VdePressV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &VdePressV1,
        request: vde_press_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let is_the_listener = shell
            .press
            .listener
            .as_ref()
            .is_some_and(|listener| *listener == *raw);

        if !is_the_listener {
            return;
        }

        match request {
            vde_press_v1::Request::Target {
                request,
                target,
                x,
                y,
                width,
                height,
            } => {
                let area = shell
                    .press
                    .active
                    .as_ref()
                    .filter(|a| a.request == request)
                    .and_then(|active| shell.place_target(active, x, y, width, height));

                if let (Some(active), Some(area)) = (shell.press.active.as_mut(), area)
                    && active.request == request
                {
                    active.pending.push((target, area));
                }
            }

            vde_press_v1::Request::Batch { request } => {
                if let Some(active) = shell.press.active.as_mut().filter(|a| a.request == request) {
                    let batch = std::mem::take(&mut active.pending);
                    let window = active.bounds;

                    active.pool.extend(&batch, window);
                    shell.is_stale = true;
                }
            }

            vde_press_v1::Request::Done { request, status } => {
                let Some(active) = shell.press.active.as_mut().filter(|a| a.request == request)
                else {
                    return;
                };

                if !active.pending.is_empty() {
                    let batch = std::mem::take(&mut active.pending);
                    let window = active.bounds;

                    active.pool.extend(&batch, window);
                }

                active.finished_scan = true;

                let is_empty = active.pool.assigned().is_empty();
                let bounds = active.bounds;

                if is_empty {
                    shell.press.active = None;

                    let word = match status {
                        WEnum::Value(FindStatus::NoAccessibility) => PressWord::NoAccessibility,
                        WEnum::Value(FindStatus::JustEnabled) => PressWord::JustEnabled,
                        _ => PressWord::NoControls,
                    };

                    shell.show_press_notice(word, bounds);
                } else {
                    shell.is_stale = true;
                }
            }

            vde_press_v1::Request::Pressed { request } => {
                if shell
                    .press
                    .active
                    .as_ref()
                    .is_some_and(|a| a.request == request)
                {
                    shell.press.active = None;
                    shell.is_stale = true;
                }
            }

            vde_press_v1::Request::Click {
                request,
                x,
                y,
                width,
                height,
                secondary,
            } => {
                shell.handle_press_click(request, x, y, width, height, secondary != 0);
            }

            vde_press_v1::Request::Failed { request, reason } => {
                if let Some(active) = shell.press.active.take_if(|a| a.request == request) {
                    let word = match reason {
                        WEnum::Value(PressFailure::Gone) => PressWord::Gone,
                        _ => PressWord::Failed,
                    };

                    shell.show_press_notice(word, active.bounds);
                }
            }

            vde_press_v1::Request::Destroy => {}
            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &VdePressV1, (): &()) {
        let is_the_listener = shell
            .press
            .listener
            .as_ref()
            .is_some_and(|listener| *listener == *raw);

        if is_the_listener {
            shell.press.listener = None;
            shell.press.active = None;
            shell.is_stale = true;
        }
    }
}
