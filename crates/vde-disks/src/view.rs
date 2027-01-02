mod drive;
mod head;
mod health;
mod properties;
mod sidebar;
mod speed;
mod strip;
mod table;
mod writing;

use vde_toolkit::{Element, Room, page_head, widgets::Icon};

pub use self::{properties::properties, strip::Hatched};
use crate::{
    app::{Disks, Page},
    parts::{View, fill, line},
    words,
};

pub const SIDEBAR: f32 = 232.0;
pub const FOLDED: f32 = 52.0;
pub const AROUND: f32 = 16.0;
const OF_THE_TITLE: f32 = 34.0;
const BEFORE_THE_PAGE: f32 = OF_THE_TITLE + page_head::TALL;
const BESIDE_A_BAR: f32 = 8.0;
const WITHIN_THE_BAR: f32 = AROUND - BESIDE_A_BAR;
const FOLDS_BELOW: f32 = 740.0;

pub fn is_too_narrow_for_the_sidebar(width: f32) -> bool {
    width > 0.0 && width < FOLDS_BELOW
}

pub fn window(app: &Disks) -> View {
    if !app.seen.is_known {
        return Element::Spread;
    }

    if !app.seen.is_reached {
        return hollow(
            app.height - OF_THE_TITLE,
            (
                Icon::Drive,
                words::not_reached(),
                words::not_reached_about(),
            ),
            Vec::new(),
        );
    }

    let Some(disk) = app.disk() else {
        let nothing = (Icon::Drive, words::no_drives(), words::no_drives_about());

        return Element::joined(vec![
            sidebar::view(app),
            fill(
                "page",
                hollow(app.height - OF_THE_TITLE, nothing, Vec::new()),
            ),
        ]);
    };
    let writes = app
        .underway_on(disk)
        .find(|underway| underway.is_an_image_written);

    let (place, key, page) = match (app.page, writes) {
        (Page::Drive, Some(underway)) => (0, "writing", writing::page(app, disk, underway)),
        (Page::Drive, None) => (0, "drive", drive::page(app, disk)),
        (Page::Health, _) => (1, "health", health::page(app, disk)),
        (Page::Speed, _) => (2, "speed", speed::page(app, disk)),
    };
    let at = app
        .listed()
        .position(|one| one.id() == disk.id())
        .unwrap_or_default();

    let shown = Element::tab_of("parts of a disk", (place, key), page);

    Element::joined(vec![
        sidebar::view(app),
        fill("page", Element::entry_of("disks", (at, disk.id()), shown)),
    ])
}

struct Laid {
    above: Vec<View>,
    heads: View,
    below: Vec<View>,
}

fn laid(app: &Disks, (key, disk): (&str, &str), head: View, laid: Laid, least: f32) -> View {
    let Laid {
        above,
        heads,
        below,
    } = laid;

    if app.height < app.as_wide_as_its_text(least) {
        let all = above
            .into_iter()
            .chain([heads, line()])
            .chain(below)
            .collect();

        return Element::stacked(vec![head, scrolled(key, disk, all)]);
    }

    Element::stacked(vec![
        head,
        Element::around(BESIDE_A_BAR, 0.0, Element::stacked(above)),
        Element::around(BESIDE_A_BAR, 0.0, heads),
        line(),
        scrolled(key, disk, below),
    ])
}

fn scrolled(key: &str, disk: &str, all: Vec<View>) -> View {
    Element::scrolled(
        format!("{key}:{disk}"),
        Element::with_room(
            Room {
                before: BESIDE_A_BAR,
                after: BESIDE_A_BAR,
                above: 0.0,
                below: AROUND,
            },
            Element::stacked(all),
        ),
    )
}

fn inset(inner: View) -> View {
    spaced((0.0, 0.0), inner)
}

fn spaced((above, below): (f32, f32), inner: View) -> View {
    Element::with_room(
        Room {
            before: WITHIN_THE_BAR,
            after: WITHIN_THE_BAR,
            above,
            below,
        },
        inner,
    )
}

fn hollow(tall: f32, (sign, title, about): (Icon, &str, &str), presses: Vec<View>) -> View {
    const MIDDLE: f32 = 44.0;
    const MIDDLE_WITH_PRESSES: f32 = 66.0;

    let middle = if presses.is_empty() {
        MIDDLE
    } else {
        MIDDLE_WITH_PRESSES
    };
    let mut all = vec![
        Element::gap((tall / 2.0 - middle).max(0.0)),
        Element::Hollow(sign, title.to_owned(), about.to_owned()),
    ];

    if !presses.is_empty() {
        all.push(Element::middle(Element::row(presses)));
    }

    Element::scrolled("nothing", Element::stacked(all))
}
