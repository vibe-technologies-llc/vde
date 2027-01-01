use vde_core::{Edge, Point, Rect, Size};
use vde_wm::{Placement, Span, Split, Tile, Window, WindowId};

use super::{
    Shape, Shell,
    screens::Screen,
    seat::{Edges, Grab, Look},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lines {
    pub upright: bool,
    pub level: bool,
}

#[derive(Clone, Copy, Debug)]
struct Reach {
    least: i32,
    most: i32,
}

struct Shared {
    screen: String,
    desk: u32,
    free: Rect,
}

impl Lines {
    pub fn held_by(edges: Edges, tile: Tile) -> Option<Self> {
        let is_inner = |is_held, edge| is_held && !tile.touches(edge);
        let lines = Self {
            upright: is_inner(edges.left, Edge::Left) || is_inner(edges.right, Edge::Right),
            level: is_inner(edges.top, Edge::Top) || is_inner(edges.bottom, Edge::Bottom),
        };

        (lines != Self::default()).then_some(lines)
    }

    pub const fn shape(self) -> Shape {
        match (self.upright, self.level) {
            (true, true) => Shape::Move,
            (true, false) => Shape::ColResize,
            _ => Shape::RowResize,
        }
    }
}

impl Reach {
    fn of(length: i32) -> Self {
        const NARROWEST: i32 = 160;
        const PART: i32 = 4;

        let least = NARROWEST.min(length / PART);

        Self {
            least,
            most: length - least,
        }
    }

    fn holds_one(&mut self, span: Span, length: i32, (least, most): (i32, i32)) {
        let (from, to) = match span {
            Span::Whole => return,
            Span::First => (least, most),
            Span::Second => (length.saturating_sub(most), length.saturating_sub(least)),
        };

        self.least = self.least.max(from);
        self.most = self.most.min(to);
    }

    fn nearest(self, line: i32) -> Option<i32> {
        (self.least <= self.most).then(|| line.clamp(self.least, self.most))
    }
}

impl Shell {
    fn shared_by(&self, window: &Window) -> Option<Shared> {
        let screen = self.screen_below(window.floating)?;

        Some(Shared {
            screen: screen.shown.name.clone(),
            desk: self.desktop.desk_it_is_on(window),
            free: self.free_on(screen),
        })
    }

    pub(super) fn shares_the_line_with(&self, one: WindowId, other: WindowId) -> bool {
        let shared = |id| {
            let window = self.desktop.window(id).filter(|window| {
                matches!(window.placement, Placement::Tiled(_) | Placement::Arranged)
            })?;
            let Shared { screen, desk, .. } = self.shared_by(window)?;

            Some((screen, desk, window.placement == Placement::Arranged))
        };

        shared(one).is_some_and(|here| shared(other) == Some(here))
    }

    pub(super) fn line_below(&self, at: Point) -> Option<(WindowId, Lines)> {
        const GRIP: i32 = 4;

        if self.is_locked() || self.is_seen_from_above() {
            return None;
        }

        if let Some(found) = self.branch_below(at) {
            return Some(found);
        }

        let screen = self.screens.iter().find(|screen| screen.area.holds(at))?;
        let name = &screen.shown.name;
        let desk = self.desktop.shown_on(name);
        let free = self.free_on(screen);

        let split = self.desktop.split_on(name, desk);
        let lines = split.lines(free);
        let (x, y) = (free.origin.x + lines.x, free.origin.y + lines.y);

        let near = Lines {
            upright: (at.x - x).abs() < GRIP,
            level: (at.y - y).abs() < GRIP,
        };

        if near == Lines::default() || !free.holds(at) {
            return None;
        }

        let there = |x: i32, y: i32| {
            self.desktop
                .tiled_on(name, desk)
                .any(|window| window.area(screen.area, free, split).holds(Point { x, y }))
        };
        let found = Lines {
            upright: near.upright && there(x - 1, at.y) && there(x, at.y),
            level: near.level && there(at.x, y - 1) && there(at.x, y),
        };
        let top = self
            .below((f64::from(at.x), f64::from(at.y)))
            .and_then(|placed| self.window_without_its_menus(placed.surface))?;
        let is_tiled = self
            .desktop
            .tiled_on(name, desk)
            .any(|window| window.id == top);

        (is_tiled && found != Lines::default()).then_some((top, found))
    }

    pub(super) fn hold_the_line(&mut self, window: WindowId, lines: Lines, started: Point) {
        let Some(known) = self.desktop.window(window).copied() else {
            return;
        };
        let Some(Shared { screen, desk, free }) = self.shared_by(&known) else {
            return;
        };

        self.seat.grab = Some(Grab::Shares {
            window,
            lines,
            from: self.desktop.split_on(&screen, desk).lines(free),
            started,
        });
        self.are_resized_together(window, true);
        self.look_below_the_pointer(0);
        self.seat.look = Look::Shape(lines.shape());
        self.tell_windows();
    }

    pub(super) fn are_resized_together(&mut self, window: WindowId, is_resized: bool) {
        let together: Vec<WindowId> = self
            .toplevels
            .keys()
            .copied()
            .filter(|other| self.shares_the_line_with(window, *other))
            .collect();

        for window in together {
            if let Some(toplevel) = self.toplevels.get_mut(&window) {
                toplevel.is_resized = is_resized;
            }
        }
    }

    pub(super) fn lay_the_line(&mut self, window: WindowId, lines: Lines, wanted: Point) {
        let Some(known) = self.desktop.window(window).copied() else {
            return;
        };
        let Some(Shared { screen, desk, free }) = self.shared_by(&known) else {
            return;
        };

        let before = self.desktop.split_on(&screen, desk);
        let now = before.lines(free);
        let wanted = Point {
            x: if lines.upright { wanted.x } else { now.x },
            y: if lines.level { wanted.y } else { now.y },
        };
        let tiled = self
            .desktop
            .tiled_on(&screen, desk)
            .filter_map(|window| Some((window.id, tile_of(window)?)))
            .collect::<Vec<_>>();

        let split = Split::with_lines_at(self.nearest_line(wanted, free, &tiled), free);

        if split != before {
            self.desktop.is_split(&screen, desk, split);
            self.is_stale = true;
            self.tell_windows();
        }
    }

    pub(super) fn lay_the_line_in_the_middle(&mut self, window: WindowId, lines: Lines) {
        let free = self
            .desktop
            .window(window)
            .and_then(|known| self.shared_by(known))
            .map(|shared| shared.free);

        if let Some(free) = free {
            self.lay_the_line(window, lines, Split::HALVES.lines(free));
        }
    }

    fn nearest_line(&self, wanted: Point, free: Rect, tiled: &[(WindowId, Tile)]) -> Point {
        let Size { width, height } = free.size;

        let (mut across, mut down) = (Reach::of(width), Reach::of(height));

        for (window, tile) in tiled {
            let Some(toplevel) = self.toplevels.get(window) else {
                continue;
            };
            let least = toplevel.bounded(Size::default());
            let most = toplevel.bounded(Size {
                width: i32::MAX,
                height: i32::MAX,
            });

            across.holds_one(tile.across, width, (least.width, most.width));
            down.holds_one(tile.down, height, (least.height, most.height));
        }

        Point {
            x: across.nearest(wanted.x).unwrap_or(wanted.x),
            y: down.nearest(wanted.y).unwrap_or(wanted.y),
        }
    }

    pub(super) fn split_with(
        &self,
        window: WindowId,
        placement: Placement,
        screen: &Screen,
    ) -> (u32, Split) {
        let name = &screen.shown.name;
        let desk = self
            .desktop
            .window(window)
            .filter(|known| {
                self.screen_below(known.floating)
                    .is_some_and(|here| here.shown.name == *name)
            })
            .map_or_else(
                || self.desktop.shown_on(name),
                |known| self.desktop.desk_it_is_on(known),
            );
        let Placement::Tiled(tile) = placement else {
            return (desk, self.desktop.split_on(name, desk));
        };
        let free = self.free_on(screen);

        let mut tiled: Vec<(WindowId, Tile)> = self
            .desktop
            .tiled_on(name, desk)
            .filter(|other| other.id != window)
            .filter_map(|other| Some((other.id, tile_of(other)?)))
            .collect();

        let split = if tiled.is_empty() {
            Split::HALVES
        } else {
            self.desktop.split_on(name, desk)
        };

        tiled.push((window, tile));

        (
            desk,
            Split::with_lines_at(self.nearest_line(split.lines(free), free, &tiled), free),
        )
    }

    fn is_led_from_its_far_sides(&self, window: &Window) -> (bool, bool) {
        let Some(Grab::Branches {
            window: of_the_line,
            held,
            ..
        }) = self.grabs()
        else {
            return (false, false);
        };

        if !self.shares_the_line_with(of_the_line, window.id) {
            return (false, false);
        }

        let free = self
            .screen_below(window.floating)
            .map(|screen| self.free_on(screen))
            .unwrap_or_default();
        let [across, down] = held.map(|held| {
            held.is_some_and(|held| {
                self.desktop
                    .is_led_from_its_far_edge(window.id, (of_the_line, held.edge()), free)
            })
        });

        (across, down)
    }

    pub(super) fn pinned_while_shared(&self, window: &Window, area: Rect, size: Size) -> Point {
        if size == area.size {
            return area.origin;
        }

        let is_of_wayland = self
            .toplevels
            .get(&window.id)
            .is_some_and(|toplevel| !toplevel.is_of_x11());

        if window.placement == Placement::Fullscreen && is_of_wayland {
            return Point {
                x: area.origin.x + (area.size.width - size.width) / 2,
                y: area.origin.y + (area.size.height - size.height) / 2,
            };
        }

        if window.placement == Placement::Arranged {
            let (across, down) = self.is_led_from_its_far_sides(window);

            return Point {
                x: if across {
                    area.right().saturating_sub(size.width)
                } else {
                    area.origin.x
                },
                y: if down {
                    area.bottom().saturating_sub(size.height)
                } else {
                    area.origin.y
                },
            };
        }

        let is_shared = matches!(
            self.grabs(),
            Some(Grab::Shares { window: held, .. }) if self.shares_the_line_with(held, window.id)
        );
        let Some(tile) = tile_of(window).filter(|_| is_shared) else {
            return area.origin;
        };

        Point {
            x: match tile.across {
                Span::Second => area.right().saturating_sub(size.width),
                Span::Whole | Span::First => area.origin.x,
            },
            y: match tile.down {
                Span::Second => area.bottom().saturating_sub(size.height),
                Span::Whole | Span::First => area.origin.y,
            },
        }
    }
}

const fn tile_of(window: &Window) -> Option<Tile> {
    match window.placement {
        Placement::Tiled(tile) => Some(tile),
        Placement::Floating
        | Placement::Arranged
        | Placement::Maximized
        | Placement::Fullscreen => None,
    }
}
