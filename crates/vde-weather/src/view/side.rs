use std::rc::Rc;

use vde_sky::Place;
use vde_toolkit::{
    Area, Element, Ground, Menus, Room as Padding, Tone, Typing, Way, Wide,
    config::WeatherPlace,
    soft_graph::{self, Curve, SoftGraph},
    widgets::{Icon, Ink, Rect, Size},
};
use vde_words::common;

use super::{View, drawn, words_of, wrapping};
use crate::{
    app::{Message, SEARCH, Weather, entry, key_of_a_place, spot_of},
    told::{self, Telling},
    words,
};

pub const SIDE: f32 = 256.0;
pub const FOLDED: f32 = 52.0;
const ROW: f32 = 44.0;
const FOUND_ROW: f32 = 46.0;
const RAIL_ROW: f32 = 46.0;
const AROUND: f32 = 10.0;
const SPARK_WIDE: f32 = 36.0;
const SPARK_TALL: f32 = 26.0;
const SKY_SIGN: f32 = 16.0;
const NAV_SIGN: f32 = 18.0;

struct Told {
    name: String,
    temperature: String,
    sign: Option<Icon>,
    warning_is_high: bool,
    warning_label: Option<String>,
    curve: Option<Curve>,
}

pub fn full(app: &Weather, wide: Option<f32>) -> View {
    let mut list = Vec::new();

    if app.is_searching() {
        list.extend(results(app));
    } else if !app.places.is_empty() {
        list.push(heading(words::places()));

        for (at, place) in app.places.iter().enumerate() {
            list.push(row(app, at, place));
        }
    }

    let field = Element::Typing(Typing {
        key: SEARCH.to_owned(),
        text: app.search.text.clone(),
        unless_typed: words::search_for_a_place().to_owned(),
        icon: Some(Icon::Search),
        takes_the_keys: app.places.is_empty() || app.is_unfolded,
        is_wide: true,
        selects: None,
        typed: Rc::new(Message::Typed),
        entered: Some(Message::Entered),
    });

    let mut all = vec![
        field,
        Element::gap(8.0),
        Element::with_one_mark(
            "places",
            Element::scrolled("side", Element::Several(Way::Close, list)),
        ),
    ];

    all.extend(undo(app));
    all.push(Element::gap(8.0));
    all.push(settings_row(app, false));

    Area {
        ground: Ground::Bar,
        wide: wide.map_or(Wide::Stretched, Wide::Fixed),
        around: (AROUND, AROUND),
        ..Area::of("side-ground", Element::stacked(all))
    }
    .into()
}

pub fn rail(app: &Weather) -> View {
    let list: Vec<View> = app
        .places
        .iter()
        .enumerate()
        .map(|(at, place)| small_row(app, at, place))
        .collect();

    let search = Area {
        around: (0.0, 0.0),
        least: 34.0 * app.text_share,
        means: Some(Message::Seeks),
        told: Some(words::search_for_a_place().to_owned()),
        ..Area::of(
            "rail-search",
            drawn(34.0 * app.text_share, |rect, on| {
                let (ink, behind) = (on.wear.faint, on.wear.bar);

                on.icon_within(rect, SKY_SIGN, Icon::Search, ink, behind);
            }),
        )
    };

    Area {
        ground: Ground::Bar,
        wide: Wide::Fixed(FOLDED),
        around: (6.0, 6.0),
        ..Area::of(
            "side-ground",
            Element::stacked(vec![
                search.into(),
                Element::gap(2.0),
                Element::with_one_mark(
                    "places",
                    Element::scrolled("side", Element::Several(Way::Close, list)),
                ),
                Element::gap(8.0),
                settings_row(app, true),
            ]),
        )
    }
    .into()
}

fn settings_row(app: &Weather, is_rail: bool) -> View {
    let is_chosen = app.own.is_in_front();
    let share = app.text_share;

    let inner = drawn(34.0 * share, move |rect, on| {
        let (ink, sign_ink) = if is_chosen {
            (on.wear.accent_ink, on.wear.accent_ink)
        } else {
            (on.wear.text, on.wear.faint)
        };
        let behind = on.wear.bar;

        if is_rail {
            on.icon_within(rect, NAV_SIGN, Icon::Settings, sign_ink, behind);
            return;
        }

        let side = on.of(NAV_SIGN);

        on.icon(
            Rect::new(
                rect.x,
                rect.y + ((rect.height - side) / 2.0).round(),
                side,
                side,
            ),
            Icon::Settings,
            sign_ink,
            behind,
        );

        let left = rect.x + side + on.of(12.0);

        on.left(
            Rect::new(left, rect.y, (rect.right() - left).max(0.0), rect.height),
            common::settings(),
            Ink::of(ink, behind),
        );
    });

    let row: View = Area {
        around: if is_rail { (0.0, 0.0) } else { (11.0, 0.0) },
        least: 34.0 * share,
        is_chosen,
        means: Some(Message::Own(vde_toolkit::OwnAsked::Open)),
        told: is_rail.then(|| common::settings().to_owned()),
        ..Area::of("side-settings", inner)
    }
    .into();

    row.called(common::settings())
}

fn told_of(app: &Weather, place: &WeatherPlace) -> Told {
    let now = app.now();
    let known = app.known_of(place);

    let Some(forecast) = known.and_then(|known| known.forecast.as_deref()) else {
        return Told {
            name: place.name.clone(),
            temperature: String::new(),
            sign: None,
            warning_is_high: false,
            warning_label: None,
            curve: None,
        };
    };

    let telling: Telling = app.telling_for(forecast);
    let moment = told::moment(forecast, now);
    let hours = told::curve_hours_from(forecast, now);
    let curve = if hours.len() >= 2 {
        let (low, high) = hours
            .iter()
            .fold((f32::MAX, f32::MIN), |(low, high), hour| {
                (low.min(hour.temperature_c), high.max(hour.temperature_c))
            });

        let span = (high - low).max(1.0);
        let last = (hours.len() - 1) as f32;

        Some(Curve::through(hours.iter().enumerate().map(
            |(at, hour)| {
                let share = (hour.temperature_c - low) / span;

                (at as f32 / last, 0.14 + share * 0.72)
            },
        )))
    } else {
        None
    };

    let active = app.active_warnings_of(forecast);
    let (sign, warning_is_high, warning_label) = if let Some(top) = active.first() {
        let label = if active.len() == 1 {
            words::warning_summary(top.event.clone(), top.severity.name())
        } else {
            words::warning_summary_more(
                top.event.clone(),
                (active.len() - 1) as i64,
                top.severity.name(),
            )
        };

        (
            Some(super::warnings::icon_for(top.severity)),
            top.severity.is_high(),
            Some(label),
        )
    } else {
        (Some(super::sign_of(moment.sky, moment.is_day)), false, None)
    };

    Told {
        name: place.name.clone(),
        temperature: telling.temperature(moment.temperature_c),
        sign,
        warning_is_high,
        warning_label,
        curve,
    }
}

fn menu_of(at: usize, count: usize) -> Menus<Message> {
    Rc::new(move || {
        let mut groups = Vec::new();

        if count > 1 {
            groups.push(vec![
                entry(
                    Icon::Above,
                    common::move_up(),
                    "alt+up",
                    Message::Moves(at, -1),
                ),
                entry(
                    Icon::Below,
                    common::move_down(),
                    "alt+down",
                    Message::Moves(at, 1),
                ),
            ]);
        }

        groups.push(vec![entry(
            Icon::Restart,
            words::refresh(),
            "f5",
            Message::Refreshes(Some(at)),
        )]);
        groups.push(vec![entry(
            Icon::Trash,
            words::remove(),
            "delete",
            Message::Removes(at),
        )]);
        groups
    })
}

fn spoken(told: &Told) -> String {
    let mut parts = vec![told.name.as_str()];

    if !told.temperature.is_empty() {
        parts.push(told.temperature.as_str());
    }

    if let Some(warning) = told.warning_label.as_deref() {
        parts.push(warning);
    }

    parts.join(", ")
}

fn row(app: &Weather, at: usize, place: &WeatherPlace) -> View {
    let told = told_of(app, place);
    let is_chosen = at == app.opened && !app.is_searching() && !app.own.is_in_front();
    let said = spoken(&told);
    let share = app.text_share;
    let kept = app.sparkline_of(spot_of(place));
    let count = app.places.len();

    let inner = drawn(ROW * share, move |rect, on| {
        let (ink, sign_ink) = if is_chosen {
            (on.wear.accent_ink, on.wear.accent_ink)
        } else if told.warning_is_high {
            (on.wear.text, on.wear.warning)
        } else {
            (on.wear.text, on.wear.faint)
        };
        let behind = on.wear.bar;
        let between = on.of(12.0);
        let spark_wide = on.of(SPARK_WIDE);
        let spark_tall = on.of(SPARK_TALL);

        if let Some(curve) = &told.curve {
            let spark_rect = Rect::new(
                rect.x,
                rect.y + ((rect.height - spark_tall) / 2.0).round(),
                spark_wide,
                spark_tall,
            );
            let graph = SoftGraph {
                curve: curve.clone(),
                most: 1.0,
                ..SoftGraph::default()
            };

            soft_graph::draw(&graph, spark_rect, &kept, on);
        }

        let temperature_wide = on
            .measure
            .width_as(Size::Plain, true, &told.temperature)
            .ceil()
            .max(on.of(28.0 * share));
        let sign_side = on.of(SKY_SIGN);

        let right_taken = if told.sign.is_some() {
            between + sign_side + between + temperature_wide
        } else {
            0.0
        };

        let left = rect.x + spark_wide + between;
        let name_wide = (rect.right() - left - right_taken).max(0.0);

        on.left(
            Rect::new(left, rect.y, name_wide, rect.height),
            &told.name,
            Ink::of(ink, behind),
        );

        if let Some(sign) = told.sign {
            let sign_x = rect.right() - temperature_wide - between - sign_side;

            on.icon(
                Rect::new(
                    sign_x,
                    rect.y + ((rect.height - sign_side) / 2.0).round(),
                    sign_side,
                    sign_side,
                ),
                sign,
                sign_ink,
                behind,
            );
            on.right(
                Rect::new(
                    rect.right() - temperature_wide,
                    rect.y,
                    temperature_wide,
                    rect.height,
                ),
                &told.temperature,
                Ink::of(ink, behind).bold(),
            );
        }
    });

    let key = key_of_a_place(place);
    let row: View = Area {
        around: (11.0, 0.0),
        least: ROW * share,
        is_chosen,
        means: Some(Message::Opens(at)),
        menu: Some(menu_of(at, count)),
        ..Area::of(key.clone(), inner)
    }
    .into();

    row.called(said).shuffled(key.clone(), move |shuffle| {
        Message::Shuffled(key.clone(), shuffle)
    })
}

fn small_row(app: &Weather, at: usize, place: &WeatherPlace) -> View {
    let told = told_of(app, place);
    let is_chosen = at == app.opened && !app.own.is_in_front();
    let said = spoken(&told);
    let share = app.text_share;
    let key = key_of_a_place(place);
    let hint = said.clone();
    let count = app.places.len();

    let inner = drawn(RAIL_ROW * share, move |rect, on| {
        let (ink, sign_ink) = if is_chosen {
            (on.wear.accent_ink, on.wear.accent_ink)
        } else if told.warning_is_high {
            (on.wear.text, on.wear.warning)
        } else {
            (on.wear.text, on.wear.faint)
        };
        let behind = on.wear.bar;
        let sign_side = on.of(SKY_SIGN);
        let small_tall = on.measure.letters(Size::Small).height;
        let gap = on.of(1.0);

        let total = sign_side + gap + small_tall;
        let top = rect.y + ((rect.height - total) / 2.0).round();

        if let Some(sign) = told.sign {
            on.icon(
                Rect::new(
                    rect.x + ((rect.width - sign_side) / 2.0).round(),
                    top,
                    sign_side,
                    sign_side,
                ),
                sign,
                sign_ink,
                behind,
            );
        }

        on.middle(
            Rect::new(rect.x, top + sign_side + gap, rect.width, small_tall),
            &told.temperature,
            Ink::of(ink, behind).small(),
        );
    });

    let row: View = Area {
        around: (0.0, 0.0),
        least: RAIL_ROW * share,
        is_chosen,
        means: Some(Message::Opens(at)),
        menu: Some(menu_of(at, count)),
        told: Some(hint),
        ..Area::of(key.clone(), inner)
    }
    .into();

    row.called(said).shuffled(key.clone(), move |shuffle| {
        Message::Shuffled(key.clone(), shuffle)
    })
}

fn heading(text: &str) -> View {
    Element::with_room(
        Padding {
            before: 11.0,
            after: 11.0,
            above: 12.0,
            below: 6.0,
        },
        Element::label(text),
    )
}

fn note(text: impl Into<String>) -> View {
    Element::around(11.0, 6.0, wrapping(text, Size::Small, Tone::Faint, false))
}

fn results(app: &Weather) -> Vec<View> {
    let search = &app.search;
    let is_current = search.results_for == search.text.trim();
    let mut all = vec![heading(words::places_found())];

    if let Some(failure) = search.failure.filter(|_| is_current) {
        all.push(note(super::head::title_of(app, failure, None)));
    } else if search.results.is_empty() {
        all.push(note(if is_current {
            words::no_place_called(search.text.trim().to_owned())
        } else {
            words::searching().to_owned()
        }));
    } else {
        for (at, place) in search.results.iter().enumerate() {
            all.push(found(app, at, place));
        }
    }

    all
}

fn begins_with(name: &str, typed: &str) -> usize {
    let mut end = 0;
    let mut letters = name.char_indices();

    for wanted in typed.chars() {
        match letters.next() {
            Some((at, letter)) if letter.to_lowercase().eq(wanted.to_lowercase()) => {
                end = at + letter.len_utf8();
            }

            _ => return 0,
        }
    }

    end
}

fn found(app: &Weather, at: usize, place: &Place) -> View {
    let is_marked = at == app.search.marked;
    let name = place.name.clone();
    let region = place.subtitle().unwrap_or_default();
    let typed = begins_with(&name, app.search.text.trim());
    let said = format!("{name}, {region}");
    let share = app.text_share;

    let inner = drawn(FOUND_ROW * share, move |rect, on| {
        let (ink, faint) = if is_marked {
            (on.wear.accent_ink, on.wear.accent_ink)
        } else {
            (on.wear.text, on.wear.faint)
        };
        let behind = on.wear.bar;
        let sign = on.of(NAV_SIGN);
        let between = on.of(12.0);

        on.icon(
            Rect::new(
                rect.x,
                rect.y + ((rect.height - sign) / 2.0).round(),
                sign,
                sign,
            ),
            Icon::Place,
            faint,
            behind,
        );

        let left = rect.x + sign + between;
        let wide = (rect.right() - left).max(0.0);
        let plain_h = on.measure.letters(Size::Plain).height;
        let small_h = on.measure.letters(Size::Small).height;

        let top = rect.y + ((rect.height - plain_h - small_h) / 2.0).round();
        let (begun, rest) = name.split_at(typed);

        let taken = if begun.is_empty() {
            0.0
        } else {
            on.left(
                Rect::new(left, top, wide, plain_h),
                begun,
                Ink::of(ink, behind).bold(),
            )
        };

        on.left(
            Rect::new(left + taken, top, (wide - taken).max(0.0), plain_h),
            rest,
            Ink::of(ink, behind),
        );
        on.left(
            Rect::new(left, top + plain_h, wide, small_h),
            &region,
            Ink::of(faint, behind).small(),
        );
    });

    let row: View = Area {
        around: (11.0, 0.0),
        least: FOUND_ROW * share,
        is_chosen: is_marked,
        means: Some(Message::Previews(at)),
        ..Area::of(format!("found:{at}"), inner)
    }
    .into();

    row.called(said)
}

fn undo(app: &Weather) -> Option<View> {
    let (_, place) = app.removed.as_ref()?;

    Some(Element::around(
        4.0,
        4.0,
        Element::Several(
            Way::Across,
            vec![
                words_of(
                    words::removed(place.name.clone()),
                    Size::Small,
                    Tone::Faint,
                    false,
                ),
                Element::button(common::undo(), Message::Undoes),
            ],
        ),
    ))
}
