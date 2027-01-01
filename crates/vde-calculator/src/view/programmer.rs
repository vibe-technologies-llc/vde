use vde_toolkit::{Area, Element, Ground, Ruled, Tone, Way, Wide, widgets::Size};

use super::{
    View, centred, choice, chosen_button, from_left_to_right, keypad, sheet, small, written,
};
use crate::{
    app::{Calculator, Message},
    programmer::{self, Base},
    words,
};

const APART: f32 = 2.0;
const SPACED: f32 = 6.0;

pub fn page(app: &Calculator) -> Vec<View> {
    let lines = sheet::lines(app, "programmer sheet");

    if app.sought.is_some() {
        return vec![lines];
    }

    let parts = Element::stacked(vec![
        level_with_the_keys(bases(app)),
        Element::gap(SPACED),
        level_with_the_keys(word(app)),
        Element::gap(SPACED),
        operators(),
        Element::gap(SPACED),
        level_with_the_keys(bits(app)),
    ]);
    let below = Area {
        ground: Ground::Ruled(Ruled::Page),
        around: (10.0 - APART, 8.0),
        ..Area::of("word", parts)
    };

    vec![
        lines,
        Element::Edge,
        Element::no_taller_than(tallest_panel(app), "panel", below.into()),
    ]
}

fn level_with_the_keys(part: View) -> View {
    Element::around(APART, 0.0, part)
}

fn tallest_panel(app: &Calculator) -> f32 {
    const ABOVE_AND_ONE_LINE: f32 = 144.0;
    const LEAST: f32 = 120.0;

    let keys = if app.has_keys() {
        keypad::height(app)
    } else {
        0.0
    };

    (app.height - ABOVE_AND_ONE_LINE * app.text_share - keys).max(LEAST)
}

fn bases(app: &Calculator) -> View {
    let pattern = app.pattern();
    let word = app.choices.word;

    let rows = Base::ALL
        .into_iter()
        .map(|base| {
            let filled = programmer::filled(pattern, base, word);
            let lines: Vec<String> = match base {
                Base::Binary if word.bits > 16 => bytes_in_lines(&filled, app),
                Base::Binary => vec![programmer::parted(&filled, 4)],
                Base::Decimal => vec![app.whole_number(&filled)],
                Base::Hexadecimal | Base::Octal => vec![filled],
            };
            let told = words::in_base(base.short(), lines.join(" "));

            let digits = lines
                .into_iter()
                .map(|line| {
                    Element::row(vec![
                        Element::Spread,
                        written(line, Size::Fixed, Tone::Plain, false),
                    ])
                })
                .collect();
            let inner = Element::row(vec![
                written(base.short(), Size::Small, Tone::Faint, true),
                Element::stacked(digits),
            ]);

            Area {
                is_chosen: app.choices.base == base,
                around: (10.0, 1.0),
                least: 22.0,
                means: Some(Message::Shows(base)),
                told: Some(told),
                ..Area::of(format!("base:{}", base.short()), inner)
            }
            .into()
        })
        .collect();

    Area {
        ground: Ground::Card,
        ..Area::of("bases", Element::stacked(rows))
    }
    .into()
}

fn bytes_in_lines(digits: &str, app: &Calculator) -> Vec<String> {
    const ROOM_FOR_FOUR_BYTES: f32 = 360.0;
    const IN_A_BYTE: usize = 8;

    let bytes = if app.width / app.text_share < ROOM_FOR_FOUR_BYTES {
        2
    } else {
        4
    };

    digits
        .as_bytes()
        .chunks(bytes * IN_A_BYTE)
        .map(|line| programmer::parted(&String::from_utf8_lossy(line), IN_A_BYTE))
        .collect()
}

fn word(app: &Calculator) -> View {
    let choices = programmer::SIZES
        .into_iter()
        .map(|bits| choice(&bits.to_string(), Message::Sized(bits)))
        .collect();
    let chosen = programmer::SIZES
        .iter()
        .position(|bits| *bits == app.choices.word.bits);

    Element::row(vec![
        Element::Segmented(choices, chosen).called(words::word_size()),
        chosen_button(
            None,
            words::signed(),
            app.choices.word.is_signed,
            Message::TogglesSigned,
        ),
    ])
}

fn operators() -> View {
    let keys = [
        ("AND", " & "),
        ("OR", " | "),
        ("XOR", " ^ "),
        ("NOT", "~"),
        ("<<", " << "),
        (">>", " >> "),
    ]
    .into_iter()
    .map(|(shown, writes)| {
        let key = Area {
            ground: Ground::Button,
            least: 28.0,
            means: Some(Message::Writes(writes)),
            told: Some(shown.to_owned()),
            ..Area::of(format!("operator:{shown}"), centred(shown))
        };

        Element::around(APART, 0.0, key.into())
    })
    .collect();

    Element::Several(Way::Joined, keys)
}

fn bits(app: &Calculator) -> View {
    const IN_A_ROW: u32 = 16;
    const NUMBER_OF_A_BIT: f32 = 18.0;

    let pattern = app.pattern();
    let size = app.choices.word.bits;
    let beside = NUMBER_OF_A_BIT * app.text_share;

    let rows = (0..size.div_ceil(IN_A_ROW)).rev().flat_map(|row| {
        let lowest = row * IN_A_ROW;
        let highest = size.min(lowest + IN_A_ROW) - 1;

        if size > IN_A_ROW {
            vec![short_row(pattern, lowest, highest, beside)]
        } else {
            marked_row(pattern, lowest, highest)
        }
    });

    Area {
        ground: Ground::Card,
        around: (8.0, 6.0),
        ..Area::of("bits", Element::stacked(rows.collect()))
    }
    .into()
}

fn short_row(pattern: u64, lowest: u32, highest: u32, beside: f32) -> View {
    let mut cells = vec![number_of_a_bit(highest, beside)];

    for bit in (lowest..=highest).rev() {
        cells.push(cell(bit, pattern >> bit & 1 == 1, 20.0));

        if bit > lowest && bit.is_multiple_of(4) {
            cells.push(nibble_gap());
        }
    }

    cells.push(number_of_a_bit(lowest, beside));
    Element::Several(Way::Joined, from_left_to_right(cells))
}

fn marked_row(pattern: u64, lowest: u32, highest: u32) -> Vec<View> {
    const IN_A_NIBBLE: u32 = 4;

    let mut cells = Vec::new();
    let mut marks = Vec::new();

    for bit in (lowest..=highest).rev() {
        cells.push(cell(bit, pattern >> bit & 1 == 1, 24.0));

        if bit.is_multiple_of(IN_A_NIBBLE) {
            marks.push(Element::row(from_left_to_right(vec![
                small((bit + IN_A_NIBBLE - 1).to_string(), Tone::Faint),
                Element::Spread,
                small(bit.to_string(), Tone::Faint),
            ])));

            if bit > lowest {
                cells.push(nibble_gap());
                marks.push(nibble_gap());
            }
        }
    }

    vec![
        Element::Several(Way::Joined, from_left_to_right(cells)),
        Element::Several(Way::Joined, from_left_to_right(marks)),
    ]
}

fn number_of_a_bit(bit: u32, wide: f32) -> View {
    Area {
        wide: Wide::Fixed(wide),
        ..Area::of(
            format!("number:{bit}"),
            Element::Centred(vde_toolkit::Text {
                text: bit.to_string(),
                size: Size::Small,
                tone: Tone::Faint,
                is_bold: false,
            }),
        )
    }
    .into()
}

fn cell(bit: u32, is_set: bool, tall: f32) -> View {
    let figure = if is_set { "1" } else { "0" };

    let told = if is_set {
        words::bit_on(bit)
    } else {
        words::bit_off(bit)
    };
    let cell = Area {
        ground: Ground::Button,
        least: tall,
        is_chosen: is_set,
        means: Some(Message::Flips(bit)),
        told: Some(told),
        ..Area::of(format!("bit:{bit}"), centred(figure))
    };

    Element::around(1.0, 1.0, cell.into())
}

fn nibble_gap() -> View {
    Area {
        wide: Wide::Fixed(6.0),
        ..Area::of("nibble gap", Element::gap(0.0))
    }
    .into()
}
