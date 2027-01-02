use std::{rc::Rc, sync::Arc};

use jiff::{Timestamp, ToSpan, ZonedDateTime, tz::TimeZone};
use vde_dates::Dates;
use vde_programs::{DrawnIcons, Kinds, WantedIcon};
use vde_toolkit::{
    Area, Carried, Chosen, Drawn, Element, Many, Menus, Picks, Tone,
    widgets::{Ink, Rect, Sketch, mixed, named},
};
use vde_words::{common, sized};

use super::{
    menus,
    parts::{View, colour_of, no_picture_yet, rail_of},
};
use crate::{
    app::{FetchApp, Message, kind_of},
    fetches::{Download, Number, Stand, Told},
    words,
};

pub const ROW: f32 = 34.0;
const PICTURE: u32 = 20;
const BESIDE: f32 = 8.0;
const INSIDE: f32 = 10.0;
const BETWEEN: f32 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Columns {
    name: Rect,
    size: Option<Rect>,
    progress: Option<Rect>,
    speed: Option<Rect>,
    last: Rect,
}

struct Listed {
    told: Told,
    shown: Rc<Vec<usize>>,
    icons: Rc<DrawnIcons>,
    kinds: Arc<Kinds>,
    chosen: Rc<Chosen>,
    menu: Menus<Message>,
    now: ZonedDateTime,
    dates: Dates,
    grown: f32,
}

impl Columns {
    fn within(rect: Rect, of: impl Fn(f32) -> f32) -> Self {
        const SIZE: f32 = 64.0;
        const PROGRESS: (f32, f32) = (110.0, 150.0);
        const SPEED: f32 = 72.0;
        const LAST: f32 = 96.0;
        const ALL_FROM: f32 = 600.0;
        const PROGRESS_FROM: f32 = 380.0;

        let (has_all, has_progress) = (rect.width >= of(ALL_FROM), rect.width >= of(PROGRESS_FROM));
        let mut right = rect.right();

        let mut takes = |wide: f32| {
            let cell = Rect {
                x: right - of(wide),
                width: of(wide),
                ..rect
            };

            right = cell.x - of(BETWEEN);
            cell
        };

        let last = takes(LAST);
        let speed = has_all.then(|| takes(SPEED));
        let progress = has_progress.then(|| takes(if has_all { PROGRESS.1 } else { PROGRESS.0 }));
        let size = has_all.then(|| takes(SIZE));

        Self {
            name: Rect {
                width: (right - rect.x).max(0.0),
                ..rect
            },
            size,
            progress,
            speed,
            last,
        }
    }
}

impl Listed {
    fn download(&self, place: usize) -> Option<&Arc<Download>> {
        self.told.downloads.get(*self.shown.get(place)?)
    }

    fn element(&self, place: usize) -> View {
        let Some(download) = self.download(place) else {
            return Element::Spread;
        };
        let number = download.number;
        let is_chosen = self.chosen.holds(place);
        let kind = kind_of(&self.kinds, &download.name, download.has_files);

        let picture = self.icons.of(WantedIcon::at(kind, PICTURE));
        let (last, tone) = last_of(download, &self.now, &self.dates);
        let size = download.size.map(sized).unwrap_or_default();

        let spoken = [download.name.as_str(), &size, &last].join(", ");

        let (drawn, grown) = (Arc::clone(download), self.grown);

        let inner = Element::Drawn(Drawn {
            wide: None,
            tall: ROW,
            draw: Rc::new(move |rect, on| {
                let columns = Columns::within(rect, |length| on.of(length * grown));
                let side = PICTURE as f32;

                let sign = Rect {
                    width: on.of(side),
                    ..columns.name
                };

                match &picture {
                    Some(picture) => on.picture_amid(sign, sign.width, picture),
                    None => no_picture_yet(sign, side, on),
                }

                let behind = if is_chosen {
                    mixed(on.wear.ground, on.wear.accent, 0.2)
                } else {
                    on.wear.ground
                };
                let ink = |tone: Tone, on: &Sketch<'_>| {
                    let tone = if is_chosen && tone != Tone::Danger {
                        Tone::Accent
                    } else {
                        tone
                    };

                    Ink::of(colour_of(tone, on.wear), behind)
                };

                let left = sign.right() + on.of(BETWEEN);
                let name = Rect {
                    x: left,
                    width: (columns.name.right() - left).max(0.0),
                    ..columns.name
                };

                on.left(name, &drawn.name, ink(Tone::Plain, on));

                if let Some(cell) = columns.size {
                    on.right(cell, &size, ink(Tone::Faint, on).small());
                }

                if let Some(cell) = columns.progress {
                    draw_the_progress((&drawn, grown), cell, ink(Tone::Faint, on).small(), on);
                }

                if let Some(cell) = columns.speed.filter(|_| drawn.stand == Stand::Downloading) {
                    let speed = words::by_second(sized(drawn.speed));

                    on.right(cell, &speed, ink(Tone::Plain, on).small());
                }

                on.right(columns.last, &last, ink(tone, on).small());
            }),
        });

        let row = Area {
            around: (INSIDE, 0.0),
            least: ROW,
            is_chosen,
            menu: Some(Rc::clone(&self.menu)),
            ..Area::of(key_of_a_row(number), inner.spoken(spoken))
        };
        let row = Element::from(row);

        if matches!(download.stand, Stand::Finished { .. }) {
            row
        } else {
            row.shuffled(format!("download {number}"), move |shuffle| {
                Message::Carried(number, shuffle)
            })
        }
    }
}

pub fn key_of_a_row(number: Number) -> String {
    format!("row of {number}")
}

pub fn heads(app: &FetchApp) -> View {
    const TALL: f32 = 30.0;

    let grown = app.grown();
    let inner = Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(move |rect, on| {
            let columns = Columns::within(rect, |length| on.of(length * grown));
            let ink = Ink::of(on.wear.faint, on.wear.ground).small().bold();

            on.left(columns.name, common::name(), ink);

            if let Some(cell) = columns.size {
                on.right(cell, words::size(), ink);
            }

            if let Some(cell) = columns.progress {
                on.left(cell, words::progress(), ink);
            }

            if let Some(cell) = columns.speed {
                on.right(cell, words::speed(), ink);
            }

            on.right(columns.last, words::time_left(), ink);
        }),
    });
    Element::around(BESIDE + INSIDE, 0.0, inner)
}

pub fn rows(app: &FetchApp) -> View {
    const ABOVE: f32 = 6.0;

    let chosen = Rc::new(app.chosen.clone());
    let listed = Rc::new(Listed {
        told: app.told.clone(),
        shown: Rc::clone(&app.shown),
        icons: Rc::clone(&app.icons),
        kinds: Arc::clone(&app.kinds),
        chosen: Rc::clone(&chosen),
        menu: menus::of_what_is_chosen(app),
        now: ZonedDateTime::now(),
        dates: app.dates,
        grown: app.grown(),
    });
    let (made, kept, given) = (
        Rc::clone(&listed),
        Rc::clone(&listed),
        app.chosen_downloads(),
    );

    let many = Element::Many(Many {
        count: app.shown.len(),
        wide: None,
        tall: ROW,
        is_a_table: true,
        made: Rc::new(move |place| made.element(place)),
        picks: Some(Picks {
            chosen,
            has_the_keys: true,
            said: Rc::new(Message::Picked),
            menu: Some(menus::of_the_list(app)),
            gives: Some(Rc::new(move || Carried {
                paths: given
                    .iter()
                    .filter(|download| download.stand.is_finished())
                    .map(|download| download.path())
                    .collect(),
                seen: None,
            })),
        }),
        naming: None,
        named: Some(Rc::new(move |place| {
            kept.download(place)
                .map_or(0, |download| named(("download", download.number)))
        })),
    });

    Element::scrolled(
        format!("downloads {}", app.place.key()),
        Element::around(BESIDE, ABOVE, many),
    )
}

pub fn draw_the_parts(
    download: &Download,
    rail: Rect,
    (radius, lies_where_it_is): (f32, bool),
    on: &mut Sketch<'_>,
) {
    let ground = rail_of(on.wear);
    let ink = if download.stand.is_running() {
        on.wear.accent
    } else {
        on.wear.faint
    };

    on.fill(rail, ground, radius);

    let whole = [(0.0, download.share().unwrap_or_default())];
    let parts: &[(f32, f32)] = if download.parts.is_empty() {
        &whole
    } else {
        &download.parts
    };
    let gap = on.of(1.5);
    let mut packed = 0.0;

    for (from, until) in parts {
        let long = until - from;
        let from = if lies_where_it_is { *from } else { packed };

        packed += long;

        let wide = (long * rail.width - gap).max(gap.min(long * rail.width));
        let part = Rect {
            x: rail.x + from * rail.width,
            width: wide,
            ..rail
        };

        on.fill(part, ink, radius.min(wide / 2.0).min(rail.height / 2.0));
    }
}

fn draw_the_progress(
    (download, grown): (&Download, f32),
    cell: Rect,
    ink: Ink,
    on: &mut Sketch<'_>,
) {
    const TALL: f32 = 4.0;
    const SHARE: f32 = 34.0;
    const BEFORE_THE_SHARE: f32 = 10.0;

    if download.stand.is_finished() {
        on.left(cell, words::finished(), ink);
        return;
    }

    let has_any = match download.stand {
        Stand::Starting | Stand::Downloading | Stand::Checking => true,
        Stand::Paused | Stand::TriesAgain => download.done > 0,
        _ => false,
    };

    let Some(share) = download.share().filter(|_| has_any) else {
        return;
    };
    let (tall, taken) = (on.of(TALL), on.of(SHARE * grown));

    let rail = Rect {
        y: (cell.y + (cell.height - tall) / 2.0).round(),
        width: (cell.width - taken - on.of(BEFORE_THE_SHARE)).max(0.0),
        height: tall,
        ..cell
    };

    draw_the_parts(download, rail, (on.of(1.0), false), on);
    on.right(cell, &words::percent(u64::from((share * 100.0) as u8)), ink);
}

fn last_of(download: &Download, now: &ZonedDateTime, dates: &Dates) -> (String, Tone) {
    let quiet = |text: &str| (text.to_owned(), Tone::Faint);

    match &download.stand {
        Stand::Waiting => quiet(words::waiting()),
        Stand::WaitsForTheHour => quiet(words::scheduled()),
        Stand::TriesAgain => quiet(words::retrying()),
        Stand::Starting => quiet(words::starting()),
        Stand::Checking => quiet(words::checking()),
        Stand::Sharing => quiet(words::sharing()),
        Stand::Paused => quiet(words::paused()),
        Stand::NeedsSignIn { .. } => (words::sign_in_needed().to_owned(), Tone::Danger),
        Stand::NameTaken => (words::name_taken().to_owned(), Tone::Danger),
        Stand::Failed(why) => (why.short.clone(), Tone::Danger),

        Stand::Downloading => (
            download
                .time_left
                .map(|left| lasting(left.as_secs()))
                .unwrap_or_default(),
            Tone::Plain,
        ),

        Stand::Finished { at } => {
            let at = Timestamp::try_from(*at)
                .map(|at| at.to_zoned_datetime(TimeZone::system()))
                .map(|at| when(&at, now, dates))
                .unwrap_or_default();

            (at, Tone::Faint)
        }
    }
}

pub fn when(at: &ZonedDateTime, now: &ZonedDateTime, dates: &Dates) -> String {
    const CLEAR_WITHOUT_THE_YEAR: i64 = 180;

    let yesterday = now.date().checked_sub(1.day()).ok();

    if at.date() == now.date() {
        dates.time(at.time())
    } else if Some(at.date()) == yesterday {
        common::yesterday().to_owned()
    } else if at.date() > now.date().saturating_sub(CLEAR_WITHOUT_THE_YEAR.days()) {
        dates.day_and_month_in_short(at.date())
    } else {
        dates.date_in_short(at.date())
    }
}

pub fn lasting(seconds: u64) -> String {
    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;

    match seconds {
        ..MINUTE => words::seconds(seconds.max(1)),
        MINUTE..HOUR => words::minutes(seconds.div_ceil(MINUTE)),

        HOUR..DAY => {
            let minutes = seconds % HOUR / MINUTE;

            if minutes == 0 {
                words::hours(seconds / HOUR)
            } else {
                words::hours_and_minutes(seconds / HOUR, minutes)
            }
        }

        _ => words::days(seconds / DAY),
    }
}

#[cfg(test)]
mod tests {
    use vde_toolkit::widgets::Rect;

    use super::{Columns, lasting};

    fn columns(width: f32, scale: f32) -> Columns {
        Columns::within(Rect::new(0.0, 0.0, width, 34.0), |length| length * scale)
    }

    #[test]
    fn size_and_speed_give_way_first_and_then_the_progress() {
        let all = columns(786.0, 1.0);

        assert!(all.size.is_some() && all.speed.is_some() && all.progress.is_some());

        let narrow = columns(462.0, 1.0);

        assert!(narrow.size.is_none() && narrow.speed.is_none());
        assert_eq!(narrow.progress.unwrap().width, 110.0);
        assert!(columns(340.0, 1.0).progress.is_none());
    }

    #[test]
    fn no_column_lies_on_another_in_larger_text_either() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let all = columns(1400.0, scale);
            let cells = [all.size, all.progress, all.speed, Some(all.last)];
            let mut left = all.name.right();

            for cell in cells.into_iter().flatten() {
                assert!(cell.x > left);

                left = cell.right();
            }
        }
    }

    #[test]
    fn a_day_is_told_with_its_year_only_once_that_is_needed_to_know_it() {
        vde_words::settle(Some(vde_words::Language::English));

        let on = |day: &str| {
            let dates = vde_dates::Dates::default();
            let at = |day: &str| {
                day.parse::<jiff::civil::DateTime>()
                    .unwrap()
                    .to_zoned_datetime(jiff::tz::TimeZone::UTC)
                    .unwrap()
            };

            super::when(&at(day), &at("2027-01-01T12:00"), &dates)
        };

        assert!(!on("2026-12-30T10:00").contains("2026"));
        assert!(on("2026-02-03T10:00").contains("2026"));
        assert_eq!(on("2026-12-31T10:00"), "Yesterday");
    }

    #[test]
    fn the_time_left_is_told_in_the_largest_two_units_that_matter() {
        vde_words::settle(Some(vde_words::Language::English));

        assert_eq!(lasting(0), "1 s");
        assert_eq!(lasting(9), "9 s");
        assert_eq!(lasting(150), "3 min");
        assert_eq!(lasting(3 * 3600 + 40 * 60), "3 h 40 min");
        assert_eq!(lasting(7200), "2 h");
        assert_eq!(lasting(200_000), "2 d");
    }
}
