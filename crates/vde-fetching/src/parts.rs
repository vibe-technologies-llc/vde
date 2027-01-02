use std::ops::Range;

const LEAST_SHARE: u64 = 512 * 1024;
const LEAST_STOLEN: u64 = 64 * 1024;
const LEAST_KEPT: u64 = 16 * 1024;
const KEPT_SECONDS: f64 = 0.1;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Spans(Vec<Range<u64>>);

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Taken {
    pub(crate) hand: u32,
    pub(crate) start: u64,
    pub(crate) at: u64,
    pub(crate) end: u64,
    pub(crate) speed: f64,
    pub(crate) stalled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Claim {
    pub(crate) start: u64,
    pub(crate) end: u64,
    pub(crate) instead_of: Option<u32>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Thief {
    pub(crate) hand: u32,
    pub(crate) speed: Option<f64>,
    pub(crate) seconds_to_begin: f64,
    pub(crate) hands_to_come: u64,
}

#[derive(Clone, Debug)]
pub(crate) struct Parts {
    size: Option<u64>,
    done: Spans,
    taken: Vec<Taken>,
}

impl Spans {
    pub(crate) fn from_pairs(pairs: &[(u64, u64)]) -> Self {
        let mut spans = Self::default();

        for (start, end) in pairs {
            spans.add(*start..*end);
        }

        spans
    }

    pub(crate) fn pairs(&self) -> Vec<(u64, u64)> {
        self.0.iter().map(|span| (span.start, span.end)).collect()
    }

    pub(crate) fn add(&mut self, new: Range<u64>) {
        if new.is_empty() {
            return;
        }

        let first = self.0.partition_point(|span| span.end < new.start);
        let last = self.0.partition_point(|span| span.start <= new.end);

        let joined = self.0[first..last].iter().fold(new, |joined, span| {
            joined.start.min(span.start)..joined.end.max(span.end)
        });

        self.0.splice(first..last, [joined]);
    }

    pub(crate) fn remove(&mut self, cut: Range<u64>) {
        if cut.is_empty() {
            return;
        }

        let mut next = Vec::with_capacity(self.0.len() + 1);

        for span in self.0.drain(..) {
            if span.end <= cut.start || span.start >= cut.end {
                next.push(span);
            } else {
                if span.start < cut.start {
                    next.push(span.start..cut.start);
                }

                if span.end > cut.end {
                    next.push(cut.end..span.end);
                }
            }
        }

        self.0 = next;
    }

    pub(crate) fn total(&self) -> u64 {
        self.0.iter().map(|span| span.end - span.start).sum()
    }

    pub(crate) fn unbroken_length(&self) -> u64 {
        self.0
            .first()
            .filter(|span| span.start == 0)
            .map_or(0, |span| span.end)
    }

    pub(crate) fn ranges(&self) -> &[Range<u64>] {
        &self.0
    }

    fn gaps(&self, size: u64) -> Vec<Range<u64>> {
        let mut gaps = Vec::new();
        let mut at = 0;

        for span in &self.0 {
            if span.start > at {
                gaps.push(at..span.start.min(size));
            }

            at = at.max(span.end);
        }

        if at < size {
            gaps.push(at..size);
        }

        gaps
    }
}

impl Parts {
    pub(crate) const fn new(size: Option<u64>, done: Spans) -> Self {
        Self {
            size,
            done,
            taken: Vec::new(),
        }
    }

    pub(crate) const fn size(&self) -> Option<u64> {
        self.size
    }

    pub(crate) fn taken(&self) -> &[Taken] {
        &self.taken
    }

    pub(crate) fn finished(&self) -> Spans {
        let mut finished = self.done.clone();

        for taken in &self.taken {
            finished.add(taken.start..taken.at);
        }

        finished
    }

    pub(crate) fn is_whole(&self) -> bool {
        self.size
            .is_some_and(|size| size == 0 || self.done.unbroken_length() == size)
    }

    pub(crate) fn first_gap(&self) -> Option<Range<u64>> {
        self.done.gaps(self.size?).into_iter().next()
    }

    pub(crate) fn remove(&mut self, cut: Range<u64>) {
        self.done.remove(cut);
    }

    pub(crate) fn next_gap(&self) -> Option<Range<u64>> {
        let mut covered = self.done.clone();

        for taken in &self.taken {
            covered.add(taken.start..taken.end);
        }

        covered
            .gaps(self.size?)
            .into_iter()
            .max_by_key(|gap| gap.end - gap.start)
    }

    pub(crate) fn ends_at(&mut self, size: u64) {
        self.size = Some(size);
    }

    pub(crate) fn take(&mut self, hand: u32, range: Range<u64>) {
        self.taken.push(Taken {
            hand,
            start: range.start,
            at: range.start,
            end: range.end,
            speed: 0.0,
            stalled: false,
        });
    }

    pub(crate) fn claim(&mut self, thief: Thief) -> Option<Claim> {
        let claim = self.free_part(thief).or_else(|| self.stolen_part(thief))?;

        self.take(thief.hand, claim.start..claim.end);

        Some(claim)
    }

    pub(crate) fn end_of(&self, hand: u32) -> Option<u64> {
        self.taken
            .iter()
            .find(|taken| taken.hand == hand)
            .map(|taken| taken.end)
    }

    pub(crate) fn advance(&mut self, hand: u32, to: u64) -> Option<u64> {
        let taken = self.taken.iter_mut().find(|taken| taken.hand == hand)?;

        taken.at = to.min(taken.end).max(taken.at);
        taken.stalled = false;

        Some(taken.end)
    }

    pub(crate) fn measured(&mut self, hand: u32, speed: f64, stalled: bool) {
        if let Some(taken) = self.taken.iter_mut().find(|taken| taken.hand == hand) {
            taken.speed = speed;
            taken.stalled = stalled;
        }
    }

    pub(crate) fn release(&mut self, hand: u32) {
        let done = &mut self.done;

        self.taken.retain(|taken| {
            if taken.hand == hand {
                done.add(taken.start..taken.at);
            }

            taken.hand != hand
        });
    }

    fn free_part(&self, thief: Thief) -> Option<Claim> {
        let mut covered = self.done.clone();

        for taken in &self.taken {
            covered.add(taken.start..taken.end);
        }

        let largest = covered
            .gaps(self.size?)
            .into_iter()
            .max_by_key(|gap| gap.end - gap.start)?;
        let length = largest.end - largest.start;
        let share = length.div_ceil(thief.hands_to_come.max(1));

        let end = if share < LEAST_SHARE {
            largest.end
        } else {
            largest.start + share
        };

        Some(Claim {
            start: largest.start,
            end,
            instead_of: None,
        })
    }

    fn stolen_part(&mut self, thief: Thief) -> Option<Claim> {
        if let Some(stalled) = self
            .taken
            .iter()
            .filter(|taken| taken.stalled && taken.at < taken.end)
            .max_by_key(|taken| taken.end - taken.at)
            .cloned()
        {
            self.release(stalled.hand);

            return Some(Claim {
                start: stalled.at,
                end: stalled.end,
                instead_of: Some(stalled.hand),
            });
        }

        let time_left = |taken: &Taken| (taken.end - taken.at) as f64 / taken.speed.max(1.0);
        let victim = self
            .taken
            .iter_mut()
            .max_by(|one, other| time_left(one).total_cmp(&time_left(other)))?;
        let left = victim.end - victim.at;
        let own = thief.speed.unwrap_or(victim.speed).max(1.0);
        let kept = if victim.speed > 0.0 {
            ((victim.speed * (thief.seconds_to_begin + KEPT_SECONDS)) as u64).max(LEAST_KEPT)
        } else {
            LEAST_SHARE
        };

        let splittable = left.saturating_sub(kept);
        let stolen = (splittable as f64 * own / (own + victim.speed.max(1.0))) as u64;
        let is_worth_it =
            stolen >= LEAST_STOLEN && time_left(victim) > thief.seconds_to_begin.mul_add(2.0, 0.05);

        is_worth_it.then(|| {
            let end = victim.end;

            victim.end -= stolen;

            Claim {
                start: victim.end,
                end,
                instead_of: None,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1024 * 1024;

    fn thief(hand: u32, hands_to_come: u64) -> Thief {
        Thief {
            hand,
            speed: None,
            seconds_to_begin: 0.0,
            hands_to_come,
        }
    }

    #[test]
    fn spans_join_where_they_touch() {
        let mut spans = Spans::default();

        for range in [10..20, 30..40, 20..25, 0..5, 24..31, 50..50] {
            spans.add(range);
        }

        assert_eq!(spans.ranges(), [0..5, 10..40]);
        assert_eq!(spans.total(), 35);
        assert_eq!(spans.unbroken_length(), 5);
        assert_eq!(spans.gaps(45), [5..10, 40..45]);
        assert_eq!(Spans::from_pairs(&spans.pairs()), spans);

        spans.remove(15..25);

        assert_eq!(spans.ranges(), [0..5, 10..15, 25..40]);

        spans.remove(0..12);

        assert_eq!(spans.ranges(), [12..15, 25..40]);

        spans.remove(30..50);

        assert_eq!(spans.ranges(), [12..15, 25..30]);
    }

    #[test]
    fn hands_that_begin_together_share_the_file_evenly() {
        let mut parts = Parts::new(Some(40 * MIB), Spans::default());

        let claims: Vec<u64> = (0..4)
            .filter_map(|hand| parts.claim(thief(hand, 4 - u64::from(hand))))
            .map(|claim| claim.end - claim.start)
            .collect();

        assert_eq!(claims, [10 * MIB; 4]);
    }

    #[test]
    fn a_free_hand_takes_from_the_one_that_needs_longest() {
        let mut parts = Parts::new(Some(40 * MIB), Spans::default());

        parts.claim(thief(0, 2));
        parts.claim(thief(1, 1));
        parts.measured(0, 1e6, false);
        parts.measured(1, 9e6, false);

        let fast = Thief {
            speed: Some(9e6),
            ..thief(2, 1)
        };
        let claim = parts.claim(fast).expect("a part");

        assert_eq!(claim.end, 20 * MIB);
        assert!(claim.end - claim.start > 17 * MIB);
        assert_eq!(parts.end_of(0), Some(claim.start));
        assert_eq!(parts.end_of(1), Some(40 * MIB));
    }

    #[test]
    fn a_hand_that_stands_still_loses_all_it_had_left() {
        let mut parts = Parts::new(Some(100), Spans::default());

        parts.claim(thief(0, 1));
        parts.advance(0, 30);
        parts.measured(0, 0.0, true);

        assert_eq!(
            parts.claim(thief(1, 1)),
            Some(Claim {
                start: 30,
                end: 100,
                instead_of: Some(0)
            })
        );
        assert_eq!(parts.advance(0, 60), None);
        assert_eq!(parts.finished().ranges(), std::slice::from_ref(&(0..30)));
    }

    #[test]
    fn nothing_small_is_split() {
        let mut parts = Parts::new(Some(MIB / 2), Spans::default());

        parts.claim(thief(0, 1));
        parts.measured(0, 4e6, false);

        assert_eq!(parts.claim(thief(1, 1)), None);
    }

    #[test]
    fn whatever_the_order_every_byte_is_loaded() {
        let size = 64 * MIB + 7;
        let mut parts = Parts::new(Some(size), Spans::default());
        let mut next = 0_u32;
        let mut chance = 12345_u64;
        let mut working: Vec<u32> = Vec::new();

        while !parts.is_whole() {
            while working.len() < 5 {
                next += 1;

                if parts.claim(thief(next, 5 - working.len() as u64)).is_none() {
                    break;
                }

                working.push(next);
            }

            chance = chance
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);

            let hand = working[(chance >> 33) as usize % working.len()];
            let taken = parts
                .taken()
                .iter()
                .find(|taken| taken.hand == hand)
                .cloned()
                .expect("the part of a hand");

            parts.measured(hand, (chance >> 40) as f64, false);
            parts.advance(hand, taken.at + 300_000);

            if taken.at + 300_000 >= taken.end || (chance >> 50).is_multiple_of(9) {
                parts.release(hand);
                working.retain(|working| *working != hand);
            }
        }

        assert_eq!(parts.finished().ranges(), std::slice::from_ref(&(0..size)));
    }
}
