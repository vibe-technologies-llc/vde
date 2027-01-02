use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use vde_core::{Picture, Secret};
use vde_paged::{Cut, Document, Job, Link, Needle, Numbered, Opened, Spot, Tint, Trouble, Words};
use vde_toolkit::{
    PlaneFit, PlaneSpan,
    config::{PageFit, PageLayout},
};

use crate::{
    contents::Contents,
    finding::Finding,
    held::{Held, cuts_of, small_of},
    layout::{Anchor, Layout, Spacing, widest_and_tallest},
    places::Left,
};

pub const LEAST_ZOOM: f64 = 0.1;
pub const MOST_ZOOM: f64 = 16.0;
const A_NOTCH: f64 = 1.2;
const READ_FROM_THE_TOP: f64 = 0.4;
const POINTS_TO_PIXELS: f64 = 96.0 / 72.0;
const UNTIL_A_SIZE_HAS_SETTLED: Duration = Duration::from_millis(90);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Zoom {
    Fit(PageFit),
    At(f64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Looks {
    pub layout: PageLayout,
    pub tint: Tint,
    pub is_narrow: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Reading,
    Locked { was_wrong: bool, is_tried: bool },
    Unreadable(Trouble),
    NotThere(String),
    Ready,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Mark {
    pub page: u32,
    pub place: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chosen {
    pub from: Mark,
    pub to: Mark,
}

#[derive(Debug)]
struct Copying {
    from: Mark,
    to: Mark,
    heard: HashMap<u32, String>,
}

#[derive(Clone, Copy, Debug)]
struct Landed {
    at: (f64, f64),
    page: u32,
    chapter: Option<usize>,
    is_from_the_side: bool,
}

#[derive(Clone, Debug)]
pub struct Drawn {
    #[cfg(test)]
    pub page: u32,
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    pub pictures: Vec<([f32; 4], Picture)>,
    pub chosen: Vec<[f32; 4]>,
    pub hits: Vec<[f32; 4]>,
    pub hit: Vec<[f32; 4]>,
    pub is_broken: bool,
}

#[derive(Debug)]
pub struct Paper {
    pub path: PathBuf,
    pub name: String,
    pub state: State,
    pub typed: Secret,
    pub was_locked: bool,
    pub cover_saved: bool,
    pub wants_cover: bool,
    pub document: Option<Document>,
    pub life: u64,
    pub opened: Arc<Opened>,
    pub contents: Option<Contents>,
    pub zoom: Zoom,
    pub finding: Finding,
    pub chosen: Option<Chosen>,
    pub pressed_link: Option<Link>,
    pub pointed_link: Option<Link>,
    pointed_at: Option<(f32, f32)>,
    pub is_over_text: bool,
    pub back: Vec<Anchor>,
    layout: Arc<Layout>,
    looks: Looks,
    scale: f64,
    view: PlaneFit,
    at: (f64, f64),
    goal: Option<f64>,
    went_on: Instant,
    taken_at: Option<(f32, f32)>,
    landed: Option<Landed>,
    held: Held,
    heard: u64,
    words: HashMap<u32, Arc<Words>>,
    broken: HashSet<u32>,
    thumbs: Vec<u32>,
    awaits: Option<Anchor>,
    awaits_the_hit: bool,
    copying: Option<Copying>,
    settles_at: Option<Instant>,
    is_to_be_asked: bool,
    goes_down: bool,
}

impl Chosen {
    pub fn ordered(&self) -> (Mark, Mark) {
        (self.from.min(self.to), self.from.max(self.to))
    }

    pub fn is_empty(&self) -> bool {
        self.from == self.to
    }

    fn on(&self, page: u32, letters: usize) -> Option<(usize, usize)> {
        let (from, to) = self.ordered();

        if page < from.page || page > to.page {
            return None;
        }

        let begins = if page == from.page { from.place } else { 0 };
        let ends = if page == to.page {
            to.place.min(letters)
        } else {
            letters
        };

        (begins < ends).then_some((begins, ends))
    }
}

impl Paper {
    pub fn of(path: PathBuf, zoom: Zoom, looks: Looks) -> Self {
        Self {
            name: vde_work::name_of(&path),
            path,
            state: State::Reading,
            typed: Secret::default(),
            was_locked: false,
            cover_saved: false,
            wants_cover: false,
            document: None,
            life: 0,
            opened: Arc::default(),
            contents: None,
            zoom,
            finding: Finding::default(),
            chosen: None,
            pressed_link: None,
            pointed_link: None,
            pointed_at: None,
            is_over_text: false,
            back: Vec::new(),
            layout: Arc::new(Layout::of(&[], looks.layout, 1.0, Spacing::by(1.0))),
            looks,
            scale: 1.0,
            view: PlaneFit {
                width: 800.0,
                height: 600.0,
                scale: 1.0,
            },
            at: (0.0, 0.0),
            goal: None,
            went_on: Instant::now(),
            taken_at: None,
            landed: None,
            held: Held::default(),
            heard: 0,
            words: HashMap::new(),
            broken: HashSet::new(),
            thumbs: Vec::new(),
            awaits: None,
            awaits_the_hit: false,
            copying: None,
            settles_at: None,
            is_to_be_asked: false,
            goes_down: true,
        }
    }

    pub fn is_ready(&self) -> bool {
        self.state == State::Ready
    }

    pub fn pages(&self) -> u32 {
        self.opened.sizes.len() as u32
    }

    pub fn goes_on_at(&mut self, left: &Left) {
        if let Some(zoom) = left.zoom {
            self.zoom = Zoom::At(zoom.clamp(LEAST_ZOOM, MOST_ZOOM));
        }

        self.awaits = Some(left.anchor);
    }

    pub fn left(&self) -> Option<Left> {
        self.is_ready().then(|| {
            let zoom = match self.zoom {
                Zoom::At(zoom) => Some(zoom),
                Zoom::Fit(_) => None,
            };

            Left::now(self.anchor_at_the_top(), zoom, self.pages())
        })
    }

    pub fn hears(&mut self, said: Numbered) -> Option<String> {
        match said {
            Numbered::Locked => {
                let is_tried = matches!(self.state, State::Locked { is_tried: true, .. });

                self.was_locked = true;
                self.state = State::Locked {
                    was_wrong: is_tried,
                    is_tried: false,
                };
            }

            Numbered::Unreadable(trouble) => {
                self.state = State::Unreadable(trouble);
                self.document = None;
            }

            Numbered::Opened(opened) => {
                self.opened = opened;
                self.typed = Secret::default();
                self.state = State::Ready;
                self.is_laid_out();

                match self.awaits.take() {
                    Some(anchor) => self.goes_to(&anchor),
                    None => self.goes_to_the_start(),
                }
            }

            Numbered::Chapters(chapters) => self.contents = Some(Contents::of(chapters)),

            Numbered::Drawn(number, cut, picture) => {
                self.heard = number;
                self.held.keep(cut, picture);
                self.is_to_be_asked = true;
            }

            Numbered::Words(number, page, words) => {
                self.heard = number;
                self.is_to_be_asked = true;
                return self.takes_the_words(page, words);
            }

            Numbered::Found { number, page, hits } => {
                if self.finding.is_answered(number, page, hits) {
                    self.shows_the_hit();
                }
            }

            Numbered::Broken(page) => {
                self.broken.insert(page);
                self.is_to_be_asked = true;

                if let Some(copying) = &mut self.copying {
                    copying.heard.insert(page, String::new());
                }

                return self.is_copied();
            }
        }

        None
    }

    fn takes_the_words(&mut self, page: u32, words: Arc<Words>) -> Option<String> {
        if let Some(copying) = &mut self.copying
            && page >= copying.from.page
            && page <= copying.to.page
        {
            let chosen = Chosen {
                from: copying.from,
                to: copying.to,
            };
            let text = chosen
                .on(page, words.letters.len())
                .map(|(from, to)| words.text(from, to))
                .unwrap_or_default();

            copying.heard.insert(page, text);
        }

        self.words.insert(page, words);

        if self.awaits_the_hit && self.finding.hit().is_some_and(|(of, _)| of == page) {
            self.shows_the_hit();
        }

        self.is_copied()
    }

    fn is_copied(&mut self) -> Option<String> {
        let copying = self.copying.as_ref()?;
        let pages = copying.from.page..=copying.to.page;

        if !pages.clone().all(|page| copying.heard.contains_key(&page)) {
            return None;
        }

        let text = pages
            .map(|page| copying.heard[&page].as_str())
            .collect::<Vec<_>>()
            .join("\n");

        self.copying = None;
        Some(text)
    }

    pub fn is_moved_elsewhere(&mut self) {
        self.heard = u64::MAX;
        self.is_to_be_asked = true;
    }

    fn margins(&self) -> Spacing {
        let mut spacing = Spacing::by(self.view.scale.into());

        if self.looks.is_narrow {
            spacing.around = (4.0 * f64::from(self.view.scale)).round();
        }

        spacing
    }

    fn left_balance(&self) -> f64 {
        const EDGE: f64 = 40.0;

        if self.looks.is_narrow {
            0.0
        } else {
            (EDGE * f64::from(self.view.scale)).round()
        }
    }

    fn scale_wanted(&self) -> f64 {
        let (wide, tall) = widest_and_tallest(&self.opened.sizes, self.looks.layout);
        let Spacing { between, around } = self.margins();
        let balance = self.left_balance();
        let gap = if self.looks.layout == PageLayout::One {
            0.0
        } else {
            between + 1.0
        };
        let usual = POINTS_TO_PIXELS * f64::from(self.view.scale);

        let across =
            (f64::from(self.view.width) - balance - 2.0 * around - gap).max(1.0) / wide.max(1.0);
        let down = (f64::from(self.view.height) - 2.0 * around).max(1.0) / tall.max(1.0);

        let scale = match self.zoom {
            Zoom::Fit(PageFit::Width) => across,
            Zoom::Fit(PageFit::Page) => across.min(down),
            Zoom::Fit(PageFit::ActualSize) => usual,
            Zoom::At(share) => share * usual,
        };

        self.within_reach(scale, usual)
    }

    fn within_reach(&self, scale: f64, usual: f64) -> f64 {
        const LONGEST_SIDE: f64 = 1_000_000.0;

        let longest = self
            .opened
            .sizes
            .iter()
            .map(|(width, height)| width.max(*height))
            .fold(1.0, f32::max);
        let most = (MOST_ZOOM * usual).min(LONGEST_SIDE / f64::from(longest));

        scale.clamp((LEAST_ZOOM * usual).min(most), most)
    }

    pub fn share(&self) -> f64 {
        self.scale / (POINTS_TO_PIXELS * f64::from(self.view.scale))
    }

    fn is_laid_out(&mut self) {
        let scale = self.scale_wanted();

        self.scale = scale;
        self.layout = Arc::new(Layout::of(
            &self.opened.sizes,
            self.looks.layout,
            scale,
            self.margins(),
        ));
        self.is_to_be_asked = true;
    }

    fn middle(&self) -> f64 {
        let wide = f64::from(self.view.width);
        let balance = self.left_balance();

        if self.layout.width > wide {
            (self.layout.width / 2.0 - self.at.0).round()
        } else if self.layout.width <= wide - balance {
            ((wide + balance) / 2.0).round()
        } else {
            (wide / 2.0).round()
        }
    }

    fn top(&self) -> f64 {
        let tall = f64::from(self.view.height);

        if self.layout.height > tall {
            -self.at.1.round()
        } else {
            ((tall - self.layout.height) / 2.0).round()
        }
    }

    fn most(&self) -> (f64, f64) {
        (
            (self.layout.width - f64::from(self.view.width)).max(0.0),
            (self.layout.height - f64::from(self.view.height)).max(0.0),
        )
    }

    fn anchor_under(&self, (x, y): (f64, f64)) -> Anchor {
        self.layout.anchor(x - self.middle(), y - self.top())
    }

    fn anchor_at_the_top(&self) -> Anchor {
        self.anchor_under((f64::from(self.view.width) / 2.0, 0.0))
    }

    fn puts(&mut self, anchor: &Anchor, (x, y): (f64, f64)) {
        let (across, down) = self.layout.point_of(anchor);

        self.scrolls_to((across + self.layout.width / 2.0 - x, down - y));
    }

    fn scrolls_to(&mut self, (across, down): (f64, f64)) {
        let most = self.most();
        let at = (across.clamp(0.0, most.0), down.clamp(0.0, most.1));

        if at != self.at {
            if at.1 != self.at.1 {
                self.goes_down = at.1 > self.at.1;
            }

            self.at = at;
            self.is_to_be_asked = true;
        }
    }

    pub fn goes_to(&mut self, anchor: &Anchor) {
        self.goal = None;
        self.puts(anchor, (f64::from(self.view.width) / 2.0, 0.0));
    }

    fn goes_to_the_start(&mut self) {
        self.at = (self.most().0 / 2.0, 0.0);
    }

    pub fn is_fitted(&mut self, fit: PlaneFit) {
        if fit == self.view {
            return;
        }

        let anchor = self.anchor_at_the_top();

        self.view = fit;
        self.changes_its_size(&anchor, (f64::from(fit.width) / 2.0, 0.0));
    }

    pub fn looks_like(&mut self, looks: Looks) {
        if looks == self.looks {
            return;
        }

        let anchor = self.anchor_at_the_top();

        self.looks = looks;
        self.is_laid_out();
        self.goes_to(&anchor);
    }

    fn changes_its_size(&mut self, anchor: &Anchor, at: (f64, f64)) {
        let before = self.scale;

        self.goal = None;
        self.is_laid_out();
        self.puts(anchor, at);

        if before != self.scale && self.held.has_any_of(anchor.page) {
            self.settles_at = Some(Instant::now() + UNTIL_A_SIZE_HAS_SETTLED);
        }
    }

    pub fn zooms_to(&mut self, zoom: Zoom) {
        let at = (
            f64::from(self.view.width) / 2.0,
            f64::from(self.view.height) / 2.0,
        );

        self.zooms_around(zoom, at);
    }

    fn zooms_around(&mut self, zoom: Zoom, at: (f64, f64)) {
        let anchor = self.anchor_under(at);

        self.zoom = zoom;
        self.changes_its_size(&anchor, at);
    }

    pub fn zooms_by(&mut self, notches: f64, at: Option<(f32, f32)>) {
        let share = (self.share() * A_NOTCH.powf(notches)).clamp(LEAST_ZOOM, MOST_ZOOM);

        match at {
            Some((x, y)) => self.zooms_around(Zoom::At(share), (x.into(), y.into())),
            None => self.zooms_to(Zoom::At(share)),
        }
    }

    pub fn steps_the_zoom(&mut self, is_closer: bool) {
        const STEPS: [f64; 16] = [
            0.1, 0.25, 0.5, 0.67, 0.8, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0, 12.0, 16.0,
        ];
        const HARDLY: f64 = 0.005;

        let now = self.share();
        let next = if is_closer {
            STEPS.into_iter().find(|step| *step > now + HARDLY)
        } else {
            STEPS.into_iter().rev().find(|step| *step < now - HARDLY)
        };

        if let Some(next) = next {
            self.zooms_to(Zoom::At(next));
        }
    }

    pub fn scrolls_by(&mut self, across: f64, down: f64) {
        self.goal = None;
        self.scrolls_to((self.at.0 + across, self.at.1 + down));
    }

    pub fn scrolls_across_to(&mut self, across: f64) {
        self.scrolls_to((across, self.at.1));
    }

    pub fn scrolls_down_to(&mut self, down: f64) {
        self.goal = None;
        self.scrolls_to((self.at.0, down));
    }

    pub fn glides_to(&mut self, down: f64, is_still: bool) {
        let down = down.clamp(0.0, self.most().1);
        let is_far = (down - self.at.1).abs() > 2.5 * f64::from(self.view.height);

        if is_still || is_far {
            self.scrolls_down_to(down);
        } else {
            if self.goal.is_none() {
                self.went_on = Instant::now();
            }

            self.goal = Some(down);
        }
    }

    pub fn glides_by(&mut self, down: f64, is_still: bool) {
        let from = self.goal.unwrap_or(self.at.1);

        self.glides_to(from + down, is_still);
    }

    fn glides_on(&mut self, now: Instant) -> bool {
        const LEAST: f64 = 0.75;
        const TIME: f64 = 0.05;
        const A_REFRESH: f64 = 0.008;

        let Some(goal) = self.goal else {
            return false;
        };
        let gone = now
            .saturating_duration_since(self.went_on)
            .as_secs_f64()
            .max(A_REFRESH);
        let share = 1.0 - (-gone / TIME).exp();
        let left = goal - self.at.1;

        self.went_on = now;

        if left.abs() * (1.0 - share) < LEAST {
            self.goal = None;
            self.scrolls_to((self.at.0, goal));
        } else {
            self.scrolls_to((self.at.0, self.at.1 + left * share));
        }

        true
    }

    pub fn goes_on(&mut self, now: Instant) -> bool {
        if self.settles_at.is_some_and(|at| at <= now) {
            self.settles_at = None;
            self.is_to_be_asked = true;
        }

        self.glides_on(now)
    }

    pub fn goes_on_at_last(&self, now: Instant) -> Option<Instant> {
        self.goal.map(|_| now).or(self.settles_at)
    }

    pub const fn height_of_a_view(&self) -> f64 {
        self.view.height as f64
    }

    pub const fn scale_of_the_screen(&self) -> f64 {
        self.view.scale as f64
    }

    pub fn end(&self) -> f64 {
        self.most().1
    }

    pub fn scroll_fraction(&self) -> f32 {
        let end = self.most().1;

        if end <= 0.0 {
            0.0
        } else {
            (self.at.1 / end).clamp(0.0, 1.0) as f32
        }
    }

    pub fn scrolls_to_fraction(&mut self, fraction: f32) {
        let fraction = f64::from(fraction.clamp(0.0, 1.0));
        let target = fraction * self.end();

        self.landed = None;
        self.scrolls_down_to(target);
    }

    pub fn page_of_fraction(&self, fraction: f32) -> u32 {
        let count = self.pages();

        if count <= 1 {
            return 0;
        }

        (fraction.clamp(0.0, 1.0) * (count - 1) as f32).round() as u32
    }

    pub fn page_size(&self, page: u32) -> (f32, f32) {
        self.opened
            .sizes
            .get(page as usize)
            .copied()
            .unwrap_or((595.0, 842.0))
    }

    pub fn small_picture(&self, page: u32) -> Option<Picture> {
        self.small(page)
    }

    pub fn is_the_cover(&self, cut: &Cut) -> bool {
        self.opened
            .sizes
            .first()
            .is_some_and(|size| *cut == small_of(*size, 0, Tint::AsWritten))
    }

    pub fn two_pages_shown(&self) -> Option<(u32, u32)> {
        if self.looks.layout == PageLayout::One {
            return None;
        }

        let range = self.layout.row_pages(self.page());

        (range.end > range.start + 1).then_some((range.start, range.end - 1))
    }

    pub fn section_progress(&self, start_page: u32, end_page: u32) -> f32 {
        let span = end_page.saturating_sub(start_page).max(1);
        let page = self.page();

        if page < start_page {
            return 0.0;
        }

        let done = page.saturating_sub(start_page).min(span);

        (done as f32 / span as f32).clamp(0.0, 1.0)
    }

    pub fn heading(&self) -> (Option<String>, String) {
        if let Some(contents) = &self.contents
            && let Some(chapter) = self.chapter()
            && let Some((parent, section)) = contents.heading_for(chapter)
        {
            return (parent.map(str::to_owned), section.to_owned());
        }

        (None, self.name.clone())
    }

    pub fn chapter_of_page(&self, page: u32) -> Option<usize> {
        self.contents.as_ref()?.chapter_at(page, f32::MAX)
    }

    pub fn spans(&self) -> (PlaneSpan, PlaneSpan) {
        let most = self.most();

        (
            PlaneSpan {
                at: self.at.0,
                most: most.0,
            },
            PlaneSpan {
                at: self.at.1,
                most: most.1,
            },
        )
    }

    fn landed(&self) -> Option<Landed> {
        self.landed.filter(|landed| landed.at == self.at)
    }

    pub fn chapter(&self) -> Option<usize> {
        if let Some(chapter) = self.landed().and_then(|landed| landed.chapter) {
            return Some(chapter);
        }

        let page = self.page();
        let anchor = self.anchor_under((
            f64::from(self.view.width) / 2.0,
            f64::from(self.view.height) * READ_FROM_THE_TOP,
        ));
        let (_, tall) = *self.opened.sizes.get(page as usize)?;

        let down = if anchor.page == page {
            (anchor.down * f64::from(tall)) as f32
        } else {
            tall
        };

        self.contents.as_ref()?.chapter_at(page, down)
    }

    pub fn page(&self) -> u32 {
        if let Some(landed) = self.landed() {
            return landed.page;
        }

        let middle = f64::from(self.view.height) * READ_FROM_THE_TOP - self.top();

        if self.at.1 > 0.0 && self.at.1 >= self.most().1 {
            self.layout
                .pages_within(self.at.1, self.layout.height)
                .last()
                .unwrap_or_default()
                .max(self.layout.page_at(0.0, middle))
        } else if self.at.1 <= 0.0 {
            0
        } else {
            self.layout.page_at(0.0, middle)
        }
    }

    pub fn shows_the_page(&mut self, page: u32, top: Option<f32>) {
        let page = page.min(self.pages().saturating_sub(1));
        let (Some(place), Some((_, tall))) = (
            self.layout.place(page).copied(),
            self.opened.sizes.get(page as usize).copied(),
        ) else {
            return;
        };
        let above = self.margins().around / 2.0;

        let down = f64::from(top.unwrap_or_default()) / f64::from(tall) * f64::from(place.height);

        self.goal = None;
        self.scrolls_to((self.at.0, place.top + down - above));
        self.landed = Some(Landed {
            at: self.at,
            page,
            chapter: None,
            is_from_the_side: false,
        });
    }

    pub fn jumps_to_a_chapter(&mut self, row: usize) {
        let Some((at, page, top)) = self.contents.as_ref().and_then(|contents| {
            let at = *contents.rows.get(row)?;
            let chapter = &contents.chapters[at];

            Some((at, chapter.page?, chapter.top))
        }) else {
            return;
        };

        self.is_led_by_the_side_to(page, top);

        if let Some(landed) = &mut self.landed {
            landed.chapter = Some(at);
        }
    }

    pub fn is_led_by_the_side_to(&mut self, page: u32, top: Option<f32>) {
        let goes_on = self.landed().is_some_and(|landed| landed.is_from_the_side);

        if !goes_on {
            self.remembers_where_it_was();
        }

        self.shows_the_page(page, top);

        if let Some(landed) = &mut self.landed {
            landed.is_from_the_side = true;
        }
    }

    pub fn jumps_to(&mut self, page: u32, top: Option<f32>) {
        self.remembers_where_it_was();
        self.shows_the_page(page, top);
    }

    fn remembers_where_it_was(&mut self) {
        const MOST: usize = 100;

        if self.back.len() == MOST {
            self.back.remove(0);
        }

        self.back.push(self.anchor_at_the_top());
    }

    pub fn goes_back(&mut self) {
        if let Some(anchor) = self.back.pop() {
            self.goes_to(&anchor);
        }
    }

    pub fn page_beside(&self, by: i32) -> u32 {
        let page = self.page();
        let is_at_its_top = self.layout.place(page).is_some_and(|place| {
            (place.top + self.top()).abs() <= 2.0 * self.margins().around || place.top > self.at.1
        });

        if by < 0 && !is_at_its_top {
            page
        } else {
            self.layout.beside(page, by)
        }
    }

    fn page_and_point(&self, (x, y): (f32, f32)) -> Option<(u32, (f32, f32))> {
        let anchor = self.anchor_under((x.into(), y.into()));
        let (width, height) = *self.opened.sizes.get(anchor.page as usize)?;

        Some((
            anchor.page,
            (
                (anchor.across * f64::from(width)) as f32,
                (anchor.down * f64::from(height)) as f32,
            ),
        ))
    }

    pub fn link_at(&self, at: (f32, f32)) -> Option<Link> {
        let (page, point) = self.page_and_point(at)?;

        self.words
            .get(&page)?
            .links
            .iter()
            .rfind(|link| link.spot.holds(point))
            .cloned()
    }

    fn mark_at(&self, at: (f32, f32)) -> Option<Mark> {
        let (page, point) = self.page_and_point(at)?;

        let place = self.words.get(&page)?.place_at(point)?;

        Some(Mark { page, place })
    }

    pub fn is_pointed_at(&mut self, at: Option<(f32, f32)>) {
        self.pointed_at = at;
        self.looks_at_what_is_pointed_at();
    }

    fn looks_at_what_is_pointed_at(&mut self) {
        let at = self.pointed_at;
        let link = at.and_then(|at| self.link_at(at));
        let is_over_text =
            at.and_then(|at| self.page_and_point(at))
                .is_some_and(|(page, point)| {
                    self.words
                        .get(&page)
                        .is_some_and(|words| words.is_over_text(point))
                });

        self.pointed_link = link;
        self.is_over_text = is_over_text;
    }

    pub fn is_pressed(&mut self, at: (f32, f32), times: u8, goes_on: bool) {
        self.goal = None;

        if goes_on && let (Some(chosen), Some(to)) = (self.chosen, self.mark_at(at)) {
            self.chosen = Some(Chosen { to, ..chosen });
            return;
        }

        let around = match times {
            2 => Words::word_around,
            3 => Words::line_around,

            _ => {
                self.chosen = self.mark_at(at).map(|from| Chosen { from, to: from });
                return;
            }
        };
        let found = self.page_and_point(at).and_then(|(page, point)| {
            let (from, to) = around(self.words.get(&page)?, point)?;

            Some(Chosen {
                from: Mark { page, place: from },
                to: Mark { page, place: to },
            })
        });

        self.chosen = found.or(self.chosen);
    }

    pub fn is_dragged_to(&mut self, (x, y): (f32, f32)) {
        const FASTER: f32 = 0.35;

        let tall = self.view.height;
        let past = if y < 0.0 {
            y
        } else if y > tall {
            y - tall
        } else {
            0.0
        };

        if past != 0.0 {
            self.scrolls_by(0.0, (past * FASTER).into());
        }

        let within = (x, y.clamp(0.0, (tall - 1.0).max(0.0)));

        if let (Some(chosen), Some(to)) = (self.chosen, self.mark_at(within)) {
            self.chosen = Some(Chosen { to, ..chosen });
        }
    }

    pub const fn is_taken_at(&mut self, at: (f32, f32)) {
        self.goal = None;
        self.taken_at = Some(at);
    }

    pub fn is_pulled_to(&mut self, (x, y): (f32, f32)) {
        if let Some((from_x, from_y)) = self.taken_at.replace((x, y)) {
            self.scrolls_by((from_x - x).into(), (from_y - y).into());
        }
    }

    pub fn text_at_once(&self) -> Option<String> {
        let chosen = self.chosen.filter(|chosen| !chosen.is_empty())?;
        let (from, to) = chosen.ordered();

        (from.page..=to.page)
            .map(|page| {
                let words = self.words.get(&page)?;
                let (from, to) = chosen.on(page, words.letters.len()).unwrap_or_default();

                Some(words.text(from, to))
            })
            .collect::<Option<Vec<_>>>()
            .map(|pages| pages.join("\n"))
    }

    pub fn has_chosen(&self) -> bool {
        self.chosen.is_some_and(|chosen| !chosen.is_empty())
    }

    pub fn chooses_all(&mut self) {
        self.chosen = Some(Chosen {
            from: Mark { page: 0, place: 0 },
            to: Mark {
                page: self.pages().saturating_sub(1),
                place: usize::MAX,
            },
        });
    }

    pub fn copies(&mut self) -> Option<String> {
        let (from, to) = self.chosen.filter(|chosen| !chosen.is_empty())?.ordered();

        let chosen = Chosen { from, to };

        let heard = (from.page..=to.page)
            .filter_map(|page| {
                if self.broken.contains(&page) {
                    return Some((page, String::new()));
                }

                let words = self.words.get(&page)?;
                let text = chosen
                    .on(page, words.letters.len())
                    .map(|(from, to)| words.text(from, to))
                    .unwrap_or_default();

                Some((page, text))
            })
            .collect();

        self.copying = Some(Copying { from, to, heard });
        self.is_to_be_asked = true;
        self.is_copied()
    }

    pub fn seeks(&mut self, needle: Needle) {
        let is_empty = needle.text.trim().is_empty();

        self.finding.begins(needle, self.page(), self.pages());
        self.awaits_the_hit = false;

        if let Some(document) = &self.document {
            if is_empty {
                document.seeks_no_more();
            } else {
                document.seeks(
                    self.finding.number,
                    self.finding.needle.clone(),
                    self.page(),
                );
            }
        }
    }

    pub fn seeks_again(&mut self) {
        if self.finding.is_open && !self.finding.needle.text.is_empty() {
            self.seeks(self.finding.needle.clone());
        }
    }

    pub fn steps_through_the_hits(&mut self, is_forward: bool) {
        if self.finding.steps(is_forward) {
            self.shows_the_hit();
        }
    }

    fn shows_the_hit(&mut self) {
        let Some((page, (from, to))) = self.finding.hit() else {
            return;
        };

        let band = self
            .words
            .get(&page)
            .and_then(|words| words.bands(from as usize, to as usize).first().copied());

        self.awaits_the_hit = !self.words.contains_key(&page);

        let Some(band) = band else {
            if !self.is_in_sight(page) {
                self.shows_the_page(page, None);
            }

            return;
        };
        let Some([left, top, width, height]) = self.seen_at(page, &band) else {
            return;
        };
        let (wide, tall) = (f64::from(self.view.width), f64::from(self.view.height));
        let edge = self.margins().around + 48.0 * f64::from(self.view.scale);

        let is_seen = top >= edge && top + height <= tall - edge;
        let is_beside = left < 0.0 || left + width > wide;

        let down = if is_seen { 0.0 } else { top - tall / 3.0 };
        let across = if is_beside {
            left + width / 2.0 - wide / 2.0
        } else {
            0.0
        };

        self.scrolls_by(across, down);
    }

    fn seen_at(&self, page: u32, spot: &Spot) -> Option<[f64; 4]> {
        let place = self.layout.place(page)?;
        let (width, height) = *self.opened.sizes.get(page as usize)?;

        let (across, down) = (
            f64::from(place.width) / f64::from(width),
            f64::from(place.height) / f64::from(height),
        );

        Some([
            self.middle() + place.left + f64::from(spot.left) * across,
            self.top() + place.top + f64::from(spot.top) * down,
            f64::from(spot.width()) * across,
            f64::from(spot.height()) * down,
        ])
    }

    fn in_sight(&self) -> std::ops::Range<u32> {
        let from = -self.top();

        self.layout
            .pages_within(from, from + f64::from(self.view.height))
    }

    fn is_in_sight(&self, page: u32) -> bool {
        self.in_sight().contains(&page)
    }

    pub fn sees_the_thumbs(&mut self, mut pages: Vec<u32>) {
        const MOST: usize = 96;

        let known = std::mem::take(&mut self.thumbs);

        pages.extend(
            known
                .into_iter()
                .filter(|page| !pages.contains(page))
                .collect::<Vec<_>>(),
        );
        pages.truncate(MOST);
        self.thumbs = pages;
        self.is_to_be_asked = true;
    }

    fn small(&self, page: u32) -> Option<Picture> {
        let size = *self.opened.sizes.get(page as usize)?;

        self.held
            .picture(&small_of(size, page, self.looks.tint))
            .or_else(|| self.held.picture(&small_of(size, page, Tint::AsWritten)))
            .cloned()
    }

    pub fn drawn(&self) -> Vec<Drawn> {
        let (middle, top) = (self.middle(), self.top());
        let hit = self.finding.hit().filter(|_| self.finding.is_open);

        self.in_sight()
            .filter_map(|page| {
                let place = self.layout.place(page)?;
                let (left, top) = (middle + place.left, top + place.top);
                let whole = (place.width, place.height);

                let pictures = self
                    .held
                    .shown(page, whole, self.looks.tint)
                    .into_iter()
                    .map(|(cut, picture)| (placed(&cut, whole, (left, top)), picture))
                    .collect();
                let words = self.words.get(&page);
                let bands = |from: usize, to: usize| -> Vec<[f32; 4]> {
                    words
                        .map(|words| words.bands(from, to))
                        .unwrap_or_default()
                        .iter()
                        .filter_map(|band| {
                            self.seen_at(page, band)
                                .map(|seen| seen.map(|part| part as f32))
                        })
                        .collect()
                };
                let chosen = self
                    .chosen
                    .zip(words)
                    .and_then(|(chosen, words)| chosen.on(page, words.letters.len()))
                    .map(|(from, to)| bands(from, to))
                    .unwrap_or_default();
                let hits = if self.finding.is_open {
                    self.finding
                        .hits_on(page)
                        .iter()
                        .flat_map(|(from, to)| bands(*from as usize, *to as usize))
                        .collect()
                } else {
                    Vec::new()
                };
                let hit = hit
                    .filter(|(of, _)| *of == page)
                    .map(|(_, (from, to))| bands(from as usize, to as usize))
                    .unwrap_or_default();

                Some(Drawn {
                    #[cfg(test)]
                    page,
                    left: left as f32,
                    top: top as f32,
                    width: place.width as f32,
                    height: place.height as f32,
                    pictures,
                    chosen,
                    hits,
                    hit,
                    is_broken: self.broken.contains(&page),
                })
            })
            .collect()
    }

    pub fn words_in_sight(&self) -> Vec<(u32, Arc<Words>)> {
        self.in_sight()
            .filter_map(|page| Some((page, Arc::clone(self.words.get(&page)?))))
            .collect()
    }

    pub fn lines_in_sight(&self) -> Vec<([f32; 4], String)> {
        self.words_in_sight()
            .iter()
            .flat_map(|(page, words)| {
                let mut lines = Vec::new();
                let mut from = 0;

                for line in words.letters.split(|letter| letter.letter == '\n') {
                    let to = from + line.len();
                    let band = words
                        .bands(from, to)
                        .into_iter()
                        .reduce(|one, other| one.with(&other));

                    if let Some(seen) = band.and_then(|band| self.seen_at(*page, &band)) {
                        lines.push((seen.map(|part| part as f32), words.text(from, to)));
                    }

                    from = to + 1;
                }

                lines
            })
            .filter(|([_, top, _, height], text)| {
                top + height > 0.0 && *top < self.view.height && !text.trim().is_empty()
            })
            .collect()
    }

    pub fn asks_for_what_it_needs(&mut self) {
        const MOST_BYTES: usize = 112 << 20;
        const MOST_WORDS: usize = 200;

        if !std::mem::take(&mut self.is_to_be_asked) || !self.is_ready() {
            return;
        }

        self.looks_at_what_is_pointed_at();

        let in_sight = self.in_sight();
        let needed = self.needed();
        let cuts: HashSet<Cut> = needed
            .iter()
            .filter_map(|job| match job {
                Job::Draw(cut) => Some(*cut),
                Job::Words(_) => None,
            })
            .collect();

        self.held.uses(&cuts);

        let of_the_view = self.view.width as usize * self.view.height as usize * 4;
        let pages: HashSet<u32> = in_sight
            .clone()
            .chain(self.thumbs.iter().copied())
            .collect();

        self.held
            .lets_go_past(MOST_BYTES.max(8 * of_the_view), &pages);

        if self.words.len() > MOST_WORDS {
            let chosen = self.chosen.map(|chosen| chosen.ordered());

            self.words.retain(|page, _| {
                page.abs_diff(in_sight.start) < MOST_WORDS as u32 / 4
                    || chosen.is_some_and(|(from, to)| *page == from.page || *page == to.page)
            });
        }

        let missing: Vec<Job> = needed
            .into_iter()
            .filter(|job| {
                !self.broken.contains(&job.page())
                    && match job {
                        Job::Draw(cut) => !self.held.has(cut),
                        Job::Words(page) => !self.words.contains_key(page),
                    }
            })
            .collect();

        if let Some(document) = &self.document {
            document.wants(self.heard, missing);
        }
    }

    #[cfg(test)]
    pub fn has_all_it_needs(&self) -> bool {
        self.is_ready()
            && self.contents.is_some()
            && self.settles_at.is_none()
            && self.goal.is_none()
            && self.needed().iter().all(|job| match job {
                Job::Draw(cut) => self.held.has(cut),
                Job::Words(page) => self.words.contains_key(page),
            })
    }

    #[cfg(test)]
    pub fn is_sharp(&self) -> bool {
        self.in_sight().all(|page| {
            self.layout.place(page).is_some_and(|place| {
                cuts_of((place.width, place.height), page, self.looks.tint)
                    .all(|cut| self.held.has(&cut))
            })
        })
    }

    fn needed(&self) -> Vec<Job> {
        const ROWS_AHEAD: i32 = 2;
        const ROWS_BEHIND: i32 = 1;
        const SMALL_AROUND: u32 = 12;
        const COPIED_AT_ONCE: usize = 64;

        let tint = self.looks.tint;
        let sizes = &self.opened.sizes;
        let in_sight = self.in_sight();
        let is_settled = self.settles_at.is_none();

        let small = |page: u32| {
            sizes
                .get(page as usize)
                .map(|size| Job::Draw(small_of(*size, page, tint)))
        };
        let middle = f64::from(self.view.height) / 2.0;
        let from = -self.top();
        let (left, right) = (-self.middle(), f64::from(self.view.width) - self.middle());

        let mut jobs: Vec<Job> = in_sight
            .clone()
            .filter(|page| !self.held.has_any_of(*page))
            .filter_map(small)
            .collect();

        if is_settled {
            let mut sharp: Vec<(f64, Cut)> = in_sight
                .clone()
                .filter_map(|page| Some((page, *self.layout.place(page)?)))
                .flat_map(|(page, place)| {
                    cuts_of((place.width, place.height), page, tint).map(move |cut| (place, cut))
                })
                .filter_map(|(place, cut)| {
                    let top = place.top + f64::from(cut.from.1) - from;
                    let bottom = top + f64::from(cut.size.1);
                    let across = place.left + f64::from(cut.from.0);

                    let is_seen = bottom > 0.0
                        && top < 2.0 * middle
                        && across < right
                        && across + f64::from(cut.size.0) > left;

                    is_seen.then(|| (((top + bottom) / 2.0 - middle).abs(), cut))
                })
                .collect();

            sharp.sort_by(|(one, _), (other, _)| one.total_cmp(other));
            jobs.extend(sharp.into_iter().map(|(_, cut)| Job::Draw(cut)));
        }

        jobs.extend(in_sight.clone().map(Job::Words));
        jobs.extend(self.thumbs.iter().copied().filter_map(small));

        if let Some(copying) = &self.copying {
            jobs.extend(
                (copying.from.page..=copying.to.page)
                    .filter(|page| !copying.heard.contains_key(page))
                    .take(COPIED_AT_ONCE)
                    .map(Job::Words),
            );
        }

        if let Some((page, _)) = self.finding.hit().filter(|_| self.awaits_the_hit) {
            jobs.push(Job::Words(page));
        }

        if is_settled {
            let (ahead, behind) = if self.goes_down {
                (ROWS_AHEAD, -ROWS_BEHIND)
            } else {
                (-ROWS_AHEAD, ROWS_BEHIND)
            };
            let last = in_sight.end.saturating_sub(1);
            let edge = |by: i32| if by > 0 { last } else { in_sight.start };

            let steps = (1..=ROWS_AHEAD)
                .map(|step| step * ahead.signum())
                .chain([behind]);

            for by in steps {
                let first = self.layout.beside(edge(by), by);

                if in_sight.contains(&first) {
                    continue;
                }

                let after = self.layout.beside(first, 1).max(first + 1);

                for page in (first..after).take(2) {
                    let Some(place) = self.layout.place(page) else {
                        continue;
                    };

                    jobs.extend(
                        cuts_of((place.width, place.height), page, tint)
                            .take(6)
                            .map(Job::Draw),
                    );
                    jobs.push(Job::Words(page));
                }
            }
        }

        let around = (1..=SMALL_AROUND).flat_map(|away| {
            [
                in_sight.end.checked_add(away - 1),
                in_sight.start.checked_sub(away),
            ]
        });

        jobs.extend(around.flatten().filter_map(small));

        if self.wants_cover
            && !self.was_locked
            && !self.cover_saved
            && let Some(size) = sizes.first()
        {
            jobs.push(Job::Draw(small_of(*size, 0, Tint::AsWritten)));
        }

        let mut known = HashSet::new();

        jobs.retain(|job| known.insert(*job));
        jobs
    }

    pub fn forgets_what_was_drawn(&mut self) {
        self.held.forget();
        self.words.clear();
        self.broken.clear();
        self.heard = 0;
        self.is_to_be_asked = true;
    }
}

fn placed(cut: &Cut, whole: (u32, u32), (left, top): (f64, f64)) -> [f32; 4] {
    let across = |at: u32| {
        (left + f64::from(at) * f64::from(whole.0) / f64::from(cut.whole.0)).round() as f32
    };
    let down = |at: u32| {
        (top + f64::from(at) * f64::from(whole.1) / f64::from(cut.whole.1)).round() as f32
    };

    let (from, to) = (
        (across(cut.from.0), down(cut.from.1)),
        (
            across(cut.from.0 + cut.size.0),
            down(cut.from.1 + cut.size.1),
        ),
    );

    [from.0, from.1, to.0 - from.0, to.1 - from.1]
}
