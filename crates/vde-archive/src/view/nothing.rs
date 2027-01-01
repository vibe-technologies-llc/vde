use jiff::{Timestamp, ZonedDateTime};
use vde_dates::Dates;
use vde_toolkit::{Button, Element, Mark, Quick, Row, Tone, widgets::Icon};
use vde_words::common;
use vde_work::name_of;

use super::{fixed, foot, nav, room, told_of};
use crate::{
    app::{Archive, ArchiveApp, FaultKind, Message, folder_of},
    words,
    worker::Recent,
};

pub(super) fn view(app: &ArchiveApp, archive: &Archive) -> Element<Message> {
    const LIST: f32 = 380.0;

    let buttons = Element::joined(vec![
        Element::button(words::new_archive(), Message::StartNewArchiveChooser),
        room(8.0),
        Element::Button(Button {
            text: words::open_archive().to_owned(),
            icon: Some(Icon::FolderOpen),
            is_main: true,
            means: Some(Message::OpenArchiveChooser),
        }),
    ]);
    let mut parts = vec![
        Element::Spread,
        Element::Hollow(
            Icon::FolderOpen,
            words::nothing_open_title().to_owned(),
            words::nothing_open_about().to_owned(),
        ),
        Element::middle(buttons),
    ];

    if !app.recent.is_empty() {
        let now = ZonedDateTime::now();
        let heading = Element::around(8.0, 2.0, Element::label(words::recent()));
        let rows = app
            .recent
            .iter()
            .map(|recent| row_of(app, recent, &now))
            .collect();

        parts.extend([
            Element::gap(30.0),
            Element::middle(fixed(
                "recent",
                LIST,
                Element::stacked(vec![heading, Element::close(rows)]),
            )),
        ]);
    }

    parts.push(Element::Spread);

    let page = Element::scrolled("archive-nothing", Element::stacked(parts))
        .takes(Message::DropOnNothing)
        .called(words::nothing_open_title());

    Element::stacked(
        [page]
            .into_iter()
            .chain(foot::of_work(app, archive))
            .collect(),
    )
}

pub(super) fn could_be_read(app: &ArchiveApp, archive: &Archive) -> Element<Message> {
    let Some(fault) = &archive.fault else {
        return Element::Spread;
    };
    let (title, about) = told_of(fault);
    let can_go = matches!(fault, FaultKind::Damaged | FaultKind::UnsafeNames);

    let bin = can_go.then(|| {
        Element::Button(Button {
            text: words::move_to_bin().to_owned(),
            icon: Some(Icon::Trash),
            is_main: false,
            means: Some(Message::MoveArchiveToBin),
        })
    });

    Element::stacked(vec![
        nav(app, archive),
        Element::Edge,
        Element::Spread,
        Element::Hollow(Icon::Trouble, title, about),
        Element::middle(Element::row(bin.into_iter().collect())),
        Element::gap(40.0),
        Element::Spread,
        foot::view(app, archive),
    ])
}

fn row_of(app: &ArchiveApp, recent: &Recent, now: &ZonedDateTime) -> Element<Message> {
    const SIDE: u32 = 24;

    let picture = recent
        .kind
        .as_ref()
        .and_then(|kind| app.icon_at(kind, SIDE));
    let folder = name_of(&folder_of(&recent.path));
    let about = match recent.opened {
        Some(opened) => words::recent_about(day_of(opened, now, &app.dates), folder),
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

fn day_of(then: Timestamp, now: &ZonedDateTime, dates: &Dates) -> String {
    let day = then.to_zoned_datetime(now.time_zone().clone()).date();

    if day == now.date() {
        common::today().to_owned()
    } else if Some(day) == now.date().yesterday().ok() {
        common::yesterday().to_owned()
    } else {
        dates.date_in_short(day)
    }
}
