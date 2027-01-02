use std::{path::PathBuf, rc::Rc};

use vde_toolkit::{
    Area, Drawn, Element, Room, Tone, Way,
    widgets::{Icon, Rect, Sketch},
};
use vde_work::name_of;

use super::{picture_of, small, stretched};
use crate::{
    app::{ArchiveApp, Message},
    words,
    worker::Lying,
};

const AROUND_A_ROW: f32 = 8.0;
const BEFORE_A_NAME: u16 = 10;
const SIDE: u32 = 18;
const THICK: f32 = 3.0;

pub(super) struct Fresh {
    pub names: Vec<(String, bool)>,
    pub others: usize,
    pub told: String,
    pub share: Option<f32>,
}

pub(super) fn inset(inner: Element<Message>) -> Element<Message> {
    const AS_THE_TITLE: f32 = 6.0;

    Element::around(AS_THE_TITLE, 0.0, inner)
}

pub(super) fn title(text: &str) -> Element<Message> {
    titled(Element::heading(text))
}

pub(super) fn titled(inner: Element<Message>) -> Element<Message> {
    const TALL: f32 = 34.0;
    const BELOW: f32 = 4.0;

    inset(Element::with_room(
        Room {
            below: BELOW,
            ..Room::default()
        },
        level("title of the pane", TALL, inner),
    ))
}

pub(super) fn level(key: &str, tall: f32, inner: Element<Message>) -> Element<Message> {
    Element::from(Area {
        least: tall,
        ..Area::of(key, inner)
    })
}

pub(super) fn what_lies_there(app: &ArchiveApp, fresh: &Fresh) -> Vec<Element<Message>> {
    const BELOW_WHAT_GOES_ON: f32 = 7.0;

    let first = fresh.names.first().map_or("", |(name, _)| name.as_str());
    let (before, after) = app
        .seen_there()
        .map(|there| there.beside(first))
        .unwrap_or_default();
    let is_another = |lying: &&Lying| !fresh.names.iter().any(|(name, _)| *name == lying.name);
    let neighbour = |lying: &Lying| neighbour(app, lying);

    let coming = fresh.names.iter().enumerate().map(|(place, name)| {
        let told = if place == 0 { fresh.told.as_str() } else { "" };
        let share = fresh.share.filter(|_| place == 0);

        let row = coming(app, name, told, share);

        match share {
            Some(_) => Element::with_room(
                Room {
                    below: BELOW_WHAT_GOES_ON,
                    ..Room::default()
                },
                row,
            ),
            None => row,
        }
    });
    let others = (fresh.others > 0).then(|| {
        Element::from(Area {
            around: (AROUND_A_ROW, 0.0),
            least: 26.0,
            ..Area::of(
                "others that come",
                small(words::others(fresh.others as u64), Tone::Accent),
            )
        })
    });

    before
        .iter()
        .filter(is_another)
        .map(neighbour)
        .chain(coming)
        .chain(others)
        .chain(after.iter().filter(is_another).map(neighbour))
        .collect()
}

fn neighbour(app: &ArchiveApp, lying: &Lying) -> Element<Message> {
    const TALL: f32 = 30.0;

    Element::from(Area {
        around: (AROUND_A_ROW, 0.0),
        least: TALL,
        ..Area::of(
            format!("lies there {}", lying.name),
            Element::apart(
                BEFORE_A_NAME,
                vec![
                    picture_of(app, &lying.kind, SIDE),
                    stretched(
                        &format!("name there {}", lying.name),
                        Element::text(lying.name.as_str()),
                    ),
                ],
            ),
        )
    })
    .off()
}

fn coming(
    app: &ArchiveApp,
    (name, is_folder): &(String, bool),
    told: &str,
    share: Option<f32>,
) -> Element<Message> {
    const TALL: f32 = 32.0;
    const ABOVE_A_RAIL: f32 = 31.0;
    const BELOW_A_RAIL: f32 = 2.0;

    let kind = if *is_folder {
        vde_programs::FOLDER
    } else {
        app.kinds.of_a_name(name).unwrap_or("text/plain")
    };
    let named = Element::apart(
        BEFORE_A_NAME,
        vec![
            picture_of(app, kind, SIDE),
            stretched(
                &format!("name of {name}"),
                Element::toned(name.as_str(), Tone::Accent),
            ),
            small(told, Tone::Accent),
        ],
    );

    let inner = match share {
        None => named,
        Some(share) => Element::Several(
            Way::Flush,
            vec![
                level("comes there with its share", ABOVE_A_RAIL, named),
                Element::with_room(
                    Room {
                        before: SIDE as f32 + f32::from(BEFORE_A_NAME),
                        below: BELOW_A_RAIL,
                        ..Room::default()
                    },
                    rail(name, share),
                ),
            ],
        ),
    };

    Element::from(Area {
        around: (AROUND_A_ROW, 0.0),
        least: TALL,
        is_chosen: true,
        ..Area::of(format!("comes there {name}"), inner)
    })
}

pub(super) fn rail(name: &str, share: f32) -> Element<Message> {
    Element::Progress(share).as_tall(THICK).called(name)
}

pub(super) fn rail_of_a_drive(used: f32, needed: f32) -> Element<Message> {
    drawn_rail(move |rect, on| {
        let (faint, accent, danger) = (on.wear.faint, on.wear.accent, on.wear.danger);

        let colour = if used + needed > 1.0 { danger } else { accent };
        let coming = part_of(rect, used, needed.min(1.0 - used));
        let least = on.of(4.0).round();

        let wide = if needed > 0.0 {
            coming.width.max(least)
        } else {
            0.0
        };

        let coming = Rect {
            x: coming.x.min(rect.right() - wide),
            width: wide,
            ..coming
        };

        on.fill(part_of(rect, 0.0, used), faint, rect.height / 2.0);

        if wide > 0.0 {
            on.fill(coming, colour, 0.0);
        }
    })
}

fn drawn_rail(fills: impl Fn(Rect, &mut Sketch<'_>) + 'static) -> Element<Message> {
    const RAIL: f32 = 0.14;

    Element::Drawn(Drawn {
        wide: None,
        tall: THICK,
        draw: Rc::new(move |rect, on| {
            let rect = Rect {
                y: rect.y.round(),
                height: rect.height.round().max(1.0),
                ..rect
            };
            let text = on.wear.text;

            on.faded(rect, text, RAIL, rect.height / 2.0);
            fills(rect, on);
        }),
    })
}

fn part_of(rect: Rect, from: f32, share: f32) -> Rect {
    let left = (rect.x + rect.width * from.clamp(0.0, 1.0)).round();

    Rect {
        x: left,
        width: (rect.width * share.clamp(0.0, 1.0)).round(),
        ..rect
    }
}

pub(super) fn fact(name: &str, value: String) -> Element<Message> {
    const NAMES: f32 = 96.0;
    const TALL: f32 = 32.0;

    Element::apart(
        16,
        vec![
            super::fixed(
                &format!("fact {name}"),
                NAMES,
                Element::toned(name, Tone::Faint),
            ),
            stretched(&format!("told {name}"), Element::text(value)),
        ],
    )
    .as_tall(TALL)
}

pub(super) fn names_of(app: &ArchiveApp, results: &[PathBuf]) -> Vec<(String, bool)> {
    const MOST_NAMED: usize = 3;

    results
        .iter()
        .take(MOST_NAMED)
        .map(|path| {
            let name = name_of(path);
            let is_folder = app
                .seen_there()
                .and_then(|there| there.find(&name))
                .is_none_or(|lying| lying.is_folder);

            (name, is_folder)
        })
        .collect()
}

pub(super) fn glyph(icon: Icon, tone: Tone) -> Element<Message> {
    const SIDE: f32 = 16.0;

    Element::Drawn(Drawn {
        wide: Some(SIDE),
        tall: SIDE,
        draw: Rc::new(move |rect, on| {
            let wear = on.wear;
            let ink = match tone {
                Tone::Plain => wear.text,
                Tone::Faint => wear.faint,
                Tone::Accent => wear.accent_ink,
                Tone::Danger => wear.danger,
                Tone::Warning => wear.warning,
                Tone::Success => wear.success,
            };

            on.icon_within(rect, SIDE, icon, ink, wear.bar);
        }),
    })
}
