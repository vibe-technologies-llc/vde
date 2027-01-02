use std::rc::Rc;

use vde_config::{MAX_MACROS, Macro, Page};
use vde_toolkit::{
    Area, Button, Element, Ground, Tone, Wide,
    in_a_card::{self, CardRow},
    widgets::{Entry, Icon},
};

use super::{Asked, Id, MacrosPage, message, said};
use crate::{
    Message, SettingsApp, large,
    sheet::{Row, Sheet},
    words,
};

const EMPTY_HEIGHT: f32 = 150.0;
const CHIP_AROUND: (f32, f32) = (10.0, 4.0);
const CHIP_LEAST: f32 = 24.0;

pub fn head(page: &MacrosPage, app: &SettingsApp) -> Element<Message> {
    let can_add = app.settings.macros.len() < MAX_MACROS;
    let title = large(Page::Macros.name()).spoken(Page::Macros.name());
    let sub = Element::prose(Page::Macros.about(), Tone::Faint);
    let new_button = Element::Button(Button {
        text: words::macros_new().to_owned(),
        icon: Some(Icon::Plus),
        is_main: true,
        means: can_add.then(|| message(Asked::NewMacro)),
    });

    let left = Element::stacked(vec![title, Element::gap(2.0), sub]);
    let mut parts = vec![left];

    if !app.settings.macros.is_empty() || page.deleted.is_some() {
        parts.push(new_button);
    }

    Element::apart(10, parts)
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    let macros = &app.settings.macros;
    let page = &app.macros;

    if macros.is_empty() {
        let new_button = Element::Button(Button {
            text: words::macros_new().to_owned(),
            icon: Some(Icon::Plus),
            is_main: true,
            means: Some(message(Asked::NewMacro)),
        });

        sheet.free(
            "",
            in_a_card::hollow(
                "no macros yet",
                (Ground::Clear, EMPTY_HEIGHT),
                in_a_card::sign_of(32.0, Icon::Command, Tone::Faint),
                (words::macros_none(), words::macros_none_about()),
            ),
        );
        sheet.free("", Element::middle(new_button));
    } else {
        let rows: Vec<Row> = page
            .ids
            .iter()
            .zip(macros)
            .map(|(&id, entry)| macro_row(id, entry, app))
            .collect();

        sheet.card("", None, rows);

        if macros.len() >= MAX_MACROS {
            sheet.free(
                "",
                Element::prose(words::macros_limit_reached(MAX_MACROS), Tone::Warning),
            );
        }
    }

    safety_section(sheet, app);
}

fn macro_row(id: Id, entry: &Macro, app: &SettingsApp) -> Row {
    let name = said::macro_name(entry);
    let summary = said::macro_row_summary(entry, app);
    let is_incomplete = entry.trigger.is_none() || entry.steps.is_empty();
    let icon = said::trigger_icon(entry.trigger);
    let icon_tone = if is_incomplete {
        Tone::Warning
    } else if entry.is_on {
        Tone::Accent
    } else {
        Tone::Faint
    };

    let edit_entry = Entry {
        means: message(Asked::Open(id)),
        icon: Icon::Pencil,
        text: words::macros_edit().to_owned(),
        about: String::new(),
        chords: Vec::new(),
        marked: None,
    };
    let remove_entry = Entry {
        means: message(Asked::AskRemove(id)),
        icon: Icon::Trash,
        text: words::macros_remove().to_owned(),
        about: String::new(),
        chords: Vec::new(),
        marked: None,
    };

    let switch = Element::switch("", entry.is_on, message(Asked::Toggle(id)))
        .called(words::macros_use(&name));

    let row = CardRow {
        least: CardRow::<Message>::TWO_LINES,
        named: Some(format!("{name}, {summary}")),
        means: Some(message(Asked::Open(id))),
        menu: Some(Rc::new(move || {
            vec![vec![edit_entry.clone()], vec![remove_entry.clone()]]
        })),
        ..CardRow::of(
            id.key(),
            vec![
                in_a_card::sign(icon, icon_tone),
                in_a_card::words(&name, &summary),
                switch,
                in_a_card::small_sign(Icon::Right, Tone::Faint),
            ],
        )
    };

    Row::of(&name, &summary, row.view())
}

fn safety_section(sheet: &mut Sheet, app: &SettingsApp) {
    let stop_label = said::stop_macros_chords_label(&app.settings)
        .unwrap_or_else(|| words::macros_stop_all_not_set().to_owned());

    let chip = Element::from(Area {
        ground: Ground::Button,
        wide: Wide::Snug,
        around: CHIP_AROUND,
        least: CHIP_LEAST,
        ..Area::of(
            "macros stop chord chip",
            in_a_card::small(&stop_label, Tone::Plain),
        )
    });

    let stop_row = {
        let title = words::macros_stop_all();
        let about = words::macros_stop_all_about();

        let row = CardRow {
            least: CardRow::<Message>::TWO_LINES,
            named: Some(format!("{title}, {stop_label}")),
            means: Some(message(Asked::OpenStopShortcut)),
            ..CardRow::of(
                "macros stop all",
                vec![
                    in_a_card::words(title, about),
                    chip,
                    in_a_card::small_sign(Icon::Right, Tone::Faint),
                ],
            )
        };

        Row::of(title, about, row.view())
    };

    let password_row = {
        let title = words::macros_password_protection();
        let about = words::macros_password_protection_about();
        let status = Element::apart(
            5,
            vec![
                in_a_card::small_sign(Icon::Shield, Tone::Success),
                in_a_card::small(words::macros_always_on(), Tone::Success),
            ],
        );

        let row = CardRow {
            least: CardRow::<Message>::TWO_LINES,
            named: Some(format!("{title}, {}", words::macros_always_on())),
            ..CardRow::of(
                "macros password protection",
                vec![in_a_card::words(title, about), status],
            )
        };

        Row::of(title, about, row.view())
    };

    sheet.card(words::macros_safety(), None, vec![stop_row, password_row]);
}
