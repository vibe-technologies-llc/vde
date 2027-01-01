use std::rc::Rc;

use vde_packing::{Format, Level};
use vde_toolkit::{
    Area, Button, Choice, Drawn, Element, Ground, Password, Quick, SecretTyping, Text, Tone,
    Typing, Wide,
    widgets::{Icon, Size},
};
use vde_words::{common, sized};
use vde_work::name_of;

use super::{NEW_NAME_KEY, NEW_PASSWORD_KEY, picture_of};
use crate::{
    app::{ArchiveApp, Message, NewArchiveState, can_be_a_name},
    words,
};

pub(super) fn new_archive_form(app: &ArchiveApp, state: &NewArchiveState) -> Element<Message> {
    const WIDE: f32 = 460.0;
    const AROUND: f32 = 16.0;
    const SIDE: u32 = 48;

    let first_name = state
        .sources
        .first()
        .map_or_else(String::new, |path| name_of(path));
    let subtitle = if state.sources.len() <= 1 {
        words::new_sources_one(state.probe.files, first_name, sized(state.probe.bytes))
    } else {
        words::new_sources_many(
            state.probe.files,
            first_name,
            (state.sources.len() - 1) as u64,
            sized(state.probe.bytes),
        )
    };
    let header = Element::row(vec![
        picture_of(app, "application/zip", SIDE),
        Element::close(vec![
            Element::heading(words::new_archive()),
            Element::Text(Text {
                text: subtitle,
                size: Size::Small,
                tone: Tone::Faint,
                is_bold: false,
            }),
        ]),
    ]);

    let valid_name = can_be_a_name(state.name.trim());
    let pack_means = valid_name.then_some(Message::ConfirmPack);

    let name_field = Element::row(vec![
        Element::Typing(Typing {
            key: NEW_NAME_KEY.to_owned(),
            text: state.name.clone(),
            unless_typed: common::name().to_owned(),
            icon: None,
            takes_the_keys: true,
            is_wide: true,
            selects: None,
            typed: Rc::new(Message::NewNameTyped),
            entered: pack_means.clone(),
        }),
        Element::Text(Text {
            text: state.format.ending().to_owned(),
            size: Size::Small,
            tone: Tone::Faint,
            is_bold: false,
        }),
    ]);

    let formats = [
        ("ZIP", Format::Zip),
        ("7z", Format::SevenZip),
        ("tar.zst", Format::TarZstd),
        ("tar.xz", Format::TarXz),
        ("tar.gz", Format::TarGzip),
        ("tar", Format::Tar),
    ];
    let kind_bar = Element::Segmented(
        formats
            .into_iter()
            .map(|(text, format)| Choice {
                text: text.to_owned(),
                tone: Tone::Plain,
                means: Message::NewFormat(format),
            })
            .collect(),
        formats
            .iter()
            .position(|(_, format)| *format == state.format),
    );
    let kind_about = match state.format {
        Format::Zip => words::kind_zip_about(),
        Format::SevenZip => words::kind_seven_about(),
        Format::TarGzip => words::kind_tar_gz_about(),
        Format::TarXz => words::kind_tar_xz_about(),
        Format::TarZstd => words::kind_tar_zst_about(),
        Format::Tar => words::kind_tar_about(),
    };

    let levels = [
        (words::squeeze_fast(), Level::Fast),
        (words::squeeze_normal(), Level::Normal),
        (words::squeeze_small(), Level::Small),
    ];
    let squeeze_bar = Element::Segmented(
        levels
            .into_iter()
            .map(|(text, level)| Choice {
                text: text.to_owned(),
                tone: Tone::Plain,
                means: Message::NewLevel(level),
            })
            .collect(),
        levels.iter().position(|(_, level)| *level == state.level),
    );

    let save_in_button = Element::Button(Button {
        text: name_of(&state.save_in),
        icon: Some(Icon::Folder),
        is_main: false,
        means: Some(Message::NewChooseFolder),
    });

    let mut form = vec![
        header,
        Element::gap(2.0),
        form_row(common::name(), name_field),
        Element::close(vec![
            form_row(words::kind_label(), kind_bar),
            form_hint(kind_about),
        ]),
        if state.probe.mostly_media {
            Element::close(vec![
                form_row(words::squeeze_label(), squeeze_bar),
                form_hint(words::squeeze_media_hint()),
            ])
        } else {
            form_row(words::squeeze_label(), squeeze_bar)
        },
        form_row(words::save_in(), save_in_button),
    ];

    if state.format.supports_password() {
        let pass = Element::from(Quick::Password(Password {
            typing: SecretTyping {
                key: NEW_PASSWORD_KEY.to_owned(),
                text: state.password.clone(),
                unless_typed: common::none().to_owned(),
                icon: Some(Icon::Lock),
                takes_the_keys: false,
                is_wide: true,
                is_hidden: !state.show_password,
                typed: Rc::new(Message::NewPasswordTyped),
                entered: pack_means.clone(),
            },
            is_wrong: false,
            is_busy: false,
            show: Some(Message::NewTogglePassword),
        }));

        form.push(form_row(words::password_label(), pass));
    }

    form.push(Element::answers(vec![
        Element::button(common::cancel(), Message::CancelNewArchive),
        Element::Button(Button {
            text: words::pack().to_owned(),
            icon: None,
            is_main: true,
            means: pack_means,
        }),
    ]));

    let form = Element::around(AROUND, AROUND, Element::column(form));

    Element::scrolled("archive-new", Element::page_as_wide_as(WIDE, form))
}

pub(super) fn form_row(label: &str, control: Element<Message>) -> Element<Message> {
    Element::row(vec![
        Element::from(Area {
            key: format!("label-{label}"),
            ground: Ground::Clear,
            wide: Wide::Fixed(82.0),
            least: 28.0,
            around: (0.0, 0.0),
            is_chosen: false,
            is_from_the_top: false,
            means: None,
            menu: None,
            told: None,
            inner: Element::Text(Text {
                text: label.to_owned(),
                size: Size::Small,
                tone: Tone::Faint,
                is_bold: false,
            }),
        }),
        control,
    ])
}

pub(super) fn form_hint(text: &str) -> Element<Message> {
    Element::row(vec![
        Element::Drawn(Drawn {
            wide: Some(82.0),
            tall: 1.0,
            draw: Rc::new(|_, _| {}),
        }),
        Element::Prose(Text {
            text: text.to_owned(),
            size: Size::Small,
            tone: Tone::Faint,
            is_bold: false,
        }),
    ])
}
