use std::{mem, os::fd::AsFd, time::Duration};

use vde_input::{Drives, Shortcuts, Touch, letter_of};
use vde_protocol::server::vde_remote_v1::{self, VdeRemoteV1};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, backend::ClientId};

use super::{Shell, toplevels::identifier_of, touching::FIRST_FINGER_FROM_AFAR};

const KEYBOARD: u32 = 1;
const POINTER: u32 = 2;
const TOUCH: u32 = 4;

#[derive(Debug)]
struct Down {
    code: u16,
    symbol: Option<u32>,
    with: Vec<u16>,
}

#[derive(Debug)]
struct Remote {
    raw: VdeRemoteV1,
    devices: u32,
    keys: Vec<Down>,
    buttons: Vec<u16>,
    fingers: Vec<(u32, i32)>,
    shortcuts: Shortcuts,
    is_over: bool,
}

#[derive(Debug, Default)]
pub struct Remotes {
    open: Vec<Remote>,
    shortcuts: Shortcuts,
    person_acted_at: Option<Duration>,
}

impl Remotes {
    pub fn count(&self) -> u32 {
        self.open.iter().filter(|remote| !remote.is_over).count() as u32
    }

    pub(super) fn are_bound_as(&mut self, shortcuts: &Shortcuts) {
        self.shortcuts.bound_as(shortcuts);

        for remote in &mut self.open {
            remote.shortcuts.bound_as(shortcuts);
        }
    }

    fn of(&mut self, raw: &VdeRemoteV1) -> Option<&mut Remote> {
        self.open.iter_mut().find(|remote| remote.raw == *raw)
    }

    fn holds_a_key(&self, code: u32) -> bool {
        self.open.iter().any(|remote| {
            remote.keys.iter().any(|down| {
                u32::from(down.code) == code
                    || down.with.iter().any(|with| u32::from(*with) == code)
            })
        })
    }

    fn holds_a_button(&self, code: u16) -> bool {
        self.open
            .iter()
            .any(|remote| remote.buttons.contains(&code))
    }

    fn hold_anything(&self) -> bool {
        self.open.iter().any(|remote| {
            !remote.keys.is_empty() || !remote.buttons.is_empty() || !remote.fingers.is_empty()
        })
    }

    fn may_touch(&self) -> bool {
        self.open
            .iter()
            .any(|remote| !remote.is_over && remote.devices & TOUCH != 0)
    }

    fn an_unused_finger(&self) -> i32 {
        (FIRST_FINGER_FROM_AFAR..)
            .find(|number| {
                !self
                    .open
                    .iter()
                    .any(|remote| remote.fingers.iter().any(|(_, ours)| ours == number))
            })
            .unwrap_or(FIRST_FINGER_FROM_AFAR)
    }
}

impl Shell {
    pub fn remotes(&self) -> u32 {
        self.remotes.count()
    }

    pub fn end_the_remotes(&mut self) {
        self.bring_the_input_back();
        self.let_go_of_what_remotes_hold();

        let mut has_ended_one = false;

        for remote in &mut self.remotes.open {
            if !mem::replace(&mut remote.is_over, true) {
                remote.raw.ended();
                has_ended_one = true;
            }
        }

        if has_ended_one {
            self.remotes_have_changed();
        }
    }

    pub fn the_person_acts(&mut self) {
        self.remotes.person_acted_at = Some(self.now);
        self.let_go_of_what_remotes_hold();
    }

    pub(super) fn lets_a_remote_in(&mut self, raw: VdeRemoteV1, devices: u32) {
        const MOST_REMOTES: usize = 8;

        if self.remotes.open.len() >= MOST_REMOTES {
            raw.ended();
            return;
        }

        self.remotes.open.push(Remote {
            raw: raw.clone(),
            devices,
            keys: Vec::new(),
            buttons: Vec::new(),
            fingers: Vec::new(),
            shortcuts: self.remotes.shortcuts.clone(),
            is_over: false,
        });
        self.tell_a_remote_of_the_desk(&raw);
        self.remotes_have_changed();
    }

    pub(super) fn tell_the_remotes_of_the_desk(&self) {
        for remote in &self.remotes.open {
            self.tell_a_remote_of_the_desk(&remote.raw);
        }
    }

    pub(super) fn heed_the_gates_of_remotes(&mut self) {
        self.heed_the_gates_of_elsewhere();
        self.let_go_of_what_hands_hold_if_shut();
        self.tell_the_hands_where_it_is_typed();
        self.check_press_state();

        if !self.remotes.hold_anything() {
            return;
        }

        if self.is_shut_to_remotes() {
            self.let_go_of_what_remotes_hold();
        } else if self.is_a_secret_typed() {
            self.let_go_of_the_remote_keys();
        }
    }

    pub(super) fn let_go_of_what_remotes_hold(&mut self) {
        let time = self.now.as_millis() as u32;

        let buttons: Vec<u16> = self
            .remotes
            .open
            .iter_mut()
            .flat_map(|remote| mem::take(&mut remote.buttons))
            .collect();

        for button in buttons {
            self.click(button, false, time);
        }

        let fingers: Vec<(u32, i32)> = self
            .remotes
            .open
            .iter_mut()
            .flat_map(|remote| mem::take(&mut remote.fingers))
            .collect();

        self.cancel_the_fingers(fingers);
        self.let_go_of_the_remote_keys();
    }

    fn cancel_the_fingers(&mut self, fingers: Vec<(u32, i32)>) {
        for (_, number) in fingers {
            self.cancel_a_finger(number);
        }
    }

    fn let_go_of_the_remote_keys(&mut self) {
        let keys: Vec<Down> = self
            .remotes
            .open
            .iter_mut()
            .flat_map(|remote| mem::take(&mut remote.keys))
            .collect();
        let was_switching = self.remotes.open.iter_mut().any(|remote| {
            let was_switching = remote.shortcuts.is_switching();

            remote.shortcuts.let_go();
            was_switching
        });

        self.drop_remote_keys(keys, was_switching);
    }

    fn drop_remote_keys(&mut self, keys: Vec<Down>, was_switching: bool) {
        let time = self.now.as_millis() as u32;

        for down in keys.into_iter().rev() {
            self.heed_a_key(down.code, false, time);

            for with in down.with.into_iter().rev() {
                self.heed_a_key(with, false, time);
            }
        }

        if was_switching {
            self.stop_switching(false);
        }
    }

    fn strike_from_afar(&mut self, raw: &VdeRemoteV1, code: u16, is_pressed: bool, time: u32) {
        let command = self
            .remotes
            .of(raw)
            .and_then(|remote| remote.shortcuts.heard(code, is_pressed))
            .filter(|_| !self.takes_all_keys() && !self.is_recording_macro_unsensitively());

        if !is_pressed {
            self.heed_a_key(code, false, time);
        }

        let is_done = command.is_some_and(|command| self.does_as_told(command));

        if is_pressed && !is_done {
            self.heed_a_key(code, true, time);
        }
    }

    fn a_shortcut_is_interrupted_from_afar(&mut self, raw: &VdeRemoteV1) {
        if let Some(remote) = self.remotes.of(raw) {
            remote.shortcuts.interrupted();
        }
    }

    fn remotes_have_changed(&mut self) {
        self.can_be_touched_from_afar(self.remotes.may_touch());
        self.is_stale = true;
        self.tell_the_watchers();
        self.look_who_is_seen();
    }

    fn tell_a_remote_of_the_desk(&self, raw: &VdeRemoteV1) {
        let Some(desk) = self.whole_desk() else {
            return;
        };

        for screen in &self.screens {
            raw.screen(
                screen.shown.name.clone(),
                screen.area.origin.x.saturating_sub(desk.origin.x),
                screen.area.origin.y.saturating_sub(desk.origin.y),
                screen.area.size.width,
                screen.area.size.height,
                screen.shown.scale.factor(),
            );
        }

        let (keymap, size) = self.seat.keymap();

        raw.keymap(keymap.as_fd(), size);
        raw.done();
    }

    fn is_the_person_at_it(&self) -> bool {
        const THE_PERSON_HAS_IT_FOR: Duration = Duration::from_millis(500);

        let has_just_acted = self
            .remotes
            .person_acted_at
            .is_some_and(|at| self.now < at + THE_PERSON_HAS_IT_FOR);
        let holds_a_key = self
            .seat
            .keys()
            .held()
            .iter()
            .any(|code| !self.remotes.holds_a_key(*code));
        let holds_a_button = self.seat.buttons().iter().any(|button| {
            !self.remotes.holds_a_button(*button) && !self.touches.is_steered_from_afar()
        });

        has_just_acted || holds_a_key || holds_a_button
    }

    fn reach_from_afar(&mut self, raw: &VdeRemoteV1, device: u32) -> Option<u32> {
        let is_let_in = self
            .remotes
            .of(raw)
            .is_some_and(|remote| !remote.is_over && remote.devices & device != 0);

        if !is_let_in
            || self.is_shut_to_remotes()
            || self.is_sent_elsewhere()
            || self.is_the_person_at_it()
        {
            return None;
        }

        self.someone_is_here(self.now);
        Some(self.now.as_millis() as u32)
    }

    fn place_on_the_desk(&self, (x, y): (f64, f64)) -> Option<(f64, f64)> {
        let desk = self.whole_desk()?;

        Some((
            f64::from(desk.origin.x) + x.clamp(0.0, f64::from(desk.size.width)),
            f64::from(desk.origin.y) + y.clamp(0.0, f64::from(desk.size.height)),
        ))
    }

    fn place_in_a_window(
        &self,
        identifier: &str,
        (x, y): (f64, f64),
        (wide, tall): (u32, u32),
    ) -> Option<(f64, f64)> {
        let area = self
            .toplevels
            .iter()
            .find(|(window, _)| identifier_of(**window) == identifier)
            .filter(|(_, toplevel)| self.placed_as(toplevel.surface).is_some())
            .and_then(|(window, _)| self.desktop.window(*window))
            .map(|window| self.area_of_window(window))
            .filter(|_| wide > 0 && tall > 0)?;
        let within = |at: f64, of: u32, length: i32| {
            (at / f64::from(of) * f64::from(length)).clamp(0.0, f64::from((length - 1).max(0)))
        };

        Some((
            f64::from(area.origin.x) + within(x, wide, area.size.width),
            f64::from(area.origin.y) + within(y, tall, area.size.height),
        ))
    }

    fn point_from_afar(&mut self, raw: &VdeRemoteV1, place: Option<(f64, f64)>) {
        let Some(place) = place else {
            return;
        };
        let Some(time) = self.reach_from_afar(raw, POINTER) else {
            return;
        };

        self.show_the_pointer();
        self.point_at_the_place(place, time);
    }

    fn touch_from_afar(
        &mut self,
        raw: &VdeRemoteV1,
        finger: u32,
        is_new: bool,
        place: Option<(f64, f64)>,
    ) {
        const MOST_FINGERS: usize = 10;

        let Some(place) = place else {
            return;
        };
        let Some(remote) = self.remotes.of(raw) else {
            return;
        };
        let known = remote
            .fingers
            .iter()
            .find(|(theirs, _)| *theirs == finger)
            .map(|(_, ours)| *ours);
        let is_full = remote.fingers.len() >= MOST_FINGERS;

        if is_new == known.is_some() || is_new && is_full {
            return;
        }

        let Some(time) = self.reach_from_afar(raw, TOUCH) else {
            return;
        };

        if let Some(number) = known {
            self.a_finger_moves(number, place, time);
            return;
        }

        let number = self.remotes.an_unused_finger();

        self.a_shortcut_is_interrupted_from_afar(raw);
        self.a_finger_lands(number, place, time);

        if let Some(remote) = self.remotes.of(raw)
            && self.touches.is_down(number)
        {
            remote.fingers.push((finger, number));
        }
    }

    fn lift_from_afar(&mut self, raw: &VdeRemoteV1, finger: u32) {
        let lifted = self.remotes.of(raw).and_then(|remote| {
            let at = remote
                .fingers
                .iter()
                .position(|(theirs, _)| *theirs == finger)?;

            Some(remote.fingers.remove(at).1)
        });

        if let Some(number) = lifted {
            self.a_finger_lifts(number, self.now.as_millis() as u32);
        }
    }

    fn press_a_button_from_afar(&mut self, raw: &VdeRemoteV1, button: u32, is_pressed: bool) {
        const OF_A_POINTER: std::ops::RangeInclusive<u16> = 0x110..=0x117;

        let Some(button) = u16::try_from(button)
            .ok()
            .filter(|button| OF_A_POINTER.contains(button))
        else {
            return;
        };

        if !is_pressed {
            let was_held = self.remotes.of(raw).is_some_and(|remote| {
                let at = remote.buttons.iter().position(|held| *held == button);

                at.map(|at| remote.buttons.remove(at)).is_some()
            });

            if was_held {
                self.click(button, false, self.now.as_millis() as u32);
            }

            return;
        }

        let Some(time) = self.reach_from_afar(raw, POINTER) else {
            return;
        };

        if self.remotes.holds_a_button(button) {
            return;
        }

        if let Some(remote) = self.remotes.of(raw) {
            remote.buttons.push(button);
        }

        self.a_shortcut_is_interrupted_from_afar(raw);
        self.show_the_pointer();
        self.click(button, true, time);
    }

    fn press_a_key_from_afar(&mut self, raw: &VdeRemoteV1, code: u32, is_pressed: bool) {
        const LAST_KEY: u16 = 255;

        let Some(code) = u16::try_from(code)
            .ok()
            .filter(|code| (1..=LAST_KEY).contains(code))
        else {
            return;
        };

        if !is_pressed {
            self.let_go_of_a_remote_key(raw, |down| down.symbol.is_none() && down.code == code);
            return;
        }

        let down = Down {
            code,
            symbol: None,
            with: Vec::new(),
        };

        self.hold_a_key_from_afar(raw, down);
    }

    fn press_a_symbol_from_afar(&mut self, raw: &VdeRemoteV1, keysym: u32, is_pressed: bool) {
        if !is_pressed {
            self.let_go_of_a_remote_key(raw, |down| down.symbol == Some(keysym));
            return;
        }

        let Some((code, with)) = self.how_a_symbol_is_typed(keysym) else {
            self.write_a_symbol_from_afar(raw, keysym);
            return;
        };

        let down = Down {
            code,
            symbol: Some(keysym),
            with,
        };

        self.hold_a_key_from_afar(raw, down);
    }

    fn write_a_symbol_from_afar(&mut self, raw: &VdeRemoteV1, keysym: u32) {
        let Some(letter) = letter_of(keysym) else {
            return;
        };
        let Some(time) = self.reach_from_afar(raw, KEYBOARD) else {
            return;
        };

        if self.is_a_secret_typed() || self.writes(&letter.to_string()) {
            return;
        }

        if let Some(typed_into) = self.typed_into() {
            self.types_by_a_lent_key(letter, typed_into, time);
        }
    }

    fn hold_a_key_from_afar(&mut self, raw: &VdeRemoteV1, down: Down) {
        const MOST_HELD: usize = 32;

        let Some(time) = self.reach_from_afar(raw, KEYBOARD) else {
            return;
        };

        if self.is_a_secret_typed() || self.remotes.holds_a_key(down.code.into()) {
            return;
        }

        let (code, with) = (down.code, down.with.clone());

        let Some(remote) = self
            .remotes
            .of(raw)
            .filter(|remote| remote.keys.len() < MOST_HELD)
        else {
            return;
        };

        remote.keys.push(down);

        for with in with {
            self.strike_from_afar(raw, with, true, time);
        }

        self.strike_from_afar(raw, code, true, time);
    }

    fn let_go_of_a_remote_key(&mut self, raw: &VdeRemoteV1, is_meant: impl Fn(&Down) -> bool) {
        let down = self.remotes.of(raw).and_then(|remote| {
            let at = remote.keys.iter().position(is_meant)?;

            Some(remote.keys.remove(at))
        });

        let Some(down) = down else {
            return;
        };
        let time = self.now.as_millis() as u32;

        self.strike_from_afar(raw, down.code, false, time);

        for with in down.with.into_iter().rev() {
            self.strike_from_afar(raw, with, false, time);
        }
    }

    pub(super) fn how_a_symbol_is_typed(&self, wanted: u32) -> Option<(u16, Vec<u16>)> {
        const LAST_KEY: u16 = 255;
        const SHIFT: (u32, u16) = (0x01, 42);
        const LEVEL_THREE: (u32, u16) = (0x80, 100);
        const OF_A_LETTER: u32 = 0x0100_0000;

        let keys = self.seat.keys();
        let in_force = keys.in_force();
        let is_meant = |(keysym, letter): (u32, u32)| {
            keysym == wanted || wanted > OF_A_LETTER && letter == wanted - OF_A_LETTER
        };

        [
            &[][..],
            &[SHIFT][..],
            &[LEVEL_THREE][..],
            &[SHIFT, LEVEL_THREE][..],
        ]
        .into_iter()
        .find_map(|held| {
            let modifiers = held.iter().fold(in_force, |held, (mask, _)| held | mask);
            let code = (1..=LAST_KEY).find(|code| is_meant(keys.symbol_of(*code, modifiers)))?;
            let with = held
                .iter()
                .filter(|(mask, _)| in_force & mask == 0)
                .map(|(_, code)| *code)
                .collect();

            Some((code, with))
        })
    }

    fn lose_a_remote(&mut self, raw: &VdeRemoteV1) {
        let Some(at) = self
            .remotes
            .open
            .iter()
            .position(|remote| remote.raw == *raw)
        else {
            return;
        };
        let gone = self.remotes.open.remove(at);
        let time = self.now.as_millis() as u32;

        for button in gone.buttons {
            self.click(button, false, time);
        }

        self.drop_remote_keys(gone.keys, gone.shortcuts.is_switching());

        self.cancel_the_fingers(gone.fingers);
        self.remotes_have_changed();
    }
}

impl Dispatch<VdeRemoteV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &VdeRemoteV1,
        request: vde_remote_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        const FARTHEST_SCROLL: f64 = 2000.0;
        const MOST_NOTCHES: i32 = 10 * 120;

        match request {
            vde_remote_v1::Request::MoveBy { dx, dy } => {
                if shell.reach_from_afar(raw, POINTER).is_some() {
                    shell.show_the_pointer();
                    shell.move_by((dx, dy), (dx, dy), shell.now);
                }
            }

            vde_remote_v1::Request::Point { x, y } => {
                let place = shell.place_on_the_desk((x, y));

                shell.point_from_afar(raw, place);
            }

            vde_remote_v1::Request::PointAtWindow {
                identifier,
                x,
                y,
                width,
                height,
            } => {
                let place = shell.place_in_a_window(&identifier, (x, y), (width, height));

                shell.point_from_afar(raw, place);
            }

            vde_remote_v1::Request::Touch {
                finger,
                is_new,
                x,
                y,
            } => {
                let place = shell.place_on_the_desk((x, y));

                shell.touch_from_afar(raw, finger, is_new != 0, place);
            }

            vde_remote_v1::Request::TouchWindow {
                finger,
                is_new,
                identifier,
                x,
                y,
                width,
                height,
            } => {
                let place = shell.place_in_a_window(&identifier, (x, y), (width, height));

                shell.touch_from_afar(raw, finger, is_new != 0, place);
            }

            vde_remote_v1::Request::Lift { finger } => shell.lift_from_afar(raw, finger),

            vde_remote_v1::Request::TouchesTold => {
                shell.touched(Touch::AllTold, shell.now.as_millis() as u32);
            }

            vde_remote_v1::Request::Button { button, is_pressed } => {
                shell.press_a_button_from_afar(raw, button, is_pressed != 0);
            }

            vde_remote_v1::Request::Scroll { dx, dy } => {
                if let Some(time) = shell.reach_from_afar(raw, POINTER) {
                    let by = (
                        dx.clamp(-FARTHEST_SCROLL, FARTHEST_SCROLL),
                        dy.clamp(-FARTHEST_SCROLL, FARTHEST_SCROLL),
                    );

                    shell.a_shortcut_is_interrupted_from_afar(raw);
                    shell.glide(by, Drives::Fingers, false, time);
                }
            }

            vde_remote_v1::Request::Notches { x, y } => {
                if let Some(time) = shell.reach_from_afar(raw, POINTER) {
                    let by = (
                        x.clamp(-MOST_NOTCHES, MOST_NOTCHES),
                        y.clamp(-MOST_NOTCHES, MOST_NOTCHES),
                    );

                    shell.a_shortcut_is_interrupted_from_afar(raw);
                    shell.scroll(by, false, time);
                }
            }

            vde_remote_v1::Request::ScrollEnds => {
                if let Some(time) = shell.reach_from_afar(raw, POINTER) {
                    shell.stop_gliding(Drives::Fingers, time);
                }
            }

            vde_remote_v1::Request::Key { code, is_pressed } => {
                shell.press_a_key_from_afar(raw, code, is_pressed != 0);
            }

            vde_remote_v1::Request::Symbol { keysym, is_pressed } => {
                shell.press_a_symbol_from_afar(raw, keysym, is_pressed != 0);
            }

            vde_remote_v1::Request::LetGo => {
                let Some(remote) = shell.remotes.of(raw) else {
                    return;
                };
                let (buttons, keys) = (mem::take(&mut remote.buttons), mem::take(&mut remote.keys));
                let fingers = mem::take(&mut remote.fingers);
                let was_switching = remote.shortcuts.is_switching();

                remote.shortcuts.let_go();

                let time = shell.now.as_millis() as u32;

                for button in buttons {
                    shell.click(button, false, time);
                }

                shell.drop_remote_keys(keys, was_switching);
                shell.cancel_the_fingers(fingers);
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &VdeRemoteV1, (): &()) {
        shell.lose_a_remote(raw);
    }
}
