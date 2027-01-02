use std::rc::Rc;

use vde_sky::{Forecast, QuarterHour};
use vde_toolkit::{
    Area, Button, Drawn, Element, Ground, Tone, Way,
    config::WeatherPlace,
    widgets::{Icon, Ink, Rect, Size, Sketch},
};

use super::{Room, View, words_of, wrapping};
use crate::{
    app::{Known, Message, Weather},
    asking::Failure,
    told::{self, Fallen, Telling},
    words,
};

pub const TALL: f32 = 54.0;
pub const BANNER: f32 = 36.0;
const RAIN_WIDE: f32 = 190.0;
const QUARTERS: usize = 8;
const ROOM_FOR_THE_RAIN: f32 = 480.0;
const ROOM_FOR_A_BUTTON_BESIDE: f32 = 520.0;
const A_QUARTER_FULL: f32 = 1.0;

pub fn view(app: &Weather, place: &WeatherPlace, forecast: Option<&Forecast>, room: Room) -> View {
    let now = app.now();
    let share = room.share;

    let Some(forecast) = forecast else {
        return Element::Several(
            Way::Flush,
            vec![
                wrapping(&place.name, Size::Large, Tone::Plain, true),
                wrapping(&place.region, Size::Small, Tone::Faint, false),
            ],
        )
        .as_tall(TALL * share);
    };

    let telling = app.telling_for(forecast);
    let moment = told::moment(forecast, now);

    let temperature = telling.temperature(moment.temperature_c);

    let mut named = vec![
        wrapping(&place.name, Size::Large, Tone::Plain, true),
        wrapping(
            telling.sentence(forecast, now),
            Size::Small,
            Tone::Faint,
            false,
        ),
    ];

    if app.is_elsewhere(forecast) {
        named.push(wrapping(
            words::local_time(telling.time(now)),
            Size::Small,
            Tone::Faint,
            false,
        ));
    }

    let mut row = vec![
        words_of(temperature, Size::Display, Tone::Plain, true).as_tall(TALL * share),
        Element::Several(Way::Flush, named),
    ];

    if room.wide >= ROOM_FOR_THE_RAIN * share {
        row.extend(rain(app, forecast, share));
    }

    Element::Several(Way::Across, row)
}

fn rain(app: &Weather, forecast: &Forecast, share: f32) -> Option<View> {
    let now = app.now();
    let coming: Vec<QuarterHour> = forecast
        .upcoming_quarter_hours(now, QUARTERS)
        .into_iter()
        .cloned()
        .collect();
    let amount = |quarter: &QuarterHour| quarter.precipitation_mm.max(quarter.snowfall_cm);

    if !coming.iter().any(|quarter| amount(quarter) >= 0.05) {
        return None;
    }

    let telling = app.telling_for(forecast);
    let first = coming.first()?.span.start;
    let later =
        |hours: i64| jiff::Timestamp::from_second(now.as_second() + hours * 3600).unwrap_or(first);

    let labels = [
        words::now().to_owned(),
        telling.time(later(1)),
        telling.time(later(2)),
    ];
    let is_snow = coming.iter().any(|quarter| quarter.snowfall_cm >= 0.05);
    let kind = if is_snow {
        words::snow()
    } else {
        words::rain()
    };
    let total = coming.iter().map(amount).sum();

    let fallen = if is_snow {
        Fallen::Snow(total)
    } else {
        Fallen::Rain(total)
    };
    let said = words::two_hours(fallen.amount(telling.units), kind);
    let bars: Vec<f32> = coming.iter().map(amount).collect();

    let draw = move |rect: Rect, on: &mut Sketch<'_>| {
        let (faint, line, info, behind) =
            (on.wear.faint, on.wear.line, on.wear.info, on.wear.ground);

        let small = Ink::of(faint, behind).small();
        let tall = on.of(16.0 * share);
        let base = rect.y + rect.height - tall - on.of(2.0);

        on.left(Rect::new(rect.x, rect.y, rect.width, tall), kind, small);
        on.fill(Rect::new(rect.x, base, rect.width, on.thin()), line, 0.0);

        let step = rect.width / QUARTERS as f32;
        let room = on.of(30.0 * share);
        let most = bars.iter().copied().fold(A_QUARTER_FULL, f32::max);

        for (at, amount) in bars.iter().enumerate() {
            if *amount < 0.05 {
                continue;
            }

            let high = (room * amount / most).max(on.of(2.0)).round();

            on.fill(
                Rect::new(
                    (rect.x + at as f32 * step + on.of(2.0)).round(),
                    base - high,
                    (step - on.of(4.0)).round(),
                    high,
                ),
                info,
                on.of(2.0),
            );
        }

        let under = Rect::new(rect.x, base + on.of(2.0), rect.width, tall);

        on.left(under, &labels[0], small);
        on.middle(under, &labels[1], small);
        on.right(under, &labels[2], small);
    };

    Some(
        Element::Drawn(Drawn {
            wide: Some(RAIN_WIDE * share),
            tall: TALL * share,
            draw: Rc::new(draw),
        })
        .spoken(said),
    )
}

pub fn title_of(app: &Weather, failure: Failure, known: Option<&Known>) -> String {
    let now = app.now();

    match failure {
        Failure::NoNetwork => words::no_network().to_owned(),
        Failure::Refused => words::refused().to_owned(),
        Failure::Untrusted => words::not_trusted().to_owned(),

        Failure::Patience(_) => known
            .and_then(|known| {
                let until = known.policy.held_until(now)?;
                let telling = known.forecast.as_deref().map_or_else(
                    || Telling {
                        zone: app.here.clone(),
                        ..app.telling.clone()
                    },
                    |forecast| app.telling_for(forecast),
                );

                Some(words::asked_to_wait_until(telling.time(until)))
            })
            .unwrap_or_else(|| words::asked_to_wait().to_owned()),

        Failure::Trouble => words::service_trouble().to_owned(),
        Failure::Silent => words::no_answer().to_owned(),
        Failure::Nonsense => words::not_understood().to_owned(),
    }
}

pub fn banner(app: &Weather, known: &Known, room: Room) -> Option<View> {
    let failure = known.failure?;
    let now = app.now();

    let about = known.forecast.as_deref().map_or_else(
        || words::no_forecast().to_owned(),
        |forecast| words::forecast_from(app.telling_for(forecast).since(forecast.fetched_at, now)),
    );
    let title = title_of(app, failure, Some(known));

    let mut row = vec![
        Element::Drawn(Drawn {
            wide: Some(18.0),
            tall: 18.0,
            draw: Rc::new(|rect, on| {
                let (warning, ground) = (on.wear.warning, on.wear.ground);

                on.icon_within(rect, 18.0, Icon::Cut, warning, ground);
            }),
        }),
        words_of(title, Size::Plain, Tone::Warning, true),
        wrapping(format!("\u{b7} {about}"), Size::Plain, Tone::Warning, false),
    ];
    let again = Element::Button(Button {
        text: words::try_again().to_owned(),
        icon: None,
        is_main: false,
        means: app.can_try_again().then_some(Message::TriesAgain),
    });
    let is_beside = room.wide >= ROOM_FOR_A_BUTTON_BESIDE * room.share;

    let inner = if is_beside {
        row.push(again);
        Element::Several(Way::Across, row)
    } else {
        Element::stacked(vec![
            Element::Several(Way::Across, row),
            Element::Several(Way::Across, vec![Element::Spread, again]),
        ])
    };

    Some(
        Area {
            ground: Ground::Warning,
            around: (12.0, 4.0),
            least: BANNER * room.share,
            ..Area::of("banner", inner)
        }
        .into(),
    )
}
