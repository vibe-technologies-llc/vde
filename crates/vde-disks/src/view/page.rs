use vde_drives::{Deed, Disk, Free, Holds, Kind, Part, Piece, Table};
use vde_toolkit::{
    Area, Element, Ground, Setting, Tone, Way, Wide,
    widgets::{Entry, Icon, Size},
};
use vde_words::{common, sized};

use super::{AROUND, FOLDED, SIDEBAR, WIDEST, is_folded, title};
use crate::{
    app::{Disks, Message, Page, Source},
    asking::{Asks, Erase, Erasing, Filling, Moving, OwnErasing, Place, Resizing},
    bench::{Errand, Underway},
    naming::{
        holds_told, kind_of, part_called, speed_told, table_called, told_left, verdict_told,
        warmth_told,
    },
    parts::{
        View, button, card, dangerous, fill, icon, main_button, more, prose, rail, row_of_a_card,
        small, text,
    },
    words,
};

const MAP: f32 = 64.0;

pub fn view(app: &Disks, disk: &Disk) -> View {
    let mut all = vec![head(app, disk)];

    all.extend(app.underway_on(disk).map(goes_on));
    all.extend(app.move_left_on(disk).map(|left| half_moved(disk, left)));

    all.push(Element::close(vec![map(app, disk), below_the_map(disk)]));
    all.push(match app.piece(disk) {
        Some(Piece::Part(part)) => details(app, disk, part),
        Some(Piece::Free(free)) => unused(app, disk, *free),
        None => Element::gap(0.0),
    });
    all.push(summary(app, disk));
    all.push(images(app, disk));

    Element::column(all)
}

fn head(app: &Disks, disk: &Disk) -> View {
    let mut about = vec![
        small(kind_of(disk), Tone::Faint),
        small("\u{b7}", Tone::Faint),
        small(sized(disk.size), Tone::Faint),
    ];

    if let Some(verdict) = app.verdict(disk) {
        let (told, tone) = verdict_told(verdict);

        about.push(small("\u{b7}", Tone::Faint));
        about.push(small(told, tone));
    }

    if let Some(warmth) = disk.health.as_ref().and_then(|health| health.warmth) {
        about.push(small("\u{b7}", Tone::Faint));
        about.push(small(warmth_told(warmth), Tone::Faint));
    }

    let is_free = !disk.is_of_the_machine() && !disk.is_read_only && !app.is_busy(disk);
    let erase = |table: Option<Table>| {
        is_free.then(|| {
            Message::Asks(Box::new(Asks::Erases(Erasing {
                what: Erase::Disk(Box::new(disk.clone()), table),
                typed: String::new(),
            })))
        })
    };
    let entry = |icon, text: &str, means: Option<Message>| {
        means.map(|means| Entry {
            text: text.to_owned(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
            icon,
            means,
        })
    };

    let menu: Vec<Vec<Entry<Message>>> = [
        vec![entry(
            Icon::Copy,
            words::copy_the_serial(),
            (!disk.serial.is_empty()).then(|| Message::Copies(disk.serial.clone())),
        )],
        vec![
            entry(Icon::Trash, words::erase_for_gpt(), erase(Some(Table::Gpt))),
            entry(Icon::Trash, words::erase_for_mbr(), erase(Some(Table::Mbr))),
            entry(
                Icon::Trash,
                words::erase_itself_ellipsis(),
                OwnErasing::of(disk)
                    .filter(|_| is_free)
                    .map(|erasing| Message::Asks(Box::new(Asks::ErasesItself(erasing)))),
            ),
        ],
    ]
    .into_iter()
    .map(|group| group.into_iter().flatten().collect::<Vec<_>>())
    .filter(|group| !group.is_empty())
    .collect();

    let mut end = Vec::new();

    if disk.is_plugged_in {
        end.push(button(
            Some(Icon::Eject),
            words::take_out(),
            (!app.is_busy(disk)).then(|| {
                Message::Begins(Box::new(Errand::Does(if app.is_an_image(disk) {
                    Deed::CloseTheImage(Box::new(disk.clone()))
                } else {
                    Deed::TakeOut(Box::new(disk.clone()))
                })))
            }),
        ));
    }

    if !menu.is_empty() {
        end.push(more(words::more(), menu));
    }

    Element::row(
        [fill(
            "head",
            Element::close(vec![
                title(&disk.name),
                Element::Several(Way::Beside, about),
            ]),
        )]
        .into_iter()
        .chain(end)
        .collect(),
    )
}

fn half_moved(disk: &Disk, left: &vde_drives::Move) -> View {
    let name = disk
        .parts()
        .into_iter()
        .find(|part| part.number == Some(left.number))
        .and_then(|part| part.called())
        .map_or_else(|| words::part_number(left.number), str::to_owned);
    let told = Element::close(vec![
        prose(words::move_was_cut_off(&name), Size::Plain, Tone::Warning),
        prose(words::move_was_cut_off_about(), Size::Small, Tone::Plain),
    ]);
    let goes_on = Message::Begins(Box::new(Errand::Moves {
        disk: Box::new(disk.clone()),
        moving: left.clone(),
        name,
    }));

    Area {
        ground: Ground::Warning,
        around: (14.0, 10.0),
        ..Area::of(
            "half-moved",
            Element::row(vec![
                icon(Icon::Warning, 18.0, Tone::Warning),
                fill("half-moved-told", told),
                button(None, words::move_goes_on(), Some(goes_on)),
            ]),
        )
    }
    .into()
}

fn goes_on(underway: &Underway) -> View {
    let bytes = underway
        .told
        .map(|(done, whole)| words::done_of(sized(done), sized(whole)));
    let about: Vec<String> = [bytes, underway.left.map(told_left)]
        .into_iter()
        .flatten()
        .collect();
    let mut lines = vec![text(&underway.what, Size::Plain, Tone::Plain, true)];

    if !about.is_empty() {
        lines.push(small(about.join(" \u{b7} "), Tone::Faint));
    }

    let stop = underway
        .can_be_stopped
        .then(|| button(None, common::stop(), Some(Message::Stops(underway.number))));
    let mut all = vec![Element::row(
        [fill("goes-on", Element::close(lines))]
            .into_iter()
            .chain(stop)
            .collect(),
    )];

    all.extend(underway.share.map(Element::Progress));

    Area {
        ground: Ground::Card,
        around: (14.0, 10.0),
        ..Area::of(
            format!("underway:{}", underway.number),
            Element::column(all),
        )
    }
    .into()
}

fn map(app: &Disks, disk: &Disk) -> View {
    const BETWEEN: f32 = 4.0;

    let shown = shown_pieces(&disk.pieces);
    let sidebar = if is_folded(app.width) {
        FOLDED
    } else {
        app.grown(SIDEBAR)
    };
    let gaps = BETWEEN * shown.len().saturating_sub(1) as f32;

    let across = (app.width - sidebar - 2.0 * AROUND).min(WIDEST);
    let room = (across - gaps - 0.5).max(120.0);
    let widths = widths_of(&shown, room);
    let chosen = app.piece(disk).map(start_of);

    let segments = shown
        .iter()
        .zip(widths)
        .map(|(piece, wide)| segment(app, piece, wide, chosen == Some(start_of(piece))))
        .collect();

    Element::Flowing(BETWEEN, segments)
}

fn widths_of(pieces: &[&Piece], room: f32) -> Vec<f32> {
    const LEAST: f32 = 100.0;

    let least = LEAST.min(room / pieces.len().max(1) as f32);
    let sizes: Vec<f64> = pieces.iter().map(|piece| size_of_a(piece) as f64).collect();
    let whole: f64 = sizes.iter().sum::<f64>().max(1.0);
    let spare = room - least * pieces.len() as f32;

    let mut widths: Vec<f32> = sizes
        .iter()
        .map(|size| (least + spare * (size / whole) as f32).floor())
        .collect();

    let left_over = room - widths.iter().sum::<f32>();

    if let Some(last) = widths.last_mut() {
        *last += left_over;
    }

    widths
}

fn segment(app: &Disks, piece: &Piece, wide: f32, is_chosen: bool) -> View {
    let start = start_of(piece);
    let (tone, quiet) = if is_chosen {
        (Tone::Accent, Tone::Accent)
    } else {
        (Tone::Plain, Tone::Faint)
    };
    let (name, about, sign, share) = match piece {
        Piece::Free(free) => (
            words::unused_space().to_owned(),
            sized(free.size),
            None,
            None,
        ),

        Piece::Part(part) => (
            part_called(part),
            format!("{} \u{b7} {}", sized(part.size), holds_told(part)),
            part.is_encrypted.then_some(lock_of(part)),
            app.seen
                .used
                .get(&part.device)
                .map(|(used, whole)| *used as f32 / (*whole).max(1) as f32),
        ),
    };
    let mut first: Vec<View> = sign
        .map(|sign| icon(sign, 14.0, tone))
        .into_iter()
        .collect();

    first.push(text(&name, Size::Plain, tone, true));

    let told = format!("{name}\n{about}");
    let lines = Element::stacked(vec![
        Element::row(first),
        small(about, quiet),
        Element::gap(6.0),
        share.map_or_else(|| Element::gap(4.0), |share| rail(None, share, quiet)),
    ]);

    Area {
        ground: if matches!(piece, Piece::Free(_)) {
            Ground::Clear
        } else {
            Ground::Card
        },
        wide: Wide::Fixed(wide),
        around: (10.0, 8.0),
        least: MAP,
        means: Some(Message::ChoosesPiece(start)),
        told: Some(told),
        is_chosen,
        ..Area::of(format!("piece:{start}"), lines)
    }
    .into()
}

fn below_the_map(disk: &Disk) -> View {
    let told = match disk.table {
        Some(table) => format!(
            "{} \u{b7} {}",
            words::parts_counted(disk.parts().len() as u64),
            table_called(table)
        ),
        None => words::no_table().to_owned(),
    };

    row_of_a_card("below-the-map", 22.0, vec![small(told, Tone::Faint)])
}

fn details(app: &Disks, disk: &Disk, part: &Part) -> View {
    let is_kept = part.is_of_the_machine()
        || part.is_read_only
        || app.is_busy(disk)
        || app.move_left_on(disk).is_some();
    let does = |deed: Deed| Message::Begins(Box::new(Errand::Does(deed)));
    let asks = |asks: Asks| Message::Asks(Box::new(asks));

    let mut buttons = Vec::new();

    match &part.holds {
        _ if app.move_left_on(disk).is_some() => {}

        Holds::Locked => buttons.push(main_button(
            Some(Icon::Unlocked),
            words::unlock(),
            Some(asks(Asks::Unlocks {
                part: Box::new(part.clone()),
                secret: vde_core::Secret::default(),
                is_wrong: false,
            })),
        )),

        Holds::Files(_) => {
            buttons.push(button(
                Some(Icon::FolderOpen),
                words::open_in_files(),
                Some(Message::OpensInFiles(Box::new(part.clone()))),
            ));

            if !part.at.is_empty() && !is_kept {
                buttons.push(button(
                    None,
                    words::unmount(),
                    Some(does(Deed::Close(Box::new(part.clone())))),
                ));
            }
        }

        _ => {}
    }

    if part.is_encrypted && part.holds != Holds::Locked && !is_kept {
        buttons.push(button(
            Some(Icon::Lock),
            words::lock_it(),
            Some(does(Deed::Lock(Box::new(part.clone())))),
        ));
    }

    if !is_kept && !matches!(part.holds, Holds::More(_)) {
        buttons.push(dangerous(
            "formats",
            words::format_ellipsis(),
            Some(asks(Asks::Fills(Filling::of(
                Place::Part(Box::new(part.clone())),
                &app.seen,
            )))),
        ));
    }

    let menu = menu_of(app, disk, part, is_kept);

    if !menu.is_empty() {
        buttons.push(more(words::more(), menu));
    }

    let number = part
        .number
        .map(|number| small(words::part_number(number), Tone::Faint));
    let head = with_its_buttons(
        app,
        ("details-head", 48.0, 110.0),
        [
            Some(icon(
                if part.is_encrypted {
                    lock_of(part)
                } else {
                    Icon::Drive
                },
                18.0,
                Tone::Plain,
            )),
            Some(text(part_called(part), Size::Plain, Tone::Plain, true)),
            number,
            Some(Element::Spread),
        ]
        .into_iter()
        .flatten()
        .collect(),
        buttons,
    );

    let mut rows = vec![head];

    if let Some((used, whole)) = app.seen.used.get(&part.device) {
        rows.push(told_row(
            "used",
            words::space_used(),
            vec![
                rail(
                    Some(120.0),
                    *used as f32 / (*whole).max(1) as f32,
                    Tone::Accent,
                ),
                Element::text(words::done_of(sized(*used), sized(*whole))),
            ],
        ));
    }

    rows.push(told_row(
        "holds",
        words::format(),
        vec![Element::toned(holds_told(part), Tone::Faint)],
    ));

    if matches!(part.holds, Holds::Files(_)) {
        let at = part.at.first().map_or_else(
            || words::not_mounted().to_owned(),
            |at| at.display().to_string(),
        );

        rows.push(told_row(
            "at",
            words::mounted_at(),
            vec![Element::toned(at, Tone::Faint)],
        ));
    }

    rows.push(told_row(
        "device",
        words::device(),
        vec![Element::toned(
            part.device.display().to_string(),
            Tone::Faint,
        )],
    ));

    if matches!(part.holds, Holds::Files(_))
        && part.can_begin_with_the_machine()
        && !part.is_of_the_machine()
        && !disk.is_plugged_in
    {
        let is_on = part.begins.as_ref().is_some_and(|begins| begins.is_on);

        rows.push(
            Area {
                around: (14.0, 0.0),
                ..Area::of(
                    "begins",
                    Element::setting(
                        words::begins_at_start(),
                        "",
                        if app.turns_what_begins_at_start(disk, part, !is_on) {
                            Setting::Turning {
                                is_on: !is_on,
                                turned: does(Deed::BeginsAtStart(Box::new(part.clone()), !is_on)),
                            }
                        } else {
                            Setting::Switch {
                                is_on,
                                turned: does(Deed::BeginsAtStart(Box::new(part.clone()), !is_on)),
                            }
                        },
                        None,
                    ),
                )
            }
            .into(),
        );
    }

    card("details", rows)
}

fn menu_of(app: &Disks, disk: &Disk, part: &Part, is_kept: bool) -> Vec<Vec<Entry<Message>>> {
    let does = |deed: Deed| Message::Begins(Box::new(Errand::Does(deed)));
    let asks = |asks: Asks| Message::Asks(Box::new(asks));
    let entry = |icon, text: &str, means: Message| Entry {
        text: text.to_owned(),
        about: String::new(),
        chords: Vec::new(),
        marked: None,
        icon,
        means,
    };
    let format = match &part.holds {
        Holds::Files(format) => app.seen.abilities.of(format),
        _ => None,
    };
    let is_closed = part.at.is_empty();
    let mut groups: Vec<Vec<Entry<Message>>> = vec![Vec::new(), Vec::new(), Vec::new()];

    if app.is_busy(disk) || part.is_read_only || app.move_left_on(disk).is_some() {
        return Vec::new();
    }

    if let Some(resizing) =
        Resizing::of(part, &app.seen).filter(|_| part.number.is_some() && !part.is_of_the_machine())
    {
        groups[0].push(entry(
            Icon::Sliders,
            words::resize_ellipsis(),
            asks(Asks::Resizes(resizing)),
        ));
    }

    let reads_at = app.speed_of(disk).and_then(|speed| speed.reads_at());

    if let Some(moving) = Moving::of(disk, part, reads_at) {
        groups[0].push(entry(
            Icon::Arrow,
            words::move_ellipsis(),
            asks(Asks::Moves(moving)),
        ));
    }

    if format.is_some() {
        groups[0].push(entry(
            Icon::Pencil,
            words::rename_ellipsis(),
            asks(Asks::Names {
                part: Box::new(part.clone()),
                name: part.label.clone(),
            }),
        ));
    }

    if part.is_encrypted {
        groups[0].push(entry(
            Icon::Lock,
            words::change_passphrase_ellipsis(),
            asks(Asks::ChangesPassphrase {
                part: Box::new(part.clone()),
                old: vde_core::Secret::default(),
                new: Default::default(),
            }),
        ));
    }

    if is_closed && !is_kept {
        if format.is_some_and(|format| format.is_checked) {
            groups[1].push(entry(
                Icon::Look,
                words::check_the_files(),
                does(Deed::Check(Box::new(part.clone()))),
            ));
        }

        if format.is_some_and(|format| format.is_mended) {
            groups[1].push(entry(
                Icon::Settings,
                words::mend_the_files(),
                does(Deed::Mend(Box::new(part.clone()))),
            ));
        }
    }

    if !is_kept {
        groups[1].push(entry(
            Icon::Save,
            words::save_part_image(),
            Message::SavesAnImage(Box::new(Source::Part(Box::new(part.clone())))),
        ));
    }

    if !is_kept && part.number.is_some() {
        groups[2].push(entry(
            Icon::Trash,
            words::remove_part(),
            asks(Asks::Erases(Erasing {
                what: Erase::Part(Box::new(part.clone())),
                typed: String::new(),
            })),
        ));
    }

    groups.retain(|group| !group.is_empty());
    groups
}

fn unused(app: &Disks, disk: &Disk, free: Free) -> View {
    let can_be_made = disk.table.is_some()
        && !disk.is_read_only
        && !app.is_busy(disk)
        && app.move_left_on(disk).is_none();
    let makes = can_be_made.then(|| {
        Message::Asks(Box::new(Asks::Fills(Filling::of(
            Place::Free(Box::new(disk.clone()), free),
            &app.seen,
        ))))
    });

    card(
        "details",
        vec![
            row_of_a_card(
                "details-head",
                48.0,
                vec![
                    icon(Icon::Drive, 18.0, Tone::Faint),
                    text(words::unused_space(), Size::Plain, Tone::Plain, true),
                    Element::Spread,
                    main_button(Some(Icon::Plus), words::new_part_ellipsis(), makes),
                ],
            ),
            told_row(
                "size",
                words::size(),
                vec![Element::toned(sized(free.size), Tone::Faint)],
            ),
        ],
    )
}

fn told_row(key: &str, name: &str, end: Vec<View>) -> View {
    row_of_a_card(
        key,
        36.0,
        [Element::text(name), Element::Spread]
            .into_iter()
            .chain(end)
            .collect(),
    )
}

fn summary(app: &Disks, disk: &Disk) -> View {
    const SIDE_BY_SIDE_FROM: f32 = 380.0;

    let half = |key: &str, name: &str, link: &str, told: View, about: String| {
        Area {
            ground: Ground::Card,
            around: (14.0, 12.0),
            means: Some(Message::Goes(Page::Health)),
            ..Area::of(
                key,
                Element::close(vec![
                    Element::row(vec![
                        small(name, Tone::Faint),
                        Element::Spread,
                        small(format!("{link} \u{203a}"), Tone::Accent),
                    ]),
                    told,
                    small(about, Tone::Faint),
                ]),
            )
        }
        .into()
    };

    let health = app.verdict(disk).map(|verdict| {
        let (told, tone) = verdict_told(verdict);
        let left = app
            .readings_of(disk)
            .and_then(|readings| readings.life_used)
            .map(|used| words::life_left(u32::from(100_u8.saturating_sub(used))));
        let about = left
            .into_iter()
            .chain(
                disk.health
                    .as_ref()
                    .and_then(|health| health.warmth)
                    .map(warmth_told),
            )
            .collect::<Vec<_>>()
            .join(" \u{b7} ");

        half(
            "health",
            words::drive_health(),
            words::view_numbers(),
            text(told, Size::Plain, tone, true),
            about,
        )
    });
    let speed = app
        .speed_of(disk)
        .and_then(|speed| speed.reads_at())
        .map_or_else(|| words::not_measured().to_owned(), speed_told);
    let speed = half(
        "speed",
        words::speed(),
        words::measure(),
        text(speed, Size::Plain, Tone::Plain, true),
        app.speed_of(disk)
            .and_then(|speed| speed.writes_at)
            .map_or_else(
                || words::reading().to_owned(),
                |writes| {
                    format!(
                        "{} \u{b7} {} {}",
                        words::reading(),
                        words::writing(),
                        speed_told(writes)
                    )
                },
            ),
    );

    let way = if app.room() / app.text_share >= SIDE_BY_SIDE_FROM {
        Way::Across
    } else {
        Way::Down
    };

    Element::Several(way, health.into_iter().chain([speed]).collect())
}

fn images(app: &Disks, disk: &Disk) -> View {
    let is_free = !app.is_busy(disk) && !disk.is_of_the_machine();
    let is_an_image = matches!(disk.kind, Kind::Image(_));

    let saves = (is_free && !is_an_image)
        .then(|| Message::SavesAnImage(Box::new(Source::Disk(Box::new(disk.clone())))));
    let writes = (is_free && !is_an_image && !disk.is_read_only)
        .then(|| Message::WritesAnImage(Box::new(disk.clone())));

    let about = if disk.is_of_the_machine() {
        words::images_not_of_the_machine()
    } else {
        words::images_about()
    };
    let told = Element::close(vec![
        text(words::drive_images(), Size::Plain, Tone::Plain, true),
        prose(about, Size::Small, Tone::Faint),
    ]);

    card(
        "images",
        vec![with_its_buttons(
            app,
            ("images-row", 52.0, 190.0),
            vec![
                icon(Icon::Save, 18.0, Tone::Faint),
                fill("images-told", told),
            ],
            vec![
                button(Some(Icon::Fetch), words::save_an_image(), saves),
                button(Some(Icon::Upload), words::write_an_image(), writes),
            ],
        )],
    )
}

fn with_its_buttons(
    app: &Disks,
    (key, least, for_the_words): (&str, f32, f32),
    told: Vec<View>,
    buttons: Vec<View>,
) -> View {
    const FOR_A_BUTTON: f32 = 85.0;

    let needed = for_the_words + FOR_A_BUTTON * buttons.len() as f32;

    if app.room() / app.text_share >= needed {
        return row_of_a_card(key, least, told.into_iter().chain(buttons).collect());
    }

    let below = Element::row([Element::Spread].into_iter().chain(buttons).collect());

    Area {
        around: (14.0, 8.0),
        ..Area::of(key, Element::column(vec![Element::row(told), below]))
    }
    .into()
}

pub fn shown_pieces(pieces: &[Piece]) -> Vec<&Piece> {
    pieces
        .iter()
        .flat_map(|piece| match piece {
            Piece::Part(part) => match &part.holds {
                Holds::More(inner) => shown_pieces(inner),
                _ => vec![piece],
            },
            Piece::Free(_) => vec![piece],
        })
        .collect()
}

fn lock_of(part: &Part) -> Icon {
    if part.holds == Holds::Locked {
        Icon::Lock
    } else {
        Icon::Unlocked
    }
}

pub fn start_of(piece: &Piece) -> u64 {
    match piece {
        Piece::Free(free) => free.start,
        Piece::Part(part) => part.start,
    }
}

fn size_of_a(piece: &Piece) -> u64 {
    match piece {
        Piece::Free(free) => free.size,
        Piece::Part(part) => part.size,
    }
}
