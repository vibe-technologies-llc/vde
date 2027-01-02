use std::{collections::HashMap, mem, ops::Range};

use vde_document::{Change, Rope};

use crate::{
    cursor::Reach,
    language::Language,
    scan::{Frame, Halfway, INDENT_OF_THE_LINE, Span, State, scan_a_part},
};

const STRIDE: usize = 2 * 1024;
const LONGEST_STRIDE: usize = STRIDE + STRIDE / 2;
const LOOKED_AHEAD: usize = 1024;
const LOOKED_BEHIND: usize = 64;

#[cfg(test)]
thread_local! {
    pub(crate) static READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[derive(Clone, Debug)]
struct Stop {
    at: usize,
    halfway: Halfway,
    stride: usize,
}

#[derive(Debug)]
pub(crate) struct LongLine {
    start: usize,
    end: usize,
    begins: State,
    indent: usize,
    stops: Vec<Stop>,
    ended: Option<State>,
    before: Vec<Stop>,
    ended_before: Option<State>,
}

#[derive(Debug, Default)]
pub(crate) struct LongLines(HashMap<usize, LongLine>);

impl Stop {
    fn new(at: usize, halfway: Halfway) -> Self {
        Self {
            at,
            halfway,
            stride: STRIDE,
        }
    }

    fn is_where(&self, other: &Self) -> bool {
        self.at == other.at && self.halfway == other.halfway
    }
}

impl LongLine {
    pub fn new((start, end): (usize, usize), begins: &State) -> Self {
        Self {
            start,
            end,
            begins: begins.clone(),
            indent: 0,
            stops: vec![Stop::new(start, Halfway::from(begins))],
            ended: None,
            before: Vec::new(),
            ended_before: None,
        }
    }

    fn changed(mut self, change: &Change) -> Option<Self> {
        if self.end < change.begins {
            return Some(self);
        }

        let moved = |stops: Vec<Stop>, from: usize| -> Vec<Stop> {
            stops
                .into_iter()
                .filter(|stop| stop.at > from)
                .map(|stop| Stop {
                    at: change.moved(stop.at),
                    ..stop
                })
                .collect()
        };

        if self.start > change.ended {
            self.start = change.moved(self.start);
            self.end = change.moved(self.end);
            self.stops = moved(self.stops, change.ended);
            self.before = moved(self.before, change.ended);
            return Some(self);
        }

        if self.start > change.begins || self.end < change.ended {
            return None;
        }

        let kept = self
            .stops
            .partition_point(|stop| stop.at + LONGEST_STRIDE + LOOKED_AHEAD < change.begins)
            .max(1);
        let later = self.stops.split_off(kept);

        self.end = change.moved(self.end);

        if self.ended.is_some() {
            self.before = moved(later, change.ended + LOOKED_BEHIND);
            self.ended_before = self.ended.take();
        } else {
            self.before = moved(mem::take(&mut self.before), change.ended + LOOKED_BEHIND);
        }

        Some(self)
    }

    fn is_scanned_to(&self, at: usize) -> bool {
        self.ended.is_some() || self.stops.last().is_some_and(|stop| stop.at >= at)
    }

    fn part(&self, text: &Rope, (at, stride): (usize, usize)) -> (String, usize, Reach) {
        const LONGEST_MARK: usize = 64;

        let from = text.floor_to_a_letter(at.saturating_sub(LOOKED_BEHIND).max(self.start));
        let end = text.floor_to_a_letter(self.end.min(at + stride + LOOKED_AHEAD));
        let is_cut = end < self.end;

        let mut part = text.slice(from..end);

        if is_cut {
            let marks = part
                .bytes()
                .rev()
                .take(LONGEST_MARK)
                .take_while(u8::is_ascii_punctuation)
                .count();

            if marks < LONGEST_MARK {
                part.truncate(part.len() - marks);
            }
        }

        let reach = Reach {
            from: at - from,
            until: at - from + stride,
            is_cut,
        };

        (part, from, reach)
    }

    fn stride_from(&self, at: usize) -> usize {
        let least = at + STRIDE / 2;
        let next = self
            .before
            .iter()
            .find(|stop| stop.at > least)
            .filter(|stop| stop.at <= at + LONGEST_STRIDE);

        next.map_or(STRIDE, |stop| stop.at - at)
    }

    fn scan_from(
        &mut self,
        (language, text): (Language, &Rope),
        nth: usize,
        spans: Option<&mut Vec<Span>>,
    ) -> usize {
        let is_the_last = nth + 1 == self.stops.len() && self.ended.is_none();

        if is_the_last {
            self.stops[nth].stride = self.stride_from(self.stops[nth].at);
        }

        let Stop {
            at,
            mut halfway,
            stride,
        } = self.stops[nth].clone();

        let (part, from, reach) = self.part(text, (at, stride));

        let mut found = spans.is_some().then(Vec::new);

        let reached = from + scan_a_part(language, &mut halfway, (&part, reach), found.as_mut());

        #[cfg(test)]
        READ.set(READ.get() + reached - at);

        let indent = halfway.carried.column.take();

        if nth == 0 {
            self.indent = indent.unwrap_or_default();
        }

        if let (Some(spans), Some(found)) = (spans, found) {
            spans.extend(found.into_iter().map(|span| Span {
                start: span.start + from - self.start,
                end: span.end + from - self.start,
                kind: span.kind,
            }));
        }

        if is_the_last {
            self.goes_on_from(Stop::new(reached, halfway));
        }

        reached
    }

    fn goes_on_from(&mut self, next: Stop) {
        if next.at >= self.end {
            self.ended = Some(next.halfway.state);
            self.before.clear();
            return;
        }

        let later = self.before.partition_point(|stop| stop.at < next.at);

        self.before.drain(..later);

        if self
            .before
            .first()
            .is_some_and(|known| known.is_where(&next))
        {
            self.stops.append(&mut self.before);
            self.ended = self.ended_before.take();
        } else {
            self.stops.push(next);
        }
    }

    pub fn goes_as_far_as(&mut self, by: (Language, &Rope), at: usize, left: &mut usize) -> bool {
        while !self.is_scanned_to(at) {
            if *left == 0 {
                return false;
            }

            *left = left.saturating_sub(STRIDE);
            self.scan_from(by, self.stops.len() - 1, None);
        }

        true
    }

    pub fn ends(&mut self, by: (Language, &Rope), left: &mut usize) -> Option<State> {
        self.goes_as_far_as(by, usize::MAX, left);

        let mut ended = self.ended.clone()?;

        for frame in &mut ended.frames {
            if let Frame::Block { indent } = frame
                && *indent == INDENT_OF_THE_LINE
            {
                *indent = self.indent;
            }
        }

        Some(ended)
    }

    pub fn spans_within(
        &mut self,
        by: (Language, &Rope),
        seen: Range<usize>,
        left: &mut usize,
    ) -> Vec<Span> {
        let from = self.start + seen.start;
        let to = self.end.min(self.start.saturating_add(seen.end));
        let mut spans = Vec::new();

        if !self.goes_as_far_as(by, from, left) {
            return spans;
        }

        let mut nth = self.stops.partition_point(|stop| stop.at <= from).max(1) - 1;

        loop {
            let reached = self.scan_from(by, nth, Some(&mut spans));

            nth += 1;

            if reached >= to || nth >= self.stops.len() {
                return spans;
            }
        }
    }
}

impl LongLines {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn follow(&mut self, change: &Change) {
        self.0 = mem::take(&mut self.0)
            .into_values()
            .filter_map(|line| line.changed(change))
            .map(|line| (line.start, line))
            .collect();
    }

    pub fn line(&mut self, (start, end): (usize, usize), begins: &State) -> &mut LongLine {
        const MOST_KEPT: usize = 1024;

        let is_known = self
            .0
            .get(&start)
            .is_some_and(|known| known.end == end && known.begins == *begins);

        if !is_known {
            if self.0.len() >= MOST_KEPT {
                self.0.clear();
            }

            self.0.insert(start, LongLine::new((start, end), begins));
        }

        self.0
            .get_mut(&start)
            .expect("the line was put there if it was not")
    }
}
