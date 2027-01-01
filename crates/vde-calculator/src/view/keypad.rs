use std::rc::Rc;

use vde_sums::DecimalMark;
use vde_toolkit::{
    Area, Drawn, Element, Ground, Text, Tone, Way,
    widgets::{Icon, Size},
};
use vde_words::common;

use super::{View, from_left_to_right, rail};
use crate::{
    app::{Calculator, Message, Mode},
    words,
};

#[derive(Clone, Copy)]
enum Key {
    Digit(&'static str),
    Operator(&'static str, fn() -> &'static str),
    Brackets,
    Mark,
    Clear,
    Erase,
    Equals,
}

const ADD: Key = Key::Operator("+", words::add);
const SUBTRACT: Key = Key::Operator("−", words::subtract);
const MULTIPLY: Key = Key::Operator("×", words::multiply);
const DIVIDE: Key = Key::Operator("÷", words::divide);
const PERCENT: Key = Key::Operator("%", words::percent);

const PLAIN: [[Key; 4]; 5] = [
    [Key::Clear, Key::Brackets, PERCENT, DIVIDE],
    [Key::Digit("7"), Key::Digit("8"), Key::Digit("9"), MULTIPLY],
    [Key::Digit("4"), Key::Digit("5"), Key::Digit("6"), SUBTRACT],
    [Key::Digit("1"), Key::Digit("2"), Key::Digit("3"), ADD],
    [Key::Digit("0"), Key::Mark, Key::Erase, Key::Equals],
];

const OF_PROGRAMMERS: [[Key; 6]; 4] = [
    [
        Key::Digit("A"),
        Key::Digit("B"),
        Key::Digit("7"),
        Key::Digit("8"),
        Key::Digit("9"),
        DIVIDE,
    ],
    [
        Key::Digit("C"),
        Key::Digit("D"),
        Key::Digit("4"),
        Key::Digit("5"),
        Key::Digit("6"),
        MULTIPLY,
    ],
    [
        Key::Digit("E"),
        Key::Digit("F"),
        Key::Digit("1"),
        Key::Digit("2"),
        Key::Digit("3"),
        SUBTRACT,
    ],
    [
        Key::Clear,
        Key::Brackets,
        Key::Digit("0"),
        Key::Erase,
        Key::Equals,
        ADD,
    ],
];

const APART: f32 = 2.5;
const AROUND: f32 = 8.0;
pub const BESIDE_THE_KEYS: f32 = 7.0;

pub fn keypad(app: &Calculator) -> View {
    let rows = if app.mode == Mode::Programmer {
        OF_PROGRAMMERS.iter().map(|row| row_of(app, row)).collect()
    } else {
        PLAIN.iter().map(|row| row_of(app, row)).collect()
    };

    Element::gliding(
        "keypad",
        rail(
            "keypad",
            (BESIDE_THE_KEYS, AROUND),
            0.0,
            Element::stacked(rows),
        ),
    )
}

pub fn height(app: &Calculator) -> f32 {
    let rows = rows_of(app) as f32;

    rows * (height_of_a_key(app) + 2.0 * APART) + 2.0 * AROUND
}

const fn rows_of(app: &Calculator) -> usize {
    match app.mode {
        Mode::Programmer => OF_PROGRAMMERS.len(),
        Mode::Sheet | Mode::Units => PLAIN.len(),
    }
}

fn height_of_a_key(app: &Calculator) -> f32 {
    const LEAST: f32 = 24.0;
    const MOST: f32 = 60.0;
    const OF_THE_BARS: f32 = 110.0;
    const OF_THE_FUNCTIONS: f32 = 148.0;
    const FUNCTIONS_BESIDE_AND_THE_BARS: f32 = 363.0;
    const BESIDE_THE_FUNCTIONS: f32 = 38.0;
    const UNITS_AND_THE_BARS: f32 = 384.0;

    if app.has_a_tray_beside_the_keys() {
        return BESIDE_THE_FUNCTIONS;
    }

    let has_functions_above = app.choices.is_scientific && !app.is_wide();

    let (share, taken) = match app.mode {
        Mode::Programmer => (0.3, OF_THE_BARS),
        Mode::Sheet if has_functions_above => (0.62, OF_THE_BARS + OF_THE_FUNCTIONS),
        Mode::Sheet | Mode::Units => (0.54, OF_THE_BARS),
    };

    let left_by = |above: f32| app.height - above * app.text_share - 2.0 * AROUND;
    let most = match app.mode {
        Mode::Units => left_by(UNITS_AND_THE_BARS),
        Mode::Sheet if app.has_a_tray_beside() => left_by(FUNCTIONS_BESIDE_AND_THE_BARS),
        Mode::Sheet | Mode::Programmer => f32::MAX,
    };
    let room = ((app.height - taken * app.text_share) * share).min(most);

    (room / rows_of(app) as f32 - 2.0 * APART)
        .clamp(LEAST, MOST)
        .round()
}

fn row_of(app: &Calculator, keys: &[Key]) -> View {
    let keys = keys
        .iter()
        .map(|key| Element::around(APART, APART, drawn(app, *key)))
        .collect();

    Element::Several(Way::Joined, from_left_to_right(keys))
}

fn drawn(app: &Calculator, key: Key) -> View {
    const LARGE_FROM: f32 = 32.0;

    let is_in_units = app.mode == Mode::Units;
    let tall = height_of_a_key(app);

    let large = |shown: &str, tone| {
        Element::Centred(Text {
            text: shown.to_owned(),
            size: if tall < LARGE_FROM {
                Size::Plain
            } else {
                Size::Large
            },
            tone,
            is_bold: false,
        })
    };

    let (name, told, inner, means) = match key {
        Key::Digit(digit) => {
            let is_usable = app.has_the_digit(digit);

            let tone = if is_usable { Tone::Plain } else { Tone::Faint };

            (
                digit,
                digit,
                large(digit, tone),
                is_usable.then_some(Message::Digit(digit)),
            )
        }

        Key::Operator(shown, told) => (
            shown,
            told(),
            large(shown, Tone::Accent),
            Some(Message::Writes(shown)),
        ),

        Key::Brackets => (
            "brackets",
            words::brackets(),
            large("( )", Tone::Plain),
            Some(Message::WritesABracket),
        ),

        Key::Mark => {
            let mark = match app.decimal_mark() {
                DecimalMark::Point => ".",
                DecimalMark::Comma => ",",
            };

            (
                "mark",
                words::decimal_mark(),
                large(mark, Tone::Plain),
                Some(Message::Writes(mark)),
            )
        }

        Key::Clear => (
            "clear",
            common::clear(),
            large("C", Tone::Danger),
            Some(Message::ClearsTheLine),
        ),

        Key::Erase => (
            "erase",
            words::erase(),
            pictured(Icon::Backspace),
            Some(Message::Erases),
        ),

        Key::Equals if is_in_units => (
            "swap",
            words::swap(),
            pictured(Icon::UpAndDown),
            Some(Message::Swaps),
        ),

        Key::Equals => (
            "equals",
            words::equals(),
            large("=", Tone::Accent),
            Some(Message::Entered),
        ),
    };

    let area = Area {
        ground: Ground::Button,
        least: tall,
        is_chosen: matches!(key, Key::Equals) && !is_in_units,
        means,
        told: Some(told.to_owned()),
        ..Area::of(format!("pad:{name}"), inner)
    };

    area.into()
}

fn pictured(icon: Icon) -> View {
    const SIDE: f32 = 18.0;

    Element::Drawn(Drawn {
        wide: None,
        tall: SIDE,
        draw: Rc::new(move |rect, on| {
            let (ink, behind) = (on.wear.text, on.wear.raised);

            on.icon_within(rect, SIDE, icon, ink, behind);
        }),
    })
}
