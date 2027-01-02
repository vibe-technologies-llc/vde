use vde_compress::Compress;
use vde_toolkit::{Element, Tone, widgets::Icon};

use super::{
    head, in_the_middle, listing,
    pane::Pane,
    parts::{inset, title},
    toned,
};
use crate::{
    app::{Archive, ArchiveApp, Message, making::said_by},
    words,
};

pub(super) fn page(app: &ArchiveApp, archive: &Archive) -> Element<Message> {
    const BELOW: f32 = 18.0;

    if app.is_narrow() {
        let mut parts = vec![head::of_a_new_one(app, archive)];

        if let Some(compress) = &archive.making
            && archive.working.is_none()
        {
            let mut all = Vec::new();

            if !archive.tree.shown.is_empty() {
                all.push(listing::heads(app, archive));
                all.push(Element::Edge);
                all.push(listing::laid_out(app, archive));
                all.push(Element::Edge);
            }

            all.push(pane(app, compress).inside());
            parts.push(Element::scrolled(
                "a new archive in a narrow window",
                Element::stacked(all),
            ));
        } else {
            parts.push(listing::heads(app, archive));
            parts.push(Element::Edge);
            parts.push(listing::rows(app, archive));
        }

        return Element::stacked(parts).takes(Message::DropOnTheNew);
    }

    let parts = if archive.tree.shown.is_empty() {
        vec![
            head::of_a_new_one(app, archive),
            in_the_middle(vec![Element::Hollow(
                Icon::Plus,
                words::new_archive_empty().to_owned(),
                words::new_archive_empty_about().to_owned(),
            )]),
        ]
    } else {
        vec![
            head::of_a_new_one(app, archive),
            listing::heads(app, archive),
            Element::Edge,
            listing::rows(app, archive),
            Element::middle(toned(words::new_archive_more(), Tone::Faint)),
            Element::gap(BELOW),
        ]
    };

    Element::stacked(parts).takes(Message::DropOnTheNew)
}

pub(super) fn pane(app: &ArchiveApp, compress: &Compress) -> Pane {
    let says = said_by(app.tabs.focused().id);
    let [cancel, start] = compress.answers(says);

    Pane {
        key: "compress",
        body: vec![
            title(words::compress()),
            inset(compress.pane(&app.art_of(compress), says)),
        ],
        foot: vec![
            super::stretched("before the answers", Element::Spread),
            cancel,
            start,
        ],
    }
}
