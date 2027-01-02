use std::{cell::Cell, rc::Rc};

use jiff::Timestamp;
use vde_sky::{Forecast, HourPoint};
use vde_toolkit::{
    Area, Drawn, Element, Ground, Steered, Voiced,
    widgets::{Ink, Rect, Size, Sketch, mixed},
};

use super::{Room, View};
use crate::{
    app::{Message, Weather},
    told::{self, Fallen, SunEvent, Telling},
    words,
};

pub const TALL: f32 = 186.0;
const INSIDE: f32 = 174.0;
const ABOVE: f32 = 6.0;
const END: f32 = 10.0;
const BASE: f32 = 142.0;
const WARMEST: f32 = 34.0;
const COLDEST: f32 = 74.0;
const FLOOR: f32 = 82.0;
const LEAST_RANGE: f32 = 6.5;
const RAIN_HIGH: f32 = 46.0;
const PER_MM: f32 = 13.0;
const BAR: f32 = 14.0;
const LABELS: f32 = 160.0;
const NIGHT: f32 = 0.035;
const EVERY: [usize; 5] = [3, 4, 6, 8, 12];
const BETWEEN_LABELS: f32 = 8.0;
const CARD_WIDE: f32 = 232.0;
const CARD_ROW: f32 = 22.0;
const NAMES: f32 = 86.0;

struct Chart {
    hours: Vec<HourPoint>,
    events: Vec<SunEvent>,
    nights: Vec<(f32, f32)>,
    telling: Telling,
    now: Timestamp,
    lit: Option<usize>,
    share: f32,
    lies: Rc<Cell<Rect>>,
}

pub fn view(app: &Weather, forecast: &Forecast, room: Room) -> View {
    let now = app.now();
    let hours = told::hours_from(forecast, now).to_vec();
    let events = told::sun_events(forecast, &hours);

    let nights = told::nights(&hours, &events);

    let chart = Chart {
        hours,
        events,
        nights,
        telling: app.telling_for(forecast),
        now,
        lit: app.stepped.or(app.pointed),
        share: room.share,
        lies: Rc::clone(&app.chart),
    };

    let graph = Element::Drawn(Drawn {
        wide: None,
        tall: INSIDE * room.share,
        draw: Rc::new(move |rect, on| chart.draw(rect, on)),
    });
    let steered = graph.steered(Steered {
        key: "hours".to_owned(),
        name: words::next_24_hours().to_owned(),
        told: words::hours_told().to_owned(),
        is_holding: false,
        said: Rc::new(Message::Steps),
    });

    Area {
        ground: Ground::Card,
        around: (12.0, 6.0),
        ..Area::of("chart", steered)
    }
    .into()
}

pub fn in_words(app: &Weather) -> Vec<Voiced<Message>> {
    let Some(forecast) = app
        .opened_place()
        .and_then(|place| app.known_of(place)?.forecast.as_deref())
    else {
        return Vec::new();
    };

    let hours = told::hours_from(forecast, app.now());
    let telling = app.telling_for(forecast);
    let chart = app.chart.get();

    let wide = chart.width / hours.len().max(1) as f32;
    let all = hours.len();

    hours
        .iter()
        .enumerate()
        .map(|(at, hour)| Voiced::Item {
            rect: Rect::new(chart.x + at as f32 * wide, chart.y, wide, chart.height),
            name: telling.hour_in_words(hour),
            about: String::new(),
            place: (at, all),
            is_chosen: app.stepped == Some(at),
            means: Message::Marks(at),
        })
        .collect()
}

impl Chart {
    fn draw(&self, rect: Rect, on: &mut Sketch<'_>) {
        if self.hours.len() < 2 {
            return;
        }

        let share = self.share;
        let tall = |length: f32, on: &Sketch<'_>| on.of(length * share);
        let top = rect.y + tall(ABOVE, on);
        let left = rect.x + on.of(END);
        let wide = (rect.width - 2.0 * on.of(END)).max(1.0);
        let step = wide / (self.hours.len() - 1) as f32;

        let across = |hours: f32| left + hours * step;

        let base = top + tall(BASE, on);

        self.lies
            .set(Rect::new(left, top, wide, tall(LABELS + 4.0, on)));

        let (text, faint, line, ground) =
            (on.wear.text, on.wear.faint, on.wear.line, on.wear.raised);

        let night = mixed(ground, text, NIGHT);

        for (from, to) in &self.nights {
            on.fill(
                Rect::new(across(*from), top, (to - from) * step, base - top),
                night,
                0.0,
            );
        }

        let small = Ink::of(faint, ground).small();
        let line_tall = tall(16.0, on);
        let mut said_until = rect.x;

        for event in &self.events {
            let time = self.telling.time(event.at);
            let label = if event.is_sunset {
                words::sunset_at(time)
            } else {
                words::sunrise_at(time)
            };
            let line_at = across(event.hours_in);
            let takes = on.measure.width_as(Size::Small, false, &label).ceil();
            let beside = on.of(6.0);

            let x = if line_at + beside + takes <= rect.right() {
                line_at + beside
            } else {
                line_at - beside - takes
            };

            if x < said_until.max(rect.x) {
                continue;
            }

            on.left(Rect::new(x, top, takes, line_tall), &label, small);
            said_until = x + takes + on.of(BETWEEN_LABELS);
        }

        self.temperatures(on, top, (left, wide), base);
        self.rain(on, (left, step), base);

        on.fill(Rect::new(left, base, wide, on.thin()), line, 0.0);

        let bold = Ink::of(text, ground).small().bold();

        let widest_time = self.hours.first().map_or(0.0, |hour| {
            let time = self.telling.time(hour.span.end);

            on.measure.width_as(Size::Small, false, &time).ceil()
        });
        let needed = widest_time + on.of(BETWEEN_LABELS);
        let every = EVERY
            .into_iter()
            .find(|every| step * *every as f32 >= needed)
            .unwrap_or(EVERY[EVERY.len() - 1]);
        let half = (step * every as f32 / 2.0).floor();

        for (at, hour) in self.hours.iter().enumerate().step_by(every) {
            let x = across(at as f32);
            let time = if at == 0 {
                words::now().to_owned()
            } else {
                self.telling.time(hour.span.end)
            };
            let temperature = self.telling.temperature(hour.temperature_c);
            let y = self.height_of(at, on, top) - tall(9.0, on) - line_tall + tall(3.0, on);

            let around = Rect::new(x - half, y, 2.0 * half, line_tall);
            let below = Rect::new(
                x - half,
                top + tall(LABELS, on) - tall(12.0, on),
                2.0 * half,
                line_tall,
            );

            if at == 0 {
                let from = x - on.of(2.0);

                on.left(
                    Rect::new(from, y, 2.0 * half, line_tall),
                    &temperature,
                    bold,
                );
                on.left(
                    Rect::new(from, below.y, 2.0 * half, line_tall),
                    &time,
                    small,
                );
            } else {
                on.middle(around, &temperature, bold);
                on.middle(below, &time, small);
            }
        }

        if let Some(lit) = self.lit.filter(|lit| *lit < self.hours.len()) {
            let x = across(lit as f32).round();

            on.fill(
                Rect::new(
                    x,
                    top + tall(4.0, on),
                    on.thin(),
                    base - top - tall(4.0, on),
                ),
                text,
                0.0,
            );

            let y = self.height_of(lit, on, top).round();
            let accent = on.wear.accent;

            on.dot(Rect::new(x, y, on.thin(), 0.0), 12.0, ground);
            on.dot(Rect::new(x, y, on.thin(), 0.0), 8.0, accent);
            self.card(lit, rect, x, on);
        }
    }

    fn range(&self) -> (f32, f32) {
        let (low, high) = self
            .hours
            .iter()
            .fold((f32::MAX, f32::MIN), |(low, high), hour| {
                (low.min(hour.temperature_c), high.max(hour.temperature_c))
            });

        (low, (high - low).max(LEAST_RANGE))
    }

    fn height_of(&self, at: usize, on: &Sketch<'_>, top: f32) -> f32 {
        let (low, range) = self.range();

        let share = (self.hours[at].temperature_c - low) / range;

        top + on.of((COLDEST - share * (COLDEST - WARMEST)) * self.share)
    }

    fn slope(&self, at: usize) -> f32 {
        let of = |at: usize| self.hours[at].temperature_c;

        if at == 0 || at + 1 >= self.hours.len() {
            return 0.0;
        }

        let (before, after) = (of(at) - of(at - 1), of(at + 1) - of(at));

        if before * after <= 0.0 {
            0.0
        } else {
            2.0 * before * after / (before + after)
        }
    }

    fn temperatures(&self, on: &mut Sketch<'_>, top: f32, (left, wide): (f32, f32), base: f32) {
        const THICK: f32 = 2.0;
        const UNDER_ON_DARK: f32 = 0.07;
        const UNDER_ON_LIGHT: f32 = 0.16;

        let (low, range) = self.range();
        let last = self.hours.len() - 1;
        let step = wide / last as f32;
        let (coldest, warmest) = (on.of(COLDEST * self.share), on.of(WARMEST * self.share));

        let height_at = |across: f32| {
            let hours = (across / step).clamp(0.0, last as f32);
            let at = (hours.floor() as usize).min(last - 1);

            let (part, from, to) = (
                hours - at as f32,
                self.hours[at].temperature_c,
                self.hours[at + 1].temperature_c,
            );
            let (leaves, arrives) = (self.slope(at), self.slope(at + 1));
            let rest = 1.0 - part;

            let value = from * (1.0 + 2.0 * part) * rest * rest
                + leaves * part * rest * rest
                + to * part * part * (3.0 - 2.0 * part)
                - arrives * part * part * rest;

            Some(top + coldest - (value - low) / range * (coldest - warmest))
        };
        let floor = (top + on.of(FLOOR * self.share)).min(base);
        let within = Rect::new(left, top, wide, floor - top);
        let (accent, thick) = (on.wear.accent, on.of(THICK).max(1.0));

        let under = if on.wear.raised.green > on.wear.text.green {
            UNDER_ON_LIGHT
        } else {
            UNDER_ON_DARK
        };

        on.curve(within, thick, accent, under, height_at);
    }

    fn rain(&self, on: &mut Sketch<'_>, (left, step): (f32, f32), base: f32) {
        let fallen: Vec<Option<Fallen>> = self.hours.iter().map(Fallen::of_an_hour).collect();
        let most = fallen
            .iter()
            .flatten()
            .map(|fallen| fallen.height())
            .fold(0.0, f32::max);

        if most <= 0.0 {
            return;
        }

        let per = PER_MM.min(RAIN_HIGH / most);
        let high_of =
            |amount: f32, on: &Sketch<'_>| on.of(amount * per * self.share).max(on.of(2.0));
        let (info, faint, ground) = (on.wear.info, on.wear.faint, on.wear.raised);
        let wide = on.of(BAR).min((step - on.of(4.0)).max(1.0));
        let radius = on.of(3.0);

        let mut largest = None;

        for (at, fallen) in fallen.iter().enumerate() {
            let Some(fallen) = fallen else {
                continue;
            };
            let x = left + at as f32 * step;
            let high = high_of(fallen.height(), on);
            let opacity = if self.lit.is_none_or(|lit| lit == at) {
                1.0
            } else {
                0.5
            };

            on.faded(
                Rect::new((x - wide / 2.0).round(), base - high, wide, high),
                info,
                opacity,
                radius,
            );

            if fallen.height() >= most {
                largest.get_or_insert((x, high, *fallen));
            }
        }

        if let Some((x, high, fallen)) = largest {
            let tall = on.of(16.0 * self.share);

            let amount = fallen.amount(self.telling.units);
            let takes = on.measure.width_as(Size::Small, false, &amount).ceil();
            let from = (x - takes / 2.0).max(left).round();

            on.left(
                Rect::new(from, base - high - tall - on.of(1.0), takes, tall),
                &amount,
                Ink::of(faint, ground).small(),
            );
        }
    }

    fn title_of(&self, hour: &HourPoint) -> String {
        let (today, date) = (
            self.telling.date(self.now),
            self.telling.date(hour.span.end),
        );
        let time = self.telling.time(hour.span.end);

        if date == today {
            words::hour_today(time)
        } else if today.tomorrow().is_ok_and(|tomorrow| tomorrow == date) {
            words::hour_tomorrow(time)
        } else {
            format!("{}, {time}", self.telling.name_of_the_day(date, today))
        }
    }

    fn rows_of(&self, hour: &HourPoint) -> [(&'static str, String); 3] {
        let temperature = self.telling.temperature(hour.temperature_c);
        let felt = hour.apparent_temperature_c.map_or_else(
            || temperature.clone(),
            |felt| words::feels_like(self.telling.temperature(felt), temperature.clone()),
        );
        let chance = hour.precipitation_probability_pct;
        let fallen = Fallen::of_an_hour(hour);
        let (kind, fallen) = match fallen {
            Some(fallen) => {
                let amount = fallen.amount(self.telling.units);
                let amount = chance.map_or(amount.clone(), |chance| {
                    words::rain_and_chance(amount.clone(), u64::from(chance))
                });

                let kind = match fallen {
                    Fallen::Rain(_) => words::rain(),
                    Fallen::Snow(_) => words::snow(),
                };

                (kind, amount)
            }

            None => (
                words::rain(),
                chance.map_or_else(
                    || words::dry().to_owned(),
                    |chance| words::chance(u64::from(chance)),
                ),
            ),
        };

        [
            (words::temperature(), felt),
            (kind, fallen),
            (words::gusts(), self.telling.wind(hour.wind_gusts_kmh)),
        ]
    }

    fn card(&self, lit: usize, within: Rect, line_at: f32, on: &mut Sketch<'_>) {
        let hour = &self.hours[lit];
        let rows = self.rows_of(hour);
        let (text, faint, card) = (on.wear.text, on.wear.faint, on.wear.lifted);

        let row = on.of(CARD_ROW * self.share);
        let (beside, above) = (on.of(12.0), on.of(10.0));
        let names = on.of(NAMES * self.share);
        let widest = rows
            .iter()
            .map(|(_, value)| on.measure.width_as(Size::Small, false, value))
            .fold(0.0, f32::max);

        let wide = on
            .of(CARD_WIDE * self.share)
            .max(names + widest + 2.0 * beside)
            .min(within.width);
        let tall = row * 4.0 + 2.0 * above;

        let away = on.of(16.0);
        let left = if line_at + away + wide <= within.right() {
            line_at + away
        } else {
            (line_at - away - wide).max(within.x)
        };
        let place = Rect::new(
            left.round(),
            (within.y + on.of(10.0)).round(),
            wide.round(),
            tall.min(within.height),
        );

        on.card(place, card, on.of(10.0));

        let mut line = Rect::new(
            place.x + beside,
            place.y + above,
            place.width - 2.0 * beside,
            row,
        );

        on.left(line, &self.title_of(hour), Ink::of(text, card).bold());

        for (name, value) in rows {
            line.y += row;
            on.left(line, name, Ink::of(faint, card).small());
            on.left(
                Rect::new(line.x + names, line.y, line.width - names, row),
                &value,
                Ink::of(text, card).small(),
            );
        }
    }
}
