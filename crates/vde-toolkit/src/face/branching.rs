use std::time::{Duration, Instant};

use vde_core::{Edge, Key, KeyEvent, Modifiers, Stroke};
use vde_theme::Wear;
use vde_wayland::Along;
use vde_widgets::{Entry, Icon, Measure, Menu, Picked, Rect, Shape, Sketch};

use super::{Face, Meant, Over, rising::Rise};
use crate::app::App;

const OPENS_AFTER: Duration = Duration::from_millis(150);
const MAY_REST_ON_THE_WAY: Duration = Duration::from_millis(300);

#[derive(Clone, Debug)]
struct Branch<M> {
    number: u64,
    menu: Menu<Meant<M>>,
    of: usize,
    put: Option<Rect>,
    risen: Vec<Shape>,
    is_unseen: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Turns {
    level: usize,
    place: Option<usize>,
    due: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Waits {
    level: usize,
    place: usize,
    is_led_by_keys: bool,
}

#[derive(Clone, Debug)]
pub struct Branching<M> {
    open: Vec<Branch<M>>,
    numbered: u64,
    turns: Option<Turns>,
    waits: Option<Waits>,
    last_at: Option<(f32, f32)>,
    came_from: Option<(f32, f32)>,
    heads_for_it: bool,
}

impl<M> Default for Branching<M> {
    fn default() -> Self {
        Self {
            open: Vec::new(),
            numbered: 0,
            turns: None,
            waits: None,
            last_at: None,
            came_from: None,
            heads_for_it: false,
        }
    }
}

impl<M> Branching<M> {
    pub(super) fn due(&self) -> Option<Instant> {
        self.turns.map(|turns| turns.due)
    }

    fn opened_from(&self, level: usize) -> Option<usize> {
        self.open.get(level).map(|branch| branch.of)
    }

    fn turns_to(&mut self, level: usize, place: Option<usize>, due: Instant) {
        let is_known = self
            .turns
            .is_some_and(|turns| (turns.level, turns.place) == (level, place));

        if !is_known {
            self.turns = Some(Turns { level, place, due });
        }
    }

    fn is_waited_for(&self, level: usize, place: usize) -> bool {
        self.waits
            .is_some_and(|waits| (waits.level, waits.place) == (level, place))
    }

    fn follows(&mut self, at: (f32, f32), card: Option<Rect>, far: f32) {
        let Some(from) = self.came_from else {
            self.came_from = Some(at);
            return;
        };

        if (at.0 - from.0).hypot(at.1 - from.1) < far {
            return;
        }

        self.heads_for_it = card.is_some_and(|card| heads_for(card, from, at, far));
        self.came_from = Some(at);
    }
}

fn is_a_long_choice<M>(groups: &[Vec<Entry<M>>]) -> bool {
    const LONG: usize = 12;

    let all = || groups.iter().flatten();

    all().count() > LONG
        && all()
            .all(|entry| matches!(entry.icon, Icon::Check | Icon::Blank) && !entry.text.is_empty())
}

fn place_of_the_ticked<M>(groups: &[Vec<Entry<M>>]) -> Option<usize> {
    let mut before = 0;

    for group in groups.iter().filter(|group| !group.is_empty()) {
        if let Some(place) = group.iter().position(|entry| entry.icon == Icon::Check) {
            return Some(before + place);
        }

        before += group.len() + 1;
    }

    None
}

impl<A: App> Face<A> {
    fn menu_at(&self, level: usize) -> Option<&Menu<Meant<A::Message>>> {
        match (level.checked_sub(1), &self.over) {
            (None, Some(Over::Menu(menu))) => Some(menu),
            (None, Some(Over::Leaf(open))) => open.menu(),
            (None, _) => None,
            (Some(beneath), _) => self.branching.open.get(beneath).map(|branch| &branch.menu),
        }
    }

    pub(super) fn is_sought_in_a_menu(&mut self, text: &str) -> bool {
        let level = self.branching.open.len();
        let measure = self.measure_for_what_is_raised().clone();
        let Some(room) = self.room_at(level) else {
            return false;
        };

        self.menu_at_mut(level)
            .is_some_and(|menu| menu.is_sought(text, room, &measure))
    }

    fn menu_at_mut(&mut self, level: usize) -> Option<&mut Menu<Meant<A::Message>>> {
        match level.checked_sub(1) {
            None => self.menu_in_use(),
            Some(beneath) => self
                .branching
                .open
                .get_mut(beneath)
                .map(|branch| &mut branch.menu),
        }
    }

    fn card_of_the_menu(&self, level: usize) -> Option<Rect> {
        let measure = self.measure_for_what_is_raised();
        let menu = self.menu_at(level)?;
        let Some(above) = level.checked_sub(1) else {
            return Some(menu.card(self.room_for_menus(), measure));
        };
        let branch = &self.branching.open[above];

        if let Some(put) = branch.put {
            return Some(put);
        }

        let room = if self.raises_menus {
            Self::unconstrained_room()
        } else {
            self.room.window
        };

        Some(menu.card_beside(self.hangs_beside(above, branch.of)?, room, measure))
    }

    fn hangs_beside(&self, level: usize, place: usize) -> Option<Rect> {
        let measure = self.measure_for_what_is_raised();
        let row = self
            .menu_at(level)?
            .row_at(place, self.room_at(level)?, measure)?;

        Some(Menu::<A::Message>::hangs_beside(
            row,
            self.card_of_the_menu(level)?,
            measure,
        ))
    }

    pub(super) fn room_at(&self, level: usize) -> Option<Rect> {
        if level == 0 {
            return Some(self.room_for_menus());
        }

        let card = self.card_of_the_menu(level)?;

        Some(Menu::<A::Message>::window_for(
            card,
            self.measure_for_what_is_raised(),
        ))
    }

    fn level_at(&self, (x, y): (f32, f32)) -> Option<usize> {
        (0..=self.branching.open.len()).rev().find(|level| {
            self.card_of_the_menu(*level)
                .is_some_and(|card| card.holds(x, y))
        })
    }

    pub(super) fn submenu_of(
        &self,
        level: usize,
        place: usize,
    ) -> Option<&Menu<Meant<A::Message>>> {
        self.branching
            .open
            .get(level)
            .filter(|branch| branch.of == place)
            .map(|branch| &branch.menu)
    }

    pub(super) fn is_the_front_menu(&self, level: usize) -> bool {
        self.branching.open.len() == level
    }

    pub(super) fn forget_the_submenus(&mut self) {
        let numbered = self.branching.numbered;

        self.branching = Branching {
            numbered,
            ..Branching::default()
        };
    }

    pub fn keeps_submenus(&mut self, count: usize) {
        if self.branching.open.len() > count {
            self.branching.open.truncate(count);
            self.is_stale = true;
        }

        self.branching.waits = self.branching.waits.filter(|waits| waits.level < count);
        self.branching.turns = None;
    }

    fn marks_the_way_to(&mut self, level: usize) {
        for above in 0..level {
            let of = self.branching.opened_from(above);

            if let Some(menu) = self.menu_at_mut(above) {
                let is_marked_anew = menu.marks(of);

                self.is_stale |= is_marked_anew;
            }
        }
    }

    pub(super) fn points_at_the_menus(&mut self, at: (f32, f32), now: Instant) {
        if self.branching.last_at.replace(at) == Some(at) {
            return;
        }

        let measure = self.measure_for_what_is_raised().clone();
        let front = self.branching.open.len();
        let Some(level) = self.level_at(at) else {
            self.branching.turns = None;
            self.chooses_what_is_pointed(front, at, &measure);
            self.marks_the_way_to(front);
            return;
        };

        let branch = (level < front)
            .then(|| self.card_of_the_menu(level + 1))
            .flatten();

        self.branching.follows(at, branch, measure.of(3.0));

        let place = self.chooses_what_is_pointed(level, at, &measure);
        let leads_on = self.leads_on(level, place);

        self.marks_the_way_to(level);

        let waits_elsewhere = self
            .branching
            .waits
            .is_some_and(|waits| (waits.level, Some(waits.place)) != (level, place));

        if waits_elsewhere {
            self.branching.waits = None;
        }

        match self.branching.opened_from(level) {
            opened if opened.is_some() && opened == place => self.branching.turns = None,

            Some(_) if self.branching.heads_for_it => {
                self.marks_the_way_to(level + 1);
                self.branching.turns = Some(Turns {
                    level,
                    place,
                    due: now + MAY_REST_ON_THE_WAY,
                });
            }

            Some(_) => self.branching.turns_to(level, place, now + OPENS_AFTER),

            None if leads_on
                && place.is_some_and(|place| !self.branching.is_waited_for(level, place)) =>
            {
                self.branching.turns_to(level, place, now + OPENS_AFTER);
            }

            None => self.branching.turns = None,
        }
    }

    fn chooses_what_is_pointed(
        &mut self,
        level: usize,
        (x, y): (f32, f32),
        measure: &Measure,
    ) -> Option<usize> {
        let room = self.room_at(level)?;
        let menu = self.menu_at_mut(level)?;

        let has_moved = menu.point(x, y, room, measure);
        let place = menu.chosen_place();

        self.is_stale |= has_moved;
        place
    }

    fn leads_on(&self, level: usize, place: Option<usize>) -> bool {
        self.menu_at(level)
            .zip(place)
            .is_some_and(|(menu, place)| menu.leads_on(place))
    }

    pub(super) fn turns_when_due(&mut self, now: Instant) {
        let Some(Turns { level, place, .. }) =
            self.branching.turns.filter(|turns| turns.due <= now)
        else {
            return;
        };

        self.keeps_submenus(level);

        if let Some(menu) = self.menu_at_mut(level) {
            menu.marks(place);
            self.is_stale = true;
        }

        if let Some(place) = place.filter(|_| self.leads_on(level, place)) {
            self.opens_beneath((level, place), false, now);
        }
    }

    fn opens_beneath(&mut self, (level, place): (usize, usize), by_keys: bool, now: Instant) {
        self.keeps_submenus(level);
        self.branching.waits = Some(Waits {
            level,
            place,
            is_led_by_keys: by_keys,
        });
        self.branching.came_from = None;
        self.branching.heads_for_it = false;

        let means = self
            .menu_at_mut(level)
            .and_then(|menu| menu.means_at(place))
            .cloned();

        match means {
            Some(Meant::ByTheApp(means)) => self.say(means, now),

            Some(Meant::ChooseAWindow(tab)) => {
                let windows = self.windows_to_move_to(tab);

                self.branches_out(vec![windows]);
            }

            _ => self.branching.waits = None,
        }
    }

    pub(super) fn branches_out(&mut self, groups: Vec<Vec<Entry<Meant<A::Message>>>>) -> bool {
        let Some(waits) = self.branching.waits.take() else {
            return false;
        };

        if self.menu_at(waits.level).is_none() || self.branching.open.len() != waits.level {
            return false;
        }

        let is_to_be_searched = is_a_long_choice(&groups);
        let ticked = place_of_the_ticked(&groups);
        let Some(menu) = Menu::of(groups, (0.0, 0.0)) else {
            return true;
        };

        let menu = if is_to_be_searched {
            menu.as_a_list(ticked, Vec::new(), 0.0)
                .searched_where_it_is_long(self.measure_for_what_is_raised())
        } else {
            menu
        };

        self.branching.numbered += 1;
        self.branching.open.push(Branch {
            number: self.branching.numbered,
            menu: if waits.is_led_by_keys {
                menu.led_by_keys()
            } else {
                menu
            },
            of: waits.place,
            put: None,
            risen: Vec::new(),
            is_unseen: true,
        });
        self.marks_the_way_to(waits.level + 1);
        self.is_stale = true;
        true
    }

    pub(super) fn presses_a_menu(&mut self, at: (f32, f32), now: Instant) -> bool {
        let Some(level) = self.level_at(at) else {
            return false;
        };
        let measure = self.measure_for_what_is_raised().clone();

        let place = self.room_at(level).and_then(|room| {
            let menu = self.menu_at_mut(level)?;

            menu.pressed(at.0, at.1, room, &measure);
            menu.chosen_place()
        });

        self.marks_the_way_to(level);
        self.is_stale = true;

        match place.filter(|_| self.leads_on(level, place)) {
            Some(place) if self.branching.opened_from(level) == Some(place) => {
                self.keeps_submenus(level + 1);
            }

            Some(place) => self.opens_beneath((level, place), false, now),
            None => self.keeps_submenus(level),
        }

        true
    }

    pub(super) fn lets_go_over_a_menu(&mut self, at: (f32, f32), now: Instant) {
        let level = self.level_at(at).unwrap_or_default();
        let measure = self.measure_for_what_is_raised().clone();

        let released = self.room_at(level).and_then(|room| {
            let menu = self.menu_at_mut(level)?;
            let picked = menu.released(at.0, at.1, room, &measure);

            Some((picked, menu.chosen_place()))
        });
        let Some((picked, place)) = released else {
            return;
        };

        match place.filter(|_| self.leads_on(level, place)) {
            Some(place) if matches!(picked, Picked::Taken(_)) => {
                let is_there = self.branching.opened_from(level) == Some(place)
                    || self.branching.is_waited_for(level, place);

                if !is_there {
                    self.opens_beneath((level, place), false, now);
                }
            }

            _ => self.take(picked, now),
        }
    }

    pub(super) fn scrolls_a_menu(&mut self, by: f32, at: (f32, f32)) {
        let front = self.branching.open.len();
        let level = self.level_at(at).unwrap_or(front);
        let measure = self.measure_for_what_is_raised().clone();

        self.keeps_submenus(level);

        if let Some(room) = self.room_at(level)
            && let Some(menu) = self.menu_at_mut(level)
        {
            menu.scroll(by, at, room, &measure);
        }
    }

    pub(super) fn types_in_a_menu(&mut self, event: &KeyEvent, now: Instant) {
        let front = self.branching.open.len();
        let key = event.on_the_main_keys().key;
        let is_plain = event.modifiers.without_locks() == Modifiers::NONE;
        let chosen = self.menu_at(front).and_then(Menu::chosen_place);

        let leads_to = chosen.filter(|_| self.leads_on(front, chosen));
        let takes = matches!(key, Key::Enter | Key::Letter(' '));

        if event.stroke == Stroke::Release
            || event.stroke == Stroke::Repeat && (takes || matches!(key, Key::Left | Key::Right))
        {
            return;
        }

        self.branching.turns = None;

        match leads_to {
            Some(place) if takes || key == Key::Right && is_plain => {
                self.opens_beneath((front, place), true, now);
                return;
            }

            _ if key == Key::Right => {
                if front > 0
                    && chosen.is_none()
                    && let Some(menu) = self.menu_at_mut(front)
                {
                    *menu = menu.clone().led_by_keys();
                    self.is_stale = true;
                }

                return;
            }

            _ if front > 0 && matches!(key, Key::Left | Key::Escape) => {
                self.keeps_submenus(front - 1);
                return;
            }

            _ => {}
        }

        let measure = self.measure_for_what_is_raised().clone();

        let picked = self.room_at(front).and_then(|room| {
            self.menu_at_mut(front)
                .map(|menu| menu.typed(event, room, &measure))
        });

        if let Some(picked) = picked {
            self.take(picked, now);
        }
    }

    pub(super) fn takes_the_line(&mut self, (level, place): (usize, usize), now: Instant) {
        self.keeps_submenus(level);

        let picked = self
            .menu_at_mut(level)
            .map(|menu| menu.take_the_line(place));

        match picked {
            Some(Picked::Taken(_)) if self.leads_on(level, Some(place)) => {
                self.opens_beneath((level, place), true, now);
            }

            Some(picked) => self.take(picked, now),
            None => {}
        }
    }

    pub fn submenus_to_raise(&self) -> Vec<Rise> {
        if !self.raises_menus {
            return Vec::new();
        }

        let takes_the_keys = match &self.over {
            Some(Over::Leaf(open)) => open.takes_the_keys(),
            _ => self.menu_takes_the_keys,
        };
        let measure = self.measure_for_what_is_raised();

        self.branching
            .open
            .iter()
            .enumerate()
            .filter_map(|(above, branch)| {
                Some(Rise {
                    number: branch.number,
                    card: branch.menu.card(Self::unconstrained_room(), measure),
                    along: Along::Start,
                    beside: Some((self.hangs_beside(above, branch.of)?, Edge::Right)),
                    at: None,
                    takes_the_keys,
                })
            })
            .collect()
    }

    pub fn submenu_is_put(&mut self, above: usize, card: Rect) {
        if let Some(branch) = self.branching.open.get_mut(above)
            && branch.put != Some(card)
        {
            branch.put = Some(card);
            branch.is_unseen = true;
            self.is_stale = true;
        }
    }

    pub fn submenu_needs_a_frame(&mut self, above: usize) {
        if let Some(branch) = self.branching.open.get_mut(above) {
            branch.is_unseen = true;
        }
    }

    pub fn submenu_has_news(&self, above: usize) -> bool {
        self.is_stale
            || self
                .branching
                .open
                .get(above)
                .is_some_and(|branch| branch.is_unseen)
    }

    pub fn submenu_is_seen(&mut self, above: usize) {
        if let Some(branch) = self.branching.open.get_mut(above) {
            branch.is_unseen = false;
        }
    }

    pub fn shapes_of_the_submenu(&self, above: usize) -> &[Shape] {
        self.branching
            .open
            .get(above)
            .map_or(&[], |branch| &branch.risen)
    }

    fn draws_the_submenu(&self, level: usize, on: &mut Sketch<'_>) {
        let card_above = self.card_of_the_menu(level - 1);

        if let (Some(menu), Some(card), Some(room), Some(above)) = (
            self.menu_at(level),
            self.card_of_the_menu(level),
            self.room_at(level),
            card_above,
        ) {
            menu.draw_beneath(level, card.x < above.x, room, on);
        }
    }

    pub(super) fn draws_the_submenus(&self, on: &mut Sketch<'_>) {
        for level in 1..=self.branching.open.len() {
            self.draws_the_submenu(level, on);
        }
    }

    pub(super) fn sketches_the_submenus(&mut self, wear: &Wear) {
        let measure = self.measure_for_what_is_raised().clone();

        for above in 0..self.branching.open.len() {
            let mut on = self.new_sketch(wear, &measure);

            self.draws_the_submenu(above + 1, &mut on);

            let shapes = on.finished();
            let branch = &mut self.branching.open[above];

            branch.is_unseen |= shapes != branch.risen;
            branch.risen = shapes;
        }
    }

    pub(super) fn drops_submenus_without_a_menu(&mut self) {
        if self.menu_at(0).is_none() {
            self.forget_the_submenus();
        }
    }
}

fn heads_for(card: Rect, (from_x, from_y): (f32, f32), (x, y): (f32, f32), slack: f32) -> bool {
    let is_after = card.x + card.width / 2.0 > from_x;
    let (near, from_x, goes) = if is_after {
        (card.x, from_x - slack, x - from_x)
    } else {
        (card.right(), from_x + slack, from_x - x)
    };

    let part = (x - from_x) / (near - from_x);

    if goes <= 0.0 || !(0.0..=1.0).contains(&part) {
        return false;
    }

    let top = from_y + (card.y - slack - from_y) * part;
    let bottom = from_y + (card.bottom() + slack - from_y) * part;

    (top..=bottom).contains(&y)
}

#[cfg(test)]
mod tests;
