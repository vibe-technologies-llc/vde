use std::rc::Rc;

use vde_toolkit::{
    Area, Drawn, Element, Room, Tone, Way,
    page_head::{WITHIN_A_SIDE, side},
    soft_graph::{Curve, Kept, SoftGraph, draw},
    widgets::{Icon, Rect, Size},
};
use vde_words::sized;

use super::{
    graph::scale_for,
    name_of_a_group,
    parts::{View, colour_of, draw_a_rail, fill, icon, line, small, text},
    search,
};
use crate::{
    app::{FetchApp, Group, Message, Place},
    words,
};

const WIDE: f32 = 232.0;
const FOLDED: f32 = 56.0;
const ROW: f32 = 34.0;
const BESIDE: f32 = 11.0;
const BESIDE_A_SIGN: u16 = 12;

pub fn wide(app: &FetchApp) -> f32 {
    const MOST_GROWN: f32 = 1.3;

    if app.is_narrow() {
        FOLDED
    } else {
        WIDE * app.grown().min(MOST_GROWN)
    }
}

pub fn view(app: &FetchApp) -> View {
    let is_folded = app.is_narrow();
    let above = if is_folded {
        Element::middle(
            Element::bar_button(Icon::Search, Some(Message::Search))
                .told(words::search_downloads()),
        )
    } else {
        Element::Typing(search(app))
    };

    let mut all = vec![Element::scrolled(
        "places",
        Element::Several(Way::Close, places(app, is_folded)),
    )];

    if !is_folded {
        all.extend(room_left(app));
    }

    side(
        (wide(app), if is_folded { 6.0 } else { WITHIN_A_SIDE }),
        above,
        Element::with_one_mark("places", Element::stacked(all)),
    )
}

fn places(app: &FetchApp, is_folded: bool) -> Vec<View> {
    let mut all = vec![a_place(
        app,
        (Icon::Fetch, words::all_downloads()),
        Place::All,
        None,
    )];

    let groups = [
        (Icon::Play, Group::Downloading),
        (Icon::Hourglass, Group::Waiting),
        (Icon::Trouble, Group::Failed),
        (Icon::Check, Group::Finished),
    ];

    all.extend(groups.into_iter().map(|(icon, group)| {
        let count = app.counts.of_a_group(group);
        let told =
            (count > 0 && group != Group::Finished).then(|| (count.to_string(), group_tone(group)));

        a_place(app, (icon, name_of_a_group(group)), Place::Of(group), told)
    }));
    all.push(speed(app, is_folded));

    if !app.counts.folders.is_empty() {
        all.push(if is_folded {
            Element::around(6.0, 6.0, line())
        } else {
            Element::with_room(
                Room {
                    before: BESIDE,
                    after: BESIDE,
                    above: 11.0,
                    below: 4.0,
                },
                Element::label(words::folders()),
            )
        });
        all.extend(app.counts.folders.iter().map(|saved| {
            let place = Place::Folder(saved.folder.clone());

            a_place(app, (saved.icon, &saved.name), place, None)
        }));
    }

    all
}

fn curved(graph: SoftGraph, (wide, tall): (Option<f32>, f32), kept: Kept) -> View {
    Element::Drawn(Drawn {
        wide,
        tall,
        draw: Rc::new(move |rect, on| {
            if graph.curve.highest() > 0.0 {
                draw(&graph, rect, &kept, on);
                return;
            }

            let (accent, thin) = (on.wear.accent, on.thin());

            on.fill(
                Rect {
                    y: rect.bottom() - thin,
                    height: thin,
                    ..rect
                },
                accent,
                0.0,
            );
        }),
    })
}

const fn group_tone(group: Group) -> Tone {
    match group {
        Group::Failed => Tone::Warning,
        _ => Tone::Faint,
    }
}

fn speed(app: &FetchApp, is_folded: bool) -> View {
    const WIDE_GRAPH: f32 = 46.0;
    const TALL_GRAPH: f32 = 26.0;
    const TALL_WHEN_FOLDED: f32 = 20.0;

    let is_chosen = app.place == Place::Speed;
    let is_loading = app.told.is_loading();

    let last = app.told.lately.len().saturating_sub(1).max(1) as f32;
    let curve = if is_loading && app.told.lately.len() > 1 {
        Curve::through(
            app.told
                .lately
                .iter()
                .enumerate()
                .map(|(at, pace)| (at as f32 / last, pace.down as f32)),
        )
    } else {
        Curve::through([(0.0, 0.0), (1.0, 0.0)])
    };
    let graph = SoftGraph {
        most: scale_for(curve.highest()),
        curve,
        ..SoftGraph::default()
    };

    let told = (app.told.speed > 0).then(|| words::by_second(sized(app.told.speed)));
    let hint = match &told {
        Some(told) => format!("{} \u{b7} {told}", words::speed()),
        None => words::speed().to_owned(),
    };

    let inner = if is_folded {
        curved(graph, (None, TALL_WHEN_FOLDED), app.graphs.small.clone())
    } else {
        let mut row = vec![
            curved(
                graph,
                (Some(WIDE_GRAPH), TALL_GRAPH),
                app.graphs.small.clone(),
            ),
            fill(
                "name of the speed",
                text(words::speed(), Size::Plain, tone_of(is_chosen), false),
            ),
        ];

        row.extend(told.map(|told| small(told, tone_of_a_sign(is_chosen))));
        Element::apart(BESIDE_A_SIGN, row)
    };

    Area {
        around: (if is_folded { 3.0 } else { BESIDE }, 4.0),
        least: if is_folded { ROW } else { 44.0 },
        is_chosen,
        means: Some(Message::Goes(Place::Speed)),
        told: is_folded.then_some(hint),
        ..Area::of("place speed", inner)
    }
    .into()
}

fn a_place(
    app: &FetchApp,
    (sign, name): (Icon, &str),
    place: Place,
    told: Option<(String, Tone)>,
) -> View {
    let is_folded = app.is_narrow();
    let is_chosen = app.place == place;
    let hint = match &told {
        Some((told, _)) => format!("{name} \u{b7} {told}"),
        None => name.to_owned(),
    };

    let inner = if is_folded {
        let is_marked = matches!(&told, Some((_, Tone::Warning)));

        Element::middle(marked(sign, tone_of_a_sign(is_chosen), is_marked))
    } else {
        let mut row = vec![
            icon(sign, 18.0, tone_of_a_sign(is_chosen)),
            fill(
                format!("name of {}", place.key()),
                text(name, Size::Plain, tone_of(is_chosen), false),
            ),
        ];

        row.extend(told.map(|(told, tone)| {
            small(
                told,
                if is_chosen && tone != Tone::Warning {
                    Tone::Accent
                } else {
                    tone
                },
            )
        }));
        Element::apart(BESIDE_A_SIGN, row)
    };

    Area {
        around: (if is_folded { 10.0 } else { BESIDE }, 2.0),
        least: ROW,
        is_chosen,
        means: Some(Message::Goes(place.clone())),
        told: is_folded.then_some(hint),
        ..Area::of(format!("place {}", place.key()), inner)
    }
    .into()
}

fn marked(sign: Icon, tone: Tone, is_marked: bool) -> View {
    const SIDE: f32 = 18.0;
    const AROUND_THE_SIGN: f32 = 3.0;
    const DOT: f32 = 7.0;

    Element::Drawn(Drawn {
        wide: Some(SIDE + 2.0 * AROUND_THE_SIGN),
        tall: SIDE + 2.0 * AROUND_THE_SIGN,
        draw: Rc::new(move |rect, on| {
            let wear = *on.wear;
            let dot = on.of(DOT);

            on.icon_within(rect, SIDE, sign, colour_of(tone, &wear), wear.raised);

            if is_marked {
                let at = Rect::new(rect.right() - dot, rect.y + on.of(1.0), dot, dot);

                on.fill(at, wear.warning, dot / 2.0);
            }
        }),
    })
}

fn room_left(app: &FetchApp) -> Option<View> {
    const RAIL: f32 = 12.0;

    let space = app.room.space.filter(|space| space.whole > 0)?;
    let full = 1.0 - space.free as f32 / space.whole as f32;

    let rail = Element::Drawn(Drawn {
        wide: None,
        tall: RAIL,
        draw: Rc::new(move |rect, on| {
            let ink = on.wear.faint;

            draw_a_rail(full, rect, ink, on);
        }),
    });

    Some(Element::stacked(vec![
        Element::gap(8.0),
        Element::around(
            BESIDE,
            0.0,
            Element::stacked(vec![
                small(words::free(sized(space.free)), Tone::Faint),
                rail,
            ]),
        ),
        Element::gap(2.0),
    ]))
}

const fn tone_of(is_chosen: bool) -> Tone {
    if is_chosen { Tone::Accent } else { Tone::Plain }
}

const fn tone_of_a_sign(is_chosen: bool) -> Tone {
    if is_chosen { Tone::Accent } else { Tone::Faint }
}
