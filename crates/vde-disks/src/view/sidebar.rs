use vde_drives::{Deed, Disk, Verdict};
use vde_toolkit::{
    Area, Element, Ground, Tone, Way, Wide,
    widgets::{Icon, Size},
};
use vde_words::sized;

use super::{FOLDED, SIDEBAR, is_folded};
use crate::{
    app::{Disks, Message},
    bench::Errand,
    naming::{kind_of, sign_of, verdict_told, warmth_told},
    parts::{View, fill, icon, line, rail, small, snug, text},
    words,
};

pub fn view(app: &Disks) -> View {
    let is_folded = is_folded(app.width);
    let mut list = Vec::new();

    for (heading, is_plugged_in) in [(words::built_in(), false), (words::plugged_in(), true)] {
        let disks: Vec<&Disk> = app
            .seen
            .disks
            .iter()
            .filter(|disk| disk.is_plugged_in == is_plugged_in)
            .collect();

        if disks.is_empty() {
            continue;
        }

        if !is_folded {
            list.push(
                Area {
                    around: (12.0, 0.0),
                    least: 28.0,
                    ..Area::of(format!("heading:{is_plugged_in}"), Element::label(heading))
                }
                .into(),
            );
        } else if !list.is_empty() {
            list.push(line());
        }

        list.extend(disks.into_iter().map(|disk| row(app, disk, is_folded)));
        list.push(Element::gap(6.0));
    }

    let opens = Area {
        around: (if is_folded { 10.0 } else { 12.0 }, 0.0),
        least: 34.0,
        means: Some(Message::OpensAnImage),
        told: Some(words::open_an_image().to_owned()),
        ..Area::of(
            "opens-an-image",
            if is_folded {
                Element::middle(icon(Icon::Save, 18.0, Tone::Faint))
            } else {
                Element::row(vec![
                    icon(Icon::Save, 18.0, Tone::Faint),
                    Element::toned(words::open_an_image(), Tone::Faint),
                ])
            },
        )
    };
    let column = vec![
        Element::scrolled("sidebar", Element::Several(Way::Close, list)),
        Element::gap(6.0),
        line(),
        Element::gap(6.0),
        opens.into(),
    ];

    Area {
        ground: Ground::Bar,
        wide: Wide::Fixed(if is_folded {
            FOLDED
        } else {
            app.grown(SIDEBAR)
        }),
        around: (8.0, 10.0),
        ..Area::of(
            "sidebar-ground",
            Element::with_one_mark("disks", Element::stacked(column)),
        )
    }
    .into()
}

fn row(app: &Disks, disk: &Disk, is_folded: bool) -> View {
    let is_chosen = app.disk().is_some_and(|chosen| chosen.id() == disk.id());
    let (tone, quiet) = if is_chosen {
        (Tone::Accent, Tone::Accent)
    } else {
        (Tone::Plain, Tone::Faint)
    };
    let sign = icon(sign_of(disk), 18.0, tone);

    let inner = if is_folded {
        Element::middle(sign)
    } else {
        let end = if disk.is_plugged_in && !app.is_busy(disk) {
            Element::from(Area {
                wide: Wide::Fixed(20.0),
                around: (2.0, 2.0),
                means: Some(Message::Begins(Box::new(Errand::Does(
                    if app.is_an_image(disk) {
                        Deed::CloseTheImage(Box::new(disk.clone()))
                    } else {
                        Deed::TakeOut(Box::new(disk.clone()))
                    },
                )))),
                ..Area::of(
                    format!("eject:{}", disk.id()),
                    icon(Icon::Eject, 16.0, quiet),
                )
            })
            .told(words::take_out())
        } else {
            small(sized(disk.size), quiet)
        };
        let health = disk.health.as_ref();
        let verdict = app.verdict(disk);
        let about = match verdict {
            Some(verdict) if verdict != Verdict::Good => {
                let (told, tone) = verdict_told(verdict);

                small(told, tone)
            }

            _ => small(kind_of(disk), quiet),
        };
        let warmth = health
            .and_then(|health| health.warmth)
            .map(|warmth| small(warmth_told(warmth), quiet));
        let used = app.used_of(disk);

        let mut lines = vec![
            Element::row(vec![
                fill(
                    format!("name:{}", disk.id()),
                    text(&disk.name, Size::Plain, tone, true),
                ),
                snug(format!("end:{}", disk.id()), end),
            ]),
            Element::row(
                [Some(fill(format!("about:{}", disk.id()), about)), warmth]
                    .into_iter()
                    .flatten()
                    .collect(),
            ),
        ];

        lines.extend(used.map(|(used, whole)| {
            Element::stacked(vec![
                Element::gap(3.0),
                rail(None, used as f32 / whole.max(1) as f32, quiet),
            ])
        }));

        Element::row(vec![
            sign,
            fill(
                format!("lines:{}", disk.id()),
                Element::Several(Way::Flush, lines),
            ),
        ])
    };

    Area {
        around: (if is_folded { 10.0 } else { 12.0 }, 8.0),
        least: if is_folded { 40.0 } else { 52.0 },
        is_chosen,
        means: Some(Message::Chooses(disk.id().to_owned())),
        told: Some(disk.name.clone()),
        ..Area::of(format!("disk:{}", disk.id()), inner)
    }
    .into()
}
