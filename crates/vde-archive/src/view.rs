mod card;
mod dialogs;
mod facts;
mod inside;
mod making;
mod outcome;
mod preview;

use std::rc::Rc;

use vde_core::Rgb;
use vde_toolkit::{
    Drawn, Element, Mark, Text, Tone,
    widgets::{Icon, Rect, Size},
};

pub use self::dialogs::{close_while_working_dialog, new_folder_dialog, rename_dialog};
use self::{
    card::{card_view, empty_view},
    inside::inside_view,
    making::new_archive_view,
    outcome::{done_view, fault_view, tested_view, working_view},
};
use crate::app::{ArchiveApp, Message, Stage};

pub const SEARCH_KEY: &str = "archive-search";
pub const PASSWORD_KEY: &str = "archive-password";
pub const NEW_NAME_KEY: &str = "archive-new-name";
pub const NEW_PASSWORD_KEY: &str = "archive-new-password";
pub const DIALOG_FIELD_KEY: &str = "archive-dialog-field";
const CARD_PAD: f32 = 16.0;

pub fn page(app: &ArchiveApp) -> Element<Message> {
    let inner = match app.stage {
        Stage::Empty => empty_view(),
        Stage::Card => card_view(app),
        Stage::Inside => inside_view(app),
        Stage::NewArchive => new_archive_view(app),
        Stage::Working => working_view(app),
        Stage::Done => done_view(app),
        Stage::Tested => tested_view(app),
        Stage::Fault => fault_view(app),
    };

    Element::turning(app.stage_key(), app.turn_from, inner)
}

fn archive_header(app: &ArchiveApp, facts: &str, side: f32) -> Element<Message> {
    let icon = archive_badge(app, side);
    let name = Element::Text(Text {
        text: app.archive_stem(),
        size: Size::Plain,
        tone: Tone::Plain,
        is_bold: true,
    });
    let details = Element::Text(Text {
        text: facts.to_owned(),
        size: Size::Small,
        tone: Tone::Faint,
        is_bold: false,
    });

    Element::row(vec![icon, Element::close(vec![name, details])])
}

fn archive_badge(app: &ArchiveApp, side: f32) -> Element<Message> {
    let picture = if side >= 40.0 {
        app.icons.archive_large.as_ref()
    } else {
        app.icons.archive_small.as_ref()
    };

    if let Some(picture) = picture {
        return Element::Picture(picture.clone(), side);
    }

    let kind = app.kind;
    let is_locked = app.locked.is_some();

    Element::Drawn(Drawn {
        wide: Some(side),
        tall: side,
        draw: Rc::new(move |rect, sketch| {
            let corner = sketch.of(if side >= 40.0 { 6.0 } else { 5.0 });
            let body = if matches!(kind, Some(vde_packing::Kind::SevenZip)) || is_locked {
                Rgb::new(72, 134, 210)
            } else if matches!(kind, None | Some(vde_packing::Kind::Zip)) {
                Rgb::new(238, 202, 74)
            } else {
                Rgb::new(224, 158, 66)
            };
            let track = Rgb::new(255, 255, 255);

            sketch.fill(rect, body, corner);

            let zip_w = sketch.of((side * 0.11).max(3.0));
            let zip_x = rect.x + (rect.width - zip_w) * 0.5;
            let zip_h = rect.height * 0.48;

            sketch.faded(Rect::new(zip_x, rect.y, zip_w, zip_h), track, 0.78, 1.0);

            let pull_w = sketch.of((side * 0.17).max(4.0));
            let pull_h = sketch.of((side * 0.17).max(4.0));
            let pull_x = rect.x + (rect.width - pull_w) * 0.5;
            let pull_y = rect.y + zip_h - pull_h * 0.25;

            sketch.faded(
                Rect::new(pull_x, pull_y, pull_w, pull_h),
                track,
                0.92,
                sketch.of(2.0),
            );
        }),
    })
}

fn folder_mark(app: &ArchiveApp, large: bool) -> Mark {
    let picture = if large {
        app.icons.folder_large.as_ref()
    } else {
        app.icons.folder_small.as_ref()
    };

    match picture {
        Some(picture) => Mark::Picture(picture.clone(), if large { 22.0 } else { 16.0 }),
        None => Mark::Icon(Icon::Folder),
    }
}
