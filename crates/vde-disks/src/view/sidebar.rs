use std::rc::Rc;

use vde_drives::{Disk, Verdict};
use vde_toolkit::{
    Area, Element, Room, Tone, Typing, Wide,
    page_head::{WITHIN_A_SIDE, side},
    widgets::{Icon, Size},
};
use vde_words::sized;

use super::{FOLDED, SIDEBAR, strip};
use crate::{
    acts::{OnADrive, menu_of_a_drive},
    app::{Disks, Message, SEARCH},
    bench::Underway,
    naming::{sign_of, verdict_told},
    parts::{View, bar, fill, icon, line, small, snug, text},
    words,
};

const WITHIN_WHEN_FOLDED: f32 = 6.0;
const SIGN: f32 = 18.0;
const BESIDE: f32 = 11.0;
const BELOW_THE_SEARCH: f32 = 12.0;
const BESIDE_A_SIGN: f32 = 9.0;

pub fn view(app: &Disks) -> View {
    let is_folded = app.is_folded();
    let mut list = Vec::new();

    for (heading, is_plugged_in) in [(words::built_in(), false), (words::plugged_in(), true)] {
        let disks: Vec<&Disk> = app
            .listed()
            .filter(|disk| disk.is_plugged_in == is_plugged_in)
            .collect();

        if disks.is_empty() {
            continue;
        }

        if !is_folded {
            list.push(named(heading, list.is_empty()));
        } else if !list.is_empty() {
            list.push(Element::around(4.0, 6.0, line()));
        }

        list.extend(disks.into_iter().map(|disk| row(app, disk, is_folded)));
    }

    if list.is_empty() && !app.sought.trim().is_empty() {
        list.push(Element::around(
            BESIDE,
            12.0,
            Element::toned(words::nothing_found(), Tone::Faint),
        ));
    }

    let inner = Element::stacked(vec![
        Element::scrolled("sidebar", Element::close(list)),
        Element::gap(6.0),
        opens_an_image(is_folded),
    ]);
    let (wide, within, above) = if is_folded {
        (FOLDED, WITHIN_WHEN_FOLDED, seeks())
    } else {
        (app.grown(SIDEBAR), WITHIN_A_SIDE, search(app))
    };

    side(
        (wide, within),
        Element::stacked(vec![
            above,
            Element::gap(BELOW_THE_SEARCH),
            Element::with_one_mark("disks", inner),
        ]),
    )
}

fn named(heading: &str, is_first: bool) -> View {
    Element::with_room(
        Room {
            before: BESIDE,
            after: BESIDE,
            above: if is_first { 2.0 } else { 12.0 },
            below: 4.0,
        },
        Element::label(heading),
    )
}

fn search(app: &Disks) -> View {
    Element::Typing(Typing {
        key: SEARCH.to_owned(),
        text: app.sought.clone(),
        unless_typed: words::drive_or_partition().to_owned(),
        icon: Some(Icon::Search),
        takes_the_keys: false,
        is_wide: true,
        selects: None,
        typed: Rc::new(Message::Searches),
        entered: Some(Message::TakesTheFirstFound),
    })
}

fn seeks() -> View {
    Area {
        around: (BESIDE_A_SIGN, 0.0),
        least: 34.0,
        means: Some(Message::LooksForSomething),
        told: Some(words::drive_or_partition().to_owned()),
        ..Area::of(
            "looks-for-something",
            Element::middle(icon(Icon::Search, 16.0, Tone::Faint)),
        )
    }
    .into()
}

fn opens_an_image(is_folded: bool) -> View {
    let sign = icon(Icon::Save, SIGN, Tone::Faint);
    let (beside, told, inner) = if is_folded {
        (
            BESIDE_A_SIGN,
            Some(words::open_an_image().to_owned()),
            Element::middle(sign),
        )
    } else {
        let words = Element::toned(words::open_an_image(), Tone::Faint);

        (BESIDE, None, Element::apart(10, vec![sign, words]))
    };

    Area {
        around: (beside, 0.0),
        least: 34.0,
        means: Some(Message::OpensAnImage),
        told,
        ..Area::of("opens-an-image", inner)
    }
    .into()
}

fn row(app: &Disks, disk: &Disk, is_folded: bool) -> View {
    const TALL: f32 = 46.0;
    const TALL_WHEN_FOLDED: f32 = 42.0;
    const BETWEEN: f32 = 6.0;

    let is_chosen = app.disk().is_some_and(|chosen| chosen.id() == disk.id());
    let tone = if is_chosen { Tone::Accent } else { Tone::Plain };
    let goes_on = app.underway_on(disk).find_map(Underway::shown_share);

    let inner = if is_folded {
        folded(app, disk, (is_chosen, goes_on))
    } else {
        let lies = goes_on.map_or_else(
            || strip::small(app, disk, is_chosen),
            |share| bar(strip::SMALL, share, Tone::Accent),
        );

        Element::stacked(vec![
            Element::row(vec![
                fill(
                    format!("name:{}", disk.id()),
                    text(&disk.name, Size::Plain, tone, false),
                ),
                snug(
                    format!("end:{}", disk.id()),
                    end_of(app, disk, (is_chosen, goes_on)),
                ),
            ])
            .as_tall(app.as_wide_as_its_text(SIGN)),
            Element::gap(BETWEEN),
            lies,
        ])
    };

    Area {
        around: (if is_folded { 7.0 } else { BESIDE }, 8.0),
        least: if is_folded { TALL_WHEN_FOLDED } else { TALL },
        is_chosen,
        means: Some(Message::Chooses(disk.id().to_owned())),
        menu: Some(menu_of_a_drive(&app.seen, disk, app.is_busy(disk))),
        told: is_folded.then(|| disk.name.clone()),
        ..Area::of(format!("disk:{}", disk.id()), inner)
    }
    .into()
}

fn folded(app: &Disks, disk: &Disk, (is_chosen, goes_on): (bool, Option<f32>)) -> View {
    const FULLNESS: f32 = 4.0;

    let tone = match app.verdict(disk) {
        Some(verdict) if verdict != Verdict::Good => verdict_told(verdict).1,
        _ if is_chosen => Tone::Accent,
        _ => Tone::Faint,
    };
    let used = app
        .used_of(disk)
        .map_or(0.0, |(used, whole)| used as f32 / whole.max(1) as f32);
    let fullness = match goes_on {
        Some(share) => bar(FULLNESS, share, Tone::Accent),
        None if is_chosen => bar(FULLNESS, used, Tone::Accent),
        None => bar(FULLNESS, used, Tone::Faint),
    };

    Element::stacked(vec![
        Element::middle(icon(sign_of(disk), SIGN, tone)),
        Element::gap(4.0),
        fullness,
    ])
}

fn end_of(app: &Disks, disk: &Disk, (is_chosen, goes_on): (bool, Option<f32>)) -> View {
    let quiet = if is_chosen { Tone::Accent } else { Tone::Faint };
    let verdict = app
        .verdict(disk)
        .filter(|verdict| *verdict != Verdict::Good);

    if let Some(share) = goes_on {
        return small(strip::percent(share), Tone::Accent);
    }

    if let Some(verdict) = verdict {
        let (told, tone) = verdict_told(verdict);

        return Element::apart(
            5,
            vec![
                icon(Icon::Warning, 14.0, tone),
                text(told, Size::Plain, tone, false),
            ],
        );
    }

    match OnADrive::of(disk, app.is_busy(disk)).takes_out {
        Some(takes_out) => Element::from(Area {
            wide: Wide::Snug,
            around: (5.0, 5.0),
            means: Some(takes_out),
            told: Some(words::take_out().to_owned()),
            ..Area::of(
                format!("eject:{}", disk.id()),
                icon(Icon::Eject, 15.0, quiet),
            )
        }),

        None => small(sized(disk.size), quiet),
    }
}
