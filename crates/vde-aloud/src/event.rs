use crate::{
    node::Urgency,
    tree::{WINDOW_ITSELF, urgency_number},
};

pub const ROOT: &str = "/org/a11y/atspi/accessible/root";

const OBJECTS: &str = "/org/a11y/atspi/accessible";
const OBJECT_EVENTS: &str = "org.a11y.atspi.Event.Object";
const WINDOW_EVENTS: &str = "org.a11y.atspi.Event.Window";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Program,
    Node(u32, u64),
    Cell(u32, u64, usize, usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Object(&'static str),
    Window(&'static str),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Any {
    Nothing,
    Text(String),
    Number(f64),
    Object(Target),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub at: Target,
    pub kind: Kind,
    pub detail: String,
    pub first: i32,
    pub second: i32,
    pub any: Any,
}

impl Target {
    pub fn path(self) -> String {
        match self {
            Self::Program => ROOT.to_owned(),
            Self::Node(window, node) => format!("{OBJECTS}/{window}/{node}"),

            Self::Cell(window, table, row, column) => {
                format!("{OBJECTS}/{window}/{table}/cell/{row}/{column}")
            }
        }
    }

    pub fn of(path: &str) -> Option<Self> {
        if path == ROOT {
            return Some(Self::Program);
        }

        let rest = path.strip_prefix(OBJECTS)?.strip_prefix('/')?;
        let mut parts = rest.split('/');

        let window: u32 = parts.next()?.parse().ok()?;
        let node: u64 = parts.next()?.parse().ok()?;

        match parts.next() {
            None => Some(Self::Node(window, node)),

            Some("cell") => {
                let row: usize = parts.next()?.parse().ok()?;
                let column: usize = parts.next()?.parse().ok()?;

                parts
                    .next()
                    .is_none()
                    .then_some(Self::Cell(window, node, row, column))
            }

            Some(_) => None,
        }
    }
}

impl Kind {
    pub const fn interface(self) -> &'static str {
        match self {
            Self::Object(_) => OBJECT_EVENTS,
            Self::Window(_) => WINDOW_EVENTS,
        }
    }

    pub const fn member(self) -> &'static str {
        match self {
            Self::Object(member) | Self::Window(member) => member,
        }
    }
}

impl Event {
    pub fn object(
        at: Target,
        member: &'static str,
        detail: &str,
        (first, second): (i32, i32),
        any: Any,
    ) -> Self {
        Self {
            at,
            kind: Kind::Object(member),
            detail: detail.to_owned(),
            first,
            second,
            any,
        }
    }

    pub fn announcement(window: u32, words: String, urgency: Urgency) -> Self {
        Self::object(
            Target::Node(window, WINDOW_ITSELF),
            "Announcement",
            "",
            (urgency_number(urgency), 0),
            Any::Text(words),
        )
    }
}
