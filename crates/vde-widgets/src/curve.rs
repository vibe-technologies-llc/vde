use vde_core::Rgb;

use crate::{Rect, Sketch};

const LOOKS: usize = 8;
const STEEPEST: f32 = 12.0;
const SHADES: f32 = 32.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Row {
    top: i32,
    tall: i32,
    covered: f32,
}

#[derive(Clone, Debug, PartialEq)]
struct Column {
    middle: f32,
    rows: Vec<Row>,
}

impl Column {
    fn through(column: f32, thick: f32, height_at: &impl Fn(f32) -> Option<f32>) -> Option<Self> {
        let middle = height_at(column + 0.5)?;
        let mut spans = [(0.0, 0.0); LOOKS];

        for (at, span) in spans.iter_mut().enumerate() {
            let (from, to) = (
                column + at as f32 / LOOKS as f32,
                column + (at + 1) as f32 / LOOKS as f32,
            );
            let before = height_at(from).unwrap_or(middle);
            let after = height_at(to).unwrap_or(middle);

            let steep = ((after - before) * LOOKS as f32).clamp(-STEEPEST, STEEPEST);
            let reach = thick / 2.0 * steep.hypot(1.0);

            let amid = (before + after) / 2.0;

            *span = (amid - reach, amid + reach);
        }

        let (top, bottom) = spans
            .iter()
            .fold((f32::MAX, f32::MIN), |(top, bottom), (from, to)| {
                (top.min(*from), bottom.max(*to))
            });
        let mut rows: Vec<Row> = Vec::new();

        for row in top.floor() as i32..bottom.ceil() as i32 {
            let (above, below) = (row as f32, row as f32 + 1.0);

            let covered: f32 = spans
                .iter()
                .map(|(from, to)| (to.min(below) - from.max(above)).max(0.0))
                .sum();
            let covered = (covered / LOOKS as f32 * SHADES).round() / SHADES;

            match rows.last_mut() {
                Some(last) if last.covered == covered => last.tall += 1,
                _ if covered == 0.0 => {}

                _ => rows.push(Row {
                    top: row,
                    tall: 1,
                    covered,
                }),
            }
        }

        Some(Self {
            middle: middle.round(),
            rows,
        })
    }
}

impl Sketch<'_> {
    pub fn curve(
        &mut self,
        within: Rect,
        thick: f32,
        colour: Rgb,
        under: f32,
        height_at: impl Fn(f32) -> Option<f32>,
    ) {
        let columns = within.width.floor() as usize;
        let mut begun: Option<(usize, Column)> = None;

        for column in 0..=columns {
            let here = (column < columns)
                .then(|| Column::through(column as f32, thick, &height_at))
                .flatten();
            let goes_on =
                matches!((&begun, &here), (Some((_, before)), Some(now)) if before == now);

            if goes_on {
                continue;
            }

            if let Some((from, stroke)) = begun {
                let (left, wide) = (within.x.round() + from as f32, (column - from) as f32);

                let below = Rect::new(left, stroke.middle, wide, within.bottom() - stroke.middle);

                self.faded(below, colour, under, 0.0);

                for Row { top, tall, covered } in stroke.rows {
                    self.faded(
                        Rect::new(left, top as f32, wide, tall as f32),
                        colour,
                        covered,
                        0.0,
                    );
                }
            }

            begun = here.map(|stroke| (column, stroke));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Column, Row};

    fn covered(column: &Column) -> f32 {
        column
            .rows
            .iter()
            .map(|row| row.covered * row.tall as f32)
            .sum()
    }

    #[test]
    fn a_line_covers_as_much_of_each_pixel_as_it_lies_on() {
        let level = Column::through(4.0, 2.0, &|_| Some(10.5)).unwrap();
        let part = |top, tall, covered| Row { top, tall, covered };

        assert_eq!(
            level.rows,
            [part(9, 1, 0.5), part(10, 1, 1.0), part(11, 1, 0.5)]
        );

        let slanted = Column::through(4.0, 2.0, &Some).unwrap();

        assert!((covered(&slanted) - 2.0 * 2.0_f32.sqrt()).abs() < 0.2);
        assert!(slanted.rows.len() >= 3);
    }
}
