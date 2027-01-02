use std::iter;

use vde_core::{Point, Rect, Size};

use crate::{
    groves::Groves,
    tile::Split,
    window::{Placement, Window, WindowId},
};

pub type Place<'a> = (&'a str, Rect);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Desktop {
    desks: u32,
    shown: u32,
    are_apart: bool,
    screens: Vec<Screen>,
    gone: Vec<Screen>,
    lowest_first: Vec<Window>,
    used_last: Vec<WindowId>,
    away: Vec<Away>,
    parted: Vec<Parted>,
    pub(crate) groves: Groves,
    pub(crate) gap: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    lowest_first: Vec<WindowId>,
    used_last: Vec<WindowId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Parted {
    screen: String,
    desk: u32,
    split: Split,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Screen {
    name: String,
    area: Rect,
    shown: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Away {
    window: WindowId,
    screen: String,
    place: Rect,
    origin: Point,
    put_at: Point,
    shrunk_to: Option<Size>,
    desk: Option<u32>,
}

impl Default for Desktop {
    fn default() -> Self {
        Self {
            desks: 1,
            shown: 0,
            are_apart: false,
            screens: Vec::new(),
            gone: Vec::new(),
            lowest_first: Vec::new(),
            used_last: Vec::new(),
            away: Vec::new(),
            parted: Vec::new(),
            groves: Groves::default(),
            gap: 0,
        }
    }
}

impl Desktop {
    pub const fn desks(&self) -> u32 {
        self.desks
    }

    pub const fn are_apart(&self) -> bool {
        self.are_apart
    }

    pub fn shown_on(&self, screen: &str) -> u32 {
        self.screens
            .iter()
            .find(|known| known.name == screen)
            .map_or(self.shown, |known| known.shown)
    }

    pub fn shown_at(&self, area: Rect) -> u32 {
        self.screen_at(area)
            .map_or(self.shown, |at| self.screens[at].shown)
    }

    pub fn has_desks(&mut self, count: u32) {
        let count = count.max(1);
        let last = count - 1;
        let screens = self.screens.iter_mut().chain(&mut self.gone);

        for shown in screens
            .map(|screen| &mut screen.shown)
            .chain([&mut self.shown])
        {
            *shown = last.min(*shown);
        }

        for window in &mut self.lowest_first {
            window.desk = window.desk.map(|desk| desk.min(last));
        }

        self.desks = count;
    }

    pub fn stand_apart(&mut self, are_apart: bool) {
        self.are_apart = are_apart;

        if !are_apart {
            let shown = self.screens.first().map_or(self.shown, |first| first.shown);

            self.show_everywhere(shown);
        }
    }

    pub fn go_to(&mut self, desk: u32, screen: &str) -> bool {
        let is_another = desk < self.desks && desk != self.shown_on(screen);

        if is_another {
            self.show(desk, screen);
        }

        is_another
    }

    pub fn desk_beside(&self, is_backwards: bool, screen: &str) -> Option<u32> {
        let shown = self.shown_on(screen);

        if is_backwards {
            shown.checked_sub(1)
        } else {
            Some(shown + 1).filter(|desk| *desk < self.desks)
        }
    }

    fn show(&mut self, desk: u32, screen: &str) {
        let known = self.screens.iter_mut().find(|known| known.name == screen);

        let Some(known) = known.filter(|_| self.are_apart) else {
            self.show_everywhere(desk);
            return;
        };

        known.shown = desk;

        let used_there = self.used_last.iter().rev().copied().find(|id| {
            self.window(*id).is_some_and(|window| {
                self.is_seen(window)
                    && self
                        .screen_at(window.floating)
                        .is_some_and(|at| self.screens[at].name == screen)
            })
        });

        if let Some(window) = used_there {
            self.was_used(window);
        }
    }

    fn show_everywhere(&mut self, desk: u32) {
        self.shown = desk;

        for screen in &mut self.screens {
            screen.shown = desk;
        }
    }

    fn screen_at(&self, area: Rect) -> Option<usize> {
        let middle = middle_of(area);

        self.screens
            .iter()
            .position(|screen| screen.area.holds(middle))
            .or_else(|| {
                self.screens
                    .iter()
                    .position(|screen| screen.area.meets(&area))
            })
            .or((!self.screens.is_empty()).then_some(0))
    }

    pub fn desk_of(&self, id: WindowId) -> Option<u32> {
        self.window(self.head_of(id))?.desk
    }

    pub fn desk_it_is_on(&self, window: &Window) -> u32 {
        self.desk_of(window.id)
            .unwrap_or_else(|| self.shown_at(window.floating))
    }

    pub fn split_around(&self, window: &Window) -> Split {
        self.screen_at(window.floating)
            .filter(|_| !self.parted.is_empty())
            .map(|at| self.split_on(&self.screens[at].name, self.desk_it_is_on(window)))
            .unwrap_or_default()
    }

    pub fn split_on(&self, screen: &str, desk: u32) -> Split {
        self.parted
            .iter()
            .find(|parted| (parted.screen.as_str(), parted.desk) == (screen, desk))
            .map_or(Split::HALVES, |parted| parted.split)
    }

    pub fn is_split(&mut self, screen: &str, desk: u32, split: Split) {
        self.parted
            .retain(|parted| (parted.screen.as_str(), parted.desk) != (screen, desk));

        if split != Split::HALVES {
            self.parted.push(Parted {
                screen: screen.to_owned(),
                desk,
                split,
            });
        }
    }

    pub fn tiled_on(&self, screen: &str, desk: u32) -> impl Iterator<Item = &Window> {
        self.on_the_desk(desk).filter(move |window| {
            matches!(window.placement, Placement::Tiled(_))
                && self
                    .screen_at(window.floating)
                    .is_some_and(|at| self.screens[at].name == screen)
        })
    }

    pub fn is_here(&self, id: WindowId) -> bool {
        self.window(self.head_of(id)).is_none_or(|head| {
            head.desk
                .is_none_or(|desk| desk == self.shown_at(head.floating))
        })
    }

    pub fn lies_at(&mut self, id: WindowId, floating: Rect) {
        let is_followed = self.is_here(id);
        let Some(window) = self.window(id).copied() else {
            return;
        };
        let goes_elsewhere = self.screen_at(window.floating) != self.screen_at(floating);
        let shown = self.shown_at(floating);

        if let Some(window) = self.window_mut(id) {
            window.floating = floating;

            if is_followed && goes_elsewhere {
                window.desk = window.desk.map(|_| shown);
            }
        }
    }

    pub fn send(&mut self, id: WindowId, desk: Option<u32>) {
        let head = self.head_of(id);

        if desk.is_none_or(|desk| desk < self.desks)
            && let Some(window) = self.window_mut(head)
        {
            window.desk = desk;
        }
    }

    pub fn open(&mut self, window: Window) {
        self.close(window.id);
        self.lowest_first.push(window);
        self.used_last.push(window.id);

        if window.parent.is_some() && self.is_here(window.id) {
            self.raise(window.id);
        } else {
            self.keep_the_families_together();
        }
    }

    pub fn place_over(&self, size: Size, parent: Rect, free: Rect) -> Rect {
        let within = |least: i32, most: i32, at: i32| at.min(most).max(least);
        let origin = Point {
            x: within(
                free.origin.x,
                free.right() - size.width,
                parent.origin.x + (parent.size.width - size.width) / 2,
            ),
            y: within(
                free.origin.y,
                free.bottom() - size.height,
                parent.origin.y + (parent.size.height - size.height) / 2,
            ),
        };

        Rect { origin, size }
    }

    pub fn place_for(&self, size: Size, free: Rect) -> Rect {
        const STEP: i32 = 32;
        const TOO_NEAR: i32 = STEP / 2;

        let last = Point {
            x: (free.right() - size.width).max(free.origin.x),
            y: (free.bottom() - size.height).max(free.origin.y),
        };
        let is_taken = |place: Point| {
            self.lowest_first.iter().any(|window| {
                let Point { x, y } = window.floating.origin;

                (x - place.x).abs() < TOO_NEAR
                    && (y - place.y).abs() < TOO_NEAR
                    && self.is_here(window.id)
            })
        };

        let from_the_middle = Point {
            x: free.origin.x + (last.x - free.origin.x) / 2,
            y: free.origin.y + (last.y - free.origin.y) / 2,
        };
        let from_the_corner = (0..self.lowest_first.len() as i32).map(|column| Point {
            x: free.origin.x + column * STEP,
            y: free.origin.y,
        });

        let origin = iter::once(from_the_middle)
            .chain(from_the_corner)
            .flat_map(|first| {
                iter::successors(Some(first), |before| {
                    Some(Point {
                        x: before.x + STEP,
                        y: before.y + STEP,
                    })
                })
                .take_while(|place| place.x <= last.x && place.y <= last.y)
            })
            .find(|place| !is_taken(*place))
            .unwrap_or(from_the_middle);

        Rect { origin, size }
    }

    pub fn close(&mut self, id: WindowId) -> Option<Window> {
        let at = self.at(id)?;

        for window in &mut self.lowest_first {
            window.parent.take_if(|parent| *parent == id);
        }

        self.used_last.retain(|used| *used != id);
        self.groves.without(id);

        Some(self.lowest_first.remove(at))
    }

    pub fn raise(&mut self, id: WindowId) {
        if self.at(id).is_none() {
            return;
        }

        if let Some((desk, screen)) = self.goes_with(id)
            && desk != self.shown_on(&screen)
        {
            self.show(desk, &screen);
        }

        let family: Vec<WindowId> = self.elders(id).collect();

        for id in family.into_iter().rev() {
            self.put_on_top(id, false);
        }

        self.was_used(self.asks_first(id));
        self.keep_the_families_together();
    }

    pub fn turns_to(&mut self, id: WindowId) {
        if self.at(id).is_some() {
            self.was_used(self.asks_first(id));
        }
    }

    pub fn is_kept_waiting(&self, id: WindowId) -> bool {
        self.asks_first(id) != id
    }

    fn asks_first(&self, id: WindowId) -> WindowId {
        self.used_last
            .iter()
            .rev()
            .copied()
            .find(|other| {
                self.window(*other)
                    .is_some_and(|window| window.is_modal && !window.is_minimized)
                    && self.elders(*other).skip(1).any(|elder| elder == id)
            })
            .unwrap_or(id)
    }

    pub fn order(&self) -> Order {
        Order {
            lowest_first: self.lowest_first.iter().map(|window| window.id).collect(),
            used_last: self.used_last.clone(),
        }
    }

    pub fn put_in_order(&mut self, order: &Order) {
        let place = |all: &[WindowId], id: WindowId| {
            all.iter()
                .position(|known| *known == id)
                .unwrap_or(usize::MAX)
        };

        self.lowest_first
            .sort_by_key(|window| place(&order.lowest_first, window.id));
        self.used_last
            .sort_by_key(|id| place(&order.used_last, *id));
        self.keep_the_families_together();
    }

    pub fn those_below(&self, id: WindowId) -> u32 {
        self.at(id).unwrap_or_default() as u32
    }

    pub fn goes_below(&mut self, id: WindowId, others: &[WindowId]) {
        let first_of = |all: &[WindowId]| {
            let own = all.iter().position(|known| *known == id)?;
            let first = all.iter().position(|known| others.contains(known))?;

            (first < own).then_some((own, first))
        };
        let Order {
            lowest_first,
            used_last,
        } = self.order();

        if let Some((own, first)) = first_of(&lowest_first) {
            self.lowest_first[first..=own].rotate_right(1);
        }

        if let Some((own, first)) = first_of(&used_last) {
            self.used_last[first..=own].rotate_right(1);
        }

        self.keep_the_families_together();
    }

    fn goes_with(&self, id: WindowId) -> Option<(u32, String)> {
        let head = self.window(self.head_of(id))?;
        let screen = self
            .screen_at(head.floating)
            .map_or_else(String::new, |at| self.screens[at].name.clone());

        Some((head.desk?, screen))
    }

    pub fn go_where_these_are(&mut self, windows: impl IntoIterator<Item = WindowId>) {
        for window in windows {
            if let Some((desk, screen)) = self.goes_with(window) {
                self.go_to(desk, &screen);
            }
        }
    }

    pub fn arrange(&mut self, lowest_first: impl IntoIterator<Item = (WindowId, bool)>) {
        for (id, is_minimized) in lowest_first {
            if self.at(id).is_some() {
                self.put_on_top(id, is_minimized);
                self.was_used(id);
            }
        }

        self.keep_the_families_together();
    }

    pub fn belongs_to(&mut self, id: WindowId, parent: Option<WindowId>) {
        let is_its_own_elder =
            parent.is_some_and(|parent| self.elders(parent).any(|elder| elder == id));

        if !is_its_own_elder
            && let Some(window) = self.window_mut(id)
            && window.parent != parent
        {
            window.parent = parent;
            self.keep_the_families_together();
        }
    }

    pub fn stays_on_top(&mut self, id: WindowId, stays_on_top: bool) {
        let head = self.head_of(id);

        if let Some(window) = self.window_mut(head) {
            window.stays_on_top = stays_on_top;
            self.keep_the_families_together();
        }
    }

    pub fn send_behind(&mut self, id: WindowId) {
        let head = self.head_of(id);

        if let Some(at) = self.at(head) {
            let mut window = self.lowest_first.remove(at);

            window.stays_on_top = false;
            self.lowest_first.insert(0, window);
        }

        if let Some(at) = self.used_last.iter().position(|used| *used == head) {
            let used = self.used_last.remove(at);

            self.used_last.insert(0, used);
        }

        self.keep_the_families_together();
    }

    pub fn looks_used(&self, id: WindowId) -> bool {
        self.focused().is_some_and(|focused| {
            focused.id == id || focused.is_modal && self.elders(focused.id).any(|elder| elder == id)
        })
    }

    pub fn head_of(&self, id: WindowId) -> WindowId {
        self.elders(id).last().unwrap_or(id)
    }

    pub fn is_of_the_family_of(&self, id: WindowId, elder: WindowId) -> bool {
        self.elders(id).any(|known| known == elder)
    }

    fn elders(&self, id: WindowId) -> impl Iterator<Item = WindowId> {
        iter::successors(Some(id), |id| self.window(*id)?.parent)
    }

    fn put_on_top(&mut self, id: WindowId, is_minimized: bool) {
        if let Some(at) = self.at(id) {
            let window = self.lowest_first.remove(at);

            self.lowest_first.push(Window {
                is_minimized,
                ..window
            });
        }
    }

    fn was_used(&mut self, id: WindowId) {
        self.used_last.retain(|used| *used != id);
        self.used_last.push(id);
    }

    pub(crate) fn keep_the_families_together(&mut self) {
        let mut left = std::mem::take(&mut self.lowest_first);

        while !left.is_empty() {
            let is_waiting = |window: &Window| {
                window
                    .parent
                    .is_some_and(|parent| left.iter().any(|other| other.id == parent))
            };
            let first = left
                .iter()
                .position(|window| !is_waiting(window))
                .unwrap_or_default();
            let mut placed = vec![left.remove(first)];

            while let Some(window) = placed.pop() {
                let children: Vec<Window> = left
                    .extract_if(.., |child| child.parent == Some(window.id))
                    .collect();

                self.lowest_first.push(window);
                placed.extend(children.into_iter().rev());
            }
        }

        let (on_top, below): (Vec<Window>, Vec<Window>) =
            self.lowest_first.iter().partition(|window| {
                self.window(self.head_of(window.id))
                    .is_some_and(|head| head.stays_on_top)
            });

        self.lowest_first = [self.floating_above(below), self.floating_above(on_top)].concat();
    }

    pub fn screens_changed(&mut self, before: &[Place<'_>], after: &[Place<'_>], free: &[Rect]) {
        let were_seen: Vec<(WindowId, Option<String>)> = self
            .all_here()
            .map(|window| (window.id, self.name_of_the_screen_below(window)))
            .collect();
        let mut came_back = Vec::new();

        let windows = &self.lowest_first;

        self.away
            .retain(|away| windows.iter().any(|window| window.id == away.window));

        let named = |places: &[Place<'_>], name: &str| {
            places
                .iter()
                .find(|(known, _)| *known == name)
                .map(|(_, area)| *area)
        };

        for window in &mut self.lowest_first {
            let away = self
                .away
                .iter()
                .position(|away| (away.window, away.put_at) == (window.id, window.floating.origin));
            let comes_back = away.and_then(|at| {
                let away = &self.away[at];

                let now = named(after, &away.screen)?;
                let is_as_it_was_put = away.shrunk_to.is_none_or(|size| {
                    window.floating.size == size && fits(away.place.size, now.size)
                });

                is_as_it_was_put.then(|| (shifted(away.place, away.origin, now.origin), away.desk))
            });

            if let Some((place, desk)) = comes_back {
                window.floating = place;

                if self.are_apart {
                    window.desk = desk;
                    came_back.push(window.id);
                }

                self.away.retain(|away| away.window != window.id);
                continue;
            }

            let Some((name, area)) = before
                .iter()
                .find(|(_, area)| area.holds(middle_of(window.floating)))
            else {
                continue;
            };

            if let Some(now) = named(after, name) {
                window.floating = shifted(window.floating, area.origin, now.origin);

                if let Some(at) = away {
                    self.away[at].put_at = window.floating.origin;
                }
            } else {
                self.away.retain(|away| away.window != window.id);
                self.away.push(Away {
                    window: window.id,
                    screen: (*name).to_owned(),
                    place: window.floating,
                    origin: area.origin,
                    put_at: window.floating.origin,
                    shrunk_to: None,
                    desk: window.desk,
                });
            }
        }

        self.bring_within(after, free);
        self.stands_on(after);

        if !self.are_apart {
            return;
        }

        for (id, screen) in were_seen {
            let Some(window) = self.window(id).copied() else {
                continue;
            };
            let has_moved = self.name_of_the_screen_below(&window) != screen;
            let shown = self.shown_at(window.floating);

            if has_moved
                && !came_back.contains(&id)
                && let Some(window) = self.window_mut(id)
            {
                window.desk = window.desk.map(|_| shown);
            }
        }
    }

    fn stands_on(&mut self, places: &[Place<'_>]) {
        let mut known = std::mem::take(&mut self.screens);

        known.append(&mut self.gone);

        for (name, area) in places {
            let shown = known
                .iter()
                .position(|screen| screen.name == *name)
                .map(|at| known.remove(at).shown)
                .filter(|_| self.are_apart);

            self.screens.push(Screen {
                name: (*name).to_owned(),
                area: *area,
                shown: shown.unwrap_or(self.shown),
            });
        }

        self.gone = known;
    }

    pub(crate) fn name_of_the_screen_below(&self, window: &Window) -> Option<String> {
        self.screen_at(window.floating)
            .map(|at| self.screens[at].name.clone())
    }

    pub fn makes_way(&mut self, before: Rect, now: Rect) {
        for Window { id, floating, .. } in &mut self.lowest_first {
            if !before.contains(floating) || now.contains(floating) || now.is_empty() {
                continue;
            }

            let origin = floating.origin;

            *floating = whole_within(*floating, now);

            for away in &mut self.away {
                if (away.window, away.put_at) == (*id, origin) {
                    away.put_at = floating.origin;
                }
            }
        }
    }

    fn bring_within(&mut self, screens: &[Place<'_>], free: &[Rect]) {
        for window in &mut self.lowest_first {
            let Rect { origin, size } = window.floating;
            let (last_x, last_y) = (window.floating.right() - 1, window.floating.bottom() - 1);

            let corners = [
                origin,
                Point {
                    x: last_x,
                    ..origin
                },
                Point {
                    y: last_y,
                    ..origin
                },
                Point {
                    x: last_x,
                    y: last_y,
                },
            ];
            let is_seen = corners
                .iter()
                .all(|corner| screens.iter().any(|(_, screen)| screen.holds(*corner)));
            let middle = middle_of(window.floating);
            let home = screens
                .iter()
                .position(|(_, screen)| screen.holds(middle))
                .or_else(|| {
                    screens
                        .iter()
                        .position(|(_, screen)| screen.meets(&window.floating))
                })
                .unwrap_or(0);
            let room = screens.get(home).zip(free.get(home));

            let Some(((name, screen), free)) =
                room.filter(|(_, free)| !is_seen && !free.is_empty())
            else {
                continue;
            };

            window.floating = whole_within(window.floating, *free);

            let shrunk = window.floating.size;
            let known = self
                .away
                .iter_mut()
                .find(|away| (away.window, away.put_at) == (window.id, origin));

            if let Some(away) = known {
                away.put_at = window.floating.origin;
                away.shrunk_to = away.shrunk_to.map(|_| shrunk);
            } else if shrunk != size {
                self.away.retain(|away| away.window != window.id);
                self.away.push(Away {
                    window: window.id,
                    screen: (*name).to_owned(),
                    place: Rect { origin, size },
                    origin: screen.origin,
                    put_at: window.floating.origin,
                    shrunk_to: Some(shrunk),
                    desk: window.desk,
                });
            }
        }
    }

    pub fn latest_first(&self) -> Vec<(WindowId, bool)> {
        let (minimized, shown): (Vec<&Window>, Vec<&Window>) = self
            .used_last
            .iter()
            .rev()
            .filter_map(|id| self.window(*id))
            .partition(|window| window.is_minimized);

        shown
            .into_iter()
            .chain(minimized)
            .map(|window| (window.id, window.is_minimized))
            .collect()
    }

    pub fn latest_first_here(&self) -> Vec<(WindowId, bool)> {
        let mut here = self.latest_first();

        here.retain(|(window, _)| self.is_here(*window));
        here
    }

    pub(crate) fn windows_used_last(&self) -> impl DoubleEndedIterator<Item = &Window> {
        self.used_last.iter().filter_map(|id| self.window(*id))
    }

    pub fn window_mut(&mut self, id: WindowId) -> Option<&mut Window> {
        let at = self.at(id)?;

        self.lowest_first.get_mut(at)
    }

    pub fn window(&self, id: WindowId) -> Option<&Window> {
        self.lowest_first.get(self.at(id)?)
    }

    pub fn focused(&self) -> Option<&Window> {
        self.used_last
            .iter()
            .rev()
            .filter_map(|id| self.window(*id))
            .find(|window| self.is_seen(window))
    }

    pub fn is_seen(&self, window: &Window) -> bool {
        if window.parent.is_none() {
            return !window.is_minimized
                && window
                    .desk
                    .is_none_or(|desk| desk == self.shown_at(window.floating));
        }

        self.is_here(window.id)
            && self
                .elders(window.id)
                .filter_map(|elder| self.window(elder))
                .all(|elder| !elder.is_minimized)
    }

    pub fn on_the_desk(&self, desk: u32) -> impl Iterator<Item = &Window> {
        self.lowest_first.iter().filter(move |window| {
            self.desk_of(window.id).is_none_or(|on| on == desk)
                && self
                    .elders(window.id)
                    .filter_map(|elder| self.window(elder))
                    .all(|elder| !elder.is_minimized)
        })
    }

    pub fn all_here(&self) -> impl Iterator<Item = &Window> {
        self.lowest_first
            .iter()
            .filter(|window| self.is_here(window.id))
    }

    pub fn lowest_first(&self) -> impl DoubleEndedIterator<Item = &Window> {
        self.lowest_first
            .iter()
            .filter(|window| self.is_seen(window))
    }

    fn at(&self, id: WindowId) -> Option<usize> {
        self.lowest_first.iter().position(|window| window.id == id)
    }
}

pub fn with_its_bar_in_reach(window: Rect, bar: i32, free: Rect, rooms: &[Rect]) -> Point {
    const BARS_WIDE_ENOUGH_TO_GRAB: i32 = 4;

    let Rect { origin, size } = window;
    let y = origin.y.min(free.bottom() - bar).max(free.origin.y);
    let piece = size.width.min(bar.saturating_mul(BARS_WIDE_ENOUGH_TO_GRAB));

    let strip = Rect {
        origin: Point { x: origin.x, y },
        size: Size {
            width: size.width,
            height: bar,
        },
    };

    let is_in_reach = rooms.iter().any(|room| {
        room.shared_with(&strip)
            .is_some_and(|shared| shared.size.width >= piece && shared.size.height >= bar)
    });
    let x = if is_in_reach {
        origin.x
    } else {
        origin
            .x
            .min(free.right() - piece)
            .max(free.origin.x + piece - size.width)
    };

    Point { x, y }
}

pub fn whole_within(window: Rect, free: Rect) -> Rect {
    let Rect { origin, size } = window;
    let size = Size {
        width: size.width.min(free.size.width),
        height: size.height.min(free.size.height),
    };

    Rect {
        origin: Point {
            x: origin.x.min(free.right() - size.width).max(free.origin.x),
            y: origin.y.min(free.bottom() - size.height).max(free.origin.y),
        },
        size,
    }
}

const fn fits(size: Size, room: Size) -> bool {
    size.width <= room.width && size.height <= room.height
}

const fn middle_of(area: Rect) -> Point {
    Point {
        x: area.origin.x.saturating_add(area.size.width / 2),
        y: area.origin.y.saturating_add(area.size.height / 2),
    }
}

const fn shifted(place: Rect, from: Point, to: Point) -> Rect {
    Rect {
        origin: Point {
            x: place.origin.x.saturating_add(to.x.saturating_sub(from.x)),
            y: place.origin.y.saturating_add(to.y.saturating_sub(from.y)),
        },
        size: place.size,
    }
}

#[cfg(test)]
mod tests {
    use vde_core::{Rect, Size};

    use super::{Desktop, with_its_bar_in_reach};
    use crate::window::{Placement, Window, WindowId};

    const LEFT: Rect = Rect::new(0, 0, 1000, 800);
    const RIGHT: Rect = Rect::new(1000, 0, 1000, 800);
    const BOTH: [(&str, Rect); 2] = [("DP-1", LEFT), ("DP-2", RIGHT)];

    fn with_windows(ids: impl IntoIterator<Item = u64>) -> Desktop {
        let mut desktop = Desktop::default();

        for id in ids {
            desktop.open(Window {
                id: WindowId(id),
                floating: Rect::new(0, 0, 10, 10),
                ..Window::default()
            });
        }

        desktop
    }

    fn focused(desktop: &Desktop) -> Option<WindowId> {
        desktop.focused().map(|window| window.id)
    }

    #[test]
    fn a_window_is_moved_only_as_far_as_its_title_bar_is_out_of_reach() {
        let left = Rect::new(0, 30, 1000, 770);
        let right = Rect::new(1000, 0, 1000, 800);

        let at = |x, y| {
            let origin = with_its_bar_in_reach(Rect::new(x, y, 400, 300), 40, left, &[left, right]);

            (origin.x, origin.y)
        };

        assert_eq!(at(100, 100), (100, 100));
        assert_eq!(at(100, -200), (100, 30));
        assert_eq!(at(100, 900), (100, 760));
        assert_eq!(at(-200, 100), (-200, 100));
        assert_eq!(at(-380, 100), (-240, 100));
        assert_eq!(at(980, 100), (980, 100));
    }

    #[test]
    fn windows_are_put_back_in_the_order_they_had_and_what_came_since_stays_above() {
        let ids = |desktop: &Desktop| {
            desktop
                .lowest_first
                .iter()
                .map(|window| window.id.0)
                .collect::<Vec<_>>()
        };
        let mut desktop = with_windows([1, 2, 3]);

        let before = desktop.order();

        desktop.raise(WindowId(1));
        desktop.open(Window {
            id: WindowId(4),
            floating: Rect::new(0, 0, 10, 10),
            ..Window::default()
        });

        assert_eq!(ids(&desktop), [2, 3, 1, 4]);

        desktop.close(WindowId(2));
        desktop.put_in_order(&before);

        assert_eq!(ids(&desktop), [1, 3, 4]);

        desktop.close(WindowId(4));

        assert_eq!(focused(&desktop), Some(WindowId(3)));
    }

    #[test]
    fn a_window_goes_below_those_it_lay_below_and_leaves_the_keys_to_them() {
        let mut desktop = with_windows([1, 2, 3, 4]);

        desktop.goes_below(WindowId(4), &[WindowId(3), WindowId(2)]);

        assert_eq!(seen(&desktop), [1, 4, 2, 3]);
        assert_eq!(focused(&desktop), Some(WindowId(3)));

        desktop.goes_below(WindowId(1), &[WindowId(3)]);
        desktop.goes_below(WindowId(3), &[]);
        desktop.goes_below(WindowId(9), &[WindowId(1)]);

        assert_eq!(seen(&desktop), [1, 4, 2, 3]);
    }

    #[test]
    fn a_window_that_is_turned_to_has_the_keys_and_stays_where_it_lies() {
        let mut desktop = with_windows([1, 2, 3]);

        desktop.turns_to(WindowId(1));

        assert_eq!(focused(&desktop), Some(WindowId(1)));
        assert_eq!(seen(&desktop), [1, 2, 3]);
    }

    #[test]
    fn closing_the_focused_window_focuses_the_one_used_before_it() {
        let mut desktop = with_windows([1, 2, 3]);

        desktop.raise(WindowId(1));

        assert_eq!(focused(&desktop), Some(WindowId(1)));

        desktop.close(WindowId(1));

        assert_eq!(focused(&desktop), Some(WindowId(3)));
    }

    fn seen(desktop: &Desktop) -> Vec<u64> {
        desktop.lowest_first().map(|window| window.id.0).collect()
    }

    #[test]
    fn a_child_stays_above_its_parent_and_the_parent_can_still_be_used() {
        let mut desktop = with_windows([1, 2, 3, 4]);

        desktop.belongs_to(WindowId(2), Some(WindowId(1)));
        desktop.belongs_to(WindowId(4), Some(WindowId(2)));
        desktop.belongs_to(WindowId(1), Some(WindowId(4)));

        assert_eq!(seen(&desktop), [1, 2, 4, 3]);

        desktop.raise(WindowId(1));

        assert_eq!(seen(&desktop), [3, 1, 2, 4]);
        assert_eq!(focused(&desktop), Some(WindowId(1)));

        desktop.raise(WindowId(3));
        desktop.raise(WindowId(4));

        assert_eq!(seen(&desktop), [3, 1, 2, 4]);
        assert_eq!(focused(&desktop), Some(WindowId(4)));
        assert_eq!(desktop.head_of(WindowId(4)), WindowId(1));

        desktop.window_mut(WindowId(1)).unwrap().is_minimized = true;

        assert_eq!(seen(&desktop), [3]);
        assert_eq!(focused(&desktop), Some(WindowId(3)));

        desktop.raise(WindowId(1));
        desktop.close(WindowId(1));
        desktop.raise(WindowId(3));

        assert_eq!(seen(&desktop), [2, 4, 3]);
    }

    #[test]
    fn a_window_that_says_its_parent_again_leaves_all_windows_where_they_are() {
        let mut desktop = with_windows([1, 2, 3, 4]);

        desktop.belongs_to(WindowId(2), Some(WindowId(1)));
        desktop.window_mut(WindowId(1)).unwrap().placement = Placement::Arranged;
        desktop.raise(WindowId(3));
        desktop.raise(WindowId(2));

        let order = seen(&desktop);

        desktop.belongs_to(WindowId(4), None);

        assert_eq!(seen(&desktop), order);

        desktop.belongs_to(WindowId(2), Some(WindowId(1)));

        assert_eq!(seen(&desktop), order);
    }

    #[test]
    fn a_window_that_stays_on_top_is_above_those_used_and_opened_after_it() {
        let mut desktop = with_windows([1, 2, 3]);

        desktop.belongs_to(WindowId(2), Some(WindowId(1)));
        desktop.stays_on_top(WindowId(2), true);
        desktop.raise(WindowId(3));

        assert_eq!(seen(&desktop), [3, 1, 2]);
        assert_eq!(focused(&desktop), Some(WindowId(3)));

        desktop.open(Window {
            id: WindowId(4),
            ..Window::default()
        });

        assert_eq!(seen(&desktop), [3, 4, 1, 2]);

        desktop.stays_on_top(WindowId(1), false);
        desktop.raise(WindowId(3));

        assert_eq!(seen(&desktop), [4, 1, 2, 3]);
    }

    #[test]
    fn a_child_that_has_to_be_answered_first_is_used_instead_of_its_parent() {
        let mut desktop = with_windows([1, 2, 3]);

        desktop.belongs_to(WindowId(2), Some(WindowId(1)));
        desktop.window_mut(WindowId(2)).unwrap().is_modal = true;
        desktop.raise(WindowId(1));

        assert_eq!(focused(&desktop), Some(WindowId(2)));
        assert_eq!(seen(&desktop), [3, 1, 2]);
        assert_eq!(
            [1, 2, 3].map(|id| desktop.is_kept_waiting(WindowId(id))),
            [true, false, false]
        );
    }

    #[test]
    fn a_child_opens_in_the_middle_of_its_parent_and_within_the_screen() {
        let desktop = Desktop::default();
        let free = Rect::new(0, 0, 1000, 700);
        let size = Size {
            width: 200,
            height: 100,
        };

        for (parent, x, y) in [
            (Rect::new(300, 200, 400, 300), 400, 300),
            (Rect::new(900, 650, 90, 40), 800, 600),
            (Rect::new(-300, -200, 300, 200), 0, 0),
        ] {
            assert_eq!(
                desktop.place_over(size, parent, free),
                Rect::new(x, y, 200, 100)
            );
        }
    }

    #[test]
    fn a_minimized_window_is_seen_and_focused_again_once_it_is_raised() {
        let mut desktop = with_windows([1, 2]);

        desktop.window_mut(WindowId(2)).unwrap().is_minimized = true;

        assert_eq!(seen(&desktop), [1]);
        assert_eq!(focused(&desktop), Some(WindowId(1)));

        desktop.raise(WindowId(2));

        assert_eq!(seen(&desktop), [1, 2]);
        assert_eq!(focused(&desktop), Some(WindowId(2)));
    }

    #[test]
    fn a_window_opens_in_the_middle_and_beside_one_that_is_there_already() {
        let free = Rect::new(100, 50, 110, 210);
        let size = Size {
            width: 10,
            height: 10,
        };
        let vast = Size {
            width: 500,
            height: 500,
        };
        let mut desktop = Desktop::default();

        for (id, left) in [(1, 150), (2, 182), (3, 100)] {
            let floating = desktop.place_for(size, free);

            assert_eq!(floating.origin.x, left);

            desktop.open(Window {
                id: WindowId(id),
                floating,
                ..Window::default()
            });
        }

        assert_eq!(Desktop::default().place_for(vast, free).origin, free.origin);
    }

    #[test]
    fn many_windows_each_open_at_a_place_of_their_own_and_within_the_screen() {
        let free = Rect::new(0, 0, 1920, 1032);
        let size = Size {
            width: 1350,
            height: 720,
        };
        let mut desktop = Desktop::default();

        for id in 1..=40 {
            let floating = desktop.place_for(size, free);

            assert!(free.contains(&floating), "{floating:?}");
            assert!(
                desktop
                    .lowest_first()
                    .all(|window| window.floating.origin != floating.origin)
            );

            desktop.open(Window {
                id: WindowId(id),
                floating,
                ..Window::default()
            });
        }
    }

    #[test]
    fn a_window_opens_in_the_middle_of_an_empty_desktop_whatever_lies_on_the_others() {
        let free = Rect::new(0, 0, 1000, 800);
        let size = Size {
            width: 400,
            height: 400,
        };
        let mut desktop = Desktop::default();

        let middle = desktop.place_for(size, free);

        desktop.open(Window {
            id: WindowId(1),
            floating: middle,
            desk: Some(1),
            ..Window::default()
        });

        assert_eq!(desktop.place_for(size, free), middle);
    }

    #[test]
    fn a_window_that_reaches_past_the_screens_is_brought_back_and_others_stay() {
        let free = [Rect::new(0, 32, 1000, 768), RIGHT];
        let mut desktop = Desktop::default();

        for (id, floating) in [
            (1, Rect::new(900, 100, 200, 100)),
            (2, Rect::new(1950, 700, 200, 200)),
            (3, Rect::new(-50, 0, 1080, 100)),
            (4, Rect::new(5000, 0, 200, 100)),
        ] {
            desktop.open(Window {
                id: WindowId(id),
                floating,
                ..Window::default()
            });
        }

        desktop.bring_within(&BOTH, &free);

        let places: Vec<Rect> = desktop
            .lowest_first()
            .map(|window| window.floating)
            .collect();

        assert_eq!(
            places,
            [
                Rect::new(900, 100, 200, 100),
                Rect::new(1800, 600, 200, 200),
                Rect::new(0, 32, 1000, 100),
                Rect::new(800, 32, 200, 100),
            ]
        );
    }

    #[test]
    fn a_window_makes_way_for_a_panel_that_comes_and_one_put_across_the_edge_stays() {
        let whole = Rect::new(0, 0, 1000, 800);
        let mut desktop = Desktop::default();

        for (id, floating) in [
            (1, Rect::new(100, 100, 400, 700)),
            (2, Rect::new(100, 100, 400, 300)),
            (3, Rect::new(100, 700, 400, 300)),
            (4, Rect::new(100, 20, 400, 780)),
            (5, Rect::new(100, 0, 400, 800)),
        ] {
            desktop.open(Window {
                id: WindowId(id),
                floating,
                ..Window::default()
            });
        }

        desktop.makes_way(whole, Rect::new(0, 0, 1000, 750));

        let stand: Vec<(i32, i32)> = desktop
            .lowest_first()
            .map(|window| (window.floating.origin.y, window.floating.size.height))
            .collect();

        assert_eq!(
            stand,
            [(50, 700), (100, 300), (700, 300), (0, 750), (0, 750)]
        );
    }

    #[test]
    fn a_window_that_is_gone_changes_nothing() {
        let mut desktop = with_windows([1, 2]);

        let before = desktop.clone();

        desktop.raise(WindowId(9));

        assert_eq!(desktop.close(WindowId(9)), None);
        assert_eq!(desktop, before);
    }

    #[test]
    fn a_window_comes_back_with_its_screen_unless_it_was_moved_meanwhile() {
        let both = BOTH;
        let at = |desktop: &Desktop, id: u64| {
            let origin = desktop.window(WindowId(id)).unwrap().floating.origin;

            (origin.x, origin.y)
        };
        let mut desktop = Desktop::default();

        for (id, x) in [(1, 100), (2, 1100), (3, 1500)] {
            desktop.open(Window {
                id: WindowId(id),
                floating: Rect::new(x, 50, 300, 200),
                ..Window::default()
            });
        }

        desktop.screens_changed(&both, &both[..1], &[LEFT]);

        assert_eq!(
            [1, 2, 3].map(|id| at(&desktop, id)),
            [(100, 50), (700, 50), (700, 50)]
        );

        desktop.window_mut(WindowId(3)).unwrap().floating.origin.x = 20;
        desktop.screens_changed(&both[..1], &both, &[LEFT, RIGHT]);

        assert_eq!(
            [1, 2, 3].map(|id| at(&desktop, id)),
            [(100, 50), (1100, 50), (20, 50)]
        );

        desktop.screens_changed(&both, &[("DP-2", LEFT)], &[LEFT]);

        assert_eq!([1, 2].map(|id| at(&desktop, id)), [(100, 50), (100, 50)]);

        desktop.screens_changed(&[("DP-2", LEFT)], &both, &[LEFT, RIGHT]);

        assert_eq!([1, 2].map(|id| at(&desktop, id)), [(100, 50), (1100, 50)]);
    }

    #[test]
    fn a_window_too_large_for_a_screen_made_smaller_shrinks_there_and_grows_back() {
        const SMALLER: Rect = Rect::new(1000, 0, 800, 600);

        let whole = Rect::new(1050, 0, 900, 780);
        let small = Rect::new(1100, 100, 200, 100);
        let smaller = [("DP-1", LEFT), ("DP-2", SMALLER)];
        let free = [LEFT, Rect::new(1000, 0, 800, 560)];
        let places =
            |desktop: &Desktop| [1, 2].map(|id| desktop.window(WindowId(id)).unwrap().floating);
        let mut desktop = Desktop::default();

        for (id, floating) in [(1, whole), (2, small)] {
            desktop.open(Window {
                id: WindowId(id),
                floating,
                ..Window::default()
            });
        }

        desktop.screens_changed(&BOTH, &smaller, &free);

        assert_eq!(places(&desktop), [free[1], small]);

        desktop.screens_changed(&smaller, &smaller, &free);

        assert_eq!(places(&desktop), [free[1], small]);

        desktop.screens_changed(&smaller, &BOTH, &[LEFT, Rect::new(1000, 0, 1000, 750)]);

        assert_eq!(places(&desktop), [whole, small]);

        desktop.screens_changed(&BOTH, &smaller, &free);
        desktop.window_mut(WindowId(1)).unwrap().floating.size.width = 500;
        desktop.screens_changed(&smaller, &BOTH, &[LEFT, RIGHT]);

        assert_eq!(places(&desktop)[0].size.width, 500);
    }

    #[test]
    fn a_window_is_seen_on_its_own_desk_and_brought_up_there() {
        let mut desktop = with_windows([1, 2, 3]);

        desktop.has_desks(3);
        desktop.send(WindowId(1), Some(0));
        desktop.send(WindowId(2), Some(1));

        assert_eq!(seen(&desktop), [1, 3]);

        assert!(desktop.go_to(1, ""));
        assert_eq!(seen(&desktop), [2, 3]);
        assert!(!desktop.go_to(1, "") && !desktop.go_to(3, ""));

        desktop.raise(WindowId(1));

        assert_eq!(desktop.shown_on(""), 0);
        assert_eq!(focused(&desktop), Some(WindowId(1)));
        assert_eq!(desktop.desk_beside(true, ""), None);
        assert_eq!(desktop.desk_beside(false, ""), Some(1));

        desktop.go_to(1, "");
        desktop.has_desks(1);

        assert_eq!(seen(&desktop).len(), 3);
    }

    #[test]
    fn a_child_is_where_its_parent_is_and_does_not_take_the_person_there() {
        let mut desktop = with_windows([1, 2]);

        desktop.has_desks(2);
        desktop.send(WindowId(1), Some(1));
        desktop.send(WindowId(2), Some(0));
        desktop.open(Window {
            id: WindowId(3),
            parent: Some(WindowId(1)),
            desk: Some(0),
            ..Window::default()
        });

        assert_eq!((desktop.shown_on(""), seen(&desktop)), (0, vec![2]));

        desktop.send(WindowId(3), Some(0));

        assert_eq!(seen(&desktop).len(), 3);
    }

    fn on_two_screens() -> Desktop {
        let mut desktop = Desktop::default();

        desktop.has_desks(3);
        desktop.stand_apart(true);
        desktop.screens_changed(&[], &BOTH, &[LEFT, RIGHT]);

        for (id, x) in [(1, 100), (2, 1100), (3, 1500)] {
            desktop.open(Window {
                id: WindowId(id),
                floating: Rect::new(x, 50, 300, 200),
                desk: Some(0),
                ..Window::default()
            });
        }

        desktop
    }

    #[test]
    fn each_screen_goes_to_another_desk_alone_where_they_stand_apart() {
        let mut desktop = on_two_screens();

        assert!(desktop.go_to(2, "DP-2"));
        assert_eq!(seen(&desktop), [1]);
        assert_eq!(["DP-1", "DP-2"].map(|name| desktop.shown_on(name)), [0, 2]);

        desktop.send(WindowId(2), Some(2));
        desktop.go_to(1, "DP-1");

        assert_eq!(seen(&desktop), [2]);

        desktop.raise(WindowId(1));

        assert_eq!(seen(&desktop), [2, 1]);
        assert_eq!(focused(&desktop), Some(WindowId(1)));

        desktop.go_to(0, "DP-2");

        assert_eq!(focused(&desktop), Some(WindowId(3)));

        desktop.stand_apart(false);
        desktop.go_to(2, "DP-2");

        assert_eq!(seen(&desktop), [2]);
        assert_eq!(desktop.shown_on("DP-1"), 2);
    }

    #[test]
    fn a_window_that_goes_to_another_screen_stays_seen_there() {
        let mut desktop = on_two_screens();

        desktop.go_to(2, "DP-2");
        desktop.lies_at(WindowId(1), Rect::new(1200, 50, 300, 200));

        assert_eq!(desktop.desk_of(WindowId(1)), Some(2));
        assert_eq!(seen(&desktop), [1]);

        desktop.lies_at(WindowId(2), Rect::new(0, 50, 300, 200));

        assert_eq!(desktop.desk_of(WindowId(2)), Some(0));
        assert_eq!(seen(&desktop), [1, 2]);

        desktop.lies_at(WindowId(3), Rect::new(0, 50, 300, 200));
        desktop.go_to(1, "DP-1");
        desktop.lies_at(WindowId(3), Rect::new(1500, 50, 300, 200));

        assert_eq!(desktop.desk_of(WindowId(3)), Some(0));
    }

    #[test]
    fn what_was_seen_on_a_screen_that_goes_is_seen_on_the_other_and_goes_back_with_it() {
        let mut desktop = on_two_screens();

        desktop.go_to(2, "DP-2");
        desktop.send(WindowId(2), Some(2));
        desktop.screens_changed(&BOTH, &BOTH[..1], &[LEFT]);

        assert_eq!(seen(&desktop), [1, 2, 3]);

        desktop.go_to(1, "DP-1");
        desktop.screens_changed(&BOTH[..1], &BOTH, &[LEFT, RIGHT]);

        assert_eq!(desktop.shown_on("DP-2"), 2);
        assert_eq!(seen(&desktop), [2]);
        assert_eq!(desktop.desk_of(WindowId(3)), Some(0));
    }
}
