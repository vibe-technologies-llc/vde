use std::rc::Rc;

use vde_toolkit::{
    Button, Carried, Element, Many, Picks, Quick, Row, RowEnd, Text, Tone,
    widgets::{Icon, Size},
};
use vde_words::{common, sized};
use vde_work::name_of;

use super::{
    CARD_PAD, archive_badge, archive_header, card::empty_view, facts::format_left, folder_mark,
};
use crate::{
    app::{ArchiveApp, DoneState, FaultKind, Message, WorkingState},
    words,
    worker::{self},
};

pub(super) fn working_view(app: &ArchiveApp) -> Element<Message> {
    let Some(working) = &app.working else {
        return empty_view();
    };

    working_card(app, working)
}

pub(super) fn working_card(app: &ArchiveApp, working: &WorkingState) -> Element<Message> {
    let (subtitle, share, current) = match &working.progress {
        Some(progress) if progress.whole > 0 => {
            let done = sized(progress.done.min(progress.whole));
            let whole = sized(progress.whole);

            let sub = match format_left(progress) {
                Some(left) => words::progress_of_left(done, left, whole),
                None => words::progress_of(done, whole),
            };
            let share = (progress.done as f64 / progress.whole as f64).clamp(0.0, 1.0) as f32;

            (sub, share, progress.current.clone())
        }

        Some(progress) => (String::new(), 0.0, progress.current.clone()),
        None => (String::new(), 0.0, String::new()),
    };
    let head = Element::row(vec![
        archive_badge(app, 48.0),
        Element::close(vec![
            Element::heading(&working.title),
            Element::Text(Text {
                text: subtitle,
                size: Size::Small,
                tone: Tone::Faint,
                is_bold: false,
            }),
        ]),
    ]);

    let progress_card = Element::card(Element::column(vec![
        Element::Progress(share),
        Element::Text(Text {
            text: current,
            size: Size::Small,
            tone: Tone::Faint,
            is_bold: false,
        }),
    ]));

    Element::around(
        CARD_PAD,
        CARD_PAD,
        Element::column(vec![
            head,
            progress_card,
            Element::answers(vec![Element::button(common::stop(), Message::StopWork)]),
        ]),
    )
}

pub(super) fn done_view(app: &ArchiveApp) -> Element<Message> {
    let Some(done) = &app.done else {
        return empty_view();
    };

    done_card(app, done)
}

pub(super) fn done_card(app: &ArchiveApp, done: &DoneState) -> Element<Message> {
    let result_name = name_of(&done.result_path);
    let folder_name = name_of(&done.into);
    let title = if done.is_unpack {
        if done.binned_archive.is_some() {
            words::unpacked_undo()
        } else {
            words::unpacked_title()
        }
    } else {
        words::packed_title()
    };

    let subtitle = if done.is_unpack {
        words::unpacked_summary(done.files, folder_name, result_name.clone())
    } else {
        words::packed_summary(folder_name, result_name.clone(), sized(done.size))
    };

    let mut head_row = vec![
        Element::Sign(vde_toolkit::Sign {
            icon: Icon::Check,
            tone: Tone::Success,
            ..vde_toolkit::Sign::of(Icon::Check)
        }),
        Element::close(vec![
            Element::heading(title),
            Element::Text(Text {
                text: subtitle,
                size: Size::Small,
                tone: Tone::Faint,
                is_bold: false,
            }),
        ]),
    ];

    if done.binned_archive.is_some() {
        head_row.push(Element::Spread);
        head_row.push(Element::link(common::undo(), Message::UndoLast));
    }

    let drag_path = done.result_path.clone();
    let drag_icon = app.icons.folder_large.clone();

    let result_row = Element::card(Element::Many(Many {
        count: 1,
        wide: None,
        tall: 54.0,
        is_a_table: false,
        made: Rc::new({
            let mark = folder_mark(app, true);
            let name = result_name.clone();

            move |_| {
                Element::from(Quick::Row(Row {
                    lead: Some(mark.clone()),
                    name: name.clone(),
                    about: words::drag_where_you_want().to_owned(),
                    about_tone: Tone::Faint,
                    end: RowEnd::Nothing,
                    is_chosen: false,
                    means: None,
                    menu: None,
                }))
            }
        }),
        picks: Some(Picks {
            chosen: Rc::default(),
            has_the_keys: false,
            said: Rc::new(|_| Message::CancelDialog),
            menu: None,
            gives: Some(Rc::new(move || Carried {
                paths: vec![drag_path.clone()],
                seen: drag_icon.clone(),
            })),
        }),
        naming: None,
        named: None,
    }));

    let mut buttons = Vec::new();

    if done.can_bin_archive {
        buttons.push(Element::Button(Button {
            text: words::move_archive_to_bin().to_owned(),
            icon: Some(Icon::Trash),
            is_main: false,
            means: Some(Message::MoveArchiveToBin),
        }));
    }

    buttons.push(Element::Button(Button {
        text: words::show_in_files().to_owned(),
        icon: Some(Icon::FolderOpen),
        is_main: true,
        means: Some(Message::ShowInFiles(done.result_path.clone())),
    }));

    let mut parts = vec![Element::row(head_row), result_row];

    if done.left_out > 0 {
        parts.push(Element::prose(
            words::left_out(done.left_out),
            Tone::Warning,
        ));
    }

    parts.push(Element::answers(buttons));

    Element::around(CARD_PAD, CARD_PAD, Element::column(parts))
}

pub(super) fn tested_view(app: &ArchiveApp) -> Element<Message> {
    let head = Element::row(vec![
        Element::Sign(vde_toolkit::Sign {
            icon: Icon::Shield,
            tone: Tone::Success,
            ..vde_toolkit::Sign::of(Icon::Shield)
        }),
        Element::close(vec![
            Element::heading(words::tested_title()),
            Element::Text(Text {
                text: words::tested_about(app.tested_files),
                size: Size::Small,
                tone: Tone::Faint,
                is_bold: false,
            }),
        ]),
    ]);

    Element::around(
        CARD_PAD,
        CARD_PAD,
        Element::column(vec![
            head,
            Element::answers(vec![Element::button(common::close(), Message::CloseWindow)]),
        ]),
    )
}

pub(super) fn fault_view(app: &ArchiveApp) -> Element<Message> {
    let kind = app.kind.map_or("ZIP", worker::kind_name);
    let facts = words::facts_kind(kind, sized(app.archive_bytes));
    let (title, about, can_bin, can_change_folder) = match app.fault.as_ref() {
        Some(FaultKind::Damaged) => (
            words::damaged_title().to_owned(),
            words::damaged_about().to_owned(),
            true,
            false,
        ),
        Some(FaultKind::UnsafeNames) => (
            words::unsafe_title().to_owned(),
            words::unsafe_about().to_owned(),
            true,
            false,
        ),
        Some(FaultKind::NoRoom { needed, free }) => (
            words::no_room_title().to_owned(),
            words::no_room_about(sized(*free), sized(*needed)),
            false,
            true,
        ),
        Some(FaultKind::Rar) => (
            words::rar_title().to_owned(),
            words::rar_about().to_owned(),
            false,
            false,
        ),
        Some(FaultKind::NotAnArchive) => (
            words::not_archive_title().to_owned(),
            words::not_archive_about().to_owned(),
            false,
            false,
        ),
        Some(FaultKind::UnknownMethod) => (
            words::unknown_method_title().to_owned(),
            words::unknown_method_about().to_owned(),
            false,
            false,
        ),

        Some(FaultKind::Other(failure)) => (
            words::damaged_title().to_owned(),
            failure.to_string(),
            false,
            false,
        ),

        None => (
            words::damaged_title().to_owned(),
            words::damaged_about().to_owned(),
            false,
            false,
        ),
    };

    let strip = Element::card(Element::row(vec![
        Element::Sign(vde_toolkit::Sign {
            icon: Icon::Trouble,
            tone: Tone::Danger,
            ..vde_toolkit::Sign::of(Icon::Trouble)
        }),
        Element::close(vec![
            Element::Text(Text {
                text: title,
                size: Size::Plain,
                tone: Tone::Danger,
                is_bold: true,
            }),
            Element::prose(about, Tone::Plain),
        ]),
    ]));

    let mut buttons = Vec::new();

    if can_change_folder {
        buttons.push(Element::button(
            words::change(),
            Message::ChooseTargetFolder,
        ));
    }

    if can_bin && app.path.is_some() {
        buttons.push(Element::Button(Button {
            text: words::move_to_bin().to_owned(),
            icon: Some(Icon::Trash),
            is_main: false,
            means: Some(Message::MoveArchiveToBin),
        }));
    }

    buttons.push(Element::button(common::close(), Message::CloseWindow));

    Element::around(
        CARD_PAD,
        CARD_PAD,
        Element::column(vec![
            archive_header(app, &facts, 48.0),
            strip,
            Element::answers(buttons),
        ]),
    )
}
