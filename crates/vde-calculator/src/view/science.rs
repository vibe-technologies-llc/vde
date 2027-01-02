use std::rc::Rc;

use vde_sums::Angles;
use vde_toolkit::{
    Area, Element, Ground, Menus, Room, Text, Tone, Way, Wide,
    widgets::{Entry, Icon},
};

use super::{View, menu_button};
use crate::{
    app::{Calculator, Message},
    words,
};

const HALF_GAP: f32 = 2.0;

#[derive(Clone, Copy)]
struct Sign {
    shown: &'static str,
    writes: &'static str,
    called: fn() -> &'static str,
}

const fn sign(shown: &'static str, writes: &'static str, called: fn() -> &'static str) -> Sign {
    Sign {
        shown,
        writes,
        called,
    }
}

const FIRST: [Sign; 15] = [
    sign("sin", "sin(", words::sine),
    sign("cos", "cos(", words::cosine),
    sign("tan", "tan(", words::tangent),
    sign("ln", "ln(", words::natural_logarithm),
    sign("log", "log(", words::logarithm),
    sign("x²", "²", words::squared),
    sign("xʸ", "^", words::to_the_power),
    sign("√", "√(", words::square_root),
    sign("1/x", "1/(", words::one_over),
    sign("n!", "!", words::factorial),
    sign("π", "π", words::pi),
    sign("e", "e", words::eulers_number),
    sign("(", "(", words::opening_bracket),
    sign(")", ")", words::closing_bracket),
    sign("|x|", "abs(", words::without_its_sign),
];

const SECOND: [Sign; 15] = [
    sign("asin", "asin(", words::inverse_sine),
    sign("acos", "acos(", words::inverse_cosine),
    sign("atan", "atan(", words::inverse_tangent),
    sign("eˣ", "exp(", words::e_to_the_power),
    sign("10ˣ", "10^", words::ten_to_the_power),
    sign("x³", "³", words::cubed),
    sign("root", "root(", words::any_root),
    sign("∛", "cbrt(", words::cube_root),
    sign("log₂", "log2(", words::logarithm_to_two),
    sign("mod", " mod ", words::remainder),
    sign("τ", "τ", words::tau),
    sign("%", "%", words::percent),
    sign("sinh", "sinh(", words::hyperbolic_sine),
    sign("cosh", "cosh(", words::hyperbolic_cosine),
    sign("tanh", "tanh(", words::hyperbolic_tangent),
];

pub fn stacked(app: &Calculator) -> View {
    tray(
        app,
        30.0,
        Room {
            before: 8.0,
            after: 8.0,
            above: 8.0,
            below: if app.has_keys() { 0.0 } else { 8.0 },
        },
    )
}

pub fn wide(app: &Calculator) -> View {
    tray(
        app,
        36.0,
        Room {
            before: 8.0,
            after: 0.0,
            above: 8.0,
            below: 8.0,
        },
    )
}

fn tray(app: &Calculator, key_height: f32, room: Room) -> View {
    let head = Element::with_room(
        Room {
            before: room.before,
            after: room.after,
            above: room.above,
            below: 6.0 - HALF_GAP,
        },
        Element::row(vec![angles_menu(app), Element::Spread, second_button(app)]),
    );

    let signs = if app.is_second { &SECOND } else { &FIRST };
    let rows: Vec<View> = signs
        .chunks(5)
        .map(|row| {
            let keys = row
                .iter()
                .map(|sign| Element::around(HALF_GAP, HALF_GAP, key(*sign, key_height)))
                .collect();

            Element::Several(Way::Joined, keys)
        })
        .collect();

    let grid = Element::with_room(
        Room {
            before: (room.before - HALF_GAP).max(0.0),
            after: (room.after - HALF_GAP).max(0.0),
            above: 0.0,
            below: (room.below - HALF_GAP).max(0.0),
        },
        Element::stacked(rows),
    );

    Area {
        is_from_the_top: true,
        ..Area::of("tray", Element::stacked(vec![head, grid]))
    }
    .into()
}

fn key(sign: Sign, tall: f32) -> View {
    let called = (sign.called)();

    Area {
        ground: Ground::Button,
        least: tall,
        means: Some(Message::Writes(sign.writes)),
        told: (called != sign.shown).then(|| called.to_owned()),
        ..Area::of(
            format!("key:{}", sign.writes),
            Element::Centred(Text {
                text: sign.shown.to_owned(),
                ..Text::default()
            }),
        )
    }
    .into()
}

fn angles_menu(app: &Calculator) -> View {
    let current = app.choices.angles;
    let label = match current {
        Angles::Degrees => words::degrees(),
        Angles::Radians => words::radians(),
    };

    let menu: Menus<Message> = Rc::new(move || {
        vec![vec![
            Entry {
                means: Message::TurnsAngles(Angles::Degrees),
                icon: if current == Angles::Degrees {
                    Icon::Check
                } else {
                    Icon::Blank
                },
                text: words::degrees().to_owned(),
                about: String::new(),
                chords: Vec::new(),
                marked: None,
            },
            Entry {
                means: Message::TurnsAngles(Angles::Radians),
                icon: if current == Angles::Radians {
                    Icon::Check
                } else {
                    Icon::Blank
                },
                text: words::radians().to_owned(),
                about: String::new(),
                chords: Vec::new(),
                marked: None,
            },
        ]]
    });

    menu_button("angles", label.to_owned(), 26.0, menu)
}

fn second_button(app: &Calculator) -> View {
    let tone = if app.is_second {
        Tone::Accent
    } else {
        Tone::Plain
    };

    Area {
        wide: Wide::Snug,
        least: 26.0,
        around: (10.0, 0.0),
        is_chosen: app.is_second,
        means: Some(Message::TogglesSecond),
        told: Some(words::second_functions_told().to_owned()),
        ..Area::of("second", Element::toned(words::second_functions(), tone))
    }
    .into()
}
