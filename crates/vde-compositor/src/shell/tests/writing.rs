use std::{
    fs::File,
    os::{
        fd::{AsFd, OwnedFd},
        unix::fs::FileExt,
    },
    time::Duration,
};

use rustix::fs::{MemfdFlags, memfd_create};
use vde_config::{Permitted, Powers, Strangers};
use vde_core::{Point, Rect, Size};
use vde_input::Input;
use vde_protocol::client::vde_shell_v1::{Pasting, VdeShellV1, Way};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop,
    protocol::{
        wl_keyboard::{KeyState, KeymapFormat},
        wl_seat::WlSeat,
        wl_surface::WlSurface,
    },
};
use wayland_protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3::ZwpTextInputManagerV3,
    zwp_text_input_v3::{self, ChangeCause, ContentHint, ContentPurpose, ZwpTextInputV3},
};
use wayland_protocols_misc::{
    zwp_input_method_v2::client::{
        zwp_input_method_keyboard_grab_v2::{self, ZwpInputMethodKeyboardGrabV2},
        zwp_input_method_manager_v2::ZwpInputMethodManagerV2,
        zwp_input_method_v2::{self, ZwpInputMethodV2},
        zwp_input_popup_surface_v2::{self, ZwpInputPopupSurfaceV2},
    },
    zwp_virtual_keyboard_v1::client::{
        zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
        zwp_virtual_keyboard_v1::{self, ZwpVirtualKeyboardV1},
    },
};

use super::{
    BUTTON, Desk, Guest, Heard, LEFT, LETTER, MENU, Pane, Program, SHIFT, Typed,
    launcher::{launcher_by, typed},
    locking::Locker,
    parts::{PART, overlay},
    screen,
};
use crate::shell::Visitor;

const OTHER_LETTER: u16 = 31;
const CANDIDATES: Size = Size {
    width: 100,
    height: 40,
};
const OF_ANOTHER_KIND: &str = "xkb_keymap { made for a test };";

#[derive(Debug, Default)]
pub struct Notes {
    field: Vec<Field>,
    method: Vec<Method>,
    grab: Vec<Grab>,
    text_at: Vec<Rect>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Field {
    Enter,
    Leave,
    Composed(Option<String>, i32, i32),
    Committed(Option<String>),
    Deleted(u32, u32),
    Done(u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Method {
    Activate,
    Deactivate,
    Surrounding(String, u32, u32),
    Cause(ChangeCause),
    Content(ContentHint, ContentPurpose),
    Done,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Grab {
    Keymap(String),
    Key(u32, bool),
    Modifiers(u32),
    Repeats(i32, i32),
}

struct App {
    program: Program,
    field: ZwpTextInputV3,
    pane: Pane,
}

struct Composer {
    program: Program,
    raw: ZwpInputMethodV2,
}

struct Candidates {
    surface: WlSurface,
    raw: ZwpInputPopupSurfaceV2,
}

impl Dispatch<ZwpTextInputV3, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwpTextInputV3,
        event: zwp_text_input_v3::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.written.field.push(match event {
            zwp_text_input_v3::Event::Enter { .. } => Field::Enter,
            zwp_text_input_v3::Event::Leave { .. } => Field::Leave,
            zwp_text_input_v3::Event::PreeditString {
                text,
                cursor_begin,
                cursor_end,
            } => Field::Composed(text, cursor_begin, cursor_end),
            zwp_text_input_v3::Event::CommitString { text } => Field::Committed(text),
            zwp_text_input_v3::Event::DeleteSurroundingText {
                before_length,
                after_length,
            } => Field::Deleted(before_length, after_length),
            zwp_text_input_v3::Event::Done { serial } => Field::Done(serial),
            _ => return,
        });
    }
}

impl Dispatch<ZwpInputMethodV2, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwpInputMethodV2,
        event: zwp_input_method_v2::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.written.method.push(match event {
            zwp_input_method_v2::Event::Activate => Method::Activate,
            zwp_input_method_v2::Event::Deactivate => Method::Deactivate,
            zwp_input_method_v2::Event::SurroundingText {
                text,
                cursor,
                anchor,
            } => Method::Surrounding(text, cursor, anchor),
            zwp_input_method_v2::Event::TextChangeCause {
                cause: WEnum::Value(cause),
            } => Method::Cause(cause),
            zwp_input_method_v2::Event::ContentType {
                hint: WEnum::Value(hint),
                purpose: WEnum::Value(purpose),
            } => Method::Content(hint, purpose),
            zwp_input_method_v2::Event::Done => Method::Done,
            zwp_input_method_v2::Event::Unavailable => Method::Unavailable,
            _ => return,
        });
    }
}

impl Dispatch<ZwpInputMethodKeyboardGrabV2, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwpInputMethodKeyboardGrabV2,
        event: zwp_input_method_keyboard_grab_v2::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.written.grab.push(match event {
            zwp_input_method_keyboard_grab_v2::Event::Keymap { fd, size, .. } => {
                Grab::Keymap(keymap_in(fd, size))
            }

            zwp_input_method_keyboard_grab_v2::Event::Key { key, state, .. } => {
                Grab::Key(key, state == WEnum::Value(KeyState::Pressed))
            }

            zwp_input_method_keyboard_grab_v2::Event::Modifiers { mods_depressed, .. } => {
                Grab::Modifiers(mods_depressed)
            }

            zwp_input_method_keyboard_grab_v2::Event::RepeatInfo { rate, delay } => {
                Grab::Repeats(rate, delay)
            }

            _ => return,
        });
    }
}

impl Dispatch<ZwpInputPopupSurfaceV2, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwpInputPopupSurfaceV2,
        event: zwp_input_popup_surface_v2::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwp_input_popup_surface_v2::Event::TextInputRectangle {
            x,
            y,
            width,
            height,
        } = event
        {
            heard.written.text_at.push(Rect::new(x, y, width, height));
        }
    }
}

delegate_noop!(Heard: ZwpTextInputManagerV3);
delegate_noop!(Heard: ZwpInputMethodManagerV2);
delegate_noop!(Heard: ZwpVirtualKeyboardManagerV1);
delegate_noop!(Heard: ZwpVirtualKeyboardV1);

impl App {
    fn enters(desk: &mut Desk) -> Self {
        let mut program = desk.enter();

        program.seat();

        let field = program.field();
        let pane = program.opened(desk, 400, 300);

        Self {
            program,
            field,
            pane,
        }
    }

    fn writes(&mut self, desk: &mut Desk, caret: Rect) {
        self.field.enable();
        self.field.set_cursor_rectangle(
            caret.origin.x,
            caret.origin.y,
            caret.size.width,
            caret.size.height,
        );
        self.field.commit();
        desk.talk(&mut self.program);
    }

    fn heard(&mut self, desk: &mut Desk) -> Vec<Field> {
        desk.talk(&mut self.program);
        std::mem::take(&mut self.program.heard.written.field)
    }

    fn typed(&mut self, desk: &mut Desk) -> Vec<Typed> {
        desk.talk(&mut self.program);
        std::mem::take(&mut self.program.heard.typed)
    }
}

impl Composer {
    fn enters(desk: &mut Desk) -> Self {
        let mut program = desk.enter();

        let raw = program.method();

        desk.talk(&mut program);
        Self { program, raw }
    }

    fn heard(&mut self, desk: &mut Desk) -> Vec<Method> {
        desk.talk(&mut self.program);
        std::mem::take(&mut self.program.heard.written.method)
    }

    fn grabbed(&mut self, desk: &mut Desk) -> Vec<Grab> {
        desk.talk(&mut self.program);
        std::mem::take(&mut self.program.heard.written.grab)
    }

    fn grabs(&mut self, desk: &mut Desk) -> ZwpInputMethodKeyboardGrabV2 {
        let grab = self.raw.grab_keyboard(&self.program.handle, ());

        desk.talk(&mut self.program);
        grab
    }

    fn shows_candidates(&mut self, desk: &mut Desk) -> Candidates {
        let surface = self.program.surface();

        let raw = self
            .raw
            .get_input_popup_surface(&surface, &self.program.handle, ());

        surface.attach(
            Some(&self.program.buffer(CANDIDATES.width, CANDIDATES.height)),
            0,
            0,
        );
        surface.commit();
        desk.talk(&mut self.program);
        Candidates { surface, raw }
    }

    fn answers(&mut self, desk: &mut Desk, text: &str, serial: u32) {
        self.raw.commit_string(text.to_owned());
        self.raw.commit(serial);
        desk.talk(&mut self.program);
    }
}

impl Program {
    fn field(&self) -> ZwpTextInputV3 {
        self.global::<ZwpTextInputManagerV3>().get_text_input(
            &self.global::<WlSeat>(),
            &self.handle,
            (),
        )
    }

    fn method(&self) -> ZwpInputMethodV2 {
        self.global::<ZwpInputMethodManagerV2>().get_input_method(
            &self.global::<WlSeat>(),
            &self.handle,
            (),
        )
    }

    pub fn virtual_keyboard(&self) -> ZwpVirtualKeyboardV1 {
        self.global::<ZwpVirtualKeyboardManagerV1>()
            .create_virtual_keyboard(&self.global::<WlSeat>(), &self.handle, ())
    }
}

fn given(keymap: &str) -> (OwnedFd, u32) {
    let memory = File::from(memfd_create("keymap", MemfdFlags::CLOEXEC).unwrap());

    memory.write_all_at(keymap.as_bytes(), 0).unwrap();
    memory.write_all_at(&[0], keymap.len() as u64).unwrap();
    (memory.into(), keymap.len() as u32 + 1)
}

fn keymap_in(memory: OwnedFd, size: u32) -> String {
    let mut text = vec![0; size as usize];

    File::from(memory).read_exact_at(&mut text, 0).unwrap();
    text.pop();
    String::from_utf8(text).unwrap()
}

pub fn types_keymap(keyboard: &ZwpVirtualKeyboardV1, keymap: &str) {
    let (memory, size) = given(keymap);

    keyboard.keymap(KeymapFormat::XkbV1 as u32, memory.as_fd(), size);
}

pub fn strikes(keyboard: &ZwpVirtualKeyboardV1, code: u16) {
    keyboard.key(1, code.into(), 1);
    keyboard.key(2, code.into(), 0);
}

pub fn keymap_of(program: &Program) -> String {
    let (memory, size) = program.heard.keymap.as_ref().unwrap();

    keymap_in(memory.try_clone().unwrap(), *size)
}

fn key(desk: &mut Desk, code: u16, is_pressed: bool) {
    desk.hear(Input::Key { code, is_pressed });
}

fn keys_of(typed: &[Typed]) -> Vec<(u32, bool)> {
    typed
        .iter()
        .filter_map(|typed| match typed {
            Typed::Key { code, is_pressed } => Some((*code, *is_pressed)),
            _ => None,
        })
        .collect()
}

fn pressed(code: u16) -> (u32, bool) {
    (code.into(), true)
}

fn released(code: u16) -> (u32, bool) {
    (code.into(), false)
}

fn drawn(desk: &mut Desk) {
    desk.shell.was_stale(Duration::ZERO);
}

const fn caret() -> Rect {
    Rect::new(10, 20, 2, 16)
}

#[test]
fn a_letter_no_key_types_is_written_from_afar_into_the_text_field_and_never_into_a_secret_one() {
    const EURO: u32 = 0x0100_20ac;

    let mut desk = Desk::new();

    let mut app = App::enters(&mut desk);
    let mut helper = desk.let_in(PART);

    let remote = helper
        .global::<VdeShellV1>()
        .get_remote(1, &helper.handle, ());

    app.writes(&mut desk, caret());
    desk.talk(&mut helper);
    app.heard(&mut desk);
    app.typed(&mut desk);
    remote.symbol(EURO, 1);
    remote.symbol(EURO, 0);
    desk.talk(&mut helper);

    assert_eq!(
        app.heard(&mut desk),
        [
            Field::Committed(Some("\u{20ac}".to_owned())),
            Field::Done(1)
        ]
    );
    assert_eq!(keys_of(&app.typed(&mut desk)), []);

    app.field
        .set_content_type(ContentHint::None, ContentPurpose::Password);
    app.field.commit();
    desk.talk(&mut app.program);
    remote.symbol(EURO, 1);
    desk.talk(&mut helper);

    assert_eq!(app.heard(&mut desk), []);
    assert_eq!(keys_of(&app.typed(&mut desk)), []);
}

#[test]
fn a_text_field_and_an_input_method_hold_a_whole_conversation() {
    let mut desk = Desk::new();

    let mut composer = Composer::enters(&mut desk);
    let mut app = App::enters(&mut desk);

    assert_eq!(app.heard(&mut desk), [Field::Enter]);
    assert_eq!(composer.heard(&mut desk), []);

    app.field.enable();
    app.field.set_surrounding_text("ni hao".to_owned(), 2, 2);
    app.field
        .set_content_type(ContentHint::Spellcheck, ContentPurpose::Name);
    app.field.commit();
    desk.talk(&mut app.program);

    assert_eq!(
        composer.heard(&mut desk),
        [
            Method::Activate,
            Method::Surrounding("ni hao".to_owned(), 2, 2),
            Method::Cause(ChangeCause::InputMethod),
            Method::Content(ContentHint::Spellcheck, ContentPurpose::Name),
            Method::Done,
        ]
    );

    composer.raw.set_preedit_string("你".to_owned(), 3, 3);
    composer.raw.commit(1);
    desk.talk(&mut composer.program);

    assert_eq!(
        app.heard(&mut desk),
        [Field::Composed(Some("你".to_owned()), 3, 3), Field::Done(1)]
    );

    composer.raw.delete_surrounding_text(2, 0);
    composer.raw.commit_string("你好".to_owned());
    composer.raw.commit(1);
    desk.talk(&mut composer.program);

    assert_eq!(
        app.heard(&mut desk),
        [
            Field::Deleted(2, 0),
            Field::Committed(Some("你好".to_owned())),
            Field::Done(1)
        ]
    );

    app.field.set_surrounding_text("你好".to_owned(), 6, 6);
    app.field.set_text_change_cause(ChangeCause::Other);
    app.field.commit();
    desk.talk(&mut app.program);

    assert_eq!(
        composer.heard(&mut desk),
        [
            Method::Surrounding("你好".to_owned(), 6, 6),
            Method::Cause(ChangeCause::Other),
            Method::Content(ContentHint::Spellcheck, ContentPurpose::Name),
            Method::Done,
        ]
    );

    composer.raw.set_preedit_string("你".to_owned(), 1, 1);
    composer.raw.commit(2);
    desk.talk(&mut composer.program);

    assert_eq!(
        app.heard(&mut desk),
        [
            Field::Composed(Some("你".to_owned()), -1, -1),
            Field::Done(2)
        ]
    );

    app.field.disable();
    app.field.commit();
    desk.talk(&mut app.program);

    assert_eq!(
        composer.heard(&mut desk),
        [Method::Deactivate, Method::Done]
    );
}

#[test]
fn text_around_the_cursor_that_splits_a_letter_is_not_passed_on() {
    let mut desk = Desk::new();

    let mut composer = Composer::enters(&mut desk);
    let mut app = App::enters(&mut desk);

    app.field.enable();
    app.field.set_surrounding_text("é".to_owned(), 1, 1);
    app.field.commit();
    desk.talk(&mut app.program);

    assert_eq!(
        composer.heard(&mut desk),
        [
            Method::Activate,
            Method::Content(ContentHint::None, ContentPurpose::Normal),
            Method::Done,
        ]
    );
}

#[test]
fn only_one_text_field_is_written_into_and_only_the_one_that_has_the_keys() {
    let mut desk = Desk::new();

    let mut composer = Composer::enters(&mut desk);
    let mut app = App::enters(&mut desk);

    let second = app.program.field();

    assert_eq!(app.heard(&mut desk), [Field::Enter, Field::Enter]);

    app.writes(&mut desk, caret());
    second.enable();
    second.commit();
    desk.talk(&mut app.program);
    composer.heard(&mut desk);
    composer.answers(&mut desk, "a", 1);

    assert_eq!(
        app.heard(&mut desk),
        [Field::Committed(Some("a".to_owned())), Field::Done(1)]
    );

    let mut other = App::enters(&mut desk);

    assert_eq!(app.heard(&mut desk), [Field::Leave, Field::Leave]);
    assert_eq!(
        composer.heard(&mut desk),
        [Method::Deactivate, Method::Done]
    );

    app.writes(&mut desk, caret());

    assert_eq!(composer.heard(&mut desk), []);
    assert_eq!(other.heard(&mut desk), [Field::Enter]);
}

#[test]
fn an_answer_that_was_written_for_another_field_or_never_asked_for_goes_nowhere() {
    let mut desk = Desk::new();

    let mut composer = Composer::enters(&mut desk);
    let mut app = App::enters(&mut desk);

    composer.answers(&mut desk, "early", 0);
    app.writes(&mut desk, caret());
    app.heard(&mut desk);
    composer.answers(&mut desk, "stale", 0);
    composer.answers(&mut desk, "ahead", 2);

    assert_eq!(app.heard(&mut desk), []);

    composer.raw.set_preedit_string("left".to_owned(), 0, 0);
    app.field.enable();
    app.field.commit();
    desk.talk(&mut app.program);
    composer.answers(&mut desk, "for the one before", 1);

    assert_eq!(app.heard(&mut desk), []);

    composer.answers(&mut desk, "for this one", 2);

    assert_eq!(
        app.heard(&mut desk),
        [
            Field::Committed(Some("for this one".to_owned())),
            Field::Done(2)
        ]
    );
}

#[test]
fn a_second_input_method_is_told_that_it_is_not_wanted() {
    let mut desk = Desk::new();

    let mut first = Composer::enters(&mut desk);
    let mut second = Composer::enters(&mut desk);
    let mut app = App::enters(&mut desk);

    assert_eq!(second.heard(&mut desk), [Method::Unavailable]);

    let _grab = second.grabs(&mut desk);
    let _popup = second.shows_candidates(&mut desk);

    app.writes(&mut desk, caret());
    app.heard(&mut desk);
    second.answers(&mut desk, "nothing", 0);
    key(&mut desk, LETTER, true);

    assert_eq!(second.grabbed(&mut desk), []);
    assert_eq!(second.heard(&mut desk), []);
    assert_eq!(app.heard(&mut desk), []);
    assert_eq!(keys_of(&app.typed(&mut desk)), [pressed(LETTER)]);
    assert_eq!(desk.areas().len(), 1);
    assert_eq!(first.heard(&mut desk)[0], Method::Activate);
}

#[test]
fn either_side_may_die_at_any_moment() {
    let mut desk = Desk::new();

    let mut composer = Composer::enters(&mut desk);
    let mut app = App::enters(&mut desk);
    let _grab = composer.grabs(&mut desk);
    let _popup = composer.shows_candidates(&mut desk);

    app.writes(&mut desk, caret());
    composer.raw.set_preedit_string("ni".to_owned(), 2, 2);
    composer.raw.commit(1);
    desk.talk(&mut composer.program);
    app.heard(&mut desk);
    key(&mut desk, LETTER, true);
    drop(composer);

    assert_eq!(app.heard(&mut desk), [Field::Done(1)]);
    assert_eq!(desk.areas().len(), 1);

    key(&mut desk, LETTER, false);
    key(&mut desk, OTHER_LETTER, true);

    assert_eq!(keys_of(&app.typed(&mut desk)), [pressed(OTHER_LETTER)]);

    let mut next = Composer::enters(&mut desk);

    assert_eq!(next.heard(&mut desk)[0], Method::Activate);

    let _grab = next.grabs(&mut desk);
    let _popup = next.shows_candidates(&mut desk);

    drop(app);

    let mut later = desk.enter();

    desk.talk(&mut later);
    drawn(&mut desk);

    assert_eq!(next.heard(&mut desk), [Method::Deactivate, Method::Done]);
    assert_eq!(desk.areas(), []);
}

#[test]
fn what_is_taken_from_the_keyboard_comes_back_through_a_keyboard_of_the_method() {
    let mut desk = Desk::new();

    let mut composer = Composer::enters(&mut desk);
    let mut app = App::enters(&mut desk);
    let grab = composer.grabs(&mut desk);

    let own = keymap_of(&app.program);
    let told = composer.grabbed(&mut desk);

    assert_eq!(
        told,
        [
            Grab::Keymap(own.clone()),
            Grab::Repeats(25, 600),
            Grab::Modifiers(0),
        ]
    );

    app.typed(&mut desk);
    key(&mut desk, LETTER, true);
    key(&mut desk, LETTER, false);

    assert_eq!(
        keys_of(&app.typed(&mut desk)),
        [pressed(LETTER), released(LETTER)]
    );
    assert_eq!(composer.grabbed(&mut desk), []);

    app.writes(&mut desk, caret());
    composer.grabbed(&mut desk);

    let keyboard = composer.program.virtual_keyboard();

    types_keymap(&keyboard, &own);
    key(&mut desk, LETTER, true);
    key(&mut desk, LETTER, false);

    assert_eq!(app.typed(&mut desk), []);
    assert_eq!(
        composer.grabbed(&mut desk),
        [
            Grab::Key(LETTER.into(), true),
            Grab::Key(LETTER.into(), false)
        ]
    );

    app.program.heard.keymap = None;
    strikes(&keyboard, LETTER);
    desk.talk(&mut composer.program);

    assert_eq!(
        keys_of(&app.typed(&mut desk)),
        [pressed(LETTER), released(LETTER)]
    );
    assert!(app.program.heard.keymap.is_none());

    key(&mut desk, SHIFT, true);

    assert!(
        app.typed(&mut desk)
            .contains(&Typed::Modifiers { pressed: 1 })
    );
    assert_eq!(
        composer.grabbed(&mut desk),
        [Grab::Key(SHIFT.into(), true), Grab::Modifiers(1)]
    );

    key(&mut desk, SHIFT, false);
    key(&mut desk, OTHER_LETTER, true);
    keyboard.key(3, OTHER_LETTER.into(), 1);
    desk.talk(&mut composer.program);
    app.typed(&mut desk);
    grab.release();
    desk.talk(&mut composer.program);

    assert_eq!(keys_of(&app.typed(&mut desk)), [released(OTHER_LETTER)]);

    key(&mut desk, OTHER_LETTER, false);
    key(&mut desk, LETTER, true);

    assert_eq!(keys_of(&app.typed(&mut desk)), [pressed(LETTER)]);
}

#[test]
fn an_input_method_waits_for_the_answer_with_the_keys_it_asked_for() {
    for span in [1, 0] {
        let mut desk = Desk::over(Permitted {
            powers: Powers {
                unknown: Strangers::Asked,
                ..Powers::default()
            },
            ..Permitted::default()
        });

        let mut part = desk.let_in(PART);
        let mut app = App::enters(&mut desk);

        let captures = part.global::<VdeShellV1>().get_captures(&part.handle, ());

        desk.talk(&mut part);

        let program = desk.let_in_as(Visitor {
            program: Some("/usr/bin/composer".to_owned()),
            ..Guest::Program.into()
        });

        let raw = program.method();

        app.writes(&mut desk, caret());

        let mut composer = Composer { program, raw };

        let _grab = composer.grabs(&mut desk);

        assert_eq!(composer.heard(&mut desk), []);
        assert_eq!(composer.grabbed(&mut desk), []);

        captures.answer_wanted(1, span);
        desk.talk(&mut part);

        if span == 0 {
            assert_eq!(composer.heard(&mut desk), [Method::Unavailable]);
            assert_eq!(composer.grabbed(&mut desk), []);
        } else {
            assert!(composer.heard(&mut desk).contains(&Method::Activate));
            assert!(!composer.grabbed(&mut desk).is_empty());
        }
    }
}

#[test]
fn what_a_key_of_the_desktop_strikes_and_a_password_go_past_the_input_method() {
    let mut desk = Desk::new();

    let mut composer = Composer::enters(&mut desk);
    let mut app = App::enters(&mut desk);
    let _grab = composer.grabs(&mut desk);
    let _keyboard = composer.program.virtual_keyboard();

    app.writes(&mut desk, caret());
    app.typed(&mut desk);
    composer.grabbed(&mut desk);
    desk.shell.strike(&[], LETTER);

    assert_eq!(
        keys_of(&app.typed(&mut desk)),
        [pressed(LETTER), released(LETTER)]
    );
    assert_eq!(composer.grabbed(&mut desk), []);

    for (hint, purpose) in [
        (ContentHint::None, ContentPurpose::Password),
        (ContentHint::None, ContentPurpose::Pin),
        (ContentHint::HiddenText, ContentPurpose::Normal),
    ] {
        app.field.set_content_type(hint, purpose);
        app.field.commit();
        desk.talk(&mut app.program);
        key(&mut desk, LETTER, true);
        key(&mut desk, LETTER, false);

        assert_eq!(
            keys_of(&app.typed(&mut desk)),
            [pressed(LETTER), released(LETTER)],
            "{purpose:?}"
        );
        assert!(
            composer
                .grabbed(&mut desk)
                .iter()
                .all(|told| !matches!(told, Grab::Key(..)))
        );
    }
}

#[test]
fn an_input_method_that_may_not_type_back_takes_no_keys() {
    let mut desk = Desk::new();

    let mut composer = Composer::enters(&mut desk);
    let mut app = App::enters(&mut desk);
    let _grab = composer.grabs(&mut desk);

    app.writes(&mut desk, caret());
    app.typed(&mut desk);
    desk.shell
        .offers(super::offering::nobody_gets::<ZwpVirtualKeyboardManagerV1>());
    key(&mut desk, LETTER, true);

    assert_eq!(keys_of(&app.typed(&mut desk)), [pressed(LETTER)]);
}

#[test]
fn a_virtual_keyboard_types_with_its_own_keymap_until_a_real_key_is_pressed() {
    let mut desk = Desk::new();

    let mut app = App::enters(&mut desk);
    let mut tool = desk.enter();

    let keyboard = tool.virtual_keyboard();

    let own = keymap_of(&app.program);

    app.typed(&mut desk);
    types_keymap(&keyboard, OF_ANOTHER_KIND);
    keyboard.modifiers(4, 0, 0, 0);
    strikes(&keyboard, LETTER);
    desk.talk(&mut tool);

    assert_eq!(
        app.typed(&mut desk),
        [
            Typed::Modifiers { pressed: 4 },
            Typed::Key {
                code: LETTER.into(),
                is_pressed: true
            },
            Typed::Key {
                code: LETTER.into(),
                is_pressed: false
            },
        ]
    );
    assert_eq!(keymap_of(&app.program), OF_ANOTHER_KIND);

    key(&mut desk, OTHER_LETTER, true);

    assert_eq!(
        app.typed(&mut desk),
        [
            Typed::Modifiers { pressed: 0 },
            Typed::Key {
                code: OTHER_LETTER.into(),
                is_pressed: true
            },
        ]
    );
    assert_eq!(keymap_of(&app.program), own);
}

#[test]
fn a_virtual_keyboard_that_is_gone_holds_nothing_down() {
    let mut desk = Desk::new();

    let mut app = App::enters(&mut desk);
    let mut tool = desk.enter();

    let keyboard = tool.virtual_keyboard();

    app.typed(&mut desk);
    types_keymap(&keyboard, OF_ANOTHER_KIND);
    keyboard.modifiers(4, 0, 0, 0);
    keyboard.key(1, LETTER.into(), 1);
    desk.talk(&mut tool);
    app.typed(&mut desk);
    drop((tool, keyboard));

    let mut later = desk.enter();

    desk.talk(&mut later);

    assert_eq!(
        app.typed(&mut desk),
        [
            Typed::Key {
                code: LETTER.into(),
                is_pressed: false
            },
            Typed::Modifiers { pressed: 0 },
        ]
    );
}

#[test]
fn a_virtual_keyboard_types_nothing_before_it_gave_a_keymap_it_can_be_read_from() {
    let mut desk = Desk::new();

    let _app = App::enters(&mut desk);

    for size in [u32::MAX, 0] {
        let mut tool = desk.enter();

        let keyboard = tool.virtual_keyboard();
        let (memory, _) = given(OF_ANOTHER_KIND);

        keyboard.keymap(KeymapFormat::XkbV1 as u32, memory.as_fd(), size);
        keyboard.key(1, LETTER.into(), 1);

        assert!(!desk.is_heard_by(&mut tool));
        assert_eq!(
            tool.fault(),
            Some((
                "zwp_virtual_keyboard_v1".to_owned(),
                zwp_virtual_keyboard_v1::Error::NoKeymap as u32
            ))
        );
    }

    let mut tool = desk.enter();

    let keyboard = tool.virtual_keyboard();
    let (from, into) = std::io::pipe().unwrap();

    keyboard.keymap(KeymapFormat::XkbV1 as u32, from.as_fd(), 16);
    keyboard.key(1, LETTER.into(), 1);

    assert!(!desk.is_heard_by(&mut tool));

    drop(into);
}

#[test]
fn a_virtual_keyboard_ignores_a_keymap_in_a_file_that_is_not_in_memory() {
    let mut desk = Desk::new();

    let mut app = App::enters(&mut desk);
    let mut tool = desk.enter();

    let keyboard = tool.virtual_keyboard();
    let on_disk = File::open(std::env::current_exe().unwrap()).unwrap();

    keyboard.keymap(KeymapFormat::XkbV1 as u32, on_disk.as_fd(), 16);
    keyboard.key(1, LETTER.into(), 1);

    assert!(!desk.is_heard_by(&mut tool));
    assert_eq!(
        tool.fault(),
        Some((
            "zwp_virtual_keyboard_v1".to_owned(),
            zwp_virtual_keyboard_v1::Error::NoKeymap as u32
        ))
    );

    let mut allowed = desk.enter();

    let keyboard = allowed.virtual_keyboard();
    let unsealed = File::from(
        memfd_create("keymap", MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING).unwrap(),
    );

    unsealed
        .write_all_at(OF_ANOTHER_KIND.as_bytes(), 0)
        .unwrap();
    unsealed
        .write_all_at(&[0], OF_ANOTHER_KIND.len() as u64)
        .unwrap();

    app.typed(&mut desk);
    keyboard.keymap(
        KeymapFormat::XkbV1 as u32,
        unsealed.as_fd(),
        OF_ANOTHER_KIND.len() as u32 + 1,
    );
    strikes(&keyboard, LETTER);
    desk.talk(&mut allowed);
    app.typed(&mut desk);

    assert_eq!(keymap_of(&app.program), OF_ANOTHER_KIND);
}

#[test]
fn a_virtual_keyboard_neither_leaves_the_session_nor_reaches_the_lock() {
    let mut desk = Desk::new();

    let mut composer = Composer::enters(&mut desk);
    let mut app = App::enters(&mut desk);
    let _grab = composer.grabs(&mut desk);
    let through = composer.program.virtual_keyboard();
    let mut tool = desk.enter();

    let keyboard = tool.virtual_keyboard();

    types_keymap(&keyboard, &keymap_of(&app.program));
    types_keymap(&through, &keymap_of(&app.program));
    app.typed(&mut desk);

    for code in [29, 56, 14, 125, 38] {
        keyboard.key(1, code, 1);
    }

    desk.talk(&mut tool);

    assert!(!desk.shell.is_left);
    assert!(!desk.shell.is_locked());
    assert_eq!(keys_of(&app.typed(&mut desk)).len(), 5);

    let mut locker = Locker::enters(&mut desk);

    locker.program.seat();

    let secret = locker.program.field();

    desk.shell.ask_to_lock();

    let _cover = locker.covers_the_screen(&mut desk);

    secret.enable();
    secret.commit();
    desk.talk(&mut locker.program);

    assert_eq!(locker.program.heard.written.field, [Field::Enter]);

    composer.heard(&mut desk);
    composer.grabbed(&mut desk);
    locker.program.heard.typed.clear();
    strikes(&keyboard, LETTER);
    strikes(&through, LETTER);
    keyboard.modifiers(4, 0, 0, 0);
    desk.talk(&mut tool);
    desk.talk(&mut composer.program);
    desk.talk(&mut locker.program);

    assert_eq!(locker.program.heard.typed, []);
    assert_eq!(composer.heard(&mut desk), []);

    key(&mut desk, OTHER_LETTER, true);
    desk.talk(&mut locker.program);

    assert_eq!(
        keys_of(&locker.program.heard.typed),
        [pressed(OTHER_LETTER)]
    );
    assert_eq!(composer.grabbed(&mut desk), []);
}

#[test]
fn a_sandbox_is_offered_text_fields_and_neither_an_input_method_nor_a_keyboard() {
    let mut desk = Desk::new();

    let sandboxed = desk.let_in(Guest::Sandboxed);
    let program = desk.enter();

    let is_offered = |program: &Program, interface: &str| {
        program
            .heard
            .globals
            .iter()
            .any(|(_, known, _)| known == interface)
    };

    assert!(is_offered(
        &sandboxed,
        ZwpTextInputManagerV3::interface().name
    ));
    assert!(is_offered(
        &program,
        ZwpTextInputManagerV3::interface().name
    ));

    for interface in [
        ZwpInputMethodManagerV2::interface().name,
        ZwpVirtualKeyboardManagerV1::interface().name,
    ] {
        assert!(!is_offered(&sandboxed, interface), "{interface}");
        assert!(is_offered(&program, interface), "{interface}");
    }
}

#[test]
fn an_input_method_and_keyboards_that_are_turned_off_are_let_go_of() {
    let mut desk = Desk::new();

    let mut composer = Composer::enters(&mut desk);
    let mut app = App::enters(&mut desk);
    let keyboard = composer.program.virtual_keyboard();

    types_keymap(&keyboard, OF_ANOTHER_KIND);
    keyboard.key(1, LETTER.into(), 1);
    app.writes(&mut desk, caret());
    composer.heard(&mut desk);
    app.typed(&mut desk);

    desk.shell
        .offers(super::offering::nobody_gets::<ZwpVirtualKeyboardManagerV1>());

    assert_eq!(keys_of(&app.typed(&mut desk)), [released(LETTER)]);

    strikes(&keyboard, LETTER);
    desk.talk(&mut composer.program);

    assert_eq!(app.typed(&mut desk), []);

    desk.shell
        .offers(super::offering::nobody_gets::<ZwpInputMethodManagerV2>());

    assert_eq!(composer.heard(&mut desk), [Method::Unavailable]);
}

#[test]
fn what_the_input_method_shows_lies_by_the_text_and_stays_on_the_screen() {
    let mut desk = Desk::new();

    let mut composer = Composer::enters(&mut desk);
    let mut app = App::enters(&mut desk);
    let popup = composer.shows_candidates(&mut desk);

    assert_eq!(desk.areas().len(), 1);

    app.writes(&mut desk, caret());
    drawn(&mut desk);

    let window = desk.areas()[0];
    let shown = desk.areas()[1];

    assert_eq!(
        shown,
        Rect {
            origin: Point {
                x: window.origin.x + 10,
                y: window.origin.y + 36
            },
            size: CANDIDATES,
        }
    );

    desk.talk(&mut composer.program);

    assert_eq!(
        composer.program.heard.written.text_at.last(),
        Some(&Rect::new(0, -16, 2, 16))
    );

    app.writes(
        &mut desk,
        Rect::new(990 - window.origin.x, 780 - window.origin.y, 2, 16),
    );
    drawn(&mut desk);

    assert_eq!(desk.areas()[1].origin, Point { x: 900, y: 740 });

    app.writes(&mut desk, caret());
    app.pane.toplevel.set_maximized();
    desk.talk(&mut app.program);
    app.program.show(&app.pane, 1000, 800);
    desk.talk(&mut app.program);
    drawn(&mut desk);

    assert_eq!(desk.areas()[1].origin, Point { x: 10, y: 36 });

    popup.raw.destroy();
    desk.talk(&mut composer.program);

    assert_eq!(desk.areas().len(), 1);

    drop(popup.surface);
}

#[test]
fn what_the_input_method_shows_is_gone_while_no_text_is_written() {
    let mut desk = Desk::new();

    let mut composer = Composer::enters(&mut desk);
    let mut app = App::enters(&mut desk);
    let _popup = composer.shows_candidates(&mut desk);

    app.writes(&mut desk, caret());

    assert_eq!(desk.areas().len(), 2);

    app.field.disable();
    app.field.commit();
    desk.talk(&mut app.program);

    assert_eq!(desk.areas().len(), 1);
}

#[test]
fn a_click_on_what_the_input_method_shows_closes_no_menu_and_takes_no_keys() {
    let mut desk = Desk::new();

    let mut composer = Composer::enters(&mut desk);
    let mut app = App::enters(&mut desk);

    composer.program.seat();

    let _popup = composer.shows_candidates(&mut desk);

    app.program.heard.serial = None;

    let positioner = app.program.positioner(BUTTON, MENU);
    let menu = app.program.menu(&app.pane.shell, &positioner, true);

    desk.talk(&mut app.program);
    app.program.show_the_menu(&menu);
    desk.talk(&mut app.program);
    app.heard(&mut desk);
    app.writes(&mut desk, caret());
    drawn(&mut desk);

    let shown = *desk.areas().last().unwrap();

    app.typed(&mut desk);
    desk.point_at(shown.origin.x + 50, shown.origin.y + 20);
    desk.press(LEFT);
    desk.release(LEFT);
    desk.talk(&mut app.program);
    desk.talk(&mut composer.program);

    assert_eq!(app.program.heard.dismissed, 0);
    assert_eq!(app.program.heard.typed, []);
    assert!(
        composer
            .program
            .heard
            .pointed
            .iter()
            .any(|pointed| matches!(pointed, super::Pointed::Button { .. }))
    );
}

#[test]
fn a_menu_and_an_overlay_take_the_text_with_the_keys() {
    let mut desk = Desk::new();

    let mut composer = Composer::enters(&mut desk);
    let mut app = App::enters(&mut desk);

    app.writes(&mut desk, caret());
    app.heard(&mut desk);
    composer.heard(&mut desk);

    let positioner = app.program.positioner(BUTTON, MENU);
    let menu = app.program.menu(&app.pane.shell, &positioner, true);

    desk.talk(&mut app.program);
    app.program.show_the_menu(&menu);

    assert_eq!(app.heard(&mut desk), [Field::Leave, Field::Enter]);
    assert_eq!(
        composer.heard(&mut desk),
        [Method::Deactivate, Method::Done]
    );

    menu.popup.destroy();
    menu.shell.destroy();
    menu.surface.destroy();

    assert_eq!(app.heard(&mut desk), [Field::Leave, Field::Enter]);

    let mut launcher = desk.enter();

    let layered = launcher.layered(
        wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::Layer::Overlay,
    );

    layered.raw.set_size(200, 100);
    layered.raw.set_keyboard_interactivity(
        wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::KeyboardInteractivity::Exclusive,
    );

    let search = launcher.field();

    launcher.seat();
    layered.surface.commit();
    desk.talk(&mut launcher);

    let (serial, width, height) = *launcher.heard.told_sizes.last().unwrap();

    layered.raw.ack_configure(serial);
    layered
        .surface
        .attach(Some(&launcher.buffer(width as i32, height as i32)), 0, 0);
    layered.surface.commit();
    desk.talk(&mut launcher);

    assert_eq!(app.heard(&mut desk), [Field::Leave]);
    assert_eq!(launcher.heard.written.field, [Field::Enter]);

    search.enable();
    search.commit();
    desk.talk(&mut launcher);

    assert_eq!(composer.heard(&mut desk)[0], Method::Activate);
}

#[test]
fn what_is_picked_is_written_into_the_field_and_the_picker_is_told_where_that_is() {
    let mut desk = Desk::new();

    let mut picker = launcher_by(&mut desk, Way::Emoji);
    let mut app = App::enters(&mut desk);

    picker.seat();
    desk.shell.pick_an_emoji();
    desk.talk(&mut picker);

    assert_eq!((picker.heard.asked, picker.heard.caret_at), (1, None));

    picker.shown_part(&mut desk, overlay).raw.destroy();
    desk.talk(&mut picker);
    app.writes(&mut desk, caret());

    let on_the_screen = desk.shell.where_the_caret_is().unwrap();
    let free = desk.shell.free_in_use().origin;

    desk.shell.pick_an_emoji();
    desk.talk(&mut picker);

    let told = picker.heard.caret_at.unwrap();

    assert_eq!(told.size, on_the_screen.size);
    assert_eq!(told.origin.x + free.x, on_the_screen.origin.x);
    assert_eq!(told.origin.y + free.y, on_the_screen.origin.y);

    let part = picker.shown_part(&mut desk, overlay);

    picker
        .global::<VdeShellV1>()
        .insert("🎉".to_owned(), Pasting::Usual);
    desk.talk(&mut picker);
    part.raw.destroy();
    desk.talk(&mut picker);
    app.heard(&mut desk);
    app.writes(&mut desk, caret());

    assert_eq!(app.heard(&mut desk), []);

    app.program.answers(&mut desk);

    assert_eq!(
        app.heard(&mut desk),
        [Field::Committed(Some("🎉".to_owned())), Field::Done(2)]
    );
    assert_eq!(typed(&app.program), []);
}

#[test]
fn a_keyboard_on_the_screen_is_tapped_without_closing_a_menu_or_taking_the_keys() {
    let mut desk = Desk::new();

    let mut app = App::enters(&mut desk);

    let positioner = app.program.positioner(BUTTON, MENU);

    app.program.heard.serial = None;

    let menu = app.program.menu(&app.pane.shell, &positioner, true);

    desk.talk(&mut app.program);
    app.program.show_the_menu(&menu);
    desk.talk(&mut app.program);

    let mut board = desk.enter();

    let tool = board.virtual_keyboard();
    let (_, _pointer) = board.seat();
    let keys = board.bar(&mut desk);

    app.typed(&mut desk);
    desk.point_at(500, 10);
    desk.press(LEFT);
    desk.release(LEFT);
    types_keymap(&tool, &keymap_of(&app.program));
    strikes(&tool, LETTER);
    desk.talk(&mut board);

    assert!(
        board
            .heard
            .pointed
            .iter()
            .any(|pointed| matches!(pointed, super::Pointed::Button { .. }))
    );
    assert_eq!(
        keys_of(&app.typed(&mut desk)),
        [pressed(LETTER), released(LETTER)]
    );
    assert_eq!(app.program.heard.dismissed, 0);

    drop(keys.surface);
}

#[test]
fn text_in_a_menu_on_a_screen_between_sizes_is_followed_there() {
    let mut desk = Desk::new();

    desk.shell.show_on(vec![screen("DP-1", 1.5)]);

    let mut composer = Composer::enters(&mut desk);
    let mut app = App::enters(&mut desk);
    let popup = composer.shows_candidates(&mut desk);

    let _scaled = composer.program.scaled(&popup.surface);
    let positioner = app.program.positioner(BUTTON, MENU);

    app.program.heard.serial = None;

    let menu = app.program.menu(&app.pane.shell, &positioner, true);

    desk.talk(&mut app.program);
    app.program.show_the_menu(&menu);
    desk.talk(&mut app.program);

    let opened = *desk.areas().last().unwrap();

    app.writes(&mut desk, caret());
    drawn(&mut desk);
    desk.talk(&mut composer.program);

    assert_eq!(
        *desk.areas().last().unwrap(),
        Rect {
            origin: Point {
                x: opened.origin.x + 10,
                y: opened.origin.y + 36
            },
            size: CANDIDATES,
        }
    );
    assert_eq!(composer.program.heard.scales.last(), Some(&180));
}
