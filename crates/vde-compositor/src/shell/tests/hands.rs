use std::time::Duration;

use vde_core::{Point, Rect};
use vde_input::{Input, Keys};
use vde_protocol::client::vde_hands_v1::{self, Click, VdeHandsV1, Writes};
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3::ZwpTextInputManagerV3,
    zwp_text_input_v3::{ContentHint, ContentPurpose, ZwpTextInputV3},
};

use super::{
    Desk, Guest, Heard, LEFT, Pane, Pointed, Program, Typed,
    locking::lock_with,
    parts::{Part, overlay, panel},
};

const A: u32 = 30;
const SHIFT: u32 = 42;
const RIGHT: u16 = 0x111;
const WIDE: i32 = 400;
const TALL: i32 = 200;

#[derive(Debug, Default, PartialEq)]
pub struct Told {
    keymaps: usize,
    layouts: Vec<(u32, u32)>,
    writes: Vec<Option<Writes>>,
    laid: Vec<(String, u32, u32)>,
    clicks: Vec<(Option<Click>, bool)>,
}

struct Keyboard {
    program: Program,
    raw: VdeHandsV1,
    part: Option<Part>,
}

impl Dispatch<VdeHandsV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeHandsV1,
        event: vde_hands_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let told = &mut heard.from_hands;

        match event {
            vde_hands_v1::Event::Keymap { .. } => told.keymaps += 1,
            vde_hands_v1::Event::Layout { layout, locked } => told.layouts.push((layout, locked)),

            vde_hands_v1::Event::WritesInto { what } => {
                told.writes.push(what.into_result().ok());
            }

            vde_hands_v1::Event::Laid { name, across, down } => {
                told.laid.push((name, across, down));
            }

            vde_hands_v1::Event::ClicksNext { click, is_holding } => {
                told.clicks
                    .push((click.into_result().ok(), is_holding != 0));
            }

            _ => {}
        }
    }
}

impl Keyboard {
    fn new(desk: &mut Desk) -> Self {
        let mut program = desk.let_in(Guest::Helper);

        program.seat();

        let raw = program.global::<VdeHandsV1>();

        desk.talk(&mut program);
        Self {
            program,
            raw,
            part: None,
        }
    }

    fn shown(desk: &mut Desk, (kept_free, across, down): (u32, u32, u32)) -> Self {
        let mut keyboard = Self::new(desk);

        let surface = keyboard.program.surface();
        let handle = &keyboard.program.handle;
        let output = keyboard.program.global();

        let part = Part {
            raw: keyboard.raw.get_card(&surface, Some(&output), handle, ()),
            surface,
        };

        part.surface.commit();

        keyboard.raw.lies(
            &part.surface,
            "keyboard".to_owned(),
            kept_free,
            across,
            down,
        );
        desk.talk(&mut keyboard.program);

        let (serial, ..) = *keyboard.program.heard.told_sizes.last().unwrap();

        keyboard.program.show_part(&part, serial, (WIDE, TALL));
        desk.talk(&mut keyboard.program);
        keyboard.part = Some(part);
        keyboard
    }

    fn strikes(&mut self, desk: &mut Desk, strokes: &[(u32, u32)]) {
        for (code, is_pressed) in strokes {
            self.raw.strike(*code, *is_pressed);
        }

        desk.talk(&mut self.program);
        hears_what_was_struck(desk);
    }

    fn told(&self) -> &Told {
        &self.program.heard.from_hands
    }
}

fn hears_what_was_struck(desk: &mut Desk) -> Vec<Input> {
    let struck = desk.shell.what_was_struck();

    for input in &struck {
        desk.shell.hear(*input, desk.shell.now);
    }

    desk.shell.what_was_struck_is_heard();
    struck
}

fn typed_keys(program: &Program) -> Vec<(u32, bool)> {
    program
        .heard
        .typed
        .iter()
        .filter_map(|typed| match typed {
            Typed::Key { code, is_pressed } => Some((*code, *is_pressed)),
            _ => None,
        })
        .collect()
}

fn clicks(program: &Program) -> Vec<(u32, bool)> {
    program
        .heard
        .pointed
        .iter()
        .filter_map(|pointed| match pointed {
            Pointed::Button { code, is_pressed } => Some((*code, *is_pressed)),
            _ => None,
        })
        .collect()
}

fn written_into(desk: &mut Desk) -> (Program, Pane) {
    let mut program = desk.enter();

    program.seat();

    let pane = program.opened(desk, 300, 200);

    (program, pane)
}

fn moves_to(desk: &mut Desk, (x, y): (i32, i32), at: u64) {
    desk.shell.time_is(Duration::from_millis(at));

    let (stood_x, stood_y) = desk.shell.seat.place().unwrap_or((500.0, 400.0));

    let by = (f64::from(x) - stood_x, f64::from(y) - stood_y);

    desk.shell.hear(
        Input::Moved {
            right: by.0,
            down: by.1,
            bare: by,
        },
        Duration::from_millis(at),
    );
}

#[test]
fn only_programs_of_ours_are_given_hands() {
    let mut desk = Desk::new();

    let offered = |program: &Program| {
        program
            .heard
            .globals
            .iter()
            .any(|(_, interface, _)| interface == "vde_hands_v1")
    };

    assert!(offered(&desk.let_in(Guest::Helper)));
    assert!(!offered(&desk.enter()));
    assert!(!offered(&desk.let_in(Guest::Sandboxed)));
    assert!(!offered(&desk.let_in(Guest::X11)));
}

#[test]
fn what_is_struck_on_the_screen_is_heard_as_keys_of_the_person_are() {
    let mut desk = Desk::new();

    let (mut program, _pane) = written_into(&mut desk);
    let mut keyboard = Keyboard::shown(&mut desk, (0, 500, 1000));

    desk.talk(&mut program);
    keyboard.strikes(&mut desk, &[(SHIFT, 1), (A, 1), (A, 0), (SHIFT, 0)]);
    desk.talk(&mut program);

    assert_eq!(
        typed_keys(&program),
        [(SHIFT, true), (A, true), (A, false), (SHIFT, false)]
    );
}

#[test]
fn nothing_struck_on_the_screen_reaches_the_lock_and_what_is_held_is_let_go_of() {
    let mut desk = Desk::new();

    let (_program, _pane) = written_into(&mut desk);
    let mut keyboard = Keyboard::shown(&mut desk, (0, 500, 1000));

    keyboard.strikes(&mut desk, &[(SHIFT, 1)]);

    let mut locker = desk.enter();

    let locked = lock_with(&mut locker, &mut desk);

    desk.shell.heed_the_gates_of_remotes();

    let struck = hears_what_was_struck(&mut desk);

    assert!(desk.shell.is_locked());
    assert_eq!(
        struck,
        [Input::Key {
            code: SHIFT as u16,
            is_pressed: false
        }]
    );

    keyboard.raw.strike(A, 1);
    keyboard.raw.strike(A, 0);
    keyboard.raw.write("word".to_owned());
    desk.talk(&mut keyboard.program);

    assert!(desk.shell.what_was_struck().is_empty());
    assert_eq!(keyboard.told().writes.last(), Some(&Some(Writes::ASecret)));

    drop(locked);
}

#[test]
fn a_keyboard_that_is_gone_holds_no_key() {
    let mut desk = Desk::new();

    let (mut program, _pane) = written_into(&mut desk);
    let mut keyboard = Keyboard::shown(&mut desk, (0, 500, 1000));

    keyboard.strikes(&mut desk, &[(A, 1)]);
    keyboard.raw.destroy();
    desk.talk(&mut keyboard.program);
    hears_what_was_struck(&mut desk);
    desk.talk(&mut program);

    assert_eq!(typed_keys(&program), [(A, true), (A, false)]);
}

#[test]
fn a_keyboard_at_the_edge_keeps_windows_off_and_lies_below_the_panel() {
    let mut desk = Desk::new();

    let mut shell = desk.let_in(Guest::Part);

    let _panel = shell.shown_part(&mut desk, panel);
    let before = desk.shell.free_at_home();
    let keyboard = Keyboard::shown(&mut desk, (TALL as u32, 500, 1000));

    assert_eq!(
        desk.shell.free_at_home(),
        Rect::new(
            before.origin.x,
            before.origin.y,
            before.size.width,
            before.size.height - TALL
        )
    );
    assert_eq!(
        keyboard
            .program
            .heard
            .told_sizes
            .last()
            .map(|(_, width, height)| (*width, *height)),
        Some((1000, TALL as u32))
    );
}

#[test]
fn a_window_makes_way_for_a_keyboard_at_the_edge_and_goes_back_once_it_is_gone() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _pane = program.opened(&mut desk, 300, 700);

    desk.shell.was_stale(Duration::ZERO);

    let before = desk.shell.where_windows_float();
    let keyboard = Keyboard::shown(&mut desk, (TALL as u32, 500, 1000));

    desk.shell.was_stale(Duration::ZERO);

    let free = desk.shell.free_at_home();
    let (window, beside_it) = desk.shell.where_windows_float()[0];

    assert!(free.contains(&beside_it), "{beside_it:?} in {free:?}");
    assert_ne!(before, [(window, beside_it)]);

    desk.talk(&mut program);

    assert_eq!(
        program
            .heard
            .configured
            .last()
            .map(|(width, height, _)| (*width, *height)),
        Some((beside_it.size.width, beside_it.size.height))
    );

    drop(keyboard);
    desk.talk(&mut program);
    desk.shell.was_stale(Duration::ZERO);

    assert_eq!(desk.shell.where_windows_float(), before);
}

#[test]
fn a_keyboard_that_floats_goes_out_of_the_way_of_the_text() {
    let mut desk = Desk::new();

    let (mut program, _pane) = written_into(&mut desk);

    let _keyboard = Keyboard::shown(&mut desk, (0, 0, 0));
    let card = |desk: &Desk| {
        desk.areas()
            .into_iter()
            .find(|area| (area.size.width, area.size.height) == (WIDE, TALL))
            .unwrap()
    };

    assert_eq!(card(&desk).origin, Point { x: 0, y: 0 });

    let window = desk.areas()[0];
    let field: ZwpTextInputV3 = program.global::<ZwpTextInputManagerV3>().get_text_input(
        &program.global(),
        &program.handle,
        (),
    );

    desk.talk(&mut program);
    field.enable();
    field.set_cursor_rectangle(20, 20, 2, 16);
    field.commit();
    desk.talk(&mut program);
    desk.shell.was_stale(Duration::ZERO);

    let (top, bottom) = (window.origin.y + 20, window.origin.y + 36);
    let moved = card(&desk);

    assert!(
        moved.origin.y >= bottom || moved.bottom() <= top,
        "{moved:?} covers the text at {top}"
    );

    field.disable();
    field.commit();
    desk.talk(&mut program);
    desk.shell.was_stale(Duration::ZERO);

    assert_eq!(card(&desk).origin, Point { x: 0, y: 0 });
}

#[test]
fn a_press_on_the_keyboard_leaves_the_keys_where_they_are_and_carries_it_where_it_is_wished() {
    let mut desk = Desk::new();

    let (mut program, _pane) = written_into(&mut desk);
    let mut keyboard = Keyboard::shown(&mut desk, (0, 0, 0));

    let typed_into = desk.shell.typed_into();

    desk.point_at(100, 100);
    desk.press(LEFT);

    assert_eq!(desk.shell.typed_into(), typed_into);

    let surface = keyboard.part.as_ref().unwrap().surface.clone();

    keyboard.raw.carry(&surface);
    desk.talk(&mut keyboard.program);
    desk.point_at(400, 400);
    desk.release(LEFT);
    desk.talk(&mut keyboard.program);
    desk.talk(&mut program);

    assert_eq!(keyboard.told().laid, [("keyboard".to_owned(), 500, 500)]);
}

#[test]
fn a_secret_is_told_as_one_and_words_are_not_written_into_it() {
    let mut desk = Desk::new();

    let (mut program, _pane) = written_into(&mut desk);
    let mut keyboard = Keyboard::shown(&mut desk, (0, 500, 1000));

    let field: ZwpTextInputV3 = program.global::<ZwpTextInputManagerV3>().get_text_input(
        &program.global(),
        &program.handle,
        (),
    );

    desk.talk(&mut program);
    field.enable();
    field.set_content_type(ContentHint::None, ContentPurpose::Normal);
    field.commit();
    desk.talk(&mut program);
    desk.talk(&mut keyboard.program);

    assert_eq!(keyboard.told().writes.last(), Some(&Some(Writes::Text)));

    field.enable();
    field.set_content_type(ContentHint::None, ContentPurpose::Password);
    field.commit();
    desk.talk(&mut program);
    desk.talk(&mut keyboard.program);

    assert_eq!(keyboard.told().writes.last(), Some(&Some(Writes::ASecret)));

    let typed = typed_keys(&program).len();

    keyboard.raw.write("word".to_owned());
    desk.talk(&mut keyboard.program);
    desk.talk(&mut program);

    assert_eq!(typed_keys(&program).len(), typed);
}

#[test]
fn a_word_is_typed_into_a_window_that_says_nothing_of_its_text() {
    let mut desk = Desk::new();

    let (mut program, _pane) = written_into(&mut desk);
    let mut keyboard = Keyboard::shown(&mut desk, (0, 500, 1000));

    keyboard.raw.write("A".to_owned());
    desk.talk(&mut keyboard.program);
    desk.talk(&mut program);

    assert_eq!(
        typed_keys(&program),
        [(SHIFT, true), (A, true), (A, false), (SHIFT, false)]
    );
}

#[test]
fn the_keyboard_hears_what_the_keys_write_and_what_stays_on() {
    const CAPS_LOCK: u32 = 58;

    let mut desk = Desk::new();

    let (_program, _pane) = written_into(&mut desk);
    let mut keyboard = Keyboard::shown(&mut desk, (0, 500, 1000));

    assert_eq!(keyboard.told().keymaps, 1);

    keyboard.strikes(&mut desk, &[(CAPS_LOCK, 1), (CAPS_LOCK, 0)]);
    desk.shell
        .type_with(Keys::of(Some("us,it"), "", &[]))
        .unwrap();
    desk.shell.use_the_layout(1);
    desk.talk(&mut keyboard.program);

    let told = keyboard.told();

    assert_eq!(told.keymaps, 2);
    assert!(told.layouts.contains(&(0, 2)));
    assert_eq!(told.layouts.last().map(|(layout, _)| *layout), Some(1));
}

#[test]
fn a_pointer_that_rests_clicks_once_and_again_only_elsewhere() {
    let mut desk = Desk::new();

    let (mut program, _pane) = written_into(&mut desk);
    let window = desk.areas()[0].origin;

    desk.shell
        .clicks_by_resting(Some(Duration::from_millis(800)));
    moves_to(&mut desk, (window.x + 50, window.y + 50), 0);

    assert!(desk.shell.rests_the_pointer_until().is_some());

    desk.shell.time_is(Duration::from_millis(799));

    assert!(desk.shell.pointer().unwrap().rested.is_some());
    assert!(hears_what_was_struck(&mut desk).is_empty());

    desk.shell.time_is(Duration::from_millis(800));
    hears_what_was_struck(&mut desk);
    moves_to(&mut desk, (window.x + 52, window.y + 50), 900);
    desk.shell.time_is(Duration::from_millis(5000));
    hears_what_was_struck(&mut desk);
    desk.talk(&mut program);

    assert_eq!(
        clicks(&program),
        [(LEFT.into(), true), (LEFT.into(), false)]
    );
    assert_eq!(desk.shell.rests_the_pointer_until(), None);
    assert_eq!(desk.shell.pointer().unwrap().rested, None);
}

#[test]
fn the_next_click_is_the_one_chosen_and_then_the_usual_one_again() {
    let mut desk = Desk::new();

    let (mut program, _pane) = written_into(&mut desk);
    let window = desk.areas()[0].origin;
    let mut bar = Keyboard::new(&mut desk);

    desk.shell
        .clicks_by_resting(Some(Duration::from_millis(500)));
    bar.raw.click_next(Click::Right);
    desk.talk(&mut bar.program);
    moves_to(&mut desk, (window.x + 50, window.y + 50), 0);
    desk.shell.time_is(Duration::from_millis(500));
    hears_what_was_struck(&mut desk);
    bar.raw.click_next(Click::Drag);
    desk.talk(&mut bar.program);
    moves_to(&mut desk, (window.x + 90, window.y + 50), 600);
    desk.shell.time_is(Duration::from_millis(1100));
    hears_what_was_struck(&mut desk);

    assert!(desk.shell.seat.is_pressed());

    moves_to(&mut desk, (window.x + 150, window.y + 50), 1200);
    desk.shell.time_is(Duration::from_millis(1700));
    hears_what_was_struck(&mut desk);
    desk.talk(&mut program);
    desk.talk(&mut bar.program);

    assert_eq!(
        clicks(&program),
        [
            (RIGHT.into(), true),
            (RIGHT.into(), false),
            (LEFT.into(), true),
            (LEFT.into(), false)
        ]
    );
    assert_eq!(bar.told().clicks.last(), Some(&(Some(Click::Left), false)));
    assert!(bar.told().clicks.contains(&(Some(Click::Drag), true)));
}

#[test]
fn nothing_wakes_up_for_resting_while_nobody_asked_for_it() {
    let mut desk = Desk::new();

    moves_to(&mut desk, (50, 50), 0);

    assert_eq!(desk.shell.rests_the_pointer_until(), None);
    assert_eq!(desk.shell.pointer().unwrap().rested, None);
}

#[test]
fn a_question_is_answered_with_the_keyboard_on_the_screen() {
    let mut desk = Desk::new();

    let mut consent = desk.let_in(Guest::Part);

    consent.seat();

    let _part = consent.shown_part(&mut desk, overlay);
    let mut keyboard = Keyboard::shown(&mut desk, (0, 500, 1000));

    desk.point_at(500, 700);
    desk.press(LEFT);
    desk.release(LEFT);
    keyboard.strikes(&mut desk, &[(A, 1), (A, 0)]);
    desk.talk(&mut consent);

    assert_eq!(typed_keys(&consent), [(A, true), (A, false)]);
}
