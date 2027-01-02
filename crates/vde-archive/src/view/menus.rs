use vde_core::Chord;
use vde_toolkit::{
    OwnAsked, Pick,
    widgets::{Entry, Icon},
};
use vde_words::common;
use vde_work::name_of;

use crate::{
    app::{Archive, ArchiveApp, Message, Where, commands},
    words,
};

pub type Menu = Vec<Vec<Entry<Message>>>;

pub fn of_a_new_tab(app: &ArchiveApp) -> Menu {
    const SIGN: Icon = Icon::File;

    let recent: Vec<Entry<Message>> = app
        .recent
        .iter()
        .map(|recent| {
            entry(
                SIGN,
                &name_of(&recent.path),
                Message::Open(recent.path.clone()),
            )
        })
        .collect();

    with_something_in_each([
        vec![
            on(
                commands::OPEN_ARCHIVE,
                entry(
                    Icon::FolderOpen,
                    words::menu_open_archive(),
                    Message::OpenArchiveChooser,
                ),
            ),
            on(
                commands::NEW_ARCHIVE,
                entry(Icon::Plus, words::new_archive(), Message::StartNewArchive),
            ),
        ],
        recent,
    ])
}

pub(super) fn of_what_is_chosen(archive: &Archive) -> Menu {
    if archive.making.is_some() {
        return vec![vec![on(
            commands::DELETE,
            entry(Icon::Minus, words::remove(), Message::RemoveFromTheNew),
        )]];
    }

    let first = archive.chosen.items().next().unwrap_or_default();
    let can_be_changed = archive.why_it_cannot_be_changed().is_none();
    let is_one = archive.only_chosen().is_some();
    let about = on(
        commands::PROPERTIES,
        entry(Icon::Info, words::menu_properties(), Message::TellAbout),
    );
    let open = on(
        commands::OPEN,
        entry(
            Icon::Open,
            common::open(),
            Message::Picked(Pick::Open(first)),
        ),
    );

    if archive.locked.is_some() {
        return vec![vec![open], vec![about]];
    }

    let preview = archive.only_chosen_file().map(|_| {
        on(
            commands::PREVIEW,
            entry(Icon::Eye, words::menu_preview(), Message::ShowPreview),
        )
    });
    let extract = archive.why_nothing_comes_out().is_none().then(|| {
        [
            entry(
                Icon::Upload,
                words::menu_unpack_here(),
                Message::Extract(Where::Here, false),
            ),
            on(
                commands::extract_to(),
                entry(
                    Icon::FolderOpen,
                    words::menu_unpack_to(),
                    Message::Extract(Where::Choose, false),
                ),
            ),
        ]
    });
    let copy = on(
        commands::COPY,
        entry(Icon::Copy, common::copy(), Message::Copy),
    );
    let check = entry(Icon::Shield, words::menu_test(), Message::TestArchive);
    let rename = on(
        commands::RENAME,
        entry(Icon::Pencil, common::rename(), Message::StartRename),
    );
    let delete = on(
        commands::DELETE,
        entry(Icon::Trash, words::menu_delete(), Message::Delete),
    );

    with_something_in_each([
        [open]
            .into_iter()
            .chain(preview)
            .chain(extract.into_iter().flatten())
            .chain([copy])
            .collect(),
        vec![check, about],
        [rename]
            .into_iter()
            .filter(|_| is_one)
            .chain([delete])
            .filter(|_| can_be_changed)
            .collect(),
    ])
}

pub(super) fn of_the_folder(archive: &Archive) -> Menu {
    if archive.making.is_some() {
        return vec![vec![
            entry(Icon::Plus, words::menu_add_files(), Message::AddToTheNew),
            on(
                commands::PASTE,
                entry(Icon::Paste, common::paste(), Message::Paste),
            ),
        ]];
    }

    let can_be_changed = archive.why_it_cannot_be_changed().is_none();
    let added = [
        entry(Icon::Plus, words::menu_add_files(), Message::AddFiles),
        entry(
            Icon::Folder,
            words::menu_new_folder(),
            Message::StartNewFolder,
        ),
        on(
            commands::PASTE,
            entry(Icon::Paste, common::paste(), Message::Paste),
        ),
    ];

    with_something_in_each([
        added.into_iter().filter(|_| can_be_changed).collect(),
        vec![entry(
            Icon::Info,
            words::menu_properties(),
            Message::TellAboutTheArchive,
        )],
    ])
}

pub(super) fn of_more(archive: &Archive) -> Menu {
    let can_be_changed = archive.why_it_cannot_be_changed().is_none();
    let shows = archive.path.clone().map(|path| {
        entry(
            Icon::FolderOpen,
            words::menu_show_in_folder(),
            Message::ShowInFiles(path),
        )
    });
    let changes = [
        entry(
            Icon::Folder,
            words::menu_new_folder(),
            Message::StartNewFolder,
        ),
        on(
            commands::PASTE,
            entry(Icon::Paste, common::paste(), Message::Paste),
        ),
    ];
    let opens = vec![
        on(
            commands::OPEN_ARCHIVE,
            entry(
                Icon::FolderOpen,
                words::menu_open_archive(),
                Message::OpenArchiveChooser,
            ),
        ),
        on(
            commands::NEW_ARCHIVE,
            entry(Icon::Plus, words::new_archive(), Message::StartNewArchive),
        ),
    ];
    let of_it = [entry(
        Icon::Shield,
        words::menu_test(),
        Message::TestArchive,
    )]
    .into_iter()
    .filter(|_| archive.why_nothing_comes_out().is_none())
    .chain(shows)
    .chain([entry(
        Icon::Info,
        words::menu_properties(),
        Message::TellAboutTheArchive,
    )])
    .collect();

    with_something_in_each([
        changes.into_iter().filter(|_| can_be_changed).collect(),
        opens,
        of_it,
        vec![entry(
            Icon::Settings,
            common::settings(),
            Message::Own(OwnAsked::Open),
        )],
        vec![entry(
            Icon::Trash,
            words::move_archive_to_bin(),
            Message::MoveArchiveToBin,
        )],
    ])
}

fn with_something_in_each<const MANY: usize>(groups: [Vec<Entry<Message>>; MANY]) -> Menu {
    groups
        .into_iter()
        .filter(|group| !group.is_empty())
        .collect()
}

fn entry(icon: Icon, text: &str, means: Message) -> Entry<Message> {
    Entry {
        means,
        icon,
        text: text.to_owned(),
        about: String::new(),
        chords: Vec::new(),
        marked: None,
    }
}

fn on(chord: Chord, entry: Entry<Message>) -> Entry<Message> {
    Entry {
        chords: vec![chord.to_string()],
        ..entry
    }
}
