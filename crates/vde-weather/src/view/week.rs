use std::rc::Rc;

use vde_sky::{DayForecast, Forecast};
use vde_toolkit::{
    Area, Choice, Drawn, Element, Ground, Tone, Way, Wide,
    config::{Deep, Degrees, Fast},
    sheet::Row,
    widgets::{Icon, Ink, Rect, Size, Sketch},
};

use super::{Room, View, sign_of};
use crate::{
    app::{Message, Unit, Weather},
    told::{self, Fallen, Telling},
    words,
};

const BESIDE_EACH_OTHER: f32 = 600.0;
const DAYS_SHARE: f32 = 410.0 / 716.0;
const BETWEEN: f32 = 8.0;
const LOWEST_ROW: f32 = 34.0;
const TALLEST_ROW: f32 = 48.0;
const STACKED_ROW: f32 = 40.0;
const AROUND_THE_DAYS: f32 = 6.0;
const FACT: f32 = 30.0;
const AROUND_THE_FACTS: f32 = 6.0;
const NAME_OF_A_FACT: f32 = 88.0;

struct Day {
    name: String,
    is_today: bool,
    sign: Icon,
    wet: Option<String>,
    low: String,
    high: String,
    range: (f32, f32),
    said: String,
}

#[derive(Clone)]
enum Sign {
    None,
    Icon(Icon, Tone),
    Moon(f64),
}

#[derive(Clone)]
struct Fact {
    name: &'static str,
    sign: Sign,
    value: String,
}

pub fn view(app: &Weather, forecast: &Forecast, room: Room) -> View {
    let telling = app.telling_for(forecast);
    let days = days_of(app, forecast, &telling);
    let facts = facts_of(app, forecast, &telling);
    let is_beside = room.wide >= BESIDE_EACH_OTHER * room.share;
    let rows = days.len().max(1) as f32;
    let around = 2.0 * AROUND_THE_DAYS;

    let row = if is_beside {
        ((room.tall - around) / rows).clamp(LOWEST_ROW * room.share, TALLEST_ROW * room.share)
    } else {
        STACKED_ROW * room.share
    }
    .floor();
    let tall = row * rows + around;

    let week = days_card(days, row, room.share);

    if is_beside {
        let wide = (room.wide * DAYS_SHARE).round();
        let cards = facts.len().max(1) as f32;
        let each = ((tall - BETWEEN * (cards - 1.0)) / cards).floor();
        let stacked = facts_cards(facts, Some(each), room.share);

        Element::Several(
            Way::Apart(8),
            vec![
                Area {
                    wide: Wide::Fixed(wide),
                    around: (0.0, 0.0),
                    ..Area::of("week", week)
                }
                .into(),
                Element::Several(Way::Flush, stacked),
            ],
        )
    } else {
        let mut all = vec![week, Element::gap(BETWEEN)];

        all.extend(facts_cards(facts, None, room.share));
        Element::Several(Way::Flush, all)
    }
}

fn days_of(app: &Weather, forecast: &Forecast, telling: &Telling) -> Vec<Day> {
    let today = telling.date(app.now());
    let shown: Vec<&DayForecast> = told::days_from(forecast, today).collect();
    let (coldest, warmest) = shown.iter().fold((f32::MAX, f32::MIN), |(low, high), day| {
        (low.min(day.temp_min_c), high.max(day.temp_max_c))
    });

    let range = (warmest - coldest).max(1.0);

    shown
        .into_iter()
        .map(|day| {
            let name = telling.name_of_the_day(day.date, today);
            let fallen = Fallen::of_a_day(day);
            let low = telling.temperature(day.temp_min_c);
            let high = telling.temperature(day.temp_max_c);

            let said = words::day_in_words(
                name.clone(),
                fallen.map_or_else(
                    || words::dry().to_owned(),
                    |fallen| fallen.in_words(telling.units),
                ),
                high.clone(),
                low.clone(),
                day.sky.name(true),
            );

            Day {
                is_today: day.date == today,
                sign: sign_of(day.sky, true),
                wet: fallen.map(|fallen| fallen.amount(telling.units)),
                range: (
                    (day.temp_min_c - coldest) / range,
                    (day.temp_max_c - coldest) / range,
                ),
                name,
                low,
                high,
                said,
            }
        })
        .collect()
}

fn days_card(days: Vec<Day>, row: f32, share: f32) -> View {
    let names: Rc<[String]> = days.iter().map(|day| day.name.clone()).collect();
    let rows = days
        .into_iter()
        .map(|day| {
            let said = day.said.clone();
            let names = Rc::clone(&names);

            Element::Drawn(Drawn {
                wide: None,
                tall: row,
                draw: Rc::new(move |rect, on| draw_a_day(&day, &names, share, rect, on)),
            })
            .spoken(said)
        })
        .collect();

    Area {
        ground: Ground::Card,
        around: (12.0, AROUND_THE_DAYS),
        ..Area::of("days", Element::Several(Way::Flush, rows))
    }
    .into()
}

fn draw_a_day(day: &Day, names: &[String], share: f32, rect: Rect, on: &mut Sketch<'_>) {
    let (text, faint, info, lifted, accent, ground) = (
        on.wear.text,
        on.wear.faint,
        on.wear.info,
        on.wear.lifted,
        on.wear.accent,
        on.wear.raised,
    );
    let between = on.of(10.0);
    let sign = on.of(18.0);
    let name_wide = names
        .iter()
        .map(|name| on.measure.width_as(Size::Plain, true, name).ceil())
        .fold(on.of(84.0 * share), f32::max)
        .min(rect.width * 0.3);

    let mut left = rect.x;

    on.left(
        Rect::new(left, rect.y, name_wide, rect.height),
        &day.name,
        Ink::of(text, ground).bold_if(day.is_today),
    );
    left += name_wide + between;

    on.icon(
        Rect::new(
            left,
            rect.y + ((rect.height - sign) / 2.0).round(),
            sign,
            sign,
        ),
        day.sign,
        text,
        ground,
    );
    left += sign + between;

    let wet_wide = on.of(44.0 * share);

    if let Some(wet) = &day.wet {
        on.left(
            Rect::new(left, rect.y, wet_wide, rect.height),
            wet,
            Ink::of(info, ground).small(),
        );
    }

    left += wet_wide + between;

    let number = on.of(28.0 * share);

    on.right(
        Rect::new(left, rect.y, number, rect.height),
        &day.low,
        Ink::of(faint, ground),
    );
    left += number + between;
    on.right(
        Rect::new(rect.right() - number, rect.y, number, rect.height),
        &day.high,
        Ink::of(text, ground),
    );

    let bar_wide = rect.right() - number - between - left;

    if bar_wide > 0.0 {
        let thick = on.of(4.0);
        let y = rect.y + ((rect.height - thick) / 2.0).round();
        let (from, to) = day.range;
        let begins = (left + from * bar_wide).round();
        let ends = (left + to * bar_wide).round();

        on.fill(Rect::new(left, y, bar_wide, thick), lifted, thick / 2.0);
        on.fill(
            Rect::new(begins, y, (ends - begins).max(thick), thick),
            accent,
            thick / 2.0,
        );
    }
}

fn facts_of(app: &Weather, forecast: &Forecast, telling: &Telling) -> Vec<Vec<Fact>> {
    let now = app.now();
    let moment_wind = forecast.current.wind_direction_deg;
    let speed = telling.wind(forecast.current.wind_speed_kmh);
    let direction = moment_wind.map(|degrees| vde_sky::Compass::from_degrees(degrees).name());

    let mut wind = vec![Fact {
        name: words::wind(),
        sign: Sign::Icon(Icon::Aimed, Tone::Plain),
        value: direction.map_or_else(
            || speed.clone(),
            |direction| words::wind_from(direction, speed.clone()),
        ),
    }];

    wind.extend(forecast.peak_gust_next_24h(now).map(|(gust, span)| Fact {
        name: words::gusts(),
        sign: Sign::None,
        value: words::gusts_at(telling.wind(gust), telling.time(span.end)),
    }));

    let today = telling.date(now);
    let sun = told::day_of(forecast, today).map(|day| match (day.sunrise, day.sunset) {
        (Some(rise), Some(set)) if day.daylight_seconds.is_none_or(|light| light < 86_000.0) => {
            words::sun_from_to(telling.time(rise), telling.time(set))
        }

        _ if day.daylight_seconds.is_some_and(|light| light > 43_000.0) => {
            words::sun_up_all_day().to_owned()
        }

        (Some(rise), None) => words::sun_rises(telling.time(rise)),
        (None, Some(set)) => words::sun_sets(telling.time(set)),
        _ => words::sun_down_all_day().to_owned(),
    });
    let moon = forecast.moon_at(now);

    let mut sky: Vec<Fact> = sun
        .into_iter()
        .map(|value| Fact {
            name: words::sun(),
            sign: Sign::Icon(Icon::Horizon, Tone::Plain),
            value,
        })
        .collect();

    sky.push(Fact {
        name: words::moon(),
        sign: Sign::Moon(moon.fraction),
        value: moon.phase.name().to_owned(),
    });

    let mut air = Vec::new();

    if let Some(quality) = &forecast.air {
        air.extend(quality.rating().map(|rating| Fact {
            name: words::air(),
            sign: Sign::Icon(
                Icon::Leaf,
                if rating <= vde_sky::AirRating::Fair {
                    Tone::Success
                } else {
                    Tone::Warning
                },
            ),
            value: rating.name().to_owned(),
        }));
        air.extend(quality.dominant_pollen().map(|reading| Fact {
            name: words::pollen(),
            sign: Sign::Icon(Icon::Flower, Tone::Plain),
            value: reading.label(),
        }));
    }

    [wind, sky, air]
        .into_iter()
        .filter(|card| !card.is_empty())
        .collect()
}

fn facts_cards(cards: Vec<Vec<Fact>>, tall: Option<f32>, share: f32) -> Vec<View> {
    let mut all = Vec::new();

    for (at, facts) in cards.into_iter().enumerate() {
        if at > 0 {
            all.push(Element::gap(BETWEEN));
        }

        let row = FACT * share;
        let around = tall.map_or(AROUND_THE_FACTS, |tall| {
            ((tall - row * facts.len() as f32) / 2.0).max(0.0).floor()
        });
        let rows = facts
            .into_iter()
            .map(|fact| fact_row(fact, row, share))
            .collect();

        all.push(
            Area {
                ground: Ground::Card,
                around: (12.0, around),
                ..Area::of(format!("facts:{at}"), Element::Several(Way::Flush, rows))
            }
            .into(),
        );
    }

    all
}

fn fact_row(fact: Fact, row: f32, share: f32) -> View {
    let said = words::fact(fact.name, fact.value.clone());

    Element::Drawn(Drawn {
        wide: None,
        tall: row,
        draw: Rc::new(move |rect, on| draw_a_fact(&fact, share, rect, on)),
    })
    .spoken(said)
}

fn draw_a_fact(fact: &Fact, share: f32, rect: Rect, on: &mut Sketch<'_>) {
    let (text, faint, ground) = (on.wear.text, on.wear.faint, on.wear.raised);
    let between = on.of(10.0);
    let sign = on.of(18.0);
    let name = on.of(NAME_OF_A_FACT * share).min(rect.width * 0.3);

    on.left(
        Rect::new(rect.x, rect.y, name, rect.height),
        fact.name,
        Ink::of(faint, ground).small(),
    );

    let left = rect.x + name + between;
    let place = Rect::new(
        left,
        rect.y + ((rect.height - sign) / 2.0).round(),
        sign,
        sign,
    );

    match fact.sign {
        Sign::None => {}

        Sign::Icon(icon, tone) => {
            let ink = match tone {
                Tone::Success => on.wear.success,
                Tone::Warning => on.wear.warning,
                _ => text,
            };

            on.icon(place, icon, ink, ground);
        }

        Sign::Moon(fraction) => draw_the_moon(fraction, place, on),
    }

    let value = left + sign + between;

    on.left(
        Rect::new(value, rect.y, (rect.right() - value).max(0.0), rect.height),
        &fact.value,
        Ink::of(text, ground),
    );
}

fn draw_the_moon(fraction: f64, place: Rect, on: &mut Sketch<'_>) {
    let (text, faint) = (on.wear.text, on.wear.faint);
    let disc = place.inset(on.of(1.0));
    let radius = disc.width / 2.0;
    let turned = (fraction * std::f64::consts::TAU).cos() as f32;
    let is_waxing = fraction < 0.5;

    for row in 0..disc.height.round() as u32 {
        let from_the_middle = row as f32 + 0.5 - radius;
        let half = (radius * radius - from_the_middle * from_the_middle)
            .max(0.0)
            .sqrt();
        let (from, to) = if is_waxing {
            (half * turned, half)
        } else {
            (-half, -half * turned)
        };

        if to - from >= 0.5 {
            on.fill(
                Rect::new(disc.x + radius + from, disc.y + row as f32, to - from, 1.0),
                text,
                0.0,
            );
        }
    }

    on.border(disc, faint, radius, on.thin());
}

pub fn units(app: &Weather) -> Vec<Row<Message>> {
    let chosen = &app.own.now().weather;
    let automatic = || words::as_the_language().to_owned();

    vec![
        unit_row(
            words::unit_temperature(),
            chosen.temperature,
            &[None, Some(Degrees::Celsius), Some(Degrees::Fahrenheit)],
            |unit| {
                unit.map_or_else(automatic, |unit| match unit {
                    Degrees::Celsius => "°C".to_owned(),
                    Degrees::Fahrenheit => "°F".to_owned(),
                })
            },
            Unit::Temperature,
        ),
        unit_row(
            words::unit_wind(),
            chosen.wind,
            &[
                None,
                Some(Fast::KilometresAnHour),
                Some(Fast::MilesAnHour),
                Some(Fast::MetresASecond),
                Some(Fast::Knots),
            ],
            |unit| {
                unit.map_or_else(automatic, |unit| {
                    match unit {
                        Fast::KilometresAnHour => vde_sky::WindUnit::KilometresPerHour,
                        Fast::MilesAnHour => vde_sky::WindUnit::MilesPerHour,
                        Fast::MetresASecond => vde_sky::WindUnit::MetresPerSecond,
                        Fast::Knots => vde_sky::WindUnit::Knots,
                    }
                    .symbol()
                    .to_owned()
                })
            },
            Unit::Wind,
        ),
        unit_row(
            words::unit_rain(),
            chosen.precipitation,
            &[None, Some(Deep::Millimetres), Some(Deep::Inches)],
            |unit| {
                unit.map_or_else(automatic, |unit| {
                    match unit {
                        Deep::Millimetres => vde_sky::PrecipitationUnit::Millimetres,
                        Deep::Inches => vde_sky::PrecipitationUnit::Inches,
                    }
                    .rain_symbol()
                    .to_owned()
                })
            },
            Unit::Precipitation,
        ),
    ]
}

fn unit_row<U: Copy + PartialEq>(
    name: &str,
    now: U,
    all: &[U],
    told: impl Fn(U) -> String,
    means: fn(U) -> Unit,
) -> Row<Message> {
    let choices = all
        .iter()
        .map(|unit| Choice {
            text: told(*unit),
            tone: Tone::Plain,
            means: Message::Chooses(means(*unit)),
        })
        .collect();
    let chosen = all.iter().position(|unit| *unit == now);

    Row::of(name, "", Element::Segmented(choices, chosen))
}
