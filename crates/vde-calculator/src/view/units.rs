use std::rc::Rc;

use vde_toolkit::{
    Area, Drops, Element, Ground, Menus, Setting, Tone, Typing, Way,
    widgets::{Entry, Icon},
};

use super::{View, choice, sheet::words_for, written};
use crate::{
    app::{AMOUNT, Calculator, Message},
    sheet::Reading,
    units::{CATEGORIES, Category},
    words,
};

const APART: f32 = 4.0;

pub fn page(app: &Calculator) -> View {
    let (category, from, to) = app.category();

    let mut parts = vec![
        source(app, category, from),
        swap(),
        target(app, category, to),
    ];

    parts.extend(others(app, category, from, to));

    let mut all = categories(app);

    all.extend([
        Element::gap(APART),
        Element::tab_of(
            "categories",
            (app.choices.category, app.choices.category.to_string()),
            Element::Several(Way::Close, parts),
        ),
    ]);

    Element::scrolled(
        "units",
        Element::around(10.0, 10.0, Element::Several(Way::Close, all)),
    )
}

fn categories(app: &Calculator) -> Vec<View> {
    const ALL_IN_A_ROW_FROM: f32 = 360.0;

    let in_a_row = if app.width / app.text_share < ALL_IN_A_ROW_FROM {
        CATEGORIES.len() / 2
    } else {
        CATEGORIES.len()
    };

    CATEGORIES
        .chunks(in_a_row)
        .enumerate()
        .map(|(row, categories)| {
            let first = row * in_a_row;
            let choices = categories
                .iter()
                .enumerate()
                .map(|(place, found)| choice((found.called)(), Message::InCategory(first + place)))
                .collect();
            let chosen = app
                .choices
                .category
                .checked_sub(first)
                .filter(|place| *place < categories.len());

            Element::Segmented(choices, chosen)
        })
        .collect()
}

fn source(app: &Calculator, category: &'static Category, from: usize) -> View {
    let amount = Element::Typing(Typing {
        key: AMOUNT.to_owned(),
        text: app.choices.amount.clone(),
        unless_typed: words::amount().to_owned(),
        icon: None,
        takes_the_keys: true,
        is_wide: true,
        selects: None,
        typed: Rc::new(Message::Amount),
        entered: None,
    });

    let mut rows = vec![
        chooser(words::from(), category, from, Message::From),
        amount,
    ];

    if let Reading::Mistake(trouble) = app.measured(app.category().2) {
        let said = words_for(&trouble, &app.choices.amount);

        rows.push(Element::prose(said, Tone::Danger));
    }

    Element::card(Element::Several(Way::Close, rows))
}

fn target(app: &Calculator, category: &'static Category, to: usize) -> View {
    let mut row = Vec::new();

    if let Some(answer) = app.measured(to).answer() {
        row.push(Element::title(answer.number()));
        row.extend(answer.unit.map(|unit| Element::toned(unit, Tone::Faint)));
        row.push(Element::Spread);

        let copy = Element::icon(Icon::Copy, Some(Message::Nothing)).told(words::copy_answer());

        row.push(Element::Copies(answer.copied.clone(), Box::new(copy)));
    } else {
        row.push(Element::title(" "));
    }

    let rows = vec![
        chooser(words::to(), category, to, Message::To),
        Element::row(row),
    ];

    Element::card(Element::Several(Way::Close, rows))
}

fn chooser(
    name: &'static str,
    category: &'static Category,
    chosen: usize,
    means: fn(usize) -> Message,
) -> View {
    let shown = category
        .units
        .get(chosen)
        .map(|unit| (unit.called)().to_owned())
        .unwrap_or_default();

    let menu: Menus<Message> = Rc::new(move || {
        let entries = category
            .units
            .iter()
            .enumerate()
            .map(|(place, unit)| Entry {
                means: means(place),
                icon: if place == chosen {
                    Icon::Check
                } else {
                    Icon::Blank
                },
                text: (unit.called)().to_owned(),
                about: String::new(),
                chords: Vec::new(),
                marked: None,
            })
            .collect();

        vec![entries]
    });

    Element::setting(
        name,
        "",
        Setting::Drops {
            text: shown,
            drops: Drops::Menu(menu),
        },
        None,
    )
}

fn swap() -> View {
    Element::row(vec![
        Element::Spread,
        Element::icon(Icon::UpAndDown, Some(Message::Swaps)).told(words::swap()),
        Element::Spread,
    ])
}

fn others(app: &Calculator, category: &'static Category, from: usize, to: usize) -> Vec<View> {
    let rows: Vec<View> = category
        .others(from, to)
        .filter_map(|(place, unit)| {
            let reading = app.measured(place);
            let shown = reading.answer()?.shown.clone();
            let name = (unit.called)();

            let inner = Element::row(vec![
                Element::toned(name, Tone::Faint),
                Element::Spread,
                written(shown.as_str(), Default::default(), Tone::Plain, false),
            ]);
            let row = Area {
                around: (12.0, 4.0),
                least: 30.0,
                means: Some(Message::To(place)),
                told: Some(words::in_unit(name, &shown)),
                ..Area::of(format!("other:{}", unit.name), inner)
            };

            Some(row.into())
        })
        .collect();

    if rows.is_empty() {
        return Vec::new();
    }

    let card = Area {
        ground: Ground::Card,
        ..Area::of("other units", Element::stacked(rows))
    };

    vec![
        Element::gap(APART),
        Element::label(words::other_units()),
        card.into(),
    ]
}
