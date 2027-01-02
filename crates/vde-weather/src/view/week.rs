use std::{cell::RefCell, rc::Rc};

use vde_core::{Picture, Pixels, Rgb, Size as PixelSize};
use vde_sky::{DayForecast, Forecast, GALE_GUST_KMH, WindUnit};
use vde_toolkit::{
    Area, Drawn, Element, Room as Padding, Way, Wide,
    config::{Deep, Degrees, Fast},
    sheet::{Row, Sheet},
    widgets::{Icon, Ink, Rect, Sketch, mixed},
};

use super::{Room, View, section_heading, sign_of};
use crate::{
    app::{Message, Weather},
    told::{self, Fallen, Telling},
    words,
};

const ROW: f32 = 34.0;
const COLUMN_GAP: f32 = 40.0;
const DAYS_SHARE: f32 = 1.35 / 2.35;
pub const OVERHANG: f32 = 8.0;
const SIGN: f32 = 18.0;
const MOON_SIZE: f32 = 16.0;
const CARET_SIZE: f32 = 13.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MoonKey {
    side: usize,
    phase: i32,
    thin: i32,
    text: Rgb,
    raised: Rgb,
    line: Rgb,
}

#[derive(Clone, Default)]
pub struct MoonCache(Rc<RefCell<Option<(MoonKey, Picture)>>>);

impl MoonCache {
    fn picture(&self, key: MoonKey, fraction: f64, stroke: f32) -> Picture {
        let mut kept = self.0.borrow_mut();

        if let Some((known, picture)) = &*kept
            && *known == key
        {
            return picture.clone();
        }

        let picture = rasterize_moon(key, fraction, stroke);

        *kept = Some((key, picture.clone()));
        picture
    }
}

struct Day {
    name: String,
    sign: Icon,
    wet: Option<String>,
    low: String,
    high: String,
    range: (f32, f32),
    said: String,
}

#[derive(Clone)]
enum FactValue {
    Plain(String),
    Warning(String),
    Moon(f64, String),
    Air(String),
}

#[derive(Clone)]
struct Fact {
    name: &'static str,
    value: FactValue,
}

pub fn view(app: &Weather, forecast: &Forecast, room: Room) -> View {
    let telling = app.telling_for(forecast);
    let days = days_of(app, forecast, &telling);
    let chosen = app.chosen_day_of(forecast).map_or(0, |(index, _)| index);
    let facts = facts_of(app, forecast, &telling);
    let facts_title = if chosen > 0 {
        words::this_day()
    } else {
        words::now()
    };

    let days_col = days_column(days, chosen, room);
    let facts_col = facts_column(facts_title, facts, room.share, &app.moon_cache);

    let is_stacked = room.is_narrow || room.wide < 580.0 * room.share;

    if is_stacked {
        return Element::Several(
            Way::Flush,
            vec![
                days_col,
                Element::with_room(
                    Padding {
                        before: OVERHANG,
                        ..Padding::default()
                    },
                    facts_col,
                ),
            ],
        );
    }

    let days_wide = ((room.wide - COLUMN_GAP) * DAYS_SHARE).round() + 2.0 * OVERHANG;

    Element::Several(
        Way::Beside,
        vec![
            Area {
                wide: Wide::Fixed(days_wide),
                around: (0.0, 0.0),
                ..Area::of("days-col", days_col)
            }
            .into(),
            Element::with_room(
                Padding {
                    before: COLUMN_GAP - OVERHANG - 10.0,
                    ..Padding::default()
                },
                Area {
                    wide: Wide::Stretched,
                    around: (0.0, 0.0),
                    ..Area::of("facts-col", facts_col)
                }
                .into(),
            ),
        ],
    )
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

fn days_column(days: Vec<Day>, chosen: usize, room: Room) -> View {
    let share = room.share;
    let is_narrow = room.is_narrow;

    let rows: Vec<View> = days
        .into_iter()
        .enumerate()
        .map(|(at, day)| {
            let is_chosen = at == chosen;
            let said = day.said.clone();

            let inner = Element::Drawn(Drawn {
                wide: None,
                tall: ROW * share,
                draw: Rc::new(move |rect, on| {
                    draw_a_day(&day, is_chosen, is_narrow, share, rect, on)
                }),
            });

            let row: View = Area {
                around: (0.0, 0.0),
                least: ROW * share,
                is_chosen,
                means: Some(Message::PicksDay(at)),
                ..Area::of(format!("day:{at}"), inner)
            }
            .into();

            row.called(said)
        })
        .collect();

    let list = Element::with_one_mark("days", Element::Several(Way::Flush, rows));

    Element::Several(
        Way::Flush,
        vec![
            Element::with_room(
                Padding {
                    before: OVERHANG,
                    after: OVERHANG,
                    ..Padding::default()
                },
                section_heading(words::next_7_days(), false),
            ),
            list,
        ],
    )
}

fn draw_a_day(
    day: &Day,
    is_chosen: bool,
    is_narrow: bool,
    share: f32,
    rect: Rect,
    on: &mut Sketch<'_>,
) {
    let (text, faint, info, raised, accent, accent_ink, ground) = (
        on.wear.text,
        on.wear.faint,
        on.wear.info,
        on.wear.raised,
        on.wear.accent,
        on.wear.accent_ink,
        on.wear.ground,
    );

    let (name_ink, sign_ink, low_ink, high_ink) = if is_chosen {
        (accent_ink, accent_ink, accent_ink, accent_ink)
    } else {
        (text, faint, faint, text)
    };
    let behind = if is_chosen {
        mixed(ground, accent, 0.2)
    } else {
        ground
    };

    let pad_x = on.of(OVERHANG);
    let name_w = on.of((if is_narrow { 88.0 } else { 96.0 }) * share);
    let sign_col = on.of(24.0);
    let wet_w = on.of(64.0 * share);
    let num_w = on.of((if is_narrow { 36.0 } else { 40.0 }) * share);
    let sign_side = on.of(SIGN);

    let mut x = rect.x;

    on.left(
        Rect::new(x + pad_x, rect.y, (name_w - pad_x).max(0.0), rect.height),
        &day.name,
        Ink::of(name_ink, behind),
    );
    x += name_w;

    on.icon(
        Rect::new(
            x + ((sign_col - sign_side) / 2.0).round(),
            rect.y + ((rect.height - sign_side) / 2.0).round(),
            sign_side,
            sign_side,
        ),
        day.sign,
        sign_ink,
        behind,
    );
    x += sign_col;

    if let Some(wet) = &day.wet {
        let wet_pad = on.of(10.0);

        on.left(
            Rect::new(x + wet_pad, rect.y, (wet_w - wet_pad).max(0.0), rect.height),
            wet,
            Ink::of(info, behind).small(),
        );
    }

    x += wet_w;

    on.right(
        Rect::new(x, rect.y, (num_w - pad_x).max(0.0), rect.height),
        &day.low,
        Ink::of(low_ink, behind),
    );
    x += num_w;

    let high_x = rect.right() - num_w;

    on.right(
        Rect::new(high_x, rect.y, (num_w - pad_x).max(0.0), rect.height),
        &day.high,
        Ink::of(high_ink, behind),
    );

    let bar_w = high_x - x;

    if bar_w > 0.0 {
        let thick = on.of(4.0);
        let y = rect.y + ((rect.height - thick) / 2.0).round();
        let (from, to) = day.range;
        let begins = (x + from * bar_w).round();
        let ends = (x + to * bar_w).round();
        let track = if is_chosen {
            mixed(behind, accent, 0.24)
        } else {
            raised
        };

        on.fill(Rect::new(x, y, bar_w, thick), track, thick / 2.0);
        on.fill(
            Rect::new(begins, y, (ends - begins).max(thick), thick),
            accent,
            thick / 2.0,
        );
    }
}

fn facts_of(app: &Weather, forecast: &Forecast, telling: &Telling) -> Vec<Fact> {
    if let Some((_, day)) = app.chosen_day_of(forecast) {
        let mut facts =
            vec![
                Fact {
                    name: words::wind(),
                    value: FactValue::Plain(telling.wind_with_direction(
                        day.wind_speed_max_kmh,
                        day.wind_direction_dominant_deg,
                    )),
                },
                Fact {
                    name: words::gusts(),
                    value: if day.wind_gusts_max_kmh >= GALE_GUST_KMH {
                        FactValue::Warning(telling.wind(day.wind_gusts_max_kmh))
                    } else {
                        FactValue::Plain(telling.wind(day.wind_gusts_max_kmh))
                    },
                },
            ];

        if let Some(chance) = day.precipitation_probability_max_pct {
            facts.push(Fact {
                name: words::chance_of_rain(),
                value: FactValue::Plain(words::percent(u64::from(chance))),
            });
        }

        if let Some(seconds) = day.daylight_seconds {
            facts.push(Fact {
                name: words::daylight(),
                value: FactValue::Plain(telling.daylight(seconds)),
            });
        }

        facts.push(Fact {
            name: words::sunrise_and_sunset(),
            value: FactValue::Plain(telling.sun_span(day)),
        });

        return facts;
    }

    let now = app.now();
    let current = &forecast.current;
    let mut facts = vec![
        Fact {
            name: words::wind(),
            value: FactValue::Plain(
                telling.wind_with_direction(current.wind_speed_kmh, current.wind_direction_deg),
            ),
        },
        Fact {
            name: words::gusts(),
            value: if current.wind_gusts_kmh >= GALE_GUST_KMH {
                FactValue::Warning(telling.wind(current.wind_gusts_kmh))
            } else {
                FactValue::Plain(telling.wind(current.wind_gusts_kmh))
            },
        },
    ];

    if let Some(humidity) = current.relative_humidity_pct {
        facts.push(Fact {
            name: words::humidity(),
            value: FactValue::Plain(words::percent(u64::from(humidity))),
        });
    }

    if let Some(pressure) = current.pressure_hpa {
        let formatted = vde_words::numbers().whole(pressure.round().max(0.0) as u64);

        facts.push(Fact {
            name: words::pressure(),
            value: FactValue::Plain(words::pressure_hpa(formatted)),
        });
    }

    let today = telling.date(now);

    if let Some(day) = told::day_of(forecast, today) {
        facts.push(Fact {
            name: words::sunrise_and_sunset(),
            value: FactValue::Plain(telling.sun_span(day)),
        });
    }

    let moon = forecast.moon_at(now);
    let pct = (moon.illumination * 100.0).round().clamp(0.0, 100.0) as u64;

    facts.push(Fact {
        name: words::moon(),
        value: FactValue::Moon(moon.fraction, words::moon_lit(pct, moon.phase.name())),
    });

    if let Some(air) = &forecast.air
        && told::has_air_quality(air)
        && let Some(rating) = air.rating()
    {
        facts.push(Fact {
            name: words::air_quality(),
            value: FactValue::Air(rating.name().to_owned()),
        });
    }

    facts
}

fn facts_column(heading: &str, facts: Vec<Fact>, share: f32, moon_cache: &MoonCache) -> View {
    let mut parts = vec![section_heading(heading, false)];

    for (at, fact) in facts.into_iter().enumerate() {
        parts.push(fact_row(at, fact, share, moon_cache.clone()));
    }

    Element::Several(Way::Flush, parts)
}

fn fact_row(at: usize, fact: Fact, share: f32, moon_cache: MoonCache) -> View {
    let is_air = matches!(fact.value, FactValue::Air(_));
    let value_words = match &fact.value {
        FactValue::Plain(text)
        | FactValue::Warning(text)
        | FactValue::Moon(_, text)
        | FactValue::Air(text) => text.clone(),
    };
    let said = words::fact(fact.name, value_words);
    let drawn = Element::Drawn(Drawn {
        wide: None,
        tall: ROW * share,
        draw: Rc::new(move |rect, on| draw_a_fact(&fact, &moon_cache, rect, on)),
    });

    if is_air {
        Area {
            around: (0.0, 0.0),
            least: ROW * share,
            means: Some(Message::OpensAir),
            ..Area::of(format!("fact-air:{at}"), drawn)
        }
        .into()
    } else {
        drawn.spoken(said)
    }
}

fn draw_a_fact(fact: &Fact, moon_cache: &MoonCache, rect: Rect, on: &mut Sketch<'_>) {
    let (text, faint, warning, ground) =
        (on.wear.text, on.wear.faint, on.wear.warning, on.wear.ground);
    let gap = on.of(10.0);

    let taken = match &fact.value {
        FactValue::Plain(value) => on.right(rect, value, Ink::of(text, ground)),
        FactValue::Warning(value) => on.right(rect, value, Ink::of(warning, ground)),

        FactValue::Moon(fraction, value) => {
            let text_w = on.right(rect, value, Ink::of(text, ground)).ceil();
            let moon_side = on.of(MOON_SIZE);
            let moon_gap = on.of(8.0);

            let moon_rect = Rect::new(
                (rect.right() - text_w - moon_gap - moon_side).round(),
                rect.y + ((rect.height - moon_side) / 2.0).round(),
                moon_side,
                moon_side,
            );

            draw_the_moon(*fraction, moon_rect, moon_cache, on);
            text_w + moon_gap + moon_side
        }

        FactValue::Air(value) => {
            let caret = on.of(CARET_SIZE);
            let caret_rect = Rect::new(
                rect.right() - caret,
                rect.y + ((rect.height - caret) / 2.0).round(),
                caret,
                caret,
            );

            on.icon(caret_rect, Icon::Right, faint, ground);

            let value_rect = Rect::new(
                rect.x,
                rect.y,
                (rect.width - caret - gap).max(0.0),
                rect.height,
            );
            let text_w = on.right(value_rect, value, Ink::of(text, ground)).ceil();

            text_w + gap + caret
        }
    };

    on.left(
        Rect::new(
            rect.x,
            rect.y,
            (rect.width - taken.ceil() - gap).max(0.0),
            rect.height,
        ),
        fact.name,
        Ink::of(faint, ground),
    );
}

fn draw_the_moon(fraction: f64, place: Rect, cache: &MoonCache, on: &mut Sketch<'_>) {
    let side = place.width.round().max(4.0) as usize;
    let stroke = on.thin();

    let key = MoonKey {
        side,
        phase: (fraction * 1000.0).round() as i32,
        thin: (stroke * 10.0).round() as i32,
        text: on.wear.text,
        raised: on.wear.raised,
        line: on.wear.line,
    };
    let picture = cache.picture(key, fraction, stroke);

    on.picture(place, &picture);
}

fn rasterize_moon(key: MoonKey, fraction: f64, stroke: f32) -> Picture {
    let side = key.side;
    let mut pixels = Pixels::clear(PixelSize {
        width: side as i32,
        height: side as i32,
    });
    let (text, raised, line) = (key.text, key.raised, key.line);
    let center = side as f32 / 2.0;
    let outer = center - 0.5;
    let inner = (outer - stroke).max(1.0);
    let turned = (fraction * std::f64::consts::TAU).cos() as f32;
    let is_waxing = fraction < 0.5;

    for (at, pixel) in pixels.bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (at % side, at / side);

        let (dx, dy) = (x as f32 + 0.5 - center, y as f32 + 0.5 - center);

        let dist = dx.hypot(dy);
        let disc_alpha = (outer + 0.5 - dist).clamp(0.0, 1.0);

        if disc_alpha <= 0.0 {
            continue;
        }

        let border_alpha = (dist - (inner - 0.5)).clamp(0.0, 1.0);
        let half = (inner * inner - dy * dy).max(0.0).sqrt();
        let lit_alpha = if half > 0.0 {
            let (from, to) = if is_waxing {
                (half * turned, half)
            } else {
                (-half, -half * turned)
            };

            ((dx - from + 0.5).min(to - dx + 0.5)).clamp(0.0, 1.0)
                * (inner + 0.5 - dist).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let mut shown = [0.0_f32; 4];

        for (colour, alpha) in [
            (raised, disc_alpha),
            (text, lit_alpha),
            (line, border_alpha * disc_alpha),
        ] {
            if alpha <= 0.0 {
                continue;
            }

            let Rgb { red, green, blue } = colour;

            for (part, channel) in shown.iter_mut().zip([blue, green, red, u8::MAX]) {
                *part = *part * (1.0 - alpha) + f32::from(channel) * alpha;
            }
        }

        *pixel = shown.map(|part| part.round().clamp(0.0, 255.0) as u8);
    }

    Picture::from(pixels)
}

pub fn units(sheet: &mut Sheet<Message>) -> Vec<Row<Message>> {
    let automatic = words::as_the_language();

    vec![
        sheet.choice(
            words::unit_temperature(),
            "",
            &[
                (automatic, None),
                (words::unit_celsius_full(), Some(Degrees::Celsius)),
                (words::unit_fahrenheit_full(), Some(Degrees::Fahrenheit)),
            ],
            |settings| &mut settings.weather.temperature,
        ),
        sheet.choice(
            words::unit_wind(),
            "",
            &[
                (automatic, None),
                (
                    WindUnit::KilometresPerHour.symbol(),
                    Some(Fast::KilometresAnHour),
                ),
                (WindUnit::MilesPerHour.symbol(), Some(Fast::MilesAnHour)),
                (
                    WindUnit::MetresPerSecond.symbol(),
                    Some(Fast::MetresASecond),
                ),
                (WindUnit::Knots.symbol(), Some(Fast::Knots)),
            ],
            |settings| &mut settings.weather.wind,
        ),
        sheet.choice(
            words::unit_rain(),
            "",
            &[
                (automatic, None),
                (words::unit_mm_full(), Some(Deep::Millimetres)),
                (words::unit_in_full(), Some(Deep::Inches)),
            ],
            |settings| &mut settings.weather.precipitation,
        ),
    ]
}
