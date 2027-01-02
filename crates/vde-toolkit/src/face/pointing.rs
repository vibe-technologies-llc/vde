use std::time::{Duration, Instant};

use vde_config::TitleBarClick;
use vde_core::{Edge, Modifiers};
use vde_wayland::{LINES_A_NOTCH, PIXELS_A_LINE, Pointed, PointerButton, PointerShape};
use vde_widgets::{Answer, Menu, Panel, Part, Picked, Rect, TabId, named};

use super::{Face, Glide, Holding, Meant, Over, Press, Removable, all_by_the_app};
use crate::{
    app::{App, Input, Place, TabAsked},
    desk::{Looks, Wish},
    dock::THE_ICONS,
    element::{Look, Shuffle, Stroke, Turned, Zoom},
    news::Lifting,
    page::{Among, BarOf, Deed, Easel, Field, Marked, Seeing, Typed, Widening},
    stepping::Stepping,
};

const RESTS_AFTER: Duration = Duration::from_millis(600);
const STEPS_AFTER: Duration = Duration::from_millis(400);
const STEPS_EVERY: Duration = Duration::from_millis(45);
const REPEATS_EVERY: Duration = Duration::from_millis(100);
const REMEMBERED: Duration = Duration::from_millis(90);
pub(super) const AGAIN_WITHIN: u32 = 400;
const HOLDS_FOR: Duration = Duration::from_millis(400);
const AGAIN_AS_NEAR_AS: f32 = 6.0;
const MOVES_A_TAB: f32 = 6.0;
const SHUFFLES_AFTER: f32 = 8.0;
const SWIPES_AFTER: f32 = 6.0;
const LIFTS_AFTER: f32 = 16.0;
const FASTER: f64 = 2.2;
const SLOWS_BY: f32 = 4.0;
const SLOWEST: f32 = 30.0;
const PIXELS_A_NOTCH: f32 = (LINES_A_NOTCH * PIXELS_A_LINE * FASTER) as f32;

impl<A: App> Face<A> {
    pub fn point(&mut self, pointed: Pointed, now: Instant) {
        match pointed {
            Pointed::Moved { x, y } => self.move_to(Some((x, y)), now),

            Pointed::Left => {
                if self.holding.is_none() {
                    self.move_to(None, now);
                }
            }

            Pointed::Pressed { button, at } => self.press(button, at, now),
            Pointed::Released { button } => self.release(button, now),

            Pointed::Scrolled {
                across: 0.0,
                down: 0.0,
                ..
            } => self.rests(),

            Pointed::Scrolled {
                across,
                down,
                is_smooth,
            } => {
                if self.turns_a_canvas((across, down), is_smooth, now)
                    || self.zooms_a_plane(down, is_smooth, now)
                    || self.zooms_by_the_wheel(down, now)
                {
                    return;
                }

                if self.is_over_cells() {
                    let faster = if is_smooth { 1.0 } else { FASTER };
                    let of = |by: f64| {
                        (by * faster * PIXELS_A_LINE * f64::from(self.factor_in_use())) as f32
                    };
                    let by = (of(across), of(down));

                    if !is_smooth && self.glides_over_the_cells() && self.can_glide() {
                        self.glide_by(by, now);
                    } else {
                        self.scroll_the_cells(by, is_smooth, now);
                    }

                    if is_smooth {
                        self.remember(by, now);
                    }

                    return;
                }

                let pixels_a_line = PIXELS_A_LINE * f64::from(self.factor_in_use());
                let (aside, by) = (across * pixels_a_line, down * pixels_a_line);

                let (aside, by) = if self.is_shifted_over_what_goes_sideways() {
                    (aside + by, 0.0)
                } else {
                    (aside, by)
                };

                if !is_smooth && self.can_glide() {
                    self.glide_by(((aside * FASTER) as f32, (by * FASTER) as f32), now);
                } else {
                    let faster = if is_smooth { 1.0 } else { FASTER };

                    if aside != 0.0 {
                        self.scroll_across((aside * faster) as f32, now);
                    }

                    self.scroll((by * faster) as f32, is_smooth, now);
                }

                if is_smooth {
                    self.remember((aside as f32, by as f32), now);
                }

                if let (Some(Holding::Band(band)), Some(at)) = (self.holding, self.pointed) {
                    self.settle(now);
                    self.stretch(band, at, now);
                }
            }

            Pointed::Lifted => self.let_it_coast(now),
        }
    }

    fn is_shifted_over_what_goes_sideways(&self) -> bool {
        self.keys_held.without_locks() == Modifiers::SHIFT
            && self
                .pointed
                .filter(|_| !self.is_covered())
                .is_some_and(|(x, y)| self.page.sideways_at(x, y).is_some())
    }

    fn zooms_out_of(&mut self, (goal, is_outwards): (&Easel, bool), now: Instant) -> bool {
        const A_PAUSE: Duration = Duration::from_millis(250);

        let last = self.zoomed_out_at.replace(now);

        if !is_outwards || !goal.is_fitted() {
            return false;
        }

        let Some(leaves) = self.page.left_from(&goal.key).cloned() else {
            return false;
        };
        let begins_anew = last.is_none_or(|last| now.saturating_duration_since(last) > A_PAUSE);

        if begins_anew {
            self.say(leaves, now);
        }

        self.rests();
        true
    }

    fn turns_a_canvas(
        &mut self,
        (across, down): (f64, f64),
        is_smooth: bool,
        now: Instant,
    ) -> bool {
        self.settle(now);

        let Some((x, y)) = self.pointed.filter(|_| !self.is_covered()) else {
            return false;
        };

        let Some((_, easel)) = self.page.easel_at(x, y) else {
            return false;
        };
        let easel = easel.clone();
        let goal = if is_smooth {
            easel.clone()
        } else {
            self.where_it_goes(&easel)
        };
        let is_zooming = self.keys_held.has(Modifiers::CONTROL);

        if is_zooming && self.zooms_out_of((&goal, down > 0.0), now) {
            return true;
        }

        let pixels = |turned: f64| {
            let by = turned * PIXELS_A_LINE * f64::from(self.factor_in_use());

            (if is_smooth { by } else { by * FASTER }) as f32
        };

        let seeing = if is_zooming {
            goal.zoomed((x, y), (-down / LINES_A_NOTCH) as f32)
        } else if self.keys_held.has(Modifiers::SHIFT) {
            goal.panned((pixels(across + down), 0.0))
        } else {
            goal.panned((pixels(across), pixels(down)))
        };

        if !is_zooming && seeing == goal.seeing {
            return goal.is_larger_than_its_view();
        }

        if is_smooth {
            self.sees_at_once(&easel, seeing);
        } else {
            self.goes_to_see(&easel, seeing, now);
        }

        self.rests();
        true
    }

    fn zooms_by_the_wheel(&mut self, down: f64, now: Instant) -> bool {
        if !self.keys_held.has(Modifiers::CONTROL) {
            self.zoomed_by = 0.0;
            return false;
        }

        self.settle(now);

        let Some(zoomed) = self
            .pointed
            .filter(|_| !self.is_covered())
            .and_then(|(x, y)| self.page.zoom_at(x, y).cloned())
        else {
            return false;
        };

        self.rests();
        self.zoomed_by -= down / LINES_A_NOTCH;

        let notches = self.zoomed_by.trunc();

        if notches != 0.0 {
            self.zoomed_by -= notches;
            self.say(zoomed(Zoom::By(notches as i32)), now);
        }

        true
    }

    pub fn remember(&mut self, by: (f32, f32), now: Instant) {
        self.moves
            .retain(|(at, _)| now.saturating_duration_since(*at) <= REMEMBERED);
        self.moves.push((now, by));
    }

    pub fn let_it_coast(&mut self, now: Instant) {
        const LEAST_MOVES: usize = 3;

        let moves = std::mem::take(&mut self.moves);
        let (Some((first, _)), Some((last, _))) = (moves.first(), moves.last()) else {
            return;
        };

        let took = last.saturating_duration_since(*first).as_secs_f32();
        let has_rested = now.saturating_duration_since(*last) > REMEMBERED / 2;

        let is_led_in_steps =
            self.wheeled().is_some() || self.is_over_cells() && !self.glides_over_the_cells();

        if moves.len() >= LEAST_MOVES
            && !is_led_in_steps
            && took > 0.0
            && !has_rested
            && !self.is_still
        {
            let (across, down) = moves
                .iter()
                .skip(1)
                .fold((0.0, 0.0), |(across, down), (_, by)| {
                    (across + by.0, down + by.1)
                });

            self.speed = Some(((across / took, down / took), now));
        }
    }

    pub fn is_let_go_by_the_finger(&mut self, now: Instant) {
        self.let_it_coast(now);

        if self.speed.is_none() {
            self.move_to(None, now);
        } else {
            self.is_let_go = true;
        }
    }

    pub(super) fn coast(&mut self, now: Instant) {
        let Some(((across, down), last)) = self.speed.take() else {
            return;
        };
        let step = now.saturating_duration_since(last).as_secs_f32().min(0.05);

        if across != 0.0 {
            self.scroll_across(across * step, now);
        }

        if down != 0.0 {
            self.scroll(down * step, true, now);
        }

        let slowed = |speed: f32| {
            let speed = speed * (-step * SLOWS_BY).exp();

            if speed.abs() > SLOWEST { speed } else { 0.0 }
        };
        let (across, down) = (slowed(across), slowed(down));

        self.speed = (across != 0.0 || down != 0.0).then_some(((across, down), now));

        if self.speed.is_none() && std::mem::take(&mut self.is_let_go) {
            self.move_to(None, now);
        }
    }

    pub(super) fn rests(&mut self) {
        self.speed = None;
        self.glide = None;
    }

    fn can_glide(&self) -> bool {
        let has_no_motion_of_its_own =
            matches!(self.over, None | Some(Over::Leaf(_) | Over::Menu(_)))
                && !self.is_on_the_panel();

        has_no_motion_of_its_own
            && !self.is_still
            && !self.settled.glides_in.is_zero()
            && !self.keys_held.has(Modifiers::CONTROL)
            && self.wheeled().is_none()
    }

    fn region_below(&self) -> Option<&str> {
        let (x, y) = self.pointed?;

        self.page.region_at(x, y).map(|region| region.key.as_str())
    }

    fn sideways_below(&self) -> Option<&str> {
        let (x, y) = self.pointed?;

        self.page
            .sideways_at(x, y)
            .map(|region| region.key.as_str())
    }

    fn shifted_below(&self) -> Option<f32> {
        let (x, y) = self.pointed.filter(|_| self.over.is_none())?;

        let region = self.page.sideways_at(x, y)?;

        Some(
            self.regions
                .get(&region.key)
                .copied()
                .unwrap_or(region.scrolled),
        )
    }

    fn scrolled_below(&self) -> Option<f32> {
        let at = self.pointed.filter(|_| self.over.is_none())?;

        if self.editor_at(at).is_some() || self.is_over_cells() {
            return None;
        }

        Some(self.region_below().map_or(self.scrolled, |key| {
            self.regions.get(key).copied().unwrap_or(0.0)
        }))
    }

    fn glide_by(&mut self, (across, down): (f32, f32), now: Instant) {
        const FIRST_STEP: Duration = Duration::from_millis(8);

        let left = |before: f32, more: f32| {
            if before * more < 0.0 {
                more
            } else {
                before + more
            }
        };
        let before = self.glide.take().filter(|glide| {
            glide.region.as_deref() == self.region_below()
                && glide.strip.as_deref() == self.sideways_below()
        });

        self.glide = Some(match before {
            Some(glide) => Glide {
                across: left(glide.across, across),
                down: left(glide.down, down),
                ..glide
            },

            None => Glide {
                across,
                down,
                last: now.checked_sub(FIRST_STEP).unwrap_or(now),
                region: self.region_below().map(str::to_owned),
                strip: self.sideways_below().map(str::to_owned),
            },
        });
        self.glide_on(now);
    }

    pub(super) fn glide_on(&mut self, now: Instant) {
        const LEAST: f32 = 0.5;
        const CERTAINLY_SEEN: f32 = 2.0;

        let Some(glide) = self.glide.take() else {
            return;
        };

        if glide.down != 0.0 && glide.region.as_deref() != self.region_below()
            || glide.across != 0.0 && glide.strip.as_deref() != self.sideways_below()
        {
            return;
        }

        let gone = now.saturating_duration_since(glide.last).as_secs_f32();
        let share = 1.0 - (-gone / self.settled.glides_in.as_secs_f32().max(f32::EPSILON)).exp();
        let step = |left: f32| {
            if left.abs() * (1.0 - share) < LEAST {
                left
            } else {
                left * share
            }
        };
        let (across, down) = (step(glide.across), step(glide.down));

        self.settle(now);

        let shifted_before = self.shifted_below();

        if across != 0.0 {
            self.scroll_across(across, now);
        }

        let is_at_the_side = across.abs() >= CERTAINLY_SEEN
            && shifted_before.is_some()
            && shifted_before == self.shifted_below();
        let before = self.scrolled_below();

        if down != 0.0 {
            self.scroll(down, true, now);
        }

        let is_at_the_end =
            down.abs() >= CERTAINLY_SEEN && before.is_some() && before == self.scrolled_below();
        let left = Glide {
            across: if is_at_the_side {
                0.0
            } else {
                glide.across - across
            },
            down: if is_at_the_end {
                0.0
            } else {
                glide.down - down
            },
            last: now,
            ..glide
        };

        self.glide = (left.across != 0.0 || left.down != 0.0).then_some(left);
    }

    pub(super) fn scroll_what_goes_sideways(&mut self, (x, y): (f32, f32), by: f32) {
        if !matches!(self.over, None | Some(Over::Leaf(_))) || self.is_on_the_panel() {
            return;
        }

        if self.scroll_the_tabs(by) {
            self.is_stale = true;
            return;
        }

        let Some(region) = self.page.sideways_at(x, y) else {
            return;
        };

        self.unscrolled_across += by;

        let whole = self.unscrolled_across.trunc();

        self.unscrolled_across -= whole;

        let before = self
            .regions
            .get(&region.key)
            .copied()
            .unwrap_or(region.scrolled);
        let scrolled = (before + whole).clamp(0.0, region.most);

        self.regions.insert(region.key.clone(), scrolled);
        self.is_stale = true;
    }

    pub fn scroll(&mut self, by: f32, is_by_hand: bool, now: Instant) {
        let Some(at) = self.pointed else {
            return;
        };
        let room = self.room;
        let is_on_the_panel = self.is_on_the_panel();
        let wheeled = self.wheeled();

        self.rests();
        self.is_stale = true;

        if self.scroll_the_tabs(by) {
            return;
        }

        if self.scroll_the_editor(at, (0.0, by), now) || self.scroll_the_cells((0.0, by), true, now)
        {
            return;
        }

        if self.over.is_none() && self.tell_the_app(Input::Wheeled(at, by), now) {
            return;
        }

        if self.menu_in_use().is_some() {
            self.scrolls_a_menu(by, at);
            return;
        }

        match &mut self.over {
            Some(Over::Palette(palette)) => {
                palette.scroll(by, at, is_by_hand, &room, &self.measure);
            }

            Some(Over::Question(_) | Over::Menu(_)) => {}

            None | Some(Over::Leaf(_)) if let Some(wheeled) = wheeled => {
                self.wheel(&wheeled, by, now);
            }

            None if is_on_the_panel => {
                self.with_the_panel(|panel, around| panel.scroll(by, at, is_by_hand, around));
            }

            None | Some(Over::Leaf(_)) => self.scroll_what_is_below(by),
        }
    }

    pub(super) fn scroll_what_is_below(&mut self, by: f32) {
        let Some((x, y)) = self.pointed else {
            return;
        };

        self.unscrolled += by;

        let whole = self.unscrolled.trunc();

        self.unscrolled -= whole;
        self.is_stale = true;

        if let Some(region) = self.page.region_at(x, y) {
            let scrolled = (region.scrolled + whole).clamp(0.0, region.most);

            self.regions.insert(region.key.clone(), scrolled);
        } else {
            self.scrolled = (self.scrolled + whole).clamp(0.0, self.page.most);
        }
    }

    fn wheeled(&self) -> Option<Turned<A::Message, i32>> {
        let (x, y) = self.pointed.filter(|_| !self.is_covered())?;

        self.page.at(x, y)?.wheeled.clone()
    }

    pub(super) fn wheel(&mut self, wheeled: &Turned<A::Message, i32>, by: f32, now: Instant) {
        const PARTS: f32 = 120.0;

        let turned = self.unscrolled + by / self.measure_for_the_page().of(PIXELS_A_NOTCH);
        let turned = (turned * PARTS).round() / PARTS;
        let notches = turned.trunc();

        self.unscrolled = turned - notches;

        if notches != 0.0 {
            self.say(wheeled(notches as i32), now);
        }
    }

    fn caught_beside_a_button(&self, (x, y): (f32, f32)) -> (f32, f32) {
        const INSIDE: f32 = 1.0;

        let Place::Panel { edge, .. } = self.app.place() else {
            return (x, y);
        };

        let is_under_a_leaf = self.is_using_risen_scale()
            && (!self.is_showing_windows() || self.is_on_the_leaf_of_windows((x, y)));

        if is_under_a_leaf
            || self.holding.is_some()
            || self.page.at(x, y).is_some()
            || self.page.targets.is_empty()
        {
            return (x, y);
        }

        let rects = || self.page.targets.iter().map(|target| target.rect);
        let left = rects().map(|rect| rect.x).fold(f32::MAX, f32::min);
        let top = rects().map(|rect| rect.y).fold(f32::MAX, f32::min);
        let right = rects().map(|rect| rect.right()).fold(f32::MIN, f32::max);
        let bottom = rects().map(|rect| rect.bottom()).fold(f32::MIN, f32::max);

        let middle = ((left + right) / 2.0, (top + bottom) / 2.0);
        let along = match edge {
            Edge::Top | Edge::Bottom => (x.max(left + INSIDE).min(right - INSIDE), middle.1),
            Edge::Left | Edge::Right => (middle.0, y.max(top + INSIDE).min(bottom - INSIDE)),
        };

        if self.page.at(along.0, along.1).is_some() {
            along
        } else {
            (x, y)
        }
    }

    pub fn move_to(&mut self, surface: Option<(f64, f64)>, now: Instant) {
        self.settle(now);
        self.is_let_go = false;

        let before = self.under();
        let bar_before = self.bar_below();
        let spot_before = self.spot_of_the_bar();
        let has_moved = self.surface.is_some() && self.surface != surface;

        self.surface = surface;
        self.pointed = surface
            .map(|(x, y)| self.within_surface(x, y))
            .map(|at| self.caught_beside_a_button(at));
        self.lets_the_tabs_fold_again();

        if let Some(holding) = self.holding {
            self.drag(holding, now);
            return;
        }

        self.rests_on_what_is_pointed(now);
        self.settle(now);
        self.follow_the_peek(now);
        self.settle(now);

        self.is_stale |= self.bar_below() != bar_before || self.spot_of_the_bar() != spot_before;

        let room = self.room;
        let at = self.pointed;

        self.tell_the_cells_of_the_pointer(now);

        if self.over.is_none() && (has_moved || at.is_none()) && self.tell_of_the_pointer(at, now) {
            return;
        }

        if self.menu_in_use().is_some() {
            if let Some(at) = at {
                self.points_at_the_menus(at, now);
            }

            return;
        }

        match (&mut self.over, at) {
            (Some(Over::Palette(palette)), Some((x, y))) if has_moved => {
                self.is_stale |= palette.point(x, y, &room, &self.measure);
            }

            (Some(Over::Leaf(_)), _) => {
                self.is_stale |= self.under() != before;
                self.hint_at(now);
            }

            (Some(_), _) => {}

            (None, at) => {
                self.is_stale |= self.under() != before;
                self.hint_at(now);

                let is_on_the_panel = self.is_on_the_panel();

                if self.is_a_book() {
                    let at = at.filter(|_| is_on_the_panel);

                    self.is_stale |=
                        self.with_the_panel(|panel, around| panel.point(at, around)) == Some(true);
                }

                if !is_on_the_panel
                    && let Some((x, y)) = at
                    && let Some(target) = self.page.at(x, y)
                    && matches!(target.deed, Deed::Stroke { .. })
                {
                    let who = target.who;

                    self.stroke(who, |across, down| Stroke::Over { across, down }, now);
                }
            }
        }
    }

    fn tell_of_the_pointer(&mut self, at: Option<(f32, f32)>, now: Instant) -> bool {
        let is_heard = self.tell_the_app(Input::Pointed(at), now);

        if is_heard {
            self.rests_at = at.map(|_| now + RESTS_AFTER);
        }

        is_heard
    }

    fn rests_on_what_is_pointed(&mut self, now: Instant) {
        const MOVED: f64 = 1.0;

        if self.over.is_some() && !self.has_a_leaf() {
            return;
        }

        let under = match (self.surface, self.came_under) {
            (None, _) => {
                self.came_under = None;
                None
            }

            (Some(surface), None) => {
                self.came_under = Some(surface);
                return;
            }

            (Some((x, y)), Some((came_x, came_y))) => {
                if self.rests_on.is_none() && (x - came_x).hypot(y - came_y) < MOVED {
                    return;
                }

                self.pointed.and_then(|(x, y)| {
                    let (who, _, said) = self
                        .page
                        .cards
                        .iter()
                        .rfind(|(_, rect, said)| said.is_some() && rect.holds(x, y))?;

                    Some((*who, said.clone()?))
                })
            }
        };

        self.rest_on(under, now);
    }

    fn rest_on(&mut self, under: Option<(u64, Turned<A::Message, bool>)>, now: Instant) {
        if under.as_ref().map(|(who, _)| *who) == self.rests_on.as_ref().map(|(who, _)| *who) {
            return;
        }

        let left = std::mem::replace(&mut self.rests_on, under.clone());

        self.is_stale = true;

        if let Some((_, said)) = left {
            self.say(said(false), now);
        }

        if let Some((_, said)) = under {
            self.say(said(true), now);
        }
    }

    pub(super) fn lets_go_of_what_is_rested_on(&mut self, now: Instant) {
        let Some((who, _)) = &self.rests_on else {
            return;
        };

        let is_gone = !self.page.cards.iter().any(|(card, _, _)| card == who);

        if is_gone {
            self.rests_on = None;
            self.is_stale = true;
        } else if self.surface.is_none() && self.over.is_none() {
            self.rest_on(None, now);
        }
    }

    pub(super) const fn swiped(&self) -> Option<(u64, f32)> {
        match self.holding {
            Some(Holding::Swiped {
                who,
                aside,
                has_moved: true,
                ..
            }) => Some((who, aside)),
            _ => None,
        }
    }

    pub(crate) fn lifted(&self) -> Option<u64> {
        self.lifted.as_ref().map(|(who, _)| *who)
    }

    fn lifts_off(&mut self, who: u64, card: Rect, at: (f32, f32), now: Instant) -> bool {
        let Some(Deed::Card {
            lift: Some(lift), ..
        }) = self.deed(who)
        else {
            return false;
        };
        let toward = match lift.toward {
            Edge::Left if vde_words::spoken().is_leftward() => Edge::Right,
            Edge::Right if vde_words::spoken().is_leftward() => Edge::Left,
            toward => toward,
        };

        if !is_off_toward(
            card,
            at,
            toward,
            self.measure_for_the_page().of(LIFTS_AFTER),
        ) {
            return false;
        }

        self.holding = None;
        self.is_stale = true;
        self.wish(Wish::CarryACard(lift.told.clone(), lift.toward));

        let lifted = (lift.said)(Lifting::Off);

        self.lifted = Some((who, lift));
        self.say(lifted, now);
        true
    }

    pub fn card_was_put_down(&mut self, is_taken: bool, now: Instant) {
        let Some((_, lift)) = self.lifted.take() else {
            return;
        };
        let how = if is_taken {
            Lifting::Taken
        } else {
            Lifting::PutBack
        };

        self.is_stale = true;
        self.say((lift.said)(how), now);
    }

    pub fn is_swiped_by_a_finger(&self) -> bool {
        self.has_a_leaf()
            && self
                .pointed
                .and_then(|(x, y)| self.page.at(x, y))
                .is_some_and(|target| matches!(target.deed, Deed::Card { .. }))
    }

    pub fn is_carried_by_a_finger(&self) -> bool {
        self.pointed
            .filter(|_| !self.is_covered())
            .and_then(|(x, y)| self.page.at(x, y))
            .is_some_and(|target| {
                target.shuffled.is_some()
                    && target
                        .among
                        .is_some_and(|among| among.group == named(THE_ICONS))
            })
    }

    fn under(&self) -> (Option<Part>, Option<(u64, usize)>, usize) {
        let target = self.pointed.and_then(|(x, y)| {
            let target = self.page.at(x, y)?;
            let place = match &target.deed {
                Deed::Choose { means, parts, .. } => parts
                    .iter()
                    .position(|part| part.holds(x, y))
                    .unwrap_or(means.len()),

                Deed::Days { parts, .. } => parts
                    .iter()
                    .position(|part| part.holds(x, y))
                    .unwrap_or(parts.len()),
                _ => 0,
            };

            Some((target.who, place))
        });

        let those_beneath = self.pointed.map_or(0, |(x, y)| self.page.count_at(x, y));

        (self.part_at(), target, those_beneath)
    }

    fn drag(&mut self, holding: Holding, now: Instant) {
        let Some((x, y)) = self.pointed else {
            return;
        };

        match holding {
            Holding::Slider { who, .. } => self.slide(who, x, now),

            Holding::Stroke(who) => {
                self.stroke(who, |across, down| Stroke::Goes { across, down }, now);
                self.cross_the_cells(now);
            }

            Holding::Letters(who) => self.put_the_cursor(who, x, true),
            Holding::Lifted { who, from } => self.carry_from_a_field(who, from, (x, y)),
            Holding::Sought => self.mark_what_is_sought(x),

            Holding::PanelSlider => {
                let asked = self.with_the_panel(|panel, around| panel.slid(x, around));

                self.do_what_is_asked(asked, now);
            }

            Holding::Tab {
                tab,
                from,
                aside,
                has_moved,
            } => {
                if self.pulls_a_tab(tab, (x, y), aside, now) {
                    return;
                }

                if self.app.has_its_tabs_at_the_side() {
                    self.carries_a_tab_along_the_side(tab, y, now);
                    return;
                }

                let has_moved = has_moved || (x - from).abs() > self.measure.of(MOVES_A_TAB);

                self.holding = Some(Holding::Tab {
                    tab,
                    from,
                    aside,
                    has_moved,
                });

                if has_moved {
                    self.carry(tab, x - aside, now);
                }
            }

            Holding::Canvas { who, from } => {
                if let Some(easel) = self.page.easel_of(who).cloned() {
                    let seeing = easel.panned((from.0 - x, from.1 - y));

                    self.sees_at_once(&easel, seeing);
                    self.holding = Some(Holding::Canvas { who, from: (x, y) });
                }
            }

            Holding::Band(band) => self.stretch(band, (x, y), now),
            Holding::Widen { .. } => self.widen((x, y)),
            Holding::Stretched(_) => self.stretch_the_leaf((x, y)),

            Holding::Dialog { from, began } => {
                self.move_the_dialog_to((began.0 + x - from.0, began.1 + y - from.1));
            }

            Holding::Bar { of, aside } => self.scroll_by_the_bar(of, (x, y), aside, now),

            Holding::Item { list, from, .. } => {
                self.carry_what_is_chosen(list, (from, (x, y)), now);
            }

            Holding::Shuffled { .. } => self.shuffle((x, y), now),

            Holding::Swiped {
                who,
                from,
                has_moved,
                card,
                ..
            } => {
                if self.lifts_off(who, card, (x, y), now) {
                    return;
                }

                let aside = x - from;
                let has_moved = has_moved || aside.abs() > self.measure.of(SWIPES_AFTER);

                self.holding = Some(Holding::Swiped {
                    who,
                    from,
                    aside,
                    has_moved,
                    card,
                });
            }

            Holding::Picture { who, from } => self.carry_the_picture(who, from, (x, y)),
            Holding::Text { .. } => self.drag_the_selection(now),

            Holding::Cells { .. } => {
                self.drag_over_the_cells(now);
                return;
            }

            Holding::Chosen { who, from, .. } => self.carry_the_text(who, from, (x, y)),
            Holding::Down { who, .. } | Holding::Across { who, .. } => self.drag_a_bar(who),
            Holding::Target(_) | Holding::Part(_) | Holding::Repeat(_) => {}
        }

        self.is_stale = true;
    }

    fn take_the_grip(
        &mut self,
        who: u64,
        widening: Widening<A::Message>,
        (x, y): (f32, f32),
        is_again: bool,
        now: Instant,
    ) {
        let Widening {
            of,
            is_stacked,
            from,
            faces,
            wide,
            least,
            most,
            resized,
            ..
        } = widening;

        if is_again {
            self.say(resized(None), now);
            return;
        }

        self.holding = Some(Holding::Widen {
            who,
            of,
            is_stacked,
            from,
            faces,
            aside: wide - (if is_stacked { y } else { x } - from) * faces,
            least,
            most,
            began: wide,
            wide,
        });
    }

    fn widen(&mut self, (x, y): (f32, f32)) {
        if let Some(Holding::Widen {
            is_stacked,
            from,
            faces,
            aside,
            least,
            most,
            wide,
            ..
        }) = &mut self.holding
        {
            let along = if *is_stacked { y } else { x };

            *wide = ((along - *from) * *faces + *aside)
                .clamp(*least, *most)
                .round();
        }
    }

    fn tell_the_width(&mut self, who: u64, wide: f32, now: Instant) {
        let scale = self.measure_for_the_page().scale;

        if let Some(Deed::Widen(widening)) = self.deed(who) {
            self.say((widening.resized)(Some(widening.told(wide, scale))), now);
        }
    }

    pub(super) fn set_the_edge(
        &mut self,
        widening: &Widening<A::Message>,
        wide: f32,
        now: Instant,
    ) {
        let wide = wide.clamp(widening.least, widening.most).round();

        if wide.to_bits() != widening.wide.to_bits() {
            let scale = self.measure_for_the_page().scale;

            self.say((widening.resized)(Some(widening.told(wide, scale))), now);
        }
    }

    pub(super) const fn bar_held(&self) -> Option<BarOf> {
        match self.holding {
            Some(Holding::Bar { of, .. }) => Some(of),
            _ => None,
        }
    }

    pub(super) fn is_a_bar(&self) -> bool {
        matches!(self.app.place(), Place::Panel { .. })
    }

    fn spot_of_the_bar(&self) -> Option<usize> {
        let (x, y) = self.pointed?;

        self.spots_of_the_bar
            .iter()
            .rposition(|spot| spot.holds(x, y))
    }

    fn bar_below(&self) -> (Option<BarOf>, Option<usize>) {
        let Some((x, y)) = self.pointed else {
            return (None, None);
        };

        (
            self.page.bar_at(x, y),
            self.page
                .regions
                .iter()
                .rposition(|region| region.most > 0.0 && region.view.holds(x, y)),
        )
    }

    fn take_the_bar(&mut self, (x, y): (f32, f32), now: Instant) -> bool {
        let Some((of, bar)) = self
            .page
            .bar_at(x, y)
            .and_then(|of| Some((of, self.page.bar(of)?)))
        else {
            return false;
        };
        let aside = if bar.thumb.holds(x, y) {
            bar.along((x, y)) - bar.along((bar.thumb.x, bar.thumb.y))
        } else {
            bar.length_of_the_thumb() / 2.0
        };

        self.holding = Some(Holding::Bar { of, aside });
        self.scroll_by_the_bar(of, (x, y), aside, now);
        true
    }

    fn scroll_by_the_bar(&mut self, of: BarOf, at: (f32, f32), aside: f32, now: Instant) {
        let Some(bar) = self.page.bar(of) else {
            return;
        };
        let scrolled = bar.scrolled_to(bar.along(at) - aside);

        match of {
            BarOf::Page => self.scrolled = scrolled,

            BarOf::Region(place) if self.scroll_the_cells_by_the_bar(place, scrolled, now) => {}

            BarOf::Region(place) => {
                if let Some(region) = self.page.regions.get(place) {
                    self.regions.insert(region.key.clone(), scrolled);
                }
            }
        }
    }

    fn carry(&mut self, tab: TabId, left: f32, now: Instant) {
        let place = self
            .chrome
            .as_ref()
            .map(|chrome| chrome.place_when_held(tab, left));
        let stands = self.app.tabs().and_then(|tabs| tabs.place_of(tab));

        if let Some(place) = place
            && stands.is_some_and(|stands| stands != place)
        {
            self.ask_for_a_tab(TabAsked::Move(tab, place), now);
        }
    }

    pub(super) fn shuffle(&mut self, (x, y): (f32, f32), now: Instant) {
        let far = self.measure_for_the_page().of(SHUFFLES_AFTER);
        let Some(Holding::Shuffled {
            who,
            from,
            has_moved,
            ..
        }) = &mut self.holding
        else {
            return;
        };

        let has_begun = !*has_moved && (x - from.0).hypot(y - from.1) >= far;

        *has_moved |= has_begun;

        let (who, has_moved) = (*who, *has_moved);
        let view = self.view_of_a_list(who);

        let pulled = has_moved && self.pull_of_the_edge(who, y) != 0.0;

        self.edge_due = pulled.then(|| self.edge_due.unwrap_or(now));

        let said = if self.is_taken_off_at((x, y)) {
            Shuffle::Away
        } else {
            let seen = y.clamp(view.y, view.bottom());

            Shuffle::To(self.place_in_its_list(who, seen).unwrap_or_else(|| {
                self.page
                    .place_in_the_order(who, self.among_which(who), (x, seen))
            }))
        };

        let Some(Holding::Shuffled { place, .. }) = &mut self.holding else {
            return;
        };

        if has_moved && (*place != Some(said) || has_begun) {
            *place = (!has_begun).then_some(said);

            self.tell_of_the_shuffle(who, said, now);
        }
    }

    fn place_in_its_list(&self, who: u64, y: f32) -> Option<usize> {
        let Some(Deed::Pick { list, .. }) = self.deed(who) else {
            return None;
        };
        let Some(Deed::Picks(listed)) = self.deed(list) else {
            return None;
        };
        let place = ((y - listed.rect.y) / listed.step.1).max(0.0) as usize;

        Some(place.min(listed.count.saturating_sub(1)))
    }

    fn is_taken_off_at(&self, (x, y): (f32, f32)) -> bool {
        const SLIPS_OFF_BY: f32 = 24.0;

        self.removable.as_ref().is_some_and(|removable| {
            let slips = if removable.among.is_brought {
                0.0
            } else {
                self.measure_for_the_page().of(SLIPS_OFF_BY)
            };
            let bar = self
                .page
                .bar_of(removable.among.group)
                .unwrap_or(self.room.window);

            !bar.inset(-slips).holds(x, y)
        })
    }

    fn among_which(&self, who: u64) -> Option<Among> {
        match &self.removable {
            Some(removable) => Some(removable.among),
            None => self.page.of(who).and_then(|target| target.among),
        }
    }

    fn tell_of_the_shuffle(&mut self, who: u64, shuffle: Shuffle, now: Instant) {
        let said = match &self.removable {
            Some(removable) => Some(removable.carried.clone()),
            None => self.page.of(who).and_then(|target| target.shuffled.clone()),
        };

        if let Some(said) = said {
            self.say(said(shuffle), now);
        }
    }

    pub(super) fn shuffled(&self) -> Option<(u64, (f32, f32))> {
        match (self.holding, self.pointed) {
            (
                Some(Holding::Shuffled {
                    who,
                    aside,
                    has_moved: true,
                    ..
                }),
                Some((x, y)),
            ) => Some((who, (x - aside.0, y - aside.1))),
            _ => None,
        }
    }

    fn slide(&mut self, who: u64, x: f32, now: Instant) {
        let Some(Deed::Slide {
            number,
            track,
            slid,
        }) = self.deed(who)
        else {
            return;
        };
        let share = f64::from(((x - track.x) / track.width).clamp(0.0, 1.0));

        if let Some(wanted) = number.at_a_share(share) {
            if number.is_said_at_the_end {
                if let Some(Holding::Slider { tried, .. }) = &mut self.holding
                    && *tried != Some(wanted.value)
                {
                    *tried = Some(wanted.value);
                    self.is_stale = true;
                }
            } else if wanted.value != number.value {
                self.say(slid(wanted.value), now);
            }
        }
    }

    fn stroke(&mut self, who: u64, how: impl Fn(f32, f32) -> Stroke, now: Instant) {
        let (Some(Deed::Stroke { area, said, .. }), Some((x, y))) = (self.deed(who), self.pointed)
        else {
            return;
        };
        let goes_past_its_edges = self.app.strokes_past_its_edges();
        let share = |at: f32, from: f32, length: f32| {
            let share = (at - from) / length.max(1.0);

            if goes_past_its_edges {
                share
            } else {
                share.clamp(0.0, 1.0)
            }
        };

        let stroke = how(share(x, area.x, area.width), share(y, area.y, area.height));

        self.say(said(stroke), now);
    }

    fn tell_that_a_field_began(&mut self, who: u64, now: Instant) {
        let began = self
            .page
            .begins
            .iter()
            .find(|(field, _)| *field == who)
            .map(|(_, began)| began.clone());

        if let Some(began) = began {
            self.say(began, now);
        }
    }

    pub(super) fn mark_as_primary(&mut self, who: u64) {
        let Some(Deed::Type { key, .. }) = self.deed(who) else {
            return;
        };
        let Some(Field::Plain(field)) = self.fields.get(&key) else {
            return;
        };
        let marked = field.selected_text().map(str::to_owned);

        self.offer_as_primary(marked);
    }

    pub(super) fn offer_as_primary(&mut self, marked: Option<String>) {
        if let Some(marked) = marked {
            self.wish(Wish::CopyPrimary(marked));
        }
    }

    pub(super) fn is_again(&mut self, at: u32, (x, y): (f32, f32)) -> bool {
        let near = AGAIN_AS_NEAR_AS * self.measure_for_the_page().scale;
        let is_again = self.pressed.take().is_some_and(|last| {
            at.wrapping_sub(last.at) < AGAIN_WITHIN && (last.x - x).hypot(last.y - y) < near
        });

        if !is_again {
            self.pressed = Some(Press { at, x, y });
        }

        is_again
    }

    pub fn press(&mut self, button: PointerButton, at: u32, now: Instant) {
        self.gets_back_what_never_left(now);
        self.settle(now);
        self.rests();
        self.hint = None;
        self.striking = None;
        self.names_next = None;
        self.is_stale = true;

        let Some((x, y)) = self.pointed else {
            return;
        };

        if let Some(stepping) = Stepping::by(button)
            && self.steps(stepping, now)
        {
            return;
        }

        if button == PointerButton::Left
            && self.over.is_none()
            && let Some(sides) = self.surface.and_then(|(x, y)| self.edges_at(x, y))
        {
            self.wish(Wish::Resize(sides));
            return;
        }

        let is_on_the_message = !self.is_apart()
            && self.message.as_ref().is_some_and(|message| {
                message
                    .card_above_the_foot(&self.room_for_messages(), &self.measure)
                    .holds(x, y)
            });

        if is_on_the_message {
            self.message = None;
            return;
        }

        let is_on_the_icon = button == PointerButton::Left && self.is_on_the_icon_of_a_program();

        self.is_pressed_with_the_windows_shown((x, y));

        if self.press_what_is_over((x, y), button, at, now) {
            return;
        }

        self.rests_at = None;

        if self.tell_the_app(Input::Pressed((x, y), button), now) {
            return;
        }

        let is_again =
            button == PointerButton::Left && !is_on_the_icon && self.is_again(at, (x, y));

        if let Some(part) = self.part_at() {
            self.press_the_chrome(part, button, is_again, x, now);
        } else if self.is_on_the_panel() {
            self.focused = None;
            self.press_the_panel(button, (x, y), now);
        } else if self.presses_a_tab_at_the_side((x, y), button, now) {
            self.focused = None;
        } else {
            self.press_the_page(button, (x, y), is_again, at, now);
        }
    }

    fn steps(&mut self, stepping: Stepping, now: Instant) -> bool {
        if self.dialog.is_some() || self.is_showing_windows() {
            return true;
        }

        match &self.over {
            None => {
                let means = self.app.stepped(stepping, self.region_below());

                means.is_some_and(|means| {
                    self.say(means, now);
                    true
                })
            }

            Some(Over::Leaf(open))
                if stepping == Stepping::Back && !self.has_a_menu_on_the_leaf() =>
            {
                match self.app.backs_out(open.name) {
                    Some(back) => self.say(back, now),
                    None => self.leave_what_is_raised(),
                }

                true
            }

            Some(Over::Leaf(_) | Over::Menu(_)) => {
                self.leave_what_is_raised();
                true
            }

            Some(Over::Palette(_) | Over::Question(_)) => true,
        }
    }

    fn press_what_is_over(
        &mut self,
        (x, y): (f32, f32),
        button: PointerButton,
        at: u32,
        now: Instant,
    ) -> bool {
        let (room, for_menus) = (self.room, self.room_for_menus());
        let raised_measure = self.measure_for_what_is_raised().clone();
        let is_on_a_side = self.sides_of_the_leaf_at((x, y)).is_some();

        if let Some(Over::Palette(palette)) = &self.over
            && button == PointerButton::Left
            && let Some(Meant::ByTheApp(means)) =
                palette.beside_at(x, y, &room, &self.measure).cloned()
        {
            self.say(means, now);
            return true;
        }

        if button == PointerButton::Left && self.press_what_is_sought((x, y), at) {
            return true;
        }

        if self.is_showing_windows() {
            return self.press_beside_the_windows((x, y), button, now);
        }

        if self.menu_in_use().is_some() && self.presses_a_menu((x, y), now) {
            return true;
        }

        if self.has_a_menu_on_the_leaf() && !for_menus.holds(x, y) {
            self.leave_what_is_raised();
            return true;
        }

        if let Some(menu) = self.menu_in_use() {
            let picked = menu.pressed(x, y, for_menus, &raised_measure);
            let opened_by = self.menu_of;
            let is_beside = matches!(picked, Picked::Left);

            self.take(picked, now);

            return !(is_beside && self.goes_on_to_another_button((x, y), opened_by, now));
        }

        let picked = match &mut self.over {
            None => return false,

            Some(Over::Leaf(open)) => {
                let opened_by = Some(open.who());
                let is_within = is_on_a_side || self.page.view.holds(x, y);

                if is_within {
                    return false;
                }

                self.leave_what_is_raised();

                return !self.goes_on_to_another_button((x, y), opened_by, now);
            }

            Some(Over::Palette(palette)) if button == PointerButton::Left => {
                palette.pressed(x, y, &room, &self.measure)
            }

            Some(Over::Palette(palette)) if button == PointerButton::Middle => {
                if palette.point_at_what_is_typed(x, y, &room, &self.measure) {
                    self.wish(Wish::PastePrimary);
                }

                return true;
            }

            Some(Over::Question(question)) if button == PointerButton::Left => {
                let answer = question.answer_at(x, y, &room, &self.measure);

                self.take_the_answer(answer, now);
                return true;
            }

            Some(_) => return true,
        };

        self.take(picked, now);
        true
    }

    fn goes_on_to_another_button(
        &mut self,
        (x, y): (f32, f32),
        opened_by: Option<u64>,
        now: Instant,
    ) -> bool {
        if !self.is_a_bar() || !self.room.window.holds(x, y) {
            return false;
        }

        self.settle(now);

        self.page
            .at(x, y)
            .is_some_and(|target| !opened_by.is_some_and(|by| self.raises_the_same(by, target.who)))
    }

    pub(super) fn take(&mut self, picked: Picked<Meant<A::Message>>, now: Instant) {
        self.is_stale = true;

        match picked {
            Picked::Taken(Meant::ByTheApp(means)) => {
                self.put_away_what_was_picked_from();
                self.say(means, now);
            }

            Picked::Taken(Meant::TheAbout) => {
                self.put_away_what_was_picked_from();
                self.open_the_about();
                self.take_back(now);
            }

            Picked::Taken(Meant::MoveOut(tab)) => {
                self.put_away_what_was_picked_from();
                self.moves_out(tab);
            }

            Picked::Taken(Meant::MoveTo(tab, window)) => {
                self.put_away_what_was_picked_from();
                self.moves_to(tab, window, now);
            }

            Picked::Taken(Meant::ShowTheTab(tab)) => {
                self.put_away_what_was_picked_from();
                self.ask_for_a_tab(TabAsked::Focus(tab), now);
            }

            Picked::Taken(Meant::ByKeysInTheField(chord)) => {
                self.put_away_what_was_picked_from();
                self.does_in_the_field(chord, now);
            }

            Picked::Left => {
                let was_what_is_shown = matches!(self.over, Some(Over::Palette(_)));

                self.put_away_what_was_picked_from();
                self.menu_of = None;
                self.menu_beside = None;
                self.menu_at = None;
                self.menu_owner_at = None;

                if was_what_is_shown && self.app.place() == Place::Overlay {
                    self.wish(Wish::Close);
                }
            }

            Picked::Taken(Meant::ChooseAWindow(_)) | Picked::Moved | Picked::Nothing => {}
        }
    }

    pub(super) fn take_the_answer(&mut self, answer: Option<Answer>, now: Instant) {
        let Some(answer) = answer else {
            return;
        };

        self.is_stale = true;

        let was_asked = self.over.take();

        let means = match was_asked {
            Some(Over::Question(question)) => question.answered(answer),
            _ => None,
        };

        if let Some(means) = means {
            self.say(means, now);
        } else if self.app.place() == Place::Overlay && self.app.asks_for_a_command_by().is_some() {
            self.wish(Wish::Close);
        }
    }

    fn close_where_it_is_pointed(&mut self, tab: TabId, now: Instant) {
        if let Some(chrome) = &self.chrome {
            self.folds.keeps(chrome, tab);
        }

        self.ask_for_a_tab(TabAsked::Close(tab), now);
    }

    fn scroll_the_tabs(&mut self, by: f32) -> bool {
        self.over.is_none() && self.is_on_the_title_bar() && self.folds.scroll(by)
    }

    pub(super) fn lets_the_tabs_fold_again(&mut self) {
        if !self.is_on_the_title_bar() && self.folds.lets_go() {
            self.is_stale = true;
        }
    }

    fn on_bar_click(&mut self, action: TitleBarClick, now: Instant) {
        match action {
            TitleBarClick::Maximize => self.wish(Wish::Maximize),
            TitleBarClick::Minimize => self.wish(Wish::Minimize),
            TitleBarClick::SendBehind => self.wish(Wish::SendBehind),
            TitleBarClick::StayOnTop => self.wish(Wish::StayOnTop),
            TitleBarClick::Close => self.asks_to_close(now),
            TitleBarClick::Menu => self.wish(Wish::ShowTheMenu),
            TitleBarClick::Nothing => {}
        }
    }

    fn press_the_chrome(
        &mut self,
        part: Part,
        button: PointerButton,
        is_again: bool,
        x: f32,
        now: Instant,
    ) {
        match (part, button) {
            (Part::Empty, PointerButton::Left) if is_again => {
                self.on_bar_click(self.windows.double_click, now);
            }

            (Part::Empty, PointerButton::Left) => self.wish(Wish::Move),

            (Part::Empty, PointerButton::Middle) => {
                self.on_bar_click(self.windows.middle_click, now);
            }

            (Part::Empty, PointerButton::Right) => {
                self.on_bar_click(self.windows.right_click, now);
            }

            (Part::Icon, PointerButton::Left) if self.app.about().is_some() => {
                if !self.has_just_closed_the_menu_of_the_program(now) {
                    self.open_the_menu_of_the_program();
                }
            }

            (Part::AllTabs, PointerButton::Left) => {
                if !self.has_just_closed(super::titlebar::who_of_all_tabs(), now) {
                    self.open_the_list_of_tabs();
                }
            }

            (Part::Icon, PointerButton::Left | PointerButton::Right) => {
                self.wish(Wish::ShowTheMenu);
            }

            (Part::Tab(tab), PointerButton::Left) => {
                let left = self
                    .chrome
                    .as_ref()
                    .and_then(|chrome| chrome.tab_rect(tab))
                    .map_or(x, |rect| rect.x);

                self.holding = Some(Holding::Tab {
                    tab,
                    from: x,
                    aside: x - left,
                    has_moved: false,
                });
                self.ask_for_a_tab(TabAsked::Focus(tab), now);
            }

            (Part::Tab(tab) | Part::CloseTab(tab), PointerButton::Right) => {
                let at = self.pointed.unwrap_or((x, 0.0));

                self.offer_about_a_tab(tab, at, false);
            }

            (Part::OpenTab, PointerButton::Right) => {
                let at = self.pointed.unwrap_or((x, 0.0));

                self.offer_about_a_new_tab(at, false);
            }

            (Part::Tab(tab) | Part::CloseTab(tab), PointerButton::Middle) => {
                self.close_where_it_is_pointed(tab, now);
            }

            (Part::SettingsTab, PointerButton::Left) => {
                self.ask_for_a_tab(TabAsked::OpenTheSettings, now);
            }

            (Part::SettingsTab | Part::LeaveSettings, PointerButton::Middle) => {
                self.ask_for_a_tab(TabAsked::LeaveTheSettings, now);
            }

            (part, PointerButton::Left) => self.holding = Some(Holding::Part(part)),
            _ => {}
        }
    }

    fn press_the_panel(&mut self, button: PointerButton, (x, y): (f32, f32), now: Instant) {
        let pastes = button == PointerButton::Middle
            && self
                .panel
                .as_ref()
                .is_some_and(Panel::is_over_what_is_typed);

        if button != PointerButton::Left && !pastes {
            return;
        }

        let asked = self.with_the_panel(|panel, around| panel.pressed(x, y, around));

        if self.panel.as_ref().is_some_and(Panel::is_sliding) {
            self.holding = Some(Holding::PanelSlider);
            self.steps_at = Some(now + STEPS_AFTER);
        }

        self.do_what_is_asked(asked, now);
        self.with_the_panel(|panel, around| panel.point(Some((x, y)), around));

        if pastes {
            self.wish(Wish::PastePrimary);
        }
    }

    fn press_the_page(
        &mut self,
        button: PointerButton,
        (x, y): (f32, f32),
        is_again: bool,
        at: u32,
        now: Instant,
    ) {
        self.is_led_by_keys = false;
        self.goes_on_from = None;

        if self.is_outside_the_dialog((x, y)) {
            if button == PointerButton::Left {
                self.close_the_dialog(now);
            }

            return;
        }

        if button == PointerButton::Left
            && let Some(sides) = self.sides_of_the_leaf_at((x, y))
        {
            self.take_a_side_of_the_leaf(sides, (x, y), is_again, now);
            return;
        }

        if button == PointerButton::Left && self.take_the_dialog_by_its_bar((x, y), is_again) {
            return;
        }

        if button == PointerButton::Left
            && let Some(target) = self.page.at(x, y)
            && let Deed::Widen(widening) = &target.deed
        {
            let (who, widening) = (target.who, widening.clone());

            self.take_the_grip(who, widening, (x, y), is_again, now);
            return;
        }

        if button == PointerButton::Left && self.take_the_bar((x, y), now) {
            return;
        }

        if button == PointerButton::Middle
            && let Some((who, _)) = self.page.easel_at(x, y)
        {
            self.holding = Some(Holding::Canvas { who, from: (x, y) });
            return;
        }

        let under = self.page.at(x, y);
        let is_without_a_menu = under.is_none_or(|target| target.menu.is_none());

        if button == PointerButton::Right
            && is_without_a_menu
            && self.over.is_none()
            && self.dialog.is_none()
            && self.opens_its_own_menu((x, y), false)
        {
            return;
        }

        let Some(target) = self.page.at(x, y) else {
            if self.app.waits_for_an_answer() {
                if button == PointerButton::Left {
                    self.wish(Wish::Move);
                }

                return;
            }

            if self.app.place() != Place::Lock {
                self.focused = None;
            }

            return;
        };
        let who = target.who;
        let opens = matches!(
            target.deed,
            Deed::OpenTheMenu | Deed::Offer(_) | Deed::Raise(_) | Deed::Spin { .. } | Deed::Peek
        );

        if button == PointerButton::Left && opens && self.has_just_closed(who, now) {
            return;
        }

        let Some(target) = self.page.of(who) else {
            return;
        };

        if button == PointerButton::Middle
            && let Some(another) = target.another.clone()
        {
            self.say(another, now);
            return;
        }

        match (button, &target.deed) {
            (
                _,
                Deed::Pick {
                    list,
                    at,
                    grabs,
                    name,
                },
            ) => {
                let item = (who, *list, *at);
                let grabbed = self.is_grabbed(*list, (*grabs, *name), (x, y));
                let carried = target.shuffled.is_some().then_some(target.rect);
                let is_on_its_name = name.is_some_and(|name| name.holds(x, y));

                if button == PointerButton::Left && is_on_its_name && !is_again {
                    self.may_name_what_is_pressed((*list, *at), now);
                }

                self.press_an_item(item, button, ((x, y), grabbed), is_again, now);

                if let (Some(rect), Some(Holding::Item { .. })) = (carried, self.holding) {
                    self.holding = Some(Holding::Shuffled {
                        who,
                        from: (x, y),
                        aside: (x - rect.x, y - rect.y),
                        place: Some(Shuffle::To(item.2)),
                        has_moved: false,
                    });
                }
            }

            (_, Deed::Picks(_)) => self.press_a_list(who, button, (x, y), now),

            (PointerButton::Left, Deed::Within { means, .. }) => {
                let means = means.clone();

                self.say(means, now);
            }

            (_, Deed::Within { list, at, .. }) => {
                let (list, at) = (*list, *at);

                let row = self.page.item_of(list, at).unwrap_or(who);

                self.press_an_item((row, list, at), button, ((x, y), true), is_again, now);
            }

            (_, Deed::Cells) => self.press_the_cells(who, button, at, now),
            (_, Deed::Edit { .. }) => self.press_an_editor(who, button, (x, y), at, now),

            (PointerButton::Middle, Deed::Preview { closed, .. }) => {
                let closed = closed.clone();

                self.say(closed, now);
            }

            (PointerButton::Right, Deed::Type { .. }) if target.menu.is_none() => {
                self.offer_about_a_field(who, (x, y));
            }

            (PointerButton::Right, _) if target.menu.is_none() => {}

            (PointerButton::Right, _) => {
                self.focused = Some(who);
                self.choose_what_the_menu_is_of(who, now);

                if self.page.holds.contains(&who) {
                    self.open_the_menu_beside(who, false);
                } else {
                    self.open_the_menu(who, (x, y), false);
                }
            }

            (PointerButton::Left, Deed::Repeat(means)) => {
                let means = means.clone();

                self.holding = Some(Holding::Repeat(who));
                self.steps_at = Some(now + STEPS_AFTER);
                self.say(means, now);
            }

            (PointerButton::Left, Deed::Slide { .. }) => {
                self.holding = Some(Holding::Slider { who, tried: None });
                self.slide(who, x, now);
            }

            (PointerButton::Left, Deed::Look(gives)) => {
                if let Some(easel) = self.page.easel_of(who).cloned() {
                    let is_carried = gives.is_some() && !easel.is_larger_than_its_view();

                    if is_again {
                        let seeing = easel.between_fitted_and_whole((x, y));

                        self.goes_to_see(&easel, seeing, now);
                    } else if is_carried {
                        self.holding = Some(Holding::Picture { who, from: (x, y) });
                    } else {
                        self.holding = Some(Holding::Canvas { who, from: (x, y) });
                    }
                }
            }

            (PointerButton::Left, Deed::Stroke { .. }) => {
                self.holding = Some(Holding::Stroke(who));
                self.stroke(who, |across, down| Stroke::Begins { across, down }, now);
            }

            (PointerButton::Left, Deed::Card { .. }) => {
                self.holding = Some(Holding::Swiped {
                    who,
                    from: x,
                    aside: 0.0,
                    has_moved: false,
                    card: target.rect,
                });
            }

            (PointerButton::Left, Deed::Type { .. }) => {
                if is_again {
                    self.double_click_in_a_field(who, x);
                } else {
                    self.press_in_a_field(who, (x, y));
                }

                self.tell_that_a_field_began(who, now);
            }

            (
                PointerButton::Middle,
                Deed::Type {
                    typed: Typed::Plain(_) | Typed::Number { .. },
                    ..
                },
            ) => {
                self.focused = Some(who);
                self.put_the_cursor(who, x, false);
                self.wish(Wish::PastePrimary);
                self.tell_that_a_field_began(who, now);
            }

            (PointerButton::Left, _) if target.shuffled.is_some() => {
                let place = Some(Shuffle::To(self.page.place_in_the_order(
                    who,
                    target.among,
                    (x, y),
                )));

                self.removable = target
                    .among
                    .filter(|among| among.leaves.is_some())
                    .zip(target.shuffled.clone())
                    .map(|(among, carried)| Removable { among, carried });
                self.holding = Some(Holding::Shuffled {
                    who,
                    from: (x, y),
                    aside: (x - target.rect.x, y - target.rect.y),
                    place,
                    has_moved: false,
                });
                self.focused = Some(who);
            }

            (PointerButton::Left, _) => {
                if self.is_typing_in_a_search() {
                    self.goes_on_from = Some(who);
                } else if !self.keeps_the_keys_where_they_are() {
                    self.focused = Some(who);
                }

                self.holding = Some(Holding::Target(who));

                if self.page.holds.contains(&who) {
                    self.holds_at = Some((now + HOLDS_FOR, who));
                }
            }

            _ => {}
        }
    }

    fn open_the_menu_beside(&mut self, who: u64, is_led_by_keys: bool) {
        if let Some(rect) = self.page.of(who).map(|target| target.rect) {
            self.open_the_menu(who, (rect.x, rect.bottom()), is_led_by_keys);

            if let Some(marked) = &mut self.menu_on_the_leaf_of {
                marked.is_outlined = false;
            }

            self.menu_beside = Some(self.beside_what_opens(rect));
        }
    }

    pub(super) fn open_what_is_held(&mut self, now: Instant) {
        let Some((_, who)) = self.holds_at.take_if(|(due, _)| *due <= now) else {
            return;
        };

        if self.holding != Some(Holding::Target(who)) {
            return;
        }

        self.holding = None;

        if self.under().1.is_some_and(|(under, _)| under == who) {
            self.settle(now);
            self.choose_what_the_menu_is_of(who, now);
            self.open_the_menu_beside(who, false);
        }
    }

    pub(super) fn choose_what_the_menu_is_of(&mut self, who: u64, now: Instant) {
        let means = self
            .page
            .of(who)
            .and_then(|target| target.chosen_by_its_menu.clone());

        if let Some(means) = means {
            self.say(means, now);
            self.settle(now);
        }
    }

    pub(super) fn opens_its_own_menu(&mut self, at: (f32, f32), is_led_by_keys: bool) -> bool {
        let Some(menu) = Menu::of(all_by_the_app(self.app.menu()), at) else {
            return false;
        };

        self.begin_to_rise();
        self.focused = None;
        self.menu_of = None;
        self.menu_beside = None;
        self.menu_at = Some(at);
        self.menu_owner_at = None;
        self.menu_takes_the_keys = self.takes_the_keys_now();
        self.over = Some(Over::Menu(if is_led_by_keys {
            menu.led_by_keys()
        } else {
            menu
        }));
        self.is_stale = true;
        true
    }

    pub(super) fn open_the_menu(&mut self, who: u64, at: (f32, f32), is_led_by_keys: bool) {
        if self.page.of(who).is_none_or(|target| target.menu.is_none()) {
            return;
        }

        let was_in_a_leaf = self.has_a_leaf();
        let of_the_leaf = self
            .page
            .of(who)
            .filter(|_| was_in_a_leaf)
            .and_then(|target| Menu::of(all_by_the_app(target.menu.as_ref()?()), at))
            .map(|menu| {
                if is_led_by_keys {
                    menu.led_by_keys()
                } else {
                    menu
                }
            });

        if of_the_leaf.is_some_and(|menu| self.lays_on_the_leaf(&menu)) {
            self.menu_on_the_leaf_of = Some(Marked {
                who,
                is_outlined: true,
            });
            return;
        }

        let ratio = if was_in_a_leaf {
            self.extent.factor() / self.risen_factor()
        } else {
            1.0
        };
        let window_at = (at.0 * ratio, at.1 * ratio);
        let owner_at = (!was_in_a_leaf)
            .then(|| {
                self.page
                    .of(who)
                    .map(|target| (target.rect.x, target.rect.y))
            })
            .flatten();
        let menu = self
            .page
            .of(who)
            .and_then(|target| Menu::of(all_by_the_app(target.menu.as_ref()?()), window_at));

        if was_in_a_leaf {
            self.leave_what_is_raised();
        }

        self.begin_to_rise();
        self.menu_of = (!was_in_a_leaf).then_some(who);
        self.menu_beside = None;
        self.menu_at = Some(window_at);
        self.menu_owner_at = owner_at;
        self.menu_takes_the_keys = self.takes_the_keys_now();
        self.over = menu.map(|menu| {
            Over::Menu(if is_led_by_keys {
                menu.led_by_keys()
            } else {
                menu
            })
        });
        self.is_stale = true;
    }

    fn zoom_a_canvas(&mut self, key: &str, notches: Option<f32>, now: Instant) {
        let Some((_, easel)) = self
            .easels
            .iter()
            .find(|(_, easel)| easel.key == key)
            .cloned()
        else {
            return;
        };
        let middle = (
            easel.view.x + easel.view.width / 2.0,
            easel.view.y + easel.view.height / 2.0,
        );

        let seeing = notches.map_or_else(
            || Seeing::fitted(easel.seeing.size),
            |notches| self.where_it_goes(&easel).zoomed(middle, notches),
        );

        self.goes_to_see(&easel, seeing, now);
    }

    pub(super) fn do_the_looks(&mut self, now: Instant) {
        for (key, looks) in std::mem::take(&mut self.desk.looks) {
            let Some((_, easel)) = self
                .easels
                .iter()
                .find(|(_, easel)| easel.key == key)
                .cloned()
            else {
                self.desk.looks.push((key, looks));
                continue;
            };
            let goal = self.where_it_goes(&easel);
            let middle = (
                easel.view.x + easel.view.width / 2.0,
                easel.view.y + easel.view.height / 2.0,
            );

            let seeing = match looks {
                Looks::As(Look::Closer(notches))
                    if notches < 0.0
                        && goal.is_fitted()
                        && let Some(leaves) = self.page.left_from(&key).cloned() =>
                {
                    self.say(leaves, now);
                    return;
                }

                Looks::As(Look::Closer(notches)) => goal.zoomed(middle, notches),
                Looks::As(Look::Along(along)) => easel.seen_along(along),
                Looks::As(Look::Fitted) => Seeing::fitted(easel.seeing.size),
                Looks::As(Look::PixelByPixel) => easel.at_scale(middle, 1.0),
                Looks::As(Look::Scaled(scale)) => easel.at_scale(middle, scale),

                Looks::Aside {
                    by: (across, down), ..
                } if goal.is_larger_than_its_view() => {
                    goal.panned((across * easel.view.width, down * easel.view.height))
                }

                Looks::Aside { otherwise, .. } => {
                    self.say(otherwise, now);
                    return;
                }
            };

            self.goes_to_see(&easel, seeing, now);
        }
    }

    pub(super) fn looks_at_what_has_just_come(&mut self, now: Instant) -> bool {
        if self.desk.looks.is_empty() {
            return false;
        }

        let asked = self.desk.looks.len();

        self.do_the_looks(now);

        let has_looked = self.desk.looks.len() < asked;

        self.desk.looks.clear();
        has_looked
    }

    pub fn release(&mut self, button: PointerButton, now: Instant) {
        self.settle(now);
        self.is_stale = true;

        if let Some(at) = self.pointed
            && self.menu_in_use().is_some()
        {
            self.lets_go_over_a_menu(at, now);
            return;
        }

        if self.holding.is_none()
            && let Some(at) = self.pointed
            && self.tell_the_app(Input::Released(at, button), now)
        {
            return;
        }

        if self.is_holding_the_cells_by(button) {
            self.let_go_of_the_cells(now);
            return;
        }

        if button == PointerButton::Middle && matches!(self.holding, Some(Holding::Canvas { .. })) {
            self.holding = None;
        }

        if button != PointerButton::Left {
            return;
        }

        self.steps_at = None;
        self.holds_at = None;

        match self.holding.take() {
            Some(Holding::Shuffled {
                who,
                has_moved: true,
                ..
            }) => self.tell_of_the_shuffle(who, Shuffle::LetGo, now),

            Some(Holding::Shuffled { who, .. })
                if let Some(Deed::Pick { list, at, .. }) = self.deed(who) =>
            {
                self.let_go_of_an_item(list, at, now);
            }

            Some(Holding::Target(who) | Holding::Shuffled { who, .. }) => {
                if self.under().1.is_some_and(|(under, _)| under == who) {
                    self.do_the_deed(who, now);
                }
            }

            Some(Holding::Part(part)) if self.part_at() == Some(part) => match part {
                Part::Close => self.asks_to_close(now),
                Part::Minimize => self.wish(Wish::Minimize),
                Part::Maximize => self.wish(Wish::Maximize),
                Part::Settings => self.ask_for_a_tab(TabAsked::OpenTheSettings, now),
                Part::LeaveSettings => self.ask_for_a_tab(TabAsked::LeaveTheSettings, now),
                Part::OpenTab => self.ask_for_a_tab(TabAsked::Open, now),
                Part::CloseTab(tab) => self.close_where_it_is_pointed(tab, now),
                _ => {}
            },

            Some(Holding::Swiped {
                who,
                aside,
                has_moved: true,
                ..
            }) => {
                if let Some(Deed::Card {
                    dismissed, width, ..
                }) = self.deed(who)
                    && aside.abs() > width / 3.0
                {
                    self.say(dismissed, now);
                }
            }

            Some(Holding::Swiped { who, .. }) => {
                if self.under().1.is_some_and(|(under, _)| under == who) {
                    self.do_the_deed(who, now);
                }
            }

            Some(Holding::Item { list, at, .. }) => self.let_go_of_an_item(list, at, now),
            Some(Holding::Band(band)) => self.let_go_of_a_band(band, now),

            Some(Holding::Widen {
                who, began, wide, ..
            }) if wide != began => self.tell_the_width(who, wide, now),

            Some(Holding::Stretched(held)) => self.let_go_of_the_leaf(held, now),
            Some(Holding::Text { who, .. }) => self.let_go_of_the_text(who),

            Some(Holding::Chosen { who, place, .. }) => {
                self.let_go_of_what_was_chosen(who, place, now)
            }

            Some(Holding::Letters(who)) => self.mark_as_primary(who),
            Some(Holding::Lifted { who, .. }) => self.let_go_in_a_field(who),
            Some(Holding::Sought) => self.mark_what_is_sought_as_primary(),

            Some(Holding::Stroke(who)) => {
                if let Some(Deed::Stroke { said, .. }) = self.deed(who) {
                    self.say(said(Stroke::Ends), now);
                }
            }

            Some(Holding::Slider {
                who,
                tried: Some(value),
            }) => {
                self.is_stale = true;

                if let Some(Deed::Slide { number, slid, .. }) = self.deed(who)
                    && value != number.value
                {
                    self.say(slid(value), now);
                }
            }

            Some(Holding::PanelSlider) => {
                let asked = self.with_the_panel(Panel::let_go);

                self.do_what_is_asked(asked, now);
            }

            _ => {}
        }
    }

    pub(super) fn do_the_deed(&mut self, who: u64, now: Instant) {
        const TICKED_FOR: Duration = Duration::from_millis(1400);

        if self.page.ticks.contains(&who) {
            self.copied = Some((who, now + TICKED_FOR));
            self.is_stale = true;
        }

        match self.deed(who) {
            Some(
                Deed::Say(means)
                | Deed::Within { means, .. }
                | Deed::Repeat(means)
                | Deed::Preview { brought: means, .. }
                | Deed::Card {
                    pressed: Some(means),
                    ..
                },
            ) => self.say(means, now),

            Some(Deed::Peek) => self.show_the_windows_of(who, true, now),

            Some(Deed::OpenTheMenu) => self.open_the_menu_beside(who, self.is_led_by_keys),
            Some(Deed::OpenATab) => self.ask_for_a_tab(TabAsked::Open, now),
            Some(Deed::Zoom { key, notches }) => self.zoom_a_canvas(&key, notches, now),

            Some(Deed::Offer(offers)) => self.open_the_list(who, &offers),

            Some(Deed::Strike(_)) => self.striking = Some(who),

            Some(Deed::Copy(text)) => self.wish(Wish::Copy(text)),

            Some(Deed::LeaveTheAbout) => self.leave_the_about(now),
            Some(Deed::LeaveTheLeaf) => self.back_out_of_the_leaf_apart(now),
            Some(Deed::Answer(answer)) => self.answer_the_question(answer, now),

            Some(Deed::Raise(leaf) | Deed::Spin { leaf, .. }) => {
                if let Some(rect) = self.page.of(who).map(|target| target.rect) {
                    self.raise_a_leaf(leaf, who, Some(self.beside_a_leaf(leaf, rect)));
                }
            }

            Some(Deed::Days {
                days,
                parts,
                picked,
                entered,
                ..
            }) => {
                let pressed = self
                    .pointed
                    .and_then(|(x, y)| parts.iter().position(|part| part.holds(x, y)));

                if let Some(day) = pressed.and_then(|at| days.get(at)) {
                    self.say(picked(*day), now);

                    if let Some(entered) = entered {
                        self.say(entered, now);
                    }
                }
            }

            Some(Deed::Choose {
                means,
                chosen,
                parts,
            }) => {
                let picked = self
                    .pointed
                    .and_then(|(x, y)| parts.iter().position(|part| part.holds(x, y)));

                if let Some(picked) = picked.filter(|picked| Some(*picked) != chosen) {
                    self.say(means[picked].clone(), now);
                }
            }

            _ => {}
        }
    }

    pub(super) fn step_on(&mut self, now: Instant) {
        if self.steps_at.is_none_or(|due| due > now) {
            return;
        }

        if let Some(Holding::Repeat(who)) = self.holding {
            self.repeat(who, now);
            return;
        }

        let has_stepped = self.with_the_panel(Panel::step_on) == Some(true);

        self.steps_at = has_stepped.then_some(now + STEPS_EVERY);
        self.is_stale |= has_stepped;
    }

    fn repeat(&mut self, who: u64, now: Instant) {
        self.settle(now);
        self.steps_at = Some(now + REPEATS_EVERY);

        if self.under().1.is_some_and(|(under, _)| under == who)
            && let Some(Deed::Repeat(means)) = self.deed(who)
        {
            self.say(means, now);
        }
    }

    pub const fn pointed_at(&self) -> Option<(f32, f32)> {
        self.pointed
    }

    pub fn shape(&self) -> PointerShape {
        let (Some((x, y)), Some((inner_x, inner_y))) = (self.surface, self.pointed) else {
            return PointerShape::Arrow;
        };

        if self.is_covered() {
            return PointerShape::Arrow;
        }

        let widens = |is_stacked| {
            let name = if is_stacked {
                "row-resize"
            } else {
                "col-resize"
            };

            PointerShape::named(name).unwrap_or(PointerShape::Arrow)
        };

        if matches!(self.holding, Some(Holding::Dialog { .. })) {
            return PointerShape::Arrow;
        }

        if let Some(Holding::Widen { is_stacked, .. }) = self.holding {
            return widens(is_stacked);
        }

        if let Some(sides) = self
            .stretched()
            .map(|held| held.sides)
            .or_else(|| self.sides_of_the_leaf_at((inner_x, inner_y)))
        {
            return PointerShape::Resize(sides);
        }

        if !self.has_a_leaf() {
            if let Some(sides) = self.edges_at(x, y) {
                return PointerShape::Resize(sides);
            }

            if self.is_on_the_panel() {
                return match &self.panel {
                    Some(panel) if panel.is_over_what_is_typed() => PointerShape::Text,
                    _ => PointerShape::Arrow,
                };
            }
        }

        let Some(target) = self.page.at(inner_x, inner_y) else {
            return PointerShape::Arrow;
        };

        match target.deed {
            Deed::Type { .. } => PointerShape::Text,
            Deed::Widen(ref widening) => widens(widening.is_stacked),

            Deed::Edit { .. } if self.is_over_the_text_of_an_editor((inner_x, inner_y)) => {
                PointerShape::Text
            }

            Deed::Cells => self
                .pointer_over_the_cells(target.who)
                .and_then(PointerShape::named)
                .unwrap_or(PointerShape::Arrow),

            Deed::Stroke { .. } => {
                PointerShape::named(self.app.pointer()).unwrap_or(PointerShape::Arrow)
            }

            _ if target.is_a_link => PointerShape::Hand,
            _ => PointerShape::Arrow,
        }
    }

    pub fn pointed_in_the_window(&self) -> Option<(i32, i32)> {
        let (x, y) = self.surface?;
        let margins = self.extent.margins();

        Some((
            x as i32 - margins.left as i32,
            y as i32 - margins.top as i32,
        ))
    }

    pub fn is_dragged_by_a_finger(&self) -> bool {
        let Some((x, y)) = self.pointed else {
            return false;
        };

        if self.is_covered() {
            return false;
        }

        if self.is_apart() && self.is_on_the_bar_of_the_dialog((x, y)) {
            return true;
        }

        if self.app.place().shows_cards()
            && self
                .page
                .at(x, y)
                .is_some_and(|target| matches!(target.deed, Deed::Card { .. }))
        {
            return true;
        }

        if !self.has_a_leaf() {
            let is_on_an_edge = self
                .surface
                .is_some_and(|(x, y)| self.edges_at(x, y).is_some());

            if is_on_an_edge || self.part_at().is_some() || self.is_on_a_bar_of_an_editor((x, y)) {
                return true;
            }

            if self.is_on_the_panel() {
                return self
                    .app
                    .book()
                    .zip(self.panel.as_ref())
                    .is_some_and(|(book, panel)| {
                        panel.is_a_slider_at(
                            x,
                            y,
                            &vde_widgets::Around {
                                room: self.room,
                                book,
                                measure: &self.measure,
                            },
                        )
                    });
            }
        }

        self.page.at(x, y).is_some_and(|target| {
            matches!(
                target.deed,
                Deed::Slide { .. } | Deed::Stroke { .. } | Deed::Widen(_)
            )
        })
    }
}

fn is_off_toward(card: Rect, (x, y): (f32, f32), toward: Edge, by: f32) -> bool {
    let is_below = y > card.bottom() + by;

    match toward {
        Edge::Top => y < card.y - by,
        Edge::Bottom => is_below,
        Edge::Left => x < card.x - by || is_below,
        Edge::Right => x > card.right() + by || is_below,
    }
}
