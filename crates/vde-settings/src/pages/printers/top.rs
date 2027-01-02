use std::rc::Rc;

use vde_printing::{Found, Printer, Service};
use vde_toolkit::{
    Button, Element, Ground, Setting, Tone, Typing, Words,
    in_a_card::{self, CardRow},
    widgets::Icon,
};
use vde_words::common;

use super::{Asked, Concern, Nearby, Printers, message, one::in_a_row, said};
use crate::{
    Message,
    sheet::{Row, Sheet},
    words,
};

const TALL: f32 = 240.0;
const LOWER: f32 = 150.0;

pub fn fill(sheet: &mut Sheet, page: &Printers) {
    let Some(seen) = &page.seen else {
        return;
    };

    match seen.service {
        Service::NotInstalled => {
            let told = (
                words::printers_not_installed(),
                words::printers_not_installed_about(),
            );

            sheet.free("", hollow("no print service", TALL, told));
            return;
        }

        Service::NotRunning => {
            let told = (
                words::printers_not_running(),
                words::printers_not_running_about(),
            );
            let start = if page.is_starting {
                main_button(words::printers_starting(), None)
            } else {
                main_button(words::printers_start(), Some(message(Asked::Start)))
            };

            sheet.free("", hollow("the print service does not run", LOWER, told));
            sheet.free("", Element::middle(start));
            return;
        }

        Service::There => {}
    }

    match &seen.printers {
        Err(_) => {
            let told = (words::printers_not_read(), words::printers_not_read_about());
            let again = main_button(words::printers_try_again(), Some(message(Asked::ReadAgain)));

            sheet.free("", hollow("the printers were not read", LOWER, told));
            sheet.free("", Element::middle(again));
            return;
        }

        Ok(all) if all.is_empty() => {
            let about = match page.nearby {
                Nearby::NotLooked => words::printers_none_about_by_address(),
                Nearby::NotYet | Nearby::Known(_) => words::printers_none_about(),
            };
            let told = (words::printers_none(), about);

            sheet.free("", hollow("no printers", LOWER, told));
        }

        Ok(all) => {
            let mut all: Vec<&Printer> = all.iter().collect();

            all.sort_by_key(|printer| (!printer.is_default, printer.called.to_lowercase()));
            sheet.card("", None, all.into_iter().map(row_of).collect());
        }
    }

    let (found, looks) = nearby(page);

    sheet.card(
        words::printers_nearby(),
        looks.then(|| in_a_card::small(words::printers_looking(), Tone::Faint)),
        found.into_iter().chain(by_address(page)).collect(),
    );
}

fn hollow(key: &str, tall: f32, told: (&str, &str)) -> Element<Message> {
    in_a_card::hollow(
        key,
        (Ground::Clear, tall),
        in_a_card::sign_of(32.0, Icon::Printer, Tone::Faint),
        told,
    )
}

fn main_button(text: &str, means: Option<Message>) -> Element<Message> {
    Element::Button(Button {
        text: text.to_owned(),
        icon: None,
        is_main: true,
        means,
    })
}

fn row_of(printer: &Printer) -> Row {
    let standing = said::standing(printer);
    let words = Element::Words(Words {
        name: printer.called.clone(),
        beside: printer.place.clone().unwrap_or_default(),
        about: standing.told.clone(),
        ..Words::default()
    });

    let needs_heed = matches!(standing.tone, Tone::Danger | Tone::Warning);
    let parts = [in_a_card::sign(Icon::Printer, Tone::Faint), words]
        .into_iter()
        .chain(needs_heed.then(|| in_a_card::sign(Icon::Warning, standing.tone)))
        .chain(
            printer
                .is_default
                .then(|| in_a_card::small(words::printers_default(), Tone::Faint)),
        )
        .chain([in_a_card::small_sign(Icon::Right, Tone::Faint)])
        .collect();

    let named = if printer.is_default {
        words::printers_named_default(&printer.called)
    } else {
        printer.called.clone()
    };
    let row = CardRow {
        least: CardRow::<Message>::TWO_LINES,
        named: Some(named),
        means: Some(message(Asked::Open(printer.name.clone()))),
        ..CardRow::of(format!("printer {}", printer.name), parts)
    };

    Row::of(&printer.called, &standing.told, row.view())
}

fn nearby(page: &Printers) -> (Vec<Row>, bool) {
    let offered = page.offered();
    let (is_looking, is_looked) = match &page.nearby {
        Nearby::NotYet => (true, true),
        Nearby::Known(around) => (around.still_looking, true),
        Nearby::NotLooked => (false, false),
    };

    let told = if !offered.is_empty() || is_looking {
        None
    } else if is_looked {
        Some((
            words::printers_nothing_found(),
            words::printers_nothing_found_about(),
            in_a_card::sign(Icon::Search, Tone::Faint),
        ))
    } else {
        Some((
            words::printers_not_looked(),
            words::printers_not_looked_about(),
            in_a_card::sign(Icon::Search, Tone::Faint),
        ))
    };

    let rows = match told {
        Some((name, about, lead)) => {
            let row = CardRow {
                least: CardRow::<Message>::TWO_LINES,
                ..CardRow::of(
                    "nothing is offered",
                    vec![lead, in_a_card::words(name, about)],
                )
            };

            vec![Row::of(name, about, row.view())]
        }

        None => offered
            .into_iter()
            .map(|found| row_of_what_is_found(page, found))
            .collect(),
    };

    (rows, is_looking)
}

fn row_of_what_is_found(page: &Printers, found: &Found) -> Row {
    let address = found.address.to_string();
    let about = said::about_found(found);
    let is_added = page.awaited(&Concern::Adding(address.clone())).is_some();

    let end = if found.works_without_a_driver {
        let text = if is_added {
            words::printers_adding()
        } else {
            words::printers_add()
        };

        in_a_card::button(
            format!("add {address}"),
            text,
            (Tone::Plain, None),
            (!is_added).then(|| message(Asked::Add(Box::new(found.clone())))),
        )
        .called(words::printers_add_named(said::shortened(&found.called)))
    } else {
        in_a_card::small(words::printers_needs_a_driver(), Tone::Faint)
    };
    let parts = vec![
        in_a_card::sign(Icon::Printer, Tone::Faint),
        in_a_card::words(&found.called, &about),
        end,
    ];
    let row = CardRow {
        least: CardRow::<Message>::TWO_LINES,
        ..CardRow::of(format!("found {address}"), parts)
    };

    Row::of(&found.called, &about, row.view())
}

fn by_address(page: &Printers) -> Vec<Row> {
    let typed = &page.by_address;
    let (name, about) = (
        words::printers_by_address(),
        words::printers_by_address_about(),
    );

    let first = CardRow {
        named: Some(name.to_owned()),
        means: Some(message(Asked::UnfoldTheAddress)),
        ..CardRow::of(
            "add by address",
            vec![
                in_a_card::sign(
                    if typed.is_open {
                        Icon::Minus
                    } else {
                        Icon::Plus
                    },
                    Tone::Faint,
                ),
                in_a_card::words(name, ""),
            ],
        )
    };

    let mut rows = vec![Row::of(name, about, first.view())];

    if typed.is_open {
        let is_added = page.is_adding_by_address();
        let adds =
            (!is_added && !typed.address.trim().is_empty()).then(|| message(Asked::AddByAddress));
        let field = |key: &str, text: &str, unless_typed: &str, asked: fn(String) -> Asked| {
            Setting::Typed(Typing {
                key: key.to_owned(),
                text: text.to_owned(),
                unless_typed: unless_typed.to_owned(),
                icon: None,
                takes_the_keys: false,
                is_wide: false,
                selects: None,
                typed: Rc::new(move |text| message(asked(text))),
                entered: adds.clone(),
            })
        };

        rows.extend([
            in_a_row(
                words::printers_address(),
                words::printers_address_about(),
                field(
                    "address of a printer",
                    &typed.address,
                    "",
                    Asked::TypeAddress,
                ),
                None,
            ),
            in_a_row(
                common::name(),
                "",
                field(
                    "name of a printer by address",
                    &typed.name,
                    words::printers_name_optional(),
                    Asked::TypeNameOfTheAddress,
                ),
                None,
            ),
        ]);

        let text = if is_added {
            words::printers_adding()
        } else {
            words::printers_add()
        };
        let why = typed
            .failed
            .map_or(Element::Spread, |why| Element::prose(why, Tone::Danger));

        let foot = Element::around(
            12.0,
            8.0,
            Element::apart(12, vec![why, main_button(text, adds.clone())]),
        );

        rows.push(Row::of("", "", foot));
    }

    rows
}
