use std::ops::Range;

use vde_core::{Rect, Seen};

use crate::{
    painter::Stroke,
    pipelines::{Colours, Laid, Round, Yuv},
};

const MOST_AREAS: usize = 4;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Content {
    pub source: u64,
    pub version: u64,
    pub rows: Vec<(u64, Range<u32>)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Told {
    colours: Option<Colours>,
    yuv: Option<Yuv>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Print {
    laid: Laid,
    round: Option<Round>,
    within: Option<[i32; 4]>,
    told: Option<Box<Told>>,
    shown: Option<(u64, u64)>,
    count: usize,
    lies: Rect,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Areas(Vec<Rect>);

impl Content {
    const MOST_ROWS: usize = 8;

    #[must_use]
    pub fn followed_by(&self, version: u64, rows: Range<u32>) -> Self {
        let skipped = (self.rows.len() + 1).saturating_sub(Self::MOST_ROWS);

        Self {
            source: self.source,
            version,
            rows: self
                .rows
                .iter()
                .skip(skipped)
                .cloned()
                .chain([(self.version, rows)])
                .collect(),
        }
    }

    pub fn rows_since(&self, version: u64) -> Option<Range<u32>> {
        let first = self.rows.iter().position(|(known, _)| *known == version)?;

        self.rows[first..]
            .iter()
            .map(|(_, rows)| rows.clone())
            .reduce(|one, other| one.start.min(other.start)..one.end.max(other.end))
    }
}

impl Print {
    pub fn all_of(strokes: &[Stroke<'_>], whole: Rect) -> Vec<Self> {
        let mut within = None;
        let mut round = None;
        let mut prints = Vec::with_capacity(strokes.len());

        for stroke in strokes {
            let mut yuv = None;

            let (laid, colours) = match stroke {
                Stroke::Within(now) => {
                    within = *now;
                    continue;
                }

                Stroke::Round(now) => {
                    round = *now;
                    continue;
                }

                Stroke::Quad(quad) => (Laid::quad(quad), None),

                Stroke::Blurred(pane) => (Laid::told_of_a_pane(pane), None),

                Stroke::Picture {
                    area,
                    seen,
                    opacity,
                    stored,
                    colours,
                    ..
                } => (
                    Laid::picture(*area, *seen, *opacity, *stored, 0),
                    colours.copied(),
                ),

                Stroke::Yuv {
                    area,
                    seen,
                    opacity,
                    written,
                    colours,
                    ..
                } => {
                    yuv = Some(*written);

                    (
                        Laid::picture_in_yuv(*area, *seen, *opacity, 0, 0),
                        colours.copied(),
                    )
                }

                Stroke::Letter {
                    area,
                    seen,
                    colour,
                    behind,
                    ..
                } => (Laid::letter(*area, *seen, *colour, *behind), None),

                Stroke::Letters { .. } => (Laid::NOTHING, None),
            };
            let lies = shared(pixels_around(stroke.area()), whole);
            let lies = within.map_or(lies, |[x, y, width, height]| {
                shared(lies, Rect::new(x, y, width, height))
            });

            prints.push(Self {
                laid,
                round,
                within,
                told: (colours.is_some() || yuv.is_some()).then(|| Box::new(Told { colours, yuv })),
                shown: stroke.shown(),
                count: stroke.count(),
                lies,
            });
        }

        prints
    }

    pub const fn lies(&self) -> Rect {
        self.lies
    }

    pub const fn count(&self) -> usize {
        self.count
    }

    fn changed_into(&self, now: &Self, stroke: &Stroke<'_>) -> Vec<Rect> {
        let is_the_same_but_for_what_it_shows = || {
            let ours = Self {
                shown: now.shown,
                ..self.clone()
            };

            ours == *now
        };

        if self == now {
            return Vec::new();
        }

        if let (Some((source, version)), Some((other, _))) = (self.shown, now.shown)
            && source == other
            && is_the_same_but_for_what_it_shows()
            && let Some(part) = stroke.part_since(version)
        {
            return vec![shared(part, now.lies)];
        }

        vec![self.lies, now.lies]
    }
}

impl Areas {
    pub fn just(area: Rect) -> Self {
        Self(vec![area])
    }

    pub fn between(before: &[Print], now: &[Print], strokes: &[Stroke<'_>]) -> Self {
        let drawn: Vec<&Stroke<'_>> = strokes.iter().filter(|stroke| stroke.is_drawn()).collect();
        let mut areas = Self::default();

        if before.len() == now.len() {
            for ((before, now), stroke) in before.iter().zip(now).zip(drawn) {
                before
                    .changed_into(now, stroke)
                    .into_iter()
                    .for_each(|area| areas.add(area));
            }

            return areas;
        }

        let alike = |one: &(&Print, &Print)| one.0 == one.1;
        let above = before.iter().zip(now).take_while(alike).count();
        let most = before.len().min(now.len()) - above;

        let below = before
            .iter()
            .rev()
            .zip(now.iter().rev())
            .take(most)
            .take_while(alike)
            .count();

        for print in &before[above..before.len() - below] {
            areas.add(print.lies);
        }

        for print in &now[above..now.len() - below] {
            areas.add(print.lies);
        }

        areas
    }

    pub fn add(&mut self, area: Rect) {
        if area.is_empty() || self.0.iter().any(|known| known.contains(&area)) {
            return;
        }

        self.0.push(area);

        while let Some((one, other)) = self.next_to_join() {
            let gone = self.0.swap_remove(other);

            self.0[one] = joined(self.0[one], gone);
        }
    }

    pub fn add_all(&mut self, others: &Self) {
        for area in &others.0 {
            self.add(*area);
        }
    }

    pub fn all(&self) -> &[Rect] {
        &self.0
    }

    fn next_to_join(&self) -> Option<(usize, usize)> {
        let pairs =
            (0..self.0.len()).flat_map(|one| (one + 1..self.0.len()).map(move |to| (one, to)));
        let (wasted, one, other) = pairs
            .map(|(one, other)| {
                let (first, second) = (self.0[one], self.0[other]);

                let both = shared(first, second);
                let wasted = size(joined(first, second)) - size(first) - size(second) + size(both);

                (wasted, one, other)
            })
            .min()?;

        let is_worth_it = {
            let whole = size(joined(self.0[one], self.0[other]));

            wasted * 4 <= whole || self.0[one].meets(&self.0[other])
        };

        (is_worth_it || self.0.len() > MOST_AREAS).then_some((one, other))
    }
}

pub(crate) fn part_of(area: [f32; 4], seen: Seen, rows: &Range<u32>, height: u32) -> Option<Rect> {
    let [x, y, wide, tall] = area;

    if seen != Seen::WHOLE || height == 0 {
        return None;
    }

    let of_a_row = tall / height as f32;
    let top = y + of_a_row * rows.start.min(height) as f32;
    let bottom = y + of_a_row * rows.end.min(height) as f32;
    let filtered = of_a_row.max(1.0);

    Some(pixels_around([
        x,
        top - filtered,
        wide,
        bottom - top + 2.0 * filtered,
    ]))
}

pub fn pixels_around([x, y, width, height]: [f32; 4]) -> Rect {
    let (left, top) = (x.floor() as i32, y.floor() as i32);

    Rect::new(
        left,
        top,
        ((x + width).ceil() as i32).saturating_sub(left),
        ((y + height).ceil() as i32).saturating_sub(top),
    )
}

fn shared(one: Rect, other: Rect) -> Rect {
    one.shared_with(&other).unwrap_or_default()
}

pub fn joined(one: Rect, other: Rect) -> Rect {
    let left = one.origin.x.min(other.origin.x);
    let top = one.origin.y.min(other.origin.y);

    Rect::new(
        left,
        top,
        one.right().max(other.right()) - left,
        one.bottom().max(other.bottom()) - top,
    )
}

fn size(area: Rect) -> i64 {
    i64::from(area.size.width) * i64::from(area.size.height)
}

#[cfg(test)]
mod tests {
    use vde_core::{Rect, Seen};

    use super::{Areas, Content, Print, part_of};
    use crate::{Quad, Stroke};

    const WHOLE: Rect = Rect::new(0, 0, 1000, 1000);

    fn quad(x: f32, y: f32) -> Stroke<'static> {
        Stroke::Quad(Quad {
            area: [x, y, 10.0, 10.0],
            colour: [1.0; 4],
            ..Quad::default()
        })
    }

    fn between(before: &[Stroke<'_>], now: &[Stroke<'_>]) -> Vec<Rect> {
        let (first, second) = (Print::all_of(before, WHOLE), Print::all_of(now, WHOLE));

        Areas::between(&first, &second, now).all().to_vec()
    }

    #[test]
    fn only_what_moved_came_or_went_is_drawn_anew() {
        let all = [quad(0.0, 0.0), quad(100.0, 0.0), quad(500.0, 500.0)];
        let moved = [quad(0.0, 0.0), quad(200.0, 0.0), quad(500.0, 500.0)];

        assert_eq!(between(&all, &all), []);
        assert_eq!(
            between(&all, &moved),
            [Rect::new(100, 0, 10, 10), Rect::new(200, 0, 10, 10)]
        );
        assert_eq!(between(&all, &all[1..]), [Rect::new(0, 0, 10, 10)]);
        assert_eq!(between(&all[..2], &all), [Rect::new(500, 500, 10, 10)]);
    }

    #[test]
    fn what_is_kept_within_a_place_is_drawn_anew_nowhere_else() {
        let kept = |x| [Stroke::Within(Some([0, 0, 1000, 4])), quad(x, 0.0)];

        assert_eq!(
            between(&kept(0.0), &kept(300.0)),
            [Rect::new(0, 0, 10, 4), Rect::new(300, 0, 10, 4)]
        );
    }

    #[test]
    fn many_areas_become_few_and_none_is_lost() {
        let mut areas = Areas::default();
        let all: Vec<Rect> = (0..40)
            .map(|at| Rect::new(at * 23 % 900, at * 57 % 900, 5, 5))
            .collect();

        for area in &all {
            areas.add(*area);
        }

        assert!(areas.all().len() <= super::MOST_AREAS);
        assert!(
            all.iter()
                .all(|area| areas.all().iter().any(|known| known.contains(area)))
        );
    }

    #[test]
    fn rows_that_changed_since_a_version_are_put_together_or_not_known() {
        let content = Content {
            source: 1,
            version: 5,
            rows: Vec::new(),
        }
        .followed_by(6, 10..20)
        .followed_by(7, 40..50);

        assert_eq!(content.rows_since(5), Some(10..50));
        assert_eq!(content.rows_since(6), Some(40..50));
        assert_eq!(content.rows_since(4), None);

        let long = (8..40).fold(content, |content, version| {
            content.followed_by(version, 0..1)
        });

        assert_eq!(long.rows.len(), Content::MOST_ROWS);
    }

    #[test]
    fn rows_of_a_picture_are_a_part_of_where_it_lies_and_a_little_more() {
        let part = part_of([10.0, 100.0, 50.0, 200.0], Seen::WHOLE, &(10..20), 100);

        assert_eq!(part, Some(Rect::new(10, 118, 50, 24)));
        assert_eq!(
            part_of(
                [0.0; 4],
                Seen::WHOLE.cut([0.5, 1.0], [0.0, 1.0]),
                &(0..1),
                9
            ),
            None
        );
    }
}
