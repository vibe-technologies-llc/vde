mod dialogs;
mod going;
mod head;
mod listing;
mod locked;
mod making;
mod menus;
mod narrow;
mod nothing;
mod over;
mod pane;
mod parts;
mod photos;
mod preview;
mod recent;

use jiff::{Timestamp, ZonedDateTime};
use vde_dates::Dates;
use vde_toolkit::{
    Area, Element, Ground, Text, Tone, Wide,
    widgets::{Icon, Size},
};
use vde_words::common;

pub use self::{dialogs::dialog, menus::of_a_new_tab as menu_of_a_new_tab};
use crate::{
    app::{ArchiveApp, FaultKind, Message},
    words,
};

pub const SEARCH_KEY: &str = "archive-search";
pub const PASSWORD_KEY: &str = "archive-password";
pub const DIALOG_FIELD_KEY: &str = "archive-dialog-field";
pub const SIDE_OF_AN_ICON: u32 = 20;

pub fn page(app: &ArchiveApp) -> Element<Message> {
    let tab = (
        app.tabs.focused_place(),
        format!("{:?}", app.tabs.focused().id),
    );

    Element::tab_of("tabs of the window", tab, page_of_the_tab(app))
}

fn page_of_the_tab(app: &ArchiveApp) -> Element<Message> {
    let archive = app.shown();

    if app.is_still_to_open() {
        return Element::Spread;
    }

    let page = if archive.making.is_some() {
        making::page(app, archive)
    } else if archive.is_empty() {
        nothing::page(app)
    } else if archive.hides_its_names() {
        locked::page(app, archive)
    } else if archive.fault.is_some() && archive.tree.nodes.is_empty() {
        nothing::could_be_read(archive)
    } else {
        listing::view(app, archive)
    };

    if app.is_narrow() {
        let parts = [page].into_iter().chain(narrow::foot(app, archive));

        return Element::stacked(parts.collect());
    }

    let has_nothing_to_tell = app.has_nothing_recent && archive.ended.is_none();

    if has_nothing_to_tell && app.shows_what_was_opened_last() {
        return page;
    }

    Element::joined(vec![
        Element::from(Area {
            is_from_the_top: true,
            ..Area::of("archive page", page)
        }),
        pane::view(app, archive),
    ])
}

pub fn when(second: i64, now: &ZonedDateTime, dates: &Dates) -> String {
    let Ok(then) = Timestamp::from_second(second) else {
        return String::new();
    };
    let then = then.to_zoned_datetime(now.time_zone().clone());
    let (day, time) = (then.date(), dates.time(then.time()));

    if day == now.date() {
        words::today_at(time)
    } else if Some(day) == now.date().yesterday().ok() {
        words::yesterday_at(time)
    } else {
        words::date_at(dates.date_in_short(day), time)
    }
}

pub fn told_of(fault: &FaultKind) -> (String, String) {
    let (title, about) = match fault {
        FaultKind::Damaged => (words::damaged_title(), words::damaged_about()),
        FaultKind::UnsafeNames => (words::unsafe_title(), words::unsafe_about()),
        FaultKind::Rar => (words::rar_title(), words::rar_about()),
        FaultKind::NotAnArchive => (words::not_archive_title(), words::not_archive_about()),

        FaultKind::UnknownMethod => (words::unknown_method_title(), words::unknown_method_about()),

        FaultKind::NoRoom { needed, free } => {
            let about = words::no_room_about(vde_words::sized(*free), vde_words::sized(*needed));

            return (words::no_room_title().to_owned(), about);
        }

        FaultKind::Other(failure) => {
            let about = vde_words::as_a_sentence(failure.to_string());

            return (words::failed_title().to_owned(), about);
        }
    };

    (title.to_owned(), about.to_owned())
}

fn day_of(second: i64, dates: &Dates) -> String {
    Timestamp::from_second(second)
        .map(|then| day_at(then, &ZonedDateTime::now(), dates))
        .unwrap_or_default()
}

fn day_at(then: Timestamp, now: &ZonedDateTime, dates: &Dates) -> String {
    let day = then.to_zoned_datetime(now.time_zone().clone()).date();

    if day == now.date() {
        common::today().to_owned()
    } else if Some(day) == now.date().yesterday().ok() {
        common::yesterday().to_owned()
    } else {
        dates.date_in_short(day)
    }
}

fn joined_with_dots<const MANY: usize>(all: [Option<String>; MANY]) -> String {
    let told: Vec<String> = all.into_iter().flatten().collect();

    told.join(" · ")
}

fn held(key: &str, wide: Wide, inner: Element<Message>) -> Element<Message> {
    Element::from(Area {
        ground: Ground::Clear,
        wide,
        least: 0.0,
        around: (0.0, 0.0),
        ..Area::of(format!("archive {key}"), inner)
    })
}

fn fixed(key: &str, wide: f32, inner: Element<Message>) -> Element<Message> {
    held(key, Wide::Fixed(wide), inner)
}

fn stretched(key: &str, inner: Element<Message>) -> Element<Message> {
    held(key, Wide::Stretched, inner)
}

fn in_the_middle(parts: Vec<Element<Message>>) -> Element<Message> {
    const ABOVE_THE_MIDDLE: f32 = 40.0;

    let parts = [Element::Spread]
        .into_iter()
        .chain(parts)
        .chain([Element::gap(ABOVE_THE_MIDDLE), Element::Spread])
        .collect();

    Element::scrolled("in the middle of the page", Element::stacked(parts))
}

fn room(wide: f32) -> Element<Message> {
    Element::blank(wide, 1.0)
}

fn small(text: impl Into<String>, tone: Tone) -> Element<Message> {
    Element::Text(Text {
        text: text.into(),
        size: Size::Small,
        tone,
        is_bold: false,
    })
}

fn bold(text: impl Into<String>, tone: Tone) -> Element<Message> {
    Element::Text(Text {
        text: text.into(),
        size: Size::Plain,
        tone,
        is_bold: true,
    })
}

fn picture_of(app: &ArchiveApp, name: &str, side: u32) -> Element<Message> {
    match app.icon_at(name, side) {
        Some(picture) => Element::Picture(picture, side as f32),
        None => Element::Alone(Icon::File, side as f32),
    }
}

fn toned(text: impl Into<String>, tone: Tone) -> Element<Message> {
    Element::toned(text, tone)
}

fn wrapped(text: impl Into<String>, tone: Tone) -> Element<Message> {
    Element::Prose(Text {
        text: text.into(),
        size: Size::Small,
        tone,
        is_bold: false,
    })
}
