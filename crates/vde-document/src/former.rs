use std::{
    collections::HashMap,
    iter,
    ops::Range,
    sync::{Arc, OnceLock},
};

use crate::rope::{Node, Rope};

const LOOKED_THROUGH_AS_A_WHOLE: usize = 64 * 1024;
const COMPARED_ONE_BY_ONE: usize = 256;
const ASKS_TO_STOP_EVERY: usize = 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Differing {
    pub was: Range<usize>,
    pub is: Range<usize>,
}

#[derive(Debug)]
pub struct Former {
    text: Rope,
    places: OnceLock<HashMap<usize, usize>>,
}

#[derive(Clone, Copy, Debug)]
struct Shared {
    was: usize,
    is: usize,
    length: usize,
}

struct Lines {
    first: usize,
    marks: Vec<u64>,
}

type Stops<'a> = &'a dyn Fn() -> bool;

impl Shared {
    const fn was_end(&self) -> usize {
        self.was + self.length
    }

    const fn is_end(&self) -> usize {
        self.is + self.length
    }
}

impl Former {
    #[must_use]
    pub const fn of(text: Rope) -> Self {
        Self {
            text,
            places: OnceLock::new(),
        }
    }

    pub const fn text(&self) -> &Rope {
        &self.text
    }

    pub fn differs_from(&self, now: &Rope, stops: Stops<'_>) -> Option<Vec<Differing>> {
        if self.text.is_the_same_as(now) {
            return Some(Vec::new());
        }

        let change = self.text.change_into(now);

        if change.begins == change.ended && change.begins == change.ends {
            return Some(Vec::new());
        }

        let (was, is) = (change.begins..change.ended, change.begins..change.ends);

        let gaps = if was.len().min(is.len()) < LOOKED_THROUGH_AS_A_WHOLE {
            vec![(was, is)]
        } else {
            self.between_what_is_shared(now, (was, is), stops)?
        };
        let mut differing = Vec::new();

        for (was, is) in in_whole_lines(&self.text, now, gaps) {
            let (was, is) = (
                Lines::of(&self.text, was, stops)?,
                Lines::of(now, is, stops)?,
            );

            compare(
                (&was.marks, was.first),
                (&is.marks, is.first),
                stops,
                &mut differing,
            )?;
        }

        Some(differing)
    }

    fn between_what_is_shared(
        &self,
        now: &Rope,
        (was, is): (Range<usize>, Range<usize>),
        stops: Stops<'_>,
    ) -> Option<Vec<(Range<usize>, Range<usize>)>> {
        let places = self.places.get_or_init(|| {
            let mut places = HashMap::new();

            note_the_places(self.text.root(), 0, &mut places);
            places
        });
        let mut shared: Vec<Shared> = Vec::new();
        let mut waits = vec![(now.root(), 0)];
        let mut seen = 0_usize;

        while let Some((node, start)) = waits.pop() {
            let end = start + node.bytes();

            if end <= is.start || start >= is.end {
                continue;
            }

            seen += 1;

            if seen.is_multiple_of(ASKS_TO_STOP_EVERY) && stops() {
                return None;
            }

            let known = places
                .get(&Arc::as_ptr(node).addr())
                .copied()
                .filter(|place| {
                    let after = shared.last().map_or(was.start, Shared::was_end);

                    start >= is.start
                        && end <= is.end
                        && *place >= after
                        && place + node.bytes() <= was.end
                });

            if let Some(place) = known {
                match shared.last_mut() {
                    Some(last) if last.was_end() == place && last.is_end() == start => {
                        last.length += node.bytes();
                    }

                    _ => shared.push(Shared {
                        was: place,
                        is: start,
                        length: node.bytes(),
                    }),
                }

                continue;
            }

            let mut after = end;

            for child in node.children_if_any().iter().rev() {
                after -= child.bytes();
                waits.push((child, after));
            }
        }

        let ends = shared
            .iter()
            .map(|shared| (shared.was_end(), shared.is_end()));
        let starts = shared.iter().map(|shared| (shared.was, shared.is));

        let gaps = iter::once((was.start, is.start))
            .chain(ends)
            .zip(starts.chain(iter::once((was.end, is.end))))
            .map(|((was_from, is_from), (was_to, is_to))| (was_from..was_to, is_from..is_to))
            .filter(|(was, is)| !was.is_empty() || !is.is_empty())
            .collect();

        Some(gaps)
    }
}

impl Lines {
    fn of(text: &Rope, lines: Range<usize>, stops: Stops<'_>) -> Option<Self> {
        const START: u64 = 0xcbf2_9ce4_8422_2325;
        const TIMES: u64 = 0x0000_0100_0000_01b3;

        let first = lines.start;
        let count = lines.len();

        let end = if lines.end >= text.lines() {
            text.len()
        } else {
            text.line_start(lines.end)
        };
        let mut marks = Vec::with_capacity(count);
        let mut mark = START;

        for (nth, chunk) in text.chunks(text.line_start(first)..end).enumerate() {
            if nth.is_multiple_of(ASKS_TO_STOP_EVERY) && stops() {
                return None;
            }

            for byte in chunk.bytes() {
                mark = (mark ^ u64::from(byte)).wrapping_mul(TIMES);

                if byte == b'\n' {
                    marks.push(mark);
                    mark = START;
                }
            }
        }

        if marks.len() < count {
            marks.push(mark);
        }

        Some(Self { first, marks })
    }
}

fn note_the_places(node: &Arc<Node>, start: usize, places: &mut HashMap<usize, usize>) {
    places.insert(Arc::as_ptr(node).addr(), start);

    let mut at = start;

    for child in node.children_if_any() {
        note_the_places(child, at, places);
        at += child.bytes();
    }
}

fn in_whole_lines(
    former: &Rope,
    now: &Rope,
    gaps: Vec<(Range<usize>, Range<usize>)>,
) -> Vec<(Range<usize>, Range<usize>)> {
    let lines = |text: &Rope, gap: Range<usize>| {
        text.line_of(gap.start)..(text.line_of(gap.end) + 1).min(text.lines())
    };
    let mut whole: Vec<(Range<usize>, Range<usize>)> = Vec::with_capacity(gaps.len());

    for (was, is) in gaps {
        let (was, is) = (lines(former, was), lines(now, is));

        match whole.last_mut() {
            Some(last) if was.start < last.0.end || is.start < last.1.end => {
                last.0.end = was.end;
                last.1.end = is.end;
            }

            _ => whole.push((was, is)),
        }
    }

    whole
}

fn compare(
    (was, was_first): (&[u64], usize),
    (is, is_first): (&[u64], usize),
    stops: Stops<'_>,
    into: &mut Vec<Differing>,
) -> Option<()> {
    if stops() {
        return None;
    }

    let alike = was.iter().zip(is).take_while(|(was, is)| was == is).count();
    let (was, is) = (&was[alike..], &is[alike..]);
    let (was_first, is_first) = (was_first + alike, is_first + alike);

    let alike = was
        .iter()
        .rev()
        .zip(is.iter().rev())
        .take_while(|(was, is)| was == is)
        .count();
    let (was, is) = (&was[..was.len() - alike], &is[..is.len() - alike]);

    if was.is_empty() && is.is_empty() {
        return Some(());
    }

    let is_small = was.len() <= COMPARED_ONE_BY_ONE && is.len() <= COMPARED_ONE_BY_ONE;
    let kept = if was.is_empty() || is.is_empty() {
        Vec::new()
    } else if is_small {
        longest_kept(was, is)
    } else {
        kept_once(was, is)
    };
    let mut from = (0, 0);

    for (at, now_at) in kept.into_iter().chain([(was.len(), is.len())]) {
        let (gap, now_gap) = (&was[from.0..at], &is[from.1..now_at]);
        let (first, now_first) = (was_first + from.0, is_first + from.1);

        from = (at + 1, now_at + 1);

        let is_settled = is_small || gap.len() == was.len() && now_gap.len() == is.len();

        if gap.is_empty() && now_gap.is_empty() {
            continue;
        }

        if is_settled || gap.is_empty() || now_gap.is_empty() {
            into.push(Differing {
                was: first..first + gap.len(),
                is: now_first..now_first + now_gap.len(),
            });
        } else {
            compare((gap, first), (now_gap, now_first), stops, into)?;
        }
    }

    Some(())
}

fn longest_kept(was: &[u64], is: &[u64]) -> Vec<(usize, usize)> {
    let wide = is.len() + 1;
    let mut longest = vec![0_u16; (was.len() + 1) * wide];

    for at in (0..was.len()).rev() {
        for now_at in (0..is.len()).rev() {
            longest[at * wide + now_at] = if was[at] == is[now_at] {
                longest[(at + 1) * wide + now_at + 1] + 1
            } else {
                longest[(at + 1) * wide + now_at].max(longest[at * wide + now_at + 1])
            };
        }
    }

    let (mut at, mut now_at) = (0, 0);
    let mut kept = Vec::new();

    while at < was.len() && now_at < is.len() {
        if was[at] == is[now_at] {
            kept.push((at, now_at));
            at += 1;
            now_at += 1;
        } else if longest[(at + 1) * wide + now_at] >= longest[at * wide + now_at + 1] {
            at += 1;
        } else {
            now_at += 1;
        }
    }

    kept
}

fn kept_once(was: &[u64], is: &[u64]) -> Vec<(usize, usize)> {
    #[derive(Default)]
    struct Seen {
        was: usize,
        is: usize,
        was_times: usize,
        is_times: usize,
    }

    let mut seen: HashMap<u64, Seen> = HashMap::with_capacity(was.len().max(is.len()));

    for (at, mark) in was.iter().enumerate() {
        let seen = seen.entry(*mark).or_default();

        seen.was = at;
        seen.was_times += 1;
    }

    for (at, mark) in is.iter().enumerate() {
        let seen = seen.entry(*mark).or_default();

        seen.is = at;
        seen.is_times += 1;
    }

    let once: Vec<(usize, usize)> = was
        .iter()
        .enumerate()
        .filter_map(|(at, mark)| {
            let seen = &seen[mark];

            (seen.was_times == 1 && seen.is_times == 1).then_some((at, seen.is))
        })
        .collect();

    rising(&once)
}

fn rising(pairs: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut ends: Vec<usize> = Vec::new();
    let mut before: Vec<Option<usize>> = Vec::with_capacity(pairs.len());

    for (nth, (_, now_at)) in pairs.iter().enumerate() {
        let length = ends.partition_point(|end| pairs[*end].1 < *now_at);

        before.push(length.checked_sub(1).map(|last| ends[last]));

        if length == ends.len() {
            ends.push(nth);
        } else {
            ends[length] = nth;
        }
    }

    let mut rising: Vec<(usize, usize)> =
        iter::successors(ends.last().copied(), |nth| before[*nth])
            .map(|nth| pairs[nth])
            .collect();

    rising.reverse();
    rising
}

#[cfg(test)]
mod tests {
    use super::{Differing, Former};
    use crate::Rope;

    fn differing(was: &str, is: &str) -> Vec<Differing> {
        Former::of(Rope::from(was))
            .differs_from(&Rope::from(is), &|| false)
            .unwrap()
    }

    fn numbered(lines: usize) -> String {
        (0..lines)
            .map(|line| format!("line {line} of a longer text\n"))
            .collect()
    }

    fn put_together_again(was: &str, is: &str, differing: &[Differing]) -> String {
        let (was, is) = (
            was.split_inclusive('\n').collect::<Vec<_>>(),
            is.split_inclusive('\n').collect::<Vec<_>>(),
        );
        let cut = |lines: &[&str], from: usize, to: usize| {
            lines[from.min(lines.len())..to.min(lines.len())].concat()
        };
        let mut built = String::new();
        let mut from = 0;

        for one in differing {
            built += &cut(&was, from, one.was.start);
            built += &cut(&is, one.is.start, one.is.end);
            from = one.was.end;
        }

        built + &cut(&was, from, was.len())
    }

    #[test]
    fn a_line_that_was_changed_added_or_removed_is_told_by_its_number() {
        let was = "one\ntwo\nthree\nfour\n";

        assert_eq!(differing(was, was), []);
        assert_eq!(
            differing(was, "one\n2\nthree\nfour\n"),
            [Differing {
                was: 1..2,
                is: 1..2
            }]
        );
        assert_eq!(
            differing(was, "one\ntwo\nand a half\nthree\nfour\n"),
            [Differing {
                was: 2..2,
                is: 2..3
            }]
        );
        assert_eq!(
            differing(was, "one\nfour\n"),
            [Differing {
                was: 1..3,
                is: 1..1
            }]
        );
        assert_eq!(
            differing("", "one\n"),
            [Differing {
                was: 0..0,
                is: 0..1
            }]
        );
    }

    #[test]
    fn a_line_like_the_one_above_it_is_told_where_it_was_added() {
        assert_eq!(
            differing("{\n}\n\n{\n}\n", "{\n}\n\n{\n}\n\n{\n}\n").len(),
            1
        );
    }

    #[test]
    fn changes_far_apart_in_a_long_text_are_told_one_by_one() {
        let was = numbered(20_000);
        let former = Former::of(Rope::from(&*was));
        let mut now = former.text().clone();

        for line in [3, 9_000, 19_990] {
            now = now.replaced(now.line_start(line)..now.line_end(line), "changed");
        }

        assert_eq!(
            former.differs_from(&now, &|| false).unwrap(),
            [3, 9_000, 19_990].map(|line| Differing {
                was: line..line + 1,
                is: line..line + 1,
            })
        );
    }

    #[test]
    fn two_long_texts_read_apart_from_each_other_are_compared_as_well() {
        let was = numbered(5_000);
        let is = was
            .replace("line 7 of", "line seven of")
            .replace("line 4000 of a longer text\n", "")
            .replace("line 4500 of", "added\nline 4500 of");

        let differing = differing(&was, &is);

        assert_eq!(differing.len(), 3, "{differing:?}");
        assert_eq!(put_together_again(&was, &is, &differing), is);
    }

    #[test]
    fn whatever_was_done_to_a_text_the_differing_lines_lead_from_one_to_the_other() {
        let mut state = 7_u64;

        let mut next = move |below: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % below as u64) as usize
        };

        for _ in 0..200 {
            let lines = next(3_000) + 1;
            let was: String = (0..lines).map(|_| format!("{}\n", next(40))).collect();
            let former = Former::of(Rope::from(&*was));
            let mut now = former.text().clone();

            for _ in 0..next(6) {
                let from = next(now.len() + 1);
                let to = (from + next(30)).min(now.len());
                let with = ["", "x", "\n", "5\n6\n", "a longer piece\nof text"][next(5)];

                now = now.replaced(from..to, with);
            }

            let is = now.slice(0..now.len());
            let differing = former.differs_from(&now, &|| false).unwrap();

            assert_eq!(put_together_again(&was, &is, &differing), is);
        }
    }

    #[test]
    fn a_comparison_that_is_no_longer_wanted_ends_without_an_answer() {
        let former = Former::of(Rope::from("one\n"));

        assert_eq!(former.differs_from(&Rope::from("two\n"), &|| true), None);
    }
}
