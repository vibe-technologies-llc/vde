mod machine;
mod processes;
mod program;
mod services;
mod sidebar;

use vde_toolkit::{
    Area, Element, Ground, Tone, Way,
    widgets::{Icon, Size},
};

use crate::{
    app::{Page, Tasks},
    parts::{View, fill, icon, small, text},
};

pub const SIDEBAR: f32 = 264.0;
const AROUND: f32 = 16.0;
const WIDEST: f32 = 1000.0;

pub fn window(app: &Tasks) -> View {
    let page = match &app.page {
        Page::Machine => scrolled("machine", machine::view(app)),
        Page::Services => scrolled("services", services::view(app)),
        Page::Processes => processes::view(app),

        Page::Task(key) => app.seen.task(key).map_or(Element::Spread, |task| {
            scrolled("program", program::view(app, task))
        }),
    };

    Element::Several(Way::Joined, vec![sidebar::view(app), fill("page", page)])
}

fn scrolled(key: &str, inner: View) -> View {
    Element::scrolled(
        key,
        Element::around(AROUND, AROUND, Element::page_as_wide_as(WIDEST, inner)),
    )
}

fn warning(key: &str, title: String, about: String, buttons: Vec<View>) -> View {
    let mut row = vec![
        icon(Icon::Warning, 18.0, Tone::Warning),
        fill(
            format!("{key}:told"),
            Element::Several(
                Way::Flush,
                vec![
                    text(title, Size::Plain, Tone::Warning, true),
                    small(about, Tone::Plain),
                ],
            ),
        ),
    ];

    row.extend(buttons);

    Area {
        ground: Ground::Warning,
        around: (14.0, 8.0),
        least: 48.0,
        ..Area::of(key, Element::row(row))
    }
    .into()
}
