use std::{rc::Rc, sync::Arc};

use jiff::{Timestamp, ToSpan, ZonedDateTime, tz::TimeZone};
use vde_core::Rgb;
use vde_dates::Dates;
use vde_programs::{DrawnIcons, Kinds, WantedIcon};
use vde_toolkit::{
    Area, Branch, Carried, Chosen, Drawn, Element, Head, Many, Picks, Room as RoomAround, Tone,
    Wide,
    widgets::{Icon, Ink, Rect, Size, Sketch, mixed, named},
};
use vde_words::{common, sized};

use super::{
    menus, name_of_a_group,
    parts::{
        BESIDE, INSIDE, View, colour_of, draw_a_rail, fill, fixed, no_picture_yet, percent_of,
    },
    sidebar,
};
use crate::{
    app::{Column, FetchApp, Group, Message, Row, kind_of},
    fetches::{Download, Stand, Told},
    words,
};

pub const TALL: f32 = 32.0;
const PICTURE: u32 = 20;
const AFTER_THE_PICTURE: f32 = 10.0;
const BEFORE_THE_PROGRESS: f32 = 8.0;
const WITHIN_A_HEAD: f32 = 11.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Columns {
    size: Option<f32>,
    progress: Option<f32>,
    speed: Option<f32>,
    last: f32,
}

#[derive(Clone, Copy, Debug)]
struct Cells {
    name: Rect,
    size: Option<Rect>,
    progress: Option<Rect>,
    speed: Option<Rect>,
    last: Rect,
}

struct Listed {
    told: Told,
    shown: Rc<Vec<Row>>,
    headings: Vec<usize>,
    icons: Rc<DrawnIcons>,
    kinds: Arc<Kinds>,
    chosen: Rc<Chosen>,
    now: ZonedDateTime,
    dates: Dates,
    columns: Columns,
    folded: Vec<Group>,
    can_be_carried: bool,
}

impl Columns {
    fn of(app: &FetchApp) -> Self {
        let wide = app.size.0 - sidebar::wide(app) - 2.0 * BESIDE;

        Self::within(if app.size.0 > 0.0 { wide } else { f32::MAX }, app.grown())
    }

    fn within(wide: f32, grown: f32) -> Self {
        const LEFT_FOR_THE_NAME: f32 = 200.0;
        const LAST: f32 = 92.0;
        const PROGRESS: (f32, f32) = (128.0, 163.0);
        const SPEED: f32 = 92.0;
        const SIZE: f32 = 80.0;

        let of = |length: f32| length * grown;
        let last = of(LAST);

        let mut left = wide - of(LEFT_FOR_THE_NAME) - last;

        let mut takes = |wide: f32| {
            let fits = left >= wide;

            left -= if fits { wide } else { f32::MAX };
            fits.then_some(wide)
        };

        let least = takes(of(PROGRESS.0));
        let speed = takes(of(SPEED));
        let size = takes(of(SIZE));
        let more = takes(of(PROGRESS.1 - PROGRESS.0));

        Self {
            size,
            progress: least.map(|least| least + more.unwrap_or_default()),
            speed,
            last,
        }
    }

    fn cells(self, rect: Rect, of: impl Fn(f32) -> f32) -> Cells {
        let inside = of(INSIDE);
        let mut right = rect.right();

        let mut takes = |wide: f32| {
            right -= of(wide);

            Rect {
                x: right + inside,
                width: (of(wide) - 2.0 * inside).max(0.0),
                ..rect
            }
        };

        let last = takes(self.last);
        let speed = self.speed.map(&mut takes);
        let progress = self.progress.map(&mut takes).map(|cell| {
            let before = of(BEFORE_THE_PROGRESS);

            Rect {
                x: cell.x + before,
                width: (cell.width - before).max(0.0),
                ..cell
            }
        });
        let size = self.size.map(&mut takes);

        Cells {
            name: Rect {
                x: rect.x + inside,
                width: (right - rect.x - inside).max(0.0),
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
    fn download(&self, at: usize) -> Option<&Arc<Download>> {
        self.told.downloads.get(at)
    }

    fn element(&self, place: usize) -> View {
        match self.shown.get(place).copied() {
            Some(Row::Heading(group, count)) => self.heading(place, (group, count)),

            Some(Row::Download(at)) => self
                .download(at)
                .map_or(Element::Spread, |download| self.row(place, download)),

            None => Element::Spread,
        }
    }

    fn branch(&self, place: usize, name: &str) -> Branch<Message> {
        Branch {
            name: name.to_owned(),
            depth: 1,
            parent: self.headings.iter().rev().copied().find(|at| *at < place),
            unfolds: None,
            tick: None,
        }
    }

    fn heading(&self, place: usize, (group, count): (Group, usize)) -> View {
        const BEFORE: f32 = 8.0;
        const AFTER: f32 = 8.0;

        let is_open = !self.folded.contains(&group);
        let is_chosen = self.chosen.holds(place);
        let name = name_of_a_group(group);
        let told = count.to_string();
        let said = format!("{name} {told}");

        let words = Element::Drawn(Drawn {
            wide: None,
            tall: TALL,
            draw: Rc::new(move |rect, on| {
                let (behind, tone) = ground_and_tone(is_chosen, Tone::Faint, on);

                let ink = Ink::of(colour_of(tone, on.wear), behind).small();
                let taken = on.left(rect, name, ink.bold()) + on.of(AFTER);

                on.left(
                    Rect {
                        x: rect.x + taken,
                        width: (rect.width - taken).max(0.0),
                        ..rect
                    },
                    &told,
                    ink,
                );
            }),
        });
        let branch = Branch {
            depth: 0,
            parent: None,
            unfolds: Some((is_open, Message::Folds(group))),
            ..self.branch(place, name)
        };
        let inner = Element::apart(
            8,
            vec![
                Element::Unfolds(is_open, Message::Folds(group)),
                fill(format!("words of {group:?}"), words.spoken(said)),
            ],
        );
        let row = fill(
            format!("heading of {group:?}"),
            Element::with_room(
                RoomAround {
                    before: BEFORE,
                    ..RoomAround::default()
                },
                inner,
            ),
        );

        Element::Branch(Box::new(branch), Box::new(row))
    }

    fn row(&self, place: usize, download: &Arc<Download>) -> View {
        let number = download.number;
        let is_chosen = self.chosen.holds(place);
        let kind = kind_of(
            &self.kinds,
            download.named_for_its_kind(),
            download.has_files,
        );
        let picture = self.icons.of(WantedIcon::at(kind, PICTURE));

        let (word, tone) = word_of(download);
        let last = last_of(download, &self.now, &self.dates);
        let size = download.size.map(sized).unwrap_or_default();
        let does = does_at_the_end(download).filter(|_| self.columns.progress.is_some());
        let beside = if does.is_some() {
            self.columns.last
        } else {
            0.0
        };

        let speed = match &download.stand {
            Stand::Downloading => words::by_second(sized(download.speed)),
            Stand::Sharing if download.up > 0 => words::by_second(sized(download.up)),
            _ => String::new(),
        };
        let spoken = [&*download.name, &*size, &*word, &*speed, &*last.0]
            .into_iter()
            .filter(|told| !told.is_empty())
            .collect::<Vec<_>>()
            .join(", ");

        let (drawn, columns) = (Arc::clone(download), self.columns);

        let inner = Element::Drawn(Drawn {
            wide: None,
            tall: TALL,
            draw: Rc::new(move |rect, on| {
                let cells = columns.cells(
                    Rect {
                        width: rect.width + on.of(beside),
                        ..rect
                    },
                    |length| on.of(length),
                );
                let side = PICTURE as f32;
                let (behind, _) = ground_and_tone(is_chosen, Tone::Plain, on);
                let ink = |tone: Tone, on: &Sketch<'_>| {
                    Ink::of(
                        colour_of(ground_and_tone(is_chosen, tone, on).1, on.wear),
                        behind,
                    )
                };

                let sign = Rect {
                    width: on.of(side),
                    ..cells.name
                };

                match &picture {
                    Some(picture) => on.picture_amid(sign, sign.width, picture),
                    None => no_picture_yet(sign, side, on),
                }

                let left = sign.right() + on.of(AFTER_THE_PICTURE);
                let mut name = Rect {
                    x: left,
                    width: (cells.name.right() - left - on.of(INSIDE)).max(0.0),
                    ..cells.name
                };

                if drawn.limits.is_limited() && drawn.can_be_limited() {
                    draw_the_name_and_its_limit(&drawn.name, &mut name, ink(Tone::Plain, on), on);
                } else {
                    let name_ink = ink(Tone::Plain, on);

                    on.left(name, &drawn.name, name_ink);
                    on.tell_if_cut(name, &drawn.name, name_ink);
                }

                if let Some(cell) = cells.size {
                    let size_ink = ink(Tone::Faint, on);

                    on.right(cell, &size, size_ink);
                    on.tell_if_cut(cell, &size, size_ink);
                }

                if let Some(cell) = cells.progress {
                    if let Some(share) = share_shown(&drawn) {
                        draw_the_progress(&drawn, share, cell, ink(Tone::Faint, on).small(), on);
                    } else {
                        let word_ink = ink(tone, on);

                        on.left(cell, &word, word_ink);
                        on.tell_if_cut(cell, &word, word_ink);
                    }
                }

                if let Some(cell) = cells.speed {
                    let speed_ink = ink(Tone::Plain, on);

                    on.right(cell, &speed, speed_ink);
                    on.tell_if_cut(cell, &speed, speed_ink);
                }

                if cells.progress.is_none() && !word.is_empty() {
                    let word_ink = ink(tone, on);

                    on.right(cells.last, &word, word_ink);
                    on.tell_if_cut(cells.last, &word, word_ink);
                } else {
                    let last_ink = ink(last.1, on);

                    on.right(cells.last, &last.0, last_ink);
                    on.tell_if_cut(cells.last, &last.0, last_ink);
                }
            }),
        })
        .spoken(spoken);

        let inner = match does {
            Some((name, means)) => with_a_button(inner, self.columns.last, (number, name, means)),
            None => inner,
        };

        let row = fill(format!("row of {number}"), inner);
        let row = Element::Branch(Box::new(self.branch(place, &download.name)), Box::new(row));

        if download.stand.is_finished() || download.is_with_a_provider() || !self.can_be_carried {
            row
        } else {
            row.shuffled(format!("download {number}"), move |shuffle| {
                Message::Carried(number, shuffle)
            })
        }
    }
}

fn with_a_button(row: View, wide: f32, (number, name, means): (u64, &str, Message)) -> View {
    const ASIDE: f32 = 8.0;
    const LEAST: f32 = 26.0;

    let button: View = Area {
        wide: Wide::Snug,
        around: (ASIDE, 3.0),
        least: LEAST,
        means: Some(means),
        ..Area::of(format!("end of {number}"), Element::text(name))
    }
    .into();
    let end = Element::around(
        INSIDE - ASIDE,
        0.0,
        Element::row(vec![Element::Spread, button.called(name)]),
    );

    Element::joined(vec![
        fill(format!("rest of {number}"), row),
        fixed(format!("does of {number}"), wide, end),
    ])
}

fn ground_and_tone(is_chosen: bool, tone: Tone, on: &Sketch<'_>) -> (Rgb, Tone) {
    const CHOSEN: f32 = 0.18;

    if !is_chosen {
        return (on.wear.ground, tone);
    }

    let tone = match tone {
        Tone::Plain | Tone::Faint => Tone::Accent,
        other => other,
    };

    (mixed(on.wear.ground, on.wear.accent, CHOSEN), tone)
}

fn draw_the_name_and_its_limit(name: &str, room: &mut Rect, ink: Ink, on: &mut Sketch<'_>) {
    const SIGN: f32 = 13.0;
    const BEFORE: f32 = 8.0;

    let (side, before) = (on.of(SIGN), on.of(BEFORE));

    room.width = (room.width - side - before).max(0.0);

    let taken = on.left(*room, name, ink);
    let sign = Rect {
        x: room.x + taken + before,
        width: side,
        ..*room
    };
    let faint = on.wear.faint;

    on.icon_within(sign, SIGN, Icon::Gauge, faint, ink.behind);
}

pub fn heads(app: &FetchApp) -> View {
    let columns = Columns::of(app);
    let totals = app.totals;
    let head = |name: &str, by, wide, is_at_the_end, total| Head {
        text: name.to_owned(),
        wide,
        is_at_the_end,
        is_falling: app
            .sorted
            .filter(|sorted| sorted.by == by)
            .map(|sorted| sorted.is_falling),
        inset: if by == Column::Progress {
            INSIDE + BEFORE_THE_PROGRESS + INSIDE - 2.0 * WITHIN_A_HEAD
        } else {
            0.0
        },
        total,
        total_tone: Tone::Plain,
        means: Message::Sorts(by),
        resized: None,
        menu: None,
    };
    let mut all = vec![head(common::name(), Column::Name, None, false, None)];

    all.extend(columns.size.map(|wide| {
        head(
            words::size(),
            Column::Size,
            Some(wide),
            true,
            Some(sized(totals.size)),
        )
    }));
    all.extend(columns.progress.map(|wide| {
        head(
            words::progress(),
            Column::Progress,
            Some(wide),
            false,
            Some(totals.share.map(percent_of).unwrap_or_default()),
        )
    }));
    all.extend(columns.speed.map(|wide| {
        let told = if totals.speed > 0 {
            words::by_second(sized(totals.speed))
        } else {
            String::new()
        };

        head(words::speed(), Column::Speed, Some(wide), true, Some(told))
    }));
    all.push(head(
        words::time_left(),
        Column::TimeLeft,
        Some(columns.last),
        true,
        Some(
            totals
                .time_left
                .map(|left| lasting(left.as_secs()))
                .unwrap_or_default(),
        ),
    ));

    Element::around(
        BESIDE + INSIDE - WITHIN_A_HEAD,
        0.0,
        Element::Heads(all).framed_by_what_holds_it(),
    )
}

fn headings_in(shown: &[Row]) -> Vec<usize> {
    let mut headings = Vec::new();
    let mut place = 0;

    while let Some(row) = shown.get(place) {
        place += match row {
            Row::Heading(_, count) => {
                headings.push(place);
                1 + count_unfolded(&shown[place + 1..], *count)
            }

            Row::Download(_) => 1,
        };
    }

    headings
}

fn count_unfolded(after: &[Row], count: usize) -> usize {
    match after.first() {
        Some(Row::Download(_)) => count,
        _ => 0,
    }
}

pub fn rows(app: &FetchApp) -> View {
    const ABOVE: f32 = 4.0;

    let chosen = Rc::new(app.chosen.clone());
    let listed = Rc::new(Listed {
        told: app.told.clone(),
        shown: Rc::clone(&app.shown),
        headings: headings_in(&app.shown),
        icons: Rc::clone(&app.icons),
        kinds: Arc::clone(&app.kinds),
        chosen: Rc::clone(&chosen),
        now: ZonedDateTime::now(),
        dates: app.dates,
        columns: Columns::of(app),
        folded: app.folded.iter().copied().collect(),
        can_be_carried: app.sorted.is_none(),
    });
    let (made, kept, given) = (
        Rc::clone(&listed),
        Rc::clone(&listed),
        app.chosen_downloads(),
    );

    let many = Element::Many(Many {
        count: app.shown.len(),
        wide: None,
        tall: TALL,
        is_a_table: true,
        made: Rc::new(move |place| made.element(place)),
        picks: Some(Picks {
            chosen,
            has_the_keys: true,
            said: Rc::new(Message::Picked),
            menu: Some(if app.chosen_downloads().is_empty() {
                menus::of_the_list(app)
            } else {
                menus::of_what_is_chosen(app)
            }),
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
        named: Some(Rc::new(move |place| match kept.shown.get(place).copied() {
            Some(Row::Heading(group, _)) => named(("heading", group)),

            Some(Row::Download(at)) => kept
                .download(at)
                .map_or(0, |download| named(("download", download.number))),

            None => 0,
        })),
    });

    Element::scrolled(
        format!("downloads {}", app.place.key()),
        Element::around(BESIDE, ABOVE, many),
    )
}

fn share_shown(download: &Download) -> Option<f32> {
    if let Stand::WithProvider { percent, .. } = &download.stand {
        return percent.map(|percent| f32::from(percent) / 100.0);
    }

    let has_any = match download.stand {
        Stand::Downloading | Stand::Checking => true,

        Stand::Starting | Stand::Paused | Stand::TriesAgain | Stand::WaitsForTheHour => {
            download.done > 0
        }

        _ => false,
    };

    download.share().filter(|_| has_any)
}

fn draw_the_progress(download: &Download, share: f32, cell: Rect, ink: Ink, on: &mut Sketch<'_>) {
    const SHARE: f32 = 27.0;
    const BEFORE_THE_SHARE: f32 = 10.0;

    let taken = on
        .measure
        .width_in(Size::Small, &words::percent(99))
        .max(on.of(SHARE));
    let rail = Rect {
        width: (cell.width - taken - on.of(BEFORE_THE_SHARE)).max(0.0),
        ..cell
    };
    let goes_on =
        download.stand.is_running() || matches!(download.stand, Stand::WithProvider { .. });
    let tone = if goes_on {
        on.wear.accent
    } else {
        on.wear.faint
    };
    let from = rail.right() + on.of(BEFORE_THE_SHARE);

    draw_a_rail(share, rail, tone, on);
    on.left(
        Rect {
            x: from,
            width: cell.right() + on.of(INSIDE) - from,
            ..cell
        },
        &percent_of(share),
        ink,
    );
}

fn does_at_the_end(download: &Download) -> Option<(&'static str, Message)> {
    match download.stand {
        Stand::NeedsSignIn { .. } => Some((words::sign_in(), Message::SignsInTo(download.number))),

        Stand::NeedsPlainText { .. } => Some((
            words::send_without_encryption(),
            Message::AllowsWithoutEncryption(download.number),
        )),

        Stand::Failed(_) | Stand::NameTaken => {
            Some((words::retry(), Message::Retries(download.number)))
        }

        _ => None,
    }
}

fn word_of(download: &Download) -> (String, Tone) {
    let quiet = |text: &str| (text.to_owned(), Tone::Faint);

    match &download.stand {
        _ if share_shown(download).is_some() => quiet(""),
        Stand::NeedsSignIn { .. } => (words::sign_in_needed().to_owned(), Tone::Warning),
        Stand::NeedsPlainText { .. } => (words::why_plain_text().to_owned(), Tone::Warning),
        Stand::NameTaken => (words::name_taken().to_owned(), Tone::Danger),
        Stand::Failed(why) => (why.short.clone(), Tone::Danger),
        Stand::Finished { .. } => quiet(""),
        Stand::WithProvider { name, word, .. } => quiet(&words::with_provider(name, word)),
        Stand::Downloading => (sized(download.done), Tone::Faint),
        other => quiet(name_of_a_stand(other)),
    }
}

pub(super) fn name_of_a_stand(stand: &Stand) -> &'static str {
    match stand {
        Stand::Waiting => words::waiting(),
        Stand::WaitsForTheHour => words::scheduled(),
        Stand::TriesAgain => words::retrying(),
        Stand::Starting => words::starting(),
        Stand::Checking => words::checking(),
        Stand::Sharing => words::sharing(),
        Stand::Paused => words::paused(),
        _ => "",
    }
}

fn last_of(download: &Download, now: &ZonedDateTime, dates: &Dates) -> (String, Tone) {
    match &download.stand {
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

        Stand::WithProvider {
            name,
            percent: Some(_),
            ..
        } => (name.clone(), Tone::Faint),

        stand if share_shown(download).is_some() => {
            (name_of_a_stand(stand).to_owned(), Tone::Faint)
        }

        _ => (String::new(), Tone::Faint),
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

    #[test]
    fn size_and_speed_give_way_first_and_then_the_progress() {
        let all = Columns::within(752.0, 1.0);

        assert!(all.size.is_some() && all.speed.is_some());
        assert_eq!(all.progress, Some(163.0));

        let narrow = Columns::within(488.0, 1.0);

        assert!(narrow.size.is_none() && narrow.speed.is_none());
        assert_eq!(narrow.progress, Some(128.0));
        assert!(Columns::within(330.0, 1.0).progress.is_none());
    }

    #[test]
    fn no_column_lies_on_another_in_larger_text_either() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let rect = Rect::new(0.0, 0.0, 1400.0, 32.0);
            let cells = Columns::within(1400.0, scale).cells(rect, |length| length);
            let all = [cells.size, cells.progress, cells.speed, Some(cells.last)];
            let mut left = cells.name.right();

            for cell in all.into_iter().flatten() {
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
