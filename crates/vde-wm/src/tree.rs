use std::{cmp::Reverse, fmt, mem, str::FromStr};

use vde_core::{Edge, Point, Rect, Size};

use crate::{share::Share, window::WindowId};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tree {
    root: Option<Node>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Path(Vec<Step>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoPath;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Beside(WindowId, Edge),
    Along(Edge),
}

#[derive(Clone, Copy)]
pub struct There<'a> {
    pub is_there: &'a dyn Fn(WindowId) -> bool,
    pub least: &'a dyn Fn(WindowId) -> Size,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Step {
    line: Line,
    share: Share,
    is_first: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    Upright,
    Level,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Node {
    Window(WindowId),
    Fork(Box<Fork>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Fork {
    line: Line,
    share: Share,
    first: Node,
    second: Node,
}

impl Line {
    const fn at(edge: Edge) -> Self {
        match edge {
            Edge::Left | Edge::Right => Self::Upright,
            Edge::Top | Edge::Bottom => Self::Level,
        }
    }

    const fn turned(self) -> Self {
        match self {
            Self::Upright => Self::Level,
            Self::Level => Self::Upright,
        }
    }

    const fn start(self, area: Rect) -> i32 {
        match self {
            Self::Upright => area.origin.x,
            Self::Level => area.origin.y,
        }
    }

    const fn length(self, area: Rect) -> i32 {
        match self {
            Self::Upright => area.size.width,
            Self::Level => area.size.height,
        }
    }
}

const fn is_first_at(edge: Edge) -> bool {
    matches!(edge, Edge::Right | Edge::Bottom)
}

impl fmt::Display for Path {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for step in &self.0 {
            let line = match step.line {
                Line::Upright => 'u',
                Line::Level => 'l',
            };
            let side = if step.is_first { '<' } else { '>' };

            write!(formatter, "{line}{}{side}", step.share.parts())?;
        }

        Ok(())
    }
}

impl FromStr for Path {
    type Err = NoPath;

    fn from_str(text: &str) -> Result<Self, NoPath> {
        text.split_inclusive(['<', '>'])
            .map(|step| {
                let (step, is_first) = step
                    .strip_suffix('<')
                    .map(|step| (step, true))
                    .or_else(|| step.strip_suffix('>').map(|step| (step, false)))?;
                let (line, share) = step
                    .strip_prefix('u')
                    .map(|share| (Line::Upright, share))
                    .or_else(|| step.strip_prefix('l').map(|share| (Line::Level, share)))?;

                Some(Step {
                    line,
                    share: Share::of_the_whole(share.parse().ok()?)?,
                    is_first,
                })
            })
            .collect::<Option<Vec<Step>>>()
            .map(Self)
            .ok_or(NoPath)
    }
}

impl Fork {
    fn parts(&self, area: Rect) -> (Rect, Rect) {
        let Rect { origin, size } = area;
        let first = self.share.of(self.line.length(area));

        match self.line {
            Line::Upright => (
                Rect::new(origin.x, origin.y, first, size.height),
                Rect::new(
                    origin.x.saturating_add(first),
                    origin.y,
                    size.width - first,
                    size.height,
                ),
            ),

            Line::Level => (
                Rect::new(origin.x, origin.y, size.width, first),
                Rect::new(
                    origin.x,
                    origin.y.saturating_add(first),
                    size.width,
                    size.height - first,
                ),
            ),
        }
    }

    fn lay_the_line(&mut self, at: Option<i32>, area: Rect, there: &There<'_>) {
        const NARROWEST: i32 = 160;

        let length = self.line.length(area);
        let (before, behind) = (
            self.first.side_by_side(self.line),
            self.second.side_by_side(self.line),
        );

        let narrowest = NARROWEST.min(length / (2 * (before + behind)));
        let (narrow, narrow_behind) = (narrowest * before, narrowest * behind);
        let first = narrow.max(self.first.least_length(self.line, there));
        let second = narrow_behind.max(self.second.least_length(self.line, there));

        let (first, second) = if first.saturating_add(second) <= length {
            (first, second)
        } else {
            (narrow, narrow_behind)
        };

        let line = at
            .map_or(length / 2, |at| at.saturating_sub(self.line.start(area)))
            .min(length - second)
            .max(first);

        self.share = if at.is_none() && line == Share::HALF.of(length) {
            Share::HALF
        } else {
            Share::with_a_line_at(line, length)
        };
    }
}

impl Node {
    fn holds(&self, window: WindowId) -> bool {
        match self {
            Self::Window(id) => *id == window,
            Self::Fork(fork) => fork.first.holds(window) || fork.second.holds(window),
        }
    }

    fn last(&self) -> WindowId {
        match self {
            Self::Window(id) => *id,
            Self::Fork(fork) => fork.second.last(),
        }
    }

    fn side_by_side(&self, line: Line) -> i32 {
        match self {
            Self::Window(_) => 1,

            Self::Fork(fork) => {
                let (first, second) = (
                    fork.first.side_by_side(line),
                    fork.second.side_by_side(line),
                );

                if fork.line == line {
                    first + second
                } else {
                    first.max(second)
                }
            }
        }
    }

    fn least_length(&self, line: Line, there: &There<'_>) -> i32 {
        match self {
            Self::Window(id) => line.length(Rect {
                size: (there.least)(*id),
                ..Rect::default()
            }),

            Self::Fork(fork) => {
                let of_those_there = |node: &Self| {
                    node.holds_any(there.is_there)
                        .then(|| node.least_length(line, there))
                };

                match (of_those_there(&fork.first), of_those_there(&fork.second)) {
                    (Some(first), Some(second)) if fork.line == line => {
                        fork.share.least_whole_of(first, second)
                    }

                    (first, second) => first.max(second).unwrap_or_default(),
                }
            }
        }
    }

    fn lay_out(&self, area: Rect, laid: &mut Vec<(WindowId, Rect)>) {
        match self {
            Self::Window(id) => laid.push((*id, area)),

            Self::Fork(fork) => {
                let (first, second) = fork.parts(area);

                fork.first.lay_out(first, laid);
                fork.second.lay_out(second, laid);
            }
        }
    }

    fn holds_any(&self, is_there: &dyn Fn(WindowId) -> bool) -> bool {
        match self {
            Self::Window(id) => is_there(*id),
            Self::Fork(fork) => fork.first.holds_any(is_there) || fork.second.holds_any(is_there),
        }
    }

    fn area_of(
        &self,
        window: WindowId,
        area: Rect,
        is_there: &dyn Fn(WindowId) -> bool,
    ) -> Option<Rect> {
        let Self::Fork(fork) = self else {
            return (*self == Self::Window(window)).then_some(area);
        };
        let (first, second) = fork.parts(area);
        let is_first = fork.first.holds(window);

        let (node, part, other) = if is_first {
            (&fork.first, first, &fork.second)
        } else {
            (&fork.second, second, &fork.first)
        };

        let area = if other.holds_any(is_there) {
            part
        } else {
            area
        };

        node.area_of(window, area, is_there)
    }

    fn steps_to(&self, window: WindowId, steps: &mut Vec<Step>) {
        let Self::Fork(fork) = self else {
            return;
        };
        let is_first = fork.first.holds(window);

        steps.push(Step {
            line: fork.line,
            share: fork.share,
            is_first,
        });

        if is_first {
            fork.first.steps_to(window, steps);
        } else {
            fork.second.steps_to(window, steps);
        }
    }

    fn grown(leaves: &[(&[Step], WindowId)]) -> Option<Self> {
        let (&(path, window), others) = leaves.split_first()?;

        if others.is_empty() {
            return Some(Self::Window(window));
        }

        let Some(step) = path.first() else {
            return Some(Self::Fork(Box::new(Fork {
                line: Line::Upright,
                share: Share::HALF,
                first: Self::Window(window),
                second: Self::grown(others)?,
            })));
        };
        let on_the_side = |is_first: bool| -> Vec<(&[Step], WindowId)> {
            leaves
                .iter()
                .filter(|(path, _)| path.first().is_none_or(|step| step.is_first) == is_first)
                .map(|(path, window)| (path.get(1..).unwrap_or_default(), *window))
                .collect()
        };

        match (
            Self::grown(&on_the_side(true)),
            Self::grown(&on_the_side(false)),
        ) {
            (Some(first), Some(second)) => Some(Self::Fork(Box::new(Fork {
                line: step.line,
                share: step.share,
                first,
                second,
            }))),
            (first, second) => first.or(second),
        }
    }

    fn part_with(&mut self, beside: WindowId, window: WindowId, toward: Edge) {
        match self {
            Self::Window(id) if *id == beside => {
                let (first, second) = if is_first_at(toward) {
                    (beside, window)
                } else {
                    (window, beside)
                };

                *self = Self::Fork(Box::new(Fork {
                    line: Line::at(toward),
                    share: Share::HALF,
                    first: Self::Window(first),
                    second: Self::Window(second),
                }));
            }

            Self::Window(_) => {}

            Self::Fork(fork) => {
                fork.first.part_with(beside, window, toward);
                fork.second.part_with(beside, window, toward);
            }
        }
    }

    fn without(self, window: WindowId) -> Option<Self> {
        match self {
            Self::Window(id) => (id != window).then_some(self),

            Self::Fork(fork) => {
                let Fork {
                    line,
                    share,
                    first,
                    second,
                } = *fork;

                match (first.without(window), second.without(window)) {
                    (Some(first), Some(second)) => Some(Self::Fork(Box::new(Fork {
                        line,
                        share,
                        first,
                        second,
                    }))),
                    (first, second) => first.or(second),
                }
            }
        }
    }

    fn exchange(&mut self, one: WindowId, other: WindowId) {
        match self {
            Self::Window(id) if *id == one => *id = other,
            Self::Window(id) if *id == other => *id = one,
            Self::Window(_) => {}

            Self::Fork(fork) => {
                fork.first.exchange(one, other);
                fork.second.exchange(one, other);
            }
        }
    }

    fn stands_in(&mut self, before: WindowId, now: WindowId) {
        match self {
            Self::Window(id) if *id == before => *id = now,
            Self::Window(_) => {}

            Self::Fork(fork) => {
                fork.first.stands_in(before, now);
                fork.second.stands_in(before, now);
            }
        }
    }

    fn turn_around(&mut self, window: WindowId, is_there: &dyn Fn(WindowId) -> bool) -> bool {
        let Self::Fork(fork) = self else {
            return false;
        };
        let (node, other) = if fork.first.holds(window) {
            (&mut fork.first, &fork.second)
        } else {
            (&mut fork.second, &fork.first)
        };

        if node.turn_around(window, is_there) {
            return true;
        }

        let has_another = other.holds_any(is_there);

        if has_another {
            fork.line = fork.line.turned();
        }

        has_another
    }

    fn line_at(
        &self,
        window: WindowId,
        edge: Edge,
        area: Rect,
        is_there: &dyn Fn(WindowId) -> bool,
    ) -> Option<(i32, Rect)> {
        let Self::Fork(fork) = self else {
            return None;
        };
        let (first, second) = fork.parts(area);
        let is_first = fork.first.holds(window);

        let (node, part, other) = if is_first {
            (&fork.first, first, &fork.second)
        } else {
            (&fork.second, second, &fork.first)
        };

        if !other.holds_any(is_there) {
            return node.line_at(window, edge, area, is_there);
        }

        let is_its_own = fork.line == Line::at(edge) && is_first == is_first_at(edge);

        node.line_at(window, edge, part, is_there)
            .or_else(|| is_its_own.then(|| (fork.line.start(second), area)))
    }

    fn lay_the_line(
        &mut self,
        window: WindowId,
        edge: Edge,
        at: Option<i32>,
        area: Rect,
        there: &There<'_>,
    ) -> bool {
        let Self::Fork(fork) = self else {
            return false;
        };
        let (first, second) = fork.parts(area);
        let is_first = fork.first.holds(window);

        let (node, part, other) = if is_first {
            (&mut fork.first, first, &fork.second)
        } else {
            (&mut fork.second, second, &fork.first)
        };

        if !other.holds_any(there.is_there) {
            return node.lay_the_line(window, edge, at, area, there);
        }

        if node.lay_the_line(window, edge, at, part, there) {
            return true;
        }

        let is_its_own = fork.line == Line::at(edge) && is_first == is_first_at(edge);

        if is_its_own {
            fork.lay_the_line(at, area, there);
        }

        is_its_own
    }
}

impl Tree {
    pub fn grown(leaves: &[(Path, WindowId)]) -> Self {
        let leaves: Vec<(&[Step], WindowId)> = leaves
            .iter()
            .map(|(path, window)| (path.0.as_slice(), *window))
            .collect();

        Self {
            root: Node::grown(&leaves),
        }
    }

    pub fn path_to(&self, window: WindowId) -> Option<Path> {
        let root = self.root.as_ref().filter(|root| root.holds(window))?;
        let mut steps = Vec::new();

        root.steps_to(window, &mut steps);
        Some(Path(steps))
    }

    pub fn only(&self, is_there: &dyn Fn(WindowId) -> bool) -> Self {
        let mut left = self.clone();

        for (window, _) in self.areas(Rect::default()) {
            if !is_there(window) {
                left.take(window);
            }
        }

        left
    }

    pub const fn is_empty(&self) -> bool {
        self.root.is_none()
    }

    pub fn holds(&self, window: WindowId) -> bool {
        self.root.as_ref().is_some_and(|root| root.holds(window))
    }

    pub fn areas(&self, free: Rect) -> Vec<(WindowId, Rect)> {
        let mut laid = Vec::new();

        if let Some(root) = &self.root {
            root.lay_out(free, &mut laid);
        }

        laid
    }

    pub fn area_of(
        &self,
        window: WindowId,
        free: Rect,
        is_there: &dyn Fn(WindowId) -> bool,
    ) -> Option<Rect> {
        self.root
            .as_ref()
            .filter(|root| root.holds(window))?
            .area_of(window, free, is_there)
    }

    pub fn room_for_another(&self, beside: Option<WindowId>, free: Rect) -> Option<Spot> {
        let root = self.root.as_ref()?;
        let beside = beside
            .filter(|beside| root.holds(*beside))
            .unwrap_or_else(|| root.last());

        let Size { width, height } = root.area_of(beside, free, &|_| true)?.size;

        let toward = if width >= height {
            Edge::Right
        } else {
            Edge::Bottom
        };

        Some(Spot::Beside(beside, toward))
    }

    pub fn put(&mut self, window: WindowId, at: Option<Spot>) {
        self.take(window);

        let Some(mut root) = self.root.take() else {
            self.root = Some(Node::Window(window));
            return;
        };

        self.root = Some(match at {
            Some(Spot::Along(edge)) => {
                let (first, second) = if is_first_at(edge) {
                    (root, Node::Window(window))
                } else {
                    (Node::Window(window), root)
                };

                Node::Fork(Box::new(Fork {
                    line: Line::at(edge),
                    share: Share::HALF,
                    first,
                    second,
                }))
            }

            Some(Spot::Beside(beside, toward)) if root.holds(beside) => {
                root.part_with(beside, window, toward);
                root
            }

            _ => {
                root.part_with(root.last(), window, Edge::Right);
                root
            }
        });
    }

    pub fn stands_in(&mut self, before: WindowId, now: WindowId) {
        if self.holds(before) && before != now {
            self.take(now);

            if let Some(root) = &mut self.root {
                root.stands_in(before, now);
            }
        }
    }

    pub fn take(&mut self, window: WindowId) {
        self.root = mem::take(&mut self.root).and_then(|root| root.without(window));
    }

    pub fn exchange(&mut self, one: WindowId, other: WindowId) {
        if self.holds(one)
            && self.holds(other)
            && let Some(root) = &mut self.root
        {
            root.exchange(one, other);
        }
    }

    pub fn turn_around(&mut self, window: WindowId, is_there: &dyn Fn(WindowId) -> bool) -> bool {
        self.root
            .as_mut()
            .filter(|root| root.holds(window))
            .is_some_and(|root| root.turn_around(window, is_there))
    }

    pub fn beside(&self, window: WindowId, toward: Edge, free: Rect) -> Vec<WindowId> {
        let areas = self.areas(free);
        let Some((_, here)) = areas.iter().find(|(id, _)| *id == window) else {
            return Vec::new();
        };
        let touches = |other: &Rect| match toward {
            Edge::Left => other.right() == here.origin.x,
            Edge::Right => other.origin.x == here.right(),
            Edge::Top => other.bottom() == here.origin.y,
            Edge::Bottom => other.origin.y == here.bottom(),
        };
        let along = |other: &Rect| match Line::at(toward) {
            Line::Upright => here.bottom().min(other.bottom()) - here.origin.y.max(other.origin.y),
            Line::Level => here.right().min(other.right()) - here.origin.x.max(other.origin.x),
        };

        let mut found: Vec<(WindowId, i32)> = areas
            .iter()
            .filter(|(id, area)| *id != window && touches(area))
            .map(|(id, area)| (*id, along(area)))
            .filter(|(_, along)| *along > 0)
            .collect();

        found.sort_by_key(|(_, along)| Reverse(*along));
        found.into_iter().map(|(id, _)| id).collect()
    }

    pub fn spot_at(&self, point: Point, free: Rect) -> Option<Spot> {
        let (window, area) = self
            .areas(free)
            .into_iter()
            .find(|(_, area)| area.holds(point))?;
        let share = |at: i32, length: i32| f64::from(at) / f64::from(length.max(1));

        let (across, down) = (
            share(point.x - area.origin.x, area.size.width),
            share(point.y - area.origin.y, area.size.height),
        );

        let toward = [
            (Edge::Left, across),
            (Edge::Right, 1.0 - across),
            (Edge::Top, down),
            (Edge::Bottom, 1.0 - down),
        ]
        .into_iter()
        .min_by(|(_, one), (_, other)| one.total_cmp(other))
        .map_or(Edge::Right, |(edge, _)| edge);

        Some(Spot::Beside(window, toward))
    }

    pub fn line_at(
        &self,
        window: WindowId,
        edge: Edge,
        free: Rect,
        is_there: &dyn Fn(WindowId) -> bool,
    ) -> Option<i32> {
        self.line_and_what_it_parts(window, edge, free, is_there)
            .map(|(at, _)| at)
    }

    pub fn line_and_what_it_parts(
        &self,
        window: WindowId,
        edge: Edge,
        free: Rect,
        is_there: &dyn Fn(WindowId) -> bool,
    ) -> Option<(i32, Rect)> {
        self.root
            .as_ref()
            .filter(|root| root.holds(window))?
            .line_at(window, edge, free, is_there)
    }

    pub fn has_another(&self, window: WindowId, is_there: &dyn Fn(WindowId) -> bool) -> bool {
        self.root
            .as_ref()
            .is_some_and(|root| root.holds_any(&|other| other != window && is_there(other)))
    }

    pub fn lay_the_line(
        &mut self,
        window: WindowId,
        edge: Edge,
        at: Option<i32>,
        free: Rect,
        there: &There<'_>,
    ) -> bool {
        self.root
            .as_mut()
            .filter(|root| root.holds(window))
            .is_some_and(|root| root.lay_the_line(window, edge, at, free, there))
    }
}

#[cfg(test)]
mod tests {
    use vde_core::{Edge, Point, Rect, Size};

    use super::{NoPath, Path, Spot, There, Tree};
    use crate::window::WindowId;

    const WIDE: Rect = Rect::new(100, 40, 3440, 1400);

    fn anywhere() -> There<'static> {
        There {
            is_there: &|_| true,
            least: &|_| Size::default(),
        }
    }

    fn put(tree: &mut Tree, id: u64, beside: u64) {
        put_in(tree, id, beside, WIDE);
    }

    fn put_in(tree: &mut Tree, id: u64, beside: u64, free: Rect) {
        let mut others = tree.clone();

        others.take(WindowId(id));
        tree.put(
            WindowId(id),
            others.room_for_another(Some(WindowId(beside)), free),
        );
    }

    fn spiral(count: u64) -> Tree {
        let mut tree = Tree::default();

        for id in 1..=count {
            put(&mut tree, id, id - 1);
        }

        tree
    }

    fn area(tree: &Tree, id: u64) -> Rect {
        tree.area_of(WindowId(id), WIDE, &|_| true).unwrap()
    }

    fn beside(tree: &Tree, id: u64, toward: Edge) -> Vec<u64> {
        tree.beside(WindowId(id), toward, WIDE)
            .into_iter()
            .map(|window| window.0)
            .collect()
    }

    fn assert_it_is_filled(tree: &Tree, free: Rect) {
        let areas = tree.areas(free);
        let room = |area: &Rect| i64::from(area.size.width) * i64::from(area.size.height);

        for (at, (_, area)) in areas.iter().enumerate() {
            assert!(free.contains(area), "{areas:?}");
            assert!(
                areas[at + 1..].iter().all(|(_, other)| !other.meets(area)),
                "{areas:?}"
            );
        }

        assert_eq!(
            areas.iter().map(|(_, area)| room(area)).sum::<i64>(),
            room(&free)
        );
    }

    #[test]
    fn a_new_window_takes_half_of_the_one_beside_it_along_its_longer_side() {
        let tree = spiral(4);

        assert_eq!(area(&spiral(1), 1), WIDE);
        assert_eq!(area(&tree, 1), Rect::new(100, 40, 1720, 1400));
        assert_eq!(area(&tree, 2), Rect::new(1820, 40, 860, 1400));
        assert_eq!(area(&tree, 3), Rect::new(2680, 40, 860, 700));
        assert_eq!(area(&tree, 4), Rect::new(2680, 740, 860, 700));
    }

    #[test]
    fn a_window_goes_to_the_side_it_is_put_at_and_beside_the_last_if_none_is_known() {
        for (toward, other) in [
            (Edge::Left, Edge::Right),
            (Edge::Right, Edge::Left),
            (Edge::Top, Edge::Bottom),
            (Edge::Bottom, Edge::Top),
        ] {
            let mut tree = spiral(1);

            tree.put(WindowId(2), Some(Spot::Beside(WindowId(1), toward)));

            assert_eq!(beside(&tree, 1, toward), [2]);
            assert_eq!(beside(&tree, 2, other), [1]);
        }

        let mut tree = spiral(2);

        put(&mut tree, 3, 9);

        assert_eq!(beside(&tree, 3, Edge::Left), [2]);
    }

    #[test]
    fn what_is_free_is_filled_without_a_gap_whatever_comes_and_goes() {
        let odd = Rect::new(-7, 13, 1367, 769);
        let mut tree = Tree::default();

        for id in 1..=12 {
            put_in(&mut tree, id, id / 2, odd);
            tree.lay_the_line(
                WindowId(id),
                Edge::Left,
                Some(id as i32 * 97),
                odd,
                &anywhere(),
            );
            tree.lay_the_line(
                WindowId(id),
                Edge::Bottom,
                Some(id as i32 * 53),
                odd,
                &anywhere(),
            );
            assert_it_is_filled(&tree, odd);
        }

        for id in [5, 1, 12, 7, 2, 3, 11, 4, 9, 6, 8] {
            tree.take(WindowId(id));

            assert!(!tree.holds(WindowId(id)));

            assert_it_is_filled(&tree, odd);
        }

        assert_eq!(tree.areas(odd), [(WindowId(10), odd)]);

        tree.take(WindowId(10));

        assert!(tree.is_empty());
    }

    #[test]
    fn the_room_of_a_window_that_goes_is_taken_by_what_lay_beside_it() {
        let mut tree = spiral(4);

        let (third, fourth) = (area(&tree, 3), area(&tree, 4));

        tree.take(WindowId(3));

        assert_eq!(
            area(&tree, 4),
            Rect {
                size: Size {
                    height: third.size.height + fourth.size.height,
                    ..third.size
                },
                ..third
            }
        );
        assert_eq!(area(&tree, 1), area(&spiral(4), 1));

        let before = tree.clone();

        tree.take(WindowId(9));

        assert_eq!(tree, before);
    }

    #[test]
    fn a_window_put_anew_is_there_once() {
        let mut tree = spiral(3);

        put(&mut tree, 3, 1);
        put(&mut tree, 1, 1);

        assert_eq!(tree.areas(WIDE).len(), 3);

        assert_it_is_filled(&tree, WIDE);
    }

    #[test]
    fn those_beside_a_window_are_found_with_the_longest_shared_edge_first() {
        let mut tree = spiral(4);

        assert_eq!(beside(&tree, 2, Edge::Right), [3, 4]);
        assert_eq!(beside(&tree, 4, Edge::Left), [2]);
        assert_eq!(beside(&tree, 4, Edge::Top), [3]);
        assert_eq!(beside(&tree, 1, Edge::Left), Vec::<u64>::new());
        assert_eq!(beside(&tree, 9, Edge::Left), Vec::<u64>::new());

        tree.lay_the_line(WindowId(3), Edge::Bottom, Some(500), WIDE, &anywhere());

        assert_eq!(beside(&tree, 2, Edge::Right), [4, 3]);
    }

    #[test]
    fn two_windows_change_places_and_no_other_moves() {
        let mut tree = spiral(4);

        let before = tree.clone();

        tree.exchange(WindowId(1), WindowId(4));

        assert_eq!(area(&tree, 1), area(&before, 4));
        assert_eq!(area(&tree, 4), area(&before, 1));
        assert_eq!(area(&tree, 2), area(&before, 2));

        tree.exchange(WindowId(4), WindowId(1));
        tree.exchange(WindowId(1), WindowId(9));

        assert_eq!(tree, before);
    }

    #[test]
    fn two_beside_one_another_are_turned_to_lie_above_one_another() {
        let mut tree = spiral(4);

        assert!(tree.turn_around(WindowId(3), &|_| true));
        assert_eq!(area(&tree, 3), Rect::new(2680, 40, 430, 1400));
        assert_eq!(area(&tree, 4), Rect::new(3110, 40, 430, 1400));

        assert!(tree.turn_around(WindowId(1), &|_| true));
        assert_eq!(area(&tree, 1), Rect::new(100, 40, 3440, 700));

        assert!(!spiral(1).turn_around(WindowId(1), &|_| true));
    }

    #[test]
    fn the_nearest_line_at_an_edge_is_the_one_that_moves() {
        let mut tree = spiral(4);
        let line = |tree: &Tree, id, edge| tree.line_at(WindowId(id), edge, WIDE, &|_| true);

        assert_eq!(line(&tree, 1, Edge::Left), None);
        assert_eq!(line(&tree, 1, Edge::Right), Some(1820));
        assert_eq!(line(&tree, 4, Edge::Left), Some(2680));
        assert_eq!(line(&tree, 4, Edge::Top), Some(740));
        assert_eq!(line(&tree, 4, Edge::Bottom), None);
        assert_eq!(line(&tree, 9, Edge::Left), None);

        for at in [2100, 2333, 3001] {
            assert!(tree.lay_the_line(WindowId(4), Edge::Left, Some(at), WIDE, &anywhere()));
            assert_eq!(line(&tree, 3, Edge::Left), Some(at));
            assert_eq!(line(&tree, 1, Edge::Right), Some(1820));
        }

        assert!(!tree.lay_the_line(WindowId(1), Edge::Left, Some(500), WIDE, &anywhere()));
        assert!(!tree.lay_the_line(WindowId(9), Edge::Left, Some(500), WIDE, &anywhere()));
    }

    #[test]
    fn a_line_leaves_room_for_every_window_on_both_sides() {
        let mut tree = spiral(4);

        tree.lay_the_line(WindowId(1), Edge::Right, Some(10_000), WIDE, &anywhere());

        assert_eq!(area(&tree, 2).size.width, 160);
        assert_eq!(area(&tree, 3).size.width, 160);

        tree.lay_the_line(WindowId(1), Edge::Right, Some(-10_000), WIDE, &anywhere());

        assert_eq!(area(&tree, 1).size.width, 160);
    }

    #[test]
    fn a_line_stops_where_a_window_on_either_side_can_be_no_smaller() {
        let least = |window: WindowId| Size {
            width: if window.0 == 3 { 700 } else { 400 },
            height: 100,
        };
        let there = There {
            is_there: &|_| true,
            least: &least,
        };
        let mut tree = spiral(4);

        tree.lay_the_line(WindowId(1), Edge::Right, Some(10_000), WIDE, &there);

        assert_eq!(area(&tree, 1).size.width, 3440 - 1399);
        assert_eq!(area(&tree, 2).size.width, 699);
        assert_eq!(area(&tree, 3).size.width, 700);

        tree.lay_the_line(WindowId(1), Edge::Right, Some(-10_000), WIDE, &there);

        assert_eq!(area(&tree, 1).size.width, 400);

        tree.lay_the_line(WindowId(2), Edge::Right, Some(10_000), WIDE, &there);

        assert_eq!(area(&tree, 3).size.width, 700);
        assert_eq!(area(&tree, 1).size.width, 400);

        tree.lay_the_line(WindowId(1), Edge::Right, Some(10_000), WIDE, &there);

        for id in [2, 3] {
            assert!(area(&tree, id).size.width >= least(WindowId(id)).width);
        }
    }

    #[test]
    fn windows_that_need_more_than_there_is_do_not_hold_their_line() {
        let there = There {
            is_there: &|_| true,
            least: &|_| Size {
                width: 3000,
                height: 100,
            },
        };
        let mut tree = spiral(2);

        tree.lay_the_line(WindowId(1), Edge::Right, Some(900), WIDE, &there);

        assert_eq!(area(&tree, 1).size.width, 800);

        tree.lay_the_line(WindowId(1), Edge::Right, None, WIDE, &there);

        assert_eq!(area(&tree, 1).size.width, 1720);
    }

    #[test]
    fn a_window_that_is_put_away_does_not_hold_a_line() {
        let there = There {
            is_there: &|window| window.0 != 3,
            least: &|window| Size {
                width: if window.0 == 3 { 1500 } else { 200 },
                height: 100,
            },
        };
        let mut tree = spiral(4);

        tree.lay_the_line(WindowId(1), Edge::Right, Some(10_000), WIDE, &there);

        assert_eq!(area(&tree, 1).size.width, 3440 - 400);
    }

    #[test]
    fn a_point_is_at_the_nearest_side_of_the_window_there() {
        let tree = spiral(4);
        let at = |x, y| tree.spot_at(Point { x, y }, WIDE);

        assert_eq!(at(100, 740), Some(Spot::Beside(WindowId(1), Edge::Left)));
        assert_eq!(at(1000, 100), Some(Spot::Beside(WindowId(1), Edge::Top)));
        assert_eq!(at(2600, 700), Some(Spot::Beside(WindowId(2), Edge::Right)));
        assert_eq!(
            at(3100, 1400),
            Some(Spot::Beside(WindowId(4), Edge::Bottom))
        );
        assert_eq!(at(99, 40), None);
    }

    #[test]
    fn those_that_are_not_there_leave_their_room_and_find_it_again() {
        let tree = spiral(4);
        let without = |gone: &[u64], id| {
            tree.area_of(WindowId(id), WIDE, &|window| !gone.contains(&window.0))
        };

        assert_eq!(without(&[3], 4), Some(Rect::new(2680, 40, 860, 1400)));
        assert_eq!(without(&[3, 4], 2), Some(Rect::new(1820, 40, 1720, 1400)));
        assert_eq!(without(&[1, 2, 3], 4), Some(WIDE));
        assert_eq!(without(&[], 4), Some(area(&tree, 4)));
        assert_eq!(without(&[], 9), None);

        for (id, seen) in tree.only(&|window| window.0 != 3).areas(WIDE) {
            assert_eq!(without(&[3], id.0), Some(seen));
        }
    }

    #[test]
    fn a_tree_grows_again_from_the_paths_to_its_windows() {
        let mut tree = spiral(5);

        tree.lay_the_line(WindowId(1), Edge::Right, Some(2222), WIDE, &anywhere());
        tree.turn_around(WindowId(3), &|_| true);

        let mut leaves: Vec<(Path, WindowId)> = (1..=5)
            .map(|id| {
                let path = tree.path_to(WindowId(id)).unwrap();

                (path.to_string().parse().unwrap(), WindowId(id))
            })
            .collect();

        leaves.rotate_left(2);

        assert_eq!(Tree::grown(&leaves), tree);
        assert_eq!(tree.path_to(WindowId(9)), None);

        leaves.retain(|(_, window)| window.0 != 4);
        tree.take(WindowId(4));

        assert_eq!(Tree::grown(&leaves).areas(WIDE), tree.areas(WIDE));
    }

    #[test]
    fn paths_that_make_no_sense_lose_no_window() {
        let path = |text: &str| text.parse::<Path>().unwrap();
        let tree = Tree::grown(&[
            (path(""), WindowId(1)),
            (path("u50000<"), WindowId(2)),
            (path("u50000<"), WindowId(3)),
            (path("l100000>"), WindowId(4)),
        ]);

        assert_eq!(tree.areas(WIDE).len(), 4);

        assert_it_is_filled(&tree, WIDE);

        assert!(Tree::grown(&[]).is_empty());

        for text in ["u", "u5", "x5<", "u<", "u100001<", "u-1>", "u5<l"] {
            assert_eq!(text.parse::<Path>(), Err(NoPath), "{text}");
        }
    }

    #[test]
    fn a_window_stands_in_for_another_right_where_that_was() {
        let mut tree = spiral(4);

        let before = area(&tree, 2);

        tree.stands_in(WindowId(2), WindowId(9));

        assert_eq!(area(&tree, 9), before);
        assert!(!tree.holds(WindowId(2)));

        tree.stands_in(WindowId(9), WindowId(4));

        assert_eq!(tree.areas(WIDE).len(), 3);
        assert_eq!(area(&tree, 4).origin, before.origin);
    }
}
