use std::{
    fs::File,
    io,
    os::{
        fd::{AsFd, BorrowedFd},
        unix::fs::FileExt,
    },
    time::Duration,
};

use rustix::fs::{MemfdFlags, SealFlags, fcntl_add_seals, memfd_create};
use vde_core::{Key, Point, Rect, Size};
use vde_input::{Change, Drives, Gesture, Input, Keys, Lights, Modifiers};
use vde_wm::{Placement, Window, WindowId, with_its_bar_in_reach};
use wayland_protocols::{
    wp::{
        cursor_shape::v1::server::{
            wp_cursor_shape_device_v1::{self, Shape, WpCursorShapeDeviceV1},
            wp_cursor_shape_manager_v1::{self, WpCursorShapeManagerV1},
        },
        tablet::zv2::server::zwp_tablet_tool_v2::ZwpTabletToolV2,
    },
    xdg::shell::server::xdg_toplevel::ResizeEdge,
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum,
    backend::ClientId,
    protocol::{
        wl_keyboard::{self, KeyState, KeymapFormat, WlKeyboard},
        wl_pointer::{self, Axis, AxisRelativeDirection, AxisSource, ButtonState, WlPointer},
        wl_seat::{self, WlSeat},
    },
};

use super::{
    Piece, Placed, Shell,
    arranging::Held,
    offering::Audience,
    sharing::Lines,
    styles::Landed,
    surface::{Role, SurfaceId},
    window::Toplevel,
};

pub const LEFT: u16 = 0x110;

const ESCAPE: u16 = 1;
const SHIFT: u32 = 1;
const NAMED_SINCE: u32 = 2;
const REPEATS_SINCE: u32 = 4;
const UNTIL_THE_X_SERVER_HAS_HEARD: Duration = Duration::from_millis(20);
pub(super) const FRAMED_SINCE: u32 = 5;
pub(super) const FINE_SINCE: u32 = 8;
const DIRECTED_SINCE: u32 = 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Shape(Shape),
    Nothing,
    Surface { surface: SurfaceId, tip: Point },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pointer {
    pub at: Point,
    pub exactly_at: [f64; 2],
    pub is_where_the_input_said: bool,
    pub look: Look,
    pub larger_by: f64,
    pub rested: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grab {
    Moves {
        window: WindowId,
        from: Point,
        before: Point,
        started: Point,
        is_stuck: bool,
        is_from_a_tree: bool,
    },
    Resizes {
        window: WindowId,
        edges: Edges,
        from: Rect,
        started: Point,
    },
    Shares {
        window: WindowId,
        lines: Lines,
        from: Point,
        started: Point,
    },
    Branches {
        window: WindowId,
        held: [Option<Held>; 2],
        started: Point,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edges {
    pub top: bool,
    pub bottom: bool,
    pub left: bool,
    pub right: bool,
}

impl Look {
    pub const ARROW: Self = Self::Shape(Shape::Default);
}

impl Edges {
    const ALL: Self = Self {
        top: true,
        bottom: true,
        left: true,
        right: true,
    };

    const fn of(edge: ResizeEdge) -> Self {
        let edge = edge as u32;

        Self {
            top: edge & ResizeEdge::Top as u32 != 0,
            bottom: edge & ResizeEdge::Bottom as u32 != 0,
            left: edge & ResizeEdge::Left as u32 != 0,
            right: edge & ResizeEdge::Right as u32 != 0,
        }
    }

    fn resized(self, from: Rect, by: Point) -> Size {
        let grown = |length: i32, by: i32, is_first: bool, is_last: bool| {
            if is_last {
                length.saturating_add(by)
            } else if is_first {
                length.saturating_sub(by)
            } else {
                length
            }
        };

        Size {
            width: grown(from.size.width, by.x, self.left, self.right),
            height: grown(from.size.height, by.y, self.top, self.bottom),
        }
    }

    pub const fn origin(self, from: Rect, size: Size) -> Point {
        Point {
            x: if self.left {
                from.right().saturating_sub(size.width)
            } else {
                from.origin.x
            },
            y: if self.top {
                from.bottom().saturating_sub(size.height)
            } else {
                from.origin.y
            },
        }
    }
}

pub struct Seat {
    keys: Keys,
    keymap: File,
    layout_told: u32,
    pub(super) lingers_at: Option<SurfaceId>,
    keyboards: Vec<WlKeyboard>,
    pointers: Vec<WlPointer>,
    buttons: Vec<u16>,
    closes_a_menu_by: Option<u16>,
    place: Option<(f64, f64)>,
    pointed_to: Option<(f64, f64)>,
    said_by_the_input: Option<(f64, f64)>,
    pub(super) look: Look,
    pub(super) grab: Option<Grab>,
    pub line: Option<(WindowId, Lines)>,
    is_asleep: bool,
    is_hidden: bool,
    looks_again_at: Option<Duration>,
    repeats: (u32, u32),
    pub typed_into: Option<SurfaceId>,
    pub(super) wrote_at: Option<Duration>,
    pub pointed_at: Option<SurfaceId>,
}

impl Seat {
    pub const fn is_pressed(&self) -> bool {
        !self.buttons.is_empty()
    }

    pub const fn place(&self) -> Option<(f64, f64)> {
        self.place
    }

    pub(super) fn buttons(&self) -> &[u16] {
        &self.buttons
    }

    pub(super) const fn keys(&self) -> &Keys {
        &self.keys
    }

    pub(super) fn keys_mut(&mut self) -> &mut Keys {
        &mut self.keys
    }

    pub(super) const fn repeats_after(&self) -> u32 {
        self.repeats.1
    }

    pub const fn put(&mut self, place: (f64, f64)) {
        self.place = Some(place);
    }

    fn is_where_the_input_said(&self) -> bool {
        let pixel = |(x, y): (f64, f64)| (x.floor(), y.floor());

        self.place.map(pixel) == self.said_by_the_input.map(pixel)
    }

    pub fn is_held_by_hand(&mut self) {
        self.buttons.push(LEFT);
    }

    pub fn modifiers(&self) -> u32 {
        self.keys.modifiers().pressed
    }

    pub(super) fn is_shift_held(&self) -> bool {
        self.modifiers() & SHIFT != 0
    }

    pub(super) fn writes_a_letter(&self, code: u16) -> bool {
        self.written_by(code).is_some_and(char::is_alphanumeric)
    }

    fn written_by(&self, code: u16) -> Option<char> {
        let held = self.held_modifiers();
        let (_, letter) = self.keys.symbol_of(code, held.pressed | held.locked);

        char::from_u32(letter).filter(|letter| held.pressed & !SHIFT == 0 && *letter != '\0')
    }

    fn keeps_writing(&self, code: u16) -> Option<bool> {
        const SHIFTS: [u16; 2] = [42, 54];
        const BACKSPACE: u16 = 14;

        (!SHIFTS.contains(&code)).then(|| {
            code == BACKSPACE
                || self
                    .written_by(code)
                    .is_some_and(|letter| !letter.is_control())
        })
    }

    pub(super) const fn held_modifiers(&self) -> Modifiers {
        self.keys.modifiers()
    }

    pub(super) fn keymap_text(&self) -> &str {
        self.keys.keymap()
    }

    pub(super) fn keymap(&self) -> (BorrowedFd<'_>, u32) {
        (self.keymap.as_fd(), self.keys.keymap().len() as u32 + 1)
    }

    pub(super) const fn repeating(&self) -> (u32, u32) {
        self.repeats
    }

    pub fn with(keys: Keys) -> io::Result<Self> {
        Ok(Self {
            keymap: sealed(keys.keymap().as_bytes())?,
            layout_told: 0,
            lingers_at: None,
            keys,
            keyboards: Vec::new(),
            pointers: Vec::new(),
            buttons: Vec::new(),
            closes_a_menu_by: None,
            place: None,
            pointed_to: None,
            said_by_the_input: None,
            look: Look::ARROW,
            grab: None,
            line: None,
            is_asleep: false,
            is_hidden: false,
            looks_again_at: None,
            repeats: (25, 600),
            typed_into: None,
            wrote_at: None,
            pointed_at: None,
        })
    }
}

pub(super) fn sealed(text: &[u8]) -> io::Result<File> {
    let keymap = File::from(memfd_create(
        "keymap",
        MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING,
    )?);

    keymap.write_all_at(text, 0)?;
    keymap.write_all_at(&[0], text.len() as u64)?;
    fcntl_add_seals(
        &keymap,
        SealFlags::SHRINK | SealFlags::GROW | SealFlags::WRITE | SealFlags::SEAL,
    )?;
    Ok(keymap)
}

fn place_in(area: Rect, (across, down): (f64, f64)) -> (f64, f64) {
    (
        f64::from(area.origin.x) + across * f64::from(area.size.width),
        f64::from(area.origin.y) + down * f64::from(area.size.height),
    )
}

const fn source_of(by: Drives) -> AxisSource {
    match by {
        Drives::Fingers => AxisSource::Finger,
        Drives::Button => AxisSource::Continuous,
    }
}

pub(super) const fn edges_beside(at: Point, area: Rect, lines: Lines) -> Edges {
    let is_right = at.x - area.origin.x >= area.size.width / 2;
    let is_low = at.y - area.origin.y >= area.size.height / 2;

    Edges {
        top: lines.level && !is_low,
        bottom: lines.level && is_low,
        left: lines.upright && !is_right,
        right: lines.upright && is_right,
    }
}

fn corner_near(at: Point, area: Rect) -> Edges {
    let is_past_the_middle =
        |at: i32, start: i32, size: i32| i64::from(at - start) * 2 >= i64::from(size);
    let is_right = is_past_the_middle(at.x, area.origin.x, area.size.width);
    let is_low = is_past_the_middle(at.y, area.origin.y, area.size.height);

    Edges {
        top: !is_low,
        bottom: is_low,
        left: !is_right,
        right: is_right,
    }
}

impl Shell {
    pub fn type_with(&mut self, keys: Keys) -> io::Result<()> {
        self.let_go_of_keys();
        self.seat.keymap = sealed(keys.keymap().as_bytes())?;
        self.seat.keys = keys;
        self.recompile_macros();
        self.every_keyboard_has_its_own_keys();

        for keyboard in &self.seat.keyboards {
            self.tell_the_keymap(keyboard);
        }

        self.tell_the_grab_the_keymap();
        self.tell_the_remotes_of_the_desk();
        self.tell_the_hands_the_keymap();
        self.tell_the_takers_of_the_desk();

        self.type_(vec![Change::Modifiers], 0);
        Ok(())
    }

    pub fn repeats(&mut self, repeats: (u32, u32)) {
        if self.seat.repeats == repeats {
            return;
        }

        self.seat.repeats = repeats;

        for keyboard in &self.seat.keyboards {
            self.tell_how_it_repeats(keyboard);
        }

        self.tell_the_grab_how_it_repeats();
    }

    fn tell_how_it_repeats(&self, keyboard: &WlKeyboard) {
        let (a_second, after) = self.seat.repeats;

        if keyboard.version() >= REPEATS_SINCE {
            keyboard.repeat_info(a_second as i32, after as i32);
        }
    }

    pub const fn lights(&self) -> Lights {
        self.seat.keys.lights()
    }

    pub(super) fn tell_the_keymap(&self, keyboard: &WlKeyboard) {
        let (memory, size) = self.seat.keymap();

        keyboard.keymap(KeymapFormat::XkbV1, memory, size);
    }

    pub fn hear(&mut self, input: Input, at: Duration) {
        const A_NOTCH: f64 = 120.0;
        const AS_FAR_AS_A_NOTCH: f64 = 40.0;

        let time = at.as_millis() as u32;

        if let Input::MovedInAWindow(movement) = input {
            if let Some(input) = self.moved_from_a_window(movement) {
                self.hear(input, at);
            }

            return;
        }

        if let Input::Key {
            code,
            is_pressed: false,
        } = input
        {
            self.lets_go_of_the_walk(code);
            self.strides_no_further();
        }

        self.the_person_acts();

        if self.goes_elsewhere(input, at) {
            return;
        }

        if self.hear_for_macros(input) {
            return;
        }

        if let Input::Key {
            code,
            is_pressed: true,
        } = input
        {
            self.searches_from_above(code);
        }

        if self.is_typed_ahead(input, at) {
            return;
        }

        if !matches!(
            input,
            Input::Key { .. }
                | Input::Touch(_)
                | Input::Pad(_)
                | Input::Gesture(Gesture::HoldBegins { .. } | Gesture::HoldEnds { .. })
        ) {
            self.show_the_pointer();
        }

        if !matches!(
            input,
            Input::Key { .. }
                | Input::Touch(_)
                | Input::Pen(_)
                | Input::Pad(_)
                | Input::Gesture(Gesture::HoldBegins { .. } | Gesture::HoldEnds { .. })
        ) {
            self.take_the_pointer_from_the_pen();
        }

        match input {
            Input::Key { code, is_pressed } => {
                if !self.heed_a_press_key(code, is_pressed, time) {
                    self.heed_a_key(code, is_pressed, time);
                }
            }

            Input::Button { code, is_pressed } => {
                if is_pressed {
                    self.cancel_press_by_letters();
                }

                self.click(code, is_pressed, time);
            }

            Input::Moved { right, down, bare } => {
                self.move_by((right, down), bare, at);
                self.the_input_said(self.seat.place);
            }

            Input::PointedAt { across, down } => {
                if let Some(whole) = self.whole_desk() {
                    let place = place_in(whole, (across, down));

                    self.point_at_the_place(place, time);
                    self.the_input_said(Some(place));
                }
            }

            Input::PointedInAWindow(place) => {
                if let Some(place) = self.placed_from_a_window(place) {
                    self.point_at_the_place(place, time);
                    self.the_input_said(Some(place));
                }
            }

            Input::Scrolled {
                right,
                down,
                is_inverted,
            } => {
                self.cancel_press_by_letters();

                if self.is_switching() {
                    self.scroll_the_switched(f64::from(down) / A_NOTCH);
                } else if self.is_seen_from_above() && self.seat.pointed_at.is_none() {
                    self.scroll_the_desks(f64::from(down) / A_NOTCH);
                } else {
                    self.scroll((right, down), is_inverted, time);
                }
            }

            Input::Glided {
                right,
                down,
                by,
                is_inverted,
            } => {
                self.cancel_press_by_letters();

                if self.is_switching() {
                    self.scroll_the_switched(down / AS_FAR_AS_A_NOTCH);
                } else {
                    self.glide((right, down), by, is_inverted, time);
                }
            }

            Input::GlideEnds(by) => self.stop_gliding(by, time),
            Input::MovedInAWindow(_) => {}
            Input::Gesture(gesture) => self.gestured(gesture, time),

            Input::Touch(touch) => {
                self.cancel_press_by_letters();
                self.touched(touch, time);
            }

            Input::Pen(pen) => {
                self.cancel_press_by_letters();
                self.penned(pen);
            }

            Input::Pad(pad) => self.padded(pad),
        }

        self.the_person_writes_elsewhere(input);
        self.look_whether_the_pointer_rests(input);
    }

    pub(super) fn hears_a_key_for_elsewhere(&mut self, code: u16, is_pressed: bool) -> Vec<Change> {
        self.seat.keys.heard(code, is_pressed)
    }

    pub(super) fn forget_the_keys_held(&mut self) {
        self.seat.keys.let_go();
    }

    pub(super) fn heed_a_key(&mut self, code: u16, is_pressed: bool, time: u32) {
        if is_pressed {
            self.focus.keyed();
        }

        if let Some(surface) = self.seat.typed_into.filter(|_| is_pressed) {
            self.feel_the_pulse_of(surface);
        }

        if let Some(keeps_writing) = self.seat.keeps_writing(code).filter(|_| is_pressed) {
            self.seat.wrote_at = keeps_writing.then_some(self.now);
        }

        let mut changes = self.seat.keys.heard(code, is_pressed);

        if is_pressed && self.is_seen_from_above() && self.menu().is_none() {
            if self.seat.typed_into.is_none() {
                changes.retain(|change| *change == Change::Modifiers);
            }

            self.type_from_above(code);
        }

        if self.is_dragging() && !self.does_x11_hear_of_its_drag() {
            if code == ESCAPE && is_pressed {
                self.give_up_dragging();
                return;
            }

            self.agree_on_an_action();
            self.suggest_an_action_to_x11();
        }

        self.type_(changes, time);
    }

    pub(super) fn hide_the_pointer(&mut self) {
        if !self.seat.is_hidden {
            self.seat.is_hidden = true;
            self.has_the_pointer_moved = true;
            self.look_below_the_pointer(0);
        }
    }

    pub(super) fn show_the_pointer(&mut self) {
        if self.seat.is_hidden && !self.touches.is_steering() {
            self.seat.is_hidden = false;
            self.has_the_pointer_moved = true;
            self.look_below_the_pointer(0);
        }
    }

    pub(super) fn move_by(&mut self, by: (f64, f64), bare: (f64, f64), at: Duration) {
        self.take_the_pointer_from_the_pen();
        self.seat.pointed_to = None;
        self.moves_by(by, bare, at);

        if self.is_the_pointer_locked() {
            self.frame_the_pointers();
            return;
        }

        let before = self.seat.place;
        let (x, y) = before.unwrap_or_else(|| self.middle());

        self.point_at((x + by.0, y + by.1), at.as_millis() as u32);

        if self.seat.place != before {
            self.the_pointer_was_moved();
        }
    }

    pub(super) fn point_at_absolute(&mut self, area: Rect, at: (f64, f64), time: u32) {
        self.point_at_the_place(place_in(area, at), time);
    }

    fn the_input_said(&mut self, place: Option<(f64, f64)>) {
        let was_there = self.seat.is_where_the_input_said();

        self.seat.said_by_the_input = place;
        self.has_the_pointer_moved |= self.seat.is_where_the_input_said() != was_there;
    }

    pub(super) fn point_at_the_place(&mut self, place: (f64, f64), time: u32) {
        let before = self.seat.pointed_to.replace(place).unwrap_or(place);

        let by = (place.0 - before.0, place.1 - before.1);

        self.take_the_pointer_from_the_pen();
        self.moves_by(by, by, Duration::from_millis(u64::from(time)));

        if self.is_the_pointer_locked() {
            self.frame_the_pointers();
            return;
        }

        let stood = self.seat.place;

        self.point_at(place, time);

        if self.seat.place != stood {
            self.the_pointer_was_moved();
        }
    }

    pub(super) fn point_where_it_is(&mut self) {
        if let Some(place) = self.seat.place {
            self.point_at(place, 0);
        }
    }

    pub fn pointer(&self) -> Option<Pointer> {
        let (x, y) = self.seat.place?;

        (!self.seat.is_asleep).then_some(Pointer {
            at: Point {
                x: x as i32,
                y: y as i32,
            },
            exactly_at: [x, y],
            is_where_the_input_said: self.seat.is_where_the_input_said(),
            look: if self.seat.is_hidden || self.is_sent_elsewhere() {
                Look::Nothing
            } else if self.is_hidden_by_who_may_not_lock_it() {
                Look::ARROW
            } else {
                self.seat.look
            },
            larger_by: self.pointer_is_larger_by(),
            rested: self.share_of_the_rest(),
        })
    }

    pub fn sleep(&mut self) {
        self.stop_macros_and_clear_triggers();
        self.let_go_of_what_remotes_hold();
        self.stop_gesturing();
        self.lift_every_finger();
        self.lift_every_pen();
        self.stop_switching(true);
        self.forget_what_was_typed_ahead();
        self.let_go_of_asked_keys();
        self.let_go_of_the_read_keys();

        let changes = self.seat.keys.let_go();

        self.type_(changes, 0);
        self.stop_dragging();
        self.seat.is_asleep = true;
        self.seat.buttons.clear();
        self.drop_the_grab();
        self.focus();
        self.look_below_the_pointer(0);
        self.look_who_is_seen();
    }

    pub fn wake(&mut self) {
        self.pulses.wait_anew(self.now);
        self.seat.is_asleep = false;
        self.is_stale = true;
        self.focus();
        self.look_below_the_pointer(0);
        self.look_who_is_seen();
    }

    pub fn let_go_of_keys(&mut self) {
        self.stop_macros_and_clear_triggers();
        self.bring_the_input_back();
        self.let_go_of_what_remotes_hold();
        self.stop_gesturing();
        self.lift_every_finger();
        self.stop_switching(true);
        self.forget_what_was_typed_ahead();
        self.let_go_of_asked_keys();
        self.let_go_of_the_read_keys();

        let changes = self.seat.keys.let_go();

        self.type_(changes, 0);
    }

    pub(super) fn focus(&mut self) {
        self.heed_the_gates_of_remotes();
        self.dismiss_strays();

        let is_awake = !self.seat.is_asleep && !self.is_locked();
        let window = self
            .desktop
            .focused()
            .filter(|window| is_awake && !self.is_veiled(window.id))
            .and_then(|window| self.toplevels.get(&window.id))
            .map(|toplevel| toplevel.surface);
        let cover = self.cover_that_grabbed_the_keys().filter(|_| is_awake);
        let overlay = self.overlay().filter(|_| !self.seat.is_asleep);

        let wanted = self
            .menu()
            .filter(|_| !self.is_locked())
            .map(|menu| menu.surface)
            .or_else(|| {
                overlay
                    .or(cover)
                    .or(window)
                    .filter(|_| !self.is_seen_from_above())
            })
            .filter(|_| self.switching.is_none())
            .filter(|_| !self.is_sent_elsewhere());

        if wanted == self.seat.typed_into {
            self.write_where_it_is_typed();
            self.focus_the_pads();
            self.types_what_waited();
            return;
        }

        self.focus_changed_for_macros();

        let serial = self.next_serial();

        if let Some(before) = self
            .seat
            .typed_into
            .take()
            .and_then(|id| self.surfaces.get(&id))
        {
            for keyboard in self.keyboards_of(&before.raw) {
                keyboard.leave(serial, &before.raw);
            }
        }

        self.seat.typed_into = wanted;
        self.focus.forget_the_report();
        self.check_press_state();

        if let Some(wanted) = wanted {
            self.gives_all_keys_to(wanted);
        }

        self.offer_what_was_copied();

        if let Some(now) = wanted.and_then(|id| self.surfaces.get(&id)) {
            for keyboard in self.keyboards_of(&now.raw) {
                self.enter(keyboard, serial);
            }
        }

        self.write_where_it_is_typed();
        self.give_the_pointer_to_who_has_the_keys();
        self.paste_where_it_is_typed();
        self.focus_the_pads();
        self.heed_the_gates_of_remotes();
        self.types_what_waited();
    }

    pub(super) fn code_of(&self, key: Key) -> Option<u16> {
        self.seat.keys.code_of(key)
    }

    pub(super) fn strike(&mut self, held: &[u16], code: u16) {
        let strokes = held
            .iter()
            .map(|held| (*held, true))
            .chain([(code, true), (code, false)])
            .chain(held.iter().rev().map(|held| (*held, false)));

        for (code, is_pressed) in strokes {
            let changes = self.seat.keys.heard(code, is_pressed);

            self.type_into_the_window(changes, self.now.as_millis() as u32);
        }
    }

    pub(super) const fn typed_into(&self) -> Option<SurfaceId> {
        self.seat.typed_into
    }

    pub(super) fn is_led_by_hand(&self, window: WindowId) -> bool {
        let is_grabbed = match self.seat.grab {
            None => false,

            Some(
                Grab::Moves {
                    window: grabbed, ..
                }
                | Grab::Resizes {
                    window: grabbed, ..
                },
            ) => grabbed == window,

            Some(
                Grab::Shares {
                    window: grabbed, ..
                }
                | Grab::Branches {
                    window: grabbed, ..
                },
            ) => self.shares_the_line_with(grabbed, window),
        };

        is_grabbed || self.is_dragging()
    }

    pub(super) const fn grabs(&self) -> Option<Grab> {
        self.seat.grab
    }

    pub(super) fn holds_the_key(&self, code: u16) -> bool {
        self.seat.keys.held().contains(&code.into())
    }

    pub(super) const fn is_asleep(&self) -> bool {
        self.seat.is_asleep
    }

    pub(super) fn is_without(&mut self, surface: SurfaceId) {
        self.is_touched_without(surface);

        if self.seat.typed_into == Some(surface) {
            self.seat.typed_into = None;
            self.focus();
        }

        if self.seat.pointed_at == Some(surface) {
            self.seat.pointed_at = None;
            self.seat.look = Look::ARROW;
        }
    }

    pub(super) fn look_below_the_pointer(&mut self, time: u32) -> Option<Placed> {
        self.seat.looks_again_at = None;
        self.look_at_the_panels();

        let is_taken = self.seat.grab.is_some() || self.is_dragging() && !self.is_x11_dragging();

        if self.seat.is_pressed() && !is_taken {
            return None;
        }

        let place = self
            .seat
            .place
            .filter(|_| !self.seat.is_asleep && !is_taken)
            .filter(|_| !self.seat.is_hidden || self.touches.is_steering())
            .filter(|_| !self.is_sent_elsewhere() || self.touches.is_steering())
            .filter(|_| !self.tablets.leads_a_program());
        let is_at_a_control = self.look_at_the_controls(place);

        let place = place.filter(|_| !is_at_a_control);
        let is_at_another_line = !is_taken && self.look_at_the_line(place);
        let found = place
            .filter(|_| self.seat.line.is_none() && !self.is_over_the_switcher())
            .and_then(|place| self.below(place))
            .filter(|found| !self.is_kept_out_by_a_menu(found.surface));
        let below = self
            .what_locks_the_pointer()
            .filter(|_| !self.seat.is_asleep && !is_taken)
            .or(found.map(|found| found.surface));

        if below == self.seat.pointed_at {
            if is_at_another_line {
                self.look_as_the_line_wants();
            }

            return found;
        }

        let serial = self.next_serial();

        if let Some(before) = self
            .seat
            .pointed_at
            .take()
            .and_then(|id| self.surfaces.get(&id))
        {
            for pointer in self.pointers_of(&before.raw) {
                pointer.leave(serial, &before.raw);
                finish(pointer);
            }
        }

        self.seat.pointed_at = below;
        self.seat.lingers_at = below.and_then(|below| self.edge_in_use_below(below));
        self.seat.look = Look::ARROW;
        self.is_stale = true;

        if let Some(now) = below.and_then(|id| self.surfaces.get(&id)) {
            let (x, y) = self.place_within_what_was_found(below, found);

            for pointer in self.pointers_of(&now.raw) {
                pointer.enter(serial, &now.raw, x, y);
                pointer.motion(time, x, y);
                finish(pointer);
            }
        }

        self.look_as_the_line_wants();
        self.look_at_the_frame();
        self.hold_the_pointer();
        self.keys_follow_to_the_part_in_use();
        found
    }

    fn look_at_the_line(&mut self, place: Option<(f64, f64)>) -> bool {
        let line = place
            .filter(|_| !self.is_the_pointer_locked())
            .and_then(|(x, y)| {
                self.line_below(Point {
                    x: x.floor() as i32,
                    y: y.floor() as i32,
                })
            });

        let is_another = std::mem::replace(&mut self.seat.line, line) != line;

        self.is_stale |= is_another;
        is_another
    }

    fn look_as_the_line_wants(&mut self) {
        if let Some((_, lines)) = self.seat.line {
            self.seat.look = Look::Shape(lines.shape());
        } else if self.seat.pointed_at.is_none() && self.seat.grab.is_none() {
            self.seat.look = Look::ARROW;
        }

        self.has_the_pointer_moved = true;
    }

    fn press_the_line(&mut self, code: u16) -> bool {
        const LEFT: u16 = 0x110;

        let Some((window, lines)) = self.seat.line else {
            return false;
        };
        let Some(at) = self.pointer().map(|pointer| pointer.at) else {
            return false;
        };

        let branches = self
            .desktop
            .window(window)
            .filter(|known| known.placement == Placement::Arranged)
            .map(|known| edges_beside(at, self.area_of_window(known), lines));

        match (code, self.is_clicked_again(window), branches) {
            (LEFT, true, Some(edges)) => self.halve_the_branches(window, edges),
            (LEFT, false, Some(edges)) => self.hold_the_branches(window, edges, at),
            (LEFT, true, None) => self.lay_the_line_in_the_middle(window, lines),
            (LEFT, false, None) => self.hold_the_line(window, lines, at),
            _ => {}
        }

        true
    }

    fn press_the_desktop(&self, code: u16) {
        const RIGHT: u16 = 0x111;

        let is_bare = self
            .seat
            .pointed_at
            .is_none_or(|surface| self.is_our_wallpaper(surface));

        if code == RIGHT && is_bare {
            self.show_the_menu_of_the_desktop();
        }
    }

    pub(super) fn begin_to_move(&mut self, window: WindowId) {
        let Some((started, known)) = self.grabbed(window) else {
            return;
        };

        if let Some(toplevel) = self.toplevels.get_mut(&window) {
            toplevel.held = None;
        }

        self.seat.grab = Some(Grab::Moves {
            window,
            from: known.floating.origin,
            before: known.floating.origin,
            started,
            is_stuck: known.placement != Placement::Floating,
            is_from_a_tree: false,
        });
        self.look_below_the_pointer(0);
    }

    pub(super) fn begin_to_resize(&mut self, window: WindowId, edge: WEnum<ResizeEdge>) {
        if let WEnum::Value(edge) = edge {
            self.resize_by(window, Edges::of(edge));
        }
    }

    pub(super) fn resize_by(&mut self, window: WindowId, edges: Edges) {
        let Some((started, known)) = self.grabbed(window) else {
            return;
        };

        if known.placement == Placement::Arranged {
            self.hold_the_branches(window, edges, started);
            return;
        }

        let lines = match known.placement {
            Placement::Tiled(tile) => Lines::held_by(edges, tile),
            _ => None,
        };

        if let Some(lines) = lines {
            self.hold_the_line(window, lines, started);
            return;
        }

        let floating = match known.placement {
            Placement::Floating => known.floating,
            Placement::Tiled(_) => self.area_of_window(&known),
            Placement::Arranged | Placement::Maximized | Placement::Fullscreen => return,
        };

        if known.placement != Placement::Floating {
            self.desktop.lies_at(window, floating);
            self.lies_now(window, Placement::Floating);
        }

        if let Some(toplevel) = self.toplevels.get_mut(&window) {
            toplevel.held = Some((edges, floating));
            toplevel.is_resized = true;
        }

        self.seat.grab = Some(Grab::Resizes {
            window,
            edges,
            from: floating,
            started,
        });
        self.look_below_the_pointer(0);
        self.seat.look = Look::Shape(edges.shape());
        self.tell_windows();
    }

    fn grabbed(&mut self, window: WindowId) -> Option<(Point, Window)> {
        let is_of_it = |shell: &Self, surface| shell.window_of(surface) == Some(window);
        let touched = self.steer_with_the_finger_on(is_of_it);

        self.steer_with_the_pen_on(is_of_it);

        let pressed = touched.or(self.seat.pointed_at)?;
        let is_held = !self.seat.buttons.is_empty() && self.window_of(pressed) == Some(window);
        let started = self.pointer().filter(|_| is_held)?.at;
        let known = self.desktop.window(window)?;

        (known.placement != Placement::Fullscreen).then_some((started, *known))
    }

    pub(super) fn let_go_of(&mut self, window: WindowId) {
        let is_grabbed = matches!(
            self.seat.grab,
            Some(
                Grab::Moves { window: grabbed, .. }
                | Grab::Resizes { window: grabbed, .. }
                | Grab::Shares { window: grabbed, .. }
                | Grab::Branches { window: grabbed, .. }
            ) if grabbed == window
        );

        if is_grabbed {
            self.drop_the_grab();
        }
    }

    pub(super) fn let_go_of_the_pointer(&mut self) {
        self.seat.buttons.clear();
        self.drop_the_grab();
    }

    fn let_it_land(&mut self) {
        if let Some(Grab::Moves {
            window,
            before,
            is_stuck: false,
            ..
        }) = self
            .seat
            .grab
            .take_if(|grab| matches!(grab, Grab::Moves { .. }))
        {
            self.land(window, before);
            self.keeps_its_bar_in_reach(window);
            self.tell_the_watchers();
        }
    }

    pub(super) fn keeps_its_bar_in_reach(&mut self, window: WindowId) {
        let Some(known) = self
            .desktop
            .window(window)
            .copied()
            .filter(|known| known.placement == Placement::Floating)
        else {
            return;
        };
        let Some(free) = self
            .screen_below(known.floating)
            .map(|screen| self.free_on(screen))
        else {
            return;
        };
        let rooms: Vec<Rect> = self
            .screens
            .iter()
            .map(|screen| self.free_on(screen))
            .collect();

        let origin = with_its_bar_in_reach(known.floating, self.bar_of(window), free, &rooms);

        if origin == known.floating.origin {
            return;
        }

        self.desktop.lies_at(
            window,
            Rect {
                origin,
                ..known.floating
            },
        );
        self.moving.is_put_back(window);
        self.is_stale = true;
        self.tell(window);
        self.tell_the_watchers();
        self.look_who_is_seen();
    }

    fn bar_of(&self, window: WindowId) -> i32 {
        match self.toplevels.get(&window).map_or(0, Toplevel::bar) {
            0 => self.height_of_a_bar(),
            bar => bar,
        }
    }

    fn below_the_top(&self, edges: Edges, from: Rect, size: Size) -> Size {
        let room = self
            .screen_below(from)
            .map(|screen| from.bottom() - self.free_on(screen).origin.y)
            .filter(|room| edges.top && *room > 0);

        Size {
            height: room.map_or(size.height, |room| size.height.min(room)),
            ..size
        }
    }

    fn drop_the_grab(&mut self) {
        self.puts_the_prompt_down();
        self.puts_the_keyboard_down();
        self.landing = None;
        self.stop_indicating(Landed::Elsewhere);

        match self.seat.grab.take() {
            None => {}

            Some(Grab::Moves { window, .. }) => {
                self.keeps_its_bar_in_reach(window);
                self.tell_the_watchers();
            }

            Some(Grab::Resizes { window, .. }) => {
                self.seat.look = Look::ARROW;

                if let Some(toplevel) = self.toplevels.get_mut(&window) {
                    toplevel.is_resized = false;
                    self.tell_windows();
                }
            }

            Some(Grab::Shares { window, .. } | Grab::Branches { window, .. }) => {
                self.seat.look = Look::ARROW;
                self.seat.line = None;
                self.are_resized_together(window, false);
                self.tell_windows();
                self.look_who_is_seen();
            }
        }

        self.adjust_popups();
    }

    pub(super) fn use_the_layout(&mut self, layout: u32) {
        let changes = self.seat.keys.use_the_layout(layout);

        self.type_(changes, 0);
    }

    pub(super) fn type_(&mut self, changes: Vec<Change>, time: u32) {
        let layout = self.seat.keys.modifiers().group;

        if layout != self.seat.layout_told {
            self.seat.layout_told = layout;
            self.tell_the_watchers();
        }

        self.tell_the_hands_the_layout();

        let changes = self.let_the_method_have(changes, time);

        self.type_into_the_window(changes, time);
    }

    fn type_into_the_window(&mut self, changes: Vec<Change>, time: u32) {
        if changes.is_empty() {
            return;
        }

        if let Some(typed_into) = self.seat.typed_into {
            self.take_the_keys_back(typed_into);
        }

        let serial = self.next_serial();
        let escape = self.code_of(Key::Escape).map(u32::from);
        let presses_more_than_escape = changes.iter().any(|change| {
            matches!(*change, Change::Key { code, is_pressed: true } if Some(code) != escape)
        });
        let is_too_soon = presses_more_than_escape
            && self
                .seat
                .typed_into
                .is_some_and(|typed_into| self.holds_off_a_press(typed_into));
        let Some(focused) = self.seat.typed_into.and_then(|id| self.surfaces.get(&id)) else {
            return;
        };
        let modifiers = self.seat.keys.modifiers();

        let is_withheld = |change: &&Change| {
            matches!(
                **change,
                Change::Key { code, is_pressed: true } if is_too_soon && Some(code) != escape
            )
        };

        for keyboard in self.keyboards_of(&focused.raw) {
            for change in changes.iter().filter(|change| !is_withheld(change)) {
                match *change {
                    Change::Key { code, is_pressed } => keyboard.key(
                        serial,
                        time,
                        code,
                        if is_pressed {
                            KeyState::Pressed
                        } else {
                            KeyState::Released
                        },
                    ),
                    Change::Modifiers => keyboard.modifiers(
                        serial,
                        modifiers.pressed,
                        modifiers.latched,
                        modifiers.locked,
                        modifiers.group,
                    ),
                }
            }
        }
    }

    fn enter(&self, keyboard: &WlKeyboard, serial: u32) {
        let Some(focused) = self.seat.typed_into.and_then(|id| self.surfaces.get(&id)) else {
            return;
        };
        let modifiers = self.seat.keys.modifiers();
        let held = self
            .seat
            .keys
            .held()
            .iter()
            .filter(|code| !self.is_taken_by_the_grab(**code))
            .flat_map(|code| code.to_ne_bytes())
            .collect();

        keyboard.enter(serial, &focused.raw, held);
        keyboard.modifiers(
            serial,
            modifiers.pressed,
            modifiers.latched,
            modifiers.locked,
            modifiers.group,
        );
    }

    pub(super) fn shift_the_look(&mut self, of: SurfaceId, by: Point) {
        if let Look::Surface { surface, tip } = &mut self.seat.look
            && *surface == of
        {
            tip.x = tip.x.saturating_sub(by.x);
            tip.y = tip.y.saturating_sub(by.y);
        }

        self.shift_the_looks_of_the_tools(of, by);
    }

    fn click_while_dragging(&mut self, code: u16, is_pressed: bool, time: u32) {
        if is_pressed {
            self.seat.buttons.push(code);
            return;
        }

        self.seat.buttons.retain(|button| *button != code);

        if !self.seat.is_pressed() {
            self.drop_what_is_dragged();
            self.look_below_the_pointer(time);
        }
    }

    pub(super) fn click(&mut self, code: u16, is_pressed: bool, time: u32) {
        if is_pressed {
            self.focus.clicked(self.now);
        }

        if self.is_dragging() && !self.is_x11_dragging() {
            self.click_while_dragging(code, is_pressed, time);
            return;
        }

        if self.click_a_control(code, is_pressed) {
            self.look_below_the_pointer(time);
            return;
        }

        if self.is_seen_from_above() {
            self.look_below_the_pointer(time);

            if self.seat.pointed_at.is_none() {
                let closes_a_menu = is_pressed
                    && self
                        .seat
                        .place
                        .is_some_and(|place| self.dismiss_menus_away_from(place));

                if closes_a_menu {
                    self.look_below_the_pointer(time);
                } else {
                    self.click_from_above(code, is_pressed);
                }

                return;
            }
        }

        if is_pressed {
            self.ask_the_x_server_no_longer();

            if self.is_switching() {
                self.look_below_the_pointer(time);
            }

            if self.click_the_switched(code) {
                self.seat.closes_a_menu_by = Some(code);
                self.look_below_the_pointer(time);
                return;
            }

            if self.seat.buttons.is_empty()
                && let Some(place) = self.seat.place
            {
                let only_closes_a_menu = self.dismiss_menus_away_from(place);

                if only_closes_a_menu {
                    self.seat.closes_a_menu_by = Some(code);
                    self.look_below_the_pointer(time);
                    return;
                }
            }

            self.look_below_the_pointer(time);

            let is_too_soon = self
                .seat
                .pointed_at
                .is_some_and(|below| self.holds_off_a_press(below));

            if is_too_soon {
                return;
            }

            self.close_an_overlay_pressed_through(self.seat.pointed_at);
            self.click_a_part(self.seat.pointed_at);

            self.dragging.order_before_the_press = Some(self.desktop.order());

            self.x11.pressed_on_a_panel = self
                .seat
                .pointed_at
                .filter(|id| self.window_of(*id).is_none() && !self.is_the_x_server_pointed_at())
                .and(self.seat.place)
                .map(|(x, y)| {
                    let at = Point {
                        x: x.floor() as i32,
                        y: y.floor() as i32,
                    };

                    (self.now, at)
                });

            if let Some(window) = self.seat.pointed_at.and_then(|id| self.window_of(id)) {
                self.bring(window);
                self.x11_takes_the_keys_from_a_menu(window);
            }

            if let Some(surface) = self.seat.pointed_at {
                self.turns_by_a_press(surface);
                self.feel_the_pulse_of(surface);
            }

            self.seat.buttons.push(code);

            if self.press_the_line(code) {
                return;
            }

            if self.take_hold_of_the_window(code) || self.press_the_frame(code) {
                return;
            }

            self.is_pressed_in_vain();
            self.press_the_desktop(code);
        } else if self
            .seat
            .closes_a_menu_by
            .take_if(|button| *button == code)
            .is_some()
        {
            return;
        } else {
            self.seat.buttons.retain(|button| *button != code);
            self.release_the_frame();
        }

        let serial = self.next_serial();

        if let Some(surface) = self.seat.pointed_at.and_then(|id| self.surfaces.get(&id)) {
            let state = if is_pressed {
                ButtonState::Pressed
            } else {
                ButtonState::Released
            };

            for pointer in self.pointers_of(&surface.raw) {
                pointer.button(serial, time, code.into(), state);
                finish(pointer);
            }
        }

        if self.seat.buttons.is_empty() {
            self.x11_lets_go();
            self.let_it_land();
            self.drop_the_grab();

            if self.is_the_x_server_pointed_at() {
                self.seat.looks_again_at = Some(self.now + UNTIL_THE_X_SERVER_HAS_HEARD);
            } else {
                self.look_below_the_pointer(time);
            }

            self.give_the_pointer_to_who_locks_it();
        }
    }

    pub(super) fn is_the_x_server_pointed_at(&self) -> bool {
        self.seat
            .pointed_at
            .and_then(|surface| self.surfaces.get(&surface))
            .is_some_and(|surface| self.x11.is_of_the_server(&surface.raw))
    }

    pub(super) const fn looks_below_the_pointer_again_at(&self) -> Option<Duration> {
        self.seat.looks_again_at
    }

    pub(super) fn look_below_the_pointer_when_due(&mut self) {
        if self.seat.looks_again_at.is_some_and(|at| at <= self.now) {
            self.look_below_the_pointer(0);
        }
    }

    pub(super) fn dismiss_menus_away_from(&mut self, place: (f64, f64)) -> bool {
        let below = self.below(place).map(|placed| placed.surface);
        let is_outside = below.is_none_or(|below| self.is_kept_out_by_a_menu(below));
        let closes_one = is_outside && self.menu().is_some();

        if is_outside {
            self.dismiss_menus();
            self.focus();
        }

        closes_one && !below.is_some_and(|below| self.is_a_panel(self.root_of(below)))
    }

    pub(super) fn glide(
        &self,
        (right, down): (f64, f64),
        by: Drives,
        is_inverted: bool,
        time: u32,
    ) {
        let Some(surface) = self.seat.pointed_at.and_then(|id| self.surfaces.get(&id)) else {
            return;
        };

        for pointer in self.pointers_of(&surface.raw) {
            if pointer.version() >= FRAMED_SINCE {
                pointer.axis_source(source_of(by));
            }

            for (axis, by) in [
                (Axis::HorizontalScroll, right),
                (Axis::VerticalScroll, down),
            ] {
                if by != 0.0 {
                    tell_the_direction(pointer, axis, is_inverted);
                    pointer.axis(time, axis, by);
                }
            }

            finish(pointer);
        }
    }

    pub(super) fn stop_gliding(&self, by: Drives, time: u32) {
        let Some(surface) = self.seat.pointed_at.and_then(|id| self.surfaces.get(&id)) else {
            return;
        };

        for pointer in self.pointers_of(&surface.raw) {
            if pointer.version() >= FRAMED_SINCE {
                pointer.axis_source(source_of(by));
                pointer.axis_stop(time, Axis::HorizontalScroll);
                pointer.axis_stop(time, Axis::VerticalScroll);
                pointer.frame();
            }
        }
    }

    pub(super) fn scroll(&mut self, (right, down): (i32, i32), is_inverted: bool, time: u32) {
        const A_NOTCH: f64 = 120.0;
        const LENGTH_OF_A_NOTCH: f64 = 15.0;

        let Some(surface) = self.seat.pointed_at.and_then(|id| self.surfaces.get(&id)) else {
            return;
        };

        for pointer in self.pointers_of(&surface.raw) {
            if pointer.version() >= FRAMED_SINCE {
                pointer.axis_source(AxisSource::Wheel);
            }

            for (axis, turned) in [
                (Axis::HorizontalScroll, right),
                (Axis::VerticalScroll, down),
            ] {
                if turned == 0 {
                    continue;
                }

                if pointer.version() >= FINE_SINCE {
                    pointer.axis_value120(axis, turned);
                } else if pointer.version() >= FRAMED_SINCE && turned / A_NOTCH as i32 != 0 {
                    pointer.axis_discrete(axis, turned / A_NOTCH as i32);
                }

                tell_the_direction(pointer, axis, is_inverted);
                pointer.axis(time, axis, f64::from(turned) / A_NOTCH * LENGTH_OF_A_NOTCH);
            }

            finish(pointer);
        }
    }

    pub(super) fn point_at(&mut self, place: (f64, f64), time: u32) {
        let Some(place) = self.on_a_screen(place) else {
            return;
        };
        let place = self.confined(self.seat.place.unwrap_or(place), place);
        let stood = self.seat.place.replace(place);

        self.has_the_pointer_moved = true;

        if stood != Some(place) {
            self.tells_the_screen_reader_of_motion();
        }

        self.look_whether_x11_drags_outside();

        if self.is_dragging() {
            self.drag_over(time);

            if !self.is_x11_dragging() {
                return;
            }
        }

        if self.carry_the_control() {
            return;
        }

        self.carries_a_prompt();
        self.carries_a_keyboard();

        if self.seat.grab.is_some() {
            self.follow_the_pointer();
            return;
        }

        let before = self.seat.pointed_at;

        let found = self.look_below_the_pointer(time);

        self.look_at_the_frame();
        self.point_from_above();
        self.point_at_the_switched();

        let is_heard = before == self.seat.pointed_at
            && before.is_some_and(|surface| self.hears_of_motion(surface));

        if is_heard && let Some(surface) = before.and_then(|id| self.surfaces.get(&id)) {
            let (x, y) = self.place_within_what_was_found(before, found);

            for pointer in self.pointers_of(&surface.raw) {
                pointer.motion(time, x, y);
                finish(pointer);
            }

            self.hold_the_pointer();
        }
    }

    fn pull_loose(&mut self, window: WindowId, started: Point, at: Point) {
        const STUCK: i32 = 12;

        let is_pulled = (at.x - started.x).abs() + (at.y - started.y).abs() > STUCK;
        let Some(known) = self.desktop.window(window).filter(|_| is_pulled) else {
            return;
        };
        let (area, size) = (self.area_of_window(known), known.floating.size);
        let Size { width, height } = size;
        let (before, placement) = (known.floating.origin, known.placement);
        let share = f64::from(started.x - area.origin.x) / f64::from(area.size.width.max(1));

        let origin = Point {
            x: at.x - (share * f64::from(width)) as i32,
            y: at.y - (started.y - area.origin.y).min(height),
        };

        self.desktop.lies_at(window, Rect { origin, size });

        self.seat.grab = Some(Grab::Moves {
            window,
            from: origin,
            before,
            started: at,
            is_stuck: false,
            is_from_a_tree: self.desktop.is_rooted(window),
        });
        self.desktop.uproot(window);
        self.lies_now(window, Placement::Floating);
        self.is_pulled_off(placement, at);
        self.look_where_it_lands(window, at);
    }

    pub(super) fn stays_below_the_hand(&mut self, window: WindowId, size: Size) -> Option<Point> {
        let at = self.pointer()?.at;
        let before = self.desktop.window(window)?.floating;

        let Some(Grab::Moves {
            window: held,
            from,
            is_stuck: false,
            ..
        }) = &mut self.seat.grab
        else {
            return None;
        };

        if *held != window || before.size == size {
            return None;
        }

        let share = f64::from(at.x - before.origin.x) / f64::from(before.size.width.max(1));
        let origin = Point {
            x: at.x - (share * f64::from(size.width)) as i32,
            y: before.origin.y.max(at.y - size.height),
        };

        from.x += origin.x - before.origin.x;
        from.y += origin.y - before.origin.y;

        Some(origin)
    }

    fn take_hold_of_the_window(&mut self, code: u16) -> bool {
        const LEFT_AND_RIGHT_SUPER: [u16; 2] = [125, 126];
        const LEFT: u16 = 0x110;
        const RIGHT: u16 = 0x111;

        let is_wanted = LEFT_AND_RIGHT_SUPER
            .iter()
            .any(|key| self.holds_the_key(*key))
            && self.seat.buttons == [code]
            && matches!(code, LEFT | RIGHT)
            && !self.is_the_pointer_locked();
        let window = self
            .seat
            .pointed_at
            .filter(|_| is_wanted)
            .and_then(|id| self.window_of(id));
        let Some((at, area)) = window
            .and_then(|window| self.desktop.window(window))
            .filter(|window| window.placement != Placement::Fullscreen)
            .and_then(|known| Some((self.pointer()?.at, self.area_of_window(known))))
        else {
            return false;
        };

        if let (Some(window), LEFT) = (window, code) {
            self.begin_to_move(window);
        } else if let Some(window) = window {
            self.resize_from_within(window, corner_near(at, area), area);
        }

        self.seat.grab.is_some()
    }

    fn resize_from_within(&mut self, window: WindowId, corner: Edges, area: Rect) {
        let edges = match self.desktop.window(window).map(|known| known.placement) {
            Some(Placement::Tiled(tile)) if Lines::held_by(corner, tile).is_none() => Edges::ALL,

            Some(Placement::Maximized) => {
                if self.placement_instead_of(window, Placement::Floating) == Placement::Floating {
                    self.desktop.lies_at(window, area);
                }

                self.lies_now(window, Placement::Floating);
                corner
            }

            _ => corner,
        };

        self.resize_by(window, edges);
    }

    fn follow_the_pointer(&mut self) {
        let (Some(grab), Some(Pointer { at, .. })) = (self.seat.grab, self.pointer()) else {
            return;
        };
        let by = |started: Point| Point {
            x: at.x - started.x,
            y: at.y - started.y,
        };

        self.is_stale = true;

        match grab {
            Grab::Moves {
                window,
                started,
                is_stuck: true,
                ..
            } => self.pull_loose(window, started, at),

            Grab::Moves {
                window,
                from,
                started,
                ..
            } => {
                let by = by(started);
                let Some(before) = self.desktop.window(window).map(|known| known.floating) else {
                    return;
                };

                let now = Rect {
                    origin: Point {
                        x: from.x.saturating_add(by.x),
                        y: from.y.saturating_add(by.y),
                    },
                    ..before
                };

                self.desktop.lies_at(window, now);

                let screen = |area| self.screen_below(area).map(|screen| &screen.shown.name);

                if screen(before) != screen(now) {
                    self.tell(window);
                    self.tell_the_watchers();
                }

                self.look_where_it_lands(window, at);
                self.look_who_is_seen();
            }

            Grab::Shares {
                window,
                lines,
                from,
                started,
            } => {
                let by = by(started);

                self.lay_the_line(
                    window,
                    lines,
                    Point {
                        x: from.x.saturating_add(by.x),
                        y: from.y.saturating_add(by.y),
                    },
                );
            }

            Grab::Branches {
                window,
                held,
                started,
            } => self.lay_the_branches(window, held, Some(by(started))),

            Grab::Resizes {
                window,
                edges,
                from,
                started,
            } => {
                let size = self.below_the_top(edges, from, edges.resized(from, by(started)));

                if let Some(toplevel) = self.toplevels.get_mut(&window) {
                    let asked = toplevel.bounded(size);

                    toplevel.asked = Some(asked);
                    self.is_as_large_as_asked(window, asked);
                    self.tell_windows();
                }
            }
        }
    }

    pub(super) fn on_a_screen(&self, (x, y): (f64, f64)) -> Option<(f64, f64)> {
        let within = |area: &Rect, (x, y): (f64, f64)| {
            let (left, top) = (f64::from(area.origin.x), f64::from(area.origin.y));

            (
                x.clamp(left, (f64::from(area.right()) - 1.0).max(left)),
                y.clamp(top, (f64::from(area.bottom()) - 1.0).max(top)),
            )
        };
        let away = |area: &Rect| {
            let (nearest_x, nearest_y) = within(area, (x, y));

            (nearest_x - x).hypot(nearest_y - y)
        };

        self.screens
            .iter()
            .map(|screen| &screen.area)
            .filter(|area| !area.is_empty())
            .min_by(|first, second| away(first).total_cmp(&away(second)))
            .map(|area| within(area, (x, y)))
    }

    fn middle(&self) -> (f64, f64) {
        let home = self.home();

        (
            f64::from(home.origin.x) + f64::from(home.size.width) / 2.0,
            f64::from(home.origin.y) + f64::from(home.size.height) / 2.0,
        )
    }

    pub(super) fn below(&self, (x, y): (f64, f64)) -> Option<Placed> {
        let point = Point {
            x: x.floor() as i32,
            y: y.floor() as i32,
        };

        let is_dragging = self.is_dragging();
        let carries_for_x11 = self.x11.drags.are_under_way();
        let is_seen_from_above = self.is_seen_from_above();

        self.highest_placed(|placed| {
            self.is_hit(placed, point)
                && !(is_dragging && self.is_dragged_itself(placed.surface))
                && !(carries_for_x11 && self.x11.is_carried(placed.surface))
                && !(is_seen_from_above && !self.lies_above_the_windows(placed.surface))
        })
    }

    pub(super) fn place_within(&self, surface: Option<SurfaceId>) -> (f64, f64) {
        self.place_on(surface, self.place_told_to(surface))
    }

    fn place_within_what_was_found(
        &self,
        surface: Option<SurfaceId>,
        found: Option<Placed>,
    ) -> (f64, f64) {
        let (x, y) = self.seat.place.unwrap_or_default();

        match found {
            Some(Placed {
                surface: lies_there,
                area: Rect { origin, .. },
                piece: Piece::Picture,
                ..
            }) if surface == Some(lies_there) => self
                .density_of(surface)
                .exactly_in_pixels((x - f64::from(origin.x), y - f64::from(origin.y))),

            _ => self.place_within(surface),
        }
    }

    pub(super) fn place_on(&self, surface: Option<SurfaceId>, (x, y): (f64, f64)) -> (f64, f64) {
        let origin = surface
            .and_then(|surface| self.placed_as(surface))
            .map_or_else(Point::default, |placed| placed.area.origin);

        self.density_of(surface)
            .exactly_in_pixels((x - f64::from(origin.x), y - f64::from(origin.y)))
    }

    pub(super) fn is_kept_out_by_a_menu(&self, id: SurfaceId) -> bool {
        if self.is_typed_with(id) {
            return false;
        }

        self.menu()
            .and_then(|menu| self.surfaces.get(&menu.surface))
            .zip(self.surfaces.get(&id))
            .is_some_and(|(menu, other)| !menu.raw.id().same_client_as(&other.raw.id()))
    }

    fn is_pointed_at_a_surface_of(&self, program: &impl Resource) -> bool {
        self.seat
            .pointed_at
            .and_then(|id| self.surfaces.get(&id))
            .is_some_and(|surface| surface.raw.id().same_client_as(&program.id()))
    }

    pub(super) fn keyboards_of<'a>(
        &'a self,
        of: &'a impl Resource,
    ) -> impl Iterator<Item = &'a WlKeyboard> {
        self.seat
            .keyboards
            .iter()
            .filter(|keyboard| keyboard.id().same_client_as(&of.id()))
    }

    pub(super) fn pointers_of<'a>(
        &'a self,
        of: &'a impl Resource,
    ) -> impl Iterator<Item = &'a WlPointer> {
        self.seat
            .pointers
            .iter()
            .filter(|pointer| pointer.id().same_client_as(&of.id()))
    }
}

pub(super) fn tell_the_direction(pointer: &WlPointer, axis: Axis, is_inverted: bool) {
    let direction = if is_inverted {
        AxisRelativeDirection::Inverted
    } else {
        AxisRelativeDirection::Identical
    };

    if pointer.version() >= DIRECTED_SINCE {
        pointer.axis_relative_direction(axis, direction);
    }
}

pub fn finish(pointer: &WlPointer) {
    if pointer.version() >= FRAMED_SINCE {
        pointer.frame();
    }
}

impl GlobalDispatch<WlSeat, Audience> for Shell {
    fn bind(
        shell: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<WlSeat>,
        _: &Audience,
        data: &mut DataInit<'_, Self>,
    ) {
        let seat = data.init(new, ());

        if seat.version() >= NAMED_SINCE {
            seat.name("seat0".to_owned());
        }

        shell.touches.is_offered_to(seat);
    }

    fn can_view(client: Client, audience: &Audience) -> bool {
        audience.holds(&client)
    }
}

impl Dispatch<WlSeat, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &WlSeat,
        request: wl_seat::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            wl_seat::Request::GetPointer { id } => {
                let pointer = data.init(id, ());

                if shell.is_pointed_at_a_surface_of(&pointer) {
                    let serial = shell.next_serial();
                    let (x, y) = shell.place_within(shell.seat.pointed_at);

                    if let Some(surface) =
                        shell.seat.pointed_at.and_then(|id| shell.surfaces.get(&id))
                    {
                        pointer.enter(serial, &surface.raw, x, y);
                        finish(&pointer);
                    }
                }

                shell.seat.pointers.push(pointer);
            }

            wl_seat::Request::GetKeyboard { id } => {
                let keyboard = data.init(id, ());

                shell.tell_the_keymap(&keyboard);

                shell.tell_how_it_repeats(&keyboard);

                let is_focused = shell
                    .seat
                    .typed_into
                    .and_then(|id| shell.surfaces.get(&id))
                    .is_some_and(|surface| surface.raw.id().same_client_as(&keyboard.id()));

                if is_focused {
                    let serial = shell.next_serial();

                    shell.enter(&keyboard, serial);
                }

                shell.seat.keyboards.push(keyboard);
            }

            wl_seat::Request::GetTouch { id } => {
                shell.touches.is_heard_by(data.init(id, ()));
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, seat: &WlSeat, (): &()) {
        shell.forget_the_seat(seat);
    }
}

impl Dispatch<WlKeyboard, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlKeyboard,
        _: wl_keyboard::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, keyboard: &WlKeyboard, (): &()) {
        shell.seat.keyboards.retain(|known| known != keyboard);
        shell.forget_the_keyboard(keyboard);
    }
}

impl Dispatch<WlPointer, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        pointer: &WlPointer,
        request: wl_pointer::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let wl_pointer::Request::SetCursor {
            surface,
            hotspot_x: x,
            hotspot_y: y,
            ..
        } = request
        else {
            return;
        };
        let is_pointed_at = shell.is_pointed_at_a_surface_of(pointer);
        let known = surface.and_then(|surface| surface.data::<SurfaceId>().copied());

        if let Some(surface) = known.and_then(|id| shell.surfaces.get_mut(&id)) {
            if !matches!(surface.role, None | Some(Role::Pointer)) || surface.shell.is_some() {
                pointer.post_error(
                    wl_pointer::Error::Role,
                    "the surface is something else already",
                );
                return;
            }

            surface.role = Some(Role::Pointer);
        }

        if is_pointed_at {
            shell.takes_the_look(known.map_or(Look::Nothing, |surface| Look::Surface {
                surface,
                tip: Point { x, y },
            }));
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, pointer: &WlPointer, (): &()) {
        shell.seat.pointers.retain(|known| known != pointer);
    }
}

impl Dispatch<WpCursorShapeManagerV1, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WpCursorShapeManagerV1,
        request: wp_cursor_shape_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            wp_cursor_shape_manager_v1::Request::GetPointer {
                cursor_shape_device,
                ..
            } => {
                data.init(cursor_shape_device, None);
            }

            wp_cursor_shape_manager_v1::Request::GetTabletToolV2 {
                cursor_shape_device,
                tablet_tool,
            } => {
                data.init(cursor_shape_device, Some(tablet_tool));
            }

            _ => {}
        }
    }
}

impl Dispatch<WpCursorShapeDeviceV1, Option<ZwpTabletToolV2>> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        device: &WpCursorShapeDeviceV1,
        request: wp_cursor_shape_device_v1::Request,
        tool: &Option<ZwpTabletToolV2>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let wp_cursor_shape_device_v1::Request::SetShape { shape, .. } = request else {
            return;
        };
        let Ok(shape) = shape.into_result() else {
            device.post_error(
                wp_cursor_shape_device_v1::Error::InvalidShape,
                "there is no such shape",
            );
            return;
        };

        if let Some(tool) = tool {
            if let Some(&number) = tool.data::<u32>() {
                shell.give_the_tool_a_look(tool, number, Look::Shape(shape));
            }
        } else if shell.is_pointed_at_a_surface_of(device) {
            shell.takes_the_look(Look::Shape(shape));
        }
    }
}
