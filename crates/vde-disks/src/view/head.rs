use vde_drives::Disk;
use vde_toolkit::{
    Element, Tone,
    page_head::{PageHead, Quiet, parting},
    widgets::Icon,
};
use vde_words::common;

use crate::{
    acts::{OnADrive, makes_a_part_in, menu_of_a_drive},
    app::{Disks, Message, Page},
    bench::Underway,
    naming::{about_of, is_blank},
    parts::{View, button, main_button},
    words,
};

pub fn of_a_drive(app: &Disks, disk: &Disk) -> View {
    let has_words = !app.is_looked_at_narrowly();
    let quiet = |key, sign, text: &str, means| Quiet {
        has_words,
        ..Quiet::of(key, sign, text, means)
    };
    let stretch = app.stretch(disk);
    let on_the_part = stretch
        .and_then(|stretch| stretch.part)
        .map(|part| app.on_a_part(disk, part))
        .unwrap_or_default();

    let opens = match on_the_part.unlocks {
        Some(unlocks) => quiet("unlocks", Icon::Unlocked, words::unlock(), Some(unlocks)),
        None => quiet(
            "opens",
            Icon::FolderOpen,
            words::open_in_files(),
            on_the_part.opens,
        ),
    };
    let more = Quiet {
        has_words: false,
        menu: Some(menu_of_a_drive(&app.seen, disk, app.is_busy(disk))),
        ..Quiet::of("more", Icon::More, words::more(), None)
    };
    let on_the_drive = OnADrive::of(disk, app.is_busy(disk));

    let commands = if disk.is_plugged_in {
        vec![
            quiet(
                "writes",
                Icon::Fetch,
                words::write_an_image(),
                on_the_drive.writes,
            )
            .element(),
            parting(),
        ]
        .into_iter()
        .chain((!is_blank(disk)).then(|| opens.element()))
        .chain([
            quiet(
                "takes-out",
                Icon::Eject,
                words::take_out(),
                on_the_drive.takes_out,
            )
            .element(),
            more.element(),
        ])
        .collect()
    } else {
        let makes = makes_a_part_in(
            &app.seen,
            disk,
            stretch.and_then(|stretch| stretch.piece()),
            app.standing(disk),
        );

        vec![
            quiet("makes", Icon::Plus, words::new_part(), makes).element(),
            parting(),
            opens.element(),
            Quiet {
                tone: if on_the_part.formats.is_some() {
                    Tone::Danger
                } else {
                    Tone::Plain
                },
                ..quiet(
                    "formats",
                    Icon::Broom,
                    words::format_ellipsis(),
                    on_the_part.formats,
                )
            }
            .element(),
            more.element(),
        ]
    };

    named(app, disk, commands)
}

pub fn of_a_draft(app: &Disks, disk: &Disk, (word, can_be_done): (&str, bool)) -> View {
    named(
        app,
        disk,
        vec![
            button(None, common::cancel(), Some(Message::Drafts(None))),
            Element::blank(4.0, 1.0),
            main_button(None, word, can_be_done.then_some(Message::AsksOfTheDraft)),
            Element::blank(8.0, 1.0),
        ],
    )
}

pub fn of_what_is_written(app: &Disks, disk: &Disk, underway: &Underway) -> View {
    let stops = underway
        .can_be_stopped
        .then_some(Message::Stops(underway.number));

    named(
        app,
        disk,
        vec![Quiet::of("stops", Icon::Close, common::stop(), stops).element()],
    )
}

pub fn of_a_page_behind(disk: &Disk, about: &str, commands: Vec<View>) -> View {
    let back = Quiet {
        has_words: false,
        ..Quiet::of(
            "back",
            Icon::Back,
            words::back(),
            Some(Message::Goes(Page::Drive)),
        )
    };

    PageHead {
        before: vec![back.element()],
        about: about.to_owned(),
        ..PageHead::of(&disk.name, commands)
    }
    .element()
}

fn named(app: &Disks, disk: &Disk, commands: Vec<View>) -> View {
    PageHead {
        about: if app.is_looked_at_narrowly() {
            String::new()
        } else {
            about_of(disk)
        },
        ..PageHead::of(&disk.name, commands)
    }
    .element()
}
