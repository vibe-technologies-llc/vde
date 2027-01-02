use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use vde_core::{Picture, Pixels, Rgb, Size as PixelSize};
use vde_sky::{Forecast, GALE_GUST_KMH, HourPoint};
use vde_toolkit::{
    Drawn, Element, Steered, Voiced,
    soft_graph::looks_like,
    widgets::{Ink, Rect, Size, Sketch, mixed},
};

use super::{Room, View, is_bright_sky, sign_of};
use crate::{
    app::{Message, Weather},
    told::{self, Fallen, Telling},
    words,
};

const TALL: f32 = 232.0;
const Y0: f32 = 78.0;
const Y1: f32 = 138.0;
const R0: f32 = 198.0;
const RH: f32 = 44.0;
const LEAST_RAIN: f32 = 4.0;
const NIGHT: f32 = 0.035;
const STROKE: f32 = 1.75;
const AREA_TOP_OPACITY: f32 = 0.26;
const VEIL_LEFT: f32 = 0.03;
const VEIL_RIGHT: f32 = 0.07;
const SKY_SIGN: f32 = 20.0;
const RING_OUTER: f32 = 10.0;
const RING_INNER: f32 = 6.0;
const CARD_ROW: f32 = 20.0;

#[derive(Clone, Debug, PartialEq)]
struct CurveKey {
    size: PixelSize,
    scale: f32,
    y0: i32,
    y1: i32,
    r0: i32,
    accent: Rgb,
    ground: Rgb,
    raised: Rgb,
    temps: Vec<i32>,
}

#[derive(Clone, Default)]
pub struct LineCache(Rc<RefCell<Option<(CurveKey, Picture)>>>);

struct Chart {
    hours: Vec<HourPoint>,
    curve_temps: Vec<f32>,
    nights: Vec<(f32, f32)>,
    telling: Telling,
    is_day_view: bool,
    is_narrow: bool,
    lit: Option<usize>,
    share: f32,
    lies: Rc<Cell<Rect>>,
    cache: LineCache,
}

impl LineCache {
    fn picture(&self, key: CurveKey, temps: &[f32]) -> Picture {
        let mut kept = self.0.borrow_mut();

        if let Some((known, picture)) = &*kept
            && *known == key
        {
            return picture.clone();
        }

        let pixels = rasterize_curve(&key, temps);
        let picture = Picture::from(pixels);

        *kept = Some((key, picture.clone()));
        picture
    }
}

pub fn view(app: &Weather, forecast: &Forecast, room: Room) -> View {
    let (hours, curve_hours) = app.shown_hours(forecast);
    let hours = hours.to_vec();
    let curve_temps: Vec<f32> = curve_hours.iter().map(|hour| hour.temperature_c).collect();
    let events = told::sun_events(forecast, &hours);

    let nights = told::nights(&hours, &events);
    let is_day_view = app.chosen_day_of(forecast).is_some();

    let chart = Chart {
        hours,
        curve_temps,
        nights,
        telling: app.telling_for(forecast),
        is_day_view,
        is_narrow: room.is_narrow,
        lit: app.stepped.or(app.pointed),
        share: room.share,
        lies: Rc::clone(&app.chart),
        cache: app.line_cache.clone(),
    };

    let graph = Element::Drawn(Drawn {
        wide: None,
        tall: TALL * room.share,
        draw: Rc::new(move |rect, on| chart.draw(rect, on)),
    });

    graph.steered(Steered {
        key: "hours".to_owned(),
        name: words::next_24_hours().to_owned(),
        told: words::hours_told().to_owned(),
        is_holding: false,
        said: Rc::new(Message::Steps),
    })
}

pub fn in_words(app: &Weather) -> Vec<Voiced<Message>> {
    let Some(place) = app.shown_place() else {
        return Vec::new();
    };
    let Some(forecast) = app
        .known_of(&place)
        .and_then(|known| known.forecast.as_deref())
    else {
        return Vec::new();
    };

    let (hours, _) = app.shown_hours(forecast);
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
        let scaled = |length: f32, on: &Sketch<'_>| on.of(length * share);
        let left = rect.x.round();
        let top = rect.y.round();
        let wide = (rect.right().round() - left).max(1.0);
        let tall = (rect.bottom().round() - top).max(1.0);

        let r0 = top + scaled(R0, on);
        let y0 = top + scaled(Y0, on);
        let y1 = top + scaled(Y1, on);

        let x_of = |hour: f32| left + hour / 24.0 * wide;

        self.lies.set(Rect::new(left, top, wide, tall));

        let (text, ground, raised, accent) =
            (on.wear.text, on.wear.ground, on.wear.raised, on.wear.accent);

        let night_colour = mixed(ground, text, NIGHT);
        let night_radius = on.of(8.0);

        for &(from, to) in &self.nights {
            let x_from = x_of(from.max(0.0));
            let x_to = x_of(to.min(24.0));

            if x_to > x_from {
                on.fill(
                    Rect::new(x_from, top, x_to - x_from, r0 - top),
                    night_colour,
                    night_radius,
                );
            }
        }

        let (low, high) = self.range();

        let y_of = |temp: f32| y1 - (temp - low) / (high - low).max(1.0) * (y1 - y0);

        let key = CurveKey {
            size: PixelSize {
                width: wide as i32,
                height: (r0 - top + on.thin()).round() as i32,
            },
            scale: on.measure.scale,
            y0: (y0 - top).round() as i32,
            y1: (y1 - top).round() as i32,
            r0: (r0 - top).round() as i32,
            accent,
            ground,
            raised,
            temps: self
                .curve_temps
                .iter()
                .map(|temp| (temp * 100.0).round() as i32)
                .collect(),
        };

        let largest_rain = self.draw_rain_bars(on, (left, wide), r0);

        let picture = self.cache.picture(key, &self.curve_temps);

        on.picture(
            Rect::new(left, top, wide, (r0 - top + on.thin()).round()),
            &picture,
        );

        if let Some((peak_at, fallen)) = largest_rain {
            self.draw_rain_label(on, (left, wide), r0, peak_at, fallen);
        }

        if !self.is_day_view {
            let dot_x = left + on.of(5.0);
            let dot_y = y_of(self.hours[0].temperature_c);

            let center = Rect::new(dot_x, dot_y, 0.0, 0.0);

            on.dot(center, RING_OUTER, accent);
            on.dot(center, RING_INNER, ground);
        }

        self.draw_ticks(on, (left, top, wide), r0, y_of);

        if let Some(lit) = self.lit.filter(|lit| *lit < self.hours.len()) {
            let line_x = if lit == 0 {
                left + on.of(5.0)
            } else {
                x_of(lit as f32).round()
            };

            on.faded(
                Rect::new(line_x, top + scaled(50.0, on), on.thin(), scaled(130.0, on)),
                text,
                0.45,
                0.0,
            );

            self.draw_hint(lit, Rect::new(left, top, wide, tall), line_x, on);
        }
    }

    fn range(&self) -> (f32, f32) {
        self.curve_temps
            .iter()
            .fold((f32::MAX, f32::MIN), |(low, high), &temp| {
                (low.min(temp), high.max(temp))
            })
    }

    fn draw_rain_bars(
        &self,
        on: &mut Sketch<'_>,
        (left, wide): (f32, f32),
        r0: f32,
    ) -> Option<(usize, Fallen)> {
        let fallen: Vec<Option<Fallen>> = self.hours.iter().map(Fallen::of_an_hour).collect();
        let peak_amount = fallen
            .iter()
            .flatten()
            .map(|fallen| fallen.height())
            .fold(0.0_f32, f32::max);

        if peak_amount <= 0.0 {
            return None;
        }

        let most = peak_amount.max(LEAST_RAIN);
        let rh = on.of(RH * self.share);
        let step = wide / 24.0;
        let bar_wide = (step - on.of(4.0)).max(on.of(2.0));
        let radius = on.of(3.0);
        let (info, ground) = (on.wear.info, on.wear.ground);

        let mut largest = None;

        for (at, fallen) in fallen.iter().enumerate() {
            let Some(fallen) = fallen else {
                continue;
            };
            let amount = fallen.height();
            let bar_h = (amount / most * rh).max(on.of(3.0)).round();
            let bar_x = (left + at as f32 * step + on.of(2.0)).round();
            let colour = mixed(ground, info, 0.40 + (amount / most) * 0.45);

            let bar = Rect::new(bar_x, r0 - bar_h, bar_wide.round(), bar_h);

            on.fill(bar, colour, radius);

            if bar_h > radius {
                on.fill(
                    Rect::new(bar.x, r0 - radius, bar.width, radius),
                    colour,
                    0.0,
                );
            }

            if amount >= peak_amount {
                largest.get_or_insert((at, *fallen));
            }
        }

        largest
    }

    fn draw_rain_label(
        &self,
        on: &mut Sketch<'_>,
        (left, wide): (f32, f32),
        r0: f32,
        peak_at: usize,
        fallen: Fallen,
    ) {
        let rh = on.of(RH * self.share);
        let step = wide / 24.0;
        let (info, ground) = (on.wear.info, on.wear.ground);
        let amount = fallen.amount(self.telling.units);
        let small_h = on.measure.letters(Size::Small).height;
        let label_w = on.measure.width_as(Size::Small, false, &amount).ceil();
        let center_x = (left + (peak_at as f32 + 0.5) * step).min(left + wide - on.of(40.0));

        let label_x = (center_x - label_w / 2.0)
            .clamp(left, (left + wide - label_w).max(left))
            .round();
        let label_y = (r0 - rh - on.of(17.0 * self.share)).round();

        on.left(
            Rect::new(label_x, label_y, label_w, small_h),
            &amount,
            Ink::of(info, ground).small(),
        );
    }

    fn draw_ticks(
        &self,
        on: &mut Sketch<'_>,
        (left, top, wide): (f32, f32, f32),
        r0: f32,
        y_of: impl Fn(f32) -> f32,
    ) {
        let share = self.share;
        let scaled = |length: f32, on: &Sketch<'_>| on.of(length * share);
        let step = wide / 24.0;
        let base_every = if self.is_narrow { 4 } else { 3 };
        let sample_time = self.telling.time(self.hours[0].span.end);
        let first_wind = self.telling.wind(self.hours[0].wind_speed_kmh);
        let time_w = on.measure.width_as(Size::Small, false, &sample_time).ceil();
        let wind_w = on.measure.width_as(Size::Small, false, &first_wind).ceil() + on.of(12.0);

        let needed = time_w.max(wind_w) + on.of(8.0);
        let every = [base_every, 4, 6, 8, 12]
            .into_iter()
            .find(|&n| n >= base_every && step * n as f32 >= needed)
            .unwrap_or(12);

        let (text, faint, ground) = (on.wear.text, on.wear.faint, on.wear.ground);
        let small_h = on.measure.letters(Size::Small).height;
        let plain_h = on.measure.letters(Size::Plain).height;
        let sign_side = on.of(SKY_SIGN);
        let half = (step * every as f32 / 2.0).floor();
        let inset = on.of(8.0);

        for (at, hour) in self.hours.iter().enumerate().step_by(every) {
            let is_first = at == 0;
            let is_now = is_first && !self.is_day_view;
            let x = left + at as f32 * step;

            let time = if is_now {
                words::now().to_owned()
            } else {
                self.telling.time(hour.span.end)
            };
            let time_ink = if is_now {
                Ink::of(text, ground).small().bold()
            } else {
                Ink::of(faint, ground).small()
            };
            let time_y = top + scaled(6.0, on);

            if is_first {
                on.left(
                    Rect::new(left + inset, time_y, 2.0 * half, small_h),
                    &time,
                    time_ink,
                );
            } else {
                on.middle(
                    Rect::new(x - half, time_y, 2.0 * half, small_h),
                    &time,
                    time_ink,
                );
            }

            let sign = sign_of(hour.sky, hour.is_day);
            let sign_ink = if is_bright_sky(hour.sky, hour.is_day) {
                text
            } else {
                faint
            };
            let sign_x = if is_first {
                left + inset
            } else {
                (x - sign_side / 2.0).round()
            };

            on.icon(
                Rect::new(sign_x, top + scaled(26.0, on), sign_side, sign_side),
                sign,
                sign_ink,
                ground,
            );

            let temperature = self.telling.temperature(hour.temperature_c);
            let temp_y = y_of(hour.temperature_c) - scaled(24.0, on);

            if is_first {
                on.left(
                    Rect::new(left + inset, temp_y, 2.0 * half, plain_h),
                    &temperature,
                    Ink::of(text, ground).bold(),
                );
            } else {
                on.middle(
                    Rect::new(x - half, temp_y, 2.0 * half, plain_h),
                    &temperature,
                    Ink::of(text, ground).bold(),
                );
            }

            let wind = if is_first {
                self.telling.wind(hour.wind_speed_kmh)
            } else {
                self.telling.wind_value(hour.wind_speed_kmh)
            };
            let wind_y = r0 + scaled(10.0, on);

            if is_first {
                on.left(
                    Rect::new(left + inset, wind_y, 2.0 * half, small_h),
                    &wind,
                    Ink::of(faint, ground).small(),
                );
            } else {
                on.middle(
                    Rect::new(x - half, wind_y, 2.0 * half, small_h),
                    &wind,
                    Ink::of(faint, ground).small(),
                );
            }
        }
    }

    fn rows_of(&self, hour: &HourPoint) -> [(&'static str, String, bool); 4] {
        let temperature = self.telling.temperature(hour.temperature_c);
        let felt = hour.apparent_temperature_c.map_or_else(
            || temperature.clone(),
            |felt| words::feels_like(self.telling.temperature(felt), temperature.clone()),
        );
        let chance = hour.precipitation_probability_pct;
        let (kind, wet) = match Fallen::of_an_hour(hour) {
            Some(fallen) => {
                let amount = fallen.amount(self.telling.units);
                let wet = chance.map_or(amount.clone(), |chance| {
                    words::rain_and_chance(amount, u64::from(chance))
                });
                let kind = match fallen {
                    Fallen::Rain(_) => words::rain(),
                    Fallen::Snow(_) => words::snow(),
                };

                (kind, wet)
            }

            None => (
                words::rain(),
                chance.map_or_else(
                    || words::dry().to_owned(),
                    |chance| words::chance_only(u64::from(chance)),
                ),
            ),
        };
        let wind = self
            .telling
            .wind_with_direction(hour.wind_speed_kmh, hour.wind_direction_deg);
        let gusts = self.telling.wind(hour.wind_gusts_kmh);
        let is_gale = hour.wind_gusts_kmh >= GALE_GUST_KMH;

        [
            (words::temperature(), felt, false),
            (kind, wet, false),
            (words::wind(), wind, false),
            (words::gusts(), gusts, is_gale),
        ]
    }

    fn draw_hint(&self, lit: usize, within: Rect, line_x: f32, on: &mut Sketch<'_>) {
        let hour = &self.hours[lit];
        let title = format!(
            "{} \u{b7} {}",
            self.telling.time(hour.span.end),
            hour.sky.name(hour.is_day)
        );
        let rows = self.rows_of(hour);
        let (text, faint, warning, card) =
            (on.wear.text, on.wear.faint, on.wear.warning, on.wear.raised);

        let row_h = on.of(CARD_ROW * self.share);
        let title_h = on.measure.letters(Size::Plain).height;
        let title_gap = on.of(4.0);
        let (pad_x, pad_y) = (on.of(10.0), on.of(7.0));
        let col_gap = on.of(18.0);

        let title_w = on.measure.width_as(Size::Plain, true, &title).ceil();
        let max_name = rows
            .iter()
            .map(|(name, _, _)| on.measure.width_as(Size::Plain, false, name).ceil())
            .fold(0.0_f32, f32::max);
        let max_val = rows
            .iter()
            .map(|(_, value, _)| on.measure.width_as(Size::Plain, false, value).ceil())
            .fold(0.0_f32, f32::max);

        let inner_w = title_w.max(max_name + col_gap + max_val);
        let wide = (inner_w + 2.0 * pad_x).min(within.width);
        let tall =
            (title_h + title_gap + row_h * rows.len() as f32 + 2.0 * pad_y).min(within.height);

        let away = on.of(12.0);
        let left = if line_x + away + wide <= within.right() {
            line_x + away
        } else {
            (line_x - away - wide).max(within.x)
        };
        let top = (within.y + on.of(74.0 * self.share)).min((within.bottom() - tall).max(within.y));

        let place = Rect::new(left.round(), top.round(), wide.round(), tall.round());

        on.card(place, card, on.of(8.0));

        let inner_x = place.x + pad_x;
        let inner_w = (place.width - 2.0 * pad_x).max(0.0);
        let mut y = place.y + pad_y;

        on.left(
            Rect::new(inner_x, y, inner_w, title_h),
            &title,
            Ink::of(text, card).bold(),
        );
        y += title_h + title_gap;

        for (name, value, is_warn) in rows {
            let line = Rect::new(inner_x, y, inner_w, row_h);

            on.left(line, name, Ink::of(faint, card));
            on.right(
                line,
                &value,
                Ink::of(if is_warn { warning } else { text }, card),
            );
            y += row_h;
        }
    }
}

fn hermite_slopes(points: &[(f32, f32)]) -> Vec<f32> {
    let count = points.len();

    if count < 2 {
        return vec![0.0; count];
    }

    let secants: Vec<f32> = points
        .windows(2)
        .map(|pair| (pair[1].1 - pair[0].1) / (pair[1].0 - pair[0].0).max(f32::EPSILON))
        .collect();

    (0..count)
        .map(|at| {
            if at == 0 {
                secants[0]
            } else if at + 1 == count {
                secants[count - 2]
            } else {
                let (before, after) = (secants[at - 1], secants[at]);

                if before * after <= 0.0 {
                    0.0
                } else {
                    2.0 * before * after / (before + after)
                }
            }
        })
        .collect()
}

fn hermite_at(points: &[(f32, f32)], slopes: &[f32], x: f32) -> Option<f32> {
    let next = points.partition_point(|(px, _)| *px < x);

    match (
        next.checked_sub(1).and_then(|i| points.get(i)),
        points.get(next),
    ) {
        (Some(&(ax, ay)), Some(&(bx, by))) => {
            let span = (bx - ax).max(f32::EPSILON);
            let t = ((x - ax) / span).clamp(0.0, 1.0);
            let r = 1.0 - t;

            Some(
                ay * (1.0 + 2.0 * t) * r * r
                    + slopes[next - 1] * span * t * r * r
                    + by * t * t * (3.0 - 2.0 * t)
                    - slopes[next] * span * t * t * r,
            )
        }

        (None, Some(&(_, ay))) => Some(ay),
        (Some(&(_, by)), None) => Some(by),
        (None, None) => None,
    }
}

fn rasterize_curve(key: &CurveKey, temps: &[f32]) -> Pixels {
    let (wide, tall) = (
        key.size.width.max(1) as usize,
        key.size.height.max(1) as usize,
    );

    let mut pixels = Pixels::clear(PixelSize {
        width: wide as i32,
        height: tall as i32,
    });

    if temps.len() < 2 {
        return pixels;
    }

    let (low, high) = temps
        .iter()
        .fold((f32::MAX, f32::MIN), |(lo, hi), &t| (lo.min(t), hi.max(t)));

    let span = (high - low).max(1.0);
    let (y0, y1, r0) = (key.y0 as f32, key.y1 as f32, key.r0 as f32);
    let w = wide as f32;

    let points: Vec<(f32, f32)> = temps
        .iter()
        .enumerate()
        .map(|(i, &t)| (i as f32 / 24.0 * w, y1 - (t - low) / span * (y1 - y0)))
        .collect();
    let slopes = hermite_slopes(&points);

    let last_x = points.last().map_or(w, |&(x, _)| x).min(w);
    let steps = (last_x * 2.0).ceil().max(1.0) as usize;

    let samples: Vec<(f32, f32)> = (0..=steps)
        .filter_map(|at| {
            let x = last_x * at as f32 / steps as f32;

            Some((x, hermite_at(&points, &slopes, x)?))
        })
        .collect();

    let mut stroke = vec![0.0_f32; wide * tall];
    let half = STROKE * key.scale / 2.0;

    for pair in samples.windows(2) {
        cover_segment(&mut stroke, (wide, tall), (pair[0], pair[1]), half);
    }

    let heights: Vec<Option<f32>> = (0..wide)
        .map(|x| {
            let px = x as f32 + 0.5;

            (px <= last_x)
                .then(|| hermite_at(&points, &slopes, px))
                .flatten()
        })
        .collect();

    let left_fade = (VEIL_LEFT * w).max(1.0);
    let right_fade = (VEIL_RIGHT * w).max(1.0);

    let veil_x: Vec<f32> = (0..wide)
        .map(|x| {
            let px = x as f32 + 0.5;
            let from_left = (px / left_fade).clamp(0.0, 1.0);
            let from_right = ((w - px) / right_fade).clamp(0.0, 1.0);

            from_left.min(from_right)
        })
        .collect();

    let vertical_fade: Vec<f32> = (0..tall)
        .map(|y| {
            let py = y as f32 + 0.5;

            if py >= r0 {
                0.0
            } else {
                let share = ((r0 - py) / (r0 - y0).max(1.0)).clamp(0.0, 1.0);

                looks_like(AREA_TOP_OPACITY * share, key.accent, key.ground)
            }
        })
        .collect();

    let axis_y = key.r0.clamp(0, tall as i32 - 1) as usize;
    let axis_rows = (key.scale.round() as usize).max(1);

    for (at, pixel) in pixels.bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (at % wide, at / wide);
        let mut shown = [0.0_f32; 4];

        if let Some(curve_y) = heights[x]
            && (y as f32) < r0
        {
            let below = (y as f32 + 1.0 - curve_y).clamp(0.0, 1.0);
            let alpha = below * vertical_fade[y] * veil_x[x];

            blend(&mut shown, key.accent, alpha);
        }

        if y >= axis_y && y < axis_y + axis_rows {
            blend(&mut shown, key.raised, 1.0);
        }

        let cov = stroke[at];

        if cov > 0.0 {
            blend(&mut shown, key.accent, cov);
        }

        let dither = dither_at(x, y);

        *pixel = shown.map(|part| (part + dither).clamp(0.0, 255.0) as u8);
    }

    pixels
}

fn blend(shown: &mut [f32; 4], colour: Rgb, alpha: f32) {
    if alpha <= 0.0 {
        return;
    }

    let Rgb { red, green, blue } = colour;

    for (part, channel) in shown.iter_mut().zip([blue, green, red, u8::MAX]) {
        *part = *part * (1.0 - alpha) + f32::from(channel) * alpha;
    }
}

fn dither_at(x: usize, y: usize) -> f32 {
    let along = (x as f32).mul_add(0.067_110_56, y as f32 * 0.005_837_15);

    (52.982_918 * along.fract()).fract()
}

fn cover_segment(
    covered: &mut [f32],
    (wide, tall): (usize, usize),
    ((ax, ay), (bx, by)): ((f32, f32), (f32, f32)),
    half: f32,
) {
    let reach = half + 1.0;
    let within = |low: f32, high: f32, side: usize| {
        let from = (low - reach).floor().max(0.0) as usize;
        let to = (high + reach).ceil().max(0.0) as usize;

        from.min(side)..to.min(side)
    };
    let (dx_seg, dy_seg) = (bx - ax, by - ay);

    let len_sq = (dx_seg * dx_seg + dy_seg * dy_seg).max(f32::EPSILON);

    for y in within(ay.min(by), ay.max(by), tall) {
        for x in within(ax.min(bx), ax.max(bx), wide) {
            let (dx, dy) = (x as f32 + 0.5 - ax, y as f32 + 0.5 - ay);

            let share = ((dx * dx_seg + dy * dy_seg) / len_sq).clamp(0.0, 1.0);
            let dist = (dx - dx_seg * share).hypot(dy - dy_seg * share);
            let cell = &mut covered[y * wide + x];

            *cell = cell.max((half + 0.5 - dist).clamp(0.0, 1.0));
        }
    }
}
