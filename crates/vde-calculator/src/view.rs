mod keypad;
mod programmer;
mod science;
mod sheet;
mod units;

use std::rc::Rc;

use vde_toolkit::{
    Area, BarButton, Button, Drawn, Element, Ground, Leads, Ruled, Text, Tone, Typing, Way, Wide,
    is_leftward_now,
    widgets::{Icon, Size},
};
use vde_words::common;

use crate::{
    app::{Calculator, Message, Mode, SEARCH, TRAY_BESIDE},
    words,
};

pub type View = Element<Message>;

const ASIDE: f32 = 10.0;

pub fn window(app: &Calculator) -> View {
    if app.own.is_in_front() {
        return app.own.view(words::calculator(), |rows| {
            let text = vec![
                rows.font(),
                rows.text_size(),
                rows.fixed_font(words::figures()),
                rows.fixed_text_size(),
            ];

            rows.sheet.group(words::text(), text);
        });
    }

    let place = Mode::ALL.iter().position(|mode| *mode == app.mode);
    let mut parts = Vec::new();

    if app.sought.is_some() {
        let search = Element::gliding("search", search_strip(app));

        parts.extend([search, Element::Edge]);
    }

    match app.mode {
        Mode::Sheet => parts.push(sheet_and_tray(app)),
        Mode::Programmer => parts.extend(programmer::page(app)),
        Mode::Units => parts.push(units::page(app)),
    }

    if app.has_a_tray_beside_the_keys() {
        let keys = vec![keypad::keypad(app), upright(), tray_beside(app)];

        parts.extend([Element::Edge, Element::Several(Way::Joined, keys)]);
    } else if app.has_keys() {
        parts.extend([Element::Edge, keypad::keypad(app)]);
    }

    if app.mode == Mode::Sheet || app.sought.is_some() {
        parts.extend([Element::Edge, foot(app)]);
    }

    Element::stacked(vec![
        sub_bar(app),
        Element::Edge,
        Element::tab_of(
            "modes",
            (place.unwrap_or_default(), format!("{:?}", app.mode)),
            Element::stacked(parts),
        ),
    ])
}

fn sheet_and_tray(app: &Calculator) -> View {
    let lines = sheet::lines(app, "sheet");

    if !app.choices.is_scientific || app.sought.is_some() || app.has_a_tray_beside_the_keys() {
        return lines;
    }

    if app.is_wide() {
        Element::Several(Way::Joined, vec![lines, upright(), tray_beside(app)])
    } else {
        Element::stacked(vec![
            lines,
            Element::Edge,
            Element::gliding(
                "tray below",
                rail(
                    "tray",
                    (keypad::BESIDE_THE_KEYS, 8.0),
                    0.0,
                    science::below(app),
                ),
            ),
        ])
    }
}

fn tray_beside(app: &Calculator) -> View {
    let tray = Area {
        ground: Ground::Ruled(Ruled::Rail),
        wide: Wide::Fixed(TRAY_BESIDE),
        around: (keypad::BESIDE_THE_KEYS, 8.0),
        is_from_the_top: true,
        ..Area::of("tray", science::beside(app))
    };

    Element::gliding("tray beside", tray.into())
}

fn sub_bar(app: &Calculator) -> View {
    let choices = Mode::ALL
        .into_iter()
        .map(|mode| choice(mode.called(), Message::Goes(mode)))
        .collect();
    let chosen = Mode::ALL.iter().position(|mode| *mode == app.mode);

    let mut row = vec![Element::Segmented(choices, chosen)];

    if app.mode != Mode::Units {
        let is_open = app.choices.is_scientific && app.mode == Mode::Sheet;

        row.push(
            chosen_button(Some(Icon::Function), "", is_open, Message::TogglesScience)
                .told(words::scientific_functions()),
        );
    }

    row.push(
        chosen_button(
            Some(Icon::Keys),
            "",
            app.choices.has_keys,
            Message::TogglesTheKeys,
        )
        .told(words::number_keys()),
    );

    rail("sub-bar", (ASIDE, 6.0), 40.0, Element::row(row))
}

fn search_strip(app: &Calculator) -> View {
    let entered = app.found().last().copied().map(Message::Inserts);
    let field = Element::Typing(Typing {
        key: SEARCH.to_owned(),
        text: app.sought.clone().unwrap_or_default(),
        unless_typed: words::search_history().to_owned(),
        icon: Some(Icon::Search),
        takes_the_keys: true,
        is_wide: true,
        selects: None,
        typed: Rc::new(Message::Sought),
        entered,
    });

    rail("search-strip", (ASIDE, 6.0), 0.0, field)
}

fn foot(app: &Calculator) -> View {
    let mut row = Vec::new();

    if app.sought.is_some() {
        row.push(small(
            words::sums_kept(app.book().sums.len() as u64),
            Tone::Faint,
        ));
        row.push(Element::Spread);

        if !app.book().sums.is_empty() {
            row.push(clear_history());
        }
    } else {
        row.push(angles_pill(app));

        if app.cleared_from.is_some() {
            row.push(Element::Spread);
            row.push(small(words::sheet_cleared(), Tone::Faint));
            row.push(Element::button(common::undo(), Message::PutsTheSheetBack));
        } else {
            row.push(Element::Spread);

            if let Some(answer) = app.answer_to_copy() {
                let copy = Element::Button(Button {
                    text: common::copy().to_owned(),
                    icon: Some(Icon::Copy),
                    is_main: false,
                    means: Some(Message::Nothing),
                });

                row.push(Element::Copies(answer, Box::new(copy)));
            }

            row.push(
                Element::icon(Icon::Trash, Some(Message::ClearsTheSheet))
                    .told(words::clear_sheet()),
            );
        }
    }

    rail("foot", (ASIDE, 2.0), 32.0, Element::row(row))
}

fn angles_pill(app: &Calculator) -> View {
    let (shown, told, next) = match app.choices.angles {
        vde_sums::Angles::Degrees => (
            words::degrees(),
            words::angles_in_degrees(),
            vde_sums::Angles::Radians,
        ),
        vde_sums::Angles::Radians => (
            words::radians(),
            words::angles_in_radians(),
            vde_sums::Angles::Degrees,
        ),
    };

    Element::Quiet {
        text: shown.to_owned(),
        means: Some(Message::TurnsAngles(next)),
        is_small: true,
    }
    .told(told)
}

fn clear_history() -> View {
    Element::Sign(vde_toolkit::Sign {
        text: words::clear_history().to_owned(),
        tone: Tone::Danger,
        means: Some(Message::AsksToClearHistory),
        ..vde_toolkit::Sign::of(Icon::Trash)
    })
}

fn rail(key: &str, around: (f32, f32), least: f32, inner: View) -> View {
    Area {
        ground: Ground::Ruled(Ruled::Rail),
        around,
        least,
        ..Area::of(key, inner)
    }
    .into()
}

fn upright() -> View {
    Element::Drawn(Drawn {
        wide: Some(1.0),
        tall: 0.0,
        draw: Rc::new(|rect, on| {
            let line = on.wear.line;

            on.fill(rect, line, 0.0);
        }),
    })
}

fn choice(text: &str, means: Message) -> vde_toolkit::Choice<Message> {
    vde_toolkit::Choice {
        text: text.to_owned(),
        tone: Tone::Plain,
        means,
    }
}

fn chosen_button(icon: Option<Icon>, text: &str, is_chosen: bool, means: Message) -> View {
    Element::BarButton(BarButton {
        icon,
        swatch: None,
        text: text.to_owned(),
        is_chosen,
        is_main: false,
        is_small: false,
        leads: Leads::Nowhere,
        means: Some(means),
        menu: None,
    })
}

fn sign(icon: Icon, tone: Tone) -> View {
    Element::Sign(vde_toolkit::Sign {
        tone,
        ..vde_toolkit::Sign::of(icon)
    })
}

fn written(text: impl Into<String>, size: Size, tone: Tone, is_bold: bool) -> View {
    Element::Text(Text {
        text: text.into(),
        size,
        tone,
        is_bold,
    })
}

fn small(text: impl Into<String>, tone: Tone) -> View {
    written(text, Size::Small, tone, false)
}

fn centred(text: impl Into<String>) -> View {
    Element::Centred(Text {
        text: text.into(),
        ..Text::default()
    })
}

fn from_left_to_right(mut parts: Vec<View>) -> Vec<View> {
    if is_leftward_now() {
        parts.reverse();
    }

    parts
}
