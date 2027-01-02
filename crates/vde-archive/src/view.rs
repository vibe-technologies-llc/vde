mod dialogs;
mod foot;
mod listing;
mod locked;
mod menus;
mod nothing;
mod preview;
mod tools;

use std::path::PathBuf;

use jiff::{Timestamp, ZonedDateTime};
use vde_dates::Dates;
use vde_toolkit::{
    Area, Crumb, Element, Ground, Sign, Text, Tone, Typing, Wide,
    widgets::{Icon, Size},
};
use vde_work::name_of;

pub use self::dialogs::dialog;
use crate::{
    app::{Archive, ArchiveApp, FaultKind, Message},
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
        Element::Spread
    } else if archive.is_empty() {
        nothing::view(app, archive)
    } else if archive.hides_its_names() {
        locked::whole_page(app, archive)
    } else if archive.fault.is_some() && archive.tree.nodes.is_empty() {
        nothing::could_be_read(app, archive)
    } else {
        listing::view(app, archive)
    }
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

fn nav(app: &ArchiveApp, archive: &Archive) -> Element<Message> {
    const SIDE: u32 = 16;
    const AROUND: (f32, f32) = (10.0, 8.0);
    const BETWEEN: f32 = 4.0;
    const AROUND_THE_PATH: f32 = 12.0;
    const SEARCH: f32 = 210.0;

    let step = |icon, means: Message, can_go: bool, told: &str| {
        Element::icon(icon, can_go.then_some(means)).told(told)
    };
    let root = Crumb {
        picture: app.icon_of_the(archive, SIDE),
        text: archive.title(),
        means: Message::Go(PathBuf::new()),
        menu: None,
    };
    let folders = archive
        .folder
        .ancestors()
        .filter(|folder| !folder.as_os_str().is_empty());

    let mut crumbs: Vec<Crumb<Message>> = folders
        .map(|folder| Crumb {
            picture: None,
            text: name_of(folder),
            means: Message::Go(folder.to_path_buf()),
            menu: None,
        })
        .chain([root])
        .collect();

    crumbs.reverse();

    let search = Element::Typing(Typing {
        key: SEARCH_KEY.to_owned(),
        text: archive.search.clone(),
        unless_typed: words::search_placeholder().to_owned(),
        icon: Some(Icon::Search),
        takes_the_keys: false,
        is_wide: true,
        selects: None,
        typed: std::rc::Rc::new(Message::SearchTyped),
        entered: (!archive.tree.shown.is_empty())
            .then_some(Message::Picked(vde_toolkit::Pick::Open(0))),
    });
    let row = vec![
        step(
            Icon::Back,
            Message::GoBack,
            !archive.before.is_empty(),
            words::go_back(),
        ),
        room(BETWEEN),
        step(
            Icon::Arrow,
            Message::GoForward,
            !archive.after.is_empty(),
            words::go_forward(),
        ),
        room(BETWEEN),
        step(
            Icon::Above,
            Message::GoUp,
            !archive.folder.as_os_str().is_empty(),
            words::go_up(),
        ),
        room(AROUND_THE_PATH),
        Element::Crumbs(crumbs, None),
        room(AROUND_THE_PATH),
        fixed("search", SEARCH, search),
    ];

    Element::around(AROUND.0, AROUND.1, Element::joined(row))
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

fn snug(key: &str, inner: Element<Message>) -> Element<Message> {
    held(key, Wide::Snug, inner)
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

fn sign(icon: Icon, tone: Tone) -> Element<Message> {
    Element::Sign(Sign {
        tone,
        ..Sign::of(icon)
    })
}

fn picture_of(app: &ArchiveApp, name: &str, side: u32) -> Element<Message> {
    match app.icon_at(name, side) {
        Some(picture) => Element::Picture(picture, side as f32),
        None => sign(Icon::File, Tone::Faint),
    }
}
