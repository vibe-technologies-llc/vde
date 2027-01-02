use std::rc::Rc;

use vde_toolkit::{
    Area, Element, Rows, Shown, Tone, Wide,
    config::Settings,
    in_a_card::small_sign,
    sheet::Change,
    widgets::{Icon, Lettered, POINTS_OF_A_CELL, Rect, Word},
};

use super::drawn::write_in_cells;
use crate::{
    app::Message,
    schemes::{SCHEMES, colours_for},
    words,
};

const IN_A_ROW: usize = 5;
const SHOWN_FIRST: [&str; 4] = [
    "catppuccin-mocha",
    "gruvbox-dark",
    "nord",
    "solarized-light",
];

pub fn pictured(rows: &mut Rows<'_, Message>, shows_all: bool) {
    const LEAST: f32 = 118.0;

    let now = rows.sheet.now(|settings| settings);
    let chosen = now.terminal.colours.clone();
    let named = |id: &str| {
        SCHEMES
            .iter()
            .find(|scheme| scheme.id == id)
            .map(|scheme| (scheme.name, Some(scheme.id)))
    };

    let first = [(words::as_the_desktop(), None)];
    let all: Vec<(&str, Option<&str>)> = if shows_all {
        first
            .into_iter()
            .chain(SCHEMES.iter().map(|scheme| (scheme.name, Some(scheme.id))))
            .collect()
    } else {
        let mut few: Vec<_> = first
            .into_iter()
            .chain(SHOWN_FIRST.iter().filter_map(|id| named(id)))
            .collect();

        if let Some(one) = chosen.as_deref().and_then(named)
            && !few.contains(&one)
        {
            few.pop();
            few.push(one);
        }

        few
    };
    let pictures = all
        .into_iter()
        .map(|(name, id)| picture(&now, name, id, chosen.as_deref() == id))
        .collect();

    rows.sheet.headed(
        words::colors(),
        Some(shows_all_or_few(shows_all)),
        Element::Wrapped(IN_A_ROW, LEAST, pictures),
    );
}

fn shows_all_or_few(shows_all: bool) -> Element<Message> {
    const AROUND: (f32, f32) = (8.0, 0.0);
    const BETWEEN: u16 = 6;

    let (text, icon) = if shows_all {
        (words::show_fewer(), Icon::Above)
    } else {
        (words::show_all(), Icon::Right)
    };

    Area {
        wide: Wide::Snug,
        around: AROUND,
        means: Some(Message::ShowAllSchemes(!shows_all)),
        ..Area::of(
            "all color schemes",
            Element::apart(
                BETWEEN,
                vec![
                    vde_toolkit::in_a_card::small(text, Tone::Faint),
                    small_sign(icon, Tone::Faint),
                ],
            ),
        )
    }
    .into()
}

fn picture(now: &Settings, name: &str, id: Option<&str>, is_chosen: bool) -> Element<Message> {
    const A_LINE: f32 = 16.0;
    const LINES: f32 = 3.0;
    const SMALLER: f32 = 0.85;
    const ACROSS: f32 = 10.0;
    const DOWN: f32 = 9.0;
    const BOLDER: u16 = 700;
    const SQUARE: f32 = 7.0;

    let id = id.map(str::to_owned);
    let mut dressed = now.clone();

    dressed.terminal.colours.clone_from(&id);

    let colours = colours_for(&dressed);
    let lettered = Lettered {
        family: now
            .text_of("vde-terminal")
            .fixed_font
            .unwrap_or_default()
            .into(),
        points: POINTS_OF_A_CELL * SMALLER,
        weight: 400,
        bold_weight: BOLDER,
        bold: None,
        features: Default::default(),
        letter_spacing: 0.0,
        line_spacing: 0.0,
        joins: false,
    };

    let named = |place: usize| colours.indexed[place];
    let word = |row, column, text: &str, colour, is_bold| Word {
        row,
        column,
        text: text.to_owned(),
        colour,
        is_bold,
    };
    let [red, green, yellow, blue, magenta, cyan] = [1, 2, 3, 4, 5, 6].map(named);

    let words = vec![
        word(0, 0, "~", blue, true),
        word(0, 2, "❯", green, false),
        word(0, 4, "ls", colours.foreground, false),
        word(1, 0, "src", blue, true),
        word(1, 4, "run.sh", green, false),
    ];
    let squares = [red, green, yellow, blue, magenta, cyan];
    let ground = colours.background;

    Element::Shown(Shown {
        name: name.to_owned(),
        tall: 2.0 * DOWN + LINES * A_LINE * now.text_of("vde-terminal").size as f32,
        draw: Rc::new(move |rect, on| {
            let at = Rect {
                x: rect.x + on.of(ACROSS),
                y: rect.y + on.of(DOWN),
                width: rect.width - on.of(ACROSS),
                height: 0.0,
            };

            let (wide, tall) = (on.of(SQUARE).round(), on.measure.cells_of(&lettered).height);

            on.fill(rect, ground, 0.0);

            for (place, colour) in squares.into_iter().enumerate() {
                let square = Rect::new(
                    at.x + place as f32 * wide,
                    (at.y + 2.0 * tall + (tall - wide) / 2.0).round(),
                    wide,
                    wide,
                );

                on.fill(square, colour, 0.0);
            }

            write_in_cells(words.clone(), &lettered, (at, ground), on);
        }),
        is_chosen,
        is_open: false,
        means: Some(Change::by(move |settings| settings.terminal.colours.clone_from(&id)).into()),
        menu: None,
    })
}
