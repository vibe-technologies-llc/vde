use std::time::{Duration, Instant};

use vde_core::{Edge, Key, KeyEvent, Modifiers};
use vde_wayland::PointerButton;
use vde_widgets::Rect;

use super::{Face, Over};
use crate::{
    app::App,
    element::{Element, Leaf},
    mirror::is_leftward_now,
    page::{Deed, who_of_a_preview},
    previews::{Arranged, Peek},
};

const SHOWS_AFTER: Duration = Duration::from_millis(400);
const STAYS_AFTER_IT_IS_LEFT: Duration = Duration::from_millis(250);
const IS_WARM_FOR: Duration = Duration::from_millis(500);

#[derive(Clone, Debug)]
struct Card<M> {
    who: u64,
    rect: Rect,
    brought: M,
    closed: M,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Peeking {
    waits: Option<(u64, Instant)>,
    leaves: Option<Instant>,
    closed: Option<Instant>,
    spent: Option<u64>,
    shown: Option<u64>,
}

impl Peeking {
    pub(super) const fn shown(&self) -> Option<u64> {
        self.shown
    }

    pub(super) fn due(&self) -> Option<Instant> {
        self.waits
            .map(|(_, due)| due)
            .into_iter()
            .chain(self.leaves)
            .min()
    }

    pub(super) const fn has_closed(&mut self, now: Instant) {
        self.closed = Some(now);
        self.leaves = None;
        self.shown = None;
    }

    fn is_warm(&self, now: Instant) -> bool {
        self.closed
            .is_some_and(|closed| now.saturating_duration_since(closed) < IS_WARM_FOR)
    }
}

impl<A: App> Face<A> {
    pub(super) const fn is_showing_windows(&self) -> bool {
        matches!(&self.over, Some(Over::Leaf(open)) if open.is_of_windows())
    }

    pub(crate) const fn shows_windows_on_what_is_raised(&self) -> bool {
        self.is_showing_windows()
    }

    pub(super) fn keeps_what_is_below(&self) -> bool {
        self.is_showing_windows()
    }

    pub(super) const fn peeked_tile(&self) -> Option<u64> {
        match &self.over {
            Some(Over::Leaf(open)) if open.is_of_windows() => Some(open.who()),
            _ => None,
        }
    }

    pub fn is_arranging_the_windows(&self) -> bool {
        matches!(&self.over, Some(Over::Leaf(open))
            if open.windows().is_some_and(Arranged::is_on_its_way))
    }

    pub(super) fn arrange_the_windows_as_before(
        &mut self,
        former: &Leaf<A::Message>,
        now: Instant,
    ) {
        if self.arranges_in().is_zero() {
            return;
        }

        if let Some(Over::Leaf(open)) = &mut self.over
            && let Some(arranged) = open.windows_to_arrange()
            && let Element::Previews(former) = &former.view
        {
            arranged.goes_on_from(former, now);
        }
    }

    pub(super) fn arrange_the_windows(&mut self, now: Instant) {
        let lasts = self.arranges_in();

        if !self.is_arranging_the_windows() {
            return;
        }

        if let Some(Over::Leaf(open)) = &mut self.over
            && let Some(arranged) = open.windows_to_arrange()
        {
            arranged.goes_on(lasts, now);
            self.is_stale = true;
        }
    }

    fn arranges_in(&self) -> Duration {
        const LASTS: u32 = 4;

        if self.is_still || self.only_fades {
            Duration::ZERO
        } else {
            self.settled.glides_in * LASTS
        }
    }

    pub(super) fn keep_where_windows_are_seen(&mut self) {
        let miniatures = if self.is_showing_windows() {
            self.page.miniatures.clone()
        } else {
            Vec::new()
        };

        self.is_risen_unseen |= miniatures != self.risen_miniatures;
        self.risen_miniatures = miniatures;
    }

    pub(super) fn is_on_the_leaf_of_windows(&self, (x, y): (f32, f32)) -> bool {
        self.is_showing_windows() && self.put.is_some_and(|card| card.holds(x, y))
    }

    fn holds_the_keys_for_the_windows(&self) -> bool {
        matches!(&self.over, Some(Over::Leaf(open))
            if open.is_of_windows() && open.takes_the_keys())
    }

    fn peek_of(&self, who: u64) -> Option<(Peek<A::Message>, Rect)> {
        let target = self.page.of(who)?;

        Some((target.peek.clone()?, target.rect))
    }

    fn tile_that_shows_windows_at(&self, at: Option<(f32, f32)>) -> Option<u64> {
        let (x, y) = at.filter(|at| !self.is_on_the_leaf_of_windows(*at))?;

        let target = self.page.at(x, y)?;

        target.peek.as_ref().map(|_| target.who)
    }

    pub(super) fn follow_the_peek(&mut self, now: Instant) {
        if self.dialog.is_some() || self.over.is_some() && !self.is_showing_windows() {
            self.peeking.waits = None;
            return;
        }

        self.show_large_what_is_reached();

        let under = self.tile_that_shows_windows_at(self.pointed);

        if self.peeking.spent != under {
            self.peeking.spent = None;
        }

        let Some(who) = under else {
            self.peeking.waits = None;

            let is_on_it = self
                .pointed
                .is_some_and(|at| self.is_on_the_leaf_of_windows(at));

            if is_on_it {
                self.peeking.leaves = None;
            } else if self.is_showing_windows() && !self.holds_the_keys_for_the_windows() {
                self.peeking
                    .leaves
                    .get_or_insert(now + STAYS_AFTER_IT_IS_LEFT);
            }

            return;
        };

        self.peeking.leaves = None;

        if self.peeking.spent == Some(who) || self.peeked_tile() == Some(who) {
            self.peeking.waits = None;
        } else if self.is_showing_windows() {
            self.glide_to_the_windows_of(who, now);
        } else if self.peeking.is_warm(now) {
            self.show_the_windows_of(who, false, now);
        } else if self.peeking.waits.is_none_or(|(waited, _)| waited != who) {
            self.peeking.waits = Some((who, now + SHOWS_AFTER));
        }
    }

    fn show_large_what_is_reached(&mut self) {
        if !self.is_showing_windows() {
            return;
        }

        let is_a_window = |who: &u64| matches!(self.deed(*who), Some(Deed::Preview { .. }));
        let focused = self.focused.filter(|_| self.is_led_by_keys);
        let pointed = || {
            let (x, y) = self.pointed?;

            self.page.at(x, y).map(|target| target.who)
        };

        let Some(reached) = focused.or_else(pointed).filter(is_a_window) else {
            return;
        };

        if self.peeking.shown != Some(reached) {
            self.peeking.shown = Some(reached);
            self.is_stale = true;
        }
    }

    pub(super) fn peek_when_due(&mut self, now: Instant) {
        if let Some((who, _)) = self.peeking.waits.take_if(|(_, due)| *due <= now)
            && self.over.is_none()
            && self.tile_that_shows_windows_at(self.pointed) == Some(who)
        {
            self.show_the_windows_of(who, false, now);
        }

        if self.peeking.leaves.take_if(|due| *due <= now).is_some()
            && self.is_showing_windows()
            && !self.holds_the_keys_for_the_windows()
        {
            self.peeking.has_closed(now);
            self.leave_what_is_raised();
            self.is_stale = true;
        }
    }

    pub(super) fn show_the_windows_of(&mut self, who: u64, takes_the_keys: bool, now: Instant) {
        self.settle(now);

        let Some((Peek { leaf, chosen }, rect)) = self.peek_of(who) else {
            return;
        };

        self.peeking.waits = None;
        self.peeking.leaves = None;
        self.peeking.shown = None;
        self.leave_what_is_raised();
        self.say(chosen, now);

        let beside = self.beside(rect);

        self.raise_a_leaf_with(leaf, who, Some(beside), takes_the_keys);

        if takes_the_keys && self.is_showing_windows() {
            self.focused = self.card_of_the_window_in_front();
            self.is_led_by_keys = false;
        }
    }

    fn glide_to_the_windows_of(&mut self, who: u64, now: Instant) {
        let Some((Peek { leaf, chosen }, rect)) = self.peek_of(who) else {
            return;
        };
        let beside = self.beside(rect);

        let Some(Over::Leaf(open)) = &mut self.over else {
            return;
        };

        if open.name != leaf {
            self.show_the_windows_of(who, false, now);
            return;
        }

        open.turns_to(who, beside);
        self.peeking.waits = None;
        self.peeking.shown = None;
        self.scrolled = 0.0;
        self.forgets_what_was_there();
        self.say(chosen, now);

        if self.holds_the_keys_for_the_windows() {
            self.focused = self.card_of_the_window_in_front();
        }
    }

    fn card_of_the_window_in_front(&self) -> Option<u64> {
        let Some(Over::Leaf(open)) = &self.over else {
            return None;
        };
        let windows = &open.windows()?.previews.windows;

        windows
            .iter()
            .find(|window| window.is_in_front)
            .or(windows.first())
            .map(|window| who_of_a_preview(&window.window))
    }

    pub(super) fn is_pressed_with_the_windows_shown(&mut self, at: (f32, f32)) {
        self.peeking.waits = None;
        self.peeking.spent = self.tile_that_shows_windows_at(Some(at));
    }

    pub(super) fn press_beside_the_windows(
        &mut self,
        (x, y): (f32, f32),
        button: PointerButton,
        now: Instant,
    ) -> bool {
        if self.is_on_the_leaf_of_windows((x, y)) {
            return false;
        }

        let under = self.page.at(x, y).map(|target| target.who);
        let closes_alone = button == PointerButton::Left
            && self.holds_the_keys_for_the_windows()
            && self.peeked_tile() == under
            && under.is_some();
        let is_on_the_bar = self.room.window.holds(x, y);

        self.peeking.has_closed(now);
        self.leave_what_is_raised();

        if closes_alone || !is_on_the_bar {
            return true;
        }

        self.settle(now);
        false
    }

    pub(super) fn walk_the_windows(&mut self, event: &KeyEvent, now: Instant) {
        const AROUND_WHAT_IS_SHOWN: f32 = 8.0;

        let cards: Vec<Card<A::Message>> = self
            .page
            .targets
            .iter()
            .filter_map(|target| match &target.deed {
                Deed::Preview { brought, closed } => Some(Card {
                    who: target.who,
                    rect: target.rect,
                    brought: brought.clone(),
                    closed: closed.clone(),
                }),

                _ => None,
            })
            .collect();
        let last = cards.len().saturating_sub(1);
        let at = cards.iter().position(|card| Some(card.who) == self.focused);
        let is_shifted = event.modifiers.without_locks() == Modifiers::SHIFT;

        let next = match event.key {
            Key::Escape => {
                self.is_led_by_keys = false;
                self.peeking.has_closed(now);
                self.leave_what_is_raised();
                return;
            }

            Key::Left if is_leftward_now() => at.map(|at| next_to(&cards, at, Edge::Right)),
            Key::Right if is_leftward_now() => at.map(|at| next_to(&cards, at, Edge::Left)),
            Key::Left => at.map(|at| next_to(&cards, at, Edge::Left)),
            Key::Right => at.map(|at| next_to(&cards, at, Edge::Right)),
            Key::Up => at.map(|at| next_to(&cards, at, Edge::Top)),
            Key::Down => at.map(|at| next_to(&cards, at, Edge::Bottom)),
            Key::Tab if is_shifted => at.map(|at| at.checked_sub(1).unwrap_or(last)),
            Key::Tab => at.map(|at| if at == last { 0 } else { at + 1 }),
            Key::Home => Some(0),
            Key::End => Some(last),

            Key::Enter | Key::Letter(' ') => {
                if let Some(Card { brought, .. }) = at.and_then(|at| cards.get(at)) {
                    self.is_led_by_keys = false;
                    self.say(brought.clone(), now);
                }

                return;
            }

            Key::Delete => {
                let Some((at, Card { closed, .. })) = at.and_then(|at| Some((at, cards.get(at)?)))
                else {
                    return;
                };
                let beside = if at == last {
                    at.checked_sub(1)
                } else {
                    Some(at + 1)
                };

                self.focused = beside.and_then(|at| cards.get(at)).map(|card| card.who);
                self.say(closed.clone(), now);
                return;
            }

            _ => return,
        };

        let Some(who) = next
            .or(Some(0))
            .and_then(|at| cards.get(at))
            .map(|card| card.who)
        else {
            return;
        };
        let margin = self.measure_for_the_page().of(AROUND_WHAT_IS_SHOWN);

        self.focused = Some(who);
        self.peeking.shown = Some(who);
        self.is_led_by_keys = true;
        self.scrolled = self.page.scrolled_to_show(who, margin);
    }
}

fn next_to<M>(cards: &[Card<M>], at: usize, toward: Edge) -> usize {
    let Some(Card { rect: from, .. }) = cards.get(at) else {
        return at;
    };
    let lies_across = cards
        .first()
        .zip(cards.get(1))
        .is_none_or(|(first, second)| second.rect.x >= first.rect.right());

    match (toward, lies_across) {
        (Edge::Left, true) | (Edge::Top, false) => return at.saturating_sub(1),
        (Edge::Right, true) | (Edge::Bottom, false) => return (at + 1).min(cards.len() - 1),
        _ => {}
    }

    let middle = |rect: &Rect| (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
    let (across, down) = middle(from);

    let away = |rect: &Rect| {
        let (x, y) = middle(rect);

        match toward {
            Edge::Left => (from.x - rect.right(), (y - down).abs()),
            Edge::Right => (rect.x - from.right(), (y - down).abs()),
            Edge::Top => (from.y - rect.bottom(), (x - across).abs()),
            Edge::Bottom => (rect.y - from.bottom(), (x - across).abs()),
        }
    };

    cards
        .iter()
        .enumerate()
        .map(|(at, card)| (at, away(&card.rect)))
        .filter(|(_, (gap, _))| *gap >= 0.0)
        .min_by(|(_, one), (_, other)| one.0.total_cmp(&other.0).then(one.1.total_cmp(&other.1)))
        .map_or(at, |(at, _)| at)
}

#[cfg(test)]
mod tests;
