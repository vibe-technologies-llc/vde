use std::{
    fs::File,
    io,
    os::{
        fd::{AsFd, OwnedFd},
        unix::fs::FileExt,
    },
    rc::Rc,
};

use rustix::fs::{FileType, fcntl_get_seals, fstat};
use vde_input::{KEY_LENT_TO_A_LETTER, Modifiers, layout_of_one_letter};
use wayland_protocols_misc::{
    zwp_input_method_v2::server::zwp_input_method_v2::ZwpInputMethodV2,
    zwp_virtual_keyboard_v1::server::{
        zwp_virtual_keyboard_manager_v1::{self, ZwpVirtualKeyboardManagerV1},
        zwp_virtual_keyboard_v1::{self, ZwpVirtualKeyboardV1},
    },
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, Resource,
    backend::{ClientId, ObjectId},
    protocol::wl_keyboard::{KeyState, KeymapFormat, WlKeyboard},
};

use super::{
    Shell,
    seat::sealed,
    surface::SurfaceId,
    tally::{Counted, Counts},
};

#[derive(Debug, thiserror::Error)]
enum Unread {
    #[error("a keymap of {size} bytes is none")]
    Size { size: u32 },
    #[error("the keymap is not in memory")]
    NotInMemory { source: rustix::io::Errno },
    #[error("the keymap is not in a file")]
    NotAFile,
    #[error("the keymap could not be looked at")]
    Looked { source: rustix::io::Errno },
    #[error("the keymap could not be read")]
    Read { source: io::Error },
    #[error("the keymap could not be kept")]
    Kept { source: io::Error },
}

#[derive(Debug)]
struct Layout {
    memory: File,
    text: Vec<u8>,
}

#[derive(Debug)]
enum Stroke {
    Keymap(Rc<Layout>),
    Key { time: u32, code: u32, state: u32 },
    Modifiers(Modifiers),
}

#[derive(Debug)]
struct UnreadKeymap {
    memory: OwnedFd,
    size: u32,
}

#[derive(Debug, Default)]
struct Early {
    strokes: Vec<Stroke>,
    keymap: Option<UnreadKeymap>,
    keymaps: usize,
    is_cut_short: bool,
    is_let: bool,
}

#[derive(Debug)]
struct Virtual {
    raw: ZwpVirtualKeyboardV1,
    layout: Option<Rc<Layout>>,
    modifiers: Modifiers,
    pressed: Vec<(u32, SurfaceId)>,
    early: Option<Early>,
    _counted: Option<Counted>,
}

#[derive(Debug)]
struct Lent {
    keyboard: WlKeyboard,
    to: Option<ZwpVirtualKeyboardV1>,
    layout: Option<Rc<Layout>>,
}

#[derive(Debug, Default)]
pub struct Typed {
    keyboards: Vec<Virtual>,
    lent: Vec<Lent>,
    #[cfg(test)]
    keymaps_read: usize,
}

impl Layout {
    fn of(letter: char) -> Result<Self, Unread> {
        let text = layout_of_one_letter(letter).into_bytes();

        Ok(Self {
            memory: sealed(&text).map_err(|source| Unread::Kept { source })?,
            text,
        })
    }

    fn read(memory: OwnedFd, size: u32) -> Result<Self, Unread> {
        const LARGEST: u32 = 1 << 20;

        if size == 0 || size > LARGEST {
            return Err(Unread::Size { size });
        }

        fcntl_get_seals(&memory).map_err(|source| Unread::NotInMemory { source })?;

        let told = fstat(&memory).map_err(|source| Unread::Looked { source })?;

        if !FileType::from_raw_mode(told.st_mode).is_file() {
            return Err(Unread::NotAFile);
        }

        if u64::try_from(told.st_size).ok() < Some(u64::from(size)) {
            return Err(Unread::Size { size });
        }

        let mut text = vec![0; size as usize];

        File::from(memory)
            .read_exact_at(&mut text, 0)
            .map_err(|source| Unread::Read { source })?;
        text.truncate(
            text.iter()
                .position(|byte| *byte == 0)
                .unwrap_or(text.len()),
        );

        if text.is_empty() {
            return Err(Unread::Size { size });
        }

        Ok(Self {
            memory: sealed(&text).map_err(|source| Unread::Kept { source })?,
            text,
        })
    }
}

impl Early {
    fn keeps(&mut self, stroke: Stroke) {
        const MOST_STROKES: usize = 4096;
        const MOST_KEYMAPS: usize = 8;

        self.keymaps += usize::from(matches!(stroke, Stroke::Keymap(_)));
        self.is_cut_short |= self.strokes.len() >= MOST_STROKES || self.keymaps > MOST_KEYMAPS;

        if !self.is_cut_short {
            self.strokes.push(stroke);
        }
    }
}

impl Virtual {
    fn has_a_keymap(&self) -> bool {
        self.layout.is_some()
            || self
                .early
                .as_ref()
                .is_some_and(|early| early.keymaps > 0 || early.keymap.is_some())
    }

    fn is_let(&self) -> bool {
        self.early.as_ref().is_none_or(|early| early.is_let)
    }
}

impl Shell {
    fn reached_by_virtual_keys(&self) -> Option<SurfaceId> {
        self.typed_into()
            .filter(|_| !self.is_out_of_reach() && !self.is_asking())
    }

    fn virtual_keyboard(&mut self, raw: &ZwpVirtualKeyboardV1) -> Option<&mut Virtual> {
        self.typed
            .keyboards
            .iter_mut()
            .find(|keyboard| keyboard.raw == *raw)
    }

    fn lend_the_keys(&mut self, to: &ZwpVirtualKeyboardV1, on: SurfaceId, tells_anyway: bool) {
        let Some((layout, modifiers)) = self
            .virtual_keyboard(to)
            .map(|keyboard| (keyboard.layout.clone(), keyboard.modifiers))
        else {
            return;
        };
        let Some(surface) = self.surfaces.get(&on) else {
            return;
        };

        let keyboards: Vec<WlKeyboard> = self.keyboards_of(&surface.raw).cloned().collect();
        let layout = layout.filter(|layout| layout.text != self.seat.keymap_text().as_bytes());
        let serial = self.next_serial();

        for keyboard in keyboards {
            let before = self
                .typed
                .lent
                .iter()
                .position(|lent| lent.keyboard == keyboard)
                .map(|at| self.typed.lent.swap_remove(at));
            let had = before.as_ref().and_then(|lent| lent.layout.as_ref());
            let has_another_layout = had.map(Rc::as_ptr) != layout.as_ref().map(Rc::as_ptr);

            if has_another_layout {
                match &layout {
                    Some(layout) => keyboard.keymap(
                        KeymapFormat::XkbV1,
                        layout.memory.as_fd(),
                        layout.text.len() as u32 + 1,
                    ),
                    None => self.tell_the_keymap(&keyboard),
                }
            }

            if tells_anyway
                || has_another_layout
                || before.is_none_or(|lent| lent.to.as_ref() != Some(to))
            {
                keyboard.modifiers(
                    serial,
                    modifiers.pressed,
                    modifiers.latched,
                    modifiers.locked,
                    modifiers.group,
                );
            }

            self.typed.lent.push(Lent {
                keyboard,
                to: Some(to.clone()),
                layout: layout.clone(),
            });
        }
    }

    pub(super) fn types_by_a_lent_key(&mut self, letter: char, on: SurfaceId, time: u32) {
        let layout = match Layout::of(letter) {
            Ok(layout) => Rc::new(layout),

            Err(error) => {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "a letter no key types is not typed"
                );
                return;
            }
        };
        let Some(surface) = self.surfaces.get(&on) else {
            return;
        };

        let keyboards: Vec<WlKeyboard> = self.keyboards_of(&surface.raw).cloned().collect();
        let serial = self.next_serial();

        for keyboard in keyboards {
            keyboard.keymap(
                KeymapFormat::XkbV1,
                layout.memory.as_fd(),
                layout.text.len() as u32 + 1,
            );
            keyboard.modifiers(serial, 0, 0, 0, 0);
            self.typed.lent.retain(|lent| lent.keyboard != keyboard);
            self.typed.lent.push(Lent {
                keyboard,
                to: None,
                layout: Some(Rc::clone(&layout)),
            });
        }

        for is_pressed in [true, false] {
            self.send_a_virtual_key(on, time, KEY_LENT_TO_A_LETTER.into(), is_pressed);
        }
    }

    pub(super) fn take_the_keys_back(&mut self, on: SurfaceId) {
        if self.typed.lent.is_empty() {
            return;
        }

        let Some(surface) = self.surfaces.get(&on) else {
            return;
        };
        let client = surface.raw.id();
        let lent: Vec<Lent> = self
            .typed
            .lent
            .extract_if(.., |lent| lent.keyboard.id().same_client_as(&client))
            .collect();
        let serial = self.next_serial();
        let modifiers = self.seat.held_modifiers();

        for Lent {
            keyboard, layout, ..
        } in lent
        {
            if layout.is_some() {
                self.tell_the_keymap(&keyboard);
            }

            keyboard.modifiers(
                serial,
                modifiers.pressed,
                modifiers.latched,
                modifiers.locked,
                modifiers.group,
            );
        }
    }

    pub(super) fn has_a_virtual_keyboard(&self, program: &ObjectId) -> bool {
        self.typed
            .keyboards
            .iter()
            .any(|keyboard| keyboard.is_let() && keyboard.raw.id().same_client_as(program))
    }

    pub(super) fn every_keyboard_has_its_own_keys(&mut self) {
        self.typed.lent.clear();
    }

    pub(super) fn forget_the_keyboard(&mut self, keyboard: &WlKeyboard) {
        self.typed.lent.retain(|lent| lent.keyboard != *keyboard);
    }

    fn hears_a_stroke(&mut self, raw: &ZwpVirtualKeyboardV1, stroke: Stroke) {
        let early = self
            .virtual_keyboard(raw)
            .and_then(|keyboard| keyboard.early.as_mut());

        match early {
            Some(early) => early.keeps(stroke),
            None => self.does_a_stroke(raw, stroke),
        }
    }

    fn does_a_stroke(&mut self, raw: &ZwpVirtualKeyboardV1, stroke: Stroke) {
        match stroke {
            Stroke::Keymap(layout) => {
                if let Some(keyboard) = self.virtual_keyboard(raw) {
                    keyboard.layout = Some(layout);
                }
            }

            Stroke::Key { time, code, state } => self.type_virtually(raw, time, code, state),
            Stroke::Modifiers(modifiers) => self.change_virtual_modifiers(raw, modifiers),
        }
    }

    fn read_keymap(&mut self, memory: OwnedFd, size: u32) -> Result<Layout, Unread> {
        #[cfg(test)]
        {
            self.typed.keymaps_read += 1;
        }

        Layout::read(memory, size)
    }

    #[cfg(test)]
    pub(super) const fn keymaps_read(&self) -> usize {
        self.typed.keymaps_read
    }

    fn lets_a_virtual_keyboard(&mut self, raw: &ZwpVirtualKeyboardV1, may: bool) {
        if !may {
            self.typed.keyboards.retain(|keyboard| keyboard.raw != *raw);
            return;
        }

        let unread = self
            .virtual_keyboard(raw)
            .and_then(|keyboard| keyboard.early.as_mut())
            .and_then(|early| early.keymap.take());

        if let Some(unread) = unread {
            match self.read_keymap(unread.memory, unread.size) {
                Ok(layout) => {
                    if let Some(keyboard) = self.virtual_keyboard(raw) {
                        keyboard.layout = Some(Rc::new(layout));
                    }
                }

                Err(error) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "a virtual keyboard is left without its keymap"
                    );

                    if let Some(keyboard) = self.virtual_keyboard(raw)
                        && keyboard.layout.is_none()
                    {
                        keyboard.early = None;
                    }
                }
            }
        }

        if let Some(keyboard) = self.virtual_keyboard(raw) {
            keyboard.early = keyboard
                .early
                .take()
                .filter(|early| !early.strokes.is_empty())
                .map(|early| Early {
                    is_let: true,
                    ..early
                });
        }

        self.types_what_waited();
    }

    pub(super) fn types_what_waited(&mut self) {
        let waits = self
            .typed
            .keyboards
            .iter()
            .any(|keyboard| keyboard.early.is_some() && keyboard.is_let());

        if !waits || self.is_asking() {
            return;
        }

        let waited: Vec<(ZwpVirtualKeyboardV1, Early)> = self
            .typed
            .keyboards
            .iter_mut()
            .filter(|keyboard| keyboard.is_let())
            .filter_map(|keyboard| Some((keyboard.raw.clone(), keyboard.early.take()?)))
            .collect();

        for (raw, early) in waited {
            for stroke in early.strokes {
                self.does_a_stroke(&raw, stroke);
            }

            if early.is_cut_short {
                self.let_go_of_virtual_keys(&raw);
            }
        }
    }

    fn type_virtually(&mut self, raw: &ZwpVirtualKeyboardV1, time: u32, code: u32, state: u32) {
        const MOST_HELD: usize = 64;

        let Some(is_pressed) = KeyState::try_from(state)
            .ok()
            .map(|state| state == KeyState::Pressed)
        else {
            return;
        };
        let Some(reached) = self.reached_by_virtual_keys() else {
            return;
        };
        let Some(keyboard) = self.virtual_keyboard(raw) else {
            return;
        };
        let held = keyboard
            .pressed
            .iter()
            .position(|(held, _)| *held == code)
            .map(|at| keyboard.pressed.remove(at));

        if is_pressed {
            if keyboard.pressed.len() >= MOST_HELD {
                return;
            }

            keyboard.pressed.push((code, reached));
        } else if held.is_none_or(|(_, on)| on != reached) {
            return;
        }

        self.someone_is_here(self.now);

        if is_pressed {
            self.feel_the_pulse_of(reached);
        }

        self.lend_the_keys(raw, reached, false);
        self.send_a_virtual_key(reached, time, code, is_pressed);
    }

    fn send_a_virtual_key(&mut self, on: SurfaceId, time: u32, code: u32, is_pressed: bool) {
        let serial = self.next_serial();
        let state = if is_pressed {
            KeyState::Pressed
        } else {
            KeyState::Released
        };

        if let Some(surface) = self.surfaces.get(&on) {
            for keyboard in self.keyboards_of(&surface.raw) {
                keyboard.key(serial, time, code, state);
            }
        }
    }

    fn change_virtual_modifiers(&mut self, raw: &ZwpVirtualKeyboardV1, modifiers: Modifiers) {
        let Some(keyboard) = self.virtual_keyboard(raw) else {
            return;
        };

        keyboard.modifiers = modifiers;

        if let Some(reached) = self.reached_by_virtual_keys() {
            self.lend_the_keys(raw, reached, true);
        }
    }

    fn let_go_of_virtual_keys(&mut self, raw: &ZwpVirtualKeyboardV1) {
        let Some(keyboard) = self.virtual_keyboard(raw) else {
            return;
        };
        let pressed = std::mem::take(&mut keyboard.pressed);
        let Some(reached) = self.reached_by_virtual_keys() else {
            return;
        };
        let time = self.now.as_millis() as u32;

        for (code, on) in pressed {
            if on == reached {
                self.lend_the_keys(raw, reached, false);
                self.send_a_virtual_key(reached, time, code, false);
            }
        }
    }

    pub(super) fn let_go_of_virtual_keys_of(&mut self, method: &ZwpInputMethodV2) {
        let of_the_method: Vec<ZwpVirtualKeyboardV1> = self
            .typed
            .keyboards
            .iter()
            .filter(|keyboard| keyboard.raw.id().same_client_as(&method.id()))
            .map(|keyboard| keyboard.raw.clone())
            .collect();

        for keyboard in of_the_method {
            self.let_go_of_virtual_keys(&keyboard);
        }
    }

    fn lose_a_virtual_keyboard(&mut self, raw: &ZwpVirtualKeyboardV1) {
        self.let_go_of_virtual_keys(raw);

        let held_something = self
            .virtual_keyboard(raw)
            .is_some_and(|keyboard| keyboard.modifiers != Modifiers::default());
        let serial = self.next_serial();
        let modifiers = self.seat.held_modifiers();

        if held_something {
            for lent in self
                .typed
                .lent
                .iter()
                .filter(|lent| lent.to.as_ref() == Some(raw))
            {
                lent.keyboard.modifiers(
                    serial,
                    modifiers.pressed,
                    modifiers.latched,
                    modifiers.locked,
                    modifiers.group,
                );
            }
        }

        self.typed.keyboards.retain(|keyboard| keyboard.raw != *raw);
    }

    pub(super) fn take_back_the_virtual_keyboards(&mut self) {
        let refused: Vec<ZwpVirtualKeyboardV1> = self
            .typed
            .keyboards
            .iter()
            .filter(|keyboard| {
                keyboard.is_let() && !self.still_lets::<ZwpVirtualKeyboardManagerV1>(&keyboard.raw)
            })
            .map(|keyboard| keyboard.raw.clone())
            .collect();

        for keyboard in refused {
            self.lose_a_virtual_keyboard(&keyboard);
        }
    }
}

impl Dispatch<ZwpVirtualKeyboardManagerV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        _: &ZwpVirtualKeyboardManagerV1,
        request: zwp_virtual_keyboard_manager_v1::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let zwp_virtual_keyboard_manager_v1::Request::CreateVirtualKeyboard { id, .. } = request
        {
            let raw = data.init(id, ());
            let counted = shell.count(&raw, Counts::VirtualKeyboards);

            if counted.as_ref().is_some_and(Counted::is_too_much) {
                return;
            }

            shell.typed.keyboards.push(Virtual {
                raw: raw.clone(),
                layout: None,
                modifiers: Modifiers::default(),
                pressed: Vec::new(),
                early: Some(Early::default()),
                _counted: counted,
            });
            shell.gives_or_asks::<ZwpVirtualKeyboardManagerV1>(client, move |shell, may| {
                shell.lets_a_virtual_keyboard(&raw, may);
            });
        }
    }
}

impl Dispatch<ZwpVirtualKeyboardV1, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &ZwpVirtualKeyboardV1,
        request: zwp_virtual_keyboard_v1::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let has_a_keymap = shell
            .virtual_keyboard(raw)
            .is_some_and(|keyboard| keyboard.has_a_keymap());
        let needs_a_keymap = matches!(
            request,
            zwp_virtual_keyboard_v1::Request::Key { .. }
                | zwp_virtual_keyboard_v1::Request::Modifiers { .. }
        );

        if needs_a_keymap && !has_a_keymap {
            if shell.virtual_keyboard(raw).is_some() {
                raw.post_error(
                    zwp_virtual_keyboard_v1::Error::NoKeymap,
                    "a key means nothing without a keymap",
                );
            }

            return;
        }

        match request {
            zwp_virtual_keyboard_v1::Request::Keymap { format, fd, size } => {
                let Some(keyboard) = shell.virtual_keyboard(raw) else {
                    return;
                };

                if format != KeymapFormat::XkbV1 as u32 {
                    tracing::debug!(format, "a keymap of this kind is not known");
                    return;
                }

                if let Some(early) = keyboard.early.as_mut().filter(|early| !early.is_let) {
                    early.keymap = Some(UnreadKeymap { memory: fd, size });
                    return;
                }

                match shell.read_keymap(fd, size) {
                    Ok(layout) => shell.hears_a_stroke(raw, Stroke::Keymap(Rc::new(layout))),

                    Err(error) => tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "a virtual keyboard is left without its keymap"
                    ),
                }
            }

            zwp_virtual_keyboard_v1::Request::Key { time, key, state } => {
                let code = key;

                shell.hears_a_stroke(raw, Stroke::Key { time, code, state });
            }

            zwp_virtual_keyboard_v1::Request::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
            } => shell.hears_a_stroke(
                raw,
                Stroke::Modifiers(Modifiers {
                    pressed: mods_depressed,
                    latched: mods_latched,
                    locked: mods_locked,
                    group,
                }),
            ),

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwpVirtualKeyboardV1, (): &()) {
        shell.lose_a_virtual_keyboard(raw);
    }
}
