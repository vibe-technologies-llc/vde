use vde_toolkit::{Area, Element, Ground, Tone, widgets::Icon};
use vde_words::common;
use vde_work::name_of;

use super::{
    bold, going, locked, making, over,
    pane::{extract, places},
    parts::{glyph, rail},
    preview, room, small, stretched, toned,
};
use crate::{
    app::{Archive, ArchiveApp, Ended, LockedState, Message, WorkingState},
    words,
};

pub(super) fn foot(app: &ArchiveApp, archive: &Archive) -> Option<Element<Message>> {
    let mut all = Vec::new();

    if let Some(working) = &archive.working {
        all.push(bar("working", going_on(app, working)));
    } else {
        if let Some(ended) = &archive.ended {
            all.extend(ended_as(ended).map(|row| bar("ended", row)));
        }

        if let Some(compress) = &archive.making {
            all.push(bar("making", making::pane(app, compress).foot));
        } else if app.shows_what_was_opened_last() {
        } else if let Some(locked) = &archive.locked {
            all.push(bar("locked", asks(app, locked)));
        } else if all.is_empty() || !matches!(archive.ended, Some(Ended::Extracted { .. })) {
            if let Some(shown) = &archive.preview {
                all.push(bar("previewed", vec![preview::view(app, shown)]));
            }

            all.push(bar("destination", destination(app, archive)));
        }
    }

    (!all.is_empty()).then(|| Element::stacked(all))
}

fn bar(key: &str, row: Vec<Element<Message>>) -> Element<Message> {
    Element::from(Area {
        ground: Ground::Foot,
        around: (10.0, 10.0),
        least: 50.0,
        ..Area::of(format!("narrow {key}"), Element::apart(10, row))
    })
}

fn destination(app: &ArchiveApp, archive: &Archive) -> Vec<Element<Message>> {
    const PLACES: f32 = 180.0;

    vec![
        room(4.0),
        toned(words::to(), Tone::Faint),
        places(app, archive, PLACES),
        stretched("before the answer", Element::Spread),
        extract(app, archive),
    ]
}

fn going_on(app: &ArchiveApp, working: &WorkingState) -> Vec<Element<Message>> {
    let (done, whole) = working.done_and_whole();
    let title = working.into.as_deref().map_or_else(
        || working.title.clone(),
        |into| words::to_folder(name_of(into)),
    );
    let share = going::percent(working.share());

    let told = match working.pace.left(done, whole) {
        Some(left) => {
            super::joined_with_dots([Some(share), Some(words::time_left(going::time_told(left)))])
        }

        None => share,
    };
    let words = Element::stacked(vec![
        Element::row(vec![
            stretched("what goes on", Element::text(title)),
            small(told, Tone::Faint),
        ]),
        Element::gap(4.0),
        rail(&working.title, working.share()),
    ]);

    vec![
        going::spark(app, working),
        stretched("how far it is", words),
        Element::button(common::cancel(), Message::StopWork),
    ]
}

fn asks(app: &ArchiveApp, locked: &LockedState) -> Vec<Element<Message>> {
    let field = locked::password(locked);
    let field = match locked::what_is_said(app, locked) {
        None => field,
        Some((told, tone)) => Element::stacked(vec![field, Element::gap(6.0), small(told, tone)]),
    };

    vec![stretched("password", field), locked::unlock(locked)]
}

fn ended_as(ended: &Ended) -> Option<Vec<Element<Message>>> {
    let told = |icon, tone, title: String, about: String| {
        vec![
            glyph(icon, tone),
            stretched(
                "how it ended",
                Element::stacked(
                    [bold(title, Tone::Plain)]
                        .into_iter()
                        .chain((!about.is_empty()).then(|| small(about, Tone::Faint)))
                        .collect(),
                ),
            ),
        ]
    };

    Some(match ended {
        Ended::Extracted {
            results,
            into,
            binned,
            ..
        } => {
            let mut row = told(
                Icon::Check,
                Tone::Success,
                words::unpacked_to(name_of(into)),
                String::new(),
            );

            row.extend(
                binned
                    .is_some()
                    .then(|| Element::button(common::undo(), Message::UndoLast)),
            );
            row.extend(results.first().map(|first| over::shows(first)));
            row
        }

        Ended::Packed { archive, .. } => {
            let mut row = told(
                Icon::Check,
                Tone::Success,
                words::packed_title().to_owned(),
                name_of(archive),
            );

            row.push(Element::button(
                words::show_in_files(),
                Message::ShowInFiles(archive.clone()),
            ));
            row
        }

        Ended::Tested { files } => told(
            Icon::Check,
            Tone::Success,
            words::tested_title().to_owned(),
            words::tested_about(*files),
        ),

        Ended::Binned(binned) => {
            let mut row = told(
                Icon::Trash,
                Tone::Faint,
                words::status_binned().to_owned(),
                name_of(&binned.archive),
            );

            row.push(Element::button(common::undo(), Message::UndoLast));
            row
        }

        Ended::Failed(fault) => {
            let (title, about) = super::told_of(fault);

            told(Icon::Trouble, Tone::Danger, title, about)
        }
    })
}
