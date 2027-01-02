use std::time::Duration;

use vde_core::{Key, KeyEvent, Modifiers, Stroke};
use vde_sums::{Angles, Word};
use vde_toolkit::{
    App, Offscreen, Wish,
    config::Settings,
    wayland::{Pointed, PointerButton},
    widgets::{Measure, Shape},
};
use vde_words::Language;

use crate::{
    app::{Calculator, Loaded, Message, Mode},
    kept::{Choices, Kept},
    programmer::Base,
    sheet::{Book, Reading, Sum, Written},
};

struct Window {
    face: Offscreen<Calculator>,
}

impl Window {
    fn open() -> Self {
        Self::open_with(&Settings::default(), Measure::like(1.0, 8.0, 17.0))
    }

    fn open_with(settings: &Settings, measure: Measure) -> Self {
        let mut face = Offscreen::of(Calculator::default(), settings, measure);

        face.is_sized(380, 580);
        Self { face }
    }

    fn app(&self) -> &Calculator {
        self.face.app()
    }

    fn says(&mut self, message: Message) {
        self.face.says(message);
    }

    fn strikes(&mut self, key: Key, modifiers: Modifiers) {
        let text = match key {
            Key::Letter(letter) if (modifiers & !Modifiers::SHIFT).is_empty() => letter.to_string(),
            _ => String::new(),
        };
        let event = KeyEvent {
            key,
            on_a_latin_layout: None,
            modifiers,
            text,
            shifted: None,
            stroke: Stroke::Press,
        };

        self.face.types(&event);
    }

    fn clicks(&mut self, area: &str) {
        let button = PointerButton::Left;
        let lies = self.face.lies_where(area).unwrap();
        let (x, y) = self
            .face
            .on_the_surface((lies.x + lies.width / 2.0, lies.y + lies.height / 2.0));

        self.face.points(Pointed::Moved { x, y });
        self.face.points(Pointed::Pressed { button, at: 0 });
        self.face.points(Pointed::Released { button });
    }

    fn presses(&mut self, key: Key) {
        self.strikes(key, Modifiers::NONE);
    }

    fn types(&mut self, text: &str) {
        for letter in text.chars() {
            self.presses(Key::Letter(letter));
        }
    }

    fn reckons(&mut self, sum: &str) {
        self.types(sum);
        self.presses(Key::Enter);
    }

    fn line(&self) -> &str {
        self.app().book().line()
    }

    fn lines(&self) -> Vec<&str> {
        self.app()
            .book()
            .sums
            .iter()
            .map(|sum| sum.typed.as_str())
            .collect()
    }

    fn answers(&self) -> Vec<String> {
        self.app()
            .book()
            .sums
            .iter()
            .filter_map(|sum| self.app().shown_answer(sum))
            .collect()
    }

    fn wishes(&mut self) -> Vec<Wish> {
        self.face.wishes()
    }

    fn live_answer(&self) -> Option<String> {
        let (number, unit) = self.app().live_answer_parts()?;

        Some(match unit {
            Some(unit) => format!("{number} {unit}"),
            None => number,
        })
    }

    fn shows_above(&self, row: &str, below: &str) -> bool {
        let row = self.face.lies_where(row).unwrap();
        let below = self.face.lies_where(below).unwrap();

        row.bottom() <= below.y
    }
}

fn kept_sum(typed: &str, at: u64) -> Sum {
    Sum {
        typed: typed.to_owned(),
        at,
        written: Written::Plain(Angles::Degrees),
        answer: None,
    }
}

fn pad(key: &str) -> String {
    format!("pad:{key}")
}

#[test]
fn a_sum_is_answered_as_it_is_typed_and_kept_with_enter() {
    let mut window = Window::open();

    window.types("1480 - 325");

    assert_eq!(window.live_answer().as_deref(), Some("1,155"));

    window.presses(Key::Enter);

    assert_eq!(window.lines(), ["1480 - 325"]);
    assert_eq!(window.answers(), ["1,155"]);
    assert_eq!(window.line(), "");
}

#[test]
fn what_is_unfinished_or_wrong_is_not_kept_and_stays_as_typed() {
    let mut window = Window::open();

    window.reckons("240 + 35 *");

    assert_eq!(window.app().live, Reading::Unfinished);
    assert_eq!(window.line(), "240 + 35 *");

    window.strikes(Key::Letter('a'), Modifiers::CONTROL);
    window.reckons("42 / 0");

    assert!(matches!(window.app().live, Reading::Mistake(_)));
    assert_eq!(window.line(), "42 / 0");
    assert!(window.lines().is_empty());
}

#[test]
fn an_earlier_line_is_reached_by_the_arrows_and_changed_where_it_stands() {
    let mut window = Window::open();

    window.reckons("2 * 3");
    window.reckons("10 + 1");
    window.presses(Key::Up);
    window.presses(Key::Up);

    assert_eq!(window.line(), "2 * 3");

    window.reckons("0");

    assert_eq!(window.lines(), ["2 * 30", "10 + 1"]);
    assert_eq!(window.answers(), ["60", "11"]);
    assert_eq!(window.app().book().edited(), None);
}

#[test]
fn an_emptied_line_is_taken_away_with_enter() {
    let mut window = Window::open();

    window.reckons("2 * 3");
    window.presses(Key::Up);
    window.strikes(Key::Letter('a'), Modifiers::CONTROL);
    window.presses(Key::Backspace);
    window.presses(Key::Enter);

    assert!(window.lines().is_empty());
}

#[test]
fn the_last_answer_is_inserted_where_the_cursor_is() {
    let mut window = Window::open();

    window.reckons("1 / 3");
    window.types("*3");
    window.presses(Key::Home);
    window.strikes(Key::Letter('v'), Modifiers::CONTROL | Modifiers::SHIFT);

    assert_eq!(window.line(), "(1/3)*3");
    assert_eq!(window.live_answer().as_deref(), Some("1"));
}

#[test]
fn control_and_enter_brings_an_earlier_answer_into_the_new_line() {
    let mut window = Window::open();

    window.reckons("6 * 7");
    window.reckons("1 + 1");
    window.types("100 - ");
    window.presses(Key::Up);
    window.presses(Key::Up);
    window.strikes(Key::Enter, Modifiers::CONTROL);

    assert_eq!(window.line(), "100 - 42");
}

#[test]
fn control_c_copies_the_answer_but_what_is_selected_where_something_is() {
    let mut window = Window::open();

    window.types("1000 * 1000");
    window.wishes();
    window.strikes(Key::Letter('c'), Modifiers::CONTROL);

    assert!(window.wishes().contains(&Wish::Copy("1000000".to_owned())));

    window.strikes(Key::Letter('a'), Modifiers::CONTROL);
    window.wishes();
    window.strikes(Key::Letter('c'), Modifiers::CONTROL);

    assert!(
        window
            .wishes()
            .contains(&Wish::Copy("1000 * 1000".to_owned()))
    );
}

#[test]
fn escape_goes_one_step_back_and_then_closes_the_window() {
    let mut window = Window::open();

    window.says(Message::TogglesScience);
    window.types("5");
    window.presses(Key::Escape);

    assert!(!window.app().choices.is_scientific);
    assert_eq!(window.line(), "5");

    window.presses(Key::Escape);

    assert_eq!(window.line(), "");
    assert!(!window.wishes().contains(&Wish::Close));

    window.presses(Key::Escape);

    assert!(window.wishes().contains(&Wish::Close));
}

#[test]
fn a_key_of_the_tray_writes_and_erases_where_the_cursor_is() {
    let mut window = Window::open();

    window.types("2");
    window.presses(Key::Home);
    window.says(Message::Writes("√("));

    assert_eq!(window.line(), "√(2");

    window.says(Message::Erases);

    assert_eq!(window.line(), "√2");
}

#[test]
fn a_digit_of_a_programmer_goes_by_what_stands_around_the_cursor() {
    let mut window = Window::open();

    window.strikes(Key::Letter('3'), Modifiers::CONTROL);
    window.types("0x2 + 0x3");
    window.presses(Key::Home);
    window.says(Message::Digit("1"));

    assert_eq!(window.line(), "0x12 + 0x3");

    window.says(Message::Digit("F"));

    assert_eq!(window.line(), "0x1F2 + 0x3");

    window.presses(Key::End);

    for _ in 0..3 {
        window.presses(Key::Backspace);
    }

    window.presses(Key::Home);

    for _ in 0..5 {
        window.presses(Key::Right);
    }

    window.says(Message::Writes(" & "));
    window.says(Message::Digit("7"));

    assert_eq!(window.line(), "0x1F2 & 0x7 + ");

    window.presses(Key::Home);
    window.presses(Key::Right);
    window.says(Message::Digit("8"));

    assert_eq!(window.line(), "0x81F2 & 0x7 + ");
}

#[test]
fn a_digit_before_a_number_without_a_base_makes_it_longer() {
    let mut window = Window::open();

    window.strikes(Key::Letter('3'), Modifiers::CONTROL);
    window.types("200");
    window.presses(Key::Home);
    window.says(Message::Digit("1"));

    assert_eq!(window.line(), "1200");
}

#[test]
fn what_is_selected_is_replaced_by_a_digit_that_goes_by_what_is_left() {
    let mut window = Window::open();

    window.strikes(Key::Letter('3'), Modifiers::CONTROL);
    window.types("12+0x3");
    window.presses(Key::Home);

    for _ in 0..3 {
        window.strikes(Key::Right, Modifiers::SHIFT);
    }

    window.says(Message::Digit("A"));

    assert_eq!(window.line(), "0xA3");
}

#[test]
fn a_bracket_is_closed_only_where_one_is_open_before_the_cursor() {
    let mut window = Window::open();

    window.types("3");
    window.presses(Key::Home);
    window.says(Message::WritesABracket);
    window.says(Message::WritesABracket);

    assert_eq!(window.line(), "((3");

    window.presses(Key::End);
    window.says(Message::WritesABracket);
    window.says(Message::WritesABracket);

    assert_eq!(window.line(), "((3))");

    window.presses(Key::Left);
    window.says(Message::WritesABracket);

    assert_eq!(window.line(), "((3)()");
}

#[test]
fn angles_are_read_as_the_toggle_says() {
    let mut window = Window::open();

    window.types("sin(30)");

    assert_eq!(window.live_answer().as_deref(), Some("0.5"));

    window.says(Message::TurnsAngles(Angles::Radians));

    assert_ne!(window.live_answer().as_deref(), Some("0.5"));
}

#[test]
fn a_figure_struck_while_a_button_has_the_keys_goes_into_the_line() {
    let mut window = Window::open();

    window.types("1");
    window.strikes(Key::Tab, Modifiers::SHIFT);
    window.types("2");

    assert_eq!(window.line(), "12");
}

#[test]
fn a_programmer_reckons_in_words_and_turns_single_bits_over() {
    let mut window = Window::open();

    window.strikes(Key::Letter('3'), Modifiers::CONTROL);
    window.types("0xFF ^ 0x0F");

    assert_eq!(window.app().mode, Mode::Programmer);
    assert_eq!(window.live_answer().as_deref(), Some("0xF0"));
    assert_eq!(window.app().pattern(), 0xF0);

    window.says(Message::Flips(15));

    assert_eq!(window.line(), "0x80F0");
    assert_eq!(window.app().pattern(), 0x80F0);

    window.says(Message::Shows(Base::Decimal));
    window.says(Message::TogglesSigned);

    assert_eq!(window.live_answer().as_deref(), Some("-32,528"));
}

#[test]
fn an_operator_on_an_empty_line_goes_on_from_the_last_answer() {
    let mut window = Window::open();

    window.says(Message::Goes(Mode::Programmer));
    window.reckons("200");
    window.says(Message::Writes(" << "));
    window.types("2");

    assert_eq!(window.line(), "0xC8 << 2");
    assert_eq!(window.live_answer().as_deref(), Some("0x320"));
}

#[test]
fn the_sheet_and_the_programmer_keep_their_own_lines() {
    let mut window = Window::open();

    window.reckons("1 + 1");
    window.strikes(Key::Letter('3'), Modifiers::CONTROL);
    window.reckons("1 << 4");
    window.strikes(Key::Letter('1'), Modifiers::CONTROL);

    assert_eq!(window.lines(), ["1 + 1"]);
}

#[test]
fn any_unit_can_be_typed_into_and_all_others_follow_at_once() {
    let mut window = Window::open();

    window.strikes(Key::Letter('4'), Modifiers::CONTROL);
    window.strikes(Key::Letter('a'), Modifiers::CONTROL);
    window.types("5.5");

    let miles = window
        .app()
        .measured(4)
        .answer()
        .map(|answer| answer.shown.clone());
    let meters = window
        .app()
        .measured(1)
        .answer()
        .map(|answer| answer.shown.clone());

    assert_eq!(miles.as_deref(), Some("3.417542 mi"));
    assert_eq!(meters.as_deref(), Some("5,500 m"));

    window.says(Message::From(4));

    assert_eq!(window.app().category().1, 4);

    window.types("1");

    let km = window
        .app()
        .measured(0)
        .answer()
        .map(|answer| answer.shown.clone());

    assert_eq!(km.as_deref(), Some("1.609344 km"));
}

#[test]
fn a_cleared_sheet_can_be_put_back_and_its_sums_are_still_found() {
    let mut window = Window::open();

    window.reckons("640 * 12.5%");
    window.says(Message::ClearsTheSheet);

    assert_eq!(window.app().book().cleared, 1);

    window.says(Message::PutsTheSheetBack);

    assert_eq!(window.app().book().cleared, 0);

    window.says(Message::ClearsTheSheet);
    window.strikes(Key::Letter('f'), Modifiers::CONTROL);
    window.types("80");

    assert_eq!(window.app().found(), [0]);
}

#[test]
fn clearing_the_history_asks_first() {
    let mut window = Window::open();

    window.reckons("1 + 1");
    window.says(Message::AsksToClearHistory);

    assert_eq!(window.lines(), ["1 + 1"]);

    window.says(Message::ClearsHistory);

    assert!(window.lines().is_empty());
}

#[test]
fn what_was_kept_comes_back_with_its_answers_before_what_is_new() {
    let mut window = Window::open();
    let mut kept = Kept {
        choices: Choices {
            angles: Angles::Radians,
            ..Choices::default()
        },
        sheet: Book {
            sums: vec![kept_sum("2 + 2", 1)],
            ..Book::default()
        },
        ..Kept::default()
    };

    kept.reckon(|written| window.app().ways(written));
    window.reckons("3 + 3");
    window.says(Message::Loaded(Loaded::Kept(Box::new(kept))));

    assert_eq!(window.lines(), ["2 + 2", "3 + 3"]);
    assert_eq!(window.answers(), ["4", "6"]);
    assert_eq!(window.app().choices.angles, Angles::Radians);
}

#[test]
fn what_is_kept_holds_the_sums_and_what_was_chosen() {
    let mut window = Window::open();

    window.reckons("2 + 2");
    window.says(Message::Goes(Mode::Programmer));
    window.says(Message::Sized(32));
    window.reckons("5");

    let read = Kept::read(&window.app().kept().written()).expect("a file that reads");

    assert_eq!(read.sheet.sums[0].typed, "2 + 2");
    assert_eq!(
        read.program.sums[0].written,
        Written::Word(Word {
            bits: 32,
            is_signed: false,
        })
    );
}

#[test]
fn an_answer_is_grouped_as_the_language_groups_numbers() {
    vde_words::settle(Some(Language::Polish));

    let mut window = Window::open();

    window.types("1234567 + 0,5");

    assert_eq!(
        window.live_answer().as_deref(),
        Some("1\u{202f}234\u{202f}567,5")
    );

    vde_words::settle(Some(Language::English));
}

#[test]
fn a_line_can_be_copied_with_its_calculation_and_taken_away_by_its_menu() {
    let mut window = Window::open();

    window.reckons("2 + 2");
    window.reckons("3 + 3");
    window.wishes();
    window.says(Message::Copies(0));

    assert!(window.wishes().contains(&Wish::Copy("4".to_owned())));

    window.says(Message::CopiesWithCalculation(0));

    assert!(
        window
            .wishes()
            .contains(&Wish::Copy("2 + 2 = 4".to_owned()))
    );

    window.says(Message::Removes(0));

    assert_eq!(window.lines(), ["3 + 3"]);
}

#[test]
fn the_line_being_typed_and_what_is_wrong_with_it_stay_in_sight_as_the_sheet_fills() {
    let mut window = Window::open();

    for _ in 0..20 {
        window.reckons("1 + 1");
    }

    assert!(window.shows_above("active", "keypad"));

    window.reckons("1 / 0");

    assert!(window.shows_above("mistake", "keypad"));
}

#[test]
fn the_line_being_typed_stays_in_sight_when_the_bit_grid_grows() {
    let mut window = Window::open();

    window.face.is_sized(380, 700);
    window.says(Message::Goes(Mode::Programmer));

    for _ in 0..3 {
        window.reckons("1 + 1");
    }

    window.says(Message::Sized(64));

    assert!(window.shows_above("active", "bits"));
}

#[test]
fn the_bit_grid_leaves_room_for_the_line_in_a_window_too_low_for_both() {
    let mut window = Window::open();

    window.face.is_sized(380, 480);
    window.says(Message::Goes(Mode::Programmer));
    window.says(Message::Sized(64));
    window.reckons("1 + 1");

    assert!(window.shows_above("active", "word-bar"));
}

#[test]
fn a_sum_can_be_typed_with_the_pointer_alone() {
    let mut window = Window::open();

    for key in [
        "1", "2", "×", "brackets", "3", "+", "4", "brackets", "equals",
    ] {
        window.clicks(&pad(key));
    }

    assert_eq!(window.lines(), ["12×(3+4)"]);
    assert_eq!(window.answers(), ["84"]);

    for key in ["÷", "2", "5", "erase"] {
        window.clicks(&pad(key));
    }

    assert_eq!(window.line(), "84÷2");

    window.clicks(&pad("clear"));

    assert_eq!(window.line(), "");

    window.clicks(&pad("clear"));

    assert_eq!(window.app().book().cleared, 1);
}

#[test]
fn the_keys_of_a_programmer_write_numbers_in_the_base_that_is_shown() {
    let mut window = Window::open();

    window.says(Message::Goes(Mode::Programmer));

    for key in ["F", "F", "−", "A"] {
        window.clicks(&pad(key));
    }

    assert_eq!(window.line(), "0xFF−0xA");
    assert_eq!(window.live_answer().as_deref(), Some("0xF5"));

    window.says(Message::Shows(Base::Binary));
    window.clicks(&pad("clear"));

    for key in ["1", "7", "0"] {
        window.clicks(&pad(key));
    }

    assert_eq!(window.line(), "0b10");
}

#[test]
fn the_keys_write_the_amount_to_convert_and_can_be_put_away() {
    let mut window = Window::open();

    window.says(Message::Goes(Mode::Units));

    for key in ["clear", "4", "2"] {
        window.clicks(&pad(key));
    }

    assert_eq!(window.app().choices.amount, "42");

    window.says(Message::TogglesTheKeys);

    assert!(window.face.lies_where(&pad("4")).is_none());
    assert!(!window.app().kept().choices.has_keys);
}

#[test]
fn units_list_is_in_sight_above_the_keys_in_a_window_of_the_usual_size() {
    let mut window = Window::open();

    window.face.is_sized(380, 620);
    window.says(Message::Goes(Mode::Units));

    let bar = window.face.lies_where("units-bar").unwrap();
    let keys = window.face.lies_where("keypad").unwrap();

    assert!(keys.y - bar.bottom() >= 260.0);
    assert!(keys.bottom() <= 620.0);
}

#[test]
fn the_keys_and_the_line_being_typed_are_in_sight_in_a_wide_and_low_window() {
    for height in [480, 500, 520, 560, 640] {
        let mut window = Window::open();

        window.says(Message::TogglesScience);
        window.face.is_sized(680, height);
        window.reckons("1 + 1");

        let keys = window.face.lies_where("keypad").unwrap();

        assert!(window.shows_above("sub-bar", "active"), "{height}");
        assert!(window.shows_above("active", "keypad"), "{height}");
        assert!(keys.bottom() <= height as f32, "{height}");
    }
}

#[test]
fn an_answer_too_long_for_its_row_keeps_its_unit() {
    let mut settings = Settings::default();

    settings.text.size = 2.0;

    let mut window = Window::open_with(&settings, Measure::like(1.0, 16.0, 34.0));

    window.face.is_sized(300, 420);
    window.reckons("5 km in mi");

    let app = window.app();
    let sum = app.book().sums.last().unwrap();

    let shown = app.shown_answer(sum).unwrap();

    assert!(shown.len() < sum.answer.as_ref().unwrap().shown.len());
    assert!(
        shown.starts_with("3.1") && shown.ends_with(" mi"),
        "{shown}"
    );
}

#[test]
fn a_long_answer_shrinks_to_fit_without_cutting_and_copies_whole() {
    for share in [1.0_f64, 1.5] {
        let mut settings = Settings::default();

        settings.text.size = share;

        let measure = Measure::like(1.0, 8.0 * share as f32, 17.0 * share as f32);
        let mut sizes = Vec::new();

        for (expr, expected_copied) in [
            ("12345", "12345"),
            ("123456789012345", "123456789012345"),
            (
                "100000000000000 * 1000000000000000",
                "100000000000000000000000000000",
            ),
        ] {
            let mut window = Window::open_with(&settings, measure.clone());

            window.face.is_sized(300, 420);
            window.types(expr);

            let (drawn_number, _) = window.app().live_answer_parts().unwrap();
            let active = window.face.lies_where("active").unwrap();

            let sample = window
                .face
                .shapes()
                .into_iter()
                .find_map(|shape| match shape {
                    Shape::Sample(sample) if *sample.text == drawn_number => Some(*sample),
                    _ => None,
                })
                .expect("drawn live result sample");

            assert!(
                sample.rect.x >= active.x,
                "share={share} expr={expr} left={} active={}",
                sample.rect.x,
                active.x
            );
            assert!(
                sample.rect.right() <= active.right(),
                "share={share} expr={expr} right={} active={}",
                sample.rect.right(),
                active.right()
            );
            assert!(sample.rect.width <= active.width);
            assert!(!sample.text.contains('…'));
            assert_eq!(window.app().answer_to_copy().unwrap(), expected_copied);

            sizes.push(sample.pixels);
        }

        assert!(sizes[0] >= sizes[1], "share={share} sizes={sizes:?}");
        assert!(sizes[0] > sizes[1] || share == 1.0 && sizes[1] <= 28.0);

        let mut window = Window::open_with(&settings, measure);

        window.face.is_sized(300, 420);
        window.types("123456789012345678901234567890");

        let (drawn_number, _) = window.app().live_answer_parts().unwrap();
        let active = window.face.lies_where("active").unwrap();
        let sample = window
            .face
            .shapes()
            .into_iter()
            .find_map(|shape| match shape {
                Shape::Sample(sample) if *sample.text == drawn_number => Some(*sample),
                _ => None,
            })
            .expect("drawn 30-digit result sample");

        assert!(sample.rect.x >= active.x);
        assert!(sample.rect.right() <= active.right());
        assert!(!sample.text.contains('…'));
        assert!(
            sample.pixels < sizes[0],
            "30-digit result should shrink for share={share}: {sample:?} vs {}",
            sizes[0]
        );
        assert_eq!(
            window.app().answer_to_copy().unwrap(),
            "123456789012345678901234567890"
        );
    }
}

#[test]
fn striking_a_key_lights_it_briefly_and_rests_without_waking() {
    let mut window = Window::open();

    assert!(window.app().catches_up_at().is_none());

    window.types("8");

    assert!(window.app().active_key_is_struck("8"));
    assert!(window.app().catches_up_at().is_some());

    std::thread::sleep(Duration::from_millis(140));

    assert!(window.face.app_mut().catches_up());
    assert!(!window.app().active_key_is_struck("8"));
    assert!(window.app().catches_up_at().is_none());
}

#[test]
fn calculator_modes_pass_the_window_check() {
    for mode in [Mode::Sheet, Mode::Programmer, Mode::Units] {
        let mut window = Window::open();

        window.face.is_sized(600, 640);
        window.says(Message::Goes(mode));
        window.face.check().assert_clean();
    }
}
