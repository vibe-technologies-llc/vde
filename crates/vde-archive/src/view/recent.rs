use jiff::ZonedDateTime;
use vde_toolkit::{Element, Mark, Quick, Row, Tone, widgets::Icon};
use vde_work::name_of;

use super::{day_at, pane::Pane, parts::title};
use crate::{
    app::{ArchiveApp, Message, folder_of},
    words,
    worker::Recent,
};

pub(super) fn pane(app: &ArchiveApp) -> Pane {
    Pane {
        key: "recent",
        body: rows(app),
        foot: Vec::new(),
    }
}

pub(super) fn rows(app: &ArchiveApp) -> Vec<Element<Message>> {
    if app.recent.is_empty() {
        return Vec::new();
    }

    let now = ZonedDateTime::now();

    [title(words::recent())]
        .into_iter()
        .chain(app.recent.iter().map(|recent| row_of(app, recent, &now)))
        .collect()
}

fn row_of(app: &ArchiveApp, recent: &Recent, now: &ZonedDateTime) -> Element<Message> {
    const SIDE: u32 = 24;

    let picture = recent
        .kind
        .as_ref()
        .and_then(|kind| app.icon_at(kind, SIDE));
    let folder = name_of(&folder_of(&recent.path));
    let about = match recent.opened {
        Some(opened) => words::recent_about(day_at(opened, now, &app.dates), folder),
        None => folder,
    };

    Element::from(Quick::Row(Row {
        lead: Some(picture.map_or(Mark::Icon(Icon::File), |picture| {
            Mark::Picture(picture, SIDE as f32)
        })),
        about,
        about_tone: Tone::Faint,
        means: Some(Message::Open(recent.path.clone())),
        ..Row::of(Icon::File, name_of(&recent.path))
    }))
}
