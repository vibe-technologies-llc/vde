mod health;
mod page;
mod sidebar;

use vde_toolkit::{
    Element, Room, Way,
    widgets::{Icon, Size},
};

pub use self::page::{shown_pieces, start_of};
use crate::{
    app::{Disks, Page},
    parts::{View, fill},
    words,
};

pub const SIDEBAR: f32 = 256.0;
pub const FOLDED: f32 = 56.0;
pub const AROUND: f32 = 16.0;
pub const WIDEST: f32 = 1000.0;
const FOLDS_BELOW: f32 = 740.0;

pub fn is_folded(width: f32) -> bool {
    width > 0.0 && width < FOLDS_BELOW
}

pub fn window(app: &Disks) -> View {
    if !app.seen.is_known {
        return Element::Spread;
    }

    if !app.seen.is_reached {
        return hollow(app, words::not_reached(), words::not_reached_about());
    }

    let Some(disk) = app.disk() else {
        return hollow(app, words::no_drives(), words::no_drives_about());
    };
    let (place, key, content) = match app.page {
        Page::Drive => (0, "drive", page::view(app, disk)),
        Page::Health => (1, "health", health::view(app, disk)),
    };
    let at = app
        .seen
        .disks
        .iter()
        .filter(|one| !one.is_plugged_in)
        .chain(app.seen.disks.iter().filter(|one| one.is_plugged_in))
        .position(|one| one.id() == disk.id())
        .unwrap_or_default();

    let scrolled = Element::scrolled(
        format!("{key}:{}", disk.id()),
        Element::Around(
            Room {
                above: 0.0,
                below: AROUND,
                before: AROUND,
                after: AROUND,
            },
            Box::new(Element::page_as_wide_as(WIDEST, content)),
        ),
    );
    let shown = Element::stacked(vec![
        Element::around(
            AROUND,
            AROUND,
            Element::page_as_wide_as(WIDEST, page::head(app, disk)),
        ),
        Element::tab_of("parts of a disk", (place, key), scrolled),
    ]);

    Element::Several(
        Way::Joined,
        vec![
            sidebar::view(app),
            fill("page", Element::entry_of("disks", (at, disk.id()), shown)),
        ],
    )
}

fn hollow(app: &Disks, title: &str, about: &str) -> View {
    const FROM_THE_TOP: f32 = 0.3;

    Element::stacked(vec![
        Element::gap(app.height * FROM_THE_TOP),
        Element::Hollow(Icon::Drive, title.to_owned(), about.to_owned()),
    ])
}

pub fn title(name: &str) -> View {
    crate::parts::text(name, Size::Large, vde_toolkit::Tone::Plain, true)
}
