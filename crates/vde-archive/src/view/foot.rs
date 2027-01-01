use std::time::Duration;

use vde_packing::Kind;
use vde_toolkit::{Area, Button, Element, Ground, Room, Tone, widgets::Icon};
use vde_words::{common, sized};
use vde_work::name_of;

use super::{bold, picture_of, room, sign, small, stretched, told_of};
use crate::{
    app::{Archive, ArchiveApp, Ended, FaultKind, Message, Where, WorkingState},
    words,
    worker::{self, WorkProgress},
};

const SIDE: u32 = 24;

pub(super) fn view(app: &ArchiveApp, archive: &Archive) -> Element<Message> {
    of_work(app, archive).unwrap_or_else(|| summary(archive))
}

pub(super) fn of_work(app: &ArchiveApp, archive: &Archive) -> Option<Element<Message>> {
    archive
        .working
        .as_ref()
        .map(|working| going_on(app, archive, working))
        .or_else(|| {
            archive
                .ended
                .as_ref()
                .map(|ended| over(app, archive, ended))
        })
}

fn summary(archive: &Archive) -> Element<Message> {
    const TALL: f32 = 30.0;
    const BESIDE: f32 = 18.0;

    let (left, right) = told_below(archive);

    let row = Element::joined(vec![
        stretched("summary", small(left, Tone::Faint)),
        small(right, Tone::Faint),
    ]);

    Element::stacked(vec![
        Element::Edge,
        Element::from(Area {
            ground: Ground::Clear,
            least: TALL,
            around: (BESIDE, 0.0),
            ..Area::of("archive summary", row)
        }),
    ])
}

fn told_below(archive: &Archive) -> (String, String) {
    let kind = archive.kind.map_or("", worker::kind_name);
    let bytes = sized(archive.archive_bytes);

    if archive.hides_its_names() {
        return (words::foot_encrypted(kind), bytes);
    }

    if archive.scanning {
        return (
            words::facts_reading(archive.tree.summary.file_count),
            kind.to_owned(),
        );
    }

    let chosen = archive.chosen.count() as u64;

    if chosen > 0 {
        let hint = if archive.locked.is_none() {
            words::drag_hint()
        } else {
            ""
        };

        return (
            words::chosen_summary(chosen, sized(archive.chosen_bytes)),
            hint.to_owned(),
        );
    }

    if archive.fault.is_some() && archive.tree.shown.is_empty() {
        return (String::new(), words::foot_kind(kind, bytes));
    }

    let items = common::items(archive.tree.shown.len() as u64);

    let left = if archive.search.trim().is_empty() {
        words::foot_items(items, sized(archive.tree.size_within(&archive.folder)))
    } else {
        items
    };
    let right = match archive.kind {
        _ if archive.locked.is_some() => words::foot_encrypted(kind),
        Some(Kind::Tar) => words::foot_kind(kind, bytes),
        _ => words::foot_packed(kind, bytes),
    };

    (left, right)
}

fn going_on(app: &ArchiveApp, archive: &Archive, working: &WorkingState) -> Element<Message> {
    let whole_of = |progress: &WorkProgress| progress.whole > 0;
    let progress = working.progress.as_ref();
    let share = progress
        .filter(|progress| whole_of(progress))
        .map_or(0.0, |progress| {
            (progress.done as f64 / progress.whole as f64).clamp(0.0, 1.0) as f32
        });
    let told = progress
        .filter(|progress| whole_of(progress))
        .map(|progress| {
            let (done, whole) = (
                sized(progress.done.min(progress.whole)),
                sized(progress.whole),
            );

            match format_left(progress) {
                Some(left) => words::progress_of_left(done, left, whole),
                None => words::progress_of(done, whole),
            }
        })
        .unwrap_or_default();
    let current = progress
        .map(|progress| progress.current.replace('/', " / "))
        .unwrap_or_default();

    let words = Element::stacked(vec![
        Element::joined(vec![
            bold(working.title.as_str(), Tone::Plain),
            room(8.0),
            stretched("current", Element::toned(current, Tone::Faint)),
            room(8.0),
            Element::toned(told, Tone::Faint),
        ]),
        Element::Progress(share),
    ]);

    strip(
        "working",
        9.0,
        picture(app, archive, working.into.as_deref()),
        words,
        vec![Element::button(common::cancel(), Message::StopWork)],
    )
}

fn over(app: &ArchiveApp, archive: &Archive, ended: &Ended) -> Element<Message> {
    let shows = |path: &std::path::Path| {
        Element::button(
            words::show_in_files(),
            Message::ShowInFiles(path.to_path_buf()),
        )
    };
    let undo = || Element::button(common::undo(), Message::UndoLast);
    let close = Element::icon(Icon::Close, Some(Message::PutEndedAway)).told(common::close());

    let (lead, title, (about, tone), mut buttons) = match ended {
        Ended::Extracted {
            results,
            into,
            files,
            left_out,
            binned,
        } => (
            picture(app, archive, Some(into)),
            words::unpacked_to(name_of(into)),
            told_of_what_came_out(results, *files, *left_out),
            binned
                .iter()
                .map(|_| undo())
                .chain(results.first().map(|first| shows(first)))
                .collect(),
        ),

        Ended::Packed {
            archive: made,
            size,
            left_out,
        } => {
            let about = if *left_out > 0 {
                (words::left_out(*left_out), Tone::Warning)
            } else {
                let folder = name_of(&crate::app::folder_of(made));

                (
                    words::packed_summary(folder, name_of(made), sized(*size)),
                    Tone::Faint,
                )
            };

            (
                picture(app, archive, None),
                words::packed_title().to_owned(),
                about,
                vec![shows(made)],
            )
        }

        Ended::Tested { files } => (
            sign(Icon::Shield, Tone::Success),
            words::tested_title().to_owned(),
            (words::tested_about(*files), Tone::Faint),
            Vec::new(),
        ),

        Ended::Binned(binned) => (
            sign(Icon::Trash, Tone::Plain),
            words::status_binned().to_owned(),
            (name_of(&binned.archive), Tone::Faint),
            vec![undo()],
        ),

        Ended::Failed(fault) => {
            let (title, about) = told_of(fault);
            let elsewhere = matches!(fault, FaultKind::NoRoom { .. }).then(|| {
                Element::Button(Button {
                    text: words::menu_unpack_to().to_owned(),
                    icon: None,
                    is_main: false,
                    means: Some(Message::Extract(Where::Choose, false)),
                })
            });

            (
                sign(Icon::Trouble, Tone::Danger),
                title,
                (about, Tone::Faint),
                elsewhere.into_iter().collect(),
            )
        }
    };

    buttons.push(close);

    let words = Element::stacked(vec![bold(title, Tone::Plain), small(about, tone)]);

    strip("over", 7.0, lead, words, buttons)
}

fn told_of_what_came_out(
    results: &[std::path::PathBuf],
    files: u64,
    left_out: u64,
) -> (String, Tone) {
    match results {
        _ if left_out > 0 => (words::left_out(left_out), Tone::Warning),
        [only] => (words::unpacked_summary(files, name_of(only)), Tone::Faint),
        several => (common::items(several.len() as u64), Tone::Faint),
    }
}

fn picture(
    app: &ArchiveApp,
    archive: &Archive,
    into: Option<&std::path::Path>,
) -> Element<Message> {
    match into {
        Some(into) if into == app.downloads => picture_of(app, "folder-download", SIDE),
        Some(_) => picture_of(app, vde_programs::FOLDER, SIDE),

        None => app.icon_of_the(archive, SIDE).map_or_else(
            || sign(Icon::File, Tone::Faint),
            |picture| Element::Picture(picture, SIDE as f32),
        ),
    }
}

fn strip(
    key: &str,
    above: f32,
    lead: Element<Message>,
    words: Element<Message>,
    buttons: Vec<Element<Message>>,
) -> Element<Message> {
    const BESIDE: f32 = 12.0;
    const BEFORE_THE_LEAD: f32 = 6.0;
    const MORE_BETWEEN: f32 = 4.0;

    let lead = Element::with_room(
        Room {
            before: BEFORE_THE_LEAD,
            after: MORE_BETWEEN,
            ..Room::default()
        },
        lead,
    );
    let words = stretched(
        key,
        Element::with_room(
            Room {
                after: MORE_BETWEEN,
                ..Room::default()
            },
            words,
        ),
    );

    let row = [lead, words].into_iter().chain(buttons).collect();

    Element::from(Area {
        ground: Ground::Foot,
        around: (BESIDE, above),
        ..Area::of(format!("archive foot {key}"), Element::row(row))
    })
}

pub fn format_left(progress: &WorkProgress) -> Option<String> {
    const WAIT_BEFORE_ESTIMATE: Duration = Duration::from_secs(2);

    let elapsed = progress.started.elapsed();

    if elapsed < WAIT_BEFORE_ESTIMATE || progress.done == 0 || progress.whole <= progress.done {
        return None;
    }

    let remaining = elapsed.mul_f64((progress.whole - progress.done) as f64 / progress.done as f64);
    let secs = remaining.as_secs().max(1);

    Some(if secs < 2 {
        words::left_moment().to_owned()
    } else if secs < 90 {
        words::left_seconds(secs)
    } else {
        words::left_minutes(secs.div_ceil(60))
    })
}
