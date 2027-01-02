use std::{collections::HashMap, mem, os::fd::AsFd};

use vde_core::{Point, Rect, Size};
use vde_input::Input;
use vde_protocol::server::vde_hands_v1::{self, Click, VdeHandsV1, Writes};
use vde_wm::WindowId;
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, backend::ClientId,
    protocol::wl_surface::WlSurface,
};

use super::{
    Shell,
    offering::Audience,
    parts::{ShellPart, Station},
    surface::SurfaceId,
};

const THOUSANDTHS: i32 = 1000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lying {
    pub kept_free: i32,
    pub across: i32,
    pub down: i32,
}

#[derive(Debug)]
struct Hand {
    raw: VdeHandsV1,
    held: Vec<u16>,
}

#[derive(Clone, Copy, Debug)]
struct Carried {
    surface: SurfaceId,
    taken_at: Point,
    from: Point,
    to: Point,
}

#[derive(Clone, Copy, Debug)]
struct MadeWay {
    window: WindowId,
    from: Rect,
    to: Rect,
}

#[derive(Debug, Default)]
pub struct Hands {
    all: Vec<Hand>,
    struck: Vec<Input>,
    is_heard_now: bool,
    names: HashMap<SurfaceId, String>,
    carried: Option<Carried>,
    caret: Option<Rect>,
    made_way: Vec<MadeWay>,
    layout_told: Option<(u32, u32)>,
    writes_into: Option<(Option<SurfaceId>, Writes)>,
}

impl Lying {
    pub const fn floats(self) -> bool {
        self.kept_free == 0
    }

    fn origin(self, size: Size, free: Rect) -> Point {
        let along = |start: i32, room: i32, length: i32, share: i32| {
            start + (room - length).max(0) * share / THOUSANDTHS
        };

        Point {
            x: along(free.origin.x, free.size.width, size.width, self.across),
            y: along(free.origin.y, free.size.height, size.height, self.down),
        }
    }

    fn put_at(self, at: Point, size: Size, free: Rect) -> Self {
        let share = |start: i32, room: i32, length: i32, at: i32| {
            let left = (room - length).max(1);

            ((at - start) * THOUSANDTHS + left / 2).div_euclid(left)
        };

        Self {
            across: share(free.origin.x, free.size.width, size.width, at.x).clamp(0, THOUSANDTHS),
            down: share(free.origin.y, free.size.height, size.height, at.y).clamp(0, THOUSANDTHS),
            ..self
        }
    }
}

impl Shell {
    pub fn what_was_struck(&mut self) -> Vec<Input> {
        let struck = mem::take(&mut self.hands.struck);

        self.hands.is_heard_now = !struck.is_empty();
        struck
    }

    pub const fn what_was_struck_is_heard(&mut self) {
        self.hands.is_heard_now = false;
    }

    pub(super) fn is_to_be_heard(&mut self, input: Input) {
        self.hands.struck.push(input);
    }

    pub(super) fn is_a_keyboard(&self, root: SurfaceId) -> bool {
        self.parts
            .iter()
            .any(|part| part.surface == root && matches!(part.station, Station::Keyboard(_)))
    }

    pub(super) fn is_pointed_at_a_keyboard(&self) -> bool {
        self.seat
            .pointed_at
            .is_some_and(|below| self.is_a_keyboard(self.root_of(below)))
    }

    pub(super) fn let_hands_in(&mut self, raw: VdeHandsV1) {
        let (keymap, size) = self.seat.keymap();

        raw.keymap(keymap.as_fd(), size);

        let (layout, locked) = self.layout_in_use();

        raw.layout(layout, locked);
        raw.writes_into(self.what_is_written_into());

        let (next, is_holding) = self.clicks_next();

        raw.clicks_next(next, u32::from(is_holding));
        self.hands.all.push(Hand {
            raw,
            held: Vec::new(),
        });
    }

    fn layout_in_use(&self) -> (u32, u32) {
        let modifiers = self.seat.held_modifiers();

        (modifiers.group, modifiers.locked)
    }

    fn what_is_written_into(&self) -> Writes {
        if self.is_a_secret_typed() || self.is_asking() || self.is_out_of_reach() {
            Writes::ASecret
        } else if self.field_written_into().is_some() {
            Writes::Text
        } else {
            Writes::NothingTold
        }
    }

    pub(super) fn tell_the_hands_the_keymap(&self) {
        let (keymap, size) = self.seat.keymap();

        for hand in &self.hands.all {
            hand.raw.keymap(keymap.as_fd(), size);
        }
    }

    pub(super) fn tell_the_hands_the_layout(&mut self) {
        if self.hands.all.is_empty() {
            return;
        }

        let now = self.layout_in_use();

        if self.hands.layout_told.replace(now) != Some(now) {
            for hand in &self.hands.all {
                hand.raw.layout(now.0, now.1);
            }
        }
    }

    pub(super) fn tell_the_hands_where_it_is_typed(&mut self) {
        if self.hands.all.is_empty() {
            return;
        }

        let now = (self.typed_into(), self.what_is_written_into());

        if self.hands.writes_into.replace(now) != Some(now) {
            self.tell_the_hands_to_begin_anew();
        }

        self.look_where_the_text_is();
    }

    pub(super) fn tell_the_hands_what_is_clicked_next(&self) {
        let (next, is_holding) = self.clicks_next();

        for hand in &self.hands.all {
            hand.raw.clicks_next(next, u32::from(is_holding));
        }
    }

    pub(super) fn the_person_writes_elsewhere(&self, input: Input) {
        let is_elsewhere = match input {
            Input::Key { is_pressed, .. } => is_pressed && !self.hands.is_heard_now,
            Input::Button { is_pressed, .. } => is_pressed && !self.is_pointed_at_a_keyboard(),
            _ => false,
        };

        if is_elsewhere {
            self.tell_the_hands_to_begin_anew();
        }
    }

    fn tell_the_hands_to_begin_anew(&self) {
        if self.hands.all.is_empty() {
            return;
        }

        let what = self.what_is_written_into();

        for hand in &self.hands.all {
            hand.raw.writes_into(what);
        }
    }

    pub(super) fn let_go_of_what_hands_hold_if_shut(&mut self) {
        if self.is_out_of_reach() {
            let held: Vec<u16> = self
                .hands
                .all
                .iter_mut()
                .flat_map(|hand| mem::take(&mut hand.held))
                .collect();

            self.lift(held);
        }
    }

    fn lift(&mut self, held: Vec<u16>) {
        self.hands
            .struck
            .extend(held.into_iter().rev().map(|code| Input::Key {
                code,
                is_pressed: false,
            }));
    }

    fn strikes_by_hand(&mut self, raw: &VdeHandsV1, code: u32, is_pressed: bool) {
        const LAST_KEY: u16 = 255;
        const MOST_HELD: usize = 16;

        let is_shut = self.is_out_of_reach();

        let Some(code) = u16::try_from(code)
            .ok()
            .filter(|code| (1..=LAST_KEY).contains(code))
        else {
            return;
        };
        let Some(hand) = self.hands.all.iter_mut().find(|hand| hand.raw == *raw) else {
            return;
        };

        let held = hand.held.iter().position(|held| *held == code);

        match (is_pressed, held) {
            (true, None) if !is_shut && hand.held.len() < MOST_HELD => hand.held.push(code),

            (false, Some(at)) => {
                hand.held.remove(at);
            }

            _ => return,
        }

        self.hands.struck.push(Input::Key { code, is_pressed });
    }

    fn writes_by_hand(&mut self, text: &str) {
        const LONGEST: usize = 64;
        const OF_A_LETTER: u32 = 0x0100_0000;

        let is_refused = self.is_out_of_reach()
            || self.is_asking()
            || self.is_a_secret_typed()
            || text.chars().count() > LONGEST
            || text.chars().any(char::is_control);

        if is_refused || self.writes(text) {
            return;
        }

        let time = self.now.as_millis() as u32;

        for letter in text.chars() {
            let Some((code, with)) = self.how_a_symbol_is_typed(OF_A_LETTER | u32::from(letter))
            else {
                if let Some(typed_into) = self.typed_into() {
                    self.types_by_a_lent_key(letter, typed_into, time);
                }

                continue;
            };

            for held in &with {
                self.heed_a_key(*held, true, time);
            }

            self.heed_a_key(code, true, time);
            self.heed_a_key(code, false, time);

            for held in with.iter().rev() {
                self.heed_a_key(*held, false, time);
            }
        }
    }

    fn lays_a_keyboard(&mut self, surface: SurfaceId, name: String, lying: Lying) {
        let Some(at) = self.parts.iter().position(|part| {
            part.surface == surface
                && matches!(part.station, Station::Notices | Station::Keyboard(_))
        }) else {
            return;
        };
        let station = Station::Keyboard(lying);

        self.hands.names.insert(surface, name);

        if self.parts[at].station == station {
            return;
        }

        let mut part = self.parts.remove(at);

        part.station = station;
        self.parts.insert(0, part);
        self.settle_the_parts();
        self.tell_windows();
        self.focus();
    }

    pub(super) fn is_a_keyboard_docked(&self) -> bool {
        self.parts.iter().any(|part| {
            part.is_shown && matches!(part.station, Station::Keyboard(lying) if !lying.floats())
        })
    }

    pub(super) fn where_windows_float(&self) -> Vec<(WindowId, Rect)> {
        self.desktop
            .latest_first()
            .into_iter()
            .filter_map(|(window, _)| Some((window, self.desktop.window(window)?.floating)))
            .collect()
    }

    pub(super) fn remembers_what_made_way(&mut self, lay: &[(WindowId, Rect)]) {
        for (window, from) in lay {
            let Some(to) = self
                .desktop
                .window(*window)
                .map(|window| window.floating)
                .filter(|to| to != from)
            else {
                continue;
            };
            let known = self
                .hands
                .made_way
                .iter_mut()
                .find(|known| known.window == *window && known.to == *from);

            if let Some(known) = known {
                known.to = to;
                continue;
            }

            self.hands.made_way.retain(|known| known.window != *window);
            self.hands.made_way.push(MadeWay {
                window: *window,
                from: *from,
                to,
            });
        }
    }

    pub(super) fn asks_for_the_size_that_is_left(&mut self, lay: &[(WindowId, Rect)]) {
        for (window, from) in lay {
            let Some(size) = self
                .desktop
                .window(*window)
                .map(|window| window.floating.size)
                .filter(|size| *size != from.size)
            else {
                continue;
            };

            if let Some(toplevel) = self.toplevels.get_mut(window) {
                toplevel.asked = Some(toplevel.bounded(size));
            }
        }
    }

    pub(super) fn puts_back_what_made_way(&mut self) {
        for MadeWay { window, from, to } in mem::take(&mut self.hands.made_way) {
            if let Some(window) = self
                .desktop
                .window_mut(window)
                .filter(|window| window.floating == to)
            {
                window.floating = from;
            }
        }
    }

    pub(super) fn where_a_keyboard_lies(
        &self,
        part: &ShellPart,
        lying: Lying,
        size: Size,
        free: Rect,
    ) -> Point {
        if let Some(carried) = self
            .hands
            .carried
            .filter(|carried| carried.surface == part.surface)
        {
            return carried.to;
        }

        let usual = lying.origin(size, free);

        match self.hands.caret.filter(|_| lying.floats()) {
            Some(caret) => clear_of(
                caret,
                Rect {
                    origin: usual,
                    size,
                },
                free,
            ),
            None => usual,
        }
    }

    pub(super) fn look_where_the_text_is(&mut self) {
        let floats = self
            .parts
            .iter()
            .any(|part| matches!(part.station, Station::Keyboard(lying) if lying.floats()));
        let caret = if floats {
            self.where_the_caret_is()
        } else {
            None
        };

        if self.hands.caret != caret {
            self.hands.caret = caret;
            self.is_stale = true;
        }
    }

    fn takes_a_keyboard(&mut self, surface: SurfaceId) {
        self.steer_with_the_finger_on(|shell, touched| shell.root_of(touched) == surface);

        let is_held = self.seat.is_pressed()
            && self
                .seat
                .pointed_at
                .is_some_and(|below| self.root_of(below) == surface);

        if let Some(pointer) = self.pointer_held().filter(|_| is_held)
            && let Some(from) = self.origin_of_a_part(surface)
        {
            self.hands.carried = Some(Carried {
                surface,
                taken_at: pointer,
                from,
                to: from,
            });
        }
    }

    fn pointer_held(&self) -> Option<Point> {
        self.pointer().map(|pointer| pointer.at)
    }

    pub(super) fn carries_a_keyboard(&mut self) {
        let (Some(carried), Some(at)) = (self.hands.carried, self.pointer_held()) else {
            return;
        };
        let Some((free, size)) = self.room_of_a_keyboard(carried.surface) else {
            return;
        };

        let within = |at: i32, start: i32, room: i32, length: i32| {
            at.clamp(start, start + (room - length).max(0))
        };
        let to = Point {
            x: within(
                carried.from.x + at.x - carried.taken_at.x,
                free.origin.x,
                free.size.width,
                size.width,
            ),
            y: within(
                carried.from.y + at.y - carried.taken_at.y,
                free.origin.y,
                free.size.height,
                size.height,
            ),
        };

        self.is_stale |= to != carried.to;
        self.hands.carried = Some(Carried { to, ..carried });
    }

    fn room_of_a_keyboard(&self, surface: SurfaceId) -> Option<(Rect, Size)> {
        let part = self.parts.iter().find(|part| part.surface == surface)?;

        Some((self.area_of_a_part(part)?, self.size_of(surface)?))
    }

    pub(super) fn puts_the_keyboard_down(&mut self) {
        let Some(carried) = self.hands.carried.take() else {
            return;
        };
        let Some((free, size)) = self.room_of_a_keyboard(carried.surface) else {
            return;
        };
        let Some(part) = self
            .parts
            .iter_mut()
            .find(|part| part.surface == carried.surface)
        else {
            return;
        };

        if let Station::Keyboard(lying) = &mut part.station {
            *lying = lying.put_at(carried.to, size, free);

            let name = self
                .hands
                .names
                .get(&carried.surface)
                .cloned()
                .unwrap_or_default();

            for hand in &self.hands.all {
                hand.raw
                    .laid(name.clone(), lying.across as u32, lying.down as u32);
            }
        }

        self.is_stale = true;
    }

    pub(super) fn forget_the_keyboard_on(&mut self, surface: SurfaceId) {
        self.hands.names.remove(&surface);
        self.hands
            .carried
            .take_if(|carried| carried.surface == surface);
    }
}

fn clear_of(caret: Rect, card: Rect, free: Rect) -> Point {
    const BESIDE_THE_TEXT: i32 = 12;

    let near = Rect::new(
        caret.origin.x - BESIDE_THE_TEXT,
        caret.origin.y - BESIDE_THE_TEXT,
        caret.size.width.max(1) + 2 * BESIDE_THE_TEXT,
        caret.size.height.max(1) + 2 * BESIDE_THE_TEXT,
    );

    if !card.meets(&near) {
        return card.origin;
    }

    let above = near.origin.y - card.size.height;
    let below = near.bottom();
    let fits_above = above >= free.origin.y;
    let fits_below = below + card.size.height <= free.bottom();

    let is_nearer_above = card.origin.y - above <= below - card.origin.y;

    let y = match (fits_above, fits_below) {
        (true, true) if is_nearer_above => above,
        (_, true) => below,
        (true, false) => above,
        (false, false) => card.origin.y,
    };

    Point { y, ..card.origin }
}

fn known(client: &Client, surface: &WlSurface) -> Option<SurfaceId> {
    let is_of_the_client = surface
        .client()
        .is_some_and(|owner| owner.id() == client.id());

    surface
        .data::<SurfaceId>()
        .copied()
        .filter(|_| is_of_the_client)
}

impl GlobalDispatch<VdeHandsV1, Audience> for Shell {
    fn bind(
        shell: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<VdeHandsV1>,
        _: &Audience,
        data: &mut DataInit<'_, Self>,
    ) {
        let made = data.init(new, ());

        shell.let_hands_in(made);
    }

    fn can_view(client: Client, audience: &Audience) -> bool {
        audience.holds(&client)
    }
}

impl Dispatch<VdeHandsV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        raw: &VdeHandsV1,
        request: vde_hands_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            vde_hands_v1::Request::GetCard {
                id,
                surface,
                output,
            } => {
                let made = data.init(id, surface.data::<SurfaceId>().copied());
                let on = output.map(|output| output.data::<String>().cloned().unwrap_or_default());

                if !shell.take_a_part(made.into(), &surface, on, Station::Notices) {
                    raw.post_error(
                        vde_hands_v1::Error::Role,
                        "the surface is something else already",
                    );
                }
            }

            vde_hands_v1::Request::Lies {
                surface,
                name,
                kept_free,
                across,
                down,
            } => {
                let share = |of: u32| i32::try_from(of).unwrap_or(THOUSANDTHS).min(THOUSANDTHS);

                if let Some(surface) = known(client, &surface) {
                    shell.lays_a_keyboard(
                        surface,
                        name,
                        Lying {
                            kept_free: i32::try_from(kept_free).unwrap_or(i32::MAX),
                            across: share(across),
                            down: share(down),
                        },
                    );
                }
            }

            vde_hands_v1::Request::Carry { surface } => {
                if let Some(surface) = known(client, &surface)
                    && shell.is_a_keyboard(surface)
                {
                    shell.takes_a_keyboard(surface);
                }
            }

            vde_hands_v1::Request::Strike { code, is_pressed } => {
                shell.strikes_by_hand(raw, code, is_pressed != 0);
            }

            vde_hands_v1::Request::Write { text } => shell.writes_by_hand(&text),

            vde_hands_v1::Request::ClickNext { click } => {
                shell.does_next(click.into_result().unwrap_or(Click::Left));
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &VdeHandsV1, (): &()) {
        if let Some(at) = shell.hands.all.iter().position(|hand| hand.raw == *raw) {
            let gone = shell.hands.all.remove(at);

            shell.lift(gone.held);
        }
    }
}
