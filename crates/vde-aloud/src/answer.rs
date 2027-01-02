use std::{
    collections::{BTreeMap, HashMap},
    ops::Range,
};

use zbus::{Message, OwnedObjectPath, Structure, Variant};

use crate::{
    bus::Program,
    collection::{Rule, WireRule, bounded_count, descendants, is_reversed},
    event::Target,
    node::{Act, Asked, Node, Role, State, States, TableInfo, Urgency, Written},
    text::{Unit, floor_to_a_letter, slice, unit_around},
    tree::{Held, Shown, WINDOW_ITSELF},
};

pub const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
pub const COMPONENT: &str = "org.a11y.atspi.Component";
pub const ACTION: &str = "org.a11y.atspi.Action";
pub const VALUE: &str = "org.a11y.atspi.Value";
pub const TEXT: &str = "org.a11y.atspi.Text";
pub const EDITABLE: &str = "org.a11y.atspi.EditableText";
pub const SELECTION: &str = "org.a11y.atspi.Selection";
pub const IMAGE: &str = "org.a11y.atspi.Image";
pub const TABLE: &str = "org.a11y.atspi.Table";
pub const TABLE_CELL: &str = "org.a11y.atspi.TableCell";
pub const COLLECTION: &str = "org.a11y.atspi.Collection";
pub const HYPERLINK: &str = "org.a11y.atspi.Hyperlink";
pub const APPLICATION: &str = "org.a11y.atspi.Application";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const MAX_SELECTED_ROWS: usize = 4096;

pub type Object = (String, OwnedObjectPath);

#[derive(Debug)]
pub struct World {
    pub program: Program,
    pub me: String,
    pub desktop: Object,
    pub number: i32,
    pub windows: BTreeMap<u32, Shown>,
}

#[derive(Debug, PartialEq)]
pub enum Reply {
    Nothing,
    Yes(bool),
    Number(i32),
    Count(u32),
    Short(i16),
    Real(f64),
    Words(String),
    Object(Object),
    Objects(Vec<Object>),
    States(Vec<u32>),
    Numbers(Vec<i32>),
    Names(Vec<&'static str>),
    Attributes(HashMap<String, String>),
    Relations(Vec<(u32, Vec<Object>)>),
    Ranged(String, i32, i32),
    Run(HashMap<String, String>, i32, i32),
    Pair(i32, i32),
    Four(i32, i32, i32, i32),
    RowColumnSpan(bool, i32, i32, i32, i32),
    TableExtents(bool, i32, i32, i32, i32, bool),
    Extents((i32, i32, i32, i32)),
    Actions(Vec<(String, String, String)>),
    Property(Variant<'static>),
    Properties(HashMap<&'static str, Variant<'static>>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    NoSuchObject,
    NoSuchInterface,
    NoSuchMethod,
    NoSuchProperty,
    BadArguments,
}

#[derive(Debug)]
pub struct Answered {
    pub reply: Result<Reply, Refused>,
    pub asked: Option<(u32, Asked)>,
}

#[derive(Clone, Copy)]
struct At<'a> {
    world: &'a World,
    window: u32,
    shown: &'a Shown,
    held: &'a Held,
}

impl Refused {
    pub const fn name(self) -> &'static str {
        match self {
            Self::NoSuchObject => "org.freedesktop.DBus.Error.UnknownObject",
            Self::NoSuchInterface => "org.freedesktop.DBus.Error.UnknownInterface",
            Self::NoSuchMethod => "org.freedesktop.DBus.Error.UnknownMethod",
            Self::NoSuchProperty => "org.freedesktop.DBus.Error.UnknownProperty",
            Self::BadArguments => "org.freedesktop.DBus.Error.InvalidArgs",
        }
    }
}

impl World {
    pub fn object(&self, target: Target) -> Object {
        object(&self.me, &target.path())
    }

    fn nowhere(&self) -> Object {
        object(&self.me, "/org/a11y/atspi/null")
    }

    fn at(&self, window: u32, node: u64) -> Option<At<'_>> {
        let shown = self.windows.get(&window)?;

        Some(At {
            world: self,
            window,
            shown,
            held: shown.held.get(&node)?,
        })
    }

    fn windows_of_the_program(&self) -> Vec<Object> {
        self.windows
            .keys()
            .map(|window| self.object(Target::Node(*window, WINDOW_ITSELF)))
            .collect()
    }
}

impl<'a> At<'a> {
    fn node(&self) -> &'a Node {
        &self.held.node
    }

    fn object_of(&self, id: u64) -> Object {
        self.world.object(Target::Node(self.window, id))
    }

    fn parent(&self) -> Object {
        self.held.parent.map_or_else(
            || self.world.object(Target::Program),
            |parent| self.object_of(parent),
        )
    }

    fn index(&self) -> i32 {
        let index = self.shown.index_in_parent(self.node().id).or_else(|| {
            self.world
                .windows
                .keys()
                .position(|window| *window == self.window)
        });

        index.map_or(-1, counted)
    }

    fn child(&self, index: i32) -> Option<At<'a>> {
        let id = *self.held.children.get(usize::try_from(index).ok()?)?;

        Some(At {
            held: self.shown.held.get(&id)?,
            ..*self
        })
    }

    fn selected(&self) -> impl Iterator<Item = u64> {
        self.held.children.iter().copied().filter(|child| {
            self.shown
                .held
                .get(child)
                .is_some_and(|held| held.node.states.has(State::Selected))
        })
    }

    fn holds_a_choice(&self) -> bool {
        matches!(
            self.node().role,
            Role::List | Role::Table | Role::Tree | Role::Menu | Role::TabList
        )
    }

    fn is_a_collection(&self) -> bool {
        !self.held.children.is_empty()
            || matches!(
                self.node().role,
                Role::Window
                    | Role::Dialog
                    | Role::Panel
                    | Role::Landmark
                    | Role::Group
                    | Role::Table
                    | Role::List
                    | Role::Tree
                    | Role::ToolBar
                    | Role::TabList
                    | Role::Menu
            )
    }

    fn interfaces(&self) -> Vec<&'static str> {
        let node = self.node();

        [
            (true, ACCESSIBLE),
            (true, COMPONENT),
            (!node.acts.named().is_empty(), ACTION),
            (node.amount.is_some(), VALUE),
            (node.written.is_some(), TEXT),
            (node.written.is_some() && node.acts.write, EDITABLE),
            (self.holds_a_choice(), SELECTION),
            (node.role == Role::Image, IMAGE),
            (node.table.is_some(), TABLE),
            (node.cell.is_some(), TABLE_CELL),
            (self.is_a_collection(), COLLECTION),
            (node.address.is_some(), HYPERLINK),
        ]
        .into_iter()
        .filter(|(is_there, _)| *is_there)
        .map(|(_, name)| name)
        .collect()
    }

    fn asked(&self, act: Act) -> Answered {
        Answered {
            reply: Ok(Reply::Yes(true)),
            asked: Some((
                self.window,
                Asked {
                    node: self.node().id,
                    act,
                },
            )),
        }
    }

    fn asked_if(&self, is_taken: bool, act: Act) -> Answered {
        if is_taken {
            self.asked(act)
        } else {
            told(Reply::Yes(false))
        }
    }
}

fn object(bus: &str, path: &str) -> Object {
    let path = OwnedObjectPath::try_from(path.to_owned()).unwrap_or_default();

    (bus.to_owned(), path)
}

fn told(reply: Reply) -> Answered {
    Answered {
        reply: Ok(reply),
        asked: None,
    }
}

fn refused(refused: Refused) -> Answered {
    Answered {
        reply: Err(refused),
        asked: None,
    }
}

fn counted(number: usize) -> i32 {
    i32::try_from(number).unwrap_or(i32::MAX)
}

fn variant_of(object: Object) -> Variant<'static> {
    let (bus, path) = object;

    Variant::from(Structure::from((bus, path.into_inner())))
}

fn states_of(states: States) -> Reply {
    Reply::States(states.words().to_vec())
}

pub fn answer(world: &mut World, message: &Message) -> Answered {
    let header = message.header();
    let (Some(path), Some(member)) = (header.path(), header.member()) else {
        return refused(Refused::NoSuchMethod);
    };
    let Some(target) = Target::of(path.as_str()) else {
        return refused(Refused::NoSuchObject);
    };
    let interface = header.interface().map(|interface| interface.as_str());
    let member = member.as_str();

    if interface == Some(PROPERTIES) {
        return properties(world, target, member, message);
    }

    match target {
        Target::Program => of_the_program(world, interface, member, message),

        Target::Node(window, node) => world.at(window, node).map_or_else(
            || refused(Refused::NoSuchObject),
            |at| of_a_node(&at, interface, member, message),
        ),

        Target::Cell(window, table, row, column) => world.at(window, table).map_or_else(
            || refused(Refused::NoSuchObject),
            |at| of_a_virtual_cell(&at, (row, column), interface, member, message),
        ),
    }
}

fn of_the_program(
    world: &World,
    interface: Option<&str>,
    member: &str,
    message: &Message,
) -> Answered {
    let windows = || world.windows_of_the_program();

    match (interface.unwrap_or(ACCESSIBLE), member) {
        (ACCESSIBLE, "GetChildren") => told(Reply::Objects(windows())),

        (ACCESSIBLE, "GetChildAtIndex") => {
            let child = message
                .body()
                .deserialize::<i32>()
                .ok()
                .and_then(|index| windows().into_iter().nth(usize::try_from(index).ok()?));

            told(Reply::Object(child.unwrap_or_else(|| world.nowhere())))
        }

        (ACCESSIBLE, "GetIndexInParent") => told(Reply::Number(-1)),
        (ACCESSIBLE, "GetRelationSet") => told(Reply::Relations(Vec::new())),
        (ACCESSIBLE, "GetRole") => told(Reply::Count(75)),

        (ACCESSIBLE, "GetRoleName" | "GetLocalizedRoleName") => {
            told(Reply::Words("application".to_owned()))
        }

        (ACCESSIBLE, "GetState") => told(states_of(
            States::default()
                .with(State::Enabled)
                .with(State::Sensitive)
                .with(State::Visible)
                .with(State::Showing),
        )),

        (ACCESSIBLE, "GetAttributes") => told(Reply::Attributes(HashMap::from([(
            "toolkit".to_owned(),
            world.program.toolkit.clone(),
        )]))),

        (ACCESSIBLE, "GetApplication") => told(Reply::Object(world.object(Target::Program))),
        (ACCESSIBLE, "GetInterfaces") => told(Reply::Names(vec![ACCESSIBLE, APPLICATION])),
        (APPLICATION, "GetLocale") => told(Reply::Words(world.program.locale.clone())),
        (ACCESSIBLE | APPLICATION, _) => refused(Refused::NoSuchMethod),
        _ => refused(Refused::NoSuchInterface),
    }
}

fn of_a_node(at: &At<'_>, interface: Option<&str>, member: &str, message: &Message) -> Answered {
    let interface = interface.unwrap_or(ACCESSIBLE);

    if !at.interfaces().contains(&interface) {
        return refused(Refused::NoSuchInterface);
    }

    match interface {
        ACCESSIBLE => accessible(at, member, message),
        COMPONENT => component(at, member, message),
        ACTION => action(at, member, message),
        VALUE => refused(Refused::NoSuchMethod),
        TEXT => text(at, member, message),
        EDITABLE => editable(at, member, message),
        SELECTION => selection(at, member, message),
        IMAGE => image(at, member),
        TABLE => table(at, member, message),
        TABLE_CELL => table_cell(at, member),
        COLLECTION => collection(at, member, message),
        HYPERLINK => hyperlink(at, member, message),
        _ => refused(Refused::NoSuchInterface),
    }
}

fn accessible(at: &At<'_>, member: &str, message: &Message) -> Answered {
    let node = at.node();

    let reply = match member {
        "GetChildren" => Reply::Objects(
            at.held
                .children
                .iter()
                .map(|child| at.object_of(*child))
                .collect(),
        ),

        "GetChildAtIndex" => {
            let child = message
                .body()
                .deserialize::<i32>()
                .ok()
                .and_then(|index| at.child(index));

            Reply::Object(
                child.map_or_else(|| at.world.nowhere(), |child| at.object_of(child.node().id)),
            )
        }

        "GetIndexInParent" => Reply::Number(at.index()),
        "GetRelationSet" => Reply::Relations(relations_of(at)),
        "GetRole" => Reply::Count(node.role.number()),
        "GetRoleName" | "GetLocalizedRoleName" => Reply::Words(node.role.name().to_owned()),
        "GetState" => states_of(node.states),
        "GetAttributes" => Reply::Attributes(attributes(node)),
        "GetApplication" => Reply::Object(at.world.object(Target::Program)),
        "GetInterfaces" => Reply::Names(at.interfaces()),
        _ => return refused(Refused::NoSuchMethod),
    };

    told(reply)
}

fn relations_of(at: &At<'_>) -> Vec<(u32, Vec<Object>)> {
    let Some(relations) = at.shown.relations.get(&at.node().id) else {
        return Vec::new();
    };

    relations
        .iter()
        .map(|(kind, targets)| {
            (
                kind.number(),
                targets.iter().map(|target| at.object_of(*target)).collect(),
            )
        })
        .collect()
}

fn attributes(node: &Node) -> HashMap<String, String> {
    let mut map = HashMap::new();

    if let Some((position, size)) = node.place {
        map.insert("posinset".to_owned(), position.to_string());
        map.insert("setsize".to_owned(), size.to_string());
    } else if let Some(size) = node.set_size {
        map.insert("setsize".to_owned(), size.to_string());
    }

    if let Some(level) = node.level {
        map.insert("level".to_owned(), level.to_string());
    }

    if !node.keys.is_empty() {
        map.insert("keyshortcuts".to_owned(), node.keys.clone());
    }

    if let Some(landmark) = node.landmark {
        map.insert("xml-roles".to_owned(), landmark.name().to_owned());
    }

    if let Some(urgency) = node.speaks {
        let level = match urgency {
            Urgency::Polite => "polite",
            Urgency::Urgent => "assertive",
        };

        map.insert("live".to_owned(), level.to_owned());
        map.insert("container-live".to_owned(), level.to_owned());
    }

    if let Some(table) = &node.table {
        map.insert("rowcount".to_owned(), table.rows.to_string());
        map.insert("colcount".to_owned(), table.columns.to_string());
    }

    if let Some(cell) = node.cell {
        map.insert("rowindex".to_owned(), (cell.row + 1).to_string());
        map.insert("colindex".to_owned(), (cell.column + 1).to_string());
    }

    map
}

fn lies_in(at: &At<'_>, coordinates: u32) -> (i32, i32, i32, i32) {
    const OF_THE_PARENT: u32 = 2;

    let bounds = at.node().bounds;
    let from = at
        .held
        .parent
        .filter(|_| coordinates == OF_THE_PARENT)
        .and_then(|parent| at.shown.held.get(&parent))
        .map_or((0, 0), |parent| {
            (parent.node.bounds.x, parent.node.bounds.y)
        });

    (
        bounds.x - from.0,
        bounds.y - from.1,
        bounds.width,
        bounds.height,
    )
}

fn holds(at: &At<'_>, (x, y): (i32, i32)) -> bool {
    let bounds = at.node().bounds;

    x >= bounds.x && y >= bounds.y && x < bounds.x + bounds.width && y < bounds.y + bounds.height
}

fn deepest_at(at: At<'_>, place: (i32, i32)) -> Option<u64> {
    let inside = (0..at.held.children.len())
        .rev()
        .filter_map(|index| at.child(counted(index)))
        .find_map(|child| deepest_at(child, place));

    inside.or_else(|| holds(&at, place).then_some(at.node().id))
}

fn component(at: &At<'_>, member: &str, message: &Message) -> Answered {
    const LAYER_OF_A_WIDGET: u32 = 3;
    const LAYER_OF_A_WINDOW: u32 = 7;

    let node = at.node();
    let body = message.body();
    let coordinates = || body.deserialize::<u32>().unwrap_or_default();
    let spot = || {
        body.deserialize::<(i32, i32, u32)>()
            .ok()
            .map(|(x, y, _)| (x, y))
    };

    let reply = match member {
        "Contains" => Reply::Yes(spot().is_some_and(|spot| holds(at, spot))),

        "GetAccessibleAtPoint" => Reply::Object(
            spot()
                .and_then(|spot| deepest_at(*at, spot))
                .map_or_else(|| at.world.nowhere(), |found| at.object_of(found)),
        ),

        "GetExtents" => Reply::Extents(lies_in(at, coordinates())),

        "GetPosition" => {
            let (x, y, ..) = lies_in(at, coordinates());

            Reply::Pair(x, y)
        }

        "GetSize" => Reply::Pair(node.bounds.width, node.bounds.height),

        "GetLayer" => Reply::Count(if node.id == WINDOW_ITSELF {
            LAYER_OF_A_WINDOW
        } else {
            LAYER_OF_A_WIDGET
        }),

        "GetMDIZOrder" => Reply::Short(0),
        "GetAlpha" => Reply::Real(1.0),
        "GrabFocus" => return at.asked_if(node.acts.focus, Act::Focus),
        "ScrollTo" => return at.asked_if(node.acts.show, Act::Show),
        "ScrollToPoint" | "SetExtents" | "SetPosition" | "SetSize" => Reply::Yes(false),
        _ => return refused(Refused::NoSuchMethod),
    };

    told(reply)
}

fn action(at: &At<'_>, member: &str, message: &Message) -> Answered {
    let named = at.node().acts.named();
    let keys = &at.node().keys;
    let at_index = || {
        let index = message.body().deserialize::<i32>().ok()?;

        named.get(usize::try_from(index).ok()?)
    };
    let described = |name: &str| (name.to_owned(), String::new(), keys.clone());

    match member {
        "GetActions" => told(Reply::Actions(
            named.iter().map(|(name, _)| described(name)).collect(),
        )),

        "GetName" | "GetLocalizedName" => told(Reply::Words(
            at_index().map_or_else(String::new, |(name, _)| (*name).to_owned()),
        )),

        "GetDescription" => told(Reply::Words(String::new())),
        "GetKeyBinding" => told(Reply::Words(keys.clone())),

        "DoAction" => {
            at_index().map_or_else(|| told(Reply::Yes(false)), |(_, act)| at.asked(act.clone()))
        }

        _ => refused(Refused::NoSuchMethod),
    }
}

fn unit_of_a_granularity(granularity: u32) -> Unit {
    match granularity {
        0 => Unit::Letter,
        1 => Unit::Word,
        2 => Unit::Sentence,
        _ => Unit::Line,
    }
}

fn unit_of_a_boundary(boundary: u32) -> Unit {
    match boundary {
        0 => Unit::Letter,
        1 | 2 => Unit::Word,
        3 | 4 => Unit::Sentence,
        _ => Unit::Line,
    }
}

fn text(at: &At<'_>, member: &str, message: &Message) -> Answered {
    let node = at.node();
    let Some(written) = &node.written else {
        return refused(Refused::NoSuchInterface);
    };
    let pages = &*written.pages;
    let body = message.body();
    let byte = |letter: i32| {
        usize::try_from(letter).map_or_else(|_| pages.len(), |letter| pages.byte_of_letter(letter))
    };
    let letter = |byte: usize| counted(pages.letters_before(byte));

    let ranged = |range: Range<usize>| {
        Reply::Ranged(
            slice(pages, range.clone()),
            letter(range.start),
            letter(range.end),
        )
    };
    let number = || body.deserialize::<i32>().ok();
    let pair = || body.deserialize::<(i32, i32)>().ok();
    let selected = written.selected();
    let marked =
        |anchor: usize, caret: usize| at.asked_if(node.acts.mark, Act::Mark { anchor, caret });

    let reply = match member {
        "GetText" => {
            let Some((from, to)) = pair() else {
                return refused(Refused::BadArguments);
            };
            let from = byte(from.max(0));

            Reply::Words(slice(pages, from..byte(to).max(from)))
        }

        "GetStringAtOffset" | "GetTextAtOffset" | "GetTextBeforeOffset" | "GetTextAfterOffset" => {
            let Ok((offset, kind)) = body.deserialize::<(i32, u32)>() else {
                return refused(Refused::BadArguments);
            };
            let unit = if member == "GetStringAtOffset" {
                unit_of_a_granularity(kind)
            } else {
                unit_of_a_boundary(kind)
            };

            let around = |at| written.unit_around(at, unit);
            let here = around(byte(offset.max(0)));

            ranged(match member {
                "GetTextBeforeOffset" if here.start == 0 => 0..0,

                "GetTextBeforeOffset" => around(floor_to_a_letter(pages, here.start - 1)),

                "GetTextAfterOffset" if here.end >= pages.len() => pages.len()..pages.len(),
                "GetTextAfterOffset" => around(here.end),
                _ => here,
            })
        }

        "GetCharacterAtOffset" => {
            let from = number().map_or(pages.len(), |offset| byte(offset.max(0)));
            let found = slice(pages, unit_around(pages, from, Unit::Letter));

            Reply::Number(
                found
                    .chars()
                    .next()
                    .map_or(0, |found| u32::from(found).cast_signed()),
            )
        }

        "GetNSelections" => Reply::Number(i32::from(!selected.is_empty())),
        "GetSelection" => Reply::Pair(letter(selected.start), letter(selected.end)),

        "SetCaretOffset" => {
            let Some(offset) = number() else {
                return refused(Refused::BadArguments);
            };
            let caret = byte(offset.max(0));

            return marked(caret, caret);
        }

        "SetSelection" => {
            let Ok((_, from, to)) = body.deserialize::<(i32, i32, i32)>() else {
                return refused(Refused::BadArguments);
            };

            return marked(byte(from.max(0)), byte(to));
        }

        "AddSelection" => {
            let Some((from, to)) = pair() else {
                return refused(Refused::BadArguments);
            };

            return marked(byte(from.max(0)), byte(to));
        }

        "RemoveSelection" => return marked(written.caret, written.caret),

        "GetAttributes" | "GetAttributeRun" => Reply::Run(HashMap::new(), 0, letter(pages.len())),

        "GetAttributeValue" => Reply::Words(String::new()),
        "GetDefaultAttributes" | "GetDefaultAttributeSet" => Reply::Attributes(HashMap::new()),

        "GetCharacterExtents" => {
            let Ok((offset, coordinates)) = body.deserialize::<(i32, u32)>() else {
                return refused(Refused::BadArguments);
            };
            let from = byte(offset.max(0));
            let to = unit_around(pages, from, Unit::Letter).end;

            extents_of(at, written, from..to, coordinates)
        }

        "GetRangeExtents" => {
            let Ok((from, to, coordinates)) = body.deserialize::<(i32, i32, u32)>() else {
                return refused(Refused::BadArguments);
            };

            extents_of(at, written, byte(from.max(0))..byte(to), coordinates)
        }

        "GetOffsetAtPoint" => {
            let Ok((x, y, coordinates)) = body.deserialize::<(i32, i32, u32)>() else {
                return refused(Refused::BadArguments);
            };
            let (left, top, ..) = lies_in(at, coordinates);

            Reply::Number(
                written
                    .place_at((x - left) as f32, (y - top) as f32)
                    .map_or(-1, letter),
            )
        }

        "ScrollSubstringTo" | "ScrollSubstringToPoint" => Reply::Yes(false),
        _ => return refused(Refused::NoSuchMethod),
    };

    told(reply)
}

fn extents_of(at: &At<'_>, written: &Written, range: Range<usize>, coordinates: u32) -> Reply {
    let (left, top, width, height) = lies_in(at, coordinates);

    if written.seen.is_empty() {
        return Reply::Four(left, top, width, height);
    }

    written
        .extents_of(range)
        .map_or(Reply::Four(-1, -1, 0, 0), |found| {
            Reply::Four(left + found.x, top + found.y, found.width, found.height)
        })
}

fn editable(at: &At<'_>, member: &str, message: &Message) -> Answered {
    let Some(written) = &at.node().written else {
        return refused(Refused::NoSuchInterface);
    };
    let pages = &*written.pages;
    let body = message.body();
    let byte = |letter: i32| {
        usize::try_from(letter).map_or_else(|_| pages.len(), |letter| pages.byte_of_letter(letter))
    };
    let write = |over: Range<usize>, text: String| at.asked(Act::Write { over, text });

    match member {
        "SetTextContents" => body.deserialize::<String>().map_or_else(
            |_| refused(Refused::BadArguments),
            |text| write(0..pages.len(), text),
        ),

        "InsertText" => body.deserialize::<(i32, String, i32)>().map_or_else(
            |_| refused(Refused::BadArguments),
            |(place, mut text, length)| {
                let length = usize::try_from(length).unwrap_or(text.len());
                let place = byte(place.max(0));

                text.truncate(text.floor_char_boundary(length));
                write(place..place, text)
            },
        ),

        "DeleteText" => body.deserialize::<(i32, i32)>().map_or_else(
            |_| refused(Refused::BadArguments),
            |(from, to)| {
                let from = byte(from.max(0));

                write(from..byte(to).max(from), String::new())
            },
        ),

        "CutText" | "PasteText" => told(Reply::Yes(false)),
        "CopyText" => told(Reply::Nothing),
        _ => refused(Refused::NoSuchMethod),
    }
}

fn selection(at: &At<'_>, member: &str, message: &Message) -> Answered {
    let number = || message.body().deserialize::<i32>().ok();

    match member {
        "GetSelectedChild" => {
            let child = number().and_then(|index| at.selected().nth(usize::try_from(index).ok()?));

            told(Reply::Object(child.map_or_else(
                || at.world.nowhere(),
                |child| at.object_of(child),
            )))
        }

        "IsChildSelected" => told(Reply::Yes(
            number()
                .and_then(|index| at.child(index))
                .is_some_and(|child| child.node().states.has(State::Selected)),
        )),

        "SelectChild" => number().and_then(|index| at.child(index)).map_or_else(
            || told(Reply::Yes(false)),
            |child| child.asked_if(child.node().acts.press, Act::Press),
        ),

        "ClearSelection" | "DeselectChild" | "DeselectSelectedChild" | "SelectAll" => {
            told(Reply::Yes(false))
        }

        _ => refused(Refused::NoSuchMethod),
    }
}

fn image(at: &At<'_>, member: &str) -> Answered {
    let bounds = at.node().bounds;

    match member {
        "GetImageExtents" => told(Reply::Extents(lies_in(at, 0))),
        "GetImagePosition" => told(Reply::Pair(bounds.x, bounds.y)),
        "GetImageSize" => told(Reply::Pair(bounds.width, bounds.height)),
        _ => refused(Refused::NoSuchMethod),
    }
}

fn table(at: &At<'_>, member: &str, message: &Message) -> Answered {
    let Some(table) = &at.node().table else {
        return refused(Refused::NoSuchInterface);
    };
    let body = message.body();
    let table_id = at.node().id;
    let in_bounds = |row: i32, column: i32| -> Option<(usize, usize)> {
        let row = usize::try_from(row).ok()?;
        let column = usize::try_from(column).ok()?;

        (row < table.rows && column < table.columns).then_some((row, column))
    };
    let at_index = |index: i32| -> Option<(usize, usize)> {
        let index = usize::try_from(index).ok()?;

        if table.columns == 0 {
            return None;
        }

        let row = index / table.columns;
        let column = index % table.columns;

        (row < table.rows).then_some((row, column))
    };
    let header_of = |column: i32| -> Object {
        usize::try_from(column)
            .ok()
            .and_then(|column| table.headers.get(column).copied())
            .filter(|id| at.shown.held.contains_key(id))
            .map_or_else(|| at.world.nowhere(), |id| at.object_of(id))
    };

    let reply = match member {
        "GetAccessibleAt" => {
            let Ok((row, column)) = body.deserialize::<(i32, i32)>() else {
                return refused(Refused::BadArguments);
            };
            let object = in_bounds(row, column).map_or_else(
                || at.world.nowhere(),
                |(row, column)| {
                    if let Some(&drawn) = at.shown.table_cells.get(&(table_id, row, column)) {
                        at.object_of(drawn)
                    } else {
                        at.world
                            .object(Target::Cell(at.window, table_id, row, column))
                    }
                },
            );

            Reply::Object(object)
        }

        "GetIndexAt" => {
            let Ok((row, column)) = body.deserialize::<(i32, i32)>() else {
                return refused(Refused::BadArguments);
            };
            let index = in_bounds(row, column)
                .and_then(|(row, column)| row.checked_mul(table.columns)?.checked_add(column))
                .and_then(|index| i32::try_from(index).ok())
                .unwrap_or(-1);

            Reply::Number(index)
        }

        "GetRowAtIndex" => {
            let Ok(index) = body.deserialize::<i32>() else {
                return refused(Refused::BadArguments);
            };

            Reply::Number(at_index(index).map_or(-1, |(row, _)| counted(row)))
        }

        "GetColumnAtIndex" => {
            let Ok(index) = body.deserialize::<i32>() else {
                return refused(Refused::BadArguments);
            };

            Reply::Number(at_index(index).map_or(-1, |(_, column)| counted(column)))
        }

        "GetRowDescription" => {
            if body.deserialize::<i32>().is_err() {
                return refused(Refused::BadArguments);
            }

            Reply::Words(String::new())
        }

        "GetColumnDescription" => {
            let Ok(column) = body.deserialize::<i32>() else {
                return refused(Refused::BadArguments);
            };
            let name = usize::try_from(column)
                .ok()
                .and_then(|column| {
                    table
                        .headers
                        .get(column)
                        .and_then(|id| at.shown.held.get(id))
                        .map(|held| held.node.name.clone())
                        .or_else(|| table.header_names.get(column).cloned())
                })
                .unwrap_or_default();

            Reply::Words(name)
        }

        "GetRowExtentAt" | "GetColumnExtentAt" => {
            let Ok((row, column)) = body.deserialize::<(i32, i32)>() else {
                return refused(Refused::BadArguments);
            };

            Reply::Number(i32::from(in_bounds(row, column).is_some()))
        }

        "GetRowHeader" => {
            if body.deserialize::<i32>().is_err() {
                return refused(Refused::BadArguments);
            }

            Reply::Object(at.world.nowhere())
        }

        "GetColumnHeader" => {
            let Ok(column) = body.deserialize::<i32>() else {
                return refused(Refused::BadArguments);
            };

            Reply::Object(header_of(column))
        }

        "GetSelectedRows" => Reply::Numbers(
            table
                .selected_rows(MAX_SELECTED_ROWS)
                .into_iter()
                .map(counted)
                .collect(),
        ),

        "GetSelectedColumns" => Reply::Numbers(Vec::new()),

        "IsRowSelected" => {
            let Ok(row) = body.deserialize::<i32>() else {
                return refused(Refused::BadArguments);
            };
            let is_selected = usize::try_from(row)
                .ok()
                .is_some_and(|row| row < table.rows && table.is_row_selected(row));

            Reply::Yes(is_selected)
        }

        "IsColumnSelected" => {
            if body.deserialize::<i32>().is_err() {
                return refused(Refused::BadArguments);
            }

            Reply::Yes(false)
        }

        "IsSelected" => {
            let Ok((row, column)) = body.deserialize::<(i32, i32)>() else {
                return refused(Refused::BadArguments);
            };
            let is_selected =
                in_bounds(row, column).is_some_and(|(row, _)| table.is_row_selected(row));

            Reply::Yes(is_selected)
        }

        "AddRowSelection" => {
            let Ok(row) = body.deserialize::<i32>() else {
                return refused(Refused::BadArguments);
            };

            return usize::try_from(row)
                .ok()
                .filter(|row| *row < table.rows)
                .map_or_else(
                    || told(Reply::Yes(false)),
                    |row| at.asked(Act::AddRowSelection(row)),
                );
        }

        "RemoveRowSelection" => {
            let Ok(row) = body.deserialize::<i32>() else {
                return refused(Refused::BadArguments);
            };

            return usize::try_from(row)
                .ok()
                .filter(|row| *row < table.rows)
                .map_or_else(
                    || told(Reply::Yes(false)),
                    |row| at.asked(Act::RemoveRowSelection(row)),
                );
        }

        "AddColumnSelection" | "RemoveColumnSelection" => {
            if body.deserialize::<i32>().is_err() {
                return refused(Refused::BadArguments);
            }

            Reply::Yes(false)
        }

        "GetRowColumnExtentsAtIndex" => {
            let Ok(index) = body.deserialize::<i32>() else {
                return refused(Refused::BadArguments);
            };

            match at_index(index) {
                Some((row, column)) => Reply::TableExtents(
                    true,
                    counted(row),
                    counted(column),
                    1,
                    1,
                    table.is_row_selected(row),
                ),

                None => Reply::TableExtents(false, -1, -1, 0, 0, false),
            }
        }

        _ => return refused(Refused::NoSuchMethod),
    };

    told(reply)
}

fn column_headers_of_cell(at: &At<'_>, table_id: u64, column: usize) -> Vec<Object> {
    at.shown
        .held
        .get(&table_id)
        .and_then(|held| held.node.table.as_ref())
        .and_then(|table| table.headers.get(column).copied())
        .filter(|id| at.shown.held.contains_key(id))
        .map(|id| at.object_of(id))
        .into_iter()
        .collect()
}

fn table_cell(at: &At<'_>, member: &str) -> Answered {
    let Some(cell) = at.node().cell else {
        return refused(Refused::NoSuchInterface);
    };

    let reply = match member {
        "GetRowColumnSpan" => Reply::RowColumnSpan(
            true,
            counted(cell.row),
            counted(cell.column),
            counted(cell.row_span.max(1)),
            counted(cell.column_span.max(1)),
        ),

        "GetColumnHeaderCells" => {
            Reply::Objects(column_headers_of_cell(at, cell.table, cell.column))
        }

        "GetRowHeaderCells" => Reply::Objects(Vec::new()),
        _ => return refused(Refused::NoSuchMethod),
    };

    told(reply)
}

fn collection(at: &At<'_>, member: &str, message: &Message) -> Answered {
    let body = message.body();
    let collect =
        |rule: Rule, sortby: u32, count: i32, traverse: bool, pivot: Option<(u64, bool)>| {
            let limit = bounded_count(count);
            let mut candidates = descendants(at.shown, at.node().id, traverse);

            if let Some((pivot_id, is_before)) = pivot {
                if let Some(pos) = candidates.iter().position(|id| *id == pivot_id) {
                    if is_before {
                        candidates.truncate(pos);
                    } else {
                        candidates = candidates.split_off(pos + 1);
                    }
                } else {
                    candidates.clear();
                }
            }

            if is_reversed(sortby) {
                candidates.reverse();
            }

            let mut matched = Vec::new();

            for id in candidates {
                if matched.len() >= limit {
                    break;
                }

                let Some(child_held) = at.shown.held.get(&id) else {
                    continue;
                };
                let child_at = At {
                    held: child_held,
                    ..*at
                };
                let attrs = attributes(child_at.node());
                let ifaces = child_at.interfaces();

                if rule.matches(child_at.node(), &attrs, &ifaces) {
                    matched.push(at.object_of(id));
                }
            }

            told(Reply::Objects(matched))
        };

    match member {
        "GetMatches" => {
            let Ok((wire, sortby, count, traverse)) =
                body.deserialize::<(WireRule, u32, i32, bool)>()
            else {
                return refused(Refused::BadArguments);
            };
            let Some(rule) = Rule::parse(wire) else {
                return refused(Refused::BadArguments);
            };

            collect(rule, sortby, count, traverse, None)
        }

        "GetMatchesTo" => {
            let Ok((current, wire, sortby, _tree, _limit_scope, count, traverse)) =
                body.deserialize::<(OwnedObjectPath, WireRule, u32, u32, bool, i32, bool)>()
            else {
                return refused(Refused::BadArguments);
            };
            let Some(rule) = Rule::parse(wire) else {
                return refused(Refused::BadArguments);
            };
            let pivot = match Target::of(current.as_str()) {
                Some(Target::Node(window, id)) if window == at.window => id,
                _ => return told(Reply::Objects(Vec::new())),
            };

            collect(rule, sortby, count, traverse, Some((pivot, false)))
        }

        "GetMatchesFrom" => {
            let Ok((current, wire, sortby, _tree, count, traverse)) =
                body.deserialize::<(OwnedObjectPath, WireRule, u32, u32, i32, bool)>()
            else {
                return refused(Refused::BadArguments);
            };
            let Some(rule) = Rule::parse(wire) else {
                return refused(Refused::BadArguments);
            };
            let pivot = match Target::of(current.as_str()) {
                Some(Target::Node(window, id)) if window == at.window => id,
                _ => return told(Reply::Objects(Vec::new())),
            };

            collect(rule, sortby, count, traverse, Some((pivot, true)))
        }

        "GetActiveDescendant" => told(Reply::Object(at.world.nowhere())),
        _ => refused(Refused::NoSuchMethod),
    }
}

fn hyperlink(at: &At<'_>, member: &str, message: &Message) -> Answered {
    let Some(address) = &at.node().address else {
        return refused(Refused::NoSuchInterface);
    };

    match member {
        "GetObject" => {
            let Ok(index) = message.body().deserialize::<i32>() else {
                return refused(Refused::BadArguments);
            };

            told(Reply::Object(if index == 0 {
                at.object_of(at.node().id)
            } else {
                at.world.nowhere()
            }))
        }

        "GetURI" => {
            let Ok(index) = message.body().deserialize::<i32>() else {
                return refused(Refused::BadArguments);
            };

            told(Reply::Words(if index == 0 {
                address.clone()
            } else {
                String::new()
            }))
        }

        "IsValid" => told(Reply::Yes(true)),
        _ => refused(Refused::NoSuchMethod),
    }
}

fn virtual_cell_states(table: &TableInfo, row: usize, column: usize) -> States {
    let mut states = States::default()
        .with(State::Enabled)
        .with(State::Sensitive)
        .with(State::Visible)
        .with(State::Selectable)
        .with(State::Focusable)
        .with_if(table.is_row_selected(row), State::Selected);

    if column == 0
        && let Some(sheet) = &table.sheet
        && sheet.row_is_expandable(row)
    {
        let is_expanded = sheet.row_is_expanded(row);

        states = states
            .with(State::Expandable)
            .with_if(is_expanded, State::Expanded)
            .with_if(!is_expanded, State::Collapsed);
    }

    states
}

fn virtual_cell_name(table: &TableInfo, row: usize, column: usize) -> String {
    table
        .sheet
        .as_ref()
        .and_then(|sheet| sheet.cell_name(row, column))
        .unwrap_or_default()
}

fn virtual_cell_description(table: &TableInfo, row: usize, column: usize) -> String {
    table
        .sheet
        .as_ref()
        .and_then(|sheet| sheet.cell_description(row, column))
        .unwrap_or_default()
}

fn of_a_virtual_cell(
    table_at: &At<'_>,
    (row, column): (usize, usize),
    interface: Option<&str>,
    member: &str,
    message: &Message,
) -> Answered {
    let Some(table) = &table_at.node().table else {
        return refused(Refused::NoSuchObject);
    };

    if row >= table.rows || column >= table.columns {
        return refused(Refused::NoSuchObject);
    }

    let table_id = table_at.node().id;
    let interface = interface.unwrap_or(ACCESSIBLE);

    match interface {
        ACCESSIBLE => match member {
            "GetChildren" => told(Reply::Objects(Vec::new())),
            "GetChildAtIndex" => told(Reply::Object(table_at.world.nowhere())),

            "GetIndexInParent" => {
                let index = row
                    .checked_mul(table.columns)
                    .and_then(|base| base.checked_add(column))
                    .map_or(-1, counted);

                told(Reply::Number(index))
            }

            "GetRelationSet" => told(Reply::Relations(Vec::new())),
            "GetRole" => told(Reply::Count(Role::TableCell.number())),

            "GetRoleName" | "GetLocalizedRoleName" => {
                told(Reply::Words(Role::TableCell.name().to_owned()))
            }

            "GetState" => told(states_of(virtual_cell_states(table, row, column))),

            "GetAttributes" => {
                let mut map = HashMap::from([
                    ("rowindex".to_owned(), (row + 1).to_string()),
                    ("colindex".to_owned(), (column + 1).to_string()),
                ]);

                if let Some(level) = table.sheet.as_ref().and_then(|sheet| sheet.row_level(row)) {
                    map.insert("level".to_owned(), level.to_string());
                }

                told(Reply::Attributes(map))
            }

            "GetApplication" => told(Reply::Object(table_at.world.object(Target::Program))),

            "GetInterfaces" => told(Reply::Names(vec![
                ACCESSIBLE, COMPONENT, TABLE_CELL, ACTION,
            ])),

            _ => refused(Refused::NoSuchMethod),
        },

        TABLE_CELL => match member {
            "GetRowColumnSpan" => told(Reply::RowColumnSpan(
                true,
                counted(row),
                counted(column),
                1,
                1,
            )),

            "GetColumnHeaderCells" => told(Reply::Objects(column_headers_of_cell(
                table_at, table_id, column,
            ))),

            "GetRowHeaderCells" => told(Reply::Objects(Vec::new())),
            _ => refused(Refused::NoSuchMethod),
        },

        COMPONENT => match member {
            "Contains" => told(Reply::Yes(false)),
            "GetAccessibleAtPoint" => told(Reply::Object(table_at.world.nowhere())),
            "GetExtents" => told(Reply::Extents((0, 0, 0, 0))),
            "GetPosition" | "GetSize" => told(Reply::Pair(0, 0)),
            "GetLayer" => told(Reply::Count(3)),
            "GetMDIZOrder" => told(Reply::Short(0)),
            "GetAlpha" => told(Reply::Real(1.0)),
            "ScrollTo" => table_at.asked(Act::ScrollToRow(row)),
            "GrabFocus" => table_at.asked(Act::SelectRow(row)),
            "ScrollToPoint" | "SetExtents" | "SetPosition" | "SetSize" => told(Reply::Yes(false)),
            _ => refused(Refused::NoSuchMethod),
        },

        ACTION => match member {
            "GetActions" => told(Reply::Actions(vec![(
                "click".to_owned(),
                String::new(),
                String::new(),
            )])),

            "GetName" | "GetLocalizedName" => {
                let is_zero = message.body().deserialize::<i32>().ok() == Some(0);

                told(Reply::Words(if is_zero {
                    "click".to_owned()
                } else {
                    String::new()
                }))
            }

            "GetDescription" | "GetKeyBinding" => told(Reply::Words(String::new())),

            "DoAction" => {
                if message.body().deserialize::<i32>().ok() == Some(0) {
                    table_at.asked(Act::SelectRow(row))
                } else {
                    told(Reply::Yes(false))
                }
            }

            _ => refused(Refused::NoSuchMethod),
        },

        _ => refused(Refused::NoSuchInterface),
    }
}

fn property_of_a_virtual_cell(
    table_at: &At<'_>,
    (row, column): (usize, usize),
    interface: &str,
    name: &str,
) -> Option<Variant<'static>> {
    let table = table_at.node().table.as_ref()?;

    if row >= table.rows || column >= table.columns {
        return None;
    }

    let table_id = table_at.node().id;

    Some(match (interface, name) {
        (ACCESSIBLE, "Name") => Variant::from(virtual_cell_name(table, row, column)),
        (ACCESSIBLE, "Description") => Variant::from(virtual_cell_description(table, row, column)),
        (ACCESSIBLE, "HelpText") => Variant::from(String::new()),
        (ACCESSIBLE, "Parent") => variant_of(table_at.object_of(table_id)),
        (ACCESSIBLE, "ChildCount") => Variant::from(0_i32),
        (ACCESSIBLE, "Locale") => Variant::from(table_at.world.program.locale.clone()),
        (ACCESSIBLE, "AccessibleId") => Variant::from(format!("{table_id}:{row}:{column}")),
        (ACTION, "NActions") => Variant::from(1_i32),
        (TABLE_CELL, "version") => Variant::from(1_u32),
        (TABLE_CELL, "ColumnSpan" | "RowSpan") => Variant::from(1_i32),
        (TABLE_CELL, "Position") => Variant::from(Structure::from((counted(row), counted(column)))),
        (TABLE_CELL, "Table") => variant_of(table_at.object_of(table_id)),
        _ => return None,
    })
}

fn names_of(interface: &str) -> &'static [&'static str] {
    match interface {
        ACCESSIBLE => &[
            "Name",
            "Description",
            "Parent",
            "ChildCount",
            "Locale",
            "AccessibleId",
            "HelpText",
        ],
        APPLICATION => &["ToolkitName", "Version", "AtspiVersion", "Id"],
        ACTION => &["NActions"],
        VALUE => &[
            "MinimumValue",
            "MaximumValue",
            "MinimumIncrement",
            "CurrentValue",
            "Text",
        ],
        TEXT => &["CharacterCount", "CaretOffset"],
        SELECTION => &["NSelectedChildren"],
        IMAGE => &["ImageDescription", "ImageLocale"],
        TABLE => &[
            "version",
            "NRows",
            "NColumns",
            "Caption",
            "Summary",
            "NSelectedRows",
            "NSelectedColumns",
        ],
        TABLE_CELL => &["version", "ColumnSpan", "Position", "RowSpan", "Table"],
        COLLECTION => &["version"],
        HYPERLINK => &["version", "NAnchors", "StartIndex", "EndIndex"],
        _ => &[],
    }
}

fn property_of_the_program(world: &World, interface: &str, name: &str) -> Option<Variant<'static>> {
    Some(match (interface, name) {
        (ACCESSIBLE, "Name") => Variant::from(world.program.name.clone()),
        (ACCESSIBLE, "Description" | "AccessibleId" | "HelpText") => Variant::from(String::new()),
        (ACCESSIBLE, "Parent") => variant_of(world.desktop.clone()),
        (ACCESSIBLE, "ChildCount") => Variant::from(counted(world.windows.len())),
        (ACCESSIBLE, "Locale") => Variant::from(world.program.locale.clone()),
        (APPLICATION, "ToolkitName") => Variant::from(world.program.toolkit.clone()),
        (APPLICATION, "Version") => Variant::from(world.program.version.clone()),
        (APPLICATION, "AtspiVersion") => Variant::from("2.1".to_owned()),
        (APPLICATION, "Id") => Variant::from(world.number),
        _ => return None,
    })
}

fn property_of_a_node(at: &At<'_>, interface: &str, name: &str) -> Option<Variant<'static>> {
    let node = at.node();

    if !at.interfaces().contains(&interface) {
        return None;
    }

    Some(match (interface, name) {
        (ACCESSIBLE, "Name") => Variant::from(node.name.clone()),
        (ACCESSIBLE, "Description") => Variant::from(node.description.clone()),
        (ACCESSIBLE, "HelpText") => Variant::from(String::new()),
        (ACCESSIBLE, "Parent") => variant_of(at.parent()),
        (ACCESSIBLE, "ChildCount") => Variant::from(counted(at.held.children.len())),
        (ACCESSIBLE, "Locale") => Variant::from(at.world.program.locale.clone()),
        (ACCESSIBLE, "AccessibleId") => Variant::from(node.id.to_string()),
        (ACTION, "NActions") => Variant::from(counted(node.acts.named().len())),
        (VALUE, "MinimumValue") => Variant::from(node.amount.as_ref()?.least),
        (VALUE, "MaximumValue") => Variant::from(node.amount.as_ref()?.most),
        (VALUE, "MinimumIncrement") => Variant::from(node.amount.as_ref()?.step),
        (VALUE, "CurrentValue") => Variant::from(node.amount.as_ref()?.now),
        (VALUE, "Text") => Variant::from(node.amount.as_ref()?.told.clone()),

        (TEXT, "CharacterCount") => {
            let pages = &*node.written.as_ref()?.pages;

            Variant::from(counted(pages.letters_before(pages.len())))
        }

        (TEXT, "CaretOffset") => {
            let written = node.written.as_ref()?;

            Variant::from(counted(written.pages.letters_before(written.caret)))
        }

        (SELECTION, "NSelectedChildren") => Variant::from(counted(at.selected().count())),
        (IMAGE, "ImageDescription") => Variant::from(node.name.clone()),
        (IMAGE, "ImageLocale") => Variant::from(at.world.program.locale.clone()),
        (TABLE, "version") => Variant::from(1_u32),
        (TABLE, "NRows") => Variant::from(counted(node.table.as_ref()?.rows)),
        (TABLE, "NColumns") => Variant::from(counted(node.table.as_ref()?.columns)),
        (TABLE, "Caption" | "Summary") => variant_of(at.world.nowhere()),

        (TABLE, "NSelectedRows") => {
            Variant::from(counted(node.table.as_ref()?.selected_row_count()))
        }

        (TABLE, "NSelectedColumns") => Variant::from(0_i32),
        (TABLE_CELL, "version") => Variant::from(1_u32),
        (TABLE_CELL, "ColumnSpan") => Variant::from(counted(node.cell?.column_span.max(1))),
        (TABLE_CELL, "RowSpan") => Variant::from(counted(node.cell?.row_span.max(1))),

        (TABLE_CELL, "Position") => {
            let cell = node.cell?;

            Variant::from(Structure::from((counted(cell.row), counted(cell.column))))
        }

        (TABLE_CELL, "Table") => variant_of(at.object_of(node.cell?.table)),
        (COLLECTION, "version") => Variant::from(1_u32),
        (HYPERLINK, "version") => Variant::from(1_u32),
        (HYPERLINK, "NAnchors") => Variant::from(1_i32),
        (HYPERLINK, "StartIndex") => Variant::from(0_i32),
        (HYPERLINK, "EndIndex") => Variant::from(counted(node.name.chars().count())),
        _ => return None,
    })
}

fn properties(world: &mut World, target: Target, member: &str, message: &Message) -> Answered {
    let body = message.body();

    if member == "Set" {
        return set(world, target, message);
    }

    enum Found<'a> {
        Program,
        Node(At<'a>),
        VirtualCell(At<'a>, usize, usize),
    }

    let found = match target {
        Target::Program => Found::Program,
        Target::Node(window, node) => match world.at(window, node) {
            Some(at) => Found::Node(at),
            None => return refused(Refused::NoSuchObject),
        },
        Target::Cell(window, table, row, column) => match world.at(window, table) {
            Some(at)
                if at
                    .node()
                    .table
                    .as_ref()
                    .is_some_and(|table| row < table.rows && column < table.columns) =>
            {
                Found::VirtualCell(at, row, column)
            }

            _ => return refused(Refused::NoSuchObject),
        },
    };
    let property = |interface: &str, name: &str| match &found {
        Found::Program => property_of_the_program(world, interface, name),
        Found::Node(at) => property_of_a_node(at, interface, name),

        Found::VirtualCell(at, row, column) => {
            property_of_a_virtual_cell(at, (*row, *column), interface, name)
        }
    };

    match member {
        "Get" => {
            let Ok((interface, name)) = body.deserialize::<(&str, &str)>() else {
                return refused(Refused::BadArguments);
            };

            property(interface, name).map_or_else(
                || refused(Refused::NoSuchProperty),
                |value| told(Reply::Property(value)),
            )
        }

        "GetAll" => {
            let Ok(interface) = body.deserialize::<&str>() else {
                return refused(Refused::BadArguments);
            };

            told(Reply::Properties(
                names_of(interface)
                    .iter()
                    .filter_map(|name| Some((*name, property(interface, name)?)))
                    .collect(),
            ))
        }

        _ => refused(Refused::NoSuchMethod),
    }
}

fn set(world: &mut World, target: Target, message: &Message) -> Answered {
    let body = message.body();
    let Ok((interface, name, value)) = body.deserialize::<(&str, &str, Variant<'_>)>() else {
        return refused(Refused::BadArguments);
    };

    match (target, interface, name) {
        (Target::Program, APPLICATION, "Id") => match value.downcast_ref::<i32>() {
            Ok(number) => {
                world.number = number;
                told(Reply::Nothing)
            }

            Err(_) => refused(Refused::BadArguments),
        },

        (Target::Node(window, node), VALUE, "CurrentValue") => {
            let Some(at) = world.at(window, node) else {
                return refused(Refused::NoSuchObject);
            };
            let Some(amount) = at.node().amount.as_ref().filter(|_| at.node().acts.set) else {
                return refused(Refused::NoSuchProperty);
            };

            match value.downcast_ref::<f64>() {
                Ok(value) if value.is_finite() => Answered {
                    reply: Ok(Reply::Nothing),
                    ..at.asked(Act::Set(
                        value.clamp(amount.least, amount.most.max(amount.least)),
                    ))
                },

                _ => refused(Refused::BadArguments),
            }
        }

        _ => refused(Refused::NoSuchProperty),
    }
}
