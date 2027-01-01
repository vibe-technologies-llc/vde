use std::{
    collections::{BTreeMap, HashMap},
    ops::Range,
};

use zbus::{Message, OwnedObjectPath, Structure, Variant};

use crate::{
    bus::Program,
    event::Target,
    node::{Act, Asked, Node, Role, State, States, Written},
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
pub const APPLICATION: &str = "org.a11y.atspi.Application";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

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
    Names(Vec<&'static str>),
    Attributes(HashMap<String, String>),
    Relations(Vec<(u32, Vec<Object>)>),
    Ranged(String, i32, i32),
    Run(HashMap<String, String>, i32, i32),
    Pair(i32, i32),
    Four(i32, i32, i32, i32),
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
        "GetRelationSet" => Reply::Relations(Vec::new()),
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

fn attributes(node: &Node) -> HashMap<String, String> {
    let place = node.place.map(|(position, size)| {
        [
            ("posinset", position.to_string()),
            ("setsize", size.to_string()),
        ]
    });
    let level = node.level.map(|level| ("level", level.to_string()));
    let keys = (!node.keys.is_empty()).then(|| ("keyshortcuts", node.keys.clone()));

    place
        .into_iter()
        .flatten()
        .chain(level)
        .chain(keys)
        .map(|(name, value)| (name.to_owned(), value))
        .collect()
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
        _ => return None,
    })
}

fn properties(world: &mut World, target: Target, member: &str, message: &Message) -> Answered {
    let body = message.body();

    if member == "Set" {
        return set(world, target, message);
    }

    let at = match target {
        Target::Program => None,
        Target::Node(window, node) => match world.at(window, node) {
            Some(at) => Some(at),
            None => return refused(Refused::NoSuchObject),
        },
    };
    let property = |interface: &str, name: &str| {
        at.as_ref().map_or_else(
            || property_of_the_program(world, interface, name),
            |at| property_of_a_node(at, interface, name),
        )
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
