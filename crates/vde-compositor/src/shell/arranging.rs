use std::{fmt, str::FromStr};

use vde_config::OpensAs;
use vde_core::{Edge, Point, Rect, Size};
use vde_wm::{Placement, WindowId};

use super::{
    Placed, Shell,
    overview::clipped,
    screens::Screen,
    seat::{Edges, Grab, Look},
    sharing::Lines,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exception {
    screen: String,
    desk: u32,
    is_arranged: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoException;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    edge: Edge,
    from: i32,
}

impl Held {
    pub const fn edge(self) -> Edge {
        self.edge
    }
}

impl fmt::Display for Exception {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "desktop\t{}\t{}\t{}",
            self.screen.replace(['\t', '\n'], " "),
            self.desk,
            self.is_arranged
        )
    }
}

impl FromStr for Exception {
    type Err = NoException;

    fn from_str(line: &str) -> Result<Self, NoException> {
        let mut parts = line.split('\t');

        match (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        ) {
            (Some("desktop"), Some(screen), Some(desk), Some(is_arranged), None) => Ok(Self {
                screen: screen.to_owned(),
                desk: desk.parse().map_err(|_| NoException)?,
                is_arranged: is_arranged.parse().map_err(|_| NoException)?,
            }),
            _ => Err(NoException),
        }
    }
}

impl Shell {
    pub fn arranges_windows(&mut self, arranges: bool) {
        if self.arranges_windows != arranges {
            self.arranges_windows = arranges;
            self.arranged_otherwise
                .retain(|exception| exception.is_arranged != arranges);
            self.arrange_anew(None);
        }
    }

    pub fn arrange_the_desk_or_not(&mut self) {
        let below = self
            .desktop
            .focused()
            .and_then(|window| self.desktop.window(self.desktop.head_of(window.id)))
            .and_then(|head| self.desktop.home_of(head));
        let (screen, desk) = below.unwrap_or_else(|| {
            let screen = self.name_of_the_screen_in_use();
            let desk = self.desktop.shown_on(&screen);

            (screen, desk)
        });

        let is_arranged = !self.arranges_on(&screen, desk);

        self.arranged_otherwise
            .retain(|other| (other.screen.as_str(), other.desk) != (&screen, desk));

        if is_arranged != self.arranges_windows {
            self.arranged_otherwise.push(Exception {
                screen: screen.clone(),
                desk,
                is_arranged,
            });
        }

        self.arrange_anew(Some(&(screen, desk)));
    }

    pub(super) fn arranges_on(&self, screen: &str, desk: u32) -> bool {
        self.arranged_otherwise
            .iter()
            .find(|exception| (exception.screen.as_str(), exception.desk) == (screen, desk))
            .map_or(self.arranges_windows, |exception| exception.is_arranged)
    }

    fn arrange_anew(&mut self, only: Option<&(String, u32)>) {
        let used_first: Vec<WindowId> = self
            .desktop
            .latest_first()
            .into_iter()
            .rev()
            .map(|(window, _)| window)
            .collect();
        let mut fill = Vec::new();

        for window in used_first {
            let Some((placement, home)) = self
                .desktop
                .window(window)
                .map(|known| (known.placement, self.desktop.home_of(known)))
            else {
                continue;
            };

            if only.is_some() && home.as_ref() != only {
                continue;
            }

            let may_be_arranged = self.may_be_arranged(window);
            let joins = self.joins_the_others(window);

            match placement {
                Placement::Arranged if !may_be_arranged => {
                    self.let_go_of(window);
                    self.lays(window, Placement::Floating);
                }

                Placement::Floating | Placement::Tiled(_) if joins => {
                    self.let_go_of(window);
                    self.lays(window, Placement::Arranged);
                }

                Placement::Maximized | Placement::Fullscreen if joins => {
                    fill.push(window);
                }

                Placement::Maximized | Placement::Fullscreen => self.desktop.uproot(window),
                _ => {}
            }
        }

        if !self.arranges_windows && self.arranged_otherwise.is_empty() {
            self.desktop.has_no_trees();
        }

        self.keep_the_trees();

        for window in fill {
            self.takes_root(window);
        }

        self.is_stale = true;
        self.tell_windows();
    }

    fn could_be_arranged(&self, window: WindowId) -> bool {
        self.toplevels.get(&window).is_some_and(|toplevel| {
            toplevel.parent.is_none() && !toplevel.is_modal && toplevel.can_be_resized()
        }) && match self.desktop.window(window) {
            Some(known) => known.desk.is_some(),
            None => self.desk_by_its_rule(window) != Some(None),
        }
    }

    fn joins_the_others(&self, window: WindowId) -> bool {
        let stays_loose = self
            .toplevels
            .get(&window)
            .is_some_and(|toplevel| toplevel.stays_loose);

        !stays_loose && self.may_be_arranged(window)
    }

    fn arranges_where_it_is(&self, window: WindowId) -> bool {
        let home = match self.desktop.window(window) {
            Some(known) => self.desktop.home_of(known),

            None => self
                .wanted_on(window)
                .or_else(|| self.screen_in_use())
                .map(|screen| {
                    let name = screen.shown.name.clone();
                    let desk = self.desk_it_will_have(window, &name);

                    (name, desk)
                }),
        };

        home.map_or(self.arranges_windows, |(screen, desk)| {
            self.arranges_on(&screen, desk)
        })
    }

    pub(super) fn lies_beside_others(&self, window: WindowId) -> bool {
        match self.desktop.window(window) {
            Some(_) => !self.desktop.is_alone_at_home(window),

            None => self
                .wanted_on(window)
                .or_else(|| self.screen_in_use())
                .is_some_and(|screen| {
                    let name = &screen.shown.name;

                    !self
                        .desktop
                        .is_alone(window, (name, self.desk_it_will_have(window, name)))
                }),
        }
    }

    fn desk_it_will_have(&self, window: WindowId, screen: &str) -> u32 {
        let found = self
            .toplevels
            .get(&window)
            .and_then(|toplevel| toplevel.found?.desk);

        self.desk_by_its_rule(window)
            .flatten()
            .or(found)
            .unwrap_or_else(|| self.desktop.shown_on(screen))
    }

    pub(super) fn settles_where_it_came(&mut self, window: WindowId, was_arranged_there: bool) {
        let floats = self.desktop.window(window).is_some_and(|known| {
            matches!(known.placement, Placement::Floating | Placement::Tiled(_))
        });

        if floats && !was_arranged_there && self.joins_the_others(window) {
            self.put(window, Placement::Arranged);
        }
    }

    pub fn float_the_focused_or_not(&mut self) {
        let Some(window) = self.head_that_is_used() else {
            return;
        };
        let Some(placement) = self.desktop.window(window).map(|known| known.placement) else {
            return;
        };

        match placement {
            Placement::Fullscreen => {}
            Placement::Maximized if !self.may_be_arranged(window) => {}

            Placement::Floating | Placement::Tiled(_) => {
                if self.may_be_arranged(window) {
                    self.put(window, Placement::Arranged);
                }
            }

            Placement::Arranged | Placement::Maximized => {
                self.desktop.uproot(window);
                self.put(window, Placement::Floating);
            }
        }
    }

    pub fn turn_the_focused_around(&mut self) {
        let arranged = self.head_that_is_used().filter(|window| {
            self.desktop
                .window(*window)
                .is_some_and(|known| known.placement == Placement::Arranged)
        });

        if let Some(window) = arranged
            && self.desktop.turn_around(window)
        {
            self.is_stale = true;
            self.tell_windows();
        }
    }

    pub(super) fn window_beside(&self, window: WindowId, toward: Edge) -> Option<WindowId> {
        let known = self.desktop.window(window)?;
        let free = self.free_on(self.screen_below(known.floating)?);

        if known.placement == Placement::Arranged {
            return self.desktop.beside(window, toward, free);
        }

        let home = self.desktop.home_of(known);
        let middle = |area: Rect| {
            (
                area.origin.x + area.size.width / 2,
                area.origin.y + area.size.height / 2,
            )
        };
        let here = middle(self.area_of_window(known));

        self.desktop
            .lowest_first()
            .filter(|other| other.placement == Placement::Arranged)
            .filter(|other| self.desktop.home_of(other) == home)
            .filter_map(|other| {
                let there = middle(self.area_of_window(other));
                let (along, aside) = match toward {
                    Edge::Left => (here.0 - there.0, here.1 - there.1),
                    Edge::Right => (there.0 - here.0, here.1 - there.1),
                    Edge::Top => (here.1 - there.1, here.0 - there.0),
                    Edge::Bottom => (there.1 - here.1, here.0 - there.0),
                };

                (along > 0).then_some((along + aside.abs(), other.id))
            })
            .min_by_key(|(away, _)| *away)
            .map(|(_, window)| window)
    }

    pub(super) fn window_used_last_on(&self, screen: &Screen) -> Option<WindowId> {
        self.desktop
            .latest_first_here()
            .into_iter()
            .filter(|(_, is_minimized)| !is_minimized)
            .map(|(window, _)| window)
            .find(|window| {
                self.desktop
                    .window(*window)
                    .and_then(|known| self.screen_below(known.floating))
                    .is_some_and(|there| there.shown.name == screen.shown.name)
            })
    }

    pub(super) fn exchange_with(&mut self, window: WindowId, other: WindowId) {
        self.desktop.exchange(window, other);
        self.is_stale = true;
        self.tell_windows();
    }

    pub(super) fn branch_below(&self, at: Point) -> Option<(WindowId, Lines)> {
        const GRIP: i32 = 4;
        const BEYOND_THE_GAP: i32 = 2;

        let grip = GRIP.max(self.dress.by.gap() / 2 + BEYOND_THE_GAP);
        let screen = self.screens.iter().find(|screen| screen.area.holds(at))?;
        let free = self.free_on(screen);
        let (window, area) = self
            .desktop
            .lowest_first()
            .filter(|window| window.placement == Placement::Arranged)
            .filter_map(|window| Some((window.id, self.desktop.area_with_its_gap(window, free)?)))
            .find(|(_, area)| area.holds(at))?;

        let is_at =
            |edge, away: i32| away < grip && self.desktop.line_at(window, edge, free).is_some();
        let lines = Lines {
            upright: is_at(Edge::Left, at.x - area.origin.x)
                || is_at(Edge::Right, area.right() - 1 - at.x),
            level: is_at(Edge::Top, at.y - area.origin.y)
                || is_at(Edge::Bottom, area.bottom() - 1 - at.y),
        };

        if lines == Lines::default() {
            return None;
        }

        let is_its_own = self
            .below((f64::from(at.x), f64::from(at.y)))
            .is_none_or(|placed| {
                self.window_without_its_menus(placed.surface) == Some(window)
                    || self.lies_on_the_ground(placed.surface)
            });

        is_its_own.then_some((window, lines))
    }

    fn lines_held(&self, window: WindowId, edges: Edges) -> [Option<Held>; 2] {
        let free = self
            .desktop
            .window(window)
            .and_then(|known| self.screen_below(known.floating))
            .map(|screen| self.free_on(screen))
            .unwrap_or_default();
        let held = |is_near, near, is_far, far| {
            let in_order = match (is_near, is_far) {
                (true, _) => [near, far],
                (_, true) => [far, near],
                _ => return None,
            };

            in_order.into_iter().find_map(|edge| {
                Some(Held {
                    edge,
                    from: self.desktop.line_at(window, edge, free)?,
                })
            })
        };

        [
            held(edges.left, Edge::Left, edges.right, Edge::Right),
            held(edges.top, Edge::Top, edges.bottom, Edge::Bottom),
        ]
    }

    pub(super) fn hold_the_branches(&mut self, window: WindowId, edges: Edges, started: Point) {
        let held = self.lines_held(window, edges);
        let lines = Lines {
            upright: held[0].is_some(),
            level: held[1].is_some(),
        };

        if lines == Lines::default() {
            return;
        }

        self.seat.grab = Some(Grab::Branches {
            window,
            held,
            started,
        });
        self.are_resized_together(window, true);
        self.look_below_the_pointer(0);
        self.seat.look = Look::Shape(lines.shape());
        self.tell_windows();
    }

    pub(super) fn lay_the_branches(
        &mut self,
        window: WindowId,
        held: [Option<Held>; 2],
        by: Option<Point>,
    ) {
        let Some(free) = self
            .desktop
            .window(window)
            .and_then(|known| self.screen_below(known.floating))
            .map(|screen| self.free_on(screen))
        else {
            return;
        };

        let nothing = Size::default();
        let toplevels = &self.toplevels;

        let least = |window| {
            toplevels
                .get(&window)
                .map_or(nothing, |toplevel| toplevel.bounded(nothing))
        };

        for Held { edge, from } in held.into_iter().flatten() {
            let at = by.map(|by| {
                from.saturating_add(match edge {
                    Edge::Left | Edge::Right => by.x,
                    Edge::Top | Edge::Bottom => by.y,
                })
            });

            self.desktop.lay_the_line(window, edge, at, free, &least);
        }

        self.is_stale = true;
        self.tell_windows();
    }

    pub(super) fn halve_the_branches(&mut self, window: WindowId, edges: Edges) {
        let held = self.lines_held(window, edges);

        self.lay_the_branches(window, held, None);
    }

    pub(super) fn may_be_arranged(&self, window: WindowId) -> bool {
        self.could_be_arranged(window) && self.arranges_where_it_is(window)
    }

    pub(super) fn may_be_dropped_into(&self, window: WindowId, screen: &str, desk: u32) -> bool {
        self.could_be_arranged(window) && self.arranges_on(screen, desk)
    }

    pub(super) fn placement_instead_of(&self, window: WindowId, placement: Placement) -> Placement {
        let filled = self.desktop.window(window).is_some_and(|known| {
            matches!(
                known.placement,
                Placement::Maximized | Placement::Fullscreen
            )
        });

        match placement {
            Placement::Arranged if !self.may_be_arranged(window) => Placement::Floating,

            Placement::Floating
                if filled && self.desktop.is_rooted(window) && self.may_be_arranged(window) =>
            {
                Placement::Arranged
            }

            _ => placement,
        }
    }

    pub(super) fn decide_whether_it_is_arranged(&mut self, window: WindowId) {
        if let Some(toplevel) = self.toplevels.get_mut(&window) {
            toplevel.stays_loose = toplevel.ruled.opens_as == Some(OpensAs::Normal);
        }

        let may_be_arranged = self.may_be_arranged(window);
        let joins = self.joins_the_others(window);
        let Some(toplevel) = self.toplevels.get_mut(&window) else {
            return;
        };
        let is_as_it_was = toplevel.found.is_some_and(|found| found.desk.is_some());

        let wanted = match toplevel.wanted {
            Placement::Arranged if !may_be_arranged => Placement::Floating,

            Placement::Floating | Placement::Tiled(_) if joins && !is_as_it_was => {
                Placement::Arranged
            }

            wanted => wanted,
        };

        if wanted == toplevel.wanted {
            return;
        }

        toplevel.wanted = wanted;
        toplevel.asked = None;

        if let Some(found) = &mut toplevel.found {
            found.placement = wanted;
        }

        self.x11_is_put(window, wanted);
    }

    pub(super) fn floats_if_it_must(&mut self, window: WindowId) {
        let is_arranged = self
            .toplevels
            .get(&window)
            .is_some_and(|toplevel| toplevel.wanted == Placement::Arranged);

        if is_arranged && !self.may_be_arranged(window) {
            self.put(window, Placement::Floating);
        }
    }

    pub(super) fn takes_root(&mut self, window: WindowId) {
        if self.joins_the_others(window) {
            let free = self.free_on_every_screen();

            self.desktop.root(window, &borrowed(&free));
        }
    }

    pub(super) fn keep_the_trees(&mut self) {
        if !self.arranges_windows && self.arranged_otherwise.is_empty() {
            return;
        }

        let astray: Vec<WindowId> = self
            .desktop
            .latest_first()
            .into_iter()
            .map(|(window, _)| window)
            .filter(|window| {
                self.desktop
                    .window(*window)
                    .is_some_and(|known| known.placement == Placement::Arranged)
                    && !self.arranges_where_it_is(*window)
            })
            .collect();

        for window in astray {
            self.lays(window, Placement::Floating);
        }

        let free = self.free_on_every_screen();

        self.desktop.keeps_the_trees(&borrowed(&free));
    }

    fn free_on_every_screen(&self) -> Vec<(String, Rect)> {
        self.screens
            .iter()
            .map(|screen| (screen.shown.name.clone(), self.free_on(screen)))
            .collect()
    }

    pub(super) fn area_it_will_have(&self, window: WindowId, screen: &Screen) -> Rect {
        let name = &screen.shown.name;
        let desk = self.desk_it_will_have(window, name);

        self.desktop
            .area_for_another(window, (name, desk), self.free_on(screen))
    }

    pub(super) fn size_once_it_floats(&self, window: WindowId, drawn: Size, free: Rect) -> Size {
        let part = |length: i32| length / 5 * 3;
        let size = Size {
            width: drawn.width.min(part(free.size.width)),
            height: drawn.height.min(part(free.size.height)),
        };

        self.toplevels
            .get(&window)
            .map_or(size, |toplevel| toplevel.bounded(size))
    }
}

pub(super) fn cut_to(placed: Placed, place: Rect, lies: Rect) -> Option<Placed> {
    let from = |placed: i32, place: i32, lies: i32| {
        if lies < place {
            place
        } else {
            placed.min(place)
        }
    };
    let left = from(placed.area.origin.x, place.origin.x, lies.origin.x);
    let top = from(placed.area.origin.y, place.origin.y, lies.origin.y);

    clipped(
        placed,
        Rect::new(left, top, place.right() - left, place.bottom() - top),
    )
}

fn borrowed(places: &[(String, Rect)]) -> Vec<(&str, Rect)> {
    places
        .iter()
        .map(|(name, area)| (name.as_str(), *area))
        .collect()
}
