use vde_config::{NightLight, OfDay, Settings, When};
use vde_core::Rgb;
use vde_dates::{Dates, Place};
use vde_theme::{Wear, luminance};
use vde_toolkit::{
    Element,
    widgets::{Ink, Rect, Size, Sketch, mixed},
};

use crate::{
    Message, SettingsApp,
    pages::{appearance::sun_of_the_day, times::Moment},
    scenes,
    sheet::{Reach, Row, Sheet},
    words,
};

const A_DAY: f32 = 24.0 * 60.0;
const NOON: f32 = 12.0 * 60.0;

#[derive(Clone, Debug)]
struct Night {
    warms_at: Option<(OfDay, OfDay)>,
    told: (String, String),
    warmth: String,
    now: OfDay,
    is_by_the_sun: bool,
    is_on: bool,
}

impl Night {
    fn of(app: &SettingsApp) -> Self {
        let now = jiff::ZonedDateTime::now();
        let night = &app.settings.night_light;
        let dates = Dates::of_the_person(app.settings.time.hours);

        let by_the_sun = app
            .place
            .as_ref()
            .filter(|_| night.when == When::Sunset)
            .map(|place| sun_of_the_day(place, &now));

        let warms_at = match (night.when, by_the_sun) {
            (When::Always, _) => None,
            (_, Some((Some(rise), Some(set)))) => Some((set, rise)),
            _ => Some((night.from, night.to)),
        };
        let told = warms_at.map_or_else(Default::default, |(from, to)| {
            (dates.time_of_day(from), dates.time_of_day(to))
        });

        Self {
            warms_at,
            told,
            warmth: format!("{}\u{a0}K", night.warmth),
            now: OfDay::at(
                now.hour().unsigned_abs().into(),
                now.minute().unsigned_abs().into(),
            ),
            is_by_the_sun: by_the_sun.is_some(),
            is_on: night.is_on,
        }
    }

    fn along(time: OfDay) -> f32 {
        let minutes = f32::from(time.hour()) * 60.0 + f32::from(time.minute());

        ((minutes + NOON) % A_DAY) / A_DAY
    }

    fn warm_at(&self, along: f32, slope: f32) -> f32 {
        let Some((from, to)) = self.warms_at else {
            return 1.0;
        };

        let (from, to) = (Self::along(from), Self::along(to));
        let smooth = |middle: f32| {
            let share = ((along - middle) / (2.0 * slope) + 0.5).clamp(0.0, 1.0);

            share * share * (3.0 - 2.0 * share)
        };

        if from <= to {
            smooth(from) - smooth(to)
        } else {
            1.0 - smooth(to) + smooth(from)
        }
    }

    fn draw(&self, within: Rect, on: &mut Sketch<'_>) {
        const SLOPE: f32 = 0.042;
        const ABOVE: f32 = 20.0;
        const HIGH: f32 = 84.0;
        const THICK: f32 = 1.75;
        const DOT: f32 = 10.0;
        const BELOW: f32 = 8.0;
        const LINE: f32 = 16.0;

        let wear = *on.wear;
        let hot = hot_on(&wear);

        let warm = if self.is_on {
            hot
        } else {
            mixed(wear.bar, wear.faint, 0.6)
        };
        let graph = Rect {
            y: within.y + on.of(ABOVE),
            height: on.of(HIGH),
            ..within
        };
        let thick = on.of(THICK);

        let depth_at = |column: f32| self.warm_at(column / graph.width, SLOPE);

        shade_above(&depth_at, graph, warm, on);
        on.curve(graph, thick, warm, 0.0, |column| {
            Some(graph.y + graph.height * depth_at(column))
        });

        let along = Self::along(self.now);
        let side = on.of(DOT);

        let at = Rect::new(
            within.x + within.width * along - side / 2.0,
            graph.y + graph.height * self.warm_at(along, SLOPE) - side / 2.0,
            side,
            side,
        );

        on.fill(at, wear.ground, side / 2.0);
        on.border(at, wear.text, side / 2.0, on.of(2.0));

        let line = Rect {
            y: within.bottom() - on.of(BELOW) - on.of(LINE),
            height: on.of(LINE),
            ..within
        };
        let ink = Ink::of(wear.faint, wear.bar).small();

        let mut write = |along: f32, text: &str, is_first: bool| {
            let written = on.measure.width_in(Size::Small, text);
            let left = if is_first {
                line.x + on.of(10.0)
            } else {
                line.x + line.width * along - written / 2.0
            };

            on.left(
                Rect {
                    x: left,
                    width: written + 1.0,
                    ..line
                },
                text,
                ink,
            );
        };

        if let Some((from, to)) = self.warms_at {
            let (begins, ends) = if self.is_by_the_sun {
                (
                    words::night_light_sunset_at(&self.told.0),
                    words::night_light_sunrise_at(&self.told.1),
                )
            } else {
                (self.told.0.clone(), self.told.1.clone())
            };

            write(Self::along(from), &begins, false);
            write(Self::along(to), &ends, false);
        } else {
            write(0.0, words::always(), true);
        }

        let middle = self.warms_at.map_or(0.5, |(from, to)| {
            let (from, to) = (Self::along(from), Self::along(to));

            if from <= to {
                (from + to) / 2.0
            } else {
                f32::midpoint(from, 1.0)
            }
        });
        let above = Rect {
            x: within.x + within.width * middle - within.width / 4.0,
            y: graph.bottom() - on.of(6.0) - on.of(LINE),
            width: within.width / 2.0,
            height: on.of(LINE),
        };

        let label_ink = if self.is_on { warm } else { wear.faint };

        on.middle(
            above,
            &self.warmth,
            Ink::of(label_ink, wear.bar).small().bold(),
        );
    }
}

fn shade_above(depth_at: &impl Fn(f32) -> f32, graph: Rect, colour: Rgb, on: &mut Sketch<'_>) {
    const BANDS: usize = 24;
    const STEP: f32 = 2.0;
    const MOST: f32 = 0.26;

    let steps = (graph.width / STEP).ceil() as usize;
    let depths: Vec<f32> = (0..steps)
        .map(|step| depth_at((step as f32 + 0.5) * STEP))
        .collect();

    for band in 0..BANDS {
        let (from, to) = (band as f32 / BANDS as f32, (band + 1) as f32 / BANDS as f32);
        let top = (graph.y + graph.height * from).round();

        let tall = (graph.y + graph.height * to).round() - top;

        let mut left = 0;

        for stretch in depths.chunk_by(|one, other| (*one >= to) == (*other >= to)) {
            if stretch[0] >= to {
                let at = Rect::new(
                    graph.x + left as f32 * STEP,
                    top,
                    (stretch.len() as f32 * STEP).min(graph.width - left as f32 * STEP),
                    tall,
                );

                on.faded(at, colour, MOST * to * to, 0.0);
            }

            left += stretch.len();
        }
    }
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    const TALL: f32 = 150.0;
    const BELOW: f32 = 16.0;

    let shown = Night::of(app);
    let mut rows = vec![sheet.switch(
        words::night_light(),
        words::night_light_about(),
        |settings: &mut Settings| &mut settings.night_light.is_on,
    )];

    if app.settings.night_light.is_on {
        rows.extend(of_the_night(sheet, app));
    }

    sheet.picture("", BELOW, graph_of(shown, TALL));
    sheet.group("", rows);
}

fn graph_of(shown: Night, tall: f32) -> Element<Message> {
    scenes::plain(tall, move |within, on| shown.draw(within, on))
}

fn hot_on(wear: &Wear) -> Rgb {
    const ON_DARK: Rgb = Rgb::new(0xe6, 0xad, 0x52);
    const ON_LIGHT: Rgb = Rgb::new(0xdd, 0x94, 0x10);

    if luminance(wear.ground) < 0.5 {
        ON_DARK
    } else {
        ON_LIGHT
    }
}

fn of_the_night(sheet: &mut Sheet, app: &SettingsApp) -> Vec<Row> {
    let (night, place) = (app.settings.night_light, app.place.as_ref());
    let mut options = vec![(words::always(), When::Always)];

    if place.is_some() {
        options.push((words::night_light_sunset(), When::Sunset));
    }

    options.push((words::night_light_chosen_hours(), When::Hours));

    let mut rows = vec![sheet.choice(
        words::night_light_when(),
        &about_when(place),
        &options,
        |settings| &mut settings.night_light.when,
    )];

    let goes_by_hours = match night.when {
        When::Always => false,
        When::Sunset => place.is_none(),
        When::Hours => true,
    };

    if goes_by_hours {
        rows.push(Moment::WarmFrom.row(sheet, &app.settings));
        rows.push(Moment::WarmUntil.row(sheet, &app.settings));
    }

    rows.push(
        sheet
            .number(
                words::night_light_warmth(),
                words::night_light_warmth_about(),
                Reach {
                    least: NightLight::WARMEST,
                    most: NightLight::COOLEST,
                    step: 100.0,
                    unit: "K",
                },
                |settings| &mut settings.night_light.warmth,
            )
            .briefly(),
    );

    rows
}

fn about_when(place: Option<&Place>) -> String {
    place.map_or_else(
        || words::night_light_no_place().to_owned(),
        |Place { city, .. }| words::night_light_sunset_city(city),
    )
}
