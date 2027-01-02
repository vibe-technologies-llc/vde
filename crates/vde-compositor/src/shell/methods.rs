use std::mem;

use vde_core::{Point, Rect, Size};
use vde_input::Change;
use vde_wm::{Along, Rules, Toward};
use wayland_protocols::wp::text_input::zv3::server::zwp_text_input_v3::ZwpTextInputV3;
use wayland_protocols_misc::{
    zwp_input_method_v2::server::{
        zwp_input_method_keyboard_grab_v2::{self, ZwpInputMethodKeyboardGrabV2},
        zwp_input_method_manager_v2::{self, ZwpInputMethodManagerV2},
        zwp_input_method_v2::{self, ZwpInputMethodV2},
        zwp_input_popup_surface_v2::{self, ZwpInputPopupSurfaceV2},
    },
    zwp_virtual_keyboard_v1::server::zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, Resource,
    backend::ClientId,
    protocol::wl_keyboard::{KeyState, KeymapFormat},
};

use super::{
    Placed, Shell,
    capture::Subject,
    frames::Piece,
    moving::{Cast, Kind, Who},
    surface::{Role, SurfaceId},
    writing::Written,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    Anew,
    Changed,
    Looked,
}

#[derive(Debug, Default)]
struct Answer {
    deleted: Option<(u32, u32)>,
    committed: Option<String>,
    composed: Option<(String, i32, i32)>,
}

#[derive(Debug)]
struct Method {
    raw: ZwpInputMethodV2,
    dones: u32,
    activated_at: u32,
    writes_into: Option<ZwpTextInputV3>,
    answer: Answer,
    grab: Option<ZwpInputMethodKeyboardGrabV2>,
}

#[derive(Debug)]
struct InputPopup {
    raw: ZwpInputPopupSurfaceV2,
    surface: SurfaceId,
    told: Option<Rect>,
}

#[derive(Debug, Default)]
pub struct Methods {
    method: Option<Method>,
    popups: Vec<InputPopup>,
    keys_of_the_grab: Vec<u32>,
}

impl Methods {
    pub(super) const fn has_popups(&self) -> bool {
        !self.popups.is_empty()
    }
}

impl Method {
    fn describe(&self, written: &Written) {
        if let Some(surrounding) = &written.surrounding {
            self.raw.surrounding_text(
                surrounding.text.clone(),
                surrounding.cursor,
                surrounding.anchor,
            );
            self.raw.text_change_cause(written.cause);
        }

        self.raw.content_type(written.hint, written.purpose);
    }

    fn done(&mut self) {
        self.raw.done();
        self.dones = self.dones.wrapping_add(1);
    }
}

impl Shell {
    pub(super) fn tell_the_method(&mut self, news: News) {
        let field = self
            .written_into()
            .and_then(|field| Some((field.raw.clone(), field.written.clone()?)));
        let has_popups = self.methods.has_popups();
        let Some(method) = &mut self.methods.method else {
            return;
        };

        let Some((raw, written)) = field else {
            if method.writes_into.take().is_some() {
                method.raw.deactivate();
                method.done();
                method.answer = Answer::default();
                self.is_stale |= has_popups;

                for popup in &mut self.methods.popups {
                    popup.told = None;
                }
            }

            return;
        };
        let is_anew = news == News::Anew || method.writes_into.as_ref() != Some(&raw);

        if !is_anew && news == News::Looked {
            return;
        }

        if is_anew {
            method.raw.activate();
            method.answer = Answer::default();
        }

        method.describe(&written);
        method.done();
        self.is_stale |= has_popups;

        if is_anew {
            method.activated_at = method.dones;
            method.writes_into = Some(raw);
            self.tell_the_grab_what_is_held();
        }
    }

    fn takes_a_method(&mut self, raw: ZwpInputMethodV2) {
        self.methods.method = Some(Method {
            raw,
            dones: 0,
            activated_at: 0,
            writes_into: None,
            answer: Answer::default(),
            grab: None,
        });
        self.tell_the_method(News::Looked);
    }

    fn takes_a_grab(&mut self, of: &ZwpInputMethodV2, grab: ZwpInputMethodKeyboardGrabV2) {
        if let Some(method) = self.method_of(of).filter(|_| grab.is_alive()) {
            method.grab = Some(grab);
            self.tell_the_grab_the_keymap();
            self.tell_the_grab_how_it_repeats();
            self.tell_the_grab_what_is_held();
        }
    }

    fn method_of(&mut self, raw: &ZwpInputMethodV2) -> Option<&mut Method> {
        self.methods
            .method
            .as_mut()
            .filter(|method| method.raw == *raw)
    }

    fn answer_the_field(&mut self, raw: &ZwpInputMethodV2, serial: u32) {
        let Some(method) = self.method_of(raw) else {
            return;
        };

        let answer = mem::take(&mut method.answer);
        let is_meant_for_it = (method.activated_at..=method.dones).contains(&serial);
        let writes_into = method.writes_into.clone().filter(|_| is_meant_for_it);

        let Some(field) = writes_into.and_then(|raw| self.field(&raw)) else {
            return;
        };

        if let Some((before, after)) = answer.deleted {
            field.raw.delete_surrounding_text(before, after);
        }

        if let Some(text) = answer.committed {
            field.raw.commit_string(Some(text));
        }

        if let Some((text, begin, end)) = answer.composed {
            field.raw.preedit_string(Some(text), begin, end);
        }

        field.raw.done(field.commits);
    }

    fn lose_the_method(&mut self, raw: &ZwpInputMethodV2) {
        let Some(method) = self.methods.method.take_if(|method| method.raw == *raw) else {
            return;
        };

        if let Some(field) = method.writes_into.and_then(|raw| self.field(&raw)) {
            field.raw.done(field.commits);
        }

        self.methods.popups.clear();
        self.let_go_of_virtual_keys_of(&method.raw);
        self.is_stale = true;
    }

    pub(super) fn take_back_the_input_methods(&mut self) {
        let refused = self
            .methods
            .method
            .as_ref()
            .filter(|method| !self.still_lets::<ZwpInputMethodManagerV2>(&method.raw))
            .map(|method| method.raw.clone());

        if let Some(raw) = refused {
            raw.unavailable();
            self.lose_the_method(&raw);
        }
    }

    fn grab(&self) -> Option<&ZwpInputMethodKeyboardGrabV2> {
        self.methods.method.as_ref()?.grab.as_ref()
    }

    fn grab_in_use(&self) -> Option<&ZwpInputMethodKeyboardGrabV2> {
        let method = self.methods.method.as_ref()?;

        let grab = method.grab.as_ref()?;
        let written = self.field(method.writes_into.as_ref()?)?.written.as_ref()?;

        let may_type_back = method
            .raw
            .client()
            .is_some_and(|client| self.lets::<ZwpVirtualKeyboardManagerV1>(&client));
        let is_in_use =
            may_type_back && !written.is_secret() && !self.is_locked() && !self.takes_all_keys();

        is_in_use.then_some(grab)
    }

    pub(super) fn is_taken_by_the_grab(&self, code: u32) -> bool {
        self.methods.keys_of_the_grab.contains(&code)
    }

    pub(super) fn let_the_method_have(&mut self, changes: Vec<Change>, time: u32) -> Vec<Change> {
        let is_in_use = self.grab_in_use().is_some();

        if !is_in_use && self.methods.keys_of_the_grab.is_empty() {
            return changes;
        }

        let grab = self.grab().cloned();
        let serial = self.next_serial();
        let modifiers = self.seat.held_modifiers();
        let held = &mut self.methods.keys_of_the_grab;

        changes
            .into_iter()
            .filter(|change| match *change {
                Change::Key {
                    code,
                    is_pressed: true,
                } => {
                    held.retain(|known| *known != code);

                    if let Some(grab) = grab.as_ref().filter(|_| is_in_use) {
                        held.push(code);
                        grab.key(serial, time, code, KeyState::Pressed);
                        false
                    } else {
                        true
                    }
                }

                Change::Key {
                    code,
                    is_pressed: false,
                } => {
                    let was_taken = held.contains(&code);

                    if was_taken {
                        held.retain(|known| *known != code);

                        if let Some(grab) = &grab {
                            grab.key(serial, time, code, KeyState::Released);
                        }
                    }

                    !was_taken
                }

                Change::Modifiers => {
                    if let Some(grab) = grab.as_ref().filter(|_| is_in_use) {
                        grab.modifiers(
                            serial,
                            modifiers.pressed,
                            modifiers.latched,
                            modifiers.locked,
                            modifiers.group,
                        );
                    }

                    true
                }
            })
            .collect()
    }

    fn tell_the_grab_what_is_held(&mut self) {
        let serial = self.next_serial();
        let modifiers = self.seat.held_modifiers();

        if let Some(grab) = self.grab() {
            grab.modifiers(
                serial,
                modifiers.pressed,
                modifiers.latched,
                modifiers.locked,
                modifiers.group,
            );
        }
    }

    pub(super) fn tell_the_grab_the_keymap(&self) {
        if let Some(grab) = self.grab() {
            let (memory, size) = self.seat.keymap();

            grab.keymap(KeymapFormat::XkbV1, memory, size);
        }
    }

    pub(super) fn tell_the_grab_how_it_repeats(&self) {
        let (a_second, after) = self.seat.repeating();

        if let Some(grab) = self.grab() {
            grab.repeat_info(a_second as i32, after as i32);
        }
    }

    pub(super) fn is_an_input_popup(&self, id: SurfaceId) -> bool {
        self.methods.popups.iter().any(|popup| popup.surface == id)
    }

    pub(super) fn is_typed_with(&self, id: SurfaceId) -> bool {
        let root = self.root_of(id);
        let types = || {
            self.surfaces.get(&root).is_some_and(|surface| {
                let program = surface.raw.id();
                let is_the_method = self
                    .methods
                    .method
                    .as_ref()
                    .is_some_and(|method| method.raw.id().same_client_as(&program));

                is_the_method || self.has_a_virtual_keyboard(&program)
            })
        };

        self.is_an_input_popup(root)
            || self.is_a_keyboard(root)
            || self.is_a_part_without_keys(root) && types()
    }

    pub(super) fn forget_the_input_popups_on(&mut self, id: SurfaceId) {
        self.methods.popups.retain(|popup| popup.surface != id);
    }

    pub fn caret(&self) -> Option<(f64, f64)> {
        let middle = |start: i32, size: i32| f64::from(start) + f64::from(size) / 2.0;
        let Rect { origin, size } = self.where_the_caret_is()?;

        Some((middle(origin.x, size.width), middle(origin.y, size.height)))
    }

    pub(super) fn where_the_caret_is(&self) -> Option<Rect> {
        let field = self.field_written_into()?;
        let caret = field.written.as_ref()?.caret?;
        let on = field.on?;
        let surface = self
            .placed_of(Subject::AllAtRest)
            .into_iter()
            .find(|placed| placed.surface == on && placed.piece == Piece::Picture)?
            .area;

        Some(moved(caret, surface.origin))
    }

    fn where_the_text_is(&self, placed: &[Placed]) -> Option<(Rect, Rect)> {
        let writes_into = self.methods.method.as_ref()?.writes_into.as_ref()?;

        let field = self.field(writes_into)?;
        let on = field.on?;
        let surface = placed
            .iter()
            .find(|placed| placed.surface == on && placed.piece == Piece::Picture)?
            .area;

        let text = field
            .written
            .as_ref()?
            .caret
            .map_or(surface, |caret| moved(caret, surface.origin));

        Some((text, self.screen_area_below(text)))
    }

    pub(super) fn cast_input_popups(&self, cast: &mut Cast) {
        if self.methods.popups.is_empty() || self.is_locked() {
            return;
        }

        let Some((text, screen)) = self.where_the_text_is(&cast.placed) else {
            return;
        };

        for popup in &self.methods.popups {
            let Some(size) = self.size_of(popup.surface) else {
                continue;
            };
            let area = beside(text, size, screen);

            cast.enters(
                (Who::Of(popup.surface), Kind::AtTheText),
                (area, area),
                screen,
                |placed| self.place(popup.surface, area.origin, placed),
            );
        }
    }

    pub(super) fn where_hidden_input_popups_will_be(
        &self,
        placed: &[Placed],
    ) -> Vec<(SurfaceId, Rect)> {
        if self.methods.popups.is_empty() {
            return Vec::new();
        }

        let Some((text, screen)) = self.where_the_text_is(placed) else {
            return Vec::new();
        };
        let dot = Size {
            width: 1,
            height: 1,
        };

        self.methods
            .popups
            .iter()
            .map(|popup| (popup.surface, beside(text, dot, screen)))
            .collect()
    }

    pub(super) fn tell_the_input_popups_where_the_text_is(&mut self) {
        let is_writing = self
            .methods
            .method
            .as_ref()
            .is_some_and(|method| method.writes_into.is_some());

        if self.methods.popups.is_empty() || !is_writing {
            return;
        }

        let Some((text, screen)) = self.where_the_text_is(&self.placed()) else {
            return;
        };
        let sizes: Vec<Size> = self
            .methods
            .popups
            .iter()
            .map(|popup| self.size_of(popup.surface).unwrap_or_default())
            .collect();

        for (popup, size) in self.methods.popups.iter_mut().zip(sizes) {
            let Point { x, y } = beside(text, size, screen).origin;

            let from_the_popup = moved(text, Point { x: -x, y: -y });

            if popup.told.replace(from_the_popup) != Some(from_the_popup) {
                popup.raw.text_input_rectangle(
                    from_the_popup.origin.x,
                    from_the_popup.origin.y,
                    from_the_popup.size.width,
                    from_the_popup.size.height,
                );
            }
        }
    }

    fn take_an_input_popup(
        &mut self,
        method: &ZwpInputMethodV2,
        raw: ZwpInputPopupSurfaceV2,
        surface: Option<SurfaceId>,
    ) {
        const ROLE_IS_TAKEN: u32 = 0;

        if self.method_of(method).is_none() || !raw.is_alive() {
            return;
        }

        let has_one = surface.is_some_and(|id| self.is_an_input_popup(id));
        let known = surface.and_then(|id| Some((id, self.surfaces.get_mut(&id)?)));
        let Some((id, known)) = known.filter(|(_, known)| {
            matches!(known.role, None | Some(Role::InputPopup)) && known.shell.is_none() && !has_one
        }) else {
            method.post_error(ROLE_IS_TAKEN, "the surface is something else already");
            return;
        };

        known.role = Some(Role::InputPopup);
        self.methods.popups.push(InputPopup {
            raw,
            surface: id,
            told: None,
        });
        self.tell_likely_scale(id);
        self.is_stale = true;
    }
}

fn moved(rect: Rect, by: Point) -> Rect {
    Rect {
        origin: Point {
            x: rect.origin.x.saturating_add(by.x),
            y: rect.origin.y.saturating_add(by.y),
        },
        size: rect.size,
    }
}

fn beside(text: Rect, size: Size, screen: Rect) -> Rect {
    let rules = Rules {
        across: Along {
            length: size.width,
            beside: text.origin.x,
            beside_length: text.size.width,
            anchor: Toward::Start,
            gravity: Toward::End,
            slides: true,
            ..Along::default()
        },
        down: Along {
            length: size.height,
            beside: text.origin.y,
            beside_length: text.size.height,
            anchor: Toward::End,
            gravity: Toward::End,
            flips: true,
            slides: true,
            ..Along::default()
        },
        is_reactive: true,
    };

    rules.area(Point::default(), screen)
}

impl Dispatch<ZwpInputMethodManagerV2, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        _: &ZwpInputMethodManagerV2,
        request: zwp_input_method_manager_v2::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let zwp_input_method_manager_v2::Request::GetInputMethod { input_method, .. } = request
        else {
            return;
        };
        let raw = data.init(input_method, ());

        shell.gives_or_asks::<ZwpInputMethodManagerV2>(client, move |shell, may| {
            if !raw.is_alive() {
                return;
            }

            if may && shell.methods.method.is_none() {
                shell.takes_a_method(raw);
            } else {
                raw.unavailable();
            }
        });
    }
}

impl Dispatch<ZwpInputMethodV2, ()> for Shell {
    fn request(
        shell: &mut Self,
        client: &Client,
        raw: &ZwpInputMethodV2,
        request: zwp_input_method_v2::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            zwp_input_method_v2::Request::CommitString { text } => {
                if let Some(method) = shell.method_of(raw) {
                    method.answer.committed = Some(text);
                }
            }

            zwp_input_method_v2::Request::SetPreeditString {
                text,
                cursor_begin,
                cursor_end,
            } => {
                let is_within =
                    |at: i32| usize::try_from(at).is_ok_and(|at| text.is_char_boundary(at));
                let is_sound = is_within(cursor_begin) && is_within(cursor_end);
                let (begin, end) = if is_sound {
                    (cursor_begin, cursor_end)
                } else {
                    (-1, -1)
                };

                if let Some(method) = shell.method_of(raw) {
                    method.answer.composed = Some((text, begin, end));
                }
            }

            zwp_input_method_v2::Request::DeleteSurroundingText {
                before_length,
                after_length,
            } => {
                if let Some(method) = shell.method_of(raw) {
                    method.answer.deleted = Some((before_length, after_length));
                }
            }

            zwp_input_method_v2::Request::Commit { serial } => {
                shell.answer_the_field(raw, serial);
            }

            zwp_input_method_v2::Request::GetInputPopupSurface { id, surface } => {
                let made = data.init(id, ());
                let surface = surface.data::<SurfaceId>().copied();
                let method = raw.clone();

                shell.after_the_question::<ZwpInputMethodManagerV2>(client, move |shell, _| {
                    shell.take_an_input_popup(&method, made, surface);
                });
            }

            zwp_input_method_v2::Request::GrabKeyboard { keyboard } => {
                let made = data.init(keyboard, ());
                let method = raw.clone();

                shell.after_the_question::<ZwpInputMethodManagerV2>(client, move |shell, _| {
                    shell.takes_a_grab(&method, made);
                });
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwpInputMethodV2, (): &()) {
        shell.lose_the_method(raw);
    }
}

impl Dispatch<ZwpInputMethodKeyboardGrabV2, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwpInputMethodKeyboardGrabV2,
        _: zwp_input_method_keyboard_grab_v2::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwpInputMethodKeyboardGrabV2, (): &()) {
        let Some(method) = &mut shell.methods.method else {
            return;
        };

        if method.grab.take_if(|grab| grab == raw).is_some() {
            let method = method.raw.clone();

            shell.let_go_of_virtual_keys_of(&method);
        }
    }
}

impl Dispatch<ZwpInputPopupSurfaceV2, ()> for Shell {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwpInputPopupSurfaceV2,
        _: zwp_input_popup_surface_v2::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwpInputPopupSurfaceV2, (): &()) {
        shell.methods.popups.retain(|popup| popup.raw != *raw);
        shell.is_stale = true;
    }
}
