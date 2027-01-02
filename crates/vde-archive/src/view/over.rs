use vde_toolkit::{Element, Tone, widgets::Icon};
use vde_words::{common, sized};
use vde_work::name_of;

use super::{
    bold,
    pane::{Pane, main_foot},
    parts::{Fresh, glyph, inset, level, names_of, titled, what_lies_there},
    stretched, told_of, wrapped,
};
use crate::{
    app::{Archive, ArchiveApp, Ended, Message, folder_of},
    words,
};

const ROW: f32 = 40.0;

pub(super) fn extracted(app: &ArchiveApp, archive: &Archive) -> Option<Pane> {
    let Some(Ended::Extracted {
        results,
        into,
        files,
        left_out,
        binned,
    }) = &archive.ended
    else {
        return None;
    };

    let names = names_of(app, results);
    let fresh = Fresh {
        others: results.len() - names.len(),
        names,
        told: words::fact_files(*files),
        share: None,
    };

    let mut body = vec![signed(
        (Icon::Check, Tone::Success),
        words::unpacked_to(name_of(into)),
    )];

    body.extend(what_lies_there(app, &fresh));
    body.push(Element::gap(8.0));

    if *left_out > 0 {
        body.push(inset(wrapped(words::left_out(*left_out), Tone::Warning)));
        body.push(Element::gap(8.0));
    }

    let bin = if binned.is_some() {
        Some((words::status_binned(), common::undo(), Message::UndoLast))
    } else {
        archive.path.is_some().then(|| {
            (
                words::move_archive_to_bin(),
                words::do_move(),
                Message::MoveArchiveToBin,
            )
        })
    };

    body.extend(bin.map(|(told, answer, means)| {
        inset(level(
            "where the archive goes",
            ROW,
            Element::row(vec![
                stretched("what of the archive", Element::text(told)),
                Element::button(answer, means),
            ]),
        ))
    }));

    Some(Pane {
        key: "extracted",
        body,
        foot: results
            .first()
            .map(|first| main_foot(shows(first)))
            .unwrap_or_default(),
    })
}

pub(super) fn shows(path: &std::path::Path) -> Element<Message> {
    Element::main_button(
        words::show_in_files(),
        Message::ShowInFiles(path.to_path_buf()),
    )
}

pub(super) fn note(ended: &Ended) -> Vec<Element<Message>> {
    let (sign, title, (about, tone), answer) = match ended {
        Ended::Extracted { .. } => return Vec::new(),

        Ended::Packed {
            archive,
            size,
            left_out,
        } => {
            let about = if *left_out > 0 {
                (words::left_out(*left_out), Tone::Warning)
            } else {
                let folder = name_of(&folder_of(archive));

                (
                    words::packed_summary(folder, name_of(archive), sized(*size)),
                    Tone::Faint,
                )
            };

            (
                (Icon::Check, Tone::Success),
                words::packed_title().to_owned(),
                about,
                Some((
                    words::show_in_files(),
                    Message::ShowInFiles(archive.clone()),
                )),
            )
        }

        Ended::Tested { files } => (
            (Icon::Check, Tone::Success),
            words::tested_title().to_owned(),
            (words::tested_about(*files), Tone::Faint),
            None,
        ),

        Ended::Binned(binned) => (
            (Icon::Trash, Tone::Faint),
            words::status_binned().to_owned(),
            (name_of(&binned.archive), Tone::Faint),
            Some((common::undo(), Message::UndoLast)),
        ),

        Ended::Failed(fault) => {
            let (title, about) = told_of(fault);

            (
                (Icon::Trouble, Tone::Danger),
                title,
                (about, Tone::Faint),
                None,
            )
        }
    };

    let mut all = vec![
        signed(sign, title),
        inset(wrapped(about, tone)),
        Element::gap(8.0),
    ];

    all.extend(answer.into_iter().flat_map(|(text, means)| {
        [
            inset(Element::row(vec![
                Element::button(text, means),
                Element::Spread,
            ])),
            Element::gap(10.0),
        ]
    }));
    all.extend([Element::Edge, Element::gap(6.0)]);
    all
}

fn signed((icon, tone): (Icon, Tone), title: String) -> Element<Message> {
    titled(Element::apart(
        8,
        vec![
            glyph(icon, tone),
            stretched("how it ended", bold(title, Tone::Plain)),
        ],
    ))
}
