use std::{collections::HashMap, time::Duration};

use vde_config::{SideBySide, Tiles};
use vde_core::{Edge, Point, Rect};
use vde_wm::{Placement, Window, WindowId};

use super::{
    Placed, Round, Shell,
    carried::Fade,
    frames::Piece,
    overview::clipped,
    seat::{Grab, edges_beside},
    sharing::Lines,
};

#[derive(Debug)]
pub struct Dress {
    pub(super) by: SideBySide,
    paling: HashMap<WindowId, Fade>,
}

impl Default for Dress {
    fn default() -> Self {
        Self {
            by: SideBySide {
                gap: 0,
                corners: 0,
                marks_the_used: false,
                others_are_paler_by: 0,
                ..SideBySide::default()
            },
            paling: HashMap::new(),
        }
    }
}

impl Shell {
    pub fn dresses_the_arranged(&mut self, by: SideBySide) {
        if self.dress.by == by {
            return;
        }

        self.dress.by = by;
        self.desktop.keeps_a_gap(by.gap());
        self.is_stale = true;
        self.ask_for_icons();
        self.tell_windows();
    }

    pub(super) fn is_dressed(&self, window: &Window) -> bool {
        window.placement == Placement::Arranged && !self.desktop.is_alone_at_home(window.id)
    }

    fn is_the_one_used(&self, window: WindowId) -> bool {
        self.desktop
            .focused()
            .is_some_and(|focused| focused.id == window)
    }

    pub(super) fn height_of_the_bar_while_arranged(&self, window: WindowId) -> i32 {
        let Some(bars) = self.bars() else {
            return 0;
        };

        if self.dress.by.has_title_bars {
            return bars.height();
        }

        if self.dress.by.has_strips() && self.lies_beside_others(window) {
            bars.height_of_a_strip()
        } else {
            0
        }
    }

    pub(super) fn wears_a_strip(&self, window: &Window) -> bool {
        window.placement == Placement::Arranged && !self.dress.by.has_title_bars
    }

    pub(super) fn is_tinted(&self, window: &Window) -> bool {
        self.dress.by.look == Tiles::WithNames
            && self.dress.by.marks_the_used
            && self.is_dressed(window)
            && self.is_the_one_used(window.id)
    }

    pub(super) fn dress_the_window(&self, window: &Window, placed: &mut Vec<Placed>, first: usize) {
        if !self.is_dressed(window) {
            return;
        }

        let by = self.dress.by;
        let paleness = self.paleness_of(window);
        let is_seamless = by.gap == 0 && by.corners == 0;

        for placed in &mut placed[first..] {
            placed.opacity *= paleness;

            if is_seamless && placed.piece == Piece::Line {
                placed.piece = Piece::Seam;
            }
        }

        if !by.marks_the_used || !self.is_the_one_used(window.id) {
            return;
        }

        let piece = match by.look {
            Tiles::WithNames
                if placed[first..]
                    .iter()
                    .any(|piece| piece.piece == Piece::Bar) =>
            {
                return;
            }

            Tiles::NoGaps => Piece::Crown,
            Tiles::Cards | Tiles::WithNames => Piece::Ring,
        };
        let Some(edge) = placed[first..]
            .iter_mut()
            .find(|placed| matches!(placed.piece, Piece::Line | Piece::Seam))
        else {
            return;
        };

        if piece == Piece::Ring {
            edge.piece = piece;
        } else {
            let mark = Placed { piece, ..*edge };

            placed.push(mark);
        }
    }

    fn lies_behind_the_arranged(&self, window: &Window) -> bool {
        let covers_its_screen = matches!(
            window.placement,
            Placement::Maximized | Placement::Fullscreen
        );
        let mut arranged_above = self
            .desktop
            .lowest_first()
            .rev()
            .take_while(|other| other.id != window.id)
            .filter(|other| other.placement == Placement::Arranged);

        covers_its_screen
            && arranged_above
                .any(|other| self.desktop.home_of(other) == self.desktop.home_of(window))
    }

    pub(super) fn keep_to_its_place_behind_the_arranged(
        &self,
        window: &Window,
        placed: &mut Vec<Placed>,
        first: usize,
    ) {
        if !self.lies_behind_the_arranged(window) {
            return;
        }

        let place = self.desktop.is_rooted(window.id).then(|| {
            self.area_of_window(&Window {
                placement: Placement::Arranged,
                ..*window
            })
        });
        let kept: Vec<Placed> = placed
            .drain(first..)
            .filter_map(|placed| clipped(placed, place?))
            .collect();

        placed.extend(kept);
    }

    fn paleness_at_rest(&self, window: &Window) -> f32 {
        if self.is_dressed(window) && !self.is_the_one_used(window.id) {
            self.dress.by.others_are_seen_by()
        } else {
            1.0
        }
    }

    pub(super) fn is_pale(&self, window: &Window) -> bool {
        self.paleness_at_rest(window) < 1.0
    }

    fn paleness_of(&self, window: &Window) -> f32 {
        self.dress.paling.get(&window.id).map_or_else(
            || self.paleness_at_rest(window),
            |fade| fade.at(self.seen_at()),
        )
    }

    pub(super) fn let_the_others_pale(&mut self) {
        const LASTS: u32 = 120;

        let now = self.begins_now();
        let paling = self
            .desktop
            .lowest_first()
            .filter(|window| self.is_dressed(window))
            .map(|window| {
                let to = self.paleness_at_rest(window);
                let fade = match self.dress.paling.get(&window.id) {
                    Some(known) if known.to.total_cmp(&to).is_eq() => *known,

                    Some(known) => Fade {
                        from: known.at(now),
                        to,
                        began: now,
                        lasts: self.moving.lasts(LASTS),
                    },

                    None => Fade {
                        from: to,
                        to,
                        began: now,
                        lasts: Duration::ZERO,
                    },
                };

                (window.id, fade)
            })
            .collect();

        self.dress.paling = paling;
    }

    pub(super) fn is_anything_paling(&self) -> bool {
        self.dress
            .paling
            .values()
            .any(|fade| !fade.is_over(self.now))
    }

    pub(super) fn place_the_line_in_hand(&self, above: &Window, placed: &mut Vec<Placed>) {
        let Some(toplevel) = self.toplevels.get(&above.id) else {
            return;
        };

        placed.extend(self.lines_in_hand_above(above).into_iter().map(|area| {
            let round = Round { area, corner: 0.0 };

            Placed::of_a_frame(toplevel.frame, Piece::Handle, area, round)
        }));
    }

    fn lines_in_hand_above(&self, above: &Window) -> Vec<Rect> {
        let Some((window, edges)) = self.edges_in_hand() else {
            return Vec::new();
        };
        let Some(known) = self.desktop.window(window) else {
            return Vec::new();
        };
        let home = self.desktop.home_of(known);
        let topmost = self
            .desktop
            .lowest_first()
            .filter(|other| other.placement == Placement::Arranged)
            .rfind(|other| self.desktop.home_of(other) == home);

        if topmost.map(|topmost| topmost.id) != Some(above.id) {
            return Vec::new();
        }

        let free = self
            .screen_below(known.floating)
            .map(|screen| self.free_on(screen))
            .unwrap_or_default();

        edges
            .into_iter()
            .flatten()
            .filter_map(|edge| self.desktop.room_around_the_line(window, edge, free))
            .collect()
    }

    fn edges_in_hand(&self) -> Option<(WindowId, [Option<Edge>; 2])> {
        if let Some(Grab::Branches { window, held, .. }) = self.grabs() {
            return Some((window, held.map(|held| held.map(|held| held.edge()))));
        }

        let (window, lines) = self.seat.line?;

        self.desktop
            .window(window)
            .filter(|known| known.placement == Placement::Arranged)
            .and_then(|_| Some((window, self.edges_at(window, lines, self.pointer()?.at)?)))
    }

    fn edges_at(&self, window: WindowId, lines: Lines, at: Point) -> Option<[Option<Edge>; 2]> {
        let known = self.desktop.window(window)?;
        let edges = edges_beside(at, self.area_of_window(known), lines);
        let either = |is_first: bool, first, is_last: bool, last| {
            if is_first {
                Some(first)
            } else {
                is_last.then_some(last)
            }
        };

        Some([
            either(edges.left, Edge::Left, edges.right, Edge::Right),
            either(edges.top, Edge::Top, edges.bottom, Edge::Bottom),
        ])
    }
}
