use vde_input::Input;
use vde_protocol::client::{
    vde_asking_v1::VdeAskingV1,
    vde_reader_v1::{self, VdeReaderV1},
    vde_shell_surface_v1::VdeShellSurfaceV1,
    vde_shell_v1::VdeShellV1,
};
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3::ZwpTextInputManagerV3,
    zwp_text_input_v3::{ContentHint, ContentPurpose, ZwpTextInputV3},
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::Layer, zwlr_layer_surface_v1::Anchor,
};

use super::{
    Desk, Guest, Heard, Program, Typed,
    locking::lock_with,
    parts::{PART, overlay},
};

const A: u16 = 30;
const H: u16 = 35;
const SHIFT: u16 = 42;
const CAPS: u16 = 58;
const INSERT: u16 = 110;
const CAPS_LOCK: u32 = 0xffe5;
const INSERT_KEY: u32 = 0xff63;
const SMALL_A: u32 = 0x61;
const SMALL_H: u32 = 0x68;
const LARGE_H: u32 = 0x48;
const SHIFT_HELD: u32 = 1;

#[derive(Debug, PartialEq, Eq)]
pub enum Read {
    Key {
        is_pressed: bool,
        modifiers: u32,
        keysym: u32,
        unichar: u32,
        keycode: u32,
    },
    Asked,
    Pointed {
        process: i32,
        x: i32,
        y: i32,
    },
    Withheld,
    Moved,
}

struct Orca {
    program: Program,
    raw: VdeReaderV1,
}

impl Dispatch<VdeReaderV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeReaderV1,
        event: vde_reader_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.read.push(match event {
            vde_reader_v1::Event::Struck {
                is_pressed,
                modifiers,
                keysym,
                unichar,
                keycode,
            } => Read::Key {
                is_pressed: is_pressed != 0,
                modifiers,
                keysym,
                unichar,
                keycode,
            },

            vde_reader_v1::Event::Asked => Read::Asked,
            vde_reader_v1::Event::Pointed { process, x, y } => Read::Pointed { process, x, y },
            vde_reader_v1::Event::Withheld => Read::Withheld,
            vde_reader_v1::Event::PointerMoved => Read::Moved,
            _ => return,
        });
    }
}

impl Orca {
    fn listens(desk: &mut Desk) -> Self {
        let mut program = desk.let_in(PART);

        let raw = program
            .global::<VdeShellV1>()
            .get_reader(&program.handle, ());

        desk.talk(&mut program);
        Self { program, raw }
    }

    fn watches(desk: &mut Desk) -> Self {
        let mut orca = Self::listens(desk);

        orca.raw.watches(1);
        desk.talk(&mut orca.program);
        orca
    }

    fn grabs(&mut self, desk: &mut Desk, modifiers: &[u32], strokes: &[(u32, u32)]) {
        for keysym in modifiers {
            self.raw.grabs_a_modifier(*keysym);
        }

        for (keysym, held) in strokes {
            self.raw.grabs_a_stroke(*keysym, *held);
        }

        self.raw.grabs_those();
        desk.talk(&mut self.program);
    }

    fn locates(&mut self, desk: &mut Desk) -> Vec<Read> {
        self.raw.locates_the_pointer();
        self.read(desk)
    }

    fn read(&mut self, desk: &mut Desk) -> Vec<Read> {
        desk.talk(&mut self.program);
        std::mem::take(&mut self.program.heard.read)
    }
}

fn a_window(desk: &mut Desk) -> Program {
    let mut program = desk.enter();

    program.seat();
    program.opened(desk, 100, 80);
    program.heard.typed.clear();
    program
}

fn typed(desk: &mut Desk, program: &mut Program) -> Vec<(u32, bool)> {
    desk.talk(program);
    std::mem::take(&mut program.heard.typed)
        .into_iter()
        .filter_map(|typed| match typed {
            Typed::Key { code, is_pressed } => Some((code, is_pressed)),
            _ => None,
        })
        .collect()
}

fn struck(desk: &mut Desk, code: u16, is_pressed: bool) -> bool {
    let is_kept = desk.shell.is_kept_for_the_screen_reader(code, is_pressed);

    if !is_kept {
        desk.hear(Input::Key { code, is_pressed });
    }

    is_kept
}

fn tapped(desk: &mut Desk, code: u16) -> [bool; 2] {
    [struck(desk, code, true), struck(desk, code, false)]
}

fn told(is_pressed: bool, modifiers: u32, keysym: u32, unichar: u32, code: u16) -> Read {
    Read::Key {
        is_pressed,
        modifiers,
        keysym,
        unichar,
        keycode: u32::from(code) + 8,
    }
}

fn a_field(desk: &mut Desk, program: &mut Program) -> ZwpTextInputV3 {
    let field = program.global::<ZwpTextInputManagerV3>().get_text_input(
        &program.global(),
        &program.handle,
        (),
    );

    desk.talk(program);
    field
}

fn written_as(
    desk: &mut Desk,
    program: &mut Program,
    field: &ZwpTextInputV3,
    hint: ContentHint,
    purpose: ContentPurpose,
) {
    field.enable();
    field.set_content_type(hint, purpose);
    field.commit();
    desk.talk(program);
}

fn middle_of_the_window(desk: &Desk) -> ((i32, i32), (i32, i32)) {
    let area = desk
        .shell
        .desktop
        .focused()
        .map(|window| desk.shell.area_of_window(window))
        .unwrap();
    let within = (area.size.width / 2, area.size.height / 2);

    let place = (area.origin.x + within.0, area.origin.y + within.1);

    (place, within)
}

#[test]
fn a_screen_reader_that_watches_is_told_every_key_and_the_window_has_it_still() {
    let mut desk = Desk::new();

    let mut window = a_window(&mut desk);
    let mut orca = Orca::watches(&mut desk);

    assert_eq!(tapped(&mut desk, A), [false, false]);
    assert_eq!(
        orca.read(&mut desk),
        [
            told(true, 0, SMALL_A, u32::from('a'), A),
            told(false, 0, SMALL_A, u32::from('a'), A),
        ]
    );
    assert_eq!(
        typed(&mut desk, &mut window),
        [(A.into(), true), (A.into(), false)]
    );
}

#[test]
fn one_that_asked_for_nothing_is_told_nothing() {
    let mut desk = Desk::new();

    let mut window = a_window(&mut desk);
    let mut orca = Orca::listens(&mut desk);

    assert_eq!(tapped(&mut desk, A), [false, false]);
    assert_eq!(orca.read(&mut desk), []);
    assert_eq!(typed(&mut desk, &mut window).len(), 2);
}

#[test]
fn what_is_grabbed_is_kept_from_the_window_and_what_is_not_is_not() {
    let mut desk = Desk::new();

    let mut window = a_window(&mut desk);
    let mut orca = Orca::listens(&mut desk);

    orca.grabs(&mut desk, &[], &[(SMALL_H, 0), (LARGE_H, SHIFT_HELD)]);

    assert_eq!(tapped(&mut desk, H), [true, true]);
    assert_eq!(tapped(&mut desk, A), [false, false]);
    assert!(!struck(&mut desk, SHIFT, true));
    assert_eq!(tapped(&mut desk, H), [true, true]);
    assert!(!struck(&mut desk, SHIFT, false));

    assert_eq!(
        orca.read(&mut desk),
        [
            told(true, 0, SMALL_H, u32::from('h'), H),
            told(false, 0, SMALL_H, u32::from('h'), H),
            told(true, SHIFT_HELD, LARGE_H, u32::from('H'), H),
            told(false, SHIFT_HELD, LARGE_H, u32::from('H'), H),
        ]
    );
    assert_eq!(
        typed(&mut desk, &mut window),
        [
            (A.into(), true),
            (A.into(), false),
            (SHIFT.into(), true),
            (SHIFT.into(), false),
        ]
    );
}

#[test]
fn what_is_held_with_a_modifier_of_the_screen_reader_is_kept_and_tapped_twice_it_is_the_windows() {
    let mut desk = Desk::new();

    let mut window = a_window(&mut desk);
    let mut orca = Orca::listens(&mut desk);

    orca.grabs(&mut desk, &[CAPS_LOCK], &[]);

    assert!(struck(&mut desk, CAPS, true));
    assert!(struck(&mut desk, SHIFT, true));
    assert_eq!(tapped(&mut desk, H), [true, true]);
    assert!(struck(&mut desk, SHIFT, false));
    assert!(struck(&mut desk, CAPS, false));

    let read = orca.read(&mut desk);

    assert!(read.contains(&told(true, SHIFT_HELD, LARGE_H, u32::from('H'), H)));
    assert_eq!(read.len(), 6);
    assert_eq!(typed(&mut desk, &mut window), []);
    assert!(!desk.shell.lights().capitals);

    desk.shell
        .time_is(desk.shell.now + std::time::Duration::from_secs(5));

    assert_eq!(tapped(&mut desk, CAPS), [true, true]);
    assert_eq!(tapped(&mut desk, CAPS), [false, false]);
    assert_eq!(
        typed(&mut desk, &mut window),
        [(CAPS.into(), true), (CAPS.into(), false)]
    );
    assert!(desk.shell.lights().capitals);
}

#[test]
fn no_key_is_told_or_kept_where_a_password_is_typed() {
    let mut desk = Desk::new();

    let mut window = a_window(&mut desk);

    let field = a_field(&mut desk, &mut window);
    let mut orca = Orca::watches(&mut desk);

    orca.raw.grabs_all(1);
    orca.grabs(&mut desk, &[INSERT_KEY], &[(SMALL_A, 0)]);

    for (hint, purpose) in [
        (ContentHint::None, ContentPurpose::Password),
        (ContentHint::None, ContentPurpose::Pin),
        (ContentHint::HiddenText, ContentPurpose::Normal),
        (ContentHint::SensitiveData, ContentPurpose::Normal),
    ] {
        written_as(&mut desk, &mut window, &field, hint, purpose);

        assert_eq!(tapped(&mut desk, A), [false, false], "{hint:?} {purpose:?}");
        assert_eq!(tapped(&mut desk, INSERT), [false, false]);
        assert_eq!(orca.read(&mut desk), []);
        assert_eq!(typed(&mut desk, &mut window).len(), 4);
    }

    written_as(
        &mut desk,
        &mut window,
        &field,
        ContentHint::None,
        ContentPurpose::Normal,
    );

    assert_eq!(tapped(&mut desk, A), [true, true]);
    assert_eq!(orca.read(&mut desk).len(), 2);
}

#[test]
fn a_key_pressed_where_it_may_not_be_told_is_not_told_as_it_is_let_go_of() {
    let mut desk = Desk::new();

    let mut window = a_window(&mut desk);

    let field = a_field(&mut desk, &mut window);
    let mut orca = Orca::watches(&mut desk);

    written_as(
        &mut desk,
        &mut window,
        &field,
        ContentHint::None,
        ContentPurpose::Password,
    );

    assert!(!struck(&mut desk, A, true));

    written_as(
        &mut desk,
        &mut window,
        &field,
        ContentHint::None,
        ContentPurpose::Normal,
    );

    assert!(!struck(&mut desk, A, false));

    assert_eq!(orca.read(&mut desk), []);
}

#[test]
fn no_key_is_told_or_kept_while_the_session_is_locked() {
    let mut desk = Desk::new();

    let _window = a_window(&mut desk);
    let mut orca = Orca::watches(&mut desk);

    orca.raw.grabs_all(1);
    desk.talk(&mut orca.program);

    let mut locker = desk.enter();

    locker.seat();

    let _lock = lock_with(&mut locker, &mut desk);

    assert!(desk.shell.is_locked());
    assert_eq!(tapped(&mut desk, A), [false, false]);
    assert_eq!(orca.read(&mut desk), []);
}

#[test]
fn no_key_is_told_or_kept_on_a_surface_that_hides_its_keys() {
    let mut desk = Desk::new();

    let mut orca = Orca::watches(&mut desk);
    let mut consent = desk.let_in(PART);

    consent.seat();

    let asked = consent.shown_part(&mut desk, overlay);

    assert_eq!(tapped(&mut desk, A), [false, false]);
    assert_eq!(orca.read(&mut desk).len(), 2);

    let surface: &VdeShellSurfaceV1 = &asked.raw;

    surface.hides_its_keys();
    desk.talk(&mut consent);
    orca.raw.grabs_all(1);
    desk.talk(&mut orca.program);

    assert_eq!(tapped(&mut desk, A), [false, false]);
    assert_eq!(orca.read(&mut desk), []);
}

#[test]
fn no_key_is_told_or_kept_while_a_question_of_the_desktop_is_there() {
    let mut desk = Desk::new();

    let mut orca = Orca::watches(&mut desk);
    let mut consent = desk.let_in(Guest::Helper);

    consent.seat();

    let question = consent.layered(Layer::Overlay);

    question
        .raw
        .set_anchor(Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right);
    consent.show_layered(&mut desk, &question);

    assert_eq!(tapped(&mut desk, A), [false, false]);
    assert_eq!(orca.read(&mut desk).len(), 2);

    consent.global::<VdeAskingV1>().ask(&question.surface);
    desk.talk(&mut consent);
    orca.raw.grabs_all(1);
    desk.talk(&mut orca.program);

    assert_eq!(tapped(&mut desk, A), [false, false]);
    assert_eq!(orca.read(&mut desk), []);
}

#[test]
fn the_key_of_the_screen_reader_lets_go_of_all_that_was_grabbed() {
    let mut desk = Desk::new();

    let mut window = a_window(&mut desk);
    let mut orca = Orca::listens(&mut desk);

    orca.raw.grabs_all(1);
    orca.grabs(&mut desk, &[INSERT_KEY], &[(SMALL_A, 0)]);

    assert_eq!(tapped(&mut desk, H), [true, true]);

    orca.read(&mut desk);

    desk.shell.asks_for_the_screen_reader();

    assert_eq!(tapped(&mut desk, H), [false, false]);
    assert_eq!(tapped(&mut desk, A), [false, false]);
    assert_eq!(tapped(&mut desk, INSERT), [false, false]);
    assert_eq!(orca.read(&mut desk), [Read::Asked]);
    assert_eq!(typed(&mut desk, &mut window).len(), 6);
}

#[test]
fn a_key_kept_from_the_window_stays_kept_although_the_screen_reader_went() {
    let mut desk = Desk::new();

    let mut window = a_window(&mut desk);
    let mut orca = Orca::listens(&mut desk);

    orca.raw.grabs_all(1);
    desk.talk(&mut orca.program);

    assert!(struck(&mut desk, A, true));

    orca.raw.destroy();
    desk.talk(&mut orca.program);

    assert!(struck(&mut desk, A, false));
    assert_eq!(tapped(&mut desk, A), [false, false]);
    assert_eq!(typed(&mut desk, &mut window).len(), 2);
}

#[test]
fn keys_that_are_let_go_of_all_at_once_are_told_as_let_go_of() {
    let mut desk = Desk::new();

    let _window = a_window(&mut desk);
    let mut orca = Orca::watches(&mut desk);

    assert!(!struck(&mut desk, A, true));

    desk.shell.let_go_of_keys();

    assert_eq!(
        orca.read(&mut desk),
        [
            told(true, 0, SMALL_A, u32::from('a'), A),
            told(false, 0, SMALL_A, u32::from('a'), A),
        ]
    );
}

#[test]
fn a_screen_reader_that_asks_is_told_what_the_pointer_is_on_and_once_that_it_moved() {
    let mut desk = Desk::new();

    let _window = a_window(&mut desk);
    let mut orca = Orca::listens(&mut desk);
    let ((x, y), within) = middle_of_the_window(&desk);

    desk.point_at(x, y);

    assert_eq!(orca.read(&mut desk), []);
    assert_eq!(
        orca.locates(&mut desk),
        [Read::Pointed {
            process: std::process::id().cast_signed(),
            x: within.0,
            y: within.1,
        }]
    );
    assert_eq!(orca.read(&mut desk), []);

    desk.point_at(x + 1, y);
    desk.point_at(x + 2, y);

    assert_eq!(orca.read(&mut desk), [Read::Moved]);

    desk.point_at(x + 3, y);

    assert_eq!(orca.read(&mut desk), []);
}

#[test]
fn a_pointer_that_stays_where_it_is_is_not_told_as_moved() {
    let mut desk = Desk::new();

    let _window = a_window(&mut desk);
    let mut orca = Orca::listens(&mut desk);
    let ((x, y), _) = middle_of_the_window(&desk);

    desk.point_at(x, y);
    orca.locates(&mut desk);
    desk.point_at(x, y);
    desk.shell.point_where_it_is();

    assert_eq!(orca.read(&mut desk), []);
}

#[test]
fn where_no_program_is_pointed_at_the_place_is_counted_on_the_desktop() {
    let mut desk = Desk::new();

    let mut orca = Orca::listens(&mut desk);

    desk.point_at(40, 30);

    assert_eq!(
        orca.locates(&mut desk),
        [Read::Pointed {
            process: 0,
            x: 40,
            y: 30,
        }]
    );
}

#[test]
fn where_the_pointer_is_is_told_to_nobody_while_the_session_is_locked() {
    let mut desk = Desk::new();

    let _window = a_window(&mut desk);
    let mut orca = Orca::listens(&mut desk);
    let mut locker = desk.enter();

    locker.seat();

    let _lock = lock_with(&mut locker, &mut desk);

    assert_eq!(orca.locates(&mut desk), [Read::Withheld]);

    desk.point_at(40, 30);
    desk.point_at(80, 60);

    assert_eq!(orca.read(&mut desk), []);
}

#[test]
fn where_the_pointer_is_is_told_to_nobody_while_a_password_is_typed() {
    let mut desk = Desk::new();

    let mut window = a_window(&mut desk);

    let field = a_field(&mut desk, &mut window);
    let mut orca = Orca::listens(&mut desk);

    written_as(
        &mut desk,
        &mut window,
        &field,
        ContentHint::None,
        ContentPurpose::Password,
    );

    assert_eq!(orca.locates(&mut desk), [Read::Withheld]);

    desk.point_at(40, 30);

    assert_eq!(orca.read(&mut desk), []);

    written_as(
        &mut desk,
        &mut window,
        &field,
        ContentHint::None,
        ContentPurpose::Normal,
    );
    desk.point_at(80, 60);

    assert_eq!(orca.read(&mut desk), [Read::Moved]);
}

#[test]
fn where_the_pointer_is_is_told_to_nobody_while_a_question_of_the_desktop_is_there() {
    let mut desk = Desk::new();

    let mut orca = Orca::listens(&mut desk);
    let mut consent = desk.let_in(Guest::Helper);

    consent.seat();

    let question = consent.layered(Layer::Overlay);

    question
        .raw
        .set_anchor(Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right);
    consent.show_layered(&mut desk, &question);
    consent.global::<VdeAskingV1>().ask(&question.surface);
    desk.talk(&mut consent);

    assert_eq!(orca.locates(&mut desk), [Read::Withheld]);

    desk.point_at(40, 30);

    assert_eq!(orca.read(&mut desk), []);
}
