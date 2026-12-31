use std::rc::Rc;

use vde_core::Picture;
use vde_toolkit::{
    Button, Drawn, Element, Mark, Password, Quick, Row, RowEnd, SecretTyping, Text, Tone,
    widgets::{Icon, Ink, Rect, Size, mixed},
};
use vde_words::sized;
use vde_work::name_of;

use super::{
    CARD_PAD, PASSWORD_KEY, archive_header,
    facts::{card_facts_line, kind_summary_line},
    folder_mark,
};
use crate::{
    app::{ArchiveApp, LockedState, Message},
    tree::Warnings,
    words,
};

pub(super) fn empty_view() -> Element<Message> {
    let content = Element::column(vec![
        Element::middle(Element::Sign(vde_toolkit::Sign {
            icon: Icon::Fetch,
            tone: Tone::Faint,
            ..vde_toolkit::Sign::of(Icon::Fetch)
        })),
        Element::Centred(Text {
            text: words::nothing_open_title().to_owned(),
            size: Size::Plain,
            tone: Tone::Plain,
            is_bold: true,
        }),
        Element::Centred(Text {
            text: words::nothing_open_about().to_owned(),
            size: Size::Small,
            tone: Tone::Faint,
            is_bold: false,
        }),
        Element::gap(4.0),
        Element::middle(Element::Button(Button {
            text: words::open_archive().to_owned(),
            icon: Some(Icon::FolderOpen),
            is_main: false,
            means: Some(Message::OpenArchiveChooser),
        })),
    ]);
    let zone = Element::card(Element::around(16.0, 52.0, content))
        .takes(Message::DropOnEmpty)
        .called(words::nothing_open_title());

    Element::around(CARD_PAD, CARD_PAD, zone)
}

pub(super) fn card_view(app: &ArchiveApp) -> Element<Message> {
    let warnings = app.tree.warnings(app.archive_bytes);
    let mut parts = vec![archive_header(app, &card_facts_line(app), 48.0)];

    if let Some(locked) = &app.locked {
        parts.push(locked_card(locked));
    } else if !warnings.is_empty() {
        parts.push(warnings_card(app, &warnings));
    } else {
        parts.push(contents_card(app));
    }

    parts.push(where_card(app));

    let locked_empty = app
        .locked
        .as_ref()
        .is_some_and(|locked| locked.secret.is_empty());
    let look_means = (!locked_empty).then_some(Message::LookInside);
    let unpack_means = (!locked_empty && !app.scanning).then_some(Message::UnpackAll);

    parts.push(Element::answers(vec![
        Element::Button(Button {
            text: words::look_inside().to_owned(),
            icon: None,
            is_main: false,
            means: look_means,
        }),
        Element::Button(Button {
            text: words::unpack().to_owned(),
            icon: Some(Icon::Upload),
            is_main: true,
            means: unpack_means,
        }),
    ]));

    Element::scrolled(
        "archive-card",
        Element::around(CARD_PAD, CARD_PAD, Element::column(parts)),
    )
}

pub(super) fn contents_card(app: &ArchiveApp) -> Element<Message> {
    let summary = &app.tree.summary;
    let headline = if app.scanning && summary.file_count == 0 {
        words::facts_reading(0)
    } else if summary.file_count == 0 {
        words::empty_archive().to_owned()
    } else if let Some(folder) = &summary.single_top_folder {
        words::one_folder(folder)
    } else if let Some(file) = &summary.single_top_file {
        words::one_file(file)
    } else {
        words::many_files_one_folder(summary.file_count)
    };
    let kinds = kind_summary_line(&app.tree);

    let mut rows = vec![Element::from(Quick::Row(Row {
        lead: Some(folder_mark(app, true)),
        name: headline,
        about: kinds,
        about_tone: Tone::Faint,
        end: RowEnd::Nothing,
        is_chosen: false,
        means: None,
        menu: None,
    }))];

    if !app.thumbs.is_empty() {
        let extra = summary.photos.saturating_sub(app.thumbs.len() as u64);

        rows.push(Element::around(
            4.0,
            2.0,
            thumbnails_strip(&app.thumbs, extra),
        ));
    }

    Element::card(Element::close(rows))
}

pub(super) fn thumbnails_strip(
    thumbs: &[(std::path::PathBuf, Picture)],
    extra: u64,
) -> Element<Message> {
    let pictures: Vec<Picture> = thumbs.iter().take(4).map(|(_, pic)| pic.clone()).collect();
    let slots = pictures.len() + usize::from(extra > 0);
    let extra_label = (extra > 0).then(|| format!("+{extra}"));

    Element::Drawn(Drawn {
        wide: None,
        tall: 52.0,
        draw: Rc::new(move |rect, sketch| {
            let gap = sketch.of(6.0);
            let corner = sketch.of(7.0);
            let past = sketch.of(5.0);
            let behind = mixed(sketch.wear.ground, sketch.wear.raised, 0.6);
            let count = slots.max(1) as f32;

            let each_w = ((rect.width - gap * (count - 1.0)) / count).max(16.0);

            for (index, picture) in pictures.iter().enumerate() {
                let x = rect.x + index as f32 * (each_w + gap);
                let tile = Rect::new(x, rect.y, each_w, rect.height);
                let (pw, ph) = (
                    picture.size.width.max(1) as f32,
                    picture.size.height.max(1) as f32,
                );

                let scale = (tile.width / pw).max(tile.height / ph);
                let cover = tile.centered((pw * scale).ceil(), (ph * scale).ceil());
                let outer = sketch.clip_within(tile);

                sketch.picture(cover, picture);
                sketch.clip_to(outer);
                sketch.border(tile.inset(-past), behind, corner + past, past);
            }

            if let Some(label) = &extra_label {
                let x = rect.x + pictures.len() as f32 * (each_w + gap);
                let tile = Rect::new(x, rect.y, each_w, rect.height);
                let lifted = sketch.wear.lifted;
                let faint = sketch.wear.faint;

                sketch.fill(tile, lifted, corner);
                sketch.middle(
                    tile,
                    label,
                    Ink {
                        size: Size::Plain,
                        colour: faint,
                        behind: lifted,
                        is_bold: false,
                    },
                );
            }
        }),
    })
}

pub(super) fn warnings_card(app: &ArchiveApp, warnings: &Warnings) -> Element<Message> {
    let mut rows = Vec::new();

    if let Some(loose) = warnings.loose_count {
        rows.push(warning_row(
            Icon::Grid,
            words::warn_loose_title(loose),
            words::warn_loose_about().to_owned(),
        ));
    }

    if let Some(times) = warnings.growth_times {
        rows.push(warning_row(
            Icon::Fill,
            words::warn_grows_title(times),
            words::warn_grows_about(
                sized(app.free_bytes),
                sized(app.archive_bytes),
                sized(app.tree.summary.unpacked_bytes),
            ),
        ));
    }

    if !warnings.programs.is_empty() {
        let shown: Vec<&str> = warnings
            .programs
            .iter()
            .take(2)
            .map(String::as_str)
            .collect();
        let names = shown.join(", ");

        rows.push(warning_row(
            Icon::Terminal,
            words::warn_programs_title(warnings.programs.len() as u64),
            words::warn_programs_about(names),
        ));
    }

    Element::Snug(rows)
}

pub(super) fn warning_row(icon: Icon, title: String, about: String) -> Element<Message> {
    Element::around(
        0.0,
        8.0,
        Element::row(vec![
            Element::Sign(vde_toolkit::Sign {
                icon,
                tone: Tone::Warning,
                ..vde_toolkit::Sign::of(icon)
            }),
            Element::close(vec![
                Element::Text(Text {
                    text: title,
                    size: Size::Plain,
                    tone: Tone::Plain,
                    is_bold: true,
                }),
                Element::Prose(Text {
                    text: about,
                    size: Size::Small,
                    tone: Tone::Faint,
                    is_bold: false,
                }),
            ]),
        ]),
    )
}

pub(super) fn locked_card(locked: &LockedState) -> Element<Message> {
    let subtitle = if locked.names_hidden {
        words::locked_names_hidden()
    } else {
        words::locked_files_only()
    };
    let enter_action = (!locked.secret.is_empty()).then_some(Message::UnpackAll);

    let mut parts = vec![
        Element::from(Quick::Row(Row {
            lead: Some(Mark::Icon(Icon::Lock)),
            name: words::locked_title().to_owned(),
            about: subtitle.to_owned(),
            about_tone: Tone::Faint,
            end: RowEnd::Nothing,
            is_chosen: false,
            means: None,
            menu: None,
        })),
        Element::around(
            4.0,
            2.0,
            Element::from(Quick::Password(Password {
                typing: SecretTyping {
                    key: PASSWORD_KEY.to_owned(),
                    text: locked.secret.clone(),
                    unless_typed: words::password_placeholder().to_owned(),
                    icon: None,
                    takes_the_keys: true,
                    is_wide: true,
                    is_hidden: !locked.show_password,
                    typed: Rc::new(Message::PasswordTyped),
                    entered: enter_action,
                },
                is_wrong: locked.is_wrong,
                show: Message::TogglePasswordVisible,
            })),
        ),
    ];

    if locked.is_wrong {
        parts.push(Element::around(
            4.0,
            2.0,
            Element::Text(Text {
                text: words::password_wrong().to_owned(),
                size: Size::Small,
                tone: Tone::Danger,
                is_bold: false,
            }),
        ));
    }

    Element::card(Element::close(parts))
}

pub(super) fn where_card(app: &ArchiveApp) -> Element<Message> {
    let folder_name = name_of(&app.target_folder);
    let free = sized(app.free_bytes);

    let where_line = if app.tree.summary.single_top_file.is_some() {
        words::into_folder(folder_name, free)
    } else {
        words::new_folder_in(folder_name, free)
    };

    let dest_row = Element::from(Quick::Row(Row {
        lead: Some(folder_mark(app, true)),
        name: app.target_display_name(),
        about: where_line,
        about_tone: Tone::Faint,
        end: RowEnd::Press(words::change().to_owned(), Message::ChooseTargetFolder),
        is_chosen: false,
        means: None,
        menu: None,
    }));
    let bin_row = Element::from(Quick::Row(Row {
        lead: None,
        name: words::move_afterwards().to_owned(),
        about: String::new(),
        about_tone: Tone::Faint,
        end: RowEnd::Switch(app.prefs.move_to_bin, Message::ToggleMoveToBin),
        is_chosen: false,
        means: Some(Message::ToggleMoveToBin),
        menu: None,
    }));

    Element::Snug(vec![dest_row, bin_row])
}
