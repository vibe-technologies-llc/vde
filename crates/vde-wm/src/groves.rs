use vde_core::{Edge, Point, Rect, Size};

use crate::{
    desktop::{Desktop, Place},
    tree::{Path, Spot, There, Tree},
    window::{Placement, Window, WindowId},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Root {
    pub screen: String,
    pub desk: u32,
    pub path: Path,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Groves(Vec<Grove>);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Grove {
    screen: String,
    desk: u32,
    tree: Tree,
}

impl Groves {
    pub fn without(&mut self, window: WindowId) {
        for grove in &mut self.0 {
            grove.tree.take(window);
        }

        self.0.retain(|grove| !grove.tree.is_empty());
    }

    fn on(&self, screen: &str, desk: u32) -> Option<&Tree> {
        self.0
            .iter()
            .find(|grove| (grove.screen.as_str(), grove.desk) == (screen, desk))
            .map(|grove| &grove.tree)
    }

    fn on_mut(&mut self, screen: &str, desk: u32) -> &mut Tree {
        let known = self
            .0
            .iter()
            .position(|grove| (grove.screen.as_str(), grove.desk) == (screen, desk));
        let at = known.unwrap_or_else(|| {
            self.0.push(Grove {
                screen: screen.to_owned(),
                desk,
                tree: Tree::default(),
            });
            self.0.len() - 1
        });

        &mut self.0[at].tree
    }
}

const fn with_half_a_gap_around(free: Rect, gap: i32) -> Rect {
    let half = gap - gap / 2;

    Rect::new(
        free.origin.x + half,
        free.origin.y + half,
        free.size.width - gap,
        free.size.height - gap,
    )
}

fn within_half_a_gap(area: Rect, gap: i32) -> Rect {
    let half = gap / 2;

    Rect::new(
        area.origin.x + half,
        area.origin.y + half,
        (area.size.width - gap).max(1),
        (area.size.height - gap).max(1),
    )
}

impl Desktop {
    pub fn keeps_a_gap(&mut self, gap: i32) {
        self.gap = gap.max(0);
    }

    const fn ground(&self, free: Rect) -> Rect {
        with_half_a_gap_around(free, self.gap)
    }

    pub fn is_alone(&self, window: WindowId, (screen, desk): (&str, u32)) -> bool {
        self.groves
            .on(screen, desk)
            .is_none_or(|tree| !tree.has_another(window, &|other| self.takes_room(other)))
    }

    pub fn is_alone_at_home(&self, window: WindowId) -> bool {
        self.window(window)
            .and_then(|known| self.home_of(known))
            .is_none_or(|(screen, desk)| self.is_alone(window, (&screen, desk)))
    }

    pub fn is_rooted(&self, window: WindowId) -> bool {
        self.groves.0.iter().any(|grove| grove.tree.holds(window))
    }

    pub fn root_of(&self, window: WindowId) -> Option<Root> {
        let home = self.window(window).and_then(|known| self.home_of(known));
        let is_at_home = |grove: &&Grove| home == Some((grove.screen.clone(), grove.desk));
        let holding = || {
            self.groves
                .0
                .iter()
                .filter(|grove| grove.tree.holds(window))
        };

        let grove = holding().find(is_at_home).or_else(|| holding().next())?;

        Some(Root {
            screen: grove.screen.clone(),
            desk: grove.desk,
            path: grove.tree.path_to(window)?,
        })
    }

    pub fn roots_were(&mut self, roots: Vec<(Root, WindowId)>) {
        let mut left = roots;

        while let Some((Root { screen, desk, .. }, _)) = left.first().cloned() {
            let leaves: Vec<(Path, WindowId)> = left
                .extract_if(.., |(root, _)| (&root.screen, root.desk) == (&screen, desk))
                .map(|(root, window)| (root.path, window))
                .collect();

            *self.groves.on_mut(&screen, desk) = Tree::grown(&leaves);
        }
    }

    pub fn stands_in(&mut self, before: WindowId, now: WindowId) {
        for grove in &mut self.groves.0 {
            grove.tree.stands_in(before, now);
        }
    }

    pub fn uproot(&mut self, window: WindowId) {
        self.groves.without(window);
    }

    pub fn has_no_trees(&mut self) {
        self.groves = Groves::default();
    }

    pub fn root(&mut self, window: WindowId, free: &[Place<'_>]) {
        let home = self.window(window).and_then(|known| self.home_of(known));
        let Some((screen, desk)) = home else {
            return;
        };

        let is_there_already = self
            .groves
            .on(&screen, desk)
            .is_some_and(|tree| tree.holds(window));

        if is_there_already {
            return;
        }

        let free = free
            .iter()
            .find(|(name, _)| *name == screen)
            .map_or_else(Rect::default, |(_, free)| *free);
        let seen = self.tree_seen_by(window, &screen, desk);

        let room = seen.room_for_another(self.used_last_in(&seen), self.ground(free));

        self.groves.on_mut(&screen, desk).put(window, room);
    }

    pub fn keeps_the_trees(&mut self, free: &[Place<'_>]) {
        let rooted: Vec<(WindowId, (String, u32))> = self
            .windows_used_last()
            .filter(|window| {
                window.placement == Placement::Arranged
                    || matches!(
                        window.placement,
                        Placement::Maximized | Placement::Fullscreen
                    ) && self.is_rooted(window.id)
            })
            .filter_map(|window| Some((window.id, self.home_of(window)?)))
            .collect();
        let known: Vec<WindowId> = self.windows_used_last().map(|window| window.id).collect();

        for Grove { screen, desk, tree } in &mut self.groves.0 {
            let is_at_home = |window: WindowId| {
                rooted
                    .iter()
                    .any(|(id, home)| *id == window && (&home.0, home.1) == (&*screen, *desk))
            };

            let is_there = free.iter().any(|(name, _)| name == screen);

            for window in &known {
                let is_rooted = rooted.iter().any(|(id, _)| id == window);

                if !is_rooted || is_there && !is_at_home(*window) {
                    tree.take(*window);
                }
            }
        }

        self.groves.0.retain(|grove| !grove.tree.is_empty());

        for (window, _) in &rooted {
            self.root(*window, free);
        }

        if !rooted.is_empty() {
            self.keep_the_families_together();
        }
    }

    pub fn area_of(&self, window: &Window, output: Rect, free: Rect) -> Rect {
        if window.placement == Placement::Arranged {
            self.area_and_gap_around(window, free)
                .map_or(window.floating, |(area, is_alone)| {
                    if is_alone {
                        free
                    } else {
                        within_half_a_gap(area, self.gap)
                    }
                })
        } else {
            window.area(output, free, self.split_around(window))
        }
    }

    pub fn area_with_its_gap(&self, window: &Window, free: Rect) -> Option<Rect> {
        self.area_and_gap_around(window, free)
            .map(|(area, is_alone)| if is_alone { free } else { area })
    }

    fn area_and_gap_around(&self, window: &Window, free: Rect) -> Option<(Rect, bool)> {
        let (screen, desk) = self.home_of(window)?;
        let is_there = |other| other == window.id || self.takes_room(other);

        let tree = self.groves.on(&screen, desk)?;

        Some((
            tree.area_of(window.id, self.ground(free), &is_there)?,
            !tree.has_another(window.id, &is_there),
        ))
    }

    fn area_among(&self, seen: &Tree, window: WindowId, free: Rect) -> Rect {
        if !seen.has_another(window, &|_| true) {
            return free;
        }

        seen.area_of(window, self.ground(free), &|_| true)
            .map_or(free, |area| within_half_a_gap(area, self.gap))
    }

    pub fn area_for_another(
        &self,
        window: WindowId,
        (screen, desk): (&str, u32),
        free: Rect,
    ) -> Rect {
        let mut seen = self.tree_seen_by(window, screen, desk);

        let room = seen.room_for_another(self.used_last_in(&seen), self.ground(free));

        seen.put(window, room);
        self.area_among(&seen, window, free)
    }

    pub fn takes_the_spot(&mut self, window: WindowId, spot: Spot) {
        let home = self.window(window).and_then(|known| self.home_of(known));

        if let Some((screen, desk)) = home {
            self.groves.without(window);
            self.groves.on_mut(&screen, desk).put(window, Some(spot));
        }
    }

    pub fn spot_at(
        &self,
        at: Point,
        window: WindowId,
        (screen, desk): (&str, u32),
        free: Rect,
    ) -> Spot {
        self.tree_seen_by(window, screen, desk)
            .spot_at(at, self.ground(free))
            .unwrap_or(Spot::Along(Edge::Right))
    }

    pub fn area_at_the_spot(
        &self,
        spot: Spot,
        window: WindowId,
        (screen, desk): (&str, u32),
        free: Rect,
    ) -> Rect {
        let mut seen = self.tree_seen_by(window, screen, desk);

        seen.put(window, Some(spot));
        self.area_among(&seen, window, free)
    }

    pub fn beside(&self, window: WindowId, toward: Edge, free: Rect) -> Option<WindowId> {
        let (tree, there) = self.tree_around(window)?;

        let found =
            tree.only(&|other| there.contains(&other))
                .beside(window, toward, self.ground(free));

        self.windows_used_last()
            .rev()
            .map(|used| used.id)
            .find(|used| found.contains(used))
    }

    pub fn exchange(&mut self, one: WindowId, other: WindowId) {
        for grove in &mut self.groves.0 {
            grove.tree.exchange(one, other);
        }
    }

    pub fn turn_around(&mut self, window: WindowId) -> bool {
        let there = self.those_with_room(window);

        self.tree_around_mut(window)
            .is_some_and(|tree| tree.turn_around(window, &|other| there.contains(&other)))
    }

    pub fn line_at(&self, window: WindowId, edge: Edge, free: Rect) -> Option<i32> {
        let (tree, there) = self.tree_around(window)?;

        tree.line_at(window, edge, self.ground(free), &|other| {
            there.contains(&other)
        })
    }

    pub fn room_around_the_line(&self, window: WindowId, edge: Edge, free: Rect) -> Option<Rect> {
        const THINNEST: i32 = 3;
        const THICKEST: i32 = 4;

        let (tree, there) = self.tree_around(window)?;

        let (at, parted) =
            tree.line_and_what_it_parts(window, edge, self.ground(free), &|other| {
                there.contains(&other)
            })?;
        let within = within_half_a_gap(parted, self.gap);
        let thick = self.gap.clamp(THINNEST, THICKEST);

        let start = at - thick + thick / 2;

        Some(match edge {
            Edge::Left | Edge::Right => {
                Rect::new(start, within.origin.y, thick, within.size.height)
            }

            Edge::Top | Edge::Bottom => Rect::new(within.origin.x, start, within.size.width, thick),
        })
    }

    pub fn lay_the_line(
        &mut self,
        window: WindowId,
        edge: Edge,
        at: Option<i32>,
        free: Rect,
        least: &dyn Fn(WindowId) -> Size,
    ) -> bool {
        let with_room = self.those_with_room(window);
        let (free, gap) = (self.ground(free), self.gap);

        let there = There {
            is_there: &|other| with_room.contains(&other),
            least: &|other| {
                let Size { width, height } = least(other);

                Size {
                    width: width.saturating_add(gap),
                    height: height.saturating_add(gap),
                }
            },
        };

        self.tree_around_mut(window)
            .is_some_and(|tree| tree.lay_the_line(window, edge, at, free, &there))
    }

    pub fn is_led_from_its_far_edge(
        &self,
        led: WindowId,
        (window, edge): (WindowId, Edge),
        free: Rect,
    ) -> bool {
        let Some((tree, with_room)) = self.tree_around(window) else {
            return false;
        };
        let is_there = |other| with_room.contains(&other);
        let ground = self.ground(free);

        let parted = tree.line_and_what_it_parts(window, edge, ground, &is_there);

        parted
            .zip(tree.area_of(led, ground, &is_there))
            .is_some_and(|((at, parted), area)| {
                parted.contains(&area)
                    && match edge {
                        Edge::Left | Edge::Right => {
                            area.origin.x >= at && area.right() == parted.right()
                        }

                        Edge::Top | Edge::Bottom => {
                            area.origin.y >= at && area.bottom() == parted.bottom()
                        }
                    }
            })
    }

    fn tree_around(&self, window: WindowId) -> Option<(&Tree, Vec<WindowId>)> {
        let (screen, desk) = self.home_of(self.window(window)?)?;

        let tree = self
            .groves
            .on(&screen, desk)
            .filter(|tree| tree.holds(window))?;

        Some((tree, self.those_with_room(window)))
    }

    fn tree_around_mut(&mut self, window: WindowId) -> Option<&mut Tree> {
        let (screen, desk) = self.home_of(self.window(window)?)?;

        Some(self.groves.on_mut(&screen, desk)).filter(|tree| tree.holds(window))
    }

    fn those_with_room(&self, window: WindowId) -> Vec<WindowId> {
        self.windows_used_last()
            .filter(|other| other.id == window || !other.is_minimized)
            .map(|other| other.id)
            .collect()
    }

    pub(crate) fn floating_above(&self, lowest_first: Vec<Window>) -> Vec<Window> {
        let lies = |window: &Window| window.placement == Placement::Arranged;
        let floats =
            |window: &Window| matches!(window.placement, Placement::Floating | Placement::Tiled(_));

        if !lowest_first.iter().any(lies) {
            return lowest_first;
        }

        let homes: Vec<Option<(String, u32)>> = lowest_first
            .iter()
            .map(|window| self.home_of(window))
            .collect();
        let mut in_order: Vec<((usize, bool), Window)> = lowest_first
            .iter()
            .enumerate()
            .map(|(at, window)| {
                let last_below = (at + 1..lowest_first.len())
                    .rev()
                    .find(|other| lies(&lowest_first[*other]) && homes[*other] == homes[at])
                    .filter(|_| floats(window));

                (
                    last_below.map_or((at, false), |other| (other, true)),
                    *window,
                )
            })
            .collect();

        in_order.sort_by_key(|(place, _)| *place);
        in_order.into_iter().map(|(_, window)| window).collect()
    }

    pub fn home_of(&self, window: &Window) -> Option<(String, u32)> {
        Some((
            self.name_of_the_screen_below(window)?,
            self.desk_it_is_on(window),
        ))
    }

    fn takes_room(&self, window: WindowId) -> bool {
        self.window(window)
            .is_some_and(|window| !window.is_minimized)
    }

    fn tree_seen_by(&self, window: WindowId, screen: &str, desk: u32) -> Tree {
        self.groves
            .on(screen, desk)
            .map(|tree| tree.only(&|other| other != window && self.takes_room(other)))
            .unwrap_or_default()
    }

    fn used_last_in(&self, tree: &Tree) -> Option<WindowId> {
        self.windows_used_last()
            .map(|window| window.id)
            .rfind(|window| tree.holds(*window))
    }
}

#[cfg(test)]
mod tests {
    use vde_core::{Edge, Point, Rect, Size};

    use super::Root;
    use crate::{
        desktop::Desktop,
        tree::Spot,
        window::{Placement, Window, WindowId},
    };

    const LEFT: Rect = Rect::new(0, 0, 1000, 800);
    const RIGHT: Rect = Rect::new(1000, 0, 1000, 800);
    const BOTH: [(&str, Rect); 2] = [("DP-1", LEFT), ("DP-2", RIGHT)];

    fn with_windows(ids: impl IntoIterator<Item = u64>) -> Desktop {
        let mut desktop = Desktop::default();

        desktop.has_desks(3);
        desktop.screens_changed(&[], &BOTH, &[LEFT, RIGHT]);

        for id in ids {
            open(&mut desktop, id, 100, Placement::Arranged);
        }

        desktop
    }

    fn open(desktop: &mut Desktop, id: u64, x: i32, placement: Placement) {
        desktop.open(Window {
            id: WindowId(id),
            floating: Rect::new(x, 50, 300, 200),
            placement,
            desk: Some(0),
            ..Window::default()
        });
        desktop.keeps_the_trees(&BOTH);
    }

    fn area(desktop: &Desktop, id: u64) -> Rect {
        let window = desktop.window(WindowId(id)).unwrap();
        let (_, screen) = BOTH[usize::from(window.floating.origin.x >= 1000)];

        desktop.area_of(window, screen, screen)
    }

    fn seen(desktop: &Desktop) -> Vec<u64> {
        desktop.lowest_first().map(|window| window.id.0).collect()
    }

    fn turn(desktop: &mut Desktop, id: u64, change: impl FnOnce(&mut Window)) {
        change(desktop.window_mut(WindowId(id)).unwrap());
        desktop.keeps_the_trees(&BOTH);
    }

    #[test]
    fn a_window_opens_beside_the_one_used_last_and_is_told_so_before() {
        let mut desktop = with_windows([1, 2]);

        desktop.raise(WindowId(1));

        let expected = Rect::new(0, 400, 500, 400);

        assert_eq!(
            desktop.area_for_another(WindowId(3), ("DP-1", 0), LEFT),
            expected
        );
        assert_eq!(
            desktop.area_for_another(WindowId(3), ("DP-1", 1), LEFT),
            LEFT
        );

        open(&mut desktop, 3, 100, Placement::Arranged);

        assert_eq!(area(&desktop, 3), expected);
        assert_eq!(area(&desktop, 1), Rect::new(0, 0, 500, 400));
        assert_eq!(area(&desktop, 2), Rect::new(500, 0, 500, 800));
    }

    #[test]
    fn a_minimized_window_leaves_its_room_and_comes_back_to_it() {
        let mut desktop = with_windows([1, 2, 3]);

        let before = [1, 2, 3].map(|id| area(&desktop, id));

        turn(&mut desktop, 2, |window| window.is_minimized = true);

        assert_eq!(area(&desktop, 3), Rect::new(500, 0, 500, 800));
        assert_eq!(area(&desktop, 2), before[1]);

        desktop.raise(WindowId(2));

        assert_eq!([1, 2, 3].map(|id| area(&desktop, id)), before);
    }

    #[test]
    fn a_window_that_fills_the_screen_keeps_its_place_and_one_that_floats_does_not() {
        let mut desktop = with_windows([1, 2]);

        turn(&mut desktop, 2, |window| {
            window.placement = Placement::Fullscreen;
        });

        assert!(desktop.is_rooted(WindowId(2)));
        assert_eq!(area(&desktop, 2), LEFT);
        assert_eq!(area(&desktop, 1), Rect::new(0, 0, 500, 800));

        turn(&mut desktop, 2, |window| {
            window.placement = Placement::Floating;
        });

        assert!(!desktop.is_rooted(WindowId(2)));
        assert_eq!(area(&desktop, 1), LEFT);
    }

    #[test]
    fn a_window_that_goes_to_another_desk_or_screen_makes_room_there() {
        let mut desktop = with_windows([1, 2, 3]);

        desktop.send(WindowId(2), Some(1));
        desktop.keeps_the_trees(&BOTH);

        assert_eq!(area(&desktop, 2), LEFT);
        assert_eq!(area(&desktop, 3), Rect::new(500, 0, 500, 800));

        open(&mut desktop, 4, 1100, Placement::Arranged);
        desktop.lies_at(WindowId(3), Rect::new(1200, 0, 300, 200));
        desktop.keeps_the_trees(&BOTH);

        assert_eq!(area(&desktop, 1), LEFT);
        assert_eq!(area(&desktop, 3), Rect::new(1500, 0, 500, 800));
    }

    #[test]
    fn windows_find_their_tree_again_once_their_screen_is_back() {
        let mut desktop = with_windows([1]);

        for id in 2..=5 {
            open(&mut desktop, id, 1100, Placement::Arranged);
        }

        desktop.raise(WindowId(2));
        open(&mut desktop, 6, 1100, Placement::Arranged);

        let before = [2, 3, 4, 5, 6].map(|id| area(&desktop, id));

        desktop.screens_changed(&BOTH, &BOTH[..1], &[LEFT]);
        desktop.keeps_the_trees(&BOTH[..1]);

        let here: i64 = (1..=6)
            .map(|id| area(&desktop, id).size)
            .map(|size| i64::from(size.width) * i64::from(size.height))
            .sum();

        assert_eq!(here, 1000 * 800);

        desktop.screens_changed(&BOTH[..1], &BOTH, &[LEFT, RIGHT]);
        desktop.keeps_the_trees(&BOTH);

        assert_eq!([2, 3, 4, 5, 6].map(|id| area(&desktop, id)), before);
        assert_eq!(area(&desktop, 1), LEFT);
    }

    #[test]
    fn windows_lie_as_far_from_each_other_as_from_the_edges() {
        for gap in 0..12 {
            let mut desktop = with_windows([1, 2, 3]);

            desktop.keeps_a_gap(gap);

            let [first, second, third] = [1, 2, 3]
                .map(|id| desktop.area_of(desktop.window(WindowId(id)).unwrap(), LEFT, LEFT));

            assert_eq!(first.origin, Point { x: gap, y: gap });
            assert_eq!(first.bottom(), 800 - gap);
            assert_eq!(second.origin.x - first.right(), gap);
            assert_eq!(second.right(), 1000 - gap);
            assert_eq!(third.origin.y - second.bottom(), gap);
            assert_eq!(third.bottom(), 800 - gap);
        }
    }

    #[test]
    fn windows_that_float_lie_above_those_that_are_arranged() {
        let mut desktop = with_windows([1, 2]);

        open(&mut desktop, 3, 100, Placement::Floating);
        desktop.raise(WindowId(1));

        assert_eq!(seen(&desktop), [2, 1, 3]);
        assert_eq!(desktop.focused().map(|window| window.id), Some(WindowId(1)));
    }

    #[test]
    fn one_that_fills_the_screen_covers_all_until_another_is_brought_up() {
        let mut desktop = with_windows([1, 2]);

        open(&mut desktop, 3, 100, Placement::Floating);
        open(&mut desktop, 4, 1100, Placement::Arranged);
        turn(&mut desktop, 2, |window| {
            window.placement = Placement::Fullscreen;
        });
        desktop.raise(WindowId(2));

        assert_eq!(seen(&desktop), [1, 3, 4, 2]);

        desktop.raise(WindowId(4));

        assert_eq!(seen(&desktop), [1, 3, 2, 4]);

        desktop.raise(WindowId(1));

        assert_eq!(seen(&desktop), [2, 4, 1, 3]);
    }

    #[test]
    fn the_window_beside_is_the_one_used_last_of_those_that_touch() {
        let mut desktop = with_windows([1, 2, 3]);
        let beside = |desktop: &Desktop, id, toward| {
            desktop
                .beside(WindowId(id), toward, LEFT)
                .map(|window| window.0)
        };

        assert_eq!(beside(&desktop, 1, Edge::Right), Some(3));

        desktop.raise(WindowId(2));

        assert_eq!(beside(&desktop, 1, Edge::Right), Some(2));
        assert_eq!(beside(&desktop, 1, Edge::Left), None);

        turn(&mut desktop, 2, |window| window.is_minimized = true);

        assert_eq!(beside(&desktop, 1, Edge::Right), Some(3));
        assert_eq!(beside(&desktop, 3, Edge::Top), None);
    }

    #[test]
    fn a_line_and_a_turn_skip_those_put_away() {
        let mut desktop = with_windows([1, 2, 3]);

        turn(&mut desktop, 2, |window| window.is_minimized = true);

        assert_eq!(desktop.line_at(WindowId(3), Edge::Top, LEFT), None);
        assert_eq!(desktop.line_at(WindowId(3), Edge::Left, LEFT), Some(500));
        assert!(desktop.lay_the_line(
            WindowId(3),
            Edge::Left,
            Some(700),
            LEFT,
            &|_| Size::default()
        ));
        assert_eq!(area(&desktop, 3), Rect::new(700, 0, 300, 800));
        assert!(desktop.lay_the_line(WindowId(3), Edge::Left, None, LEFT, &|_| Size::default()));
        assert!(desktop.turn_around(WindowId(3)));
        assert_eq!(area(&desktop, 3), Rect::new(0, 400, 1000, 400));
    }

    #[test]
    fn what_lies_behind_a_line_up_to_the_end_is_led_from_there() {
        let mut desktop = with_windows([1, 2, 3]);

        let is_led = |desktop: &Desktop, id, edge| {
            desktop.is_led_from_its_far_edge(WindowId(id), (WindowId(1), edge), LEFT)
        };

        assert!(!is_led(&desktop, 1, Edge::Right));
        assert!(is_led(&desktop, 2, Edge::Right));
        assert!(is_led(&desktop, 3, Edge::Right));
        assert!(!is_led(&desktop, 3, Edge::Left));

        desktop.turn_around(WindowId(3));

        let halves = [2, 3].map(|id| is_led(&desktop, id, Edge::Right));

        assert_eq!(halves, [false, true]);
    }

    #[test]
    fn a_window_takes_the_spot_it_is_dropped_at() {
        let mut desktop = with_windows([1, 2, 3]);
        let home = ("DP-1", 0);
        let dropped = |desktop: &mut Desktop, x, y| {
            let spot = desktop.spot_at(Point { x, y }, WindowId(3), home, LEFT);
            let told = desktop.area_at_the_spot(spot, WindowId(3), home, LEFT);

            desktop.takes_the_spot(WindowId(3), spot);

            assert_eq!(area(desktop, 3), told);
            told
        };

        assert_eq!(dropped(&mut desktop, 20, 400), Rect::new(0, 0, 250, 800));
        assert_eq!(dropped(&mut desktop, 750, 30), Rect::new(500, 0, 500, 400));

        desktop.takes_the_spot(WindowId(3), Spot::Along(Edge::Bottom));

        assert_eq!(area(&desktop, 3), Rect::new(0, 400, 1000, 400));
        assert_eq!(area(&desktop, 1), Rect::new(0, 0, 500, 400));

        desktop.exchange(WindowId(1), WindowId(3));

        assert_eq!(area(&desktop, 1), Rect::new(0, 400, 1000, 400));
        assert_eq!(
            desktop.spot_at(Point { x: 5, y: 5 }, WindowId(1), ("DP-2", 0), RIGHT),
            Spot::Along(Edge::Right)
        );
    }

    #[test]
    fn a_tree_is_known_again_as_its_windows_come_back_one_by_one() {
        let desktop = with_windows([1, 2, 3, 4]);
        let before = [1, 2, 3, 4].map(|id| area(&desktop, id));
        let roots: Vec<(Root, WindowId)> = (1..=4)
            .map(|id| {
                let root = desktop.root_of(WindowId(id)).unwrap();

                (root, WindowId(id + 10))
            })
            .collect();
        let mut desktop = with_windows([]);

        desktop.roots_were(roots);

        for id in [3, 1, 4, 2] {
            desktop.stands_in(WindowId(id + 10), WindowId(id));
            open(&mut desktop, id, 100, Placement::Arranged);

            if id == 3 {
                assert_eq!(area(&desktop, 3), LEFT);
            }
        }

        assert_eq!([1, 2, 3, 4].map(|id| area(&desktop, id)), before);
    }
}
