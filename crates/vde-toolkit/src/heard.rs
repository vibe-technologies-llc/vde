use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    sync::Arc,
};

use vde_aloud::{
    Acts, Amount, Bounds, Node, Pages, Relation, RelationKind, Role, SeenLetter, SeenRow, State,
    TableSheet, Urgency, Written,
};
use vde_document::{Rope, Row, Rows};
use vde_widgets::{
    Answer, Measure, Number, Part, Reach, Rect, TabId, TextField, letters_in_a_field, named,
};
use vde_words::{common, numbers};

use crate::{
    element::TableCells,
    grid::GridAloud,
    page::{Deed, Field, Fields, Target, Widened, Widening},
    picking::Chosen,
    words,
};

#[derive(Debug)]
pub(crate) struct TableSnapshot {
    pub rows: usize,
    pub columns: usize,
    pub chosen: Chosen,
    pub cells: Option<Arc<dyn TableCells>>,
}

impl TableSheet for TableSnapshot {
    fn rows(&self) -> usize {
        self.rows
    }

    fn columns(&self) -> usize {
        self.columns
    }

    fn cell_name(&self, row: usize, column: usize) -> Option<String> {
        self.cells
            .as_ref()
            .and_then(|cells| cells.cell_text(row, column))
    }

    fn cell_description(&self, row: usize, column: usize) -> Option<String> {
        self.cells
            .as_ref()
            .and_then(|cells| cells.cell_description(row, column))
    }

    fn is_row_selected(&self, row: usize) -> bool {
        self.chosen.holds(row)
    }

    fn selected_rows(&self) -> Vec<usize> {
        self.chosen.runs_within(0..self.rows).flatten().collect()
    }

    fn selected_row_count(&self) -> usize {
        self.chosen.count()
    }

    fn row_is_expandable(&self, row: usize) -> bool {
        self.cells
            .as_ref()
            .is_some_and(|cells| cells.row_is_expandable(row))
    }

    fn row_is_expanded(&self, row: usize) -> bool {
        self.cells
            .as_ref()
            .is_some_and(|cells| cells.row_is_expanded(row))
    }

    fn row_level(&self, row: usize) -> Option<u8> {
        self.cells.as_ref().and_then(|cells| cells.row_level(row))
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Label {
    pub role: Option<Role>,
    pub name: String,
    pub about: String,
    pub turned: Option<bool>,
    pub is_partly: bool,
    pub is_unfolded: Option<bool>,
    pub is_chosen: bool,
    pub is_invalid: bool,
    pub is_untold: bool,
    pub address: Option<String>,
    pub choices: Vec<String>,
    pub written: Option<Written>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Does {
    Deed(u64),
    Choice(u64, usize),
    Item(u64, usize),
    Part(Part),
    Tab(TabId),
    Line(usize, usize),
    Row(usize),
    Answer(Answer),
    Voiced(usize),
    Booked(Reach),
}

#[derive(Clone, Debug)]
pub(crate) enum Piece {
    Open(Node),
    Close,
    Leaf(Node),
    Danger(Node),
    Target(usize),
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Hearing {
    pub pieces: Vec<Piece>,
    pub labels: HashMap<u64, Label>,
    pub below: Option<Box<Self>>,
    flushed: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sort {
    Leaf,
    Target,
    Group,
}

#[derive(Debug)]
pub(crate) struct Built {
    node: Node,
    from: u64,
    sort: Sort,
    does: Option<Does>,
    is_a_part_of_a_row: bool,
    is_danger: bool,
    children: Vec<Self>,
}

#[derive(Clone, Copy)]
pub(crate) struct Surroundings<'a> {
    pub focused: Option<u64>,
    pub fields: &'a Fields,
    pub measure: &'a Measure,
}

#[derive(Debug, Default)]
pub(crate) struct Heard {
    pub window: Node,
    pub does: HashMap<u64, Does>,
}

#[derive(Debug)]
struct Lines {
    text: String,
    starts: Vec<usize>,
    first: u64,
}

#[derive(Debug)]
struct Paged {
    text: Rope,
    wraps_at: Option<usize>,
}

impl Pages for Lines {
    fn len(&self) -> usize {
        self.text.len()
    }

    fn chunk_at(&self, _at: usize) -> (&str, usize) {
        (&self.text, 0)
    }

    fn first_line(&self) -> Option<u64> {
        Some(self.first)
    }

    fn start_of_line(&self, line: u64) -> Option<usize> {
        let place = usize::try_from(line.checked_sub(self.first)?).ok()?;

        self.starts.get(place).copied()
    }
}

impl Pages for Paged {
    fn len(&self) -> usize {
        self.text.len()
    }

    fn chunk_at(&self, at: usize) -> (&str, usize) {
        self.text.chunk_at(at.min(self.text.len()))
    }

    fn identity(&self) -> Option<usize> {
        Some(self.text.identity())
    }

    fn letters_before(&self, at: usize) -> usize {
        self.text.count_of_letters(at)
    }

    fn byte_of_letter(&self, letter: usize) -> usize {
        self.text.byte_of_letter(letter)
    }

    fn row_around(&self, at: usize) -> Option<Range<usize>> {
        let row = Rows::new(&self.text, self.wraps_at).of(at);

        Some(told_of_a_row(&self.text, row, at))
    }
}

impl Label {
    pub fn named(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }

    pub fn of(role: Role, name: impl Into<String>) -> Self {
        Self {
            role: Some(role),
            ..Self::named(name)
        }
    }

    #[must_use]
    pub fn about(self, about: impl Into<String>) -> Self {
        Self {
            about: about.into(),
            ..self
        }
    }

    #[must_use]
    pub fn chosen(self, is_chosen: bool) -> Self {
        Self { is_chosen, ..self }
    }

    #[must_use]
    pub fn at_address(self, address: Option<String>) -> Self {
        Self { address, ..self }
    }

    #[must_use]
    pub fn turned(self, is_on: bool) -> Self {
        Self {
            turned: Some(is_on),
            ..self
        }
    }

    #[must_use]
    pub fn partly(self) -> Self {
        Self {
            is_partly: true,
            ..self
        }
    }

    #[must_use]
    pub fn unfolded(self, is_unfolded: bool) -> Self {
        Self {
            is_unfolded: Some(is_unfolded),
            ..self
        }
    }

    #[must_use]
    pub fn untold_unless(self, is_told: bool) -> Self {
        Self {
            is_untold: !is_told,
            ..self
        }
    }

    #[must_use]
    pub fn of_choices<'a>(self, choices: impl Iterator<Item = &'a str>) -> Self {
        Self {
            choices: choices.map(str::to_owned).collect(),
            ..self
        }
    }

    #[must_use]
    pub fn written_in(
        self,
        text: &Rope,
        (anchor, caret): (usize, usize),
        wraps_at: Option<usize>,
        seen: Vec<SeenRow>,
    ) -> Self {
        Self {
            written: Some(Written {
                pages: Arc::new(Paged {
                    text: text.clone(),
                    wraps_at,
                }),
                anchor,
                caret,
                seen,
            }),
            ..self
        }
    }

    #[must_use]
    pub fn written_in_cells(
        self,
        aloud: &GridAloud,
        (area, (wide, tall)): (Rect, (f32, f32)),
        node: Rect,
    ) -> Self {
        let mut lines = Lines {
            text: String::new(),
            starts: Vec::with_capacity(aloud.lines.len()),
            first: aloud.lines.first().map_or(0, |line| line.number),
        };
        let mut seen = Vec::with_capacity(aloud.lines.len());
        let mut caret = None;
        let left = area.x - node.x;

        for (row, line) in aloud.lines.iter().enumerate() {
            let start = lines.text.len();
            let mut letters = Vec::with_capacity(line.letters.len() + 1);
            let mut reached = 0;

            for (place, (letter, column)) in line.letters.iter().zip(&line.columns).enumerate() {
                let at = lines.text.len();

                if aloud.caret == Some((row, place)) {
                    caret = Some(at);
                }

                reached = line.columns.get(place + 1).copied().unwrap_or(column + 1);
                lines.text.push_str(letter);
                letters.push(SeenLetter {
                    start: at,
                    end: lines.text.len(),
                    left: left + f32::from(*column) * wide,
                    right: left + f32::from(reached) * wide,
                });
            }

            if aloud.caret == Some((row, line.letters.len())) {
                caret = Some(lines.text.len());
            }

            if row + 1 < aloud.lines.len() {
                let end = left + f32::from(reached) * wide;

                letters.push(SeenLetter {
                    start: lines.text.len(),
                    end: lines.text.len() + 1,
                    left: end,
                    right: end,
                });
                lines.text.push('\n');
            }

            lines.starts.push(start);
            seen.push(SeenRow {
                range: start..lines.text.len(),
                top: area.y - node.y + row as f32 * tall,
                height: tall,
                letters,
            });
        }

        let caret = caret.unwrap_or(lines.text.len());

        Self {
            written: Some(Written {
                pages: Arc::new(lines),
                anchor: caret,
                caret,
                seen,
            }),
            ..self
        }
    }
}

impl Hearing {
    pub fn of(pieces: Vec<Piece>) -> Self {
        Self {
            pieces,
            ..Self::default()
        }
    }

    pub fn catch_up(&mut self, targets: usize) {
        for place in self.flushed..targets {
            self.pieces.push(Piece::Target(place));
        }

        self.flushed = self.flushed.max(targets);
    }

    pub fn gathers_into_lists(&mut self, from: usize) {
        let mut heading = String::new();
        let mut entries: Vec<Vec<Piece>> = Vec::new();
        let mut rest = self.pieces.split_off(from).into_iter();

        while let Some(piece) = rest.next() {
            match piece {
                Piece::Open(node) if node.role == Role::ListItem => {
                    let mut entry = vec![Piece::Open(node)];
                    let mut depth = 1;

                    for piece in rest.by_ref() {
                        match piece {
                            Piece::Open(_) => depth += 1,
                            Piece::Close => depth -= 1,
                            Piece::Leaf(_) | Piece::Danger(_) | Piece::Target(_) => {}
                        }

                        entry.push(piece);

                        if depth == 0 {
                            break;
                        }
                    }

                    entries.push(entry);
                }

                other => {
                    self.lists(&heading, std::mem::take(&mut entries));

                    if let Piece::Leaf(node) = &other
                        && node.role == Role::Heading
                    {
                        heading.clone_from(&node.name);
                    }

                    self.pieces.push(other);
                }
            }
        }

        self.lists(&heading, entries);
    }

    fn lists(&mut self, name: &str, mut entries: Vec<Vec<Piece>>) {
        let of = entries.len();
        let bounds = entries
            .iter()
            .filter_map(|entry| match entry.first() {
                Some(Piece::Open(node)) => Some(node.bounds),
                _ => None,
            })
            .reduce(around_both);
        let Some(bounds) = bounds else {
            return;
        };

        let list = Node::of(named(("side list", name)), Role::List)
            .named(name)
            .lying_at(bounds);

        self.pieces.push(Piece::Open(list));

        for (place, entry) in entries.iter_mut().enumerate() {
            if let Some(Piece::Open(node)) = entry.first_mut() {
                node.place = Some((place + 1, of));
            }

            self.pieces.append(entry);
        }

        self.pieces.push(Piece::Close);
    }

    pub fn lies_over(&mut self, mut below: Self, count_of_below: usize) {
        below.catch_up(count_of_below);
        self.flushed += count_of_below;

        for piece in &mut self.pieces {
            if let Piece::Target(place) = piece {
                *place += count_of_below;
            }
        }

        for (who, label) in &below.labels {
            self.labels.entry(*who).or_insert_with(|| label.clone());
        }

        self.below = Some(Box::new(below));
    }
}

impl Built {
    pub fn leaf(node: Node, from: u64) -> Self {
        Self {
            node,
            from,
            sort: Sort::Leaf,
            does: None,
            is_a_part_of_a_row: false,
            is_danger: false,
            children: Vec::new(),
        }
    }

    pub fn danger_leaf(node: Node, from: u64) -> Self {
        Self {
            is_danger: true,
            ..Self::leaf(node, from)
        }
    }

    pub fn group(node: Node, children: Vec<Self>) -> Self {
        Self {
            from: node.id,
            node,
            sort: Sort::Group,
            does: None,
            is_a_part_of_a_row: false,
            is_danger: false,
            children,
        }
    }

    pub fn doing(node: Node, does: Does) -> Self {
        Self {
            from: node.id,
            node,
            sort: Sort::Target,
            does: Some(does),
            is_a_part_of_a_row: false,
            is_danger: false,
            children: Vec::new(),
        }
    }

    #[must_use]
    pub fn holding(mut self, child: Option<Self>) -> Self {
        self.children.extend(child);
        self
    }

    pub fn is_shrunk_by(&mut self, factor: f32) {
        self.node.bounds = shrunk(self.node.bounds, factor);

        for row in self.node.written.iter_mut().flat_map(|all| &mut all.seen) {
            row.scaled(1.0 / factor);
        }

        self.children
            .iter_mut()
            .for_each(|child| child.is_shrunk_by(factor));
    }

    pub fn is_made_inert(&mut self) {
        self.node.acts = Acts::default();
        self.node.states = self
            .node
            .states
            .without(State::Focusable)
            .without(State::Focused);
        self.does = None;
        self.children.iter_mut().for_each(Self::is_made_inert);
    }

    pub fn is_named_if_it_is(&mut self, who: u64, name: &str) {
        if self.from == who {
            name.clone_into(&mut self.node.name);
        }

        self.children
            .iter_mut()
            .for_each(|child| child.is_named_if_it_is(who, name));
    }

    pub fn find_id(&self, matches: &impl Fn(&Node) -> bool) -> Option<u64> {
        if matches(&self.node) {
            return Some(self.node.id);
        }

        self.children
            .iter()
            .find_map(|child| child.find_id(matches))
    }

    pub const fn offers_a_menu(&mut self, offers: bool) {
        self.node.acts.menu = offers;
    }

    pub fn is_pressed_if_it_is(&mut self, who: u64) {
        if self.from == who {
            self.node.acts.press = true;
            self.node.states = self
                .node
                .states
                .with(State::Enabled)
                .with(State::Sensitive)
                .with(State::HasPopup);
        }
    }
}

impl Heard {
    pub fn of(window: Node, children: Vec<Built>) -> Self {
        let mut heard = Self {
            window,
            does: HashMap::new(),
        };

        let mut taken = HashSet::from([heard.window.id]);

        heard.window.children = children
            .into_iter()
            .map(|child| numbered(child, &mut taken, &mut heard.does))
            .collect();
        heard
    }
}

fn numbered(built: Built, taken: &mut HashSet<u64>, does: &mut HashMap<u64, Does>) -> Node {
    let Built {
        mut node,
        children,
        does: doing,
        ..
    } = built;

    node.id = node.id.max(1);

    while !taken.insert(node.id) {
        node.id = named((node.id, "again")).max(1);
    }

    if let Some(doing) = doing {
        does.insert(node.id, doing);
    }

    node.children = children
        .into_iter()
        .map(|child| numbered(child, taken, does))
        .collect();
    node
}

pub(crate) fn bounds_of(rect: Rect) -> Bounds {
    Bounds {
        x: rect.x.round() as i32,
        y: rect.y.round() as i32,
        width: rect.width.round() as i32,
        height: rect.height.round() as i32,
    }
}

pub(crate) fn shrunk(bounds: Bounds, factor: f32) -> Bounds {
    let length = |pixels: i32| (pixels as f32 / factor).round() as i32;

    Bounds {
        x: length(bounds.x),
        y: length(bounds.y),
        width: length(bounds.width),
        height: length(bounds.height),
    }
}

fn around_both(one: Bounds, two: Bounds) -> Bounds {
    let (left, top) = (one.x.min(two.x), one.y.min(two.y));
    let right = (one.x + one.width).max(two.x + two.width);
    let bottom = (one.y + one.height).max(two.y + two.height);

    Bounds {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    }
}

pub(crate) fn centre_of(bounds: Bounds) -> (f32, f32) {
    (
        bounds.x as f32 + bounds.width as f32 / 2.0,
        bounds.y as f32 + bounds.height as f32 / 2.0,
    )
}

pub(crate) fn said_and_chord(hint: &str) -> (&str, &str) {
    hint.split_once('\t').unwrap_or((hint, ""))
}

pub(crate) fn amount_of(number: Number) -> Amount {
    Amount {
        now: number.value,
        least: number.least,
        most: number.most,
        step: number.step,
        told: number.shown(),
    }
}

pub(crate) fn told_of_a_row(text: &Rope, row: Row, at: usize) -> Range<usize> {
    const LONGEST_TOLD: usize = 16 * 1024;

    let end = if row.end == text.line_end(row.line) && row.line + 1 < text.lines() {
        text.line_start(row.line + 1)
    } else {
        row.end
    };

    if end - row.start <= LONGEST_TOLD {
        return row.start..end;
    }

    let piece = (at.clamp(row.start, end - 1) - row.start) / LONGEST_TOLD;
    let start = row.start + piece * LONGEST_TOLD;

    text.floor_to_a_letter(start)..text.floor_to_a_letter(end.min(start + LONGEST_TOLD))
}

pub(crate) fn seen_in_a_field(
    field: &TextField,
    within: Rect,
    (node, inset): (Rect, f32),
    measure: &Measure,
) -> SeenRow {
    let (line, spans) = letters_in_a_field(field, within, measure);
    let from_the_left = inset - within.x;

    SeenRow {
        range: 0..field.text.len(),
        top: line.y - node.y,
        height: line.height,
        letters: spans
            .iter()
            .map(|span| SeenLetter {
                start: span.start,
                end: span.end,
                left: span.left + from_the_left,
                right: span.right + from_the_left,
            })
            .collect(),
    }
}

fn written_in(field: &TextField) -> Written {
    Written::of(field.text.as_str(), field.marked_from(), field.cursor())
}

fn role_of<M>(deed: &Deed<M>) -> Option<Role> {
    Some(match deed {
        Deed::Say(_)
        | Deed::Within { .. }
        | Deed::Peek
        | Deed::Preview { .. }
        | Deed::Raise(_)
        | Deed::Repeat(_)
        | Deed::Spin { .. }
        | Deed::OpenTheMenu
        | Deed::Strike(_)
        | Deed::Zoom { .. }
        | Deed::Copy(_)
        | Deed::LeaveTheAbout
        | Deed::LeaveTheLeaf
        | Deed::Answer(_) => Role::Button,
        Deed::Offer(_) => Role::ComboBox,
        Deed::Card { .. } => Role::Notification,
        Deed::Choose { .. } => Role::Group,
        Deed::Slide { .. } => Role::Slider,
        Deed::Type {
            typed: crate::page::Typed::Secret { .. },
            ..
        } => Role::SecretEntry,
        Deed::Type {
            typed: crate::page::Typed::Number { .. },
            ..
        } => Role::SpinButton,
        Deed::Type { .. } | Deed::Letters { .. } => Role::Entry,
        Deed::Edit { .. } => Role::Editor,
        Deed::Cells => Role::Terminal,
        Deed::Picks(_) => Role::List,
        Deed::Pick { .. } => Role::ListItem,
        Deed::Stroke { pad: Some(_), .. } => Role::Slider,
        Deed::Stroke { .. } | Deed::Steer { .. } | Deed::Look(_) => Role::Canvas,
        Deed::Days { .. } => Role::Table,
        Deed::Widen(Widening {
            of: Widened::Column(_),
            ..
        })
        | Deed::GoAlongTheTabs
        | Deed::OpenATab
        | Deed::Nothing => return None,
        Deed::Widen(_) => Role::Separator,
    })
}

fn is_reached_by_keys<M>(target: &Target<M>) -> bool {
    !target.is_passed_by_keys
        && !matches!(
            target.deed,
            Deed::Nothing
                | Deed::Pick { .. }
                | Deed::Widen(Widening {
                    of: Widened::Column(_),
                    ..
                })
        )
}

fn can_be_on(role: Role) -> bool {
    matches!(
        role,
        Role::Switch | Role::CheckBox | Role::RadioButton | Role::CheckMenuItem
    )
}

fn node_of<M>(
    target: &Target<M>,
    labels: &HashMap<u64, Label>,
    around: Surroundings<'_>,
    is_seen: bool,
) -> Option<Built> {
    let label = labels.get(&target.who).cloned().unwrap_or_default();

    if label.is_untold {
        return None;
    }

    let role = match (label.role, role_of(&target.deed)) {
        (Some(role), _) => role,
        (None, Some(role)) => role,

        (None, None) if matches!(target.deed, Deed::Nothing) && !label.name.is_empty() => {
            Role::Button
        }

        (None, None) => return None,
    };
    let mut node = Node::of(target.who, role).lying_at(bounds_of(target.rect));

    node.name = label.name;
    node.description = label.about;
    node.address = label.address;

    if let Some(told) = &target.told {
        let (said, chord) = said_and_chord(told);

        node.keys = chord.to_owned();

        if node.name.is_empty() {
            node.name = said.to_owned();
        } else if node.description.is_empty() && node.name != said {
            node.description = said.to_owned();
        }
    }

    let is_reached = is_reached_by_keys(target);
    let is_focused = around.focused == Some(target.who) && is_reached;

    node.states = node
        .states
        .with_if(is_reached, State::Focusable)
        .with_if(is_focused, State::Focused)
        .with_if(label.is_invalid, State::InvalidEntry)
        .with_if(label.is_chosen && role == Role::Button, State::Pressed)
        .with_if(label.is_chosen && role != Role::Button, State::Selected);

    if !is_seen {
        node.states = node.states.without(State::Showing);
    }

    if let Some(is_unfolded) = label.is_unfolded {
        node.states = node
            .states
            .with(State::Expandable)
            .with_if(is_unfolded, State::Expanded)
            .with_if(!is_unfolded, State::Collapsed);
    }

    if let Some(is_on) = label.turned.filter(|_| can_be_on(role)) {
        node.states = node
            .states
            .with(State::Checkable)
            .with_if(is_on, State::Checked)
            .with_if(label.is_partly, State::Indeterminate);
    }

    node.acts.focus = is_reached;
    node.acts.show = true;
    node.acts.menu = target.menu.is_some();

    let mut does = Does::Deed(target.who);

    if let Some(widening) = &target.widens {
        let wide = widening.told(widening.wide, around.measure.scale);

        node.amount = Some(Amount {
            now: f64::from(wide),
            least: f64::from(widening.told(widening.least, around.measure.scale)),
            most: f64::from(widening.told(widening.most, around.measure.scale)),
            step: 1.0,
            told: words::column_width(numbers().whole(wide as u64)),
        });

        if is_focused {
            node.speaks = Some(Urgency::Polite);
        }
    }

    match &target.deed {
        Deed::Say(_)
        | Deed::Within { .. }
        | Deed::Repeat(_)
        | Deed::Peek
        | Deed::Preview { .. }
        | Deed::Strike(_)
        | Deed::Zoom { .. }
        | Deed::Copy(_)
        | Deed::LeaveTheAbout
        | Deed::LeaveTheLeaf
        | Deed::Answer(_) => node.acts.press = true,

        Deed::Raise(_) | Deed::Spin { .. } | Deed::OpenTheMenu => {
            node.acts.press = true;
            node.states = node.states.with(State::HasPopup);
        }

        Deed::Offer(offers) => {
            node.acts.press = true;
            node.states = node.states.with(State::HasPopup).with(State::Expandable);

            if node.name.is_empty() {
                node.name = offers.text().to_owned();
            } else {
                node.description = offers.text().to_owned();
            }
        }

        Deed::Card { pressed, .. } => node.acts.press = pressed.is_some(),

        Deed::Slide { number, .. } => {
            node.acts.set = true;
            node.amount = Some(amount_of(*number));
        }

        Deed::Type {
            key,
            typed,
            field: within,
            size,
            is_bold,
            ..
        } => match (typed, around.fields.get(key)) {
            (
                crate::page::Typed::Plain(_) | crate::page::Typed::Number { .. },
                Some(Field::Plain(field)),
            ) => {
                if let crate::page::Typed::Number { number, .. } = typed {
                    node.acts.set = true;
                    node.amount = Some(amount_of(*number));
                }

                let inset = if crate::mirror::is_leftward_now() {
                    target.rect.right() - within.right()
                } else {
                    within.x - target.rect.x
                };
                let measure = around.measure.as_plain(*size, *is_bold);
                let mut written = written_in(field);

                written.seen = vec![seen_in_a_field(
                    field,
                    *within,
                    (target.rect, inset),
                    &measure,
                )];

                node.acts.mark = true;
                node.acts.write = true;
                node.written = Some(written);
                node.states = node
                    .states
                    .with(State::Editable)
                    .with(State::SingleLine)
                    .with(State::SelectableText);
            }

            _ => {
                node.states = node.states.with(State::Editable).with(State::SingleLine);
            }
        },

        Deed::Letters { field, .. } => {
            node.written = Some(written_in(field));
            node.states = node
                .states
                .with(State::Editable)
                .with(State::MultiLine)
                .with(State::SelectableText);
        }

        Deed::Cells => {
            node.acts.focus = true;
            node.written = label.written;
            node.states = node.states.with(State::MultiLine);
        }

        Deed::Edit { .. } => {
            node.acts.mark = true;
            node.acts.write = true;
            node.written = label.written;
            node.states = node
                .states
                .with(State::Editable)
                .with(State::MultiLine)
                .with(State::SelectableText);
        }

        Deed::Picks(listed) => {
            node.states = node.states.with(State::Multiselectable);

            if node.description.is_empty() {
                node.description = common::items(listed.count as u64);
            }
        }

        Deed::Pick { list, at, .. } => {
            node.acts.press = true;
            node.acts.open = true;
            node.acts.focus = true;
            node.states = node.states.with(State::Selectable).with(State::Focusable);
            does = Does::Item(*list, *at);
        }

        Deed::Choose { chosen, parts, .. } => {
            let children = parts
                .iter()
                .enumerate()
                .map(|(place, part)| {
                    let name = label.choices.get(place).cloned().unwrap_or_default();
                    let mut option =
                        Node::of(named((target.who, "choice", place)), Role::RadioButton)
                            .named(name)
                            .lying_at(bounds_of(*part));
                    let is_chosen = *chosen == Some(place);

                    option.acts.press = true;
                    option.acts.show = true;
                    option.states = option
                        .states
                        .with(State::Checkable)
                        .with(State::Focusable)
                        .with_if(is_chosen, State::Checked)
                        .with_if(
                            is_focused && chosen.unwrap_or_default() == place,
                            State::Focused,
                        );

                    Built::doing(option, Does::Choice(target.who, place))
                })
                .collect();

            node.states = node.states.without(State::Focused);
            node.acts.focus = false;

            return Some(Built {
                from: target.who,
                node,
                sort: Sort::Target,
                does: None,
                is_a_part_of_a_row: false,
                is_danger: false,
                children,
            });
        }

        Deed::Stroke { pad: Some(pad), .. } => {
            node.acts.set = true;
            node.amount = Some(Amount {
                now: f64::from((pad.at.0 * 100.0).round()),
                least: 0.0,
                most: 100.0,
                step: 1.0,
                told: pad.told.clone(),
            });
        }

        Deed::Stroke { .. } | Deed::Look(_) => {}

        Deed::Steer { .. } => {
            if is_focused {
                node.speaks = Some(Urgency::Polite);
            }
        }

        Deed::Days {
            days,
            parts,
            chosen,
            today,
            ..
        } => {
            let stands_at = chosen.unwrap_or(*today);
            let children = days
                .iter()
                .zip(parts)
                .enumerate()
                .map(|(place, (day, part))| {
                    let name = label.choices.get(place).cloned().unwrap_or_default();
                    let mut cell = Node::of(named((target.who, "day", *day)), Role::TableCell)
                        .named(name)
                        .lying_at(bounds_of(*part));

                    if day == today {
                        common::today().clone_into(&mut cell.description);
                    }

                    cell.acts.press = true;
                    cell.acts.show = true;
                    cell.states = cell
                        .states
                        .with(State::Selectable)
                        .with(State::Focusable)
                        .with_if(Some(*day) == *chosen, State::Selected)
                        .with_if(is_focused && *day == stands_at, State::Focused);

                    Built::doing(cell, Does::Choice(target.who, place))
                })
                .collect();

            node.states = node.states.without(State::Focused);
            node.acts.focus = false;

            return Some(Built {
                from: target.who,
                node,
                sort: Sort::Target,
                does: None,
                is_a_part_of_a_row: false,
                is_danger: false,
                children,
            });
        }

        Deed::Widen(Widening {
            of: Widened::Column(_),
            ..
        }) => return None,

        Deed::Widen(widening) => {
            node.acts.set = true;
            node.amount = Some(amount_of(widening.as_a_share()));
        }

        Deed::GoAlongTheTabs | Deed::OpenATab => {}

        Deed::Nothing => {
            node.acts.focus = false;

            if node.role == Role::Button && !node.acts.menu {
                node.states = node
                    .states
                    .without(State::Enabled)
                    .without(State::Sensitive);
            }
        }
    }

    Some(Built {
        is_a_part_of_a_row: matches!(target.deed, Deed::Within { .. }),
        ..Built::doing(node, does)
    })
}

pub(crate) fn built<M>(
    hearing: Hearing,
    targets: &[Target<M>],
    around: Surroundings<'_>,
    is_seen: impl Fn(&Target<M>) -> bool,
) -> Vec<Built> {
    let mut stack: Vec<(Option<Node>, Vec<Built>)> = vec![(None, Vec::new())];

    for piece in hearing.pieces {
        match piece {
            Piece::Open(node) => stack.push((Some(node), Vec::new())),

            Piece::Close => {
                if let Some((Some(node), children)) =
                    (stack.len() > 1).then(|| stack.pop()).flatten()
                    && let Some((_, above)) = stack.last_mut()
                {
                    above.push(Built::group(node, children));
                }
            }

            Piece::Leaf(node) => {
                if let Some((_, within)) = stack.last_mut() {
                    within.push(Built::leaf(node.clone(), node.id));
                }
            }

            Piece::Danger(node) => {
                if let Some((_, within)) = stack.last_mut() {
                    within.push(Built::danger_leaf(node.clone(), node.id));
                }
            }

            Piece::Target(place) => {
                let found = targets
                    .get(place)
                    .and_then(|target| node_of(target, &hearing.labels, around, is_seen(target)));

                if let (Some(found), Some((_, within))) = (found, stack.last_mut()) {
                    within.push(found);
                }
            }
        }
    }

    while stack.len() > 1 {
        if let Some((Some(node), children)) = stack.pop()
            && let Some((_, above)) = stack.last_mut()
        {
            above.push(Built::group(node, children));
        }
    }

    tidied(stack.pop().map(|(_, all)| all).unwrap_or_default())
}

fn words_of(all: &[Built]) -> String {
    let mut words = Vec::new();

    for built in all {
        if built.sort == Sort::Leaf && !built.node.name.is_empty() {
            words.push(built.node.name.clone());
        }

        let within = words_of(&built.children);

        if built.sort != Sort::Target && !within.is_empty() {
            words.push(within);
        }
    }

    words.join(", ")
}

fn lies_within(inner: Bounds, outer: Bounds) -> bool {
    let (x, y) = centre_of(inner);

    x >= outer.x as f32
        && y >= outer.y as f32
        && x <= (outer.x + outer.width) as f32
        && y <= (outer.y + outer.height) as f32
}

fn takes_words_from_within(node: &Node) -> bool {
    node.name.is_empty()
        && matches!(
            node.role,
            Role::Button
                | Role::ListItem
                | Role::TreeItem
                | Role::Link
                | Role::Notification
                | Role::Canvas
        )
}

fn takes_words_from_beside(node: &Node) -> bool {
    node.name.is_empty()
        && matches!(
            node.role,
            Role::Entry
                | Role::SecretEntry
                | Role::Slider
                | Role::SpinButton
                | Role::ComboBox
                | Role::Switch
                | Role::CheckBox
        )
}

fn merged(into: &mut Built, from: Built) {
    let Built {
        node,
        does,
        children,
        ..
    } = from;
    let name = std::mem::take(&mut into.node.name);
    let description = std::mem::take(&mut into.node.description);
    let place = into.node.place;
    let set_size = into.node.set_size;
    let level = into.node.level;
    let role = into.node.role;
    let states = into.node.states;
    let landmark = into.node.landmark;
    let table = into.node.table.take();
    let cell = into.node.cell;
    let relations = std::mem::take(&mut into.node.relations);

    into.node = node;
    into.node.states = into.node.states.and(states);
    into.node.role = role;
    into.node.place = place.or(into.node.place);
    into.node.set_size = set_size.or(into.node.set_size);
    into.node.level = level.or(into.node.level);
    into.node.landmark = landmark.or(into.node.landmark);
    into.node.table = table.or_else(|| into.node.table.take());
    into.node.cell = cell.or(into.node.cell);
    into.node.relations.extend(relations);

    if into.node.name.is_empty() {
        into.node.name = name;
    }

    if into.node.description.is_empty() {
        into.node.description = description;
    }

    into.does = does;
    into.sort = Sort::Target;
    into.children.extend(children);
}

fn collapsed(mut built: Built) -> Built {
    if built.sort != Sort::Group {
        return built;
    }

    let is_an_item = matches!(
        built.node.role,
        Role::ListItem | Role::TreeItem | Role::TableRow
    );
    let own = built.children.iter().position(|child| {
        child.sort == Sort::Target
            && !child.is_a_part_of_a_row
            && (is_an_item || child.from == built.from)
    });

    if let Some(own) = own {
        let child = built.children.remove(own);

        merged(&mut built, child);
    }

    let has_the_keys_within = built
        .children
        .iter()
        .any(|child| child.node.states.has(State::Focused));

    if matches!(built.node.role, Role::List | Role::Table | Role::Tree) && has_the_keys_within {
        built.node.states = built.node.states.without(State::Focused);
    }

    if matches!(built.node.role, Role::ListItem | Role::TreeItem) && built.node.name.is_empty() {
        built.node.name = words_of(&built.children);
        built.children.retain(|child| child.sort != Sort::Leaf);
    }

    if matches!(built.node.role, Role::Dialog | Role::Alert) {
        if let Some(heading) = built
            .children
            .iter()
            .find(|child| child.node.role == Role::Heading && !child.node.name.is_empty())
        {
            built.node.relations.push(Relation {
                kind: RelationKind::LabelledBy,
                target: heading.node.id,
            });
        }

        if let Some(about) = built
            .children
            .iter()
            .find(|child| child.node.role == Role::Paragraph && !child.node.name.is_empty())
        {
            built.node.relations.push(Relation {
                kind: RelationKind::DescribedBy,
                target: about.node.id,
            });
        }
    }

    built
}

fn is_a_field_control(role: Role) -> bool {
    matches!(
        role,
        Role::Entry | Role::SecretEntry | Role::Editor | Role::SpinButton | Role::ComboBox
    )
}

fn trailing_field_control_mut(built: &mut Built) -> Option<&mut Node> {
    if is_a_field_control(built.node.role) {
        return Some(&mut built.node);
    }

    built
        .children
        .last_mut()
        .and_then(trailing_field_control_mut)
}

fn tidied(all: Vec<Built>) -> Vec<Built> {
    let mut all: Vec<Built> = all
        .into_iter()
        .map(|mut built| {
            built.children = tidied(std::mem::take(&mut built.children));

            collapsed(built)
        })
        .collect();

    let mut place = 0;

    while place < all.len() {
        let is_a_named_twice = all[place].sort == Sort::Leaf
            && all
                .iter()
                .any(|other| other.sort == Sort::Target && other.from == all[place].from);

        if is_a_named_twice {
            let leaf = all.remove(place);

            if let Some(target) = all
                .iter_mut()
                .find(|other| other.sort == Sort::Target && other.from == leaf.from)
                && target.node.name.is_empty()
            {
                target.node.name = leaf.node.name;
            }
        } else {
            place += 1;
        }
    }

    let mut place = 0;

    while place < all.len() {
        if all[place].sort == Sort::Target && takes_words_from_within(&all[place].node) {
            let bounds = all[place].node.bounds;
            let mut words = Vec::new();
            let mut at = 0;

            while at < all.len() {
                let is_inside = all[at].sort == Sort::Leaf
                    && !all[at].node.name.is_empty()
                    && lies_within(all[at].node.bounds, bounds);

                if is_inside {
                    words.push(all.remove(at).node.name);
                    place -= usize::from(at < place);
                } else {
                    at += 1;
                }
            }

            all[place].node.name = if words.is_empty() {
                words_of(&all[place].children)
            } else {
                words.join(", ")
            };
        }

        place += 1;
    }

    for place in 1..all.len() {
        let (before, after) = all.split_at_mut(place);

        let (Some(previous), Some(current)) = (before.last_mut(), after.first_mut()) else {
            continue;
        };

        if previous.sort == Sort::Leaf
            && matches!(previous.node.role, Role::Label | Role::Heading)
            && takes_words_from_beside(&current.node)
        {
            current.node.name.clone_from(&previous.node.name);
            current.node.relations.push(Relation {
                kind: RelationKind::LabelledBy,
                target: previous.node.id,
            });
        } else if previous.sort == Sort::Leaf
            && matches!(previous.node.role, Role::Label | Role::Heading)
            && is_a_field_control(current.node.role)
            && !previous.node.name.is_empty()
            && current.node.name == previous.node.name
        {
            current.node.relations.push(Relation {
                kind: RelationKind::LabelledBy,
                target: previous.node.id,
            });
        }

        if current.sort == Sort::Leaf
            && current.is_danger
            && matches!(current.node.role, Role::Paragraph | Role::Label)
            && !current.node.name.is_empty()
        {
            let error_id = current.node.id;

            if let Some(control) = trailing_field_control_mut(previous) {
                control.states = control.states.with(State::InvalidEntry);
                control.relations.push(Relation {
                    kind: RelationKind::ErrorMessage,
                    target: error_id,
                });
                current.node.speaks = Some(Urgency::Urgent);
            }
        }
    }

    all
}

#[cfg(test)]
mod tests {
    use vde_aloud::{Bounds, Node, Role};

    use super::{Built, Does, Heard, tidied};

    fn at(id: u64, role: Role, name: &str, y: i32) -> Node {
        Node::of(id, role).named(name).lying_at(Bounds {
            x: 0,
            y,
            width: 100,
            height: 20,
        })
    }

    #[test]
    fn a_button_without_words_of_its_own_is_called_by_the_text_that_lies_in_it() {
        let all = vec![
            Built::doing(at(1, Role::Button, "", 0), Does::Deed(1)),
            Built::leaf(at(2, Role::Label, "Downloads", 0), 2),
            Built::doing(at(3, Role::Button, "", 100), Does::Deed(3)),
            Built::leaf(at(4, Role::Label, "Music", 100), 4),
        ];
        let heard = Heard::of(at(0, Role::Window, "", 0), tidied(tidied(all)));
        let names: Vec<&str> = heard
            .window
            .children
            .iter()
            .map(|node| node.name.as_str())
            .collect();

        assert_eq!(names, ["Downloads", "Music"]);
    }

    #[test]
    fn a_field_without_a_name_is_called_by_the_label_before_it_and_the_label_stays() {
        let all = vec![
            Built::leaf(at(1, Role::Label, "Address", 0), 1),
            Built::doing(at(2, Role::Entry, "", 0), Does::Deed(2)),
        ];
        let names: Vec<String> = tidied(all)
            .into_iter()
            .map(|built| built.node.name)
            .collect();

        assert_eq!(names, ["Address", "Address"]);
    }

    #[test]
    fn two_things_of_one_number_are_told_apart() {
        let all = vec![
            Built::doing(at(7, Role::Button, "One", 0), Does::Deed(7)),
            Built::doing(at(7, Role::Button, "Two", 40), Does::Line(0, 1)),
        ];
        let heard = Heard::of(at(0, Role::Window, "", 0), all);
        let ids: Vec<u64> = heard.window.children.iter().map(|node| node.id).collect();

        assert_ne!(ids[0], ids[1]);
        assert_eq!(heard.does[&ids[0]], Does::Deed(7));
        assert_eq!(heard.does[&ids[1]], Does::Line(0, 1));
    }
}
