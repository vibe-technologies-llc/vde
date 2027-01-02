use std::rc::Rc;

use vde_toolkit::{
    Area, Drawn, Element, Menus, Room, Tone, TypedLine, Typing, Wide,
    widgets::{Entry, Icon, Size},
};

use super::{View, menu_button, sheet::words_for, written};
use crate::{
    app::{ACTIVE, Calculator, MISTAKE, Message},
    sheet::Reading,
    units::{CATEGORIES, Measured},
    words,
};

pub fn bar(app: &Calculator) -> View {
    let current = app.choices.category.min(CATEGORIES.len() - 1);
    let label = (CATEGORIES[current].called)();

    let menu: Menus<Message> = Rc::new(move || {
        let entries = CATEGORIES
            .iter()
            .enumerate()
            .map(|(place, category)| Entry {
                means: Message::InCategory(place),
                icon: if place == current {
                    Icon::Check
                } else {
                    Icon::Blank
                },
                text: (category.called)().to_owned(),
                about: String::new(),
                chords: Vec::new(),
                marked: None,
            })
            .collect();

        vec![entries]
    });

    let chooser = menu_button("category", label.to_owned(), 28.0, menu);

    Area {
        least: 36.0,
        inner: Element::with_room(
            Room {
                before: 8.0,
                after: 8.0,
                above: 0.0,
                below: 0.0,
            },
            Element::row(vec![chooser, Element::Spread]),
        ),
        ..Area::of("units-bar", Element::gap(0.0))
    }
    .into()
}

pub fn list(app: &Calculator) -> View {
    let (category, active) = app.category();
    let mut rows = Vec::with_capacity(category.units.len() + 1);

    for (place, unit) in category.units.iter().copied().enumerate() {
        if place == active {
            rows.push(active_row(app, unit));

            if let Reading::Mistake(trouble) = app.measured((place + 1) % category.units.len()) {
                let said = words_for(&trouble, &app.choices.amount);
                let mistake = Area {
                    around: (10.0, 2.0),
                    ..Area::of(
                        MISTAKE,
                        Element::row(vec![Element::Spread, Element::prose(said, Tone::Danger)]),
                    )
                };

                rows.push(mistake.into());
            }
        } else {
            rows.push(other_row(app, place, unit));
        }
    }

    Element::scrolled(
        "units",
        Element::with_room(
            Room {
                before: 0.0,
                after: 8.0,
                above: 0.0,
                below: 0.0,
            },
            Element::stacked(rows),
        ),
    )
}

fn active_row(app: &Calculator, unit: Measured) -> View {
    let typed = Element::TypedLine(Box::new(TypedLine {
        typing: Typing {
            key: app.unit_field_key(),
            text: app.choices.amount.clone(),
            unless_typed: "0".to_owned(),
            icon: None,
            takes_the_keys: true,
            is_wide: true,
            selects: app.unit_selected.then_some(app.choices.amount.len()),
            typed: Rc::new(Message::Amount),
            entered: Some(Message::UnitEntered),
        },
        size: Size::Large,
        is_bold: true,
        tone: Tone::Accent,
    }));

    let symbol = Area {
        wide: Wide::Fixed(32.0),
        ..Area::of(
            format!("unit-sym:{}", unit.name),
            written(unit.name, Size::Small, Tone::Accent, false),
        )
    };
    let inner = Element::apart(
        10,
        vec![
            written((unit.called)(), Size::Plain, Tone::Accent, false),
            typed,
            symbol.into(),
        ],
    );

    Area {
        is_chosen: true,
        around: (10.0, 0.0),
        least: 44.0,
        ..Area::of(ACTIVE, inner)
    }
    .into()
}

fn other_row(app: &Calculator, place: usize, unit: Measured) -> View {
    let is_pointed = app.pointed_unit == Some(place);
    let reading = app.measured(place);
    let answer = reading.answer();
    let number = answer.map_or_else(String::new, |a| a.number().to_owned());
    let name = (unit.called)();

    let mut items = vec![
        written(name, Size::Plain, Tone::Plain, false),
        Element::Spread,
    ];

    if is_pointed && let Some(answer) = answer {
        let copy_icon = Element::Drawn(Drawn {
            wide: None,
            tall: 15.0,
            draw: Rc::new(|rect, on| {
                on.icon_within(rect, 15.0, Icon::Copy, on.wear.faint, on.wear.ground);
            }),
        });
        let copy = Area {
            wide: Wide::Fixed(26.0),
            least: 24.0,
            means: Some(Message::Nothing),
            told: Some(words::copy_this_answer().to_owned()),
            ..Area::of(format!("unit-copy:{place}"), copy_icon)
        };

        items.push(Element::Copies(
            answer.copied.clone(),
            Box::new(copy.into()),
        ));
    }

    items.push(written(number.as_str(), Size::Plain, Tone::Plain, true));
    items.push(
        Area {
            wide: Wide::Fixed(32.0),
            ..Area::of(
                format!("unit-sym:{}", unit.name),
                written(unit.name, Size::Small, Tone::Faint, false),
            )
        }
        .into(),
    );

    let row = Area {
        around: (10.0, 0.0),
        least: 32.0,
        means: Some(Message::From(place)),
        told: Some(words::in_unit(name, &number)),
        ..Area::of(format!("unit:{}", unit.name), Element::apart(10, items))
    };

    Element::LookedAt(
        Rc::new(move |pointed| Message::PointedUnit(place, pointed)),
        Box::new(row.into()),
    )
}
