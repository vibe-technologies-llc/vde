use std::{iter, ops::Range, rc::Rc};

use vde_core::{Rect, Seen};

use crate::{
    painter::Stroke,
    pipelines::{Colours, Laid, Round, Yuv},
    text::{Text, TextAt, Worn},
};

const MOST_AREAS: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spoiled {
    pub rows: Range<u32>,
    pub columns: Range<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Content {
    pub source: u64,
    pub version: u64,
    pub spoiled: Vec<(u64, Spoiled)>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Print {
    told: Told,
    round: Option<Round>,
    within: Option<[i32; 4]>,
    shown: Option<(u64, u64)>,
    lies: Rect,
}

#[derive(Clone, Debug)]
enum Told {
    Piece(Laid),
    Picture(Box<(Laid, Option<Colours>, Option<Yuv>)>),
    Text {
        text: Rc<Text>,
        at: [i32; 2],
        worn: Worn,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Areas(Vec<Rect>);

impl Spoiled {
    pub const ALL: Self = Self {
        rows: 0..u32::MAX,
        columns: 0..u32::MAX,
    };

    #[must_use]
    pub fn joined(&self, other: &Self) -> Self {
        let both = |one: &Range<u32>, other: &Range<u32>| {
            one.start.min(other.start)..one.end.max(other.end)
        };

        Self {
            rows: both(&self.rows, &other.rows),
            columns: both(&self.columns, &other.columns),
        }
    }

    #[must_use]
    pub fn grown_by(&self, by: u32) -> Self {
        let grown =
            |range: &Range<u32>| range.start.saturating_sub(by)..range.end.saturating_add(by);

        Self {
            rows: grown(&self.rows),
            columns: grown(&self.columns),
        }
    }
}

impl Content {
    const MOST_KNOWN: usize = 8;

    #[must_use]
    pub fn followed_by(&self, version: u64, spoiled: Spoiled) -> Self {
        let skipped = (self.spoiled.len() + 1).saturating_sub(Self::MOST_KNOWN);

        Self {
            source: self.source,
            version,
            spoiled: self
                .spoiled
                .iter()
                .skip(skipped)
                .cloned()
                .chain([(self.version, spoiled)])
                .collect(),
        }
    }

    pub fn spoiled_since(&self, version: u64) -> Option<Spoiled> {
        let first = self
            .spoiled
            .iter()
            .position(|(known, _)| *known == version)?;

        self.spoiled[first..]
            .iter()
            .map(|(_, spoiled)| spoiled.clone())
            .reduce(|one, other| one.joined(&other))
    }
}

impl Told {
    fn text(&self) -> Option<TextAt<'_>> {
        match self {
            Self::Text { text, at, worn } => Some(TextAt {
                text,
                at: *at,
                worn: *worn,
            }),
            Self::Piece(_) | Self::Picture(_) => None,
        }
    }
}

impl PartialEq for Told {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Piece(one), Self::Piece(other)) => one == other,
            (Self::Picture(one), Self::Picture(other)) => one == other,

            _ => {
                let text = self.text();

                text.is_some() && text == other.text()
            }
        }
    }
}

impl Print {
    pub fn all_of(strokes: &[Stroke<'_>], whole: Rect) -> Vec<Self> {
        let mut within = None;
        let mut round = None;
        let mut prints = Vec::with_capacity(strokes.len());

        for stroke in strokes {
            let told = match stroke {
                Stroke::Within(now) => {
                    within = *now;
                    continue;
                }

                Stroke::Round(now) => {
                    round = *now;
                    continue;
                }

                Stroke::Quad(quad) => Told::Piece(Laid::quad(quad)),

                Stroke::Blurred(pane) => Told::Piece(Laid::told_of_a_pane(pane)),

                Stroke::Picture {
                    area,
                    seen,
                    opacity,
                    stored,
                    colours,
                    ..
                } => {
                    let laid = Laid::picture(*area, *seen, *opacity, *stored, 0);

                    colours.map_or(Told::Piece(laid), |colours| {
                        Told::Picture(Box::new((laid, Some(*colours), None)))
                    })
                }

                Stroke::Yuv {
                    area,
                    seen,
                    opacity,
                    written,
                    colours,
                    ..
                } => Told::Picture(Box::new((
                    Laid::picture_in_yuv(*area, *seen, *opacity, 0, 0),
                    colours.copied(),
                    Some(*written),
                ))),

                Stroke::Letter {
                    area,
                    seen,
                    colour,
                    behind,
                    ..
                } => Told::Piece(Laid::letter(*area, *seen, *colour, *behind)),

                Stroke::Text { text, at, worn, .. } => Told::Text {
                    text: Rc::clone(text),
                    at: *at,
                    worn: *worn,
                },
            };
            let reaches = told
                .text()
                .map_or_else(|| pixels_around(stroke.area()), |text| text.reaches());
            let lies = shared(reaches, whole);
            let lies = within.map_or(lies, |[x, y, width, height]| {
                shared(lies, Rect::new(x, y, width, height))
            });

            prints.push(Self {
                told,
                round,
                within,
                shown: stroke.shown(),
                lies,
            });
        }

        prints
    }

    pub const fn lies(&self) -> Rect {
        self.lies
    }

    pub fn count(&self) -> usize {
        self.told.text().map_or(1, |text| text.text.count())
    }

    fn letters_changed_into(&self, now: &Self) -> Option<Vec<Rect>> {
        let (before, after) = (self.told.text()?, now.told.text()?);
        let is_seen_alike =
            (self.round, self.within, self.shown) == (now.round, now.within, now.shown);

        is_seen_alike.then(|| {
            let changed = before.changed_into(after).into_iter();
            let lies = joined_if_any(self.lies, now.lies);

            changed.map(|area| shared(area, lies)).collect()
        })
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

        self.letters_changed_into(now)
            .unwrap_or_else(|| vec![self.lies, now.lies])
    }
}

impl Areas {
    pub fn just(area: Rect) -> Self {
        Self(vec![area])
    }

    pub fn between(before: &[Print], now: &[Print], strokes: &[Stroke<'_>]) -> Self {
        let is_seen = |print: &&Print| !print.lies.is_empty();
        let before: Vec<&Print> = before.iter().filter(is_seen).collect();
        let (now, drawn): (Vec<&Print>, Vec<&Stroke<'_>>) = now
            .iter()
            .zip(strokes.iter().filter(|stroke| stroke.is_drawn()))
            .filter(|(print, _)| is_seen(print))
            .unzip();
        let mut areas = Self::default();

        if before.len() == now.len() {
            for ((before, now), stroke) in before.iter().zip(&now).zip(drawn) {
                before
                    .changed_into(now, stroke)
                    .into_iter()
                    .for_each(|area| areas.add(area));
            }

            return areas;
        }

        let alike = |one: &(&&Print, &&Print)| one.0 == one.1;
        let above = before.iter().zip(&now).take_while(alike).count();
        let most = before.len().min(now.len()) - above;

        let below = before
            .iter()
            .rev()
            .zip(now.iter().rev())
            .take(most)
            .take_while(alike)
            .count();

        let mut gone = &before[above..before.len() - below];
        let mut come = &now[above..now.len() - below];

        if let ([first_gone, gone_after @ ..], [first_come, come_after @ ..]) = (gone, come)
            && let Some(changed) = first_gone.letters_changed_into(first_come)
        {
            changed.into_iter().for_each(|area| areas.add(area));
            (gone, come) = (gone_after, come_after);
        }

        for print in iter::chain(gone, come) {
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

    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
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

pub(crate) fn part_of(
    area: [f32; 4],
    seen: Seen,
    Spoiled { rows, columns }: &Spoiled,
    (width, height): (u32, u32),
) -> Option<Rect> {
    let [x, y, wide, tall] = area;

    if seen != Seen::WHOLE || width == 0 || height == 0 {
        return None;
    }

    let along = |from: f32, length: f32, spoiled: &Range<u32>, whole: u32| {
        let of_one = length / whole as f32;
        let filtered = of_one.max(1.0);

        (
            from + of_one * spoiled.start.min(whole) as f32 - filtered,
            from + of_one * spoiled.end.min(whole) as f32 + filtered,
        )
    };
    let (left, right) = along(x, wide, columns, width);
    let (top, bottom) = along(y, tall, rows, height);

    let (left, right) = (left.max(x), right.min(x + wide));

    Some(pixels_around([left, top, right - left, bottom - top]))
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

fn joined_if_any(one: Rect, other: Rect) -> Rect {
    match (one.is_empty(), other.is_empty()) {
        (true, _) => other,
        (_, true) => one,
        _ => joined(one, other),
    }
}

fn size(area: Rect) -> i64 {
    i64::from(area.size.width) * i64::from(area.size.height)
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use vde_core::{Rect, Seen};

    use super::{Areas, Content, Print, Spoiled, part_of};
    use crate::{Quad, Stroke};

    const WHOLE: Rect = Rect::new(0, 0, 1000, 1000);

    const fn spoiled(rows: Range<u32>, columns: Range<u32>) -> Spoiled {
        Spoiled { rows, columns }
    }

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
    fn what_changed_since_a_version_is_put_together_or_not_known() {
        let content = Content {
            source: 1,
            version: 5,
            spoiled: Vec::new(),
        }
        .followed_by(6, spoiled(10..20, 5..9))
        .followed_by(7, spoiled(40..50, 2..6));

        assert_eq!(content.spoiled_since(5), Some(spoiled(10..50, 2..9)));
        assert_eq!(content.spoiled_since(6), Some(spoiled(40..50, 2..6)));
        assert_eq!(content.spoiled_since(4), None);

        let long = (8..40).fold(content, |content, version| {
            content.followed_by(version, spoiled(0..1, 0..1))
        });

        assert_eq!(long.spoiled.len(), Content::MOST_KNOWN);
    }

    #[test]
    fn what_changed_of_a_picture_is_a_part_of_where_it_lies_and_a_little_more() {
        let part = |spoiled| part_of([10.0, 100.0, 50.0, 200.0], Seen::WHOLE, &spoiled, (50, 100));

        assert_eq!(
            part(spoiled(10..20, 0..u32::MAX)),
            Some(Rect::new(10, 118, 50, 24))
        );
        assert_eq!(
            part(spoiled(10..20, 20..30)),
            Some(Rect::new(29, 118, 12, 24))
        );
        assert_eq!(
            part_of(
                [0.0; 4],
                Seen::WHOLE.cut([0.5, 1.0], [0.0, 1.0]),
                &spoiled(0..1, 0..1),
                (9, 9)
            ),
            None
        );
    }

    #[test]
    fn what_lies_past_the_edges_changes_nothing_however_it_moves_comes_or_goes() {
        let (one, two, three) = (quad(0.0, 0.0), quad(100.0, 0.0), quad(500.0, 500.0));
        let past = |x| quad(x, 2000.0);

        for (before, now) in [
            (vec![past(0.0), one, two, three], vec![one, two, three]),
            (
                vec![one, past(0.0), two, three],
                vec![one, two, past(9.0), three],
            ),
            (
                vec![past(1.0), one, past(2.0), two, past(3.0), three],
                vec![one, two, three, past(4.0)],
            ),
        ] {
            assert_eq!(between(&before, &now), []);
        }
    }
}
