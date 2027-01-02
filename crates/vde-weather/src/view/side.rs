use std::rc::Rc;

use vde_sky::Place;
use vde_toolkit::{
    Area, Element, Ground, Menus, Tone, Typing, Way, Wide,
    config::WeatherPlace,
    widgets::{Icon, Ink, Rect, Size},
};

use super::{FOLDED, View, drawn, words_of, wrapping};
use crate::{
    app::{Message, SEARCH, Weather, entry, key_of_a_place, spot_of},
    told::{self, Telling},
    words,
};

pub const SIDE: f32 = 224.0;
const ROW: f32 = 48.0;
const AROUND: f32 = 10.0;
const SIGN: f32 = 18.0;

struct Told {
    name: String,
    says: String,
    temperature: String,
    sign: Icon,
}

pub fn full(app: &Weather, wide: Option<f32>) -> View {
    let mut list = Vec::new();

    if app.is_searching() {
        list.extend(results(app));

        if !app.places.is_empty() {
            list.push(heading(words::yours()));
        }
    }

    for (at, place) in app.places.iter().enumerate() {
        list.extend([row(app, at, place), Element::gap(2.0)]);
    }

    if wide.is_none() && app.places.is_empty() && !app.is_searching() {
        list.extend([heading(words::no_places_yet()), note(words::first_start())]);
    }

    let field = Element::Typing(Typing {
        key: SEARCH.to_owned(),
        text: app.search.text.clone(),
        unless_typed: if app.places.is_empty() {
            words::type_a_town()
        } else {
            words::add_a_place()
        }
        .to_owned(),
        icon: Some(Icon::Search),
        takes_the_keys: app.places.is_empty() || app.is_unfolded,
        is_wide: true,
        selects: None,
        typed: Rc::new(Message::Typed),
        entered: Some(Message::Entered),
    });

    let mut all = vec![
        field,
        Element::gap(4.0),
        Element::scrolled("side", Element::Several(Way::Flush, list)),
    ];

    all.extend(undo(app));
    all.extend(foot(app));

    Area {
        ground: Ground::Bar,
        wide: wide.map_or(Wide::Stretched, Wide::Fixed),
        around: (AROUND, AROUND),
        ..Area::of("side-ground", Element::stacked(all))
    }
    .into()
}

pub fn rail(app: &Weather) -> View {
    let mut list = Vec::new();

    for (at, place) in app.places.iter().enumerate() {
        list.extend([small_row(app, at, place), Element::gap(2.0)]);
    }

    let add = Element::icon(Icon::Plus, Some(Message::Seeks)).told(words::add_a_place());

    Area {
        ground: Ground::Bar,
        wide: Wide::Fixed(FOLDED),
        around: (6.0, AROUND),
        ..Area::of(
            "side-ground",
            Element::stacked(vec![
                Element::middle(add),
                Element::scrolled("side", Element::Several(Way::Flush, list)),
            ]),
        )
    }
    .into()
}

fn told_of(app: &Weather, place: &WeatherPlace) -> Told {
    let now = app.now();
    let known = app.known_of(place);

    let Some(forecast) = known.and_then(|known| known.forecast.as_deref()) else {
        let says = match known.and_then(|known| known.failure) {
            Some(_) => words::no_forecast_yet(),
            None => words::asking(),
        };

        return Told {
            name: place.name.clone(),
            says: says.to_owned(),
            temperature: String::new(),
            sign: Icon::Place,
        };
    };

    let telling: Telling = app.telling_for(forecast);
    let moment = told::moment(forecast, now);
    let is_stale = known.is_some_and(|known| known.failure.is_some() || app.is_old(known));

    Told {
        name: place.name.clone(),
        says: if is_stale {
            words::at_time(telling.since(forecast.fetched_at, now))
        } else {
            telling.next(forecast, now)
        },
        temperature: telling.temperature(moment.temperature_c),
        sign: super::sign_of(moment.sky, moment.is_day),
    }
}

fn menu_of(at: usize) -> Menus<Message> {
    Rc::new(move || {
        vec![vec![entry(
            Icon::Trash,
            words::remove_place(),
            Message::Removes(at),
        )]]
    })
}

fn spoken(told: &Told) -> String {
    [&told.name, &told.temperature, &told.says]
        .into_iter()
        .filter(|part| !part.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(", ")
}

fn row(app: &Weather, at: usize, place: &WeatherPlace) -> View {
    let told = told_of(app, place);
    let is_chosen = at == app.opened && !app.is_searching();
    let said = spoken(&told);
    let share = app.text_share;
    let tall = (ROW - 8.0) * share;

    let inner = drawn(tall, move |rect, on| {
        let (ink, faint) = if is_chosen {
            (on.wear.accent_ink, on.wear.accent_ink)
        } else {
            (on.wear.text, on.wear.faint)
        };
        let behind = on.wear.bar;
        let sign = on.of(SIGN);
        let between = on.of(10.0);
        let temperature_wide = on
            .measure
            .width_as(Size::Plain, false, &told.temperature)
            .ceil();

        on.icon(
            Rect::new(rect.x, rect.y + (rect.height - sign) / 2.0, sign, sign),
            told.sign,
            ink,
            behind,
        );

        let left = rect.x + sign + between;
        let wide = (rect.right() - left - temperature_wide - between).max(0.0);
        let half = (rect.height / 2.0).floor();

        on.left(
            Rect::new(left, rect.y, wide, half),
            &told.name,
            Ink::of(ink, behind).bold_if(is_chosen),
        );
        on.left(
            Rect::new(left, rect.y + half, wide, half),
            &told.says,
            Ink::of(faint, behind).small(),
        );
        on.right(
            Rect::new(rect.x, rect.y, rect.width, rect.height),
            &told.temperature,
            Ink::of(ink, behind),
        );
    });

    let spot = spot_of(place);
    let row: View = Area {
        around: (AROUND, 4.0),
        least: ROW * share,
        is_chosen,
        means: Some(Message::Opens(at)),
        menu: Some(menu_of(at)),
        ..Area::of(key_of_a_place(spot), inner)
    }
    .into();

    row.called(said)
        .shuffled(key_of_a_place(spot), move |shuffle| {
            Message::Shuffled(spot, shuffle)
        })
}

fn small_row(app: &Weather, at: usize, place: &WeatherPlace) -> View {
    let told = told_of(app, place);
    let is_chosen = at == app.opened;
    let said = spoken(&told);
    let share = app.text_share;
    let spot = spot_of(place);
    let hint = said.clone();

    let inner = drawn((ROW - 8.0) * share, move |rect, on| {
        let ink = if is_chosen {
            on.wear.accent_ink
        } else {
            on.wear.text
        };
        let behind = on.wear.bar;
        let sign = on.of(SIGN);
        let half = (rect.height / 2.0).floor();

        on.icon(
            Rect::new(rect.x + (rect.width - sign) / 2.0, rect.y, sign, sign),
            told.sign,
            ink,
            behind,
        );
        on.middle(
            Rect::new(rect.x, rect.y + half, rect.width, half),
            &told.temperature,
            Ink::of(ink, behind).small(),
        );
    });

    let row: View = Area {
        around: (4.0, 4.0),
        least: ROW * share,
        is_chosen,
        means: Some(Message::Opens(at)),
        menu: Some(menu_of(at)),
        told: Some(hint),
        ..Area::of(key_of_a_place(spot), inner)
    }
    .into();

    row.called(said)
        .shuffled(key_of_a_place(spot), move |shuffle| {
            Message::Shuffled(spot, shuffle)
        })
}

fn heading(text: &str) -> View {
    Element::around(10.0, 6.0, Element::label(text))
}

fn note(text: impl Into<String>) -> View {
    Element::around(10.0, 6.0, wrapping(text, Size::Small, Tone::Faint, false))
}

fn results(app: &Weather) -> Vec<View> {
    let search = &app.search;
    let is_current = search.results_for == search.text.trim();
    let mut all = vec![heading(words::places())];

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
            all.extend([found(app, at, place), Element::gap(2.0)]);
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

    let inner = drawn((ROW - 8.0) * share, move |rect, on| {
        let (ink, faint) = (on.wear.text, on.wear.faint);
        let behind = if is_marked {
            on.wear.raised
        } else {
            on.wear.bar
        };
        let sign = on.of(SIGN);
        let between = on.of(10.0);

        on.icon(
            Rect::new(rect.x, rect.y + (rect.height - sign) / 2.0, sign, sign),
            Icon::Place,
            ink,
            behind,
        );

        let left = rect.x + sign + between;
        let end = if is_marked { sign + between } else { 0.0 };

        let wide = (rect.right() - left - end).max(0.0);
        let half = (rect.height / 2.0).floor();
        let (begun, rest) = name.split_at(typed);

        let taken = on.left(
            Rect::new(left, rect.y, wide, half),
            begun,
            Ink::of(ink, behind).bold(),
        );

        on.left(
            Rect::new(left + taken, rect.y, (wide - taken).max(0.0), half),
            rest,
            Ink::of(ink, behind),
        );
        on.left(
            Rect::new(left, rect.y + half, wide, half),
            &region,
            Ink::of(faint, behind).small(),
        );

        if is_marked {
            on.icon(
                Rect::new(
                    rect.right() - sign,
                    rect.y + (rect.height - sign) / 2.0,
                    sign,
                    sign,
                ),
                Icon::Plus,
                faint,
                behind,
            );
        }
    });

    let row: View = Area {
        ground: if is_marked {
            Ground::Card
        } else {
            Ground::Clear
        },
        around: (AROUND, 4.0),
        least: ROW * share,
        means: Some(Message::Adds(at)),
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
                wrapping(
                    words::removed(place.name.clone()),
                    Size::Small,
                    Tone::Faint,
                    false,
                ),
                Element::button(vde_words::common::undo(), Message::Undoes),
            ],
        ),
    ))
}

fn foot(app: &Weather) -> Option<View> {
    let place = app.opened_place()?;
    let forecast = app.known_of(place)?.forecast.clone()?;
    let updated = words::updated_at(
        app.telling_for(&forecast)
            .since(forecast.fetched_at, app.now()),
    );
    let link = Element::Quiet {
        text: words::open_meteo().to_owned(),
        means: Some(Message::Visits),
        is_small: true,
    };

    Some(Element::Several(
        Way::Apart(0),
        vec![
            Element::around(
                6.0,
                0.0,
                words_of(format!("{updated} \u{b7}"), Size::Small, Tone::Faint, false),
            ),
            link,
        ],
    ))
}
