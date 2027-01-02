use std::rc::Rc;

use vde_toolkit::{
    Area, Drawn, Element, Ground, Leaf, Tone, Wide,
    widgets::{Icon, Ink, Rect},
};

use super::parts::{View, colour_of};
use crate::{
    app::{FetchApp, Message, Place},
    words,
};

const WIDE: f32 = 196.0;
const ROW: f32 = 34.0;
const INSIDE: f32 = 10.0;

pub fn view(app: &FetchApp) -> View {
    const AROUND: (f32, f32) = (8.0, 8.0);

    let all = vec![
        Element::scrolled("places", Element::stacked(places(app))),
        limits(app),
    ];

    Area {
        ground: Ground::Bar,
        wide: Wide::Fixed(WIDE),
        around: AROUND,
        ..Area::of(
            "sidebar",
            Element::with_one_mark("places", Element::stacked(all)),
        )
    }
    .into()
}

pub fn in_a_leaf(app: &FetchApp) -> Leaf<Message> {
    const AROUND: f32 = 5.0;
    const TALLEST: f32 = 520.0;

    let mut all = places(app);

    all.extend([Element::gap(4.0), limits(app)]);

    Leaf {
        view: Element::stacked(vec![Element::around(AROUND, AROUND, Element::stacked(all))]),
        wide: WIDE + 2.0 * AROUND,
        tallest: TALLEST,
    }
}

fn places(app: &FetchApp) -> Vec<View> {
    let counts = &app.counts;
    let mut all: Vec<View> = [
        (Icon::Fetch, words::all(), Place::All, 0),
        (
            Icon::Play,
            words::downloading(),
            Place::Downloading,
            counts.downloading,
        ),
        (
            Icon::Pause,
            words::waiting(),
            Place::Waiting,
            counts.waiting,
        ),
        (
            Icon::Check,
            words::finished(),
            Place::Finished,
            counts.finished,
        ),
        (Icon::Trouble, words::failed(), Place::Failed, counts.failed),
    ]
    .into_iter()
    .map(|(icon, name, place, count)| a_place(app, (icon, name), place, count))
    .collect();

    if !counts.folders.is_empty() {
        all.push(Element::gap(8.0));
        all.push(heading(words::folders()));
        all.extend(counts.folders.iter().map(|saved| {
            let place = Place::Folder(saved.folder.clone());

            a_place(app, (saved.icon, &saved.name), place, 0)
        }));
    }

    all
}

fn limits(app: &FetchApp) -> View {
    a_place(app, (Icon::Gauge, words::speed_limits()), Place::Limits, 0)
}

fn heading(name: &str) -> View {
    Area {
        around: (INSIDE, 0.0),
        least: 32.0,
        ..Area::of(format!("heading {name}"), Element::label(name))
    }
    .into()
}

fn a_place(app: &FetchApp, (icon, name): (Icon, &str), place: Place, count: usize) -> View {
    let is_chosen = app.place == place;
    let (shown, told) = (
        name.to_owned(),
        if count > 0 {
            count.to_string()
        } else {
            String::new()
        },
    );
    let spoken = format!("{name} {told}");

    let inner = Element::Drawn(Drawn {
        wide: None,
        tall: ROW,
        draw: Rc::new(move |rect, on| {
            const SIDE: f32 = 16.0;
            const AFTER: f32 = 12.0;

            let quiet = if is_chosen { Tone::Accent } else { Tone::Faint };
            let first = if is_chosen { Tone::Accent } else { Tone::Plain };
            let behind = on.wear.bar;
            let side = on.of(SIDE);
            let sign = Rect {
                width: side,
                ..rect
            };

            on.icon_within(sign, SIDE, icon, colour_of(quiet, on.wear), behind);

            let ink = Ink::of(colour_of(quiet, on.wear), behind).small();
            let taken = on.right(rect, &told, ink);
            let left = rect.x + side + on.of(AFTER);

            let name = Rect {
                x: left,
                width: (rect.right() - left - taken).max(0.0),
                ..rect
            };
            let ink = Ink::of(colour_of(first, on.wear), behind).bold_if(is_chosen);

            on.left(name, &shown, ink);
        }),
    });

    Area {
        around: (INSIDE, 0.0),
        least: ROW,
        is_chosen,
        means: Some(Message::Goes(place.clone())),
        ..Area::of(
            format!("place {}", place.key()),
            inner.spoken(spoken.trim()),
        )
    }
    .into()
}
