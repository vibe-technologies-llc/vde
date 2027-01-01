use std::{collections::HashSet, mem, time::Duration};

use vde_protocol::server::vde_reader_v1::{self, VdeReaderV1};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, backend::ClientId};

use super::Shell;

#[derive(Debug, Default)]
struct Grabbed {
    modifiers: HashSet<u32>,
    strokes: HashSet<(u32, u32)>,
}

#[derive(Debug)]
struct Listener {
    raw: VdeReaderV1,
    watches: bool,
    grabs_all: bool,
    grabbed: Grabbed,
    named: Grabbed,
    awaits_motion: bool,
}

#[derive(Clone, Copy, Debug)]
struct Down {
    code: u16,
    keysym: u32,
    unichar: u32,
    is_told: bool,
    is_kept: bool,
}

#[derive(Debug, Default)]
pub struct Reader {
    listener: Option<Listener>,
    down: Vec<Down>,
    tapped: Option<(u32, Duration)>,
}

impl Listener {
    fn told_to(raw: VdeReaderV1) -> Self {
        Self {
            raw,
            watches: false,
            grabs_all: false,
            grabbed: Grabbed::default(),
            named: Grabbed::default(),
            awaits_motion: false,
        }
    }

    fn tells(&self, is_pressed: bool, modifiers: u32, down: Down) {
        const XKB_AFTER_EVDEV: u32 = 8;

        self.raw.struck(
            u32::from(is_pressed),
            modifiers,
            down.keysym,
            down.unichar,
            u32::from(down.code) + XKB_AFTER_EVDEV,
        );
    }
}

impl Reader {
    pub fn is_heard_by(&mut self, raw: VdeReaderV1) {
        self.forget_who_was_told();
        self.listener = Some(Listener::told_to(raw));
    }

    fn forget_who_was_told(&mut self) {
        self.listener = None;
        self.tapped = None;

        for down in &mut self.down {
            down.is_told = false;
        }
    }
}

impl Shell {
    pub fn is_kept_for_the_screen_reader(&mut self, code: u16, is_pressed: bool) -> bool {
        if is_pressed {
            self.reader_hears_a_press(code)
        } else {
            self.reader_hears_a_release(code)
        }
    }

    pub fn asks_for_the_screen_reader(&mut self) {
        let Some(listener) = &mut self.reader.listener else {
            return;
        };

        listener.grabs_all = false;
        listener.grabbed = Grabbed::default();
        listener.raw.asked();
    }

    pub(super) fn tells_the_screen_reader_of_motion(&mut self) {
        let is_awaited = self
            .reader
            .listener
            .as_ref()
            .is_some_and(|listener| listener.awaits_motion);

        if !is_awaited || !self.may_tell_the_pointer() {
            return;
        }

        if let Some(listener) = &mut self.reader.listener {
            listener.awaits_motion = false;
            listener.raw.pointer_moved();
        }
    }

    fn locates_the_pointer_for_the_screen_reader(&mut self) {
        let told = self
            .may_tell_the_pointer()
            .then(|| self.what_is_pointed_at());
        let Some(listener) = &mut self.reader.listener else {
            return;
        };

        listener.awaits_motion = true;

        match told {
            Some((process, (x, y))) => listener.raw.pointed(process, x, y),
            None => listener.raw.withheld(),
        }
    }

    fn may_tell_the_pointer(&self) -> bool {
        !self.is_out_of_reach() && !self.is_a_secret_typed() && !self.is_a_question_asked()
    }

    fn what_is_pointed_at(&self) -> (i32, (i32, i32)) {
        let known = self.seat.pointed_at.and_then(|pointed_at| {
            let surface = self.surfaces.get(&pointed_at)?;

            if self.x11.is_of_the_server(&surface.raw) {
                return None;
            }

            let root = self.root_of(pointed_at);
            let process = self.process_of(root)?;

            Some((process, self.place_within(Some(root))))
        });
        let (process, (x, y)) = known.unwrap_or((0, self.seat.place().unwrap_or_default()));

        (process, (x.floor() as i32, y.floor() as i32))
    }

    pub(super) fn let_go_of_the_read_keys(&mut self) {
        let modifiers = self.seat.keys().in_force();
        let down = mem::take(&mut self.reader.down);

        if let Some(listener) = &self.reader.listener {
            for down in down.into_iter().filter(|down| down.is_told) {
                listener.tells(false, modifiers, down);
            }
        }
    }

    fn may_tell_the_keys(&self) -> bool {
        !self.is_out_of_reach() && !self.is_a_secret_typed() && !self.is_asking()
    }

    fn held_from_the_windows(&self) -> u32 {
        let is_of_the_screen_reader = |down: &Down| {
            self.reader
                .listener
                .as_ref()
                .is_some_and(|listener| listener.grabbed.modifiers.contains(&down.keysym))
        };

        self.reader
            .down
            .iter()
            .filter(|down| down.is_kept && !is_of_the_screen_reader(down))
            .fold(0, |held, down| held | self.seat.keys().holds_of(down.code))
    }

    fn reader_hears_a_press(&mut self, code: u16) -> bool {
        self.reader.down.retain(|down| down.code != code);

        if self.reader.listener.is_none() {
            return false;
        }

        let is_allowed = self.may_tell_the_keys();
        let modifiers = self.seat.keys().in_force() | self.held_from_the_windows();
        let (keysym, unichar) = self.seat.keys().symbol_of(code, modifiers);
        let delay = Duration::from_millis(self.seat.repeats_after().into());
        let now = self.now;

        let Some(listener) = self.reader.listener.as_ref().filter(|_| is_allowed) else {
            self.reader.tapped = None;
            return false;
        };

        let grabbed = &listener.grabbed;
        let is_with_a_modifier = self.reader.down.iter().any(|down| {
            down.is_kept && down.keysym != keysym && grabbed.modifiers.contains(&down.keysym)
        });
        let is_a_modifier = grabbed.modifiers.contains(&keysym);
        let is_tapped_twice = is_a_modifier
            && self
                .reader
                .tapped
                .is_some_and(|(key, at)| key == keysym && now.saturating_sub(at) < delay);

        let is_kept = is_with_a_modifier
            || !is_tapped_twice
                && (is_a_modifier
                    || listener.grabs_all
                    || grabbed.strokes.contains(&(keysym, modifiers)));
        let down = Down {
            code,
            keysym,
            unichar,
            is_told: is_kept || is_a_modifier || listener.watches,
            is_kept,
        };

        if down.is_told {
            listener.tells(true, modifiers, down);
        }

        self.reader.tapped = (is_a_modifier && !is_tapped_twice).then_some((keysym, now));
        self.reader.down.push(down);
        is_kept
    }

    fn reader_hears_a_release(&mut self, code: u16) -> bool {
        let Some(at) = self.reader.down.iter().position(|down| down.code == code) else {
            return false;
        };

        let down = self.reader.down.remove(at);
        let modifiers = self.seat.keys().in_force() | self.held_from_the_windows();

        if let Some(listener) = self.reader.listener.as_ref().filter(|_| down.is_told) {
            listener.tells(false, modifiers, down);
        }

        down.is_kept
    }
}

impl Dispatch<VdeReaderV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &VdeReaderV1,
        request: vde_reader_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        const MOST_MODIFIERS: usize = 32;
        const MOST_STROKES: usize = 16384;

        let listener = shell.reader.listener.as_mut();
        let Some(listener) = listener.filter(|listener| listener.raw == *raw) else {
            return;
        };

        match request {
            vde_reader_v1::Request::LocatesThePointer => {
                shell.locates_the_pointer_for_the_screen_reader();
            }

            vde_reader_v1::Request::Watches { is_watching } => {
                listener.watches = is_watching != 0;
            }

            vde_reader_v1::Request::GrabsAll { is_grabbing } => {
                listener.grabs_all = is_grabbing != 0;
            }

            vde_reader_v1::Request::GrabsAModifier { keysym } => {
                if listener.named.modifiers.len() < MOST_MODIFIERS {
                    listener.named.modifiers.insert(keysym);
                }
            }

            vde_reader_v1::Request::GrabsAStroke { keysym, modifiers } => {
                if listener.named.strokes.len() < MOST_STROKES {
                    listener.named.strokes.insert((keysym, modifiers));
                }
            }

            vde_reader_v1::Request::GrabsThose => {
                listener.grabbed = mem::take(&mut listener.named);
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &VdeReaderV1, (): &()) {
        let is_the_listener = shell
            .reader
            .listener
            .as_ref()
            .is_some_and(|listener| listener.raw == *raw);

        if is_the_listener {
            shell.reader.forget_who_was_told();
        }
    }
}
