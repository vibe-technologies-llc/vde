use std::{
    cmp::Ordering,
    iter,
    ops::Range,
    sync::{Arc, OnceLock},
};

use vde_core::stands_in_columns;

use crate::span::{Span, TabStop, advanced};

const LONGEST_LEAF: usize = 1024;
const SHORTEST_LEAF: usize = 384;
const FILLED_LEAF: usize = 768;
const MOST_CHILDREN: usize = 16;
const FEWEST_CHILDREN: usize = 6;
const MOST_COMPARED: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug)]
struct Summary {
    bytes: usize,
    breaks: usize,
    span: Span,
    stands_in_columns: bool,
}

#[derive(Debug)]
enum Content {
    Leaf(Box<str>),
    Branch {
        children: Vec<Arc<Node>>,
        height: u8,
    },
}

#[derive(Debug)]
pub(crate) struct Node {
    summary: Summary,
    letters: OnceLock<usize>,
    content: Content,
}

#[derive(Clone, Debug)]
pub struct Rope {
    root: Arc<Node>,
    stop: TabStop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    pub begins: usize,
    pub ended: usize,
    pub ends: usize,
}

impl Change {
    pub const fn moved(&self, at: usize) -> usize {
        at - self.ended + self.ends
    }
}

impl Summary {
    fn of(text: &str) -> Self {
        Self {
            bytes: text.len(),
            breaks: breaks_in(text),
            span: Span::of(text),
            stands_in_columns: stands_in_columns(text),
        }
    }

    fn then(self, next: Self) -> Self {
        Self {
            bytes: self.bytes + next.bytes,
            breaks: self.breaks + next.breaks,
            span: self.span.then(next.span),
            stands_in_columns: self.stands_in_columns && next.stands_in_columns,
        }
    }
}

impl Node {
    pub(crate) const fn bytes(&self) -> usize {
        self.summary.bytes
    }

    pub(crate) fn children_if_any(&self) -> &[Arc<Self>] {
        match &self.content {
            Content::Leaf(_) => &[],
            Content::Branch { children, .. } => children,
        }
    }

    fn leaf(text: &str) -> Arc<Self> {
        Arc::new(Self {
            summary: Summary::of(text),
            letters: OnceLock::new(),
            content: Content::Leaf(Box::from(text)),
        })
    }

    fn branch(mut children: Vec<Arc<Self>>) -> Arc<Self> {
        match children.len() {
            0 => Self::leaf(""),
            1 => children.swap_remove(0),
            _ => Arc::new(Self {
                summary: children
                    .iter()
                    .map(|child| child.summary)
                    .reduce(Summary::then)
                    .unwrap_or_else(|| Summary::of("")),
                letters: OnceLock::new(),
                content: Content::Branch {
                    height: children[0].height() + 1,
                    children,
                },
            }),
        }
    }

    fn height(&self) -> u8 {
        match self.content {
            Content::Leaf(_) => 0,
            Content::Branch { height, .. } => height,
        }
    }

    fn children(&self) -> &[Arc<Self>] {
        match &self.content {
            Content::Leaf(_) => &[],
            Content::Branch { children, .. } => children,
        }
    }

    fn text(&self) -> &str {
        match &self.content {
            Content::Leaf(text) => text,
            Content::Branch { .. } => "",
        }
    }

    fn is_full_enough(&self) -> bool {
        match &self.content {
            Content::Leaf(text) => text.len() >= SHORTEST_LEAF,
            Content::Branch { children, .. } => children.len() >= FEWEST_CHILDREN,
        }
    }

    fn letters(&self) -> usize {
        *self.letters.get_or_init(|| match &self.content {
            Content::Leaf(text) => text.chars().count(),
            Content::Branch { children, .. } => children.iter().map(|child| child.letters()).sum(),
        })
    }

    fn span_of(&self, range: Range<usize>) -> Span {
        if range.start == 0 && range.end >= self.summary.bytes {
            return self.summary.span;
        }

        if self.height() == 0 {
            return Span::of(&self.text()[range]);
        }

        let mut span = Span::default();
        let mut start = 0;

        for child in self.children() {
            let end = start + child.summary.bytes;

            if end > range.start && start < range.end {
                let within =
                    range.start.saturating_sub(start)..(range.end - start).min(child.summary.bytes);

                span = span.then(child.span_of(within));
            }

            start = end;
        }

        span
    }

    fn stands_in_columns(&self, range: Range<usize>) -> bool {
        if range.is_empty() || self.summary.stands_in_columns {
            return true;
        }

        if range.start == 0 && range.end >= self.summary.bytes {
            return false;
        }

        if self.height() == 0 {
            return stands_in_columns(&self.text()[range]);
        }

        let mut start = 0;

        self.children().iter().all(|child| {
            let from = range.start.saturating_sub(start).min(child.summary.bytes);
            let to = range.end.saturating_sub(start).min(child.summary.bytes);

            start += child.summary.bytes;
            child.stands_in_columns(from..to)
        })
    }

    fn reached(
        &self,
        offset: usize,
        from: usize,
        column: &mut usize,
        wanted: usize,
        stop: TabStop,
    ) -> Option<usize> {
        if offset + self.summary.bytes <= from {
            return None;
        }

        if offset >= from && self.summary.breaks == 0 {
            let after = self.summary.span.column_after(*column, stop);

            if after <= wanted {
                *column = after;
                return None;
            }
        }

        if self.height() > 0 {
            let mut start = offset;

            for child in self.children() {
                if let Some(found) = child.reached(start, from, column, wanted, stop) {
                    return Some(found);
                }

                start += child.summary.bytes;
            }

            return None;
        }

        let skipped = from.saturating_sub(offset);

        for (at, letter) in self.text()[skipped..].char_indices() {
            let after = advanced(*column, letter, stop);

            if letter == '\n' || after > wanted {
                return Some(offset + skipped + at);
            }

            *column = after;
        }

        None
    }
}

impl Default for Rope {
    fn default() -> Self {
        Self {
            root: Node::leaf(""),
            stop: TabStop::default(),
        }
    }
}

impl From<&str> for Rope {
    fn from(text: &str) -> Self {
        let mut level = Vec::with_capacity(text.len() / FILLED_LEAF + 1);
        let mut rest = text;

        while rest.len() > LONGEST_LEAF {
            let (leaf, after) = rest.split_at(rest.floor_char_boundary(FILLED_LEAF));

            level.push(Node::leaf(leaf));
            rest = after;
        }

        level.push(Node::leaf(rest));

        while level.len() > MOST_CHILDREN {
            let groups = level.len().div_ceil(MOST_CHILDREN);
            let size = level.len().div_ceil(groups);

            level = level
                .chunks(size)
                .map(|children| Node::branch(children.to_vec()))
                .collect();
        }

        Self {
            root: Node::branch(level),
            stop: TabStop::default(),
        }
    }
}

impl Rope {
    pub(crate) const fn root(&self) -> &Arc<Node> {
        &self.root
    }

    pub fn len(&self) -> usize {
        self.root.summary.bytes
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn lines(&self) -> usize {
        self.root.summary.breaks + 1
    }

    pub fn widest(&self) -> usize {
        self.root.summary.span.widest(self.stop)
    }

    pub const fn tab_stop(&self) -> TabStop {
        self.stop
    }

    #[must_use]
    pub fn with_tab_stop(mut self, stop: TabStop) -> Self {
        self.stop = stop;
        self
    }

    pub fn is_the_same_as(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.root, &other.root)
    }

    pub fn alike_from_the_start(&self, other: &Self) -> usize {
        let shared = shared_at_the_start(&self.root, &other.root);
        let mut at = shared;
        let mut compared = 0;

        while compared < MOST_COMPARED && at < self.len().min(other.len()) {
            let (one, one_starts) = self.chunk_at(at);
            let (two, two_starts) = other.chunk_at(at);

            let one = &one.as_bytes()[at - one_starts..];
            let two = &two.as_bytes()[at - two_starts..];

            let length = one.len().min(two.len());

            if length == 0 {
                break;
            }

            if !std::ptr::eq(one.as_ptr(), two.as_ptr()) {
                compared += length;

                if one[..length] != two[..length] {
                    return at
                        + one
                            .iter()
                            .zip(two)
                            .take_while(|(one, two)| one == two)
                            .count();
                }
            }

            at += length;
        }

        at
    }

    fn alike_from_the_end(&self, other: &Self) -> usize {
        let shortest = self.len().min(other.len());
        let mut alike = shared_at_the_end(&self.root, &other.root).min(shortest);
        let mut compared = 0;

        while compared < MOST_COMPARED && alike < shortest {
            let (one_ends, two_ends) = (self.len() - alike, other.len() - alike);
            let (one, one_starts) = self.chunk_at(one_ends - 1);
            let (two, two_starts) = other.chunk_at(two_ends - 1);

            let one = &one.as_bytes()[..one_ends - one_starts];
            let two = &two.as_bytes()[..two_ends - two_starts];

            let length = one.len().min(two.len());
            let (one, two) = (&one[one.len() - length..], &two[two.len() - length..]);

            if !std::ptr::eq(one.as_ptr(), two.as_ptr()) {
                compared += length;

                if one != two {
                    return alike
                        + one
                            .iter()
                            .rev()
                            .zip(two.iter().rev())
                            .take_while(|(one, two)| one == two)
                            .count();
                }
            }

            alike += length;
        }

        alike
    }

    pub fn change_into(&self, now: &Self) -> Change {
        let shortest = self.len().min(now.len());
        let begins = self.alike_from_the_start(now).min(shortest);

        let after = self.alike_from_the_end(now).min(shortest - begins);

        Change {
            begins,
            ended: self.len() - after,
            ends: now.len() - after,
        }
    }

    pub fn stands_in_columns(&self, range: Range<usize>) -> bool {
        self.root.stands_in_columns(range)
    }

    #[must_use]
    pub fn replaced(&self, range: Range<usize>, text: &str) -> Self {
        let (start, _) = split(&self.root, range.start);
        let (_, end) = split(&self.root, range.end);

        let middle = Self::from(text).root;

        Self {
            root: joined(joined(start, middle), end),
            stop: self.stop,
        }
    }

    pub fn chunk_at(&self, at: usize) -> (&str, usize) {
        let mut node = &self.root;
        let mut start = 0;

        while node.height() > 0 {
            let children = node.children();
            let mut next = &children[children.len() - 1];

            for child in &children[..children.len() - 1] {
                if at < start + child.summary.bytes {
                    next = child;
                    break;
                }

                start += child.summary.bytes;
            }

            node = next;
        }

        (node.text(), start)
    }

    pub fn chunks(&self, range: Range<usize>) -> impl Iterator<Item = &str> {
        let end = range.end.min(self.len());
        let mut at = range.start;

        iter::from_fn(move || {
            if at >= end {
                return None;
            }

            let (chunk, start) = self.chunk_at(at);

            let piece = &chunk[at - start..(end - start).min(chunk.len())];

            at += piece.len();
            Some(piece)
        })
    }

    pub fn slice(&self, range: Range<usize>) -> String {
        let mut slice = String::with_capacity(range.len().min(self.len()));

        slice.extend(self.chunks(range));
        slice
    }

    pub fn byte(&self, at: usize) -> Option<u8> {
        let (chunk, start) = self.chunk_at(at);

        chunk.as_bytes().get(at - start).copied()
    }

    pub fn floor_to_a_letter(&self, at: usize) -> usize {
        let at = at.min(self.len());
        let (chunk, start) = self.chunk_at(at);

        start + chunk.floor_char_boundary(at - start)
    }

    pub fn identity(&self) -> usize {
        Arc::as_ptr(&self.root).addr()
    }

    pub fn count_of_letters(&self, until: usize) -> usize {
        let at = until.min(self.len());
        let mut node = &self.root;
        let mut start = 0;
        let mut letters = 0;

        while node.height() > 0 {
            let children = node.children();
            let mut next = &children[children.len() - 1];

            for child in &children[..children.len() - 1] {
                if at < start + child.summary.bytes {
                    next = child;
                    break;
                }

                start += child.summary.bytes;
                letters += child.letters();
            }

            node = next;
        }

        letters
            + node.text()[..node.text().floor_char_boundary(at - start)]
                .chars()
                .count()
    }

    pub fn byte_of_letter(&self, letter: usize) -> usize {
        let mut node = &self.root;
        let mut start = 0;
        let mut left = letter;

        while node.height() > 0 {
            let children = node.children();
            let mut next = &children[children.len() - 1];

            for child in &children[..children.len() - 1] {
                if left < child.letters() {
                    next = child;
                    break;
                }

                start += child.summary.bytes;
                left -= child.letters();
            }

            node = next;
        }

        node.text()
            .char_indices()
            .nth(left)
            .map_or(self.len(), |(at, _)| start + at)
    }

    pub fn line_start(&self, line: usize) -> usize {
        let mut wanted = line;

        if wanted == 0 {
            return 0;
        }

        if wanted > self.root.summary.breaks {
            return self.len();
        }

        let mut node = &self.root;
        let mut start = 0;

        while node.height() > 0 {
            for child in node.children() {
                if wanted <= child.summary.breaks {
                    node = child;
                    break;
                }

                wanted -= child.summary.breaks;
                start += child.summary.bytes;
            }
        }

        node.text()
            .match_indices('\n')
            .nth(wanted - 1)
            .map_or(self.len(), |(at, _)| start + at + 1)
    }

    pub fn line_end(&self, line: usize) -> usize {
        if line >= self.root.summary.breaks {
            return self.len();
        }

        let end = self.line_start(line + 1) - 1;
        let is_after_a_return = end > self.line_start(line) && self.byte(end - 1) == Some(b'\r');

        end - usize::from(is_after_a_return)
    }

    pub fn line_of(&self, at: usize) -> usize {
        let at = at.min(self.len());
        let mut node = &self.root;
        let mut start = 0;
        let mut line = 0;

        while node.height() > 0 {
            let children = node.children();
            let mut next = &children[children.len() - 1];

            for child in &children[..children.len() - 1] {
                if at < start + child.summary.bytes {
                    next = child;
                    break;
                }

                start += child.summary.bytes;
                line += child.summary.breaks;
            }

            node = next;
        }

        line + breaks_in(&node.text()[..node.text().floor_char_boundary(at - start)])
    }

    pub fn column_of(&self, at: usize) -> usize {
        let start = self.line_start(self.line_of(at));

        self.root.span_of(start..at).column_after(0, self.stop)
    }

    pub fn byte_at_column(&self, line: usize, column: usize) -> usize {
        let start = self.line_start(line);
        let found = self.root.reached(0, start, &mut 0, column, self.stop);

        found.unwrap_or(self.len()).min(self.line_end(line))
    }
}

fn shared_at_the_start(one: &Arc<Node>, two: &Arc<Node>) -> usize {
    if Arc::ptr_eq(one, two) {
        return one.summary.bytes;
    }

    if one.height() != two.height() || one.height() == 0 {
        return 0;
    }

    let mut shared = 0;

    for (one, two) in one.children().iter().zip(two.children()) {
        if !Arc::ptr_eq(one, two) {
            return shared + shared_at_the_start(one, two);
        }

        shared += one.summary.bytes;
    }

    shared
}

fn shared_at_the_end(one: &Arc<Node>, two: &Arc<Node>) -> usize {
    if Arc::ptr_eq(one, two) {
        return one.summary.bytes;
    }

    if one.height() != two.height() || one.height() == 0 {
        return 0;
    }

    let mut shared = 0;

    for (one, two) in one.children().iter().rev().zip(two.children().iter().rev()) {
        if !Arc::ptr_eq(one, two) {
            return shared + shared_at_the_end(one, two);
        }

        shared += one.summary.bytes;
    }

    shared
}

fn breaks_in(text: &str) -> usize {
    text.bytes().filter(|byte| *byte == b'\n').count()
}

fn merged(mut children: Vec<Arc<Node>>, more: &[Arc<Node>]) -> Arc<Node> {
    children.extend_from_slice(more);

    if children.len() <= MOST_CHILDREN {
        return Node::branch(children);
    }

    let rest = children.split_off(MOST_CHILDREN.min(children.len() - FEWEST_CHILDREN));

    Node::branch(vec![Node::branch(children), Node::branch(rest)])
}

fn joined_leaves(first: &str, second: &str) -> Arc<Node> {
    let text = [first, second].concat();

    if text.len() <= LONGEST_LEAF {
        return Node::leaf(&text);
    }

    let (start, end) = text.split_at(text.floor_char_boundary(text.len() / 2));

    Node::branch(vec![Node::leaf(start), Node::leaf(end)])
}

fn joined(left: Arc<Node>, right: Arc<Node>) -> Arc<Node> {
    if left.summary.bytes == 0 {
        return right;
    }

    if right.summary.bytes == 0 {
        return left;
    }

    match left.height().cmp(&right.height()) {
        Ordering::Less => {
            let children = right.children();

            if left.height() + 1 == right.height() && left.is_full_enough() {
                return merged(vec![left], children);
            }

            let first = joined(left, Arc::clone(&children[0]));

            if first.height() + 1 == right.height() {
                merged(vec![first], &children[1..])
            } else {
                merged(first.children().to_vec(), &children[1..])
            }
        }

        Ordering::Greater => {
            let children = left.children();
            let before = &children[..children.len() - 1];

            if right.height() + 1 == left.height() && right.is_full_enough() {
                return merged(children.to_vec(), &[right]);
            }

            let last = joined(Arc::clone(&children[children.len() - 1]), right);

            if last.height() + 1 == left.height() {
                merged(before.to_vec(), &[last])
            } else {
                merged(before.to_vec(), last.children())
            }
        }

        Ordering::Equal if left.is_full_enough() && right.is_full_enough() => {
            Node::branch(vec![left, right])
        }

        Ordering::Equal if left.height() == 0 => joined_leaves(left.text(), right.text()),
        Ordering::Equal => merged(left.children().to_vec(), right.children()),
    }
}

fn split(node: &Arc<Node>, at: usize) -> (Arc<Node>, Arc<Node>) {
    if at == 0 {
        return (Node::leaf(""), Arc::clone(node));
    }

    if at >= node.summary.bytes {
        return (Arc::clone(node), Node::leaf(""));
    }

    if node.height() == 0 {
        let (start, end) = node.text().split_at(at);

        return (Node::leaf(start), Node::leaf(end));
    }

    let children = node.children();
    let mut start = 0;
    let mut place = 0;

    while start + children[place].summary.bytes < at {
        start += children[place].summary.bytes;
        place += 1;
    }

    let (left, right) = split(&children[place], at - start);

    let before = Node::branch(children[..place].to_vec());
    let after = Node::branch(children[place + 1..].to_vec());

    (joined(before, left), joined(right, after))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use vde_core::stands_in_columns;

    use super::{LONGEST_LEAF, MOST_CHILDREN, Node, Rope};
    use crate::span::{TabStop, advanced};

    fn whole(rope: &Rope) -> String {
        rope.slice(0..rope.len())
    }

    #[test]
    fn letters_are_counted_and_found_the_same_before_and_after_a_change() {
        let mut held = "zażółć 漢字 abc\n".repeat(900);

        let mut rope = Rope::from(&*held);

        for at in [0, 7, held.len() / 2, held.len()] {
            let at = held.floor_char_boundary(at);

            rope = rope.replaced(at..at, "é\n");
            held.insert_str(at, "é\n");

            for place in (0..=held.len()).step_by(977) {
                let place = held.floor_char_boundary(place);
                let letters = held[..place].chars().count();

                assert_eq!(rope.count_of_letters(place), letters, "{place}");
                assert_eq!(rope.byte_of_letter(letters), place, "{letters}");
            }

            assert_eq!(rope.count_of_letters(rope.len()), held.chars().count());
            assert_eq!(rope.byte_of_letter(usize::MAX), held.len());
        }
    }

    fn sound(node: &Arc<Node>) {
        assert!(node.text().len() <= LONGEST_LEAF);
        assert!(node.children().len() <= MOST_CHILDREN);

        for child in node.children() {
            assert_eq!(child.height() + 1, node.height());

            sound(child);
        }
    }

    fn drawn(seed: &mut u64, below: usize) -> usize {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        (*seed % below.max(1) as u64) as usize
    }

    #[test]
    fn what_two_ropes_end_alike_with_and_where_letters_stand_in_columns_is_told() {
        const PIECES: [&str; 5] = ["a", "\n", "\u{627}", "word ", ""];

        let mut seed = 0xa11ce_u64;
        let mut text = "start of it\n".repeat(900);

        let mut rope = Rope::from(&*text);

        for round in 0..300 {
            let (before, held) = (rope.clone(), text.clone());
            let start = text.floor_char_boundary(drawn(&mut seed, text.len() + 1));
            let end = text.floor_char_boundary((start + drawn(&mut seed, 40)).min(text.len()));
            let put = PIECES[drawn(&mut seed, PIECES.len())];

            text.replace_range(start..end, put);
            rope = rope.replaced(start..end, put);

            let alike = held
                .bytes()
                .rev()
                .zip(text.bytes().rev())
                .take_while(|(one, two)| one == two)
                .count();

            assert_eq!(before.alike_from_the_end(&rope), alike, "{round}");

            let from = text.floor_char_boundary(drawn(&mut seed, text.len()));
            let to = text.floor_char_boundary(from + drawn(&mut seed, 3000));

            assert_eq!(
                rope.stands_in_columns(from..to),
                stands_in_columns(&text[from..to]),
                "{round}"
            );
        }
    }

    #[test]
    fn a_rope_holds_what_a_text_holds_however_it_is_changed() {
        const PIECES: [&str; 8] = ["a", "\n", "\t", "漢字", "é", "\r\n", "  word ", ""];

        let mut seed = 0x5eed_u64;
        let mut text = "start\n".repeat(400);

        let mut rope = Rope::from(&*text);

        for round in 0..2000 {
            let start = text.floor_char_boundary(drawn(&mut seed, text.len() + 1));
            let span = if round % 97 == 0 { 3000 } else { 12 };

            let end = text.floor_char_boundary((start + drawn(&mut seed, span)).min(text.len()));
            let times = if round % 89 == 0 { 700 } else { 1 };
            let put = PIECES[drawn(&mut seed, PIECES.len())].repeat(times);

            text.replace_range(start..end, &put);
            rope = rope.replaced(start..end, &put);

            if round % 50 == 0 {
                assert_eq!(whole(&rope), text, "{round}");
                assert_eq!(rope.lines(), text.split('\n').count(), "{round}");

                sound(&rope.root);
            }
        }

        assert_eq!(whole(&rope), text);
        assert_eq!(rope.len(), text.len());

        let lines: Vec<&str> = text.split('\n').collect();

        for stop in TabStop::ALL {
            let widest = lines
                .iter()
                .map(|line| {
                    line.chars()
                        .fold(0, |column, letter| advanced(column, letter, stop))
                })
                .max();

            assert_eq!(Some(rope.clone().with_tab_stop(stop).widest()), widest);
        }

        let mut start = 0;

        for (number, line) in lines.iter().enumerate() {
            let shown = line.strip_suffix('\r').unwrap_or(line);

            assert_eq!(rope.line_start(number), start);
            assert_eq!(rope.line_of(start), number);
            assert_eq!(rope.line_of(start + line.len()), number);

            if number + 1 < lines.len() {
                assert_eq!(rope.line_end(number), start + shown.len());
            }

            start += line.len() + 1;
        }
    }

    #[test]
    fn a_column_is_found_in_a_line_of_a_million_letters() {
        let line = format!("{}\tend\nnext", "ab漢".repeat(250_000));
        let rope = Rope::from(&*line).with_tab_stop(TabStop::Eight);

        for place in [0, 1, 2, 3, 999_999, 1_000_000] {
            let at = rope.byte_at_column(0, place);
            let column = rope.column_of(at);

            assert!(column == place || column + 1 == place, "{place} {column}");
        }

        let end = rope.line_end(0);

        assert_eq!(rope.column_of(end), 1_000_000 + 8 + 3);
        assert_eq!(rope.byte_at_column(0, usize::MAX), end);
        assert_eq!(rope.byte_at_column(0, 1_000_003), end - 4);
        assert_eq!(rope.byte_at_column(1, 2), end + 3);
        assert_eq!(rope.widest(), 1_000_011);
    }

    #[test]
    fn how_far_two_texts_are_alike_is_told_whatever_was_shared_between_them() {
        let mut seed = 0xa11ce_u64;
        let mut rope = Rope::from(&*"some line of text\n".repeat(20_000));

        for round in 0..300 {
            let start = rope.floor_to_a_letter(drawn(&mut seed, rope.len() + 1));
            let end = rope.floor_to_a_letter(start + drawn(&mut seed, 3000));
            let put = "new ".repeat(drawn(&mut seed, 400));

            let changed = rope.replaced(start..end, &put);
            let wanted = whole(&rope)
                .bytes()
                .zip(whole(&changed).bytes())
                .take_while(|(one, two)| one == two)
                .count();

            assert_eq!(rope.alike_from_the_start(&changed), wanted, "{round}");
            assert_eq!(changed.alike_from_the_start(&rope), wanted, "{round}");

            rope = changed;
        }

        let built_anew = Rope::from(&*whole(&rope));

        assert_eq!(rope.alike_from_the_start(&built_anew), rope.len());
        assert_eq!(rope.alike_from_the_start(&rope.clone()), rope.len());
    }

    #[test]
    fn what_was_not_changed_is_shared_with_what_came_before() {
        let rope = Rope::from(&*"line\n".repeat(100_000));
        let changed = rope.replaced(10..10, "x");

        let shared = changed
            .root
            .children()
            .iter()
            .filter(|child| {
                rope.root
                    .children()
                    .iter()
                    .any(|before| Arc::ptr_eq(before, child))
            })
            .count();

        assert!(shared + 2 >= changed.root.children().len(), "{shared}");
        assert!(rope.is_the_same_as(&rope.clone()));
        assert!(!rope.is_the_same_as(&changed));
        assert_eq!(rope.len(), 500_000);
    }
}
