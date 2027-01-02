use vde_toolkit::{Button, Element, widgets::Icon};

use super::{in_the_middle, recent, room, told_of};
use crate::{
    app::{Archive, ArchiveApp, FaultKind, Message},
    words,
};

pub(super) fn page(app: &ArchiveApp) -> Element<Message> {
    let buttons = Element::joined(vec![
        Element::button(words::new_archive(), Message::StartNewArchive),
        room(8.0),
        Element::main_button(words::open_archive(), Message::OpenArchiveChooser),
    ]);
    let mut parts = vec![
        Element::Hollow(
            Icon::FolderOpen,
            words::nothing_open_title().to_owned(),
            words::nothing_open_about().to_owned(),
        ),
        Element::middle(buttons),
    ];

    if app.is_narrow() {
        parts.push(Element::gap(24.0));
        parts.push(Element::around(
            12.0,
            0.0,
            Element::stacked(recent::rows(app)),
        ));
    }

    in_the_middle(parts)
        .takes(Message::DropOnNothing)
        .called(words::nothing_open_title())
}

pub(super) fn could_be_read(archive: &Archive) -> Element<Message> {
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

    in_the_middle(vec![
        Element::Hollow(Icon::Warning, title, about),
        Element::middle(Element::row(bin.into_iter().collect())),
    ])
}
