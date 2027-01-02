use std::{rc::Rc, sync::Arc};

use vde_sums::DecimalMark;
use vde_toolkit::{
    Area, Drawn, Element, Ground, Room, Way,
    widgets::{Icon, Ink, mixed},
};
use vde_words::common;

use super::{SampleStyle, View, from_left_to_right, push_sample};
use crate::{
    app::{Calculator, Message, Mode},
    words,
};

const GAP: f32 = 4.0;
const HALF_GAP: f32 = 2.0;
const PAD: f32 = 8.0;
const KEY_RADIUS: f32 = 7.0;

#[derive(Clone, Copy)]
enum Key {
    Digit(&'static str),
    Operator(&'static str, fn() -> &'static str),
    Bitwise(&'static str, &'static str),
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

const OF_PROGRAMMERS: [[Key; 6]; 5] = [
    [
        Key::Bitwise("AND", " & "),
        Key::Bitwise("OR", " | "),
        Key::Bitwise("XOR", " ^ "),
        Key::Bitwise("NOT", "~"),
        Key::Bitwise("<<", " << "),
        Key::Bitwise(">>", " >> "),
    ],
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

pub fn keypad(app: &Calculator) -> View {
    let rows: Vec<View> = if app.mode == Mode::Programmer {
        OF_PROGRAMMERS.iter().map(|row| row_of(app, row)).collect()
    } else {
        PLAIN.iter().map(|row| row_of(app, row)).collect()
    };

    let grid = Element::with_room(
        Room {
            before: PAD - HALF_GAP,
            after: PAD - HALF_GAP,
            above: PAD - HALF_GAP,
            below: PAD - HALF_GAP,
        },
        Element::stacked(rows),
    );

    Element::gliding("keypad", Area::of("keypad", grid).into())
}

pub fn height_of_a_key(app: &Calculator) -> f32 {
    if app.has_a_tray_beside_the_keys() {
        return 34.0;
    }

    match app.mode {
        Mode::Programmer => 34.0,

        Mode::Units => {
            if app.height / app.text_share < 520.0 {
                32.0
            } else {
                38.0
            }
        }

        Mode::Sheet => {
            let scaled_h = app.height / app.text_share;

            if app.choices.is_scientific {
                if scaled_h < 560.0 { 34.0 } else { 42.0 }
            } else if scaled_h < 470.0 {
                34.0
            } else {
                46.0
            }
        }
    }
}

pub fn keypad_height(app: &Calculator) -> f32 {
    if !app.has_keys() {
        return 0.0;
    }

    let rows = 5.0;

    rows * height_of_a_key(app) + (rows - 1.0) * GAP + 2.0 * PAD
}

fn row_of(app: &Calculator, keys: &[Key]) -> View {
    let keys = keys
        .iter()
        .map(|key| Element::around(HALF_GAP, HALF_GAP, drawn(app, *key)))
        .collect();

    Element::Several(Way::Joined, from_left_to_right(keys))
}

fn drawn(app: &Calculator, key: Key) -> View {
    let tall = height_of_a_key(app);
    let font_px = if tall < 32.0 || app.text_share > 1.25 {
        15.0
    } else {
        18.0
    };
    let family = Arc::clone(&app.interface_font);

    let (name, told, means, ground, inner) = match key {
        Key::Digit(digit) => {
            let is_usable = app.has_the_digit(digit);
            let is_struck = app.active_key_is_struck(digit);

            let inner = key_face(
                digit,
                family,
                tall,
                font_px,
                KeyTone::Digit(is_usable),
                is_struck,
            );

            (
                digit,
                digit,
                is_usable.then_some(Message::Digit(digit)),
                Ground::Button,
                inner,
            )
        }

        Key::Operator(shown, told) => {
            let is_struck = app.active_key_is_struck(shown);
            let inner = key_face(shown, family, tall, font_px, KeyTone::Operator, is_struck);

            (
                shown,
                told(),
                Some(Message::Writes(shown)),
                Ground::Button,
                inner,
            )
        }

        Key::Bitwise(shown, writes) => {
            let inner = Element::Drawn(Drawn {
                wide: None,
                tall,
                draw: Rc::new(move |rect, on| {
                    on.middle(rect, shown, Ink::of(on.wear.accent_ink, on.wear.bar));
                }),
            });

            (
                shown,
                shown,
                Some(Message::Writes(writes)),
                Ground::Clear,
                inner,
            )
        }

        Key::Brackets => {
            let is_struck = app.active_key_is_struck("brackets");
            let inner = key_face("( )", family, tall, font_px, KeyTone::Operator, is_struck);

            (
                "brackets",
                words::brackets(),
                Some(Message::WritesABracket),
                Ground::Button,
                inner,
            )
        }

        Key::Mark => {
            let mark = match app.decimal_mark() {
                DecimalMark::Point => ".",
                DecimalMark::Comma => ",",
            };
            let is_struck = app.active_key_is_struck("mark");

            let inner = key_face(mark, family, tall, font_px, KeyTone::Digit(true), is_struck);

            (
                "mark",
                words::decimal_mark(),
                Some(Message::Writes(mark)),
                Ground::Button,
                inner,
            )
        }

        Key::Clear => {
            let is_struck = app.active_key_is_struck("clear");
            let inner = key_face("C", family, tall, font_px, KeyTone::Operator, is_struck);

            (
                "clear",
                common::clear(),
                Some(Message::ClearsTheLine),
                Ground::Button,
                inner,
            )
        }

        Key::Erase => {
            let is_struck = app.active_key_is_struck("erase");
            let side = if app.mode == Mode::Programmer {
                17.0
            } else {
                18.0
            };

            let inner = Element::Drawn(Drawn {
                wide: None,
                tall,
                draw: Rc::new(move |rect, on| {
                    let behind = if is_struck {
                        let lit = mixed(on.wear.ground, on.wear.text, 0.15);

                        on.fill(rect, lit, on.of(KEY_RADIUS));
                        lit
                    } else {
                        on.wear.raised
                    };

                    on.icon_within(rect, side, Icon::Backspace, on.wear.text, behind);
                }),
            });

            (
                "erase",
                words::erase(),
                Some(Message::Erases),
                Ground::Button,
                inner,
            )
        }

        Key::Equals => {
            let is_struck = app.active_key_is_struck("equals");
            let inner = Element::Drawn(Drawn {
                wide: None,
                tall,
                draw: Rc::new(move |rect, on| {
                    let wear = *on.wear;
                    let fill = if is_struck {
                        mixed(wear.accent, wear.on_accent, 0.18)
                    } else {
                        wear.accent
                    };

                    on.fill(rect, fill, on.of(KEY_RADIUS));
                    push_sample(
                        on,
                        rect,
                        "=",
                        SampleStyle {
                            family: Arc::clone(&family),
                            pixels: font_px,
                            weight: 400,
                            colour: wear.on_accent,
                            behind: fill,
                            centred: true,
                        },
                    );
                }),
            });

            (
                "equals",
                words::equals(),
                Some(Message::Entered),
                Ground::Clear,
                inner,
            )
        }
    };

    Area {
        ground,
        least: tall,
        means,
        told: Some(told.to_owned()),
        ..Area::of(format!("pad:{name}"), inner)
    }
    .into()
}

#[derive(Clone, Copy)]
enum KeyTone {
    Digit(bool),
    Operator,
}

fn key_face(
    shown: &'static str,
    family: Arc<str>,
    tall: f32,
    font_px: f32,
    tone: KeyTone,
    is_struck: bool,
) -> View {
    Element::Drawn(Drawn {
        wide: None,
        tall,
        draw: Rc::new(move |rect, on| {
            let wear = *on.wear;
            let behind = if is_struck {
                let lit = mixed(wear.ground, wear.text, 0.15);

                on.fill(rect, lit, on.of(KEY_RADIUS));
                lit
            } else {
                wear.raised
            };

            let ink = match tone {
                KeyTone::Digit(true) => wear.text,
                KeyTone::Digit(false) => mixed(behind, wear.text, 0.35),
                KeyTone::Operator => wear.accent_ink,
            };

            push_sample(
                on,
                rect,
                shown,
                SampleStyle {
                    family: Arc::clone(&family),
                    pixels: font_px,
                    weight: 400,
                    colour: ink,
                    behind,
                    centred: true,
                },
            );
        }),
    })
}
