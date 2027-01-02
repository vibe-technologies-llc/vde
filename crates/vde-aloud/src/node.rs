use std::{fmt, ops::Range, sync::Arc};

use crate::text::{Pages, Unit, floor_to_a_letter, unit_around};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    #[default]
    Group,
    Window,
    Panel,
    Dialog,
    Alert,
    Heading,
    Label,
    Paragraph,
    Button,
    Switch,
    CheckBox,
    RadioButton,
    Slider,
    Entry,
    SecretEntry,
    Editor,
    List,
    ListItem,
    Table,
    TableRow,
    ColumnHeader,
    TabList,
    Tab,
    Menu,
    MenuItem,
    CheckMenuItem,
    ComboBox,
    ProgressBar,
    Image,
    Canvas,
    Notification,
    Link,
    ToolBar,
    StatusBar,
    Separator,
    Tree,
    TreeItem,
    TableCell,
    SpinButton,
    Terminal,
    Landmark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landmark {
    Navigation,
    Main,
    Search,
    Banner,
    Complementary,
    ContentInfo,
    Form,
    Region,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum RelationKind {
    LabelledBy,
    LabelFor,
    DescribedBy,
    DescriptionFor,
    ErrorMessage,
    ErrorFor,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct Relation {
    pub kind: RelationKind,
    pub target: u64,
}

pub trait TableSheet: Send + Sync + fmt::Debug {
    fn rows(&self) -> usize;
    fn columns(&self) -> usize;
    fn cell_name(&self, row: usize, column: usize) -> Option<String>;

    fn cell_description(&self, _row: usize, _column: usize) -> Option<String> {
        None
    }

    fn is_row_selected(&self, _row: usize) -> bool {
        false
    }

    fn selected_rows(&self) -> Vec<usize> {
        Vec::new()
    }

    fn selected_row_count(&self) -> usize {
        self.selected_rows().len()
    }

    fn row_is_expandable(&self, _row: usize) -> bool {
        false
    }

    fn row_is_expanded(&self, _row: usize) -> bool {
        false
    }

    fn row_level(&self, _row: usize) -> Option<u8> {
        None
    }
}

#[derive(Clone, Debug, Default)]
pub struct TableInfo {
    pub rows: usize,
    pub columns: usize,
    pub headers: Vec<u64>,
    pub header_names: Vec<String>,
    pub selected_rows: Vec<usize>,
    pub sheet: Option<Arc<dyn TableSheet>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CellInfo {
    pub table: u64,
    pub row: usize,
    pub column: usize,
    pub row_span: usize,
    pub column_span: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Active,
    Checked,
    Collapsed,
    Editable,
    Enabled,
    Expandable,
    Expanded,
    Focusable,
    Focused,
    Modal,
    MultiLine,
    Multiselectable,
    Pressed,
    Selectable,
    Selected,
    Sensitive,
    Showing,
    SingleLine,
    Visible,
    InvalidEntry,
    SelectableText,
    Checkable,
    HasPopup,
    ReadOnly,
    Indeterminate,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct States(u64);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Acts {
    pub press: bool,
    pub open: bool,
    pub menu: bool,
    pub focus: bool,
    pub show: bool,
    pub set: bool,
    pub mark: bool,
    pub write: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Press,
    Open,
    Menu,
    Focus,
    Show,
    Set(f64),
    Mark { anchor: usize, caret: usize },
    Write { over: Range<usize>, text: String },
    ScrollToRow(usize),
    SelectRow(usize),
    AddRowSelection(usize),
    RemoveRowSelection(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub node: u64,
    pub act: Act,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Urgency {
    Polite,
    Urgent,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Amount {
    pub now: f64,
    pub least: f64,
    pub most: f64,
    pub step: f64,
    pub told: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeenLetter {
    pub start: usize,
    pub end: usize,
    pub left: f32,
    pub right: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SeenRow {
    pub range: Range<usize>,
    pub top: f32,
    pub height: f32,
    pub letters: Vec<SeenLetter>,
}

#[derive(Clone, Debug)]
pub struct Written {
    pub pages: Arc<dyn Pages>,
    pub anchor: usize,
    pub caret: usize,
    pub seen: Vec<SeenRow>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    pub id: u64,
    pub role: Role,
    pub name: String,
    pub description: String,
    pub keys: String,
    pub states: States,
    pub bounds: Bounds,
    pub acts: Acts,
    pub amount: Option<Amount>,
    pub written: Option<Written>,
    pub place: Option<(usize, usize)>,
    pub set_size: Option<usize>,
    pub level: Option<u8>,
    pub speaks: Option<Urgency>,
    pub landmark: Option<Landmark>,
    pub address: Option<String>,
    pub relations: Vec<Relation>,
    pub table: Option<TableInfo>,
    pub cell: Option<CellInfo>,
    pub children: Vec<Self>,
}

impl Role {
    pub const fn number(self) -> u32 {
        match self {
            Self::Group => 99,
            Self::Window => 23,
            Self::Panel => 39,
            Self::Dialog => 16,
            Self::Alert => 2,
            Self::Heading => 83,
            Self::Label => 29,
            Self::Paragraph => 73,
            Self::Button => 43,
            Self::Switch => 130,
            Self::CheckBox => 7,
            Self::RadioButton => 44,
            Self::Slider => 51,
            Self::Entry => 79,
            Self::SecretEntry => 40,
            Self::Editor => 61,
            Self::List => 31,
            Self::ListItem => 32,
            Self::Table => 55,
            Self::TableRow => 90,
            Self::ColumnHeader => 10,
            Self::TabList => 38,
            Self::Tab => 37,
            Self::Menu => 33,
            Self::MenuItem => 35,
            Self::CheckMenuItem => 8,
            Self::ComboBox => 11,
            Self::ProgressBar => 42,
            Self::Image => 27,
            Self::Canvas => 6,
            Self::Notification => 101,
            Self::Link => 88,
            Self::ToolBar => 63,
            Self::StatusBar => 54,
            Self::Separator => 50,
            Self::Tree => 65,
            Self::TreeItem => 91,
            Self::TableCell => 56,
            Self::SpinButton => 52,
            Self::Terminal => 60,
            Self::Landmark => 110,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Group => "grouping",
            Self::Window => "frame",
            Self::Panel => "panel",
            Self::Dialog => "dialog",
            Self::Alert => "alert",
            Self::Heading => "heading",
            Self::Label => "label",
            Self::Paragraph => "paragraph",
            Self::Button => "push button",
            Self::Switch => "switch",
            Self::CheckBox => "check box",
            Self::RadioButton => "radio button",
            Self::Slider => "slider",
            Self::Entry => "entry",
            Self::SecretEntry => "password text",
            Self::Editor => "text",
            Self::List => "list",
            Self::ListItem => "list item",
            Self::Table => "table",
            Self::TableRow => "table row",
            Self::ColumnHeader => "column header",
            Self::TabList => "page tab list",
            Self::Tab => "page tab",
            Self::Menu => "menu",
            Self::MenuItem => "menu item",
            Self::CheckMenuItem => "check menu item",
            Self::ComboBox => "combo box",
            Self::ProgressBar => "progress bar",
            Self::Image => "image",
            Self::Canvas => "canvas",
            Self::Notification => "notification",
            Self::Link => "link",
            Self::ToolBar => "tool bar",
            Self::StatusBar => "status bar",
            Self::Separator => "separator",
            Self::Tree => "tree",
            Self::TreeItem => "tree item",
            Self::TableCell => "table cell",
            Self::SpinButton => "spin button",
            Self::Terminal => "terminal",
            Self::Landmark => "landmark",
        }
    }
}

impl Landmark {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Navigation => "navigation",
            Self::Main => "main",
            Self::Search => "search",
            Self::Banner => "banner",
            Self::Complementary => "complementary",
            Self::ContentInfo => "contentinfo",
            Self::Form => "form",
            Self::Region => "region",
        }
    }
}

impl RelationKind {
    pub const fn number(self) -> u32 {
        match self {
            Self::LabelFor => 1,
            Self::LabelledBy => 2,
            Self::DescriptionFor => 17,
            Self::DescribedBy => 18,
            Self::ErrorMessage => 21,
            Self::ErrorFor => 22,
        }
    }

    pub const fn reciprocal(self) -> Self {
        match self {
            Self::LabelledBy => Self::LabelFor,
            Self::LabelFor => Self::LabelledBy,
            Self::DescribedBy => Self::DescriptionFor,
            Self::DescriptionFor => Self::DescribedBy,
            Self::ErrorMessage => Self::ErrorFor,
            Self::ErrorFor => Self::ErrorMessage,
        }
    }
}

impl PartialEq for TableInfo {
    fn eq(&self, other: &Self) -> bool {
        self.rows == other.rows
            && self.columns == other.columns
            && self.headers == other.headers
            && self.header_names == other.header_names
            && self.selected_rows == other.selected_rows
    }
}

impl TableInfo {
    pub fn is_row_selected(&self, row: usize) -> bool {
        if let Some(sheet) = &self.sheet {
            return sheet.is_row_selected(row);
        }

        self.selected_rows.contains(&row)
    }

    pub fn selected_row_count(&self) -> usize {
        if let Some(sheet) = &self.sheet {
            return sheet.selected_row_count();
        }

        self.selected_rows.len()
    }

    pub fn selected_rows(&self, limit: usize) -> Vec<usize> {
        let mut rows = if let Some(sheet) = &self.sheet {
            sheet.selected_rows()
        } else {
            self.selected_rows.clone()
        };

        rows.truncate(limit);
        rows
    }
}

impl State {
    pub const ALL: [Self; 25] = [
        Self::Active,
        Self::Checked,
        Self::Collapsed,
        Self::Editable,
        Self::Enabled,
        Self::Expandable,
        Self::Expanded,
        Self::Focusable,
        Self::Focused,
        Self::Modal,
        Self::MultiLine,
        Self::Multiselectable,
        Self::Pressed,
        Self::Selectable,
        Self::Selected,
        Self::Sensitive,
        Self::Showing,
        Self::SingleLine,
        Self::Visible,
        Self::InvalidEntry,
        Self::SelectableText,
        Self::Checkable,
        Self::HasPopup,
        Self::ReadOnly,
        Self::Indeterminate,
    ];

    pub const fn bit(self) -> u32 {
        match self {
            Self::Active => 1,
            Self::Checked => 4,
            Self::Collapsed => 5,
            Self::Editable => 7,
            Self::Enabled => 8,
            Self::Expandable => 9,
            Self::Expanded => 10,
            Self::Focusable => 11,
            Self::Focused => 12,
            Self::Modal => 16,
            Self::MultiLine => 17,
            Self::Multiselectable => 18,
            Self::Pressed => 20,
            Self::Selectable => 22,
            Self::Selected => 23,
            Self::Sensitive => 24,
            Self::Showing => 25,
            Self::SingleLine => 26,
            Self::Visible => 30,
            Self::Indeterminate => 32,
            Self::InvalidEntry => 36,
            Self::SelectableText => 38,
            Self::Checkable => 41,
            Self::HasPopup => 42,
            Self::ReadOnly => 43,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Checked => "checked",
            Self::Collapsed => "collapsed",
            Self::Editable => "editable",
            Self::Enabled => "enabled",
            Self::Expandable => "expandable",
            Self::Expanded => "expanded",
            Self::Focusable => "focusable",
            Self::Focused => "focused",
            Self::Modal => "modal",
            Self::MultiLine => "multi-line",
            Self::Multiselectable => "multiselectable",
            Self::Pressed => "pressed",
            Self::Selectable => "selectable",
            Self::Selected => "selected",
            Self::Sensitive => "sensitive",
            Self::Showing => "showing",
            Self::SingleLine => "single-line",
            Self::Visible => "visible",
            Self::InvalidEntry => "invalid-entry",
            Self::SelectableText => "selectable-text",
            Self::Checkable => "checkable",
            Self::HasPopup => "has-popup",
            Self::ReadOnly => "read-only",
            Self::Indeterminate => "indeterminate",
        }
    }
}

impl States {
    #[must_use]
    pub const fn with(self, state: State) -> Self {
        Self(self.0 | 1 << state.bit())
    }

    #[must_use]
    pub const fn with_if(self, is_so: bool, state: State) -> Self {
        if is_so { self.with(state) } else { self }
    }

    #[must_use]
    pub const fn without(self, state: State) -> Self {
        Self(self.0 & !(1 << state.bit()))
    }

    #[must_use]
    pub const fn and(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn has(self, state: State) -> bool {
        self.0 & (1 << state.bit()) != 0
    }

    pub const fn words(self) -> [u32; 2] {
        [self.0 as u32, (self.0 >> 32) as u32]
    }
}

impl Acts {
    pub fn named(self) -> Vec<(&'static str, Act)> {
        [
            (self.press, "click", Act::Press),
            (self.open, "open", Act::Open),
            (self.menu, "menu", Act::Menu),
        ]
        .into_iter()
        .filter(|(is_there, ..)| *is_there)
        .map(|(_, name, act)| (name, act))
        .collect()
    }
}

impl SeenRow {
    pub fn scaled(&mut self, by: f32) {
        self.top *= by;
        self.height *= by;

        for letter in &mut self.letters {
            letter.left *= by;
            letter.right *= by;
        }
    }
}

impl PartialEq for Written {
    fn eq(&self, other: &Self) -> bool {
        self.anchor == other.anchor
            && self.caret == other.caret
            && self.pages.first_line() == other.pages.first_line()
            && crate::text::change(&*self.pages, &*other.pages).is_none()
    }
}

impl Written {
    pub fn of(text: impl Into<String>, anchor: usize, caret: usize) -> Self {
        Self {
            pages: Arc::new(text.into()),
            anchor,
            caret,
            seen: Vec::new(),
        }
    }

    pub fn selected(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    pub fn unit_around(&self, at: usize, unit: Unit) -> Range<usize> {
        let pages = &*self.pages;
        let at = floor_to_a_letter(pages, at);

        if unit != Unit::Line {
            return unit_around(pages, at, unit);
        }

        let is_the_end = at == pages.len();
        let seen = self
            .seen
            .iter()
            .find(|row| row.range.contains(&at))
            .or_else(|| {
                self.seen
                    .iter()
                    .rev()
                    .find(|row| is_the_end && row.range.end == at)
            });

        if let Some(row) = seen {
            return row.range.clone();
        }

        let mut row = pages
            .row_around(at)
            .unwrap_or_else(|| unit_around(pages, at, unit));

        if let (Some(first), Some(last)) = (self.seen.first(), self.seen.last()) {
            if at < first.range.start {
                row.end = row.end.min(first.range.start);
            }

            if at >= last.range.end {
                row.start = row.start.max(last.range.end);
            }
        }

        row
    }

    pub fn extents_of(&self, range: Range<usize>) -> Option<Bounds> {
        self.seen
            .iter()
            .flat_map(|row| {
                row.letters
                    .iter()
                    .filter(|letter| {
                        letter.start == range.start
                            || letter.start < range.end && letter.end > range.start
                    })
                    .map(move |letter| (letter.left, row.top, letter.right, row.top + row.height))
            })
            .reduce(|one, two| {
                (
                    one.0.min(two.0),
                    one.1.min(two.1),
                    one.2.max(two.2),
                    one.3.max(two.3),
                )
            })
            .map(|(left, top, right, bottom)| Bounds {
                x: left.round() as i32,
                y: top.round() as i32,
                width: (right.round() - left.round()) as i32,
                height: (bottom.round() - top.round()) as i32,
            })
    }

    pub fn place_at(&self, x: f32, y: f32) -> Option<usize> {
        let row = self
            .seen
            .iter()
            .find(|row| y >= row.top && y < row.top + row.height)?;

        let away = |letter: &SeenLetter| (letter.left - x).max(x - letter.right).max(0.0);

        row.letters
            .iter()
            .rev()
            .min_by(|one, two| away(one).total_cmp(&away(two)))
            .map(|letter| letter.start)
    }
}

impl Node {
    pub fn of(id: u64, role: Role) -> Self {
        Self {
            id,
            role,
            states: States::default()
                .with(State::Enabled)
                .with(State::Sensitive)
                .with(State::Visible)
                .with(State::Showing),
            ..Self::default()
        }
    }

    #[must_use]
    pub fn named(self, name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..self
        }
    }

    #[must_use]
    pub fn described(self, description: impl Into<String>) -> Self {
        Self {
            description: description.into(),
            ..self
        }
    }

    #[must_use]
    pub fn in_state(mut self, state: State) -> Self {
        self.states = self.states.with(state);
        self
    }

    #[must_use]
    pub fn lying_at(self, bounds: Bounds) -> Self {
        Self { bounds, ..self }
    }

    #[must_use]
    pub fn holding(mut self, children: Vec<Self>) -> Self {
        self.children = children;
        self
    }

    #[must_use]
    pub fn with_landmark(mut self, landmark: Landmark) -> Self {
        self.role = Role::Landmark;
        self.landmark = Some(landmark);
        self
    }

    #[must_use]
    pub fn linked_to(mut self, address: impl Into<String>) -> Self {
        self.address = Some(address.into());
        self
    }

    #[must_use]
    pub fn related(mut self, kind: RelationKind, target: u64) -> Self {
        self.relations.push(Relation { kind, target });
        self
    }

    pub fn each(&self, seen: &mut impl FnMut(&Self)) {
        seen(self);

        for child in &self.children {
            child.each(seen);
        }
    }

    pub fn found(&self, is_it: &impl Fn(&Self) -> bool) -> Option<&Self> {
        if is_it(self) {
            return Some(self);
        }

        self.children.iter().find_map(|child| child.found(is_it))
    }
}
