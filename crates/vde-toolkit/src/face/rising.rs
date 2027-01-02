use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use vde_core::{Edge, Rgb};
use vde_wayland::Along;
use vde_widgets::{
    Along::Both, Coming, Entrance, Glider, Ink, Measure, Menu, Moving, Rect, Size, Sketch, TabId,
    Tint, keys_in_short, named,
};

use super::{Face, Meant, Over, typing::MARGIN};
use crate::{
    app::{App, Place},
    element::{Element, Leaf},
    launched::{Joined, Reaches, StandsAt},
    page::{Deed, Look, Marked, Page, around_of, ground_of_cards},
    previews::Arranged,
};

const AROUND_A_LEAF: f32 = 14.0;
const AWAY: f32 = 6.0;
const TELLS_AFTER: Duration = Duration::from_millis(450);
const AGAIN_WITHIN: Duration = Duration::from_millis(200);
const BEFORE_THE_CHORD: f32 = 12.0;
const BESIDE_A_HINT: f32 = 9.0;
const ABOVE_A_HINT: f32 = 5.0;
const WIDEST_HINT: f32 = 300.0;
const MOST_LINES_OF_A_HINT: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rise {
    pub number: u64,
    pub card: Rect,
    pub along: Along,
    pub beside: Option<(Rect, Edge)>,
    pub at: Option<(f32, f32)>,
    pub takes_the_keys: bool,
}

#[derive(Clone, Debug)]
pub struct Open<M> {
    pub name: &'static str,
    pub leaf: Leaf<M>,
    pub(super) beside: Option<Rect>,
    who: u64,
    focused: Option<u64>,
    scrolled: f32,
    takes_the_keys: bool,
    menu: Option<Menu<Meant<M>>>,
    pub(super) called: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hint {
    who: u64,
    text: String,
    beside: Rect,
    since: Instant,
    is_shown: bool,
    is_within_a_leaf: bool,
}

impl Hint {
    const fn rises(&self) -> bool {
        self.is_shown && !self.is_within_a_leaf
    }
}

impl<M> Open<M> {
    pub const fn scrolled_below(&self) -> f32 {
        self.scrolled
    }

    pub(super) const fn is_of_windows(&self) -> bool {
        self.windows().is_some()
    }

    pub(super) const fn windows(&self) -> Option<&Arranged<M>> {
        match &self.leaf.view {
            Element::Previews(arranged) => Some(arranged),
            _ => None,
        }
    }

    pub(super) const fn windows_to_arrange(&mut self) -> Option<&mut Arranged<M>> {
        match &mut self.leaf.view {
            Element::Previews(arranged) => Some(arranged),
            _ => None,
        }
    }

    pub(super) const fn menu(&self) -> Option<&Menu<Meant<M>>> {
        self.menu.as_ref()
    }

    pub(super) const fn who(&self) -> u64 {
        self.who
    }

    pub(super) const fn takes_the_keys(&self) -> bool {
        self.takes_the_keys
    }

    pub(super) const fn turns_to(&mut self, who: u64, beside: Rect) {
        self.who = who;
        self.beside = Some(beside);
    }
}

impl<A: App> Face<A> {
    pub fn to_raise(&self) -> Option<Rise> {
        if !self.raises_menus {
            return None;
        }

        let rise = |card, beside: Option<(Rect, Edge)>, at, takes_the_keys| Rise {
            number: self.menus,
            card,
            along: beside.map_or(Along::Middle, |(beside, _)| self.along(beside)),
            beside,
            at,
            takes_the_keys,
        };
        let away = self.away_from_the_edge();

        match (&self.over, &self.hint) {
            (Some(Over::Menu(menu)), _) => Some(rise(
                menu.card(
                    Self::unconstrained_room(),
                    self.measure_for_what_is_raised(),
                ),
                self.menu_beside
                    .map(|beside| (beside, self.edge_of_a_menu(beside))),
                self.menu_at.filter(|_| self.menu_beside.is_none()),
                self.menu_takes_the_keys,
            )),

            (Some(Over::Leaf(open)), _) => {
                let is_over_the_page = open
                    .beside
                    .is_some_and(|beside| self.gap_above(beside).is_some());

                let risen = rise(
                    self.card_of(open),
                    open.beside.map(|beside| {
                        let edge = if is_over_the_page || self.app.leaf_opens_above(open.name) {
                            Edge::Top
                        } else {
                            away
                        };

                        (beside, edge)
                    }),
                    None,
                    open.takes_the_keys,
                );

                Some(Rise {
                    along: if is_over_the_page {
                        Along::Middle
                    } else {
                        risen.along
                    },
                    ..risen
                })
            }

            (None, Some(hint)) if hint.rises() => Some(Rise {
                along: Along::Middle,
                ..rise(
                    self.card_of_a_hint(&hint.text),
                    Some((self.beside(hint.beside), away)),
                    None,
                    false,
                )
            }),
            _ => None,
        }
    }

    pub(super) fn takes_the_keys_now(&self) -> bool {
        !self.is_taking_posted
            || self.desk.is_answering_a_press()
            || self.app.place() != Place::Window
    }

    pub(super) fn follow_raised_owner(&mut self, page: Option<&Page<A::Message>>) -> bool {
        if let Some(Over::Leaf(open)) = &mut self.over {
            if open.beside.is_some() {
                let (who, name) = (open.who, open.name);

                let found = page.and_then(|page| {
                    page.visible_of(who)
                        .map(|rect| (who, rect))
                        .or_else(|| page.visible_raising(name))
                });

                if let Some((who, rect)) = found {
                    let beside = self.beside_a_leaf(name, rect);

                    if let Some(Over::Leaf(open)) = &mut self.over {
                        open.who = who;
                        open.beside = Some(beside);
                    }
                } else {
                    self.leave_what_is_raised();
                    return true;
                }
            }

            return false;
        }

        if matches!(self.over, Some(Over::Menu(_)))
            && let Some(who) = self.menu_of
        {
            if let Some(rect) = page.and_then(|page| page.visible_of(who)) {
                if self.menu_beside.is_some() {
                    self.menu_beside = Some(self.beside_what_opens(rect));
                } else if let (Some(at), Some(owner_at)) =
                    (&mut self.menu_at, &mut self.menu_owner_at)
                {
                    at.0 += rect.x - owner_at.0;
                    at.1 += rect.y - owner_at.1;
                    *owner_at = (rect.x, rect.y);
                }
            } else {
                self.leave_what_is_raised();
                return true;
            }

            return false;
        }

        if let Some(hint) = &mut self.hint {
            if let Some(rect) = page.and_then(|page| page.visible_of(hint.who)) {
                hint.beside = rect;
            } else {
                self.hint = None;
                self.clear_risen_scale();
            }
        }

        false
    }

    pub fn is_put(&mut self, card: Rect) {
        self.is_given_room();

        if self.put != Some(card) {
            self.put = Some(card);
            self.is_stale = true;
            self.is_risen_unseen = true;
        }
    }

    pub fn has_what_is_raised_taken_away(&mut self, now: Instant) {
        self.desk.is_taken_away = true;
        self.close_what_is_raised(now);
        self.desk.is_taken_away = false;
    }

    pub fn close_what_is_raised(&mut self, now: Instant) {
        let was_of = match &self.over {
            Some(Over::Menu(_)) => self.menu_of,
            Some(Over::Leaf(open)) => Some(open.who),
            _ => None,
        };

        self.has_closed = was_of.map(|who| (who, now));
        self.hint = None;

        if self.is_showing_windows() {
            self.peeking.has_closed(now);
        }

        self.leave_what_is_raised();
    }

    pub(super) fn leave_what_is_raised(&mut self) {
        self.forget_the_submenus();

        if let Some(over) = self
            .over
            .take_if(|over| matches!(over, Over::Menu(_) | Over::Leaf(_)))
        {
            if let Over::Leaf(open) = over {
                self.focused = open.focused;
                self.scrolled = open.scrolled;
                self.forgets_what_was_there();
                self.forget_the_regions_of_the_leaf();
                self.fields.retain(|_, field| !field.is_secret());
                self.composing.clear();
                self.app.leaf_turned(open.name, false, &mut self.desk);
                self.view = super::view_of(&self.app);
            }

            self.menu_of = None;
            self.menu_beside = None;
            self.menu_at = None;
            self.menu_owner_at = None;
            self.clear_risen_scale();
            self.is_stale = true;
        }
    }

    fn note_the_regions_of_the_leaf(&mut self) {
        for region in &self.page.regions {
            if !self.regions_of_the_leaf.contains(&region.key) {
                self.regions_of_the_leaf.push(region.key.clone());
            }
        }
    }

    fn forget_the_regions_of_the_leaf(&mut self) {
        for key in self.regions_of_the_leaf.drain(..) {
            self.regions.remove(&key);
            self.ends.remove(&key);
        }
    }

    pub(super) fn has_just_closed(&mut self, who: u64, now: Instant) -> bool {
        self.has_closed.take().is_some_and(|(closed, at)| {
            self.raises_the_same(closed, who) && now.saturating_duration_since(at) < AGAIN_WITHIN
        })
    }

    pub(super) fn raises_the_same(&self, one: u64, other: u64) -> bool {
        let leaf_of = |who| match self.page.of(who).map(|target| &target.deed) {
            Some(Deed::Raise(leaf)) => Some(*leaf),
            _ => None,
        };

        one == other || leaf_of(one).is_some_and(|leaf| leaf_of(other) == Some(leaf))
    }

    pub(super) fn begin_to_rise(&mut self) {
        self.menus += 1;
        self.forget_the_submenus();
        self.menu_of_the_tab = None;
        self.clear_risen_scale();
        self.hint = None;
        self.is_stale = true;
    }

    pub(super) fn raise_a_leaf(&mut self, name: &'static str, who: u64, beside: Option<Rect>) {
        let takes_the_keys = self.takes_the_keys_now();

        self.raise_a_leaf_with(name, who, beside, takes_the_keys);
    }

    pub(super) fn raise_a_leaf_with(
        &mut self,
        name: &'static str,
        who: u64,
        beside: Option<Rect>,
        takes_the_keys: bool,
    ) {
        let called = self.page.spoken_name_of(who);

        self.leave_what_is_raised();

        self.app.leaf_turned(name, true, &mut self.desk);
        self.view = super::view_of(&self.app);

        let Some(leaf) = self.app.leaf(name) else {
            self.app.leaf_turned(name, false, &mut self.desk);
            self.view = super::view_of(&self.app);
            self.is_stale = true;
            return;
        };

        self.begin_to_rise();
        self.menu_beside = None;
        self.over = Some(Over::Leaf(Box::new(Open {
            name,
            leaf,
            who,
            beside,
            focused: self.focused.take(),
            scrolled: std::mem::take(&mut self.scrolled),
            takes_the_keys,
            menu: None,
            called,
        })));
        self.forgets_what_was_there();
        self.rests();
    }

    pub(super) fn raise_what_is_wished(&mut self) {
        let Some(leaf) = self.desk.raises.take() else {
            return;
        };

        if matches!(&self.over, Some(Over::Leaf(open)) if open.name == leaf) {
            self.leave_what_is_raised();
            return;
        }

        let from = self
            .page
            .targets
            .iter()
            .find(|target| matches!(target.deed, Deed::Raise(name) if name == leaf))
            .map(|target| (target.who, target.rect));

        match from {
            Some((who, rect)) => {
                let rect = self.scrolled_into_sight(who, rect);

                self.raise_a_leaf(leaf, who, Some(self.beside_a_leaf(leaf, rect)));
            }

            None if self.stands_dialogs_apart && !self.app.is_a_list(leaf) => {
                self.stand_a_leaf_apart(leaf);
            }

            None if self.app.place() == Place::Window => self.raise_a_leaf(leaf, 0, None),
            None => {}
        }
    }

    fn scrolled_into_sight(&mut self, who: u64, rect: Rect) -> Rect {
        if self.page.visible_of(who).is_some() {
            return rect;
        }

        let before = self
            .page
            .region_of(who)
            .map_or(self.scrolled, |region| region.scrolled);
        let margin = self.measure_for_the_page().of(MARGIN);
        let wanted = self.page.scrolled_to(who, rect, margin);

        if !self.brings_to(who) {
            return rect;
        }

        self.is_stale = true;
        rect.moved(0.0, before - wanted)
    }

    pub(super) fn turn_the_leaf_over(&mut self, now: Instant) {
        if self
            .leaf_apart
            .is_some_and(|name| self.app.leaf(name).is_none())
        {
            self.leave_the_leaf_apart();
        }

        let Some(Over::Leaf(open)) = &mut self.over else {
            return;
        };

        match self.app.leaf(open.name) {
            Some(leaf) => {
                let former = std::mem::replace(&mut open.leaf, leaf);

                self.is_risen_unseen = true;
                self.arrange_the_windows_as_before(&former, now);
            }

            None => self.leave_what_is_raised(),
        }
    }

    pub const fn has_a_leaf(&self) -> bool {
        matches!(self.over, Some(Over::Leaf(_)))
    }

    pub fn glides_as_it_is_raised(&self) -> bool {
        !self.is_still
            && !self.only_fades
            && self.stretched().is_none()
            && matches!(&self.over, Some(Over::Leaf(open)) if !open.is_of_windows())
    }

    pub(super) const fn is_covered(&self) -> bool {
        self.over.is_some() && (!self.has_a_leaf() || self.has_a_menu_on_the_leaf())
    }

    pub(super) const fn has_a_menu_on_the_leaf(&self) -> bool {
        matches!(&self.over, Some(Over::Leaf(open)) if open.menu.is_some())
    }

    pub(super) const fn menu_in_use(&mut self) -> Option<&mut Menu<Meant<A::Message>>> {
        match &mut self.over {
            Some(Over::Menu(menu)) => Some(menu),
            Some(Over::Leaf(open)) => open.menu.as_mut(),
            _ => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn menu_texts(&mut self) -> Vec<String> {
        self.menu_in_use()
            .map(|menu| menu.texts().map(str::to_owned).collect())
            .unwrap_or_default()
    }

    pub(super) fn lays_on_the_leaf(&mut self, menu: &Menu<Meant<A::Message>>) -> bool {
        let Some(Over::Leaf(open)) = &self.over else {
            return false;
        };
        let measure = self.measure_for_what_is_raised();
        let room = self.shown_card_of(open);

        let wanted =
            Menu::<A::Message>::window_for(menu.card(Self::unconstrained_room(), measure), measure);
        let fits = wanted.width <= room.width && wanted.height <= room.height;

        if !fits || open.is_of_windows() {
            return false;
        }

        if let Some(Over::Leaf(open)) = &mut self.over {
            open.menu = Some(menu.clone());
        }

        self.forget_the_submenus();
        self.menu_on_the_leaf_of = None;
        self.hint = None;
        self.is_stale = true;
        true
    }

    pub(super) fn marked(&self) -> Option<Marked> {
        let who = self
            .menu_of
            .filter(|_| matches!(self.over, Some(Over::Menu(_))))?;

        Some(Marked {
            who,
            is_outlined: self.menu_beside.is_none(),
        })
    }

    pub(super) fn marked_on_the_leaf(&self) -> Option<Marked> {
        self.menu_on_the_leaf_of
            .filter(|_| self.has_a_menu_on_the_leaf())
    }

    pub(super) fn tab_with_its_menu(&self) -> Option<TabId> {
        self.menu_of_the_tab
            .filter(|_| matches!(self.over, Some(Over::Menu(_))))
    }

    pub(super) fn put_away_what_was_picked_from(&mut self) {
        self.forget_the_submenus();

        if let Some(Over::Leaf(open)) = &mut self.over
            && open.menu.take().is_some()
        {
            return;
        }

        self.over = None;
        self.clear_risen_scale();
    }

    pub(super) fn view_in_use(&self) -> &Element<A::Message> {
        match &self.over {
            Some(Over::Leaf(open)) => &open.leaf.view,
            _ => &self.view,
        }
    }

    pub(super) const fn unconstrained_room() -> Rect {
        const FAR: f32 = 1e5;

        Rect::new(-FAR, -FAR, 2.0 * FAR, 2.0 * FAR)
    }

    pub(super) fn room_for_menus(&self) -> Rect {
        if let Some(Over::Leaf(open)) = &self.over
            && open.menu.is_some()
        {
            return self.shown_card_of(open);
        }

        match self.put {
            Some(card) => Menu::<A::Message>::window_for(card, self.measure_for_what_is_raised()),
            None if self.raises_menus => Self::unconstrained_room(),
            None => self.room.window,
        }
    }

    pub(super) fn hint_at(&mut self, now: Instant) {
        let is_within_a_leaf = self.has_a_leaf();
        let can_be_told = match &self.over {
            Some(Over::Leaf(open)) => !open.is_of_windows() && open.menu.is_none(),
            over => over.is_none(),
        };
        let under = self
            .pointed
            .filter(|_| can_be_told && self.holding.is_none())
            .and_then(|(x, y)| {
                if let Some(target) = self.page.at(x, y) {
                    if target.peek.is_some() {
                        return None;
                    }

                    if let Some(told) = &target.told {
                        return Some((target.who, told.clone(), target.rect));
                    }

                    return self
                        .page
                        .hint_at(x, y)
                        .filter(|hint| hint.region == target.region)
                        .map(|hint| (hint.who, hint.words.clone(), hint.place));
                }

                self.page
                    .hint_at(x, y)
                    .map(|hint| (hint.who, hint.words.clone(), hint.place))
            });
        let was_shown = self
            .hint
            .as_ref()
            .is_some_and(|hint| hint.is_shown && hint.is_within_a_leaf == is_within_a_leaf);

        match under {
            Some((who, text, _))
                if self
                    .hint
                    .as_ref()
                    .is_some_and(|hint| hint.who == who && hint.text == text) => {}

            Some((who, text, beside)) if !text.is_empty() => {
                if was_shown {
                    self.is_stale = true;
                }

                if was_shown && !is_within_a_leaf {
                    self.menus += 1;
                    self.clear_risen_scale();
                }

                self.hint = Some(Hint {
                    who,
                    text,
                    beside,
                    since: now,
                    is_shown: was_shown,
                    is_within_a_leaf,
                });
            }

            _ => {
                if was_shown && !is_within_a_leaf {
                    self.clear_risen_scale();
                }

                self.is_stale |= was_shown && is_within_a_leaf;
                self.hint = None;
            }
        }
    }

    pub(super) fn hint_due(&self) -> Option<Instant> {
        self.hint
            .as_ref()
            .filter(|hint| !hint.is_shown)
            .map(|hint| hint.since + TELLS_AFTER)
    }

    pub(super) fn show_the_hint(&mut self, now: Instant) {
        if self.hint_due().is_some_and(|due| due <= now) {
            self.is_stale = true;

            if let Some(hint) = &mut self.hint {
                hint.is_shown = true;
            }

            if self.hint.as_ref().is_some_and(Hint::rises) {
                self.menus += 1;
                self.clear_risen_scale();
                self.menu_beside = None;
            }
        }
    }

    pub(super) fn beside_a_leaf(&self, name: &str, target: Rect) -> Rect {
        let room = self.room.window;
        let is_upright = matches!(
            self.app.place(),
            Place::Panel {
                edge: Edge::Left | Edge::Right,
                ..
            }
        );

        let along = match (self.app.stands_at(name), is_upright) {
            (StandsAt::ItsButton, _) => target,
            (StandsAt::TheMiddle, _) => room,
            (StandsAt::TheStart, false) => Rect { width: 2.0, ..room },
            (StandsAt::TheStart, true) => Rect {
                height: 2.0,
                ..room
            },
            (StandsAt::TheEnd, false) => Rect {
                x: room.right() - 2.0,
                width: 2.0,
                ..room
            },
            (StandsAt::TheEnd, true) => Rect {
                y: room.bottom() - 2.0,
                height: 2.0,
                ..room
            },
        };
        let gap = if self.is_joined(name) {
            0.0
        } else {
            self.gap_above(target).unwrap_or(AWAY)
        };

        self.beside_by(along, self.measure.of(gap))
    }

    fn is_joined(&self, name: &str) -> bool {
        self.app.grows_out_of_the_bar(name)
            && matches!(self.app.place(), Place::Panel { .. })
            && !self.is_afloat()
    }

    fn joined(&self, name: &str, card: Rect) -> Option<Joined> {
        const NEAR: f32 = 1.0;

        let Place::Panel { edge, .. } = self.app.place() else {
            return None;
        };

        if !self.is_joined(name) {
            return None;
        }

        let ratio = self.risen_factor() / self.extent.factor();
        let room = self.room.window;
        let only = Joined::to(edge);
        let is_upright = matches!(edge, Edge::Left | Edge::Right);

        let (starts, ends) = if is_upright {
            (
                card.y <= room.y * ratio + NEAR,
                card.bottom() >= room.bottom() * ratio - NEAR,
            )
        } else {
            (
                card.x <= room.x * ratio + NEAR,
                card.right() >= room.right() * ratio - NEAR,
            )
        };

        let reaches = if is_upright {
            Reaches {
                top: starts,
                bottom: ends,
                ..only.reaches
            }
        } else {
            Reaches {
                left: starts,
                right: ends,
                ..only.reaches
            }
        };

        Some(Joined { reaches, ..only })
    }

    pub(super) fn raises_out_of_the_bar(&self) -> bool {
        matches!(&self.over, Some(Over::Leaf(open)) if self.app.grows_out_of_the_bar(open.name))
    }

    pub(super) fn left_of_the_line(&self, line: Rect) -> Vec<Rect> {
        let covered = match (&self.over, self.put) {
            (Some(Over::Leaf(open)), Some(put)) if self.is_joined(open.name) => {
                let ratio = self.extent.factor() / self.risen_factor();
                let card = self.card_within(open, put, self.card_of(open));

                Rect::new(
                    (card.x * ratio).round(),
                    (card.y * ratio).round(),
                    (card.width * ratio).round(),
                    (card.height * ratio).round(),
                )
            }

            _ => return vec![line],
        };

        let parts = if line.width >= line.height {
            [
                Rect {
                    width: covered.x - line.x,
                    ..line
                },
                Rect {
                    x: covered.right(),
                    width: line.right() - covered.right(),
                    ..line
                },
            ]
        } else {
            [
                Rect {
                    height: covered.y - line.y,
                    ..line
                },
                Rect {
                    y: covered.bottom(),
                    height: line.bottom() - covered.bottom(),
                    ..line
                },
            ]
        };

        parts
            .into_iter()
            .filter(|part| part.width > 0.0 && part.height > 0.0)
            .collect()
    }

    pub(super) fn beside(&self, target: Rect) -> Rect {
        self.beside_by(target, self.measure.of(AWAY))
    }

    pub(super) fn beside_what_opens(&self, target: Rect) -> Rect {
        let gap = self.gap_above(target).unwrap_or(AWAY);

        self.beside_by(target, self.measure.of(gap))
    }

    fn gap_above(&self, target: Rect) -> Option<f32> {
        let room = self.room.window;
        let is_low = target.y + target.height / 2.0 > room.y + room.height / 2.0;

        self.app
            .opens_above()
            .filter(|_| is_low && self.app.place() == Place::Window)
    }

    fn edge_of_a_menu(&self, beside: Rect) -> Edge {
        if self.gap_above(beside).is_some() {
            Edge::Top
        } else {
            self.away_from_the_edge()
        }
    }

    fn beside_by(&self, target: Rect, gap: f32) -> Rect {
        let room = self.room.window;

        match self.app.place() {
            Place::Panel {
                edge: Edge::Top | Edge::Bottom,
                ..
            } => Rect::new(
                target.x,
                room.y - gap,
                target.width,
                room.height + 2.0 * gap,
            ),
            Place::Panel { .. } => Rect::new(
                room.x - gap,
                target.y,
                room.width + 2.0 * gap,
                target.height,
            ),
            _ => Rect::new(
                target.x,
                target.y - gap,
                target.width,
                target.height + 2.0 * gap,
            ),
        }
    }

    fn along(&self, beside: Rect) -> Along {
        let room = self.room.window;

        if self.app.place() != Place::Window {
            Along::Middle
        } else if beside.x + beside.width / 2.0 > room.x + room.width / 2.0 {
            Along::End
        } else {
            Along::Start
        }
    }

    fn away_from_the_edge(&self) -> Edge {
        match self.app.place() {
            Place::Panel { edge, .. } => match edge {
                Edge::Bottom => Edge::Top,
                Edge::Top => Edge::Bottom,
                Edge::Left => Edge::Right,
                Edge::Right => Edge::Left,
            },
            _ => Edge::Bottom,
        }
    }

    fn around_a_leaf(&self, name: &str) -> (f32, f32) {
        const AROUND_A_LIST: f32 = 5.0;
        const AROUND_CARDS: (f32, f32) = (10.0, 9.0);

        if self.app.is_of_cards(name) {
            return AROUND_CARDS;
        }

        let around = if self.app.is_a_list(name) {
            AROUND_A_LIST
        } else {
            AROUND_A_LEAF
        };

        (around, around)
    }

    fn card_of(&self, open: &Open<A::Message>) -> Rect {
        let around = around_of(&open.leaf.view, self.around_a_leaf(open.name));
        let measure = self.measure_for_what_is_raised();
        let width = measure.of(open.leaf.wide).round();
        let tallest = measure.of(open.leaf.tallest);
        let ratio = self.risen_factor() / self.extent.factor();

        let height = Page::height_unscrolled(&open.leaf.view, width, around, measure)
            .map_or(tallest, |height| height.min(tallest));
        let (width, height) = self
            .largest_while_stretched(open)
            .map_or((width, height), |most| (most, most));

        let (width, height) = open.windows().map_or((width, height), |arranged| {
            let (wide, tall) = arranged.room_it_takes();

            (measure.of(wide).round(), measure.of(tall))
        });

        match open.beside {
            Some(beside) => Rect::new(
                (beside.x * ratio).round(),
                (beside.bottom() * ratio).round(),
                width,
                height.ceil(),
            ),

            None => {
                let window = Rect::new(
                    self.room.window.x * ratio,
                    self.room.window.y * ratio,
                    self.room.window.width * ratio,
                    self.room.window.height * ratio,
                );
                let centred = window.centered(width, height.ceil());

                Rect {
                    x: centred.x.round(),
                    y: centred.y.round(),
                    ..centred
                }
            }
        }
    }

    fn shown_card_of(&self, open: &Open<A::Message>) -> Rect {
        let natural = self.card_of(open);

        self.put
            .map_or(natural, |put| self.card_within(open, put, natural))
    }

    fn card_of_a_hint(&self, hint: &str) -> Rect {
        let measure = self.measure_for_what_is_raised();
        let (text, chord) = told_and_chord(hint);
        let beside = chord.map_or(0.0, |chord| {
            measure.width_in(Size::Small, &keys_in_short(chord)) + measure.of(BEFORE_THE_CHORD)
        });

        let lines = lines_of_a_hint(text, measure);
        let widest = lines
            .iter()
            .map(|line| measure.width_of(line))
            .fold(0.0, f32::max);
        let width = widest + beside + 2.0 * measure.of(BESIDE_A_HINT);
        let height = measure.plain.height * lines.len() as f32 + 2.0 * measure.of(ABOVE_A_HINT);

        Rect::new(0.0, 0.0, width.ceil(), height.ceil())
    }

    fn lay_the_card_of(
        &self,
        open: &Open<A::Message>,
        card: Rect,
        (ground, radius): (Rgb, f32),
        on: &mut Sketch<'_>,
    ) {
        let holds_to = self.holds_to(open, card);
        let (left, line) = holds_to.at;

        let named = |part: &str| named((part, open.name, holds_to.is_its_end));
        let glides = self.stretched().is_none() && !open.is_of_windows();
        let who = Glider::Of(named("leaf"));

        on.come(Coming {
            is_there: true,
            is_held: true,
            ..Coming::from(Entrance::Of(named("holds to")), (0.0, 0.0)).at(holds_to.at)
        });

        if glides {
            let (width, reach) = (on.thin(), on.of(22.0));

            on.moving(Moving::Card {
                who,
                along: Both,
                rect: card,
                tint: Tint::solid(ground),
                edge: on.wear.line,
                radius,
                width,
                reach,
            });
        } else {
            on.card(card, ground, radius);
        }

        on.come(Coming {
            is_there: true,
            is_held: !glides,
            ..Coming::from(Entrance::Of(named("page of the leaf")), (0.0, 0.0))
                .at((card.x - left, card.y - line))
        });

        if glides {
            on.moving(Moving::ClipTo(who));
        }
    }

    pub(super) fn draw_what_is_raised(&mut self, on: &mut Sketch<'_>) {
        let wear = *on.wear;
        let put = self.put;

        match &self.over {
            Some(Over::Menu(menu)) => menu.draw(self.room_for_menus(), on),

            Some(Over::Leaf(open)) => {
                let card = self.shown_card_of(open);

                let is_of_the_bar = self.app.grows_out_of_the_bar(open.name);
                let joined = self.joined(open.name, card);

                let (ground, radius) = if is_of_the_bar {
                    (wear.bar, 12.0)
                } else if self.app.is_of_cards(open.name) {
                    (ground_of_cards(&wear), 12.0)
                } else if self.app.is_a_list(open.name) {
                    (wear.raised, 9.0)
                } else {
                    (wear.ground, 12.0)
                };

                match joined {
                    Some(joined) => lay_a_joined_card(card, joined, (ground, on.of(radius)), on),
                    None => self.lay_the_card_of(open, card, (ground, on.of(radius)), on),
                }

                let page = Page::drawn(
                    &open.leaf.view,
                    card,
                    self.scrolled,
                    &Look {
                        around: self.around_a_leaf(open.name),
                        is_in_the_middle: false,
                        is_a_list: self.app.is_a_list(open.name),
                        pointed: self.pointed.filter(|_| open.menu.is_none()),
                        focused: self.focused,
                        is_led_by_keys: self.is_led_by_keys,
                        held: self.held(),
                        slid: self.slid(),
                        copied: self.copied.map(|(who, _)| who),
                        fields: &self.fields,
                        editors: &self.editors,
                        rows: &self.rows,
                        regions: &self.regions,
                        turned: &self.turned,
                        canvases: &self.canvases,
                        flight: self.flight(),
                        band: None,
                        widened: None,
                        lower_edge: None,
                        joined,
                        is_of_the_bar,
                        hung: self.hung_in_light(),
                        landing: self.lands_in_a_field,
                        striking: self.striking,
                        shuffled: self.shuffled(),
                        raised: None,
                        bar_held: self.bar_held(),
                        hovered: None,
                        swiped: self.swiped(),
                        lifted: self.lifted(),
                        takes_a_card: None,
                        slides: 0.0,
                        pages_come_from: self.pages_come_from,
                        is_adrift: self.stretched().is_some(),
                        shows_live_windows: self.shows_live_windows,
                        peeked: None,
                        previewed: self.peeking.shown(),
                        marked: self.marked_on_the_leaf(),
                        is_heard: self.is_heard,
                    },
                    on,
                );

                if let Some(hint) = self
                    .hint
                    .as_ref()
                    .filter(|hint| hint.is_shown && hint.is_within_a_leaf)
                {
                    let hinted = within_a_leaf(
                        hint.beside,
                        self.card_of_a_hint(&hint.text),
                        card,
                        on.of(6.0),
                    );

                    on.shade(hinted, on.of(10.0), 0.3);
                    draw_a_hint(&hint.text, hinted, on);
                }

                on.entered();
                on.entered();

                if let Some(menu) = &open.menu {
                    menu.draw(card, on);
                }

                self.scrolled = page.scrolled;
                self.page = page;
                self.keep_the_regions();
                self.note_the_regions_of_the_leaf();

                if let Some(below) = self.below.take() {
                    self.page.lies_over(below);
                }
            }

            None => {
                if let Some(hint) = self.hint.as_ref().filter(|hint| hint.rises()) {
                    let card = put.unwrap_or_else(|| self.card_of_a_hint(&hint.text));

                    draw_a_hint(&hint.text, card, on);
                }
            }

            Some(_) => {}
        }
    }
}

fn lines_of_a_hint(text: &str, measure: &Measure) -> Arc<[String]> {
    measure.wrapped(
        Size::Plain,
        text,
        measure.of(WIDEST_HINT),
        MOST_LINES_OF_A_HINT,
    )
}

pub(crate) fn lay_a_joined_card(
    card: Rect,
    joined: Joined,
    (ground, radius): (Rgb, f32),
    on: &mut Sketch<'_>,
) {
    let past = (2.0 * radius).ceil();
    let shaded = on.of(30.0);
    let grown = |by: f32, beyond: f32| {
        let out = |edge| if joined.touches(edge) { beyond } else { by };

        Rect::new(
            card.x - out(Edge::Left),
            card.y - out(Edge::Top),
            card.width + out(Edge::Left) + out(Edge::Right),
            card.height + out(Edge::Top) + out(Edge::Bottom),
        )
    };

    let clip = on.clip_within(grown(shaded, 0.0));

    on.card(grown(0.0, past), ground, radius);
    on.clip_to(clip);

    for _ in 0..2 {
        on.come(Coming {
            is_there: true,
            is_held: true,
            ..Coming::from(Entrance::Of(named("joined")), (0.0, 0.0))
        });
    }
}

fn draw_a_hint(hint: &str, card: Rect, on: &mut Sketch<'_>) {
    const CORNER: f32 = 8.0;

    let wear = *on.wear;
    let radius = on.of(CORNER);
    let thin = on.thin();

    on.fill(card, wear.raised, radius);
    on.border(card, wear.line, radius, thin);

    let (text, chord) = told_and_chord(hint);
    let lines = lines_of_a_hint(text, on.measure);
    let tall = on.measure.plain.height;
    let aside = on.of(BESIDE_A_HINT);

    let mut row = Rect {
        x: card.x + aside,
        y: card.y + ((card.height - tall * lines.len() as f32) / 2.0).round(),
        width: card.width - 2.0 * aside,
        height: tall,
    };

    if let Some(chord) = chord {
        on.right(
            row,
            &keys_in_short(chord),
            Ink::of(wear.faint, wear.raised).small(),
        );
    }

    for line in lines.iter() {
        on.left(row, line, Ink::of(wear.text, wear.raised));
        row.y += tall;
    }
}

fn within_a_leaf(told_of: Rect, hint: Rect, leaf: Rect, gap: f32) -> Rect {
    const NARROW: f32 = 0.25;

    let inside = leaf.inset(gap);
    let is_of_a_rail = told_of.x - leaf.x < told_of.width
        && told_of.width < leaf.width * NARROW
        && told_of.right() + gap + hint.width <= inside.right();

    let (x, y) = if is_of_a_rail {
        (
            told_of.right() + gap,
            told_of.y + (told_of.height - hint.height) / 2.0,
        )
    } else {
        let above = told_of.y - gap - hint.height;
        let y = if above >= inside.y {
            above
        } else {
            told_of.bottom() + gap
        };

        (told_of.x + (told_of.width - hint.width) / 2.0, y)
    };

    Rect {
        x: x.min(inside.right() - hint.width).max(inside.x).round(),
        y: y.min(inside.bottom() - hint.height).max(inside.y).round(),
        ..hint
    }
}

fn told_and_chord(hint: &str) -> (&str, Option<&str>) {
    hint.split_once('\t')
        .map_or((hint, None), |(text, chord)| (text, Some(chord)))
}

#[cfg(test)]
mod tests {
    use vde_widgets::Rect;

    use super::within_a_leaf;

    #[test]
    fn a_hint_stays_within_its_leaf_and_off_what_it_tells_of() {
        let leaf = Rect::new(100.0, 50.0, 400.0, 300.0);
        let hint = Rect::new(0.0, 0.0, 120.0, 24.0);
        let on_the_rail = Rect::new(108.0, 200.0, 32.0, 32.0);

        let hinted = within_a_leaf(on_the_rail, hint, leaf, 6.0);

        assert_eq!((hinted.x, hinted.y), (146.0, 204.0));

        for (x, y) in [(250.0, 200.0), (460.0, 60.0), (460.0, 310.0), (250.0, 55.0)] {
            let told_of = Rect::new(x, y, 32.0, 32.0);
            let hinted = within_a_leaf(told_of, hint, leaf, 6.0);

            let shared = hinted.shared_with(&told_of);

            assert_eq!(hinted.shared_with(&leaf), hinted);
            assert!(shared.width == 0.0 || shared.height == 0.0);
        }
    }
}
