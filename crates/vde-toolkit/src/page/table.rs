use vde_aloud::Role;
use vde_core::{Picture, Rgb};
use vde_widgets::{Icon, Ink, Measure, Rect, Shape, mixed, named};

use super::{ASIDE, CONTROL, Deed, ICON, Pen, RADIUS, Widened, Widening};
use crate::{
    element::{Head, Line},
    heard::Label,
    words,
};

pub const NAME_LEAST: f32 = 180.0;
pub const GRIP: f32 = 8.0;
const ABOVE_THE_HEADS: f32 = 4.0;

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn chosen_colour(&self) -> Rgb {
        const CHOSEN: f32 = 0.18;

        mixed(self.behind, self.on.wear.accent, CHOSEN)
    }

    pub(super) fn draw_the_bands(
        &mut self,
        runs: impl Iterator<Item = std::ops::Range<usize>>,
        rect: Rect,
        step: f32,
        (first, last): (usize, usize),
    ) {
        let chosen = self.chosen_colour();
        let radius = self.on.of(RADIUS);
        let top_of = |row: usize| (rect.y + row as f32 * step).round();

        for run in runs {
            let top = top_of(run.start.max(first));
            let bottom = top_of(run.end.min(last));

            if bottom > top {
                let band = Rect {
                    y: top,
                    height: bottom - top,
                    ..rect
                };

                self.on.fill(band, chosen, radius);
            }
        }
    }

    pub(super) fn draw_standing_ring(&mut self, rect: Rect) {
        let inside = self.on.thin();
        let width = if self.on.has_heavy_ring {
            self.on.ring_width()
        } else {
            inside
        };
        let radius = self.on.of(RADIUS);
        let ink = self.on.wear.accent_ink;

        self.on.border(rect.inset(inside), ink, radius, width);
    }

    fn columns_of_a_line(&self, line: &Line<M>, rect: Rect) -> Vec<Rect> {
        let wides: Vec<f32> = line.columns.iter().map(|column| column.wide).collect();

        columns_in(&self.wides(&wides), rect, self.on.of(NAME_LEAST))
    }

    pub(super) fn name_of_a_line(&self, line: &Line<M>, rect: Rect) -> Rect {
        const AFTER_THE_PICTURE: f32 = 0.7;

        let aside = self.on.of(ASIDE);
        let left = rect.x + aside + self.on.of(line.side) + aside * AFTER_THE_PICTURE;
        let end = self
            .columns_of_a_line(line, rect)
            .first()
            .map_or(rect.right() - aside, |cell| cell.x);

        Rect {
            x: left,
            width: (end - left).max(0.0),
            ..rect
        }
    }

    pub(super) fn draw_line(&mut self, line: &Line<M>, rect: Rect, who: u64) {
        const BEFORE_THE_SIGN: f32 = 10.0;

        let deed = self.deed_of(line.means.as_ref(), line.menu.as_ref());
        let aside = self.on.of(ASIDE);

        self.call(who, || {
            let columns: Vec<&str> = line
                .columns
                .iter()
                .map(|column| column.text.as_str())
                .filter(|text| !text.is_empty())
                .collect();

            Label::named(line.text.as_str())
                .about(columns.join(", "))
                .chosen(line.is_chosen)
        });

        let side = self.on.of(line.side);

        let picture = Rect {
            x: rect.x + aside,
            width: side,
            ..rect
        };

        if !self.is_seen(rect) {
            self.target(who, rect, deed, line.menu.clone());
            return;
        }

        let wear = *self.on.wear;
        let radius = self.on.of(RADIUS);
        let can_be_pressed = !matches!(deed, Deed::Nothing);
        let chosen = self.chosen_colour();

        let rest = if line.is_chosen { chosen } else { self.behind };

        if line.is_chosen && !self.is_in_a_table {
            self.on.fill(rect, chosen, radius);
        }

        let behind = self.light(who, rect, (rest, rest), radius, can_be_pressed);

        let strength = self.strength(line.is_chosen);

        if let Some(drawn) = &line.picture {
            self.draw_faded(picture, side, drawn, strength);
        } else {
            let ink = mixed(behind, wear.accent_ink, strength);

            self.on
                .icon_within(picture, ICON.max(line.side * 0.7), line.icon, ink, behind);
        }

        let cells = self.columns_of_a_line(line, rect);

        for (column, cell) in line.columns.iter().zip(&cells) {
            let room = Rect {
                x: cell.x + aside,
                width: (cell.width - 2.0 * aside).max(0.0),
                ..*cell
            };
            let ink = Ink::of(wear.faint, behind).small();

            if column.is_at_the_end {
                self.on.right(room, &column.text, ink);
            } else {
                self.on.left(room, &column.text, ink);
            }
        }

        let name = self.name_of_a_line(line, rect);
        let ink = mixed(behind, self.colour_of(line.tone), strength);

        let room = match line.after {
            Some(_) => Rect {
                width: (name.width - self.on.of(ICON + BEFORE_THE_SIGN)).max(0.0),
                ..name
            },
            None => name,
        };
        let written = self.on.left(room, &line.text, Ink::of(ink, behind));

        if let Some(icon) = line.after {
            let at = Rect {
                x: (name.x + written + self.on.of(BEFORE_THE_SIGN)).round(),
                width: self.on.of(ICON),
                ..rect
            };

            self.on.icon_within(at, 13.0, icon, wear.faint, behind);
        }

        if !self.is_in_a_table {
            self.ring(who, rect);
        }

        let grabbed = Rect {
            width: (name.right() - rect.x).min(rect.width),
            ..rect
        };
        let deed = match deed {
            Deed::Pick { list, at, name, .. } if self.is_in_a_table => Deed::Pick {
                list,
                at,
                grabs: Some(grabbed),
                name,
            },
            deed => deed,
        }
        .named_at(Rect {
            width: (written + aside * 0.5).min(name.width),
            ..name
        });

        self.target(who, rect, deed, line.menu.clone());
    }

    pub(super) fn strength(&self, is_chosen: bool) -> f32 {
        match (self.is_dimmed, is_chosen) {
            (false, _) => 1.0,
            (true, false) => 0.5,
            (true, true) => 0.7,
        }
    }

    pub(super) fn draw_faded(&mut self, around: Rect, side: f32, picture: &Picture, opacity: f32) {
        self.on.picture_amid(around, side, picture);

        if let Some(Shape::Picture { opacity: drawn, .. }) = self.on.shapes.last_mut() {
            *drawn = opacity;
        }
    }

    fn wides(&self, usual: &[f32]) -> Vec<f32> {
        usual
            .iter()
            .enumerate()
            .map(|(place, wide)| match self.look.widened {
                Some((Widened::Column(held), pixels)) if held == place => pixels,
                _ => self.on.of(*wide),
            })
            .collect()
    }

    pub(super) fn draw_the_heads(&mut self, heads: &[Head<M>], rect: Rect, who: u64) {
        const BETWEEN_THE_LINE: f32 = 3.0;
        const BEFORE_THE_MARK: f32 = 5.0;
        const MARK: f32 = 10.0;
        const DIVIDER: f32 = 0.5;
        const NARROWEST_COLUMN: f32 = 64.0;

        let wear = *self.on.wear;
        let aside = self.on.of(ASIDE);
        let radius = self.on.of(RADIUS);
        let thin = self.on.thin();
        let has_totals = heads.iter().any(|head| head.total.is_some());
        let (line, above) = (line_of_a_head(self.on.measure), self.on.of(ABOVE_THE_HEADS));

        if !self.is_bare {
            self.on.fill(
                Rect {
                    y: rect.bottom() + self.on.of(BETWEEN_THE_LINE),
                    height: thin,
                    ..rect
                },
                wear.line,
                0.0,
            );
        }

        let Some((first, others)) = heads.split_first() else {
            return;
        };
        let usual: Vec<f32> = others.iter().filter_map(|head| head.wide).collect();
        let wides = self.wides(&usual);
        let cells = columns_in(&wides, rect, self.on.of(NAME_LEAST));
        let name = Rect {
            width: cells.first().map_or(rect.width, |cell| cell.x - rect.x),
            ..rect
        };

        let shown = std::iter::once((first, name)).chain(others.iter().zip(cells.iter().copied()));

        for (place, (head, part)) in shown.enumerate() {
            let who = named((who, place));
            let behind = self.light(who, part, (self.behind, wear.raised), radius, true);
            let colour = if head.is_falling.is_some() {
                wear.accent_ink
            } else {
                wear.faint
            };

            let ink = Ink::of(colour, behind)
                .small()
                .bold_if(head.is_falling.is_some());

            let lowest = Rect {
                x: part.x + aside,
                width: (part.width - 2.0 * aside).max(0.0),
                y: part.y + if has_totals { line + above } else { 0.0 },
                height: if has_totals { line } else { part.height },
            };
            let room = Rect {
                y: lowest.y - if head.total.is_some() { line } else { 0.0 },
                ..lowest
            };

            if let Some(total) = &head.total {
                let ink = Ink::of(wear.text, behind).bold();

                if head.is_at_the_end {
                    self.on.right(lowest, total, ink);
                } else {
                    self.on.left(lowest, total, ink);
                }
            }

            let (mark, before) = (self.on.of(MARK), self.on.of(BEFORE_THE_MARK));

            let marked = head.is_falling.map_or(0.0, |_| mark + before);
            let text = Rect {
                width: (room.width - marked).max(0.0),
                ..room
            };

            let (written, at) = if head.is_at_the_end {
                let written = self.on.right(
                    Rect {
                        x: room.x + marked,
                        ..text
                    },
                    &head.text,
                    ink,
                );

                (written, room.right() - written - before - mark)
            } else {
                let written = self.on.left(text, &head.text, ink);

                (written, room.x + written + before)
            };

            if let Some(is_falling) = head.is_falling.filter(|_| written > 0.0) {
                let icon = if is_falling { Icon::Down } else { Icon::Up };
                let at = Rect {
                    x: at,
                    width: mark,
                    ..room
                };

                self.on.icon_within(at, 9.0, icon, colour, behind);
            }

            self.call(who, || {
                let sorted = head.is_falling.map_or("", |is_falling| {
                    if is_falling {
                        words::sorted_downwards()
                    } else {
                        words::sorted_upwards()
                    }
                });

                let about = [head.total.as_deref().unwrap_or_default(), sorted]
                    .into_iter()
                    .filter(|told| !told.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ");

                Label::of(Role::ColumnHeader, head.text.as_str()).about(about)
            });
            self.target(who, part, Deed::Say(head.means.clone()), head.menu.clone());
            self.ring(who, part);
        }

        let taken: f32 = cells.iter().map(|cell| cell.width).sum();

        for (place, (head, cell)) in others.iter().zip(&cells).enumerate() {
            let Some(resized) = &head.resized else {
                continue;
            };
            let grip = self.on.of(GRIP);
            let least = self.on.of(NARROWEST_COLUMN);
            let most = (rect.width - self.on.of(NAME_LEAST) - (taken - cell.width)).max(least);
            let around = Rect {
                x: cell.x - (grip / 2.0).round(),
                width: grip,
                ..rect
            };

            let widening = Widening {
                of: Widened::Column(place),
                is_stacked: false,
                from: cell.right(),
                faces: -1.0,
                wide: cell.width,
                least,
                most,
                whole: None,
                resized: resized.clone(),
            };
            let is_held = matches!(
                self.look.widened,
                Some((Widened::Column(held), _)) if held == place
            );
            let is_lit = is_held || self.look.widened.is_none() && self.is_pointed(around);
            let line = Rect {
                x: cell.x,
                width: thin,
                ..rect
            }
            .centered(thin, (rect.height * DIVIDER).round());
            let lit = mixed(wear.line, wear.accent, 0.6);

            self.on.fill(line, wear.line, 0.0);
            self.on
                .glow(("divider", who, place), line, lit, 0.0, is_lit);

            let head_of_it = named((who, place + 1));

            if let Some(target) = self
                .targets
                .iter_mut()
                .find(|target| target.who == head_of_it)
            {
                target.widens = Some(widening.clone());
            }

            self.target(
                named((who, "widen", place)),
                around,
                Deed::Widen(widening),
                head.menu.clone(),
            );
        }
    }
}

pub fn columns_in(wides: &[f32], room: Rect, name_least: f32) -> Vec<Rect> {
    let mut taken = 0.0;

    let shown: Vec<f32> = wides
        .iter()
        .copied()
        .take_while(|wide| {
            taken += wide;
            taken <= room.width - name_least
        })
        .collect();
    let mut left = room.right() - shown.iter().sum::<f32>();

    shown
        .into_iter()
        .map(|wide| {
            let cell = Rect {
                x: left,
                width: wide,
                ..room
            };

            left += wide;
            cell
        })
        .collect()
}

fn line_of_a_head(measure: &Measure) -> f32 {
    const USUAL: f32 = 18.0;

    measure.of(USUAL).max(measure.small.height.ceil())
}

pub fn tall_of_the_heads<M>(heads: &[Head<M>], measure: &Measure) -> f32 {
    const BELOW: f32 = 6.0;

    if heads.iter().any(|head| head.total.is_some()) {
        measure.of(ABOVE_THE_HEADS) + 2.0 * line_of_a_head(measure) + measure.of(BELOW)
    } else {
        measure.of(CONTROL)
    }
}

#[cfg(test)]
mod tests {
    use vde_widgets::Rect;

    use super::columns_in;

    fn places(wides: &[f32], width: f32) -> Vec<(f32, f32)> {
        columns_in(wides, Rect::new(10.0, 0.0, width, 30.0), 180.0)
            .into_iter()
            .map(|cell| (cell.x, cell.width))
            .collect()
    }

    #[test]
    fn columns_stand_at_the_right_edge_and_the_name_has_the_rest() {
        assert_eq!(
            places(&[100.0, 170.0, 160.0], 800.0),
            [(380.0, 100.0), (480.0, 170.0), (650.0, 160.0)]
        );
    }

    #[test]
    fn columns_are_hidden_from_the_right_when_there_is_no_room_for_them() {
        assert_eq!(places(&[100.0, 170.0, 160.0], 450.0).len(), 2);
        assert_eq!(places(&[100.0, 170.0, 160.0], 300.0), [(210.0, 100.0)]);
        assert!(places(&[100.0, 170.0], 270.0).is_empty());
    }

    #[test]
    fn a_column_that_does_not_fit_hides_those_after_it_even_if_they_would() {
        assert_eq!(places(&[100.0, 400.0, 60.0], 450.0), [(360.0, 100.0)]);
    }
}
