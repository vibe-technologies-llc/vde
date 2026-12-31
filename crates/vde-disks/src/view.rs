mod health;
mod page;
mod sidebar;

use vde_toolkit::{
    Element, Way,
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
    let (key, content) = match app.page {
        Page::Drive => ("drive", page::view(app, disk)),
        Page::Health => ("health", health::view(app, disk)),
    };

    let scrolled = Element::scrolled(
        format!("{key}:{}", disk.id()),
        Element::around(AROUND, AROUND, Element::page_as_wide_as(WIDEST, content)),
    );

    Element::Several(
        Way::Joined,
        vec![sidebar::view(app), fill("page", scrolled)],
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
