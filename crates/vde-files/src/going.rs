use std::{path::Path, rc::Rc, time::Duration};

use vde_compress::kind_of;
use vde_toolkit::{
    Area, Drawn, Element, Ground, Room, Text, Tone, Wide,
    page_head::{PageHead, Quiet},
    soft_graph::{Curve, Kept, SoftGraph, draw, draw_in_a_grid},
    widgets::{Icon, Ink, Rect, Size, Sketch},
};
use vde_words::{as_a_sentence, common, numbers, sized};
use vde_work::{Trouble, Way, Work, name_of, title_of};

use crate::{
    behind::{self, Tells},
    doing::{Deed, Failed, Running, SHOWN_AT_ONCE},
    files::{Files, Message},
    pace::{Pace, round_above},
    view::icon,
    words,
};

const LINE: f32 = 17.0;
const SMALL_LINE: f32 = 17.0;

#[derive(Clone, Copy)]
pub enum Shown<'a> {
    Running(&'a Running),
    Failed(&'a Failed),
}

struct Entry {
    number: u64,
    name: String,
    about: String,
    is_trouble: bool,
    graph: SoftGraph,
    share: Option<f32>,
    ends: Message,
    ends_named: &'static str,
}

impl Shown<'_> {
    pub fn number(self) -> u64 {
        match self {
            Self::Running(running) => running.number,
            Self::Failed(failed) => failed.number,
        }
    }
}

impl Running {
    fn done(&self) -> (u64, u64) {
        self.told
            .as_ref()
            .map_or((0, 0), |told| (told.done, told.whole))
    }

    fn share(&self) -> Option<f32> {
        let (done, whole) = self.done();

        (whole > 0).then(|| (done as f64 / whole as f64).clamp(0.0, 1.0) as f32)
    }

    fn left(&self) -> Option<String> {
        const KNOWN_AFTER: Duration = Duration::from_secs(2);

        let gone = self.began.elapsed();
        let (done, whole) = self.done();

        (gone >= KNOWN_AFTER && done > 0 && whole > done)
            .then(|| gone.mul_f64((whole - done) as f64 / done as f64))
            .map(in_short)
    }

    fn graph(&self) -> SoftGraph {
        let (done, whole) = self.done();

        graph_of(&self.pace, done, if whole == 0 { done } else { whole })
    }

    fn told_speed(&self, speed: f32) -> Option<String> {
        match Tells::of(&self.work) {
            Tells::Bytes => Some(words::behind_bytes_a_second(sized(speed as u64))),
            Tells::Items => Some(words::behind_items_a_second(speed.round().max(1.0) as u64)),
            Tells::Nothing => None,
        }
    }

    fn how_much(&self) -> Option<String> {
        let (done, whole) = self.done();

        match Tells::of(&self.work) {
            Tells::Bytes if whole > 0 => Some(words::behind_of(sized(done), sized(whole))),

            Tells::Items if whole > 0 => Some(words::behind_of(
                numbers().whole(done),
                numbers().whole(whole),
            )),

            Tells::Items if done > 0 => Some(words::going_so_far(common::items(done))),
            _ => None,
        }
    }

    fn title(&self) -> String {
        let to = || title_of(&behind::folder_of(&self.work));

        match &self.work {
            Work::Bring { way: Way::Copy, .. } => words::going_copying_to(to()),
            Work::Bring { way: Way::Move, .. } => words::going_moving_to(to()),
            Work::Unpack { .. } => words::going_extracting_to(to()),
            work => work.going_on(&behind::called(work)),
        }
    }

    fn named_in_short(&self) -> String {
        self.work.going_on(&behind::called(&self.work))
    }

    fn told_in_short(&self) -> String {
        match self.share() {
            Some(share) => [Some(percent(share)), self.left().map(words::going_left_in)]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" \u{b7} "),
            None => self.how_much().unwrap_or_default(),
        }
    }

    fn comes_from(&self) -> Option<String> {
        match &self.work {
            Work::Unpack { archive, .. } => Some(name_of(archive)),

            Work::Bring { paths, .. }
            | Work::Pack { paths, .. }
            | Work::Delete(paths)
            | Work::PutBack(paths)
            | Work::Bin(paths) => paths.first()?.parent().map(title_of),

            _ => None,
        }
    }
}

impl Failed {
    fn is_of_deleting(&self) -> bool {
        matches!(self.work, Work::Delete(_))
    }

    fn title(&self) -> String {
        let count = self.troubles.len() as u64;

        if self.is_of_deleting() {
            words::troubles_not_deleted(count)
        } else {
            words::troubles_not_done(count)
        }
    }
}

impl Entry {
    fn of(running: &Running) -> Self {
        Self {
            number: running.number,
            name: running.named_in_short(),
            about: running.told_in_short(),
            is_trouble: false,
            graph: running.graph(),
            share: running.share(),
            ends: Message::Do(Deed::Stop(running.number)),
            ends_named: common::stop(),
        }
    }

    fn of_what_failed(failed: &Failed) -> Self {
        let (count, went) = (failed.troubles.len() as u64, failed.went);

        let (name, about) = if failed.is_of_deleting() {
            (
                words::troubles_not_deleted_short(count),
                words::troubles_deleted_short(went),
            )
        } else {
            (
                words::troubles_not_done_short(count),
                words::troubles_done_short(went),
            )
        };
        let whole = failed.went + failed.troubles.len() as u64;

        Self {
            number: failed.number,
            name,
            about,
            is_trouble: true,
            graph: graph_of(&failed.pace, whole, whole),
            share: None,
            ends: Message::Do(Deed::ForgetWhatFailed),
            ends_named: common::close(),
        }
    }
}

impl Files {
    pub fn still_comes_to(&self, drive: &Path) -> u64 {
        let others = || {
            self.plugged
                .spaces
                .keys()
                .filter(|at| at.as_path() != drive && at.starts_with(drive))
        };

        self.doing
            .running
            .iter()
            .filter(|running| Tells::of(&running.work) == Tells::Bytes)
            .filter(|running| {
                let into = behind::folder_of(&running.work);

                into.starts_with(drive) && !others().any(|other| into.starts_with(other))
            })
            .filter_map(|running| running.told.as_ref())
            .map(|told| told.whole.saturating_sub(told.done))
            .sum()
    }
}

pub fn at_the_side(files: &Files) -> Option<Element<Message>> {
    const BETWEEN: f32 = 2.0;

    if files.chooser.is_some() {
        return None;
    }

    let all: Vec<Entry> = files
        .doing
        .failed
        .iter()
        .map(Entry::of_what_failed)
        .chain(
            files
                .doing
                .running
                .iter()
                .filter(|running| running.is_worth_showing() && running.told.is_some())
                .map(Entry::of),
        )
        .collect();
    let more = all.len().saturating_sub(SHOWN_AT_ONCE);
    let hidden = all.get(SHOWN_AT_ONCE).map(|entry| entry.number);
    let open = files.going_shown().map(Shown::number);

    let mut parts: Vec<Element<Message>> = all
        .into_iter()
        .zip(&files.doing.small_graphs)
        .flat_map(|(entry, kept)| {
            let key = format!("going {}", entry.number);
            let is_open = open == Some(entry.number);

            let shown = if files.is_narrow() {
                sign_of(entry, kept, is_open)
            } else {
                row_at_the_side(entry, kept, is_open, files.text)
            };

            [Element::gap(BETWEEN), Element::gliding(key, shown)]
        })
        .skip(1)
        .collect();

    if more > 0 {
        parts.push(
            Area {
                around: (11.0, 4.0),
                means: hidden.map(|number| Message::ShowTheWork(Some(number))),
                ..Area::of("more is going on", faint(words::going_more(more as u64)))
            }
            .into(),
        );
    }

    (!parts.is_empty()).then(|| Element::stacked(parts))
}

fn graph_of(pace: &Pace, done: u64, whole: u64) -> SoftGraph {
    let curve = pace.curve(done, whole);

    SoftGraph {
        most: round_above(curve.highest()),
        curve,
        under: None,
        is_dashed_below: false,
        tone: Tone::Accent,
    }
}

fn opens_its_page(number: u64, is_open: bool) -> Message {
    Message::ShowTheWork((!is_open).then_some(number))
}

fn curve_of(entry: &Entry, kept: &Kept, (wide, tall): (f32, f32)) -> Element<Message> {
    const LEAST: usize = 4;

    let (kept, share) = (kept.clone(), entry.share);
    let points = entry.graph.curve.points();

    let last = points.last().map_or(1.0, |(at, _)| at.max(f32::EPSILON));
    let has_a_curve = points.len() >= LEAST;
    let graph = SoftGraph {
        curve: Curve::through(points.iter().map(|(at, speed)| (at / last, *speed))),
        ..entry.graph.clone()
    };

    Element::Drawn(Drawn {
        wide: Some(wide),
        tall,
        draw: Rc::new(move |rect, on| {
            if has_a_curve {
                draw(&graph, rect, &kept, on);
            } else {
                draw_a_bar(share.unwrap_or_default(), rect, on);
            }
        }),
    })
}

fn draw_a_bar(share: f32, rect: Rect, on: &mut Sketch<'_>) {
    const THICK: f32 = 3.0;

    let thick = on.of(THICK);
    let track = rect.centered(rect.width, thick);
    let (ground, accent) = (on.wear.line, on.wear.accent);

    on.fill(track, ground, thick / 2.0);
    on.fill(
        Rect {
            width: (track.width * share).max(thick),
            ..track
        },
        accent,
        thick / 2.0,
    );
}

fn sign_of(entry: Entry, kept: &Kept, is_open: bool) -> Element<Message> {
    let below = match entry.share {
        Some(share) => percent(share),

        None => {
            let told = if entry.is_trouble {
                &entry.name
            } else {
                &entry.about
            };

            told.split_whitespace()
                .next()
                .unwrap_or_default()
                .to_owned()
        }
    };

    Area {
        ground: Ground::Clear,
        around: (4.0, 4.0),
        is_chosen: is_open,
        means: Some(opens_its_page(entry.number, is_open)),
        told: Some(format!("{}\n{}", entry.name, entry.about)),
        ..Area::of(
            format!("work at the side {}", entry.number),
            Element::stacked(vec![
                curve_of(&entry, kept, (32.0, 18.0)),
                Element::Middle(Box::new(toned_small(
                    below,
                    if entry.is_trouble {
                        Tone::Danger
                    } else {
                        Tone::Faint
                    },
                ))),
            ]),
        )
    }
    .into()
}

fn row_at_the_side(entry: Entry, kept: &Kept, is_open: bool, text: f32) -> Element<Message> {
    const AROUND: f32 = 14.0;
    const BETWEEN: u16 = 10;
    const WITHIN: Room = Room {
        before: 11.0,
        after: 4.0,
        above: 0.0,
        below: 0.0,
    };

    let tone = match (is_open, entry.is_trouble) {
        (true, _) => Tone::Accent,
        (false, true) => Tone::Danger,
        (false, false) => Tone::Plain,
    };
    let about = if is_open { Tone::Accent } else { Tone::Faint };

    Area {
        ground: Ground::Clear,
        around: (0.0, 0.0),
        least: AROUND + (LINE + SMALL_LINE) * text.max(1.0),
        is_chosen: is_open,
        means: Some(opens_its_page(entry.number, is_open)),
        ..Area::of(
            format!("work at the side {}", entry.number),
            Element::with_room(
                WITHIN,
                Element::apart(
                    BETWEEN,
                    vec![
                        curve_of(&entry, kept, (46.0, 28.0)),
                        Area {
                            wide: Wide::Stretched,
                            ..Area::of(
                                format!("what it is {}", entry.number),
                                on_two_lines(
                                    text,
                                    Element::toned(entry.name, tone),
                                    toned_small(entry.about, about),
                                ),
                            )
                        }
                        .into(),
                        Element::icon(Icon::Close, Some(entry.ends)).told(entry.ends_named),
                    ],
                ),
            ),
        )
    }
    .into()
}

pub fn page(files: &Files, shown: Shown<'_>) -> Element<Message> {
    const AROUND: f32 = 16.0;

    let (head, mut parts) = match shown {
        Shown::Running(running) => (head_of(files, running), parts_of(files, running)),
        Shown::Failed(failed) => (head_of_what_failed(files, failed), faults_of(files, failed)),
    };

    parts.extend(what_else_goes_on(files, shown.number()));

    Element::stacked(vec![
        head,
        Element::scrolled(
            format!("work {}", shown.number()),
            Element::around(AROUND, 4.0, Element::stacked(parts)),
        ),
    ])
}

fn back() -> Vec<Element<Message>> {
    vec![Element::icon(Icon::Back, Some(Message::ShowTheWork(None))).told(words::toolbar_back())]
}

fn has_words(files: &Files) -> bool {
    files.room_of_a_page() >= 560.0 * files.text.max(1.0)
}

fn head_of(files: &Files, running: &Running) -> Element<Message> {
    let has_words = has_words(files);
    let shows = matches!(
        running.work,
        Work::Bring { .. } | Work::Unpack { .. } | Work::Pack { .. }
    )
    .then(|| {
        Quiet {
            has_words,
            ..Quiet::of(
                "show in folder",
                Icon::FolderOpen,
                words::menu_show_in_folder(),
                Some(Message::Go(behind::folder_of(&running.work))),
            )
        }
        .element()
    });
    let stops = Quiet {
        has_words,
        tone: Tone::Danger,
        ..Quiet::of(
            "stop",
            Icon::Prohibited,
            common::stop(),
            Some(Message::Do(Deed::Stop(running.number))),
        )
    };

    PageHead {
        before: back(),
        about: running.share().map(percent).unwrap_or_default(),
        ..PageHead::of(
            running.title(),
            shows.into_iter().chain([stops.element()]).collect(),
        )
    }
    .element()
}

fn head_of_what_failed(files: &Files, failed: &Failed) -> Element<Message> {
    let has_words = has_words(files);
    let retries = failed.retries.is_some().then(|| {
        Quiet {
            has_words,
            ..Quiet::of(
                "retry",
                Icon::Restart,
                words::troubles_retry(),
                Some(Message::Do(Deed::RetryAsAdministrator)),
            )
        }
        .element()
    });
    let closes = Quiet {
        has_words,
        ..Quiet::of(
            "close",
            Icon::Close,
            common::close(),
            Some(Message::Do(Deed::ForgetWhatFailed)),
        )
    };

    PageHead {
        before: back(),
        ..PageHead::of(
            failed.title(),
            retries.into_iter().chain([closes.element()]).collect(),
        )
    }
    .element()
}

fn parts_of(files: &Files, running: &Running) -> Vec<Element<Message>> {
    const ABOVE_THE_GRAPH: f32 = 16.0;
    const BELOW_THE_GRAPH: f32 = 6.0;

    let name_of_the_much = match (Tells::of(&running.work), &running.work) {
        (Tells::Bytes, Work::Bring { way: Way::Copy, .. }) => words::going_copied(),
        (Tells::Bytes, _) => words::going_done(),
        _ => words::going_items(),
    };
    let facts = [
        (name_of_the_much, running.how_much()),
        (words::going_left(), running.left()),
        (
            words::going_speed(),
            running
                .pace
                .speed()
                .and_then(|speed| running.told_speed(speed)),
        ),
        (words::going_from(), running.comes_from()),
    ]
    .into_iter()
    .filter_map(|(name, told)| Some((name, told?, Tone::Plain)))
    .collect();

    let mut parts = vec![facts_in_a_row(files, facts)];

    if Tells::of(&running.work) != Tells::Nothing {
        parts.push(Element::gap(ABOVE_THE_GRAPH));
        parts.push(large_graph(files, running));
    }

    parts.push(Element::gap(BELOW_THE_GRAPH));
    parts.push(now_at(files, running));
    parts
}

fn faults_of(files: &Files, failed: &Failed) -> Vec<Element<Message>> {
    const MOST: usize = 200;
    const BETWEEN: f32 = 10.0;

    let (went, stays) = if failed.is_of_deleting() {
        (words::troubles_deleted(), words::troubles_none_deleted())
    } else {
        (words::troubles_done(), words::troubles_failed())
    };

    let facts = vec![
        (went, common::items(failed.went), Tone::Plain),
        (
            stays,
            common::items(failed.troubles.len() as u64),
            Tone::Danger,
        ),
    ];
    let above = behind::folder_of(&failed.work);
    let more = failed.troubles.len().saturating_sub(MOST);

    [
        facts_in_a_row(files, facts),
        Element::gap(BETWEEN),
        heading(stays),
    ]
    .into_iter()
    .chain(
        failed
            .troubles
            .iter()
            .take(MOST)
            .map(|trouble| row_of_a_fault(files, trouble, &above)),
    )
    .chain((more > 0).then(|| faint(words::troubles_more(more as u64))))
    .collect()
}

fn row_of_a_fault(files: &Files, trouble: &Trouble, above: &Path) -> Element<Message> {
    const SIDE: u32 = 20;
    const BETWEEN: &str = " \u{203a} ";

    let Some(fault) = &trouble.at else {
        return Element::prose(as_a_sentence(trouble.told.clone()), Tone::Plain);
    };
    let name = name_of(&fault.path);
    let kind = files.mimes.of_a_name(&name).unwrap_or("text-x-generic");
    let lies = fault
        .path
        .parent()
        .map(|folder| {
            folder
                .strip_prefix(above)
                .unwrap_or(folder)
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(BETWEEN)
        })
        .unwrap_or_default();

    let mut parts: Vec<Element<Message>> = icon(&files.pictures, kind, SIDE)
        .map(|picture| Element::Picture(picture, SIDE as f32))
        .into_iter()
        .collect();

    parts.extend([
        two_lines(
            files.text,
            format!("fault {}", fault.path.display()),
            name,
            as_a_sentence(fault.reason.clone()),
        ),
        Element::toned(lies, Tone::Faint),
    ]);
    in_a_row(parts, files.text)
}

fn heading(text: &str) -> Element<Message> {
    const ROOM: Room = Room {
        before: 0.0,
        after: 0.0,
        above: 12.0,
        below: 5.0,
    };

    Element::with_room(ROOM, Element::label(text))
}

fn in_a_row(parts: Vec<Element<Message>>, text: f32) -> Element<Message> {
    const AROUND: f32 = 8.0;
    const BETWEEN: u16 = 12;

    Area {
        least: AROUND + (LINE + SMALL_LINE) * text.max(1.0),
        around: (0.0, 0.0),
        ..Area::of("row of the work", Element::apart(BETWEEN, parts))
    }
    .into()
}

fn on_two_lines(text: f32, first: Element<Message>, second: Element<Message>) -> Element<Message> {
    let line = |element, tall: f32| Element::as_tall_as(tall * text.max(1.0), element);

    Element::stacked(vec![line(first, LINE), line(second, SMALL_LINE)])
}

fn two_lines(text: f32, key: String, name: String, about: String) -> Element<Message> {
    Area {
        wide: Wide::Stretched,
        ..Area::of(key, on_two_lines(text, Element::text(name), faint(about)))
    }
    .into()
}

fn what_else_goes_on(files: &Files, number: u64) -> Vec<Element<Message>> {
    let others = |is_told: bool| {
        files
            .doing
            .running
            .iter()
            .filter(move |one| one.number != number && one.told.is_some() == is_told)
            .collect::<Vec<_>>()
    };

    [
        (words::going_also(), others(true)),
        (words::going_waiting(), others(false)),
    ]
    .into_iter()
    .filter(|(_, all)| !all.is_empty())
    .flat_map(|(name, all)| {
        [heading(name)]
            .into_iter()
            .chain(all.into_iter().map(|one| row_of(files, one)))
            .collect::<Vec<_>>()
    })
    .collect()
}

fn facts_in_a_row(files: &Files, facts: Vec<(&str, String, Tone)>) -> Element<Message> {
    const LEAST: f32 = 130.0;
    const FOUR: usize = 4;
    const BETWEEN: u16 = 12;

    let all: Vec<Element<Message>> = facts
        .into_iter()
        .map(|(name, told, tone)| {
            Area {
                wide: Wide::Stretched,
                ..Area::of(
                    format!("fact {name}"),
                    on_two_lines(
                        files.text,
                        faint(name.to_owned()),
                        Element::Text(Text {
                            text: told,
                            is_bold: true,
                            tone,
                            ..Text::default()
                        }),
                    ),
                )
            }
            .into()
        })
        .collect();

    let fits = files.room_of_a_page() >= LEAST * FOUR as f32 * files.text.max(1.0);
    let in_a_row = if fits { FOUR } else { FOUR / 2 };
    let mut all = all.into_iter().peekable();
    let mut rows = Vec::new();

    while all.peek().is_some() {
        let mut row: Vec<Element<Message>> = all.by_ref().take(in_a_row).collect();

        while row.len() < in_a_row {
            row.push(Area::of(format!("no fact {}", row.len()), Element::text("")).into());
        }

        rows.push(Element::apart(BETWEEN, row));
    }

    Element::column(rows)
}

fn large_graph(files: &Files, running: &Running) -> Element<Message> {
    const TALL: f32 = 190.0;
    const WORDS: f32 = 22.0;
    const DOT: f32 = 8.0;
    const INSIDE: f32 = 3.0;
    const BEFORE_THE_SPEED: f32 = 12.0;

    let graph = running.graph();
    let share = running.share().unwrap_or(1.0);
    let kept = files.doing.large_graph.clone();

    let speed = running.pace.speed();
    let told_speed = speed.and_then(|speed| running.told_speed(speed));

    Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(move |rect, on| {
            let words = on.of(WORDS);
            let (accent, behind) = (on.wear.accent_ink, on.wear.ground);

            draw_in_a_grid(&graph, rect, &kept, on);

            if let (Some(speed), Some(told)) = (speed, &told_speed) {
                let dot = on.of(DOT);
                let curve = rect.inset(on.of(INSIDE));
                let x = curve.x + curve.width * share;
                let high = (speed / graph.most).clamp(0.0, 1.0);

                let y = curve.bottom() - curve.height * high;
                let wide = on.measure.width_as(Size::default(), true, told).ceil();

                let before = on.of(BEFORE_THE_SPEED);
                let has_room = x + before + wide <= rect.right() - before;

                let words = Rect {
                    x: if has_room {
                        x + before
                    } else {
                        x - before - wide
                    },
                    y: y - words,
                    width: wide,
                    height: words,
                };
                let bright = on.wear.accent;

                on.fill(
                    Rect::new(x - dot / 2.0, y - dot / 2.0, dot, dot),
                    bright,
                    dot / 2.0,
                );
                on.left(words, told, Ink::of(accent, behind).bold());
            }
        }),
    })
}

fn now_at(files: &Files, running: &Running) -> Element<Message> {
    const SIDE: u32 = 20;

    let name = running
        .told
        .as_ref()
        .map(|told| told.name.clone())
        .unwrap_or_default();
    let kind = files.mimes.of_a_name(&name).unwrap_or("text-x-generic");
    let mut parts: Vec<Element<Message>> = Vec::new();

    if !name.is_empty() {
        parts.extend(
            icon(&files.pictures, kind, SIDE).map(|picture| Element::Picture(picture, SIDE as f32)),
        );
    }

    parts.push(Element::text(name));
    in_a_row(parts, files.text)
}

fn row_of(files: &Files, running: &Running) -> Element<Message> {
    const SIDE: u32 = 24;
    const WIDE: f32 = 180.0;

    let kind = match &running.work {
        Work::Pack { how, .. } => kind_of(how.format),
        Work::Unpack { .. } => "application-zip",
        Work::Bin(_) | Work::Delete(_) => "user-trash",
        _ => "folder",
    };
    let mut parts: Vec<Element<Message>> = icon(&files.pictures, kind, SIDE)
        .map(|picture| Element::Picture(picture, SIDE as f32))
        .into_iter()
        .collect();

    parts.push(
        Area {
            wide: Wide::Stretched,
            means: Some(Message::ShowTheWork(Some(running.number))),
            ..Area::of(
                format!("work {}", running.number),
                on_two_lines(
                    files.text,
                    Element::text(running.work.going_on(&behind::called(&running.work))),
                    faint(words::going_to(title_of(&behind::folder_of(&running.work)))),
                ),
            )
        }
        .into(),
    );

    if let Some(share) = running.share() {
        parts.push(Element::Drawn(Drawn {
            wide: Some(WIDE),
            tall: LINE,
            draw: Rc::new(move |rect, on| draw_a_bar(share, rect, on)),
        }));
        parts.push(Element::text(percent(share)));
    }

    parts.push(
        Element::icon(Icon::Close, Some(Message::Do(Deed::Stop(running.number))))
            .told(common::stop()),
    );
    in_a_row(parts, files.text)
}

fn percent(share: f32) -> String {
    words::status_percent(numbers().whole((share * 100.0).round() as u64))
}

fn in_short(left: Duration) -> String {
    const MINUTE: u64 = 60;
    const LONGEST_IN_MINUTES: u64 = 90;
    const TOLD_EXACTLY: u64 = 20;
    const OTHERWISE: u64 = 5;

    let seconds = left.as_secs().max(1);

    if seconds <= TOLD_EXACTLY {
        words::going_seconds(seconds)
    } else if seconds < MINUTE {
        words::going_seconds(seconds.next_multiple_of(OTHERWISE).min(MINUTE - OTHERWISE))
    } else if seconds.div_ceil(MINUTE) <= LONGEST_IN_MINUTES {
        words::going_minutes(seconds.div_ceil(MINUTE))
    } else {
        words::going_hours(seconds.div_ceil(MINUTE).div_ceil(MINUTE))
    }
}

fn faint(text: String) -> Element<Message> {
    toned_small(text, Tone::Faint)
}

fn toned_small(text: String, tone: Tone) -> Element<Message> {
    Element::Text(Text {
        text,
        size: Size::Small,
        tone,
        is_bold: false,
    })
}
