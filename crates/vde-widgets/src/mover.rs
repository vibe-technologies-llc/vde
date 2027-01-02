mod spring;
mod tiling;

use std::{
    collections::{HashMap, HashSet},
    mem::{self, discriminant},
    ops::Range,
    time::{Duration, Instant},
};

use spring::GOES;
pub use spring::{COMES, Spring};
use tiling::Tiling;
pub use tiling::{Seen, Tile, Tiled, Tiles};
use vde_core::Rgb;

use crate::{
    Along, Coming, Entrance, Finish, Glider, Hop, Joint, Moving, PaneId, Rect, Shape, Tint,
};

const DRAINS_NO_OFTENER: Duration = Duration::from_millis(50);
const A_STEP_AROUND: Duration = Duration::from_millis(300);
const A_HOP: Duration = Duration::from_millis(1100);
const LONGEST_STEP: f32 = 0.05;
const FIRST_STEP: f32 = 0.008;
const NEAR: f32 = 0.25;
const NEARLY_THERE: f32 = 0.004;
const GOES_DARK: f32 = 120.0;
const MAKES_ROOM: f32 = 54.0;
const LEADS: f32 = 1.55;
const FOLLOWS: f32 = 0.8;
const DEEP: f32 = 1e5;
const READABLE: f32 = 0.4;
const RESTING_SQUARE: f32 = 0.3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stand {
    pub size: (u32, u32),
    pub scale: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrowsFrom {
    Above,
    Below,
}

#[derive(Clone, Copy, Debug)]
pub struct Moment {
    pub now: Instant,
    pub is_still: bool,
    pub stand: Stand,
}

#[derive(Clone, Copy, Debug)]
struct OpenTab {
    rect: Rect,
    ground: Tint,
    behind: Tint,
    line: Tint,
    corner: f32,
    foot: f32,
    thin: f32,
    corner_of_the_page: Rect,
}

#[derive(Clone, Copy, Debug)]
struct Gliding {
    x: Spring,
    y: Spring,
    width: Spring,
    height: Spring,
    ends_as_high_as: f32,
    shown: Rect,
    is_seen: bool,
    grows_within: Option<Rect>,
}

#[derive(Clone, Copy, Debug)]
struct Holding {
    shown: Rect,
    ends_as_high_as: f32,
}

#[derive(Clone, Copy, Debug)]
struct Glowing {
    strength: Spring,
    tint: Tint,
    is_seen: bool,
}

#[derive(Clone, Debug)]
struct Group {
    x: Spring,
    y: Spring,
    presence: Spring,
    width: Option<Spring>,
    left: f32,
    waits: f32,
    from: (f32, f32),
    fades: bool,
    takes_the_place_of_another: bool,
    parent: Option<Entrance>,
    is_new: bool,
    clip: Option<Rect>,
    hung_at: (f32, f32),
    moved: (f32, f32),
    drawn: Range<usize>,
    clips: Vec<(usize, Option<Rect>)>,
}

#[derive(Clone, Debug)]
struct Leaving {
    who: Entrance,
    parent: Option<Entrance>,
    is_laid: bool,
    shapes: Vec<Shape>,
    presence: Spring,
    drawn_at: f32,
    from: (f32, f32),
    clip: Option<Rect>,
    width: Option<Spring>,
    left: f32,
    hung_at: (f32, f32),
    moved: (f32, f32),
    lies: Option<(f32, f32)>,
}

#[derive(Clone, Copy, Debug)]
struct Strip {
    shown: Entrance,
    lies: (f32, f32),
    across: Spring,
    down: Spring,
    is_seen: bool,
}

#[derive(Clone, Copy, Debug)]
struct Level {
    who: Option<Entrance>,
    by: Offset,
    base: (f32, f32),
    start: usize,
    clip: Option<Rect>,
    outer: Option<Rect>,
    asked: Option<Rect>,
    holding: Option<Holding>,
    seen_through: Option<Option<Rect>>,
    still_to_go: Option<(Spring, Spring)>,
}

#[derive(Clone, Copy, Debug)]
struct Offset {
    x: f32,
    y: f32,
    opacity: f32,
}

#[derive(Debug, Default)]
pub struct Mover {
    began: Option<Instant>,
    last: Option<Instant>,
    stand: Option<Stand>,
    grows_from: Option<GrowsFrom>,
    pace: Option<f32>,
    step: f32,
    snaps: bool,
    only_fades: bool,
    stays_put: bool,
    tiling: Tiling,
    gliding: HashMap<Glider, Gliding>,
    glowing: HashMap<u64, Glowing>,
    groups: HashMap<Entrance, Group>,
    here: HashSet<Entrance>,
    leaving: Vec<Leaving>,
    strips: HashMap<Option<Entrance>, Strip>,
    hopping: Option<Spring>,
    clip: Option<Rect>,
    asked: Option<Rect>,
    placed: Vec<Shape>,
    before: Vec<Shape>,
    wakes_at: Option<Instant>,
}

impl Offset {
    const NONE: Self = Self {
        x: 0.0,
        y: 0.0,
        opacity: 1.0,
    };

    fn rect(&self, rect: Rect) -> Rect {
        rect.moved(self.x, self.y)
    }

    fn tint(&self, tint: Tint) -> Tint {
        tint.faded(self.opacity)
    }

    fn apply(&self, shape: &mut Shape) {
        match shape {
            Shape::Fill { rect, tint, .. }
            | Shape::Light { rect, tint, .. }
            | Shape::Border { rect, tint, .. }
            | Shape::Wedge { rect, tint, .. }
            | Shape::Shadow { rect, tint, .. }
            | Shape::Icon { rect, tint, .. } => {
                *rect = self.rect(*rect);
                *tint = self.tint(*tint);
            }

            Shape::Text { x, y, tint, .. } => {
                *x += self.x;
                *y += self.y;
                *tint = self.tint(*tint);
            }

            Shape::Named { rect, tint, .. } => {
                *rect = self.rect(*rect);
                *tint = self.tint(*tint);
            }

            Shape::Sample(sample) => {
                sample.rect = self.rect(sample.rect);
                sample.tint = self.tint(sample.tint);
            }

            Shape::Specimen { rect, opacity, .. }
            | Shape::Picture { rect, opacity, .. }
            | Shape::Line { rect, opacity, .. } => {
                *rect = self.rect(*rect);
                *opacity *= self.opacity;
            }

            Shape::ClipTo(rect) => *rect = rect.map(|rect| self.rect(rect)),
            Shape::Island(rect) => *rect = rect.map(|rect| self.rect(rect)),
            Shape::Mainland(rect) => *rect = self.rect(*rect),
            Shape::Moving(_) => {}
        }
    }

    fn applied(&self, shape: &Shape) -> Shape {
        let mut shape = shape.clone();

        self.apply(&mut shape);
        shape
    }
}

impl Strip {
    const fn showing(who: Entrance) -> Self {
        Self {
            shown: who,
            lies: (0.0, 0.0),
            across: Spring::resting(0.0),
            down: Spring::resting(0.0),
            is_seen: true,
        }
    }

    fn away_from(&self, (across, down): (f32, f32)) -> (f32, f32) {
        (
            (across - self.across.at).round(),
            (down - self.down.at).round(),
        )
    }

    fn turns_to(&mut self, who: Entrance, lies: (f32, f32), no_farther_than: Option<(f32, f32)>) {
        self.shown = who;
        self.lies = lies;

        if let Some((across, down)) = no_farther_than {
            self.across.is_no_farther_than(across.abs(), lies.0);
            self.down.is_no_farther_than(down.abs(), lies.1);
        }
    }

    fn goes(&mut self, step: f32) -> bool {
        let is_moving = [
            self.across.go(self.lies.0, step, COMES, NEAR),
            self.down.go(self.lies.1, step, COMES, NEAR),
        ]
        .contains(&true);

        if !is_moving {
            *self = Self::showing(self.shown);
        }

        is_moving
    }
}

impl Level {
    fn lies_at(&self) -> (f32, f32) {
        (self.base.0 + self.by.x, self.base.1 + self.by.y)
    }

    fn carried(&self, rect: Rect) -> Rect {
        let moved = self.by.rect(rect);

        let Some((asked, outer)) = self.asked.zip(self.outer) else {
            return moved;
        };
        let side = |own: f32, asked: f32, outer: f32, moved: f32| {
            if own == asked { outer } else { moved }
        };

        let (left, top) = (
            side(rect.x, asked.x, outer.x, moved.x),
            side(rect.y, asked.y, outer.y, moved.y),
        );
        let (right, bottom) = (
            side(rect.right(), asked.right(), outer.right(), moved.right()),
            side(
                rect.bottom(),
                asked.bottom(),
                outer.bottom(),
                moved.bottom(),
            ),
        );

        Rect::new(left, top, (right - left).max(0.0), (bottom - top).max(0.0))
    }
}

impl Holding {
    fn lets_reach_its_end(&self, rect: Rect) -> Rect {
        let end_at_rest = self.shown.y + self.ends_as_high_as;

        if rect.bottom() + 1.0 < end_at_rest {
            return rect;
        }

        Rect {
            height: (self.shown.bottom() - rect.y).max(0.0),
            ..rect
        }
    }
}

impl Gliding {
    fn resting(at: Rect) -> Self {
        Self {
            x: Spring::resting(at.x),
            y: Spring::resting(at.y),
            width: Spring::resting(at.width),
            height: Spring::resting(at.height),
            ends_as_high_as: at.height,
            shown: at,
            grows_within: None,
            is_seen: true,
        }
    }
}

impl Mover {
    pub fn placed(&self) -> &[Shape] {
        &self.placed
    }

    pub fn tile_of(&self, pane: PaneId) -> Option<Tile> {
        self.tiling.tile_of(pane)
    }

    pub fn carded(&self) -> f32 {
        self.tiling.carded()
    }

    pub const fn goes_at(&mut self, pace: f32) {
        self.pace = Some(pace);
    }

    pub const fn only_fades(&mut self, only_fades: bool) {
        self.only_fades = only_fades;
    }

    pub const fn grows_from(&mut self, end: Option<GrowsFrom>) {
        self.grows_from = end;
    }

    fn grew(&mut self, before: Stand, now: Stand) -> bool {
        let Some(end) = self.grows_from else {
            return false;
        };

        if before.size.0 != now.size.0 || before.scale != now.scale {
            return false;
        }

        if end == GrowsFrom::Below {
            self.carries_all_by(now.size.1 as f32 - before.size.1 as f32);
        }

        true
    }

    fn carries_all_by(&mut self, down: f32) {
        let by = Offset {
            y: down,
            ..Offset::NONE
        };
        let carried = |clip: &mut Option<Rect>| *clip = clip.map(|rect| by.rect(rect));

        for shape in self
            .leaving
            .iter_mut()
            .flat_map(|leaving| &mut leaving.shapes)
            .chain(&mut self.placed)
        {
            by.apply(shape);
        }

        for clip in self
            .leaving
            .iter_mut()
            .map(|leaving| &mut leaving.clip)
            .chain(self.groups.values_mut().map(|group| &mut group.clip))
        {
            carried(clip);
        }

        let hung_on_another = self
            .leaving
            .iter_mut()
            .filter(|leaving| leaving.parent.is_some())
            .map(|leaving| &mut leaving.hung_at)
            .chain(
                self.groups
                    .values_mut()
                    .filter(|group| group.parent.is_some())
                    .map(|group| &mut group.hung_at),
            );

        for hung_at in hung_on_another {
            hung_at.1 += down;
        }

        for gliding in self.gliding.values_mut() {
            gliding.y.at += down;
            gliding.shown = by.rect(gliding.shown);
        }
    }

    pub fn begin(&mut self, tiles: &Tiles, moment: Moment) {
        let now = moment.now;
        let is_first = self.began.is_none();

        self.began.get_or_insert(now);
        self.step = self.last.take().map_or(FIRST_STEP, |last| {
            now.saturating_duration_since(last)
                .as_secs_f32()
                .min(LONGEST_STEP)
        }) * self.pace.unwrap_or(1.0);

        let stands_anew = self
            .stand
            .is_some_and(|stand| stand != moment.stand && !self.grew(stand, moment.stand));

        self.snaps = moment.is_still || is_first || stands_anew;
        self.stays_put = self.snaps || self.only_fades;
        self.stand = Some(moment.stand);
        self.wakes_at = None;

        if self
            .tiling
            .settle(tiles, moment.stand.scale, self.step, self.stays_put)
        {
            self.goes_on(now);
        }
    }

    pub fn place<'a>(
        &mut self,
        shapes: impl Iterator<Item = &'a Shape> + Clone,
        moment: Moment,
    ) -> Option<Instant> {
        let now = moment.now;
        let began = *self.began.get_or_insert(now);

        mem::swap(&mut self.placed, &mut self.before);
        self.placed.clear();
        self.clip = None;
        self.asked = None;
        self.gliding
            .values_mut()
            .for_each(|gliding| gliding.is_seen = false);
        self.glowing
            .values_mut()
            .for_each(|glowing| glowing.is_seen = false);
        self.leaving
            .iter_mut()
            .for_each(|leaving| leaving.is_laid = false);
        self.strips
            .values_mut()
            .for_each(|strip| strip.is_seen = false);
        self.part_with_those_gone(shapes.clone());

        let mut level = Level {
            who: None,
            by: Offset::NONE,
            base: (0.0, 0.0),
            start: 0,
            clip: None,
            outer: None,
            asked: None,
            holding: None,
            seen_through: None,
            still_to_go: None,
        };
        let mut around = Vec::new();

        for shape in shapes {
            match shape {
                Shape::Moving(Moving::Enter(coming)) => {
                    let kind = discriminant(&coming.who);

                    if is_a_page(coming.who) {
                        self.turn_the_strip(coming, level.who, now);
                    }

                    self.let_leave(
                        |leaving| leaving.parent == level.who && discriminant(&leaving.who) == kind,
                        Some(&level),
                        now,
                    );

                    let inner = self.entered(coming, &level, now);

                    level.still_to_go = self.still_to_go_of(coming);
                    around.push(mem::replace(&mut level, inner));
                }

                Shape::Moving(Moving::Entered) => {
                    if level.who.is_some() {
                        self.let_leave(|leaving| leaving.parent == level.who, Some(&level), now);
                    }

                    let clips = match level.seen_through {
                        Some(through) => self.see_the_page_through(level.start, through),
                        None => Vec::new(),
                    };

                    if let Some(group) = level.who.and_then(|who| self.groups.get_mut(&who)) {
                        group.drawn = level.start..self.placed.len();
                        group.clips = clips;
                    }

                    if let Some(outer) = around.pop() {
                        if let Some(through) = level.seen_through {
                            self.clip = through;
                            self.placed.push(Shape::ClipTo(through));
                        } else if level.clip != outer.clip {
                            self.clip = level.outer;
                            self.placed.push(Shape::ClipTo(level.outer));
                        }

                        level = outer;
                    }
                }

                Shape::Moving(Moving::ClipTo(who)) => {
                    let holding = self.gliding.get(who).map(|gliding| Holding {
                        shown: gliding.shown,
                        ends_as_high_as: gliding.ends_as_high_as,
                    });

                    level.holding = holding.or(level.holding);
                    level.clip = narrowed(level.clip, holding.map(|holding| holding.shown));
                    self.clip_to(self.clip, level.clip);
                }

                Shape::Moving(Moving::CutWhileItGrows(who)) => {
                    let grows = self
                        .gliding
                        .get(who)
                        .and_then(|gliding| gliding.grows_within);

                    level.clip = narrowed(level.clip, grows);
                    self.clip_to(self.clip, level.clip);
                }

                Shape::Moving(moving) => self.moved(moving, &level, began, &moment),

                Shape::ClipTo(rect) => {
                    self.asked = *rect;
                    self.clip_to(rect.map(|rect| level.carried(rect)), level.clip);
                }

                shape => self.placed.push(level.by.applied(shape)),
            }
        }

        self.let_leave(|_| true, None, now);
        self.gliding.retain(|_, gliding| gliding.is_seen);
        self.glowing.retain(|_, glowing| glowing.is_seen);
        self.strips.retain(|_, strip| strip.is_seen);
        self.last = (self.wakes_at == Some(now)).then_some(now);
        self.wakes_at
    }

    fn part_with_those_gone<'a>(&mut self, shapes: impl Iterator<Item = &'a Shape>) {
        self.here.clear();
        self.here.extend(shapes.filter_map(|shape| match shape {
            Shape::Moving(Moving::Enter(coming)) => Some(coming.who),
            _ => None,
        }));

        if self.snaps {
            self.leaving.clear();
            self.groups.retain(|who, _| self.here.contains(who));
            return;
        }

        let Self {
            groups,
            here,
            leaving,
            before,
            tiling,
            strips,
            ..
        } = self;

        let gone: Vec<(Entrance, Group)> =
            groups.extract_if(|who, _| !here.contains(who)).collect();

        let gone_as = |who: Entrance| {
            gone.iter()
                .find(|(gone, _)| *gone == who)
                .map(|(who, group)| (*who, group))
        };

        leaving.retain(|leaving| {
            let mut holds = leaving.parent.and_then(gone_as);

            while let Some((who, group)) = holds {
                if group.takes_the_place_of_another || is_a_page(who) {
                    return false;
                }

                holds = group.parent.and_then(gone_as);
            }

            true
        });

        for (who, group) in &gone {
            let goes_with_another = group
                .parent
                .is_some_and(|parent| gone.iter().any(|(who, _)| *who == parent));

            if !group.fades
                || group.takes_the_place_of_another
                || goes_with_another
                || group.presence.at <= NEARLY_THERE
            {
                continue;
            }

            if let Some(pane) = pane_of(*who)
                && !tiling.tile_of(pane).is_some_and(|tile| tile.folds)
            {
                continue;
            }

            let strip = strips.get(&group.parent).filter(|_| is_a_page(*who));
            let mut shapes = before.get(group.drawn.clone()).unwrap_or_default().to_vec();

            for (place, clip) in &group.clips {
                if let Some(Shape::ClipTo(drawn)) = shapes.get_mut(*place) {
                    *drawn = *clip;
                }
            }

            leaving.push(Leaving {
                who: *who,
                parent: group.parent,
                is_laid: false,
                shapes,
                presence: group.presence,
                drawn_at: group.presence.at,
                from: group.from,
                clip: group.clip,
                width: group.width,
                left: group.left,
                hung_at: group.hung_at,
                moved: strip.map_or(group.moved, |strip| strip.away_from(strip.lies)),
                lies: strip.map(|strip| strip.lies),
            });
        }
    }

    fn turn_the_strip(&mut self, coming: &Coming, holds: Option<Entrance>, now: Instant) {
        let strip = self
            .strips
            .entry(holds)
            .or_insert_with(|| Strip::showing(coming.who));
        let is_of_this_strip =
            |leaving: &Leaving| leaving.parent == holds && leaving.lies.is_some();

        strip.is_seen = true;

        if self.stays_put {
            *strip = Strip::showing(coming.who);
        } else if strip.shown != coming.who {
            let (across, down) = coming.from;
            let is_still_seen_at = self
                .leaving
                .iter()
                .find(|leaving| leaving.who == coming.who && is_of_this_strip(leaving))
                .and_then(|leaving| leaving.lies);

            let lies = is_still_seen_at.unwrap_or((strip.lies.0 + across, strip.lies.1 + down));

            strip.turns_to(
                coming.who,
                lies,
                coming.takes_the_place_of_another.then_some(coming.from),
            );
        }

        let is_moving = strip.goes(self.step);
        let (strip, lies) = (*strip, strip.lies);

        self.leaving.retain(|leaving| {
            !is_of_this_strip(leaving)
                || leaving.who == coming.who
                || is_moving && leaving.lies != Some(lies) && is_in_sight(leaving, &strip)
        });

        if is_moving {
            self.goes_on(now);
        }
    }

    fn see_the_page_through(
        &mut self,
        start: usize,
        through: Option<Rect>,
    ) -> Vec<(usize, Option<Rect>)> {
        let mut clips = Vec::new();

        for (place, shape) in self.placed[start..].iter_mut().enumerate() {
            if let Shape::ClipTo(clip) = shape {
                clips.push((place, *clip));
                *clip = narrowed(*clip, through);
            }
        }

        clips
    }

    fn let_leave(
        &mut self,
        goes_now: impl Fn(&Leaving) -> bool,
        level: Option<&Level>,
        now: Instant,
    ) {
        if self.leaving.is_empty() {
            return;
        }

        let clip = self.clip;
        let step = self.step;
        let mut left = mem::take(&mut self.leaving);

        left.retain_mut(|leaving| {
            if leaving.is_laid || !goes_now(leaving) {
                return true;
            }

            if self.here.contains(&leaving.who) {
                return true;
            }

            leaving.is_laid = true;

            let mut clip = leaving.clip;
            let mut by = Offset::NONE;

            if let Some(pane) = pane_of(leaving.who) {
                let Some(tile) = self.tiling.tile_of(pane) else {
                    return false;
                };

                clip = narrowed(clip, Some(tile.shown));
                by.x = tile.moved.0 - leaving.moved.0;
                by.y = tile.moved.1 - leaving.moved.1;
            } else if let Some(lies) = leaving.lies {
                let Some(strip) = self
                    .strips
                    .get(&leaving.parent)
                    .filter(|strip| strip.is_seen)
                else {
                    return false;
                };
                let (away, holds) = (
                    strip.away_from(lies),
                    level.map_or((0.0, 0.0), Level::lies_at),
                );
                let carried = (holds.0 - leaving.hung_at.0, holds.1 - leaving.hung_at.1);
                let holding = level.and_then(|level| level.holding);
                let place = self
                    .clip
                    .map(|clip| holding.map_or(clip, |holds| holds.lets_reach_its_end(clip)));

                by.x = away.0 - leaving.moved.0 + carried.0;
                by.y = away.1 - leaving.moved.1 + carried.1;
                clip = narrowed(
                    clip.map(|clip| clip.moved(away.0 + carried.0, away.1 + carried.1)),
                    place,
                );
                clip = narrowed(clip, level.and_then(|level| level.clip));
            } else {
                let quickness = match (leaving.width, leaving.parent) {
                    (Some(_), _) => COMES,
                    (None, Some(_)) => MAKES_ROOM,
                    (None, None) => GOES,
                };
                let is_fading = leaving.presence.go(0.0, step, quickness, NEARLY_THERE);
                let is_folding = leaving
                    .width
                    .as_mut()
                    .filter(|_| !self.only_fades)
                    .is_some_and(|width| width.go(0.0, step, COMES, NEAR));

                if !is_fading && !is_folding {
                    return false;
                }

                let presence = leaving.presence.at.min(leaving.drawn_at);
                let moved = leaving.drawn_at - presence;

                let carried = level.map_or((0.0, 0.0), |level| {
                    let (x, y) = level.lies_at();

                    (x - leaving.hung_at.0, y - leaving.hung_at.1)
                });

                by = Offset {
                    x: (leaving.from.0 * moved + carried.0).round(),
                    y: (leaving.from.1 * moved + carried.1).round(),
                    opacity: inked(presence) / inked(leaving.drawn_at),
                };

                clip = narrowed(clip, level.and_then(|level| level.clip));

                if let Some(width) = leaving.width {
                    clip = narrowed(clip, Some(column(leaving.left, width.at)));
                }
            }

            self.placed.push(Shape::ClipTo(clip));

            for shape in &leaving.shapes {
                self.placed.push(match by.applied(shape) {
                    Shape::ClipTo(rect) => Shape::ClipTo(narrowed(rect, clip)),
                    shape => shape,
                });
            }

            self.goes_on(now);
            true
        });

        self.placed.push(Shape::ClipTo(clip));
        self.leaving = left;
    }

    fn clip_to(&mut self, rect: Option<Rect>, within: Option<Rect>) {
        self.clip = narrowed(rect, within);
        self.placed.push(Shape::ClipTo(self.clip));
    }

    fn goes_on(&mut self, now: Instant) {
        self.wake_at(now);
    }

    fn wake_at(&mut self, at: Instant) {
        self.wakes_at = Some(self.wakes_at.map_or(at, |sooner| sooner.min(at)));
    }

    fn entered(&mut self, coming: &Coming, level: &Level, now: Instant) -> Level {
        let Coming {
            who,
            from,
            at,
            is_at_in_the_window,
            width,
            waits,
            reach,
            fades,
            is_held,
            is_there,
            is_there_with_what_holds_it,
            hangs_from_its_end,
            takes_the_place_of_another,
        } = *coming;
        let is_a_page = is_a_page(who);

        let at = if is_at_in_the_window {
            (at.0 - level.base.0, at.1 - level.base.1)
        } else {
            at
        };

        let from = if self.only_fades || is_a_page {
            (0.0, 0.0)
        } else {
            from
        };

        let is_there = is_there
            || is_a_page
            || is_there_with_what_holds_it
                && level
                    .who
                    .is_none_or(|holds| self.groups.get(&holds).is_some_and(|holds| holds.is_new));
        let come_back = self
            .leaving
            .iter()
            .position(|leaving| leaving.who == who)
            .map(|place| {
                let leaving = self.leaving.swap_remove(place);

                (leaving.presence, leaving.width)
            });
        let seen_at_first = match (is_there, takes_the_place_of_another) {
            (true, _) => 1.0,
            (false, true) => READABLE,
            (false, false) => 0.0,
        };
        let is_new = !self.groups.contains_key(&who);
        let goes_along = level
            .still_to_go
            .filter(|_| is_new && coming.is_one_of_a_list());
        let (x, y) = goes_along.map_or_else(
            || (Spring::resting(at.0), Spring::resting(at.1)),
            |(x, y)| (x.moved(at.0), y.moved(at.1)),
        );

        let group = self.groups.entry(who).or_insert_with(|| Group {
            x,
            y,
            presence: come_back
                .map_or_else(|| Spring::resting(seen_at_first), |(presence, _)| presence),
            width: width.map(|_| {
                come_back
                    .and_then(|(_, width)| width)
                    .unwrap_or(Spring::resting(0.0))
            }),
            left: 0.0,
            waits,
            moved: (0.0, 0.0),
            from,
            fades,
            takes_the_place_of_another,
            parent: None,
            is_new,
            clip: None,
            hung_at: (0.0, 0.0),
            drawn: 0..0,
            clips: Vec::new(),
        });

        group.is_new = is_new;
        group.from = from;
        group.fades = fades;
        group.takes_the_place_of_another = takes_the_place_of_another;
        group.parent = level.who;
        group.clip = self.clip;
        group.hung_at = level.lies_at();

        let step = self.step;
        let mut is_moving = false;

        if self.stays_put || is_held {
            group.x = Spring::resting(at.0);
            group.y = Spring::resting(at.1);
        } else if goes_along.is_none() {
            for (spring, to) in [(&mut group.x, at.0), (&mut group.y, at.1)] {
                spring.is_no_farther_than(reach, to);
                is_moving |= spring.go(to, step, COMES, NEAR);
            }
        }

        if self.snaps {
            group.presence = Spring::resting(1.0);
        } else {
            group.waits -= step;

            if group.waits > 0.0 {
                is_moving = true;
            } else {
                is_moving |= group.presence.go(1.0, step, COMES, NEARLY_THERE);
            }
        }

        if let Some((spring, width)) = group.width.as_mut().zip(width) {
            if self.stays_put || is_held {
                *spring = Spring::resting(width);
            } else {
                is_moving |= spring.go(width, step, COMES, NEAR);
            }
        }

        let presence = group.presence.at.clamp(0.0, 1.0);
        let mut opacity = inked(presence);

        let mut x = group.x.at - at.0 + from.0 * (1.0 - presence);
        let mut y = group.y.at - at.1 + from.1 * (1.0 - presence);
        let mut within = None;

        if let Some(width) = group.width {
            group.left = level.by.x + coming.at.0 + x.round();
            within = Some(column(group.left, width.at));

            if hangs_from_its_end && let Some(to) = coming.width {
                x += width.at - to;
            }
        }

        if let Some(pane) = pane_of(who)
            && let Some(tile) = self.tiling.tile_of(pane)
        {
            (x, y) = tile.moved;
            opacity *= 1.0 - tile.veil;
            within = Some(tile.shown);
            group.moved = tile.moved;
        }

        let outer = self.clip;
        let turned = self
            .strips
            .get(&level.who)
            .filter(|_| is_a_page)
            .map(|strip| strip.away_from(strip.lies))
            .filter(|turned| *turned != (0.0, 0.0));

        if is_moving {
            self.goes_on(now);
        }

        if within.is_some() {
            self.clip_to(outer, within);
        }

        if let Some((across, down)) = turned {
            let page = self.clip.map(|clip| clip.moved(across, down));
            let start = self.placed.len();

            self.clip_to(page, None);

            return Level {
                who: Some(who),
                by: Offset {
                    x: level.by.x + x.round() + across,
                    y: level.by.y + y.round() + down,
                    opacity: level.by.opacity,
                },
                base: (level.base.0 + at.0, level.base.1 + at.1),
                start,
                clip: page,
                outer: page,
                asked: self.asked,
                holding: level.holding,
                seen_through: Some(narrowed(outer, level.clip)),
                still_to_go: None,
            };
        }

        Level {
            who: Some(who),
            by: Offset {
                x: level.by.x + x.round(),
                y: level.by.y + y.round(),
                opacity: level.by.opacity * opacity,
            },
            base: (level.base.0 + at.0, level.base.1 + at.1),
            start: self.placed.len(),
            clip: narrowed(level.clip, within),
            outer,
            asked: self.asked,
            holding: level.holding,
            seen_through: None,
            still_to_go: None,
        }
    }

    fn still_to_go_of(&self, coming: &Coming) -> Option<(Spring, Spring)> {
        let group = self
            .groups
            .get(&coming.who)
            .filter(|_| coming.is_one_of_a_list())?;

        Some((group.x.moved(-coming.at.0), group.y.moved(-coming.at.1)))
    }

    fn moved(&mut self, moving: &Moving, level: &Level, began: Instant, moment: &Moment) {
        let now = moment.now;
        let is_still = moment.is_still;
        let by = level.by;

        match moving {
            Moving::Gliding {
                who,
                along,
                rect,
                tint,
                radius,
                is_held,
            } => {
                let shown = self.glided(*who, *along, *rect, *is_held, level, now);
                let tint = match who {
                    Glider::Of(who) => self.glowed(*who, *tint, tint.opacity > 0.0, now),
                    _ => Some(*tint),
                };

                if let Some(tint) = tint {
                    self.placed.push(Shape::Fill {
                        rect: shown,
                        tint: by.tint(tint),
                        radius: *radius,
                    });
                }
            }

            Moving::Growing {
                who,
                rect,
                tint,
                line,
                radius,
                thin,
            } => {
                let shown = Rect {
                    height: self.grown(*who, rect.height, now),
                    ..rect.moved(by.x, by.y)
                };

                if let Some(gliding) = self.gliding.get_mut(who) {
                    gliding.grows_within =
                        ((shown.height - rect.height).abs() >= 1.0).then_some(shown);
                }

                self.placed.push(Shape::Fill {
                    rect: shown,
                    tint: by.tint(*tint),
                    radius: *radius,
                });
                self.placed.push(Shape::Border {
                    rect: shown,
                    tint: by.tint(*line),
                    radius: *radius,
                    width: *thin,
                });
            }

            Moving::Joined {
                who,
                joint: Joint::Feet,
                rect,
                tint,
                behind,
                radius,
                is_held,
            } => {
                let shown = self.stretched(*who, *rect, *is_held, level, now);

                self.lay_the_feet(
                    shown,
                    by.tint(*tint),
                    by.tint(Tint::solid(*behind)),
                    *radius,
                );
            }

            Moving::Joined {
                who,
                joint: Joint::Body,
                rect,
                tint,
                radius,
                ..
            } => {
                let shown = self
                    .gliding
                    .get(who)
                    .map_or(*rect, |gliding| rounded(gliding.shown));

                self.placed.push(Shape::Fill {
                    rect: Rect {
                        height: shown.height + *radius,
                        ..shown
                    },
                    tint: by.tint(*tint),
                    radius: *radius,
                });
            }

            Moving::OpenTab {
                who,
                rect,
                ground,
                behind,
                line,
                corner,
                foot,
                thin,
                corner_of_the_page,
                is_held,
            } => {
                let shown = self.stretched(*who, *rect, *is_held, level, now);

                self.lay_the_open_tab(&OpenTab {
                    rect: shown,
                    ground: by.tint(*ground),
                    behind: by.tint(*behind),
                    line: by.tint(*line),
                    corner: *corner,
                    foot: *foot,
                    thin: *thin,
                    corner_of_the_page: by.rect(*corner_of_the_page),
                });
            }

            Moving::Swelling {
                who,
                rests,
                swells,
                tint,
                lit,
                radius,
                is_on,
            } => {
                let share = self.swollen(*who, *is_on, now);
                let between = |rests: f32, swells: f32| rests + (swells - rests) * share;
                let rect = Rect::new(
                    between(rests.x, swells.x),
                    between(rests.y, swells.y),
                    between(rests.width, swells.width),
                    between(rests.height, swells.height),
                )
                .moved(by.x, by.y);

                for (tint, strength) in [(tint, 1.0), (lit, share)] {
                    if strength > 0.0 {
                        self.placed.push(Shape::Fill {
                            rect,
                            tint: by.tint(tint.faded(strength)),
                            radius: *radius,
                        });
                    }
                }
            }

            Moving::Ring {
                who,
                rect,
                tint,
                radius,
                width,
            } => {
                let shown = self.glided(*who, Along::Both, *rect, false, level, now);

                self.placed.push(Shape::Border {
                    rect: shown,
                    tint: by.tint(*tint),
                    radius: *radius,
                    width: *width,
                });
            }

            Moving::Glow {
                who,
                rect,
                tint,
                radius,
                is_on,
            } => {
                if let Some(tint) = self.glowed(*who, *tint, *is_on, now) {
                    self.placed.push(Shape::Fill {
                        rect: by.rect(*rect),
                        tint: by.tint(tint),
                        radius: *radius,
                    });
                }
            }

            Moving::Unfolding {
                who,
                rect,
                tint,
                radius,
                is_on,
            } => {
                let shown = match who {
                    Some(who) => self.glowed(*who, *tint, *is_on, now),
                    None => Some(*tint),
                };
                let unfolded = level.who.and_then(|who| {
                    let group = self.groups.get(&who)?;

                    Some((group.left, group.width?.at.round()))
                });
                let (x, width) = unfolded.unwrap_or((rect.x + by.x, rect.width));

                if let Some(tint) = shown {
                    self.placed.push(Shape::Fill {
                        rect: Rect {
                            x,
                            width,
                            ..by.rect(*rect)
                        },
                        tint: by.tint(tint),
                        radius: *radius,
                    });
                }
            }

            Moving::Card {
                who,
                along,
                rect,
                tint,
                edge,
                radius,
                width,
                reach,
            } => {
                let rect = self.glided(*who, *along, *rect, false, level, now);
                let shade = Tint::solid(Rgb::new(0, 0, 0)).faded(0.26);
                let edge = Tint::solid(*edge).finished(match tint.finish {
                    Finish::Flat => Finish::Flat,
                    _ => Finish::Line,
                });

                self.placed.extend([
                    Shape::Shadow {
                        rect,
                        reach: *reach,
                        tint: by.tint(shade),
                    },
                    Shape::Fill {
                        rect,
                        tint: by.tint(*tint),
                        radius: *radius,
                    },
                    Shape::Border {
                        rect,
                        tint: by.tint(edge),
                        radius: *radius,
                        width: *width,
                    },
                ]);
            }

            Moving::Drain {
                rect,
                tint,
                from,
                until,
            } => self.drain(by.rect(*rect), by.tint(*tint), (*from, *until), moment),

            Moving::Orbit { rect, tint } => {
                let step = self.step_of(began, now, A_STEP_AROUND, is_still);

                for (place, square) in (0..).zip(squares(by.rect(*rect))) {
                    let is_lit = is_still || place == step % 4;
                    let opacity = if is_lit { 1.0 } else { RESTING_SQUARE };

                    self.placed.push(Shape::Fill {
                        rect: square,
                        tint: by.tint(*tint).faded(opacity),
                        radius: (square.width / 5.0).round(),
                    });
                }
            }

            Moving::Hop {
                stops,
                tint,
                motion,
                speed,
            } => {
                let step = self.step_of(began, now, A_HOP, is_still);

                if let Some(to) = stops.get(step % stops.len().max(1)) {
                    let rect = by.rect(self.hopped(*to, *motion, *speed, now));

                    self.placed.push(Shape::Fill {
                        rect,
                        tint: by.tint(*tint),
                        radius: 0.0,
                    });
                }
            }

            Moving::ShownOn(who) => {
                let shown = who
                    .and_then(|who| self.gliding.get(&who))
                    .map(|gliding| gliding.shown);

                self.placed.push(Shape::ClipTo(narrowed(shown, self.clip)));
            }

            Moving::Enter(_) | Moving::Entered | Moving::ClipTo(_) | Moving::CutWhileItGrows(_) => {
            }
        }
    }

    fn lay_the_feet(&mut self, rect: Rect, tint: Tint, behind: Tint, radius: f32) {
        let foot = Rect {
            y: rect.bottom() - radius,
            width: radius,
            height: radius,
            ..rect
        };
        let rounded = Rect {
            y: rect.bottom() - 2.0 * radius,
            width: 2.0 * radius,
            height: 2.0 * radius,
            ..rect
        };
        let feet = [
            (rect.x - radius, rect.x - 2.0 * radius),
            (rect.right(), rect.right()),
        ];

        for (foot_at, rounded_at) in feet {
            self.placed.push(Shape::Fill {
                rect: Rect { x: foot_at, ..foot },
                tint,
                radius: 0.0,
            });
            self.placed.push(Shape::Fill {
                rect: Rect {
                    x: rounded_at,
                    ..rounded
                },
                tint: behind,
                radius,
            });
        }
    }

    fn lay_the_open_tab(&mut self, open: &OpenTab) {
        let OpenTab {
            rect,
            ground,
            line,
            corner,
            foot,
            thin,
            corner_of_the_page: page,
            ..
        } = *open;

        let is_near = |gap: f32| (-thin..foot).contains(&gap);
        let runs_on_at_the_left = is_near(rect.x - page.x);
        let runs_on_at_the_right = is_near(page.right() - rect.right());

        let left = if runs_on_at_the_left { page.x } else { rect.x };
        let right = if runs_on_at_the_right {
            page.right()
        } else {
            rect.right()
        };

        let rect = Rect {
            x: left,
            width: right - left,
            ..rect
        };

        let bottom = rect.bottom();
        let below_the_corners = rect.y + corner;
        let inner = Rect {
            x: rect.x + thin,
            width: rect.width - 2.0 * thin,
            ..rect
        };

        for (rect, tint, radius) in [
            (
                Rect {
                    height: 2.0 * corner,
                    ..rect
                },
                line,
                corner,
            ),
            (
                Rect {
                    y: below_the_corners,
                    height: bottom - foot - below_the_corners,
                    ..rect
                },
                line,
                0.0,
            ),
            (
                Rect {
                    y: rect.y + thin,
                    height: 2.0 * corner - thin,
                    ..inner
                },
                ground,
                (corner - thin).max(0.0),
            ),
            (
                Rect {
                    y: below_the_corners,
                    height: bottom + thin - below_the_corners,
                    ..inner
                },
                ground,
                0.0,
            ),
            (
                Rect {
                    y: bottom - foot,
                    height: foot + thin,
                    ..rect
                },
                ground,
                0.0,
            ),
        ] {
            self.placed.push(Shape::Fill { rect, tint, radius });
        }

        if runs_on_at_the_left {
            self.run_on_into_the_page(rect.x, open);
        } else {
            self.stand_on_a_foot(rect.x - foot, rect.x - foot, bottom, open);
        }

        if runs_on_at_the_right {
            self.run_on_into_the_page(rect.right() - thin, open);
        } else {
            self.stand_on_a_foot(rect.right() - thin, rect.right() + foot, bottom, open);
        }
    }

    fn run_on_into_the_page(&mut self, line_at: f32, open: &OpenTab) {
        let page = open.corner_of_the_page;

        self.placed.push(Shape::Fill {
            rect: page,
            tint: open.ground,
            radius: 0.0,
        });
        self.placed.push(Shape::Fill {
            rect: Rect {
                x: line_at,
                y: page.y - open.foot,
                width: open.thin,
                height: open.foot + page.height,
            },
            tint: open.line,
            radius: 0.0,
        });
    }

    fn stand_on_a_foot(&mut self, from: f32, middle: f32, bottom: f32, open: &OpenTab) {
        let OpenTab {
            ground,
            behind,
            line,
            foot,
            thin,
            ..
        } = *open;

        let quarter = Rect::new(from, bottom - foot, foot + thin, foot + thin);
        let round = |radius: f32| {
            Rect::new(
                middle - radius,
                bottom - foot - radius,
                2.0 * radius,
                2.0 * radius,
            )
        };

        self.placed
            .push(Shape::ClipTo(narrowed(Some(quarter), self.clip)));

        for (rect, tint, radius) in [
            (quarter, ground, 0.0),
            (round(foot + thin), line, foot + thin),
            (round(foot), behind, foot),
        ] {
            self.placed.push(Shape::Fill { rect, tint, radius });
        }

        self.placed.push(Shape::ClipTo(self.clip));
    }

    fn step_of(&mut self, began: Instant, now: Instant, each: Duration, is_still: bool) -> usize {
        if is_still {
            return 0;
        }

        let step = (now - began).as_millis() / each.as_millis();

        self.wake_at(began + each * (step as u32 + 1));
        step as usize
    }

    fn glided(
        &mut self,
        who: Glider,
        along: Along,
        to: Rect,
        is_held: bool,
        level: &Level,
        now: Instant,
    ) -> Rect {
        let own = to.moved(-level.base.0, -level.base.1);
        let step = self.step;
        let settles = self.stays_put || is_held;
        let gliding = self
            .gliding
            .entry(who)
            .or_insert_with(|| Gliding::resting(own));

        gliding.is_seen = true;
        gliding.ends_as_high_as = own.height;

        let is_moving = if settles {
            *gliding = Gliding::resting(own);
            false
        } else {
            let Gliding {
                x,
                y,
                width,
                height,
                ..
            } = gliding;

            if along == Along::Across {
                *y = Spring::resting(own.y);
                *height = Spring::resting(own.height);
            } else if along == Along::Down {
                *x = Spring::resting(own.x);
                *width = Spring::resting(own.width);
            }

            [
                x.go(own.x, step, COMES, NEAR),
                y.go(own.y, step, COMES, NEAR),
                width.go(own.width, step, COMES, NEAR),
                height.go(own.height, step, COMES, NEAR),
            ]
            .contains(&true)
        };

        let at = Rect::new(
            gliding.x.at,
            gliding.y.at,
            gliding.width.at,
            gliding.height.at,
        );
        let there = at.moved(level.base.0 + level.by.x, level.base.1 + level.by.y);
        let shown = if is_moving { rounded(there) } else { there };

        gliding.shown = shown;

        if is_moving {
            self.goes_on(now);
        }

        shown
    }

    fn grown(&mut self, who: Glider, height: f32, now: Instant) -> f32 {
        let step = self.step;
        let gliding = self.gliding.entry(who).or_insert_with(|| {
            Gliding::resting(Rect {
                height,
                ..Rect::default()
            })
        });

        gliding.is_seen = true;

        if self.stays_put {
            gliding.height = Spring::resting(height);
        }

        let is_moving = gliding.height.go(height, step, COMES, NEAR);
        let shown = gliding.height.at.round();

        if is_moving {
            self.goes_on(now);
        }

        shown
    }

    fn swollen(&mut self, who: Glider, is_on: bool, now: Instant) -> f32 {
        let step = self.step;
        let to = if is_on { 1.0 } else { 0.0 };
        let gliding = self.gliding.entry(who).or_insert_with(|| {
            Gliding::resting(Rect {
                width: to,
                ..Rect::default()
            })
        });

        gliding.is_seen = true;

        if self.stays_put {
            gliding.width = Spring::resting(to);
        }

        let is_moving = gliding.width.go(to, step, COMES, NEARLY_THERE);
        let share = gliding.width.at.clamp(0.0, 1.0);

        if is_moving {
            self.goes_on(now);
        }

        share
    }

    fn stretched(
        &mut self,
        who: Glider,
        to: Rect,
        is_held: bool,
        level: &Level,
        now: Instant,
    ) -> Rect {
        let to = to.moved(-level.base.0, -level.base.1);
        let there = (level.base.0 + level.by.x, level.base.1 + level.by.y);
        let step = self.step;
        let edges = |at: Rect| Gliding {
            width: Spring::resting(at.right()),
            ..Gliding::resting(at)
        };

        let gliding = self.gliding.entry(who).or_insert_with(|| edges(to));

        gliding.is_seen = true;

        if self.stays_put || is_held {
            *gliding = edges(to);
            gliding.shown = to.moved(there.0, there.1);
            return gliding.shown;
        }

        let goes_right = to.x + to.right() > gliding.x.at + gliding.width.at;
        let (left, right) = if goes_right {
            (FOLLOWS, LEADS)
        } else {
            (LEADS, FOLLOWS)
        };

        let is_moving = [
            gliding.x.go(to.x, step, COMES * left, NEAR),
            gliding.width.go(to.right(), step, COMES * right, NEAR),
        ]
        .contains(&true);

        gliding.shown = Rect {
            x: gliding.x.at,
            width: (gliding.width.at - gliding.x.at).max(0.0),
            ..to
        }
        .moved(there.0, there.1);

        let shown = gliding.shown;

        if is_moving {
            self.goes_on(now);
            rounded(shown)
        } else {
            shown
        }
    }

    fn drain(
        &mut self,
        rect: Rect,
        tint: Tint,
        (from, until): (Instant, Instant),
        moment: &Moment,
    ) {
        if moment.is_still || moment.now >= until {
            return;
        }

        let whole = until.saturating_duration_since(from);
        let left = until - moment.now;

        let width = (rect.width * left.as_secs_f32() / whole.as_secs_f32()).floor();

        self.placed.push(Shape::Fill {
            rect: Rect { width, ..rect },
            tint,
            radius: rect.height / 2.0,
        });
        self.wake_at(moment.now + whole.div_f32(rect.width.max(1.0)).max(DRAINS_NO_OFTENER));
    }

    fn glowed(&mut self, who: u64, tint: Tint, is_on: bool, now: Instant) -> Option<Tint> {
        if !is_on && !self.glowing.contains_key(&who) {
            return None;
        }

        let step = self.step;
        let glowing = self.glowing.entry(who).or_insert(Glowing {
            strength: Spring::resting(1.0),
            tint,
            is_seen: true,
        });

        if is_on {
            glowing.tint = tint;
        }

        let is_moving = if self.snaps || is_on {
            glowing.strength = Spring::resting(f32::from(u8::from(is_on)));
            false
        } else {
            glowing.strength.go(0.0, step, GOES_DARK, NEARLY_THERE)
        };
        let strength = glowing.strength.at.clamp(0.0, 1.0);
        let shown = glowing.tint.faded(strength);

        glowing.is_seen = is_on || is_moving;

        if is_moving {
            self.goes_on(now);
        }

        (strength > 0.0).then_some(shown)
    }

    fn hopped(&mut self, to: Rect, motion: Hop, speed: f32, now: Instant) -> Rect {
        let step = self.step;
        let hopping = self.hopping.get_or_insert(Spring::resting(to.x));

        if self.stays_put || motion == Hop::AtOnce {
            *hopping = Spring::resting(to.x);
            return to;
        }

        let is_moving = hopping.go(to.x, step, COMES * speed, NEAR);
        let left = hopping.at;

        if is_moving {
            self.goes_on(now);
        }

        match motion {
            Hop::Trail => Rect {
                x: left.min(to.x).round(),
                width: (to.width + (left - to.x).abs()).round(),
                ..to
            },
            _ => Rect {
                x: left.round(),
                ..to
            },
        }
    }
}

fn rounded(rect: Rect) -> Rect {
    let x = rect.x.round();
    let y = rect.y.round();

    Rect::new(
        x,
        y,
        (rect.right().round() - x).max(0.0),
        (rect.bottom().round() - y).max(0.0),
    )
}

const fn inked(presence: f32) -> f32 {
    presence * (2.0 - presence)
}

const fn is_a_page(who: Entrance) -> bool {
    matches!(who, Entrance::Page(_))
}

fn is_in_sight(leaving: &Leaving, strip: &Strip) -> bool {
    let (Some(lies), Some(clip)) = (leaving.lies, leaving.clip) else {
        return true;
    };
    let (across, down) = strip.away_from(lies);

    across.abs() < clip.width && down.abs() < clip.height
}

fn pane_of(who: Entrance) -> Option<PaneId> {
    match who {
        Entrance::Pane(pane) | Entrance::PaneEdge(pane) => Some(pane),
        _ => None,
    }
}

fn column(left: f32, width: f32) -> Rect {
    Rect::new(left, -DEEP, width.round().max(0.0), 2.0 * DEEP)
}

fn narrowed(rect: Option<Rect>, outer: Option<Rect>) -> Option<Rect> {
    match (rect, outer) {
        (Some(rect), Some(outer)) => Some(rect.shared_with(&outer)),
        (rect, outer) => rect.or(outer),
    }
}

fn squares(within: Rect) -> [Rect; 4] {
    let side = (within.width * 5.0 / 14.0).round();
    let far = within.width - side - (within.width / 14.0).round();
    let near = (within.width / 14.0).round();
    let square = |x: f32, y: f32| Rect::new(within.x + x, within.y + y, side, side);

    [
        square(near, near),
        square(far, near),
        square(far, far),
        square(near, far),
    ]
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use vde_core::Rgb;

    use super::{GrowsFrom, Moment, Mover, READABLE, Seen, Stand, Tiles};
    use crate::{Along, Coming, Entrance, Glider, Moving, Rect, Shape, Tint};

    const FRAME: Duration = Duration::from_millis(16);
    const TINT: Tint = Tint::solid(Rgb::new(200, 0, 90));
    const STAND: Stand = Stand {
        size: (800, 600),
        scale: 1.0,
    };

    struct Watched {
        mover: Mover,
        began: Instant,
        is_still: bool,
        stand: Stand,
    }

    impl Watched {
        fn new() -> Self {
            let mut watched = Self {
                mover: Mover::default(),
                began: Instant::now(),
                is_still: false,
                stand: STAND,
            };

            watched.at(0, &[]);
            watched
        }

        fn at(&mut self, frame: u32, shapes: &[Shape]) -> (Vec<(Rect, f32)>, bool) {
            let moment = Moment {
                now: self.began + frame * FRAME,
                is_still: self.is_still,
                stand: self.stand,
            };
            let tiles = Tiles {
                seen: Seen::Settings,
                panes: Vec::new(),
                filler: None,
                pulled: None,
                has_cards: false,
                is_held: false,
            };

            self.mover.begin(&tiles, moment);

            let wakes = self.mover.place(shapes.iter(), moment);
            let fills = self
                .mover
                .placed()
                .iter()
                .filter_map(|shape| match shape {
                    Shape::Fill { rect, tint, .. } | Shape::Light { rect, tint, .. } => {
                        Some((*rect, tint.opacity))
                    }

                    _ => None,
                })
                .collect();

            (fills, wakes.is_some())
        }
    }

    fn lens(x: f32) -> Shape {
        Shape::Moving(Moving::Gliding {
            who: Glider::Lens,
            along: Along::Across,
            rect: Rect::new(x, 5.0, 100.0, 26.0),
            tint: TINT,
            radius: 7.0,
            is_held: false,
        })
    }

    fn fill(x: f32, y: f32) -> Shape {
        Shape::Fill {
            rect: Rect::new(x, y, 10.0, 10.0),
            tint: TINT,
            radius: 0.0,
        }
    }

    fn glow(is_on: bool) -> [Shape; 1] {
        [Shape::Moving(Moving::Glow {
            who: 7,
            rect: Rect::new(0.0, 0.0, 10.0, 10.0),
            tint: TINT,
            radius: 0.0,
            is_on,
        })]
    }

    fn within(coming: Coming, shapes: Vec<Shape>) -> Vec<Shape> {
        let mut all = vec![Shape::Moving(Moving::Enter(coming))];

        all.extend(shapes);
        all.push(Shape::Moving(Moving::Entered));
        all
    }

    #[test]
    fn what_takes_the_place_of_another_is_readable_at_once_and_the_other_is_gone() {
        let page = |who| {
            within(
                Coming {
                    takes_the_place_of_another: true,
                    ..Coming::from(Entrance::Of(who), (0.0, 10.0))
                },
                within(
                    Coming {
                        is_there_with_what_holds_it: true,
                        ..Coming::from(Entrance::Of(who + 10), (0.0, 0.0))
                    },
                    vec![fill(who as f32, 0.0)],
                ),
            )
        };
        let mut watched = Watched::new();

        for frame in 1..40 {
            watched.at(frame, &page(1));
        }

        let (first, moves) = watched.at(40, &page(2));
        let seen: Vec<f32> = first.iter().map(|(rect, _)| rect.x).collect();

        assert_eq!(seen, [2.0]);
        assert!(moves);

        let (rect, opacity) = first[0];

        assert!(opacity >= READABLE, "{opacity}");
        assert!(rect.y > 0.0);
    }

    #[test]
    fn one_page_pushes_the_other_out_to_the_side_it_lies_on_and_back_again() {
        const WIDE: f32 = 300.0;

        let page = |who: u64, side: f32| {
            within(
                Coming::from(Entrance::Page(who), (side * WIDE, 0.0)),
                vec![fill(0.0, who as f32)],
            )
        };
        let (home, deeper) = (page(1, -1.0), page(2, 1.0));
        let mut watched = Watched::new();

        for frame in 1..40 {
            watched.at(frame, &home);
        }

        let lies = |shown: &[(Rect, f32)], who: f32| {
            shown
                .iter()
                .find(|(rect, _)| rect.y == who)
                .map(|(rect, _)| rect.x)
        };

        for (first, shown, (old, new), side) in [
            (40, &deeper, (1.0, 2.0), 1.0),
            (80, &home, (2.0, 1.0), -1.0),
        ] {
            let mut before = side * WIDE;

            for frame in first..first + 6 {
                let (seen, moves) = watched.at(frame, shown);
                let (goes, comes) = (lies(&seen, old).unwrap(), lies(&seen, new).unwrap());

                assert!(moves);
                assert!((comes - goes - side * WIDE).abs() <= 1.0, "{goes} {comes}");
                assert!(comes.abs() < before.abs(), "{comes} {before}");

                before = comes;
            }

            let (seen, moves) = (first + 6..first + 38)
                .map(|frame| watched.at(frame, shown))
                .last()
                .unwrap();

            assert_eq!((lies(&seen, new), seen.len(), moves), (Some(0.0), 1, false));
        }
    }

    const WIDE: f32 = 300.0;

    fn page_of_a_strip(who: u64, side: f32) -> Vec<Shape> {
        within(
            Coming::from(Entrance::Page(who), (side * WIDE, 0.0)),
            vec![fill(0.0, who as f32)],
        )
    }

    fn lies_of(shown: &[(Rect, f32)], who: u64) -> Option<f32> {
        shown
            .iter()
            .find(|(rect, _)| rect.y == who as f32)
            .map(|(rect, _)| rect.x)
    }

    fn resting_on(page: &[Shape]) -> Watched {
        let mut watched = Watched::new();

        for frame in 1..40 {
            watched.at(frame, page);
        }

        watched
    }

    #[test]
    fn pages_that_are_turned_quickly_lie_side_by_side_on_one_strip_that_goes_on_from_where_it_is() {
        let mut watched = resting_on(&page_of_a_strip(1, 1.0));
        let mut before = 0.0;
        let mut frame = 40;

        for (page, side) in [(2, 1.0), (3, 1.0), (4, 1.0)] {
            for place in 0..3 {
                let (seen, moves) = watched.at(frame, &page_of_a_strip(page, side));
                let lies: Vec<(u64, f32)> = (1..=4)
                    .filter_map(|who| Some((who, lies_of(&seen, who)?)))
                    .collect();
                let (last, at) = *lies.last().unwrap();
                let travelled = (page - 1) as f32 * WIDE - at;

                assert!(moves);
                assert_eq!(last, page);
                assert!(seen.iter().all(|(_, opacity)| *opacity == 1.0));
                assert!(travelled > before, "{page} {place}: {travelled} {before}");
                assert!(travelled - before < WIDE, "{page} {place}: {travelled}");

                for pair in lies.windows(2) {
                    let apart = (pair[1].0 - pair[0].0) as f32 * WIDE;

                    assert!((pair[1].1 - pair[0].1 - apart).abs() <= 1.0, "{lies:?}");
                }

                before = travelled;
                frame += 1;
            }
        }

        let seen = (frame..frame + 50)
            .map(|frame| watched.at(frame, &page_of_a_strip(4, 1.0)))
            .last()
            .unwrap();

        assert_eq!(seen.0.len(), 1);
        assert_eq!((lies_of(&seen.0, 4), seen.1), (Some(0.0), false));
    }

    #[test]
    fn a_page_turned_back_to_in_the_middle_comes_back_from_where_it_was_seen() {
        let mut watched = resting_on(&page_of_a_strip(1, 1.0));

        for frame in 40..43 {
            watched.at(frame, &page_of_a_strip(2, 1.0));
        }

        let gone_to = lies_of(&watched.at(43, &page_of_a_strip(2, 1.0)).0, 1).unwrap();
        let mut before = gone_to - WIDE / 8.0;

        for frame in 44..50 {
            let (seen, _) = watched.at(frame, &page_of_a_strip(1, -1.0));
            let (back, goes) = (lies_of(&seen, 1).unwrap(), lies_of(&seen, 2));

            assert!((before..=0.0).contains(&back), "{before} {back}");
            assert!(back - before < WIDE / 3.0, "{before} {back}");
            assert!(goes.is_none_or(|goes| (goes - back - WIDE).abs() <= 1.0));

            before = back;
        }

        assert!(before > gone_to / 2.0, "{before} {gone_to}");
    }

    #[test]
    fn a_page_that_comes_a_short_way_is_alone_and_whole_in_the_first_picture() {
        let page = |who: u64, side: f32| {
            within(
                Coming {
                    takes_the_place_of_another: true,
                    ..Coming::from(Entrance::Page(who), (0.0, side * 24.0))
                },
                vec![fill(who as f32, 0.0)],
            )
        };

        for side in [1.0, -1.0] {
            let mut watched = resting_on(&page(1, 1.0));
            let mut before = 24.0;

            for (frame, who) in [(40, 2), (41, 2), (42, 3), (43, 3), (44, 3)] {
                let (seen, moves) = watched.at(frame, &page(who, side));
                let [(rect, opacity)] = seen.as_slice() else {
                    panic!("{seen:?}");
                };

                assert_eq!((rect.x, *opacity), (who as f32, 1.0));
                assert!(moves);

                if frame != 42 {
                    assert!(rect.y * side <= before, "{rect:?} {before}");
                }

                assert!((0.0..=24.0).contains(&(rect.y * side)), "{rect:?}");

                before = rect.y * side;
            }
        }
    }

    #[test]
    fn a_strip_takes_as_long_and_ends_as_softly_at_every_refresh() {
        const PAGE: f32 = 1000.0;

        let page = |who: u64| {
            within(
                Coming::from(Entrance::Page(who), (PAGE, 0.0)),
                vec![fill(0.0, who as f32)],
            )
        };
        let travelled_after = |refresh: u32| {
            let mut watched = Watched::new();
            let each = Duration::from_secs(1) / refresh;

            let mut shown = |turn: u32, who: u64| {
                let moment = Moment {
                    now: watched.began + each * turn,
                    is_still: false,
                    stand: STAND,
                };

                watched.mover.begin(&Tiles::NONE, moment);
                watched.mover.place(page(who).iter(), moment);
                watched
                    .mover
                    .placed()
                    .iter()
                    .find_map(|shape| match shape {
                        Shape::Fill { rect, .. } if rect.y == who as f32 => Some(rect.x),
                        _ => None,
                    })
                    .unwrap()
            };

            for turn in 1..refresh {
                shown(turn, 1);
            }

            let all: Vec<f32> = (refresh..refresh + refresh / 2)
                .map(|turn| PAGE - shown(turn, 2))
                .collect();

            all
        };

        for refresh in [60, 165] {
            let all = travelled_after(refresh);
            let steps: Vec<f32> = all.windows(2).map(|pair| pair[1] - pair[0]).collect();
            let slowest_from = steps
                .iter()
                .enumerate()
                .max_by(|one, other| one.1.total_cmp(other.1))
                .unwrap()
                .0;

            assert!(all[0] > 0.0, "{all:?}");
            assert!(steps.iter().all(|step| *step >= 0.0), "{steps:?}");
            assert!(
                steps[slowest_from..]
                    .windows(2)
                    .all(|pair| pair[1] <= pair[0] + 1.0),
                "{steps:?}"
            );
            assert_eq!(*all.last().unwrap(), PAGE);
        }

        let (slow, quick) = (travelled_after(60), travelled_after(165));

        for tenth in 1..5 {
            let at = |all: &[f32], refresh: usize| all[refresh * tenth / 20];

            assert!(
                (at(&slow, 60) - at(&quick, 165)).abs() < PAGE / 8.0,
                "{tenth}: {slow:?} {quick:?}"
            );
        }
    }

    #[test]
    fn a_strip_goes_on_while_the_dialog_it_lies_in_gets_higher() {
        let mut watched = resting_on(&page_of_a_strip(1, 1.0));
        let mut before = WIDE;

        watched.mover.grows_from(Some(GrowsFrom::Above));

        for frame in 40..46 {
            watched.stand.size.1 += 20;

            let (seen, moves) = watched.at(frame, &page_of_a_strip(2, 1.0));
            let (goes, comes) = (lies_of(&seen, 1).unwrap(), lies_of(&seen, 2).unwrap());

            assert!(moves);
            assert!((comes - goes - WIDE).abs() <= 1.0, "{goes} {comes}");
            assert!((0.0..before).contains(&comes), "{comes} {before}");

            before = comes;
        }
    }

    #[test]
    fn a_page_that_leaves_goes_along_with_the_strip_it_lies_on() {
        let strip = |down: f32, who: u64| {
            within(
                Coming {
                    is_there: true,
                    fades: false,
                    is_held: true,
                    ..Coming::from(Entrance::Of(1), (0.0, 0.0)).at((0.0, down))
                },
                within(
                    Coming::from(Entrance::Page(who), (WIDE, 0.0)),
                    vec![fill(0.0, down)],
                ),
            )
        };
        let mut watched = resting_on(&strip(0.0, 1));

        let (seen, _) = watched.at(40, &strip(50.0, 2));
        let down: Vec<f32> = seen.iter().map(|(rect, _)| rect.y).collect();

        assert_eq!(down, [50.0, 50.0]);
    }

    #[test]
    fn who_wants_it_calm_has_the_other_page_at_once() {
        for is_still in [false, true] {
            let mut watched = resting_on(&page_of_a_strip(1, 1.0));

            watched.is_still = is_still;
            watched.mover.only_fades(!is_still);

            let (seen, _) = watched.at(40, &page_of_a_strip(2, 1.0));

            assert_eq!(seen, [(Rect::new(0.0, 2.0, 10.0, 10.0), 1.0)]);
        }
    }

    fn in_a_card(tall: f32, shapes: Vec<Shape>) -> Vec<Shape> {
        let rect = Rect::new(0.0, 0.0, WIDE, tall);
        let mut all = vec![
            Shape::Moving(Moving::Card {
                who: Glider::Lens,
                along: Along::Both,
                rect,
                tint: TINT,
                edge: TINT.colour,
                radius: 0.0,
                width: 1.0,
                reach: 0.0,
            }),
            Shape::Moving(Moving::ClipTo(Glider::Lens)),
            Shape::ClipTo(Some(rect)),
        ];

        all.extend(shapes);

        within(
            Coming {
                is_there: true,
                ..Coming::from(Entrance::Menu, (0.0, 0.0))
            },
            all,
        )
    }

    fn shown_of_the_card(watched: &Watched) -> Rect {
        watched.mover.gliding[&Glider::Lens].shown
    }

    fn clip_of(watched: &Watched, is_it: impl Fn(&Rect) -> bool) -> Option<Rect> {
        let mut clip = None;
        let mut found = None;

        for shape in watched.mover.placed() {
            match shape {
                Shape::ClipTo(rect) => clip = *rect,
                Shape::Fill { rect, .. } if is_it(rect) => found = clip,
                _ => {}
            }
        }

        found
    }

    #[test]
    fn a_page_that_is_pushed_out_is_seen_down_to_the_end_of_a_card_that_still_shrinks() {
        let page = |who: u64, side: f32| {
            within(
                Coming::from(Entrance::Page(who), (side * WIDE, 0.0)),
                vec![fill(0.0, 0.0)],
            )
        };
        let mut watched = Watched::new();

        for frame in 1..40 {
            watched.at(frame, &in_a_card(600.0, page(1, 1.0)));
        }

        for frame in 40..44 {
            watched.at(frame, &in_a_card(200.0, page(2, -1.0)));

            let shown = shown_of_the_card(&watched);
            let clip = clip_of(&watched, |rect| rect.x > 0.0).unwrap();

            assert!(shown.height > 200.0, "{shown:?}");
            assert_eq!(clip.bottom(), shown.bottom());
        }
    }

    #[test]
    fn what_leaves_a_card_that_shrinks_is_never_seen_outside_of_it() {
        const LOW: f32 = 560.0;

        let rows = within(
            Coming::from(Entrance::Of(1), (0.0, 0.0)),
            vec![fill(7.0, LOW)],
        );
        let mut watched = Watched::new();

        for frame in 1..40 {
            watched.at(frame, &in_a_card(600.0, rows.clone()));
        }

        for frame in 40..43 {
            watched.at(frame, &in_a_card(200.0, Vec::new()));

            let shown = shown_of_the_card(&watched);
            let clip = clip_of(&watched, |rect| rect.x == 7.0).unwrap();

            assert!(clip.bottom() <= shown.bottom(), "{clip:?} {shown:?}");
        }
    }

    #[test]
    fn what_leaves_goes_along_with_what_it_lies_in() {
        let list = |y: f32, rows: Vec<Shape>| {
            within(
                Coming {
                    is_there: true,
                    ..Coming::from(Entrance::List, (0.0, 0.0)).at((0.0, y))
                },
                rows,
            )
        };
        let row = |who, y: f32| {
            within(
                Coming {
                    is_there: true,
                    ..Coming::from(Entrance::Row(who), (0.0, 0.0))
                },
                vec![fill(who as f32, y)],
            )
        };
        let mut watched = Watched::new();

        watched.at(1, &list(0.0, [row(1, 0.0), row(2, 20.0)].concat()));

        for frame in 2..4 {
            let (shown, _) = watched.at(frame, &list(100.0, row(2, 120.0)));
            let of = |who: f32| shown.iter().find(|(rect, _)| rect.x == who).unwrap().0.y;

            assert!(of(1.0) > 0.0);
            assert!((of(2.0) - of(1.0) - 20.0).abs() <= 1.0);
        }
    }

    #[test]
    fn what_is_lit_as_it_first_comes_is_lit_from_the_start() {
        let mut watched = Watched::new();

        let (first, moves) = watched.at(1, &glow(true));

        assert_eq!(first[0].1, TINT.opacity);
        assert!(!moves);
    }

    #[test]
    fn what_glides_starts_where_it_is_goes_on_its_way_and_rests_there() {
        let mut watched = Watched::new();

        let (first, moves) = watched.at(1, &[lens(10.0)]);

        assert_eq!((first[0].0.x, moves), (10.0, false));

        let (on_its_way, moves) = watched.at(2, &[lens(300.0)]);

        assert!(on_its_way[0].0.x > 10.0 && on_its_way[0].0.x < 300.0);
        assert!(moves);

        let (last, moves) = (3..60)
            .map(|frame| watched.at(frame, &[lens(300.0)]))
            .last()
            .unwrap();

        assert_eq!((last[0].0.x, moves), (300.0, false));
    }

    #[test]
    fn who_wants_it_calm_sees_things_fade_in_where_they_are_and_nothing_glide() {
        let mut watched = Watched::new();
        let page = |x: f32| {
            within(
                Coming::from(Entrance::Of(1), (40.0, 0.0)).at((x, 0.0)),
                vec![fill(x, 0.0)],
            )
        };

        watched.mover.only_fades(true);
        watched.at(1, &[lens(10.0)]);

        let (glided, moves) = watched.at(2, &[lens(300.0)]);

        assert_eq!((glided[0].0.x, moves), (300.0, false));

        let (entered, moves) = watched.at(3, &page(20.0));

        assert_eq!(entered[0].0.x, 20.0);
        assert!(moves && entered[0].1 < 1.0, "{entered:?}");

        let (moved, _) = watched.at(4, &page(90.0));

        assert_eq!(moved[0].0.x, 90.0);

        let (left, moves) = watched.at(5, &[]);

        assert_eq!(left[0].0.x, 90.0);
        assert!(moves && left[0].1 < 1.0, "{left:?}");
    }

    #[test]
    fn what_glides_arrives_sooner_the_faster_it_was_wished() {
        let frames = |pace| {
            let mut watched = Watched::new();

            watched.mover.goes_at(pace);
            watched.at(1, &[lens(10.0)]);

            (2..600)
                .find(|frame| !watched.at(*frame, &[lens(300.0)]).1)
                .unwrap()
        };
        let (slow, usual, fast) = (frames(0.25), frames(1.0), frames(4.0));

        assert!(slow > 3 * usual, "{slow} {usual}");
        assert!(usual > 3 * fast, "{usual} {fast}");
    }

    #[test]
    fn nothing_moves_and_nothing_wakes_where_no_motion_is_wanted() {
        let mut watched = Watched::new();
        let around = Rect::new(0.0, 0.0, 14.0, 14.0);

        watched.is_still = true;

        let shapes = |x: f32| {
            let mut shapes = within(Coming::from(Entrance::Settings, (90.0, 0.0)), vec![lens(x)]);

            shapes.extend([
                Shape::Moving(Moving::Orbit {
                    rect: around,
                    tint: TINT,
                }),
                Shape::Moving(Moving::Glow {
                    who: 1,
                    rect: around,
                    tint: TINT,
                    radius: 0.0,
                    is_on: x > 100.0,
                }),
            ]);
            shapes
        };

        watched.at(1, &shapes(10.0));

        let (fills, moves) = watched.at(2, &shapes(300.0));

        assert_eq!(fills[0], (Rect::new(300.0, 5.0, 100.0, 26.0), 1.0));
        assert_eq!(fills.len(), 6);
        assert!(!moves);

        let (fills, moves) = watched.at(3, &[]);

        assert!(fills.is_empty() && !moves);
    }

    #[test]
    fn a_pile_that_grows_from_below_neither_jumps_nor_forgets_what_leaves() {
        const CARD: f32 = 100.0;

        let mut watched = Watched::new();
        let card = |who: u64, tall: f32, above_the_foot: f32| {
            within(
                Coming::from(Entrance::Of(who), (40.0, 0.0)).at((0.0, -above_the_foot)),
                vec![fill(0.0, tall - above_the_foot - 10.0)],
            )
        };
        let mut frame = 0;

        let mut at = |watched: &mut Watched, tall: f32, cards: &[(u64, f32)]| {
            let shapes: Vec<Shape> = cards
                .iter()
                .flat_map(|(who, above)| card(*who, tall, *above))
                .collect();

            frame += 1;
            watched.stand.size.1 = tall as u32;
            watched.at(frame, &shapes)
        };
        let foot = |(rect, _): (Rect, f32), tall: f32| tall - rect.y;

        watched.mover.grows_from(Some(GrowsFrom::Below));

        for _ in 0..80 {
            at(&mut watched, CARD, &[(1, 0.0)]);
        }

        let (grown, moves) = at(&mut watched, 2.0 * CARD, &[(1, CARD), (2, 0.0)]);

        assert!(moves);
        assert!(
            (foot(grown[0], 2.0 * CARD) - 10.0).abs() < 25.0,
            "{grown:?}"
        );
        assert!(grown[1].1 < 0.3, "{grown:?}");

        for _ in 0..80 {
            at(&mut watched, 2.0 * CARD, &[(1, CARD), (2, 0.0)]);
        }

        at(&mut watched, 2.0 * CARD, &[(1, 0.0)]);

        let (both, _) = at(&mut watched, 3.0 * CARD, &[(1, 0.0), (3, CARD)]);
        let leaving = both.first().unwrap();

        assert_eq!(both.len(), 3);
        assert!((foot(*leaving, 3.0 * CARD) - 10.0).abs() < 1.0, "{both:?}");
        assert!(leaving.1 < 1.0 && leaving.1 > 0.5);

        for _ in 0..80 {
            at(&mut watched, 3.0 * CARD, &[(1, 0.0)]);
        }

        let (rested, moves) = at(&mut watched, CARD, &[(1, 0.0)]);

        assert_eq!(foot(rested[0], CARD), 10.0);
        assert!(!moves);
    }

    #[test]
    fn what_enters_comes_from_its_side_and_leaves_the_same_way() {
        let mut watched = Watched::new();
        let entering = within(
            Coming::from(Entrance::Message, (0.0, 40.0)),
            vec![fill(0.0, 100.0)],
        );

        let (first, _) = watched.at(1, &entering);

        assert!(first[0].0.y > 130.0 && first[0].1 < 0.2);

        let (later, moves) = (2..60)
            .map(|frame| watched.at(frame, &entering))
            .last()
            .unwrap();

        assert_eq!(
            (later[0], moves),
            ((Rect::new(0.0, 100.0, 10.0, 10.0), 1.0), false)
        );

        let (going, moves) = watched.at(61, &[]);

        assert!(going[0].1 < 1.0 && going[0].1 > 0.0 && moves);

        let (gone, moves) = (62..90).map(|frame| watched.at(frame, &[])).last().unwrap();

        assert!(gone.is_empty() && !moves);
    }

    #[test]
    fn the_edge_of_what_is_seen_stays_where_it_is_while_things_glide_within() {
        let mut watched = Watched::new();
        let view = Rect::new(0.0, 0.0, 100.0, 200.0);
        let page = |down: f32| {
            let mut shapes = vec![Shape::ClipTo(Some(view))];

            shapes.extend(within(
                Coming {
                    is_there: true,
                    ..Coming::from(Entrance::Of(1), (0.0, 0.0)).at((0.0, down))
                },
                vec![
                    Shape::ClipTo(Some(Rect::new(0.0, down, 50.0, 200.0 - down))),
                    fill(0.0, down),
                    Shape::ClipTo(Some(view)),
                    fill(0.0, down + 40.0),
                ],
            ));
            shapes
        };

        watched.at(1, &page(50.0));

        let (fills, _) = watched.at(2, &page(100.0));
        let clips: Vec<Rect> = watched
            .mover
            .placed()
            .iter()
            .filter_map(|shape| match shape {
                Shape::ClipTo(rect) => *rect,
                _ => None,
            })
            .collect();
        let down = fills[0].0.y;

        assert!(down < 100.0);
        assert_eq!(clips[1], Rect::new(0.0, down, 50.0, 200.0 - down));
        assert_eq!(clips[2], view);
    }

    #[test]
    fn what_leaves_a_list_is_drawn_once_however_many_stay_in_it() {
        let mut watched = Watched::new();
        let list = |rows: &[u64]| {
            within(
                Coming::from(Entrance::Of(0), (0.0, 0.0)),
                rows.iter()
                    .flat_map(|row| {
                        within(
                            Coming::from(Entrance::Of(*row), (0.0, 0.0)),
                            vec![fill(0.0, 20.0)],
                        )
                    })
                    .collect(),
            )
        };

        for frame in 1..60 {
            watched.at(frame, &list(&[1, 2, 3, 4, 5]));
        }

        let (beside_many, _) = watched.at(60, &list(&[1, 3, 4, 5]));

        for frame in 61..120 {
            watched.at(frame, &list(&[1, 2]));
        }

        let (beside_one, _) = watched.at(120, &list(&[1]));

        for frame in 121..180 {
            watched.at(frame, &list(&[1]));
        }

        let (beside_none, _) = watched.at(180, &list(&[]));

        assert_eq!(
            [beside_many.len(), beside_one.len(), beside_none.len()],
            [5, 2, 1]
        );
        assert!((beside_many[0].1 - beside_one[0].1).abs() < 0.01);
        assert!((beside_none[0].1 - beside_one[0].1).abs() < 0.01);
    }

    #[test]
    fn what_comes_back_while_it_leaves_goes_on_from_where_it_is() {
        let mut watched = Watched::new();
        let entering = within(
            Coming::from(Entrance::Message, (0.0, 40.0)),
            vec![fill(0.0, 100.0)],
        );

        for frame in 1..60 {
            watched.at(frame, &entering);
        }

        let (going, _) = watched.at(60, &[]);
        let (back, _) = watched.at(61, &entering);

        assert_eq!(back.len(), 1);
        assert!((back[0].1 - going[0].1).abs() < 0.4);
        assert!(back[0].1 > 0.4);
    }

    #[test]
    fn what_is_carried_glides_and_what_is_held_is_where_the_hand_is() {
        let mut watched = Watched::new();
        let tab = |x: f32, is_held: bool| {
            within(
                Coming {
                    is_held,
                    ..Coming::from(Entrance::Palette, (0.0, 0.0)).at((x, 0.0))
                },
                vec![fill(x + 5.0, 0.0)],
            )
        };

        for frame in 1..40 {
            watched.at(frame, &tab(0.0, false));
        }

        let (gliding, _) = watched.at(41, &tab(200.0, false));

        assert!(gliding[0].0.x > 5.0 && gliding[0].0.x < 205.0);

        let (held, _) = watched.at(42, &tab(90.0, true));

        assert_eq!(held[0].0.x, 95.0);
    }

    #[test]
    fn what_glides_in_what_is_scrolled_does_not_lag_behind_it() {
        let mut watched = Watched::new();
        let scrolled = |by: f32| {
            within(
                Coming::from(Entrance::Palette, (0.0, 0.0)).at((-by, 0.0)),
                vec![lens(500.0 - by), fill(500.0 - by, 0.0)],
            )
        };

        for frame in 1..40 {
            watched.at(frame, &scrolled(0.0));
        }

        for frame in 41..50 {
            let (fills, _) = watched.at(frame, &scrolled(300.0));

            assert!((fills[0].0.x - fills[1].0.x).abs() <= 1.0, "{fills:?}");
        }
    }

    #[test]
    fn a_row_that_comes_into_sight_while_the_others_still_glide_goes_along_with_them() {
        const STEP: f32 = 30.0;

        let list = |rows: &[u64]| {
            within(
                Coming::from(Entrance::List, (0.0, 0.0)),
                rows.iter()
                    .enumerate()
                    .flat_map(|(place, row)| {
                        let down = place as f32 * STEP;

                        within(
                            Coming {
                                is_there: true,
                                fades: false,
                                reach: STEP,
                                ..Coming::from(Entrance::Of(*row), (0.0, 0.0)).at((0.0, down))
                            },
                            vec![fill(0.0, down)],
                        )
                    })
                    .collect(),
            )
        };
        let mut watched = Watched::new();

        for frame in 1..40 {
            watched.at(frame, &list(&[1, 2, 3, 4, 5]));
        }

        for frame in 40..100 {
            let (rows, _) = watched.at(frame, &list(&[1, 4, 5, 6, 7]));
            let tops: Vec<f32> = rows.iter().map(|(rect, _)| rect.y).collect();

            assert!(
                tops[1..].windows(2).all(|two| two[1] - two[0] == STEP),
                "{frame}: {tops:?}"
            );
        }

        let (rows, moves) = watched.at(100, &list(&[1, 4, 5, 6, 7]));

        assert_eq!((rows[4].0.y, moves), (4.0 * STEP, false));
    }

    #[test]
    fn what_is_there_already_is_whole_from_its_first_frame() {
        let mut watched = Watched::new();
        let row = |is_there: bool| {
            within(
                Coming {
                    is_there,
                    ..Coming::from(Entrance::Row(4), (0.0, -6.0))
                },
                vec![fill(0.0, 32.0)],
            )
        };

        let (whole, moves) = watched.at(1, &row(true));

        assert_eq!((whole[0].0.y, whole[0].1, moves), (32.0, 1.0, false));

        let mut watched = Watched::new();

        let (coming, moves) = watched.at(1, &row(false));

        assert!(coming[0].1 < 1.0 && moves);
    }

    #[test]
    fn a_window_that_changes_its_size_is_followed_at_once() {
        let mut watched = Watched::new();

        for frame in 1..5 {
            watched.at(frame, &[lens(10.0)]);
        }

        watched.stand.size.0 += 40;

        let (fills, moves) = watched.at(6, &[lens(50.0)]);

        assert_eq!((fills[0].0.x, moves), (50.0, false));
    }

    #[test]
    fn the_ground_of_what_folds_up_fades_as_it_goes() {
        let mut watched = Watched::new();
        let ground = |shows: f32| {
            [Shape::Moving(Moving::Gliding {
                who: Glider::Of(7),
                along: Along::Down,
                rect: Rect::new(0.0, 0.0, 10.0, 10.0),
                tint: TINT.faded(shows),
                radius: 0.0,
                is_held: false,
            })]
        };

        assert_eq!(watched.at(1, &ground(1.0)).0[0].1, 1.0);

        let fading = watched.at(2, &ground(0.0)).0[0].1;

        assert!(fading > 0.0 && fading < 1.0);

        for frame in 3..20 {
            watched.at(frame, &ground(0.0));
        }

        assert!(watched.at(20, &ground(0.0)).0.is_empty());
    }

    #[test]
    fn a_glow_is_there_at_once_fades_out_soon_and_then_nothing_is_kept_of_it() {
        let mut watched = Watched::new();

        assert!(watched.at(1, &glow(false)).0.is_empty());

        let (first, moves) = watched.at(2, &glow(true));

        assert_eq!((first[0].1, moves), (1.0, false));

        for frame in 3..6 {
            watched.at(frame, &glow(false));
        }

        let hardly = watched.at(6, &glow(false)).0;

        assert!(hardly.iter().all(|(_, strength)| *strength < 0.1));

        for frame in 7..20 {
            watched.at(frame, &glow(false));
        }

        assert!(watched.mover.glowing.is_empty());
    }
}
