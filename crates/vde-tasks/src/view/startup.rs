use std::rc::Rc;

use vde_toolkit::{
    Area, Element, Menus, Setting, Tone,
    page_head::PageHead,
    widgets::{Icon, Size},
};
use vde_words::common;

use super::{AROUND, has_room, nothing_found, paged, parted_from, runs_a_new_task};
use crate::{
    app::{Message, Tasks},
    parts::{View, at_the_end, entry, fill, fixed, pictured, small, text},
    startup::Starter,
    words,
};

const SWITCH: f32 = 48.0;
const LAST: f32 = 96.0;
const ROOM_FOR_THE_COMMAND: f32 = 480.0;

pub fn view(app: &Tasks) -> View {
    let head = PageHead::of(words::startup_apps(), vec![runs_a_new_task(app)]);
    let Some(all) = &app.startup.all else {
        return paged(app, head, Vec::new());
    };

    if all.is_empty() {
        let nothing = Element::Hollow(
            Icon::Power,
            words::no_startup_apps().to_owned(),
            words::no_startup_apps_about().to_owned(),
        );

        return paged(
            app,
            head,
            vec![Element::scrolled(
                "no-startup",
                Element::in_the_middle_of_the_page([nothing]),
            )],
        );
    }

    let sought = app.sought.trim().to_lowercase();
    let rows: Vec<View> = all
        .iter()
        .filter(|starter| {
            starter.name.to_lowercase().contains(&sought)
                || starter.command.to_lowercase().contains(&sought)
        })
        .map(|starter| row(app, starter))
        .collect();

    let mut below = parted_from(heads(app));

    below.push(if rows.is_empty() {
        nothing_found()
    } else {
        Element::scrolled("startup", Element::around(8.0, 4.0, Element::stacked(rows)))
    });
    paged(app, head, below)
}

fn parts(app: &Tasks, key: &str, name: View, command: View, end: View) -> View {
    let mut row = vec![fill(format!("starter-name:{key}"), name)];

    if has_room(app, ROOM_FOR_THE_COMMAND) {
        row.push(fill(format!("starter-command:{key}"), command));
    }

    row.push(fixed(
        format!("starter-end:{key}"),
        app.grown_by_the_text(LAST),
        at_the_end(vec![end]),
    ));
    Element::row(row)
}

fn heads(app: &Tasks) -> View {
    const TALL: f32 = 34.0;

    let head = |name: &str| small(name, Tone::Faint);

    Area {
        around: (AROUND + 3.0, 0.0),
        least: TALL,
        ..Area::of(
            "startup-heads",
            parts(
                app,
                "",
                head(common::name()),
                head(words::command()),
                head(words::start_with_the_session()),
            ),
        )
    }
    .into()
}

fn row(app: &Tasks, starter: &Starter) -> View {
    let Starter {
        id,
        name,
        command,
        is_on,
        picture,
    } = starter;

    let turned = Message::StartsAtLogin(id.clone(), !is_on);
    let tone = if *is_on { Tone::Plain } else { Tone::Faint };

    let named = Element::row(vec![
        pictured(picture.clone(), Icon::Window, 20.0),
        fill(
            format!("starter-told:{id}"),
            text(name, Size::Plain, tone, false),
        ),
    ]);
    let switch = fixed(
        format!("starter-switch:{id}"),
        SWITCH,
        Element::as_tall_as(
            28.0,
            Element::Setting {
                name: String::new(),
                about: String::new(),
                control: Setting::Switch {
                    is_on: *is_on,
                    turned: turned.clone(),
                },
                before: None,
            },
        ),
    );
    let (sign, copied) = (
        if *is_on { Icon::Check } else { Icon::Blank },
        command.clone(),
    );

    let menu: Menus<Message> = Rc::new(move || {
        vec![vec![
            entry(sign, words::start_with_the_session(), turned.clone()),
            entry(
                Icon::Copy,
                words::copy_the_command(),
                Message::Copies(copied.clone()),
            ),
        ]]
    });

    Area {
        around: (AROUND - 5.0, 2.0),
        least: 32.0,
        menu: Some(menu),
        ..Area::of(
            format!("starter:{id}"),
            parts(
                app,
                id,
                named,
                text(command, Size::Fixed, Tone::Faint, false),
                switch,
            ),
        )
    }
    .into()
}
