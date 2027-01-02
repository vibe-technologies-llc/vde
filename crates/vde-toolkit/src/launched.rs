use vde_core::{Edge, Picture};
use vde_widgets::Icon;

use crate::element::{Element, Menus, Shuffle, Turned};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reaches {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Joined {
    pub bar: Edge,
    pub reaches: Reaches,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StandsAt {
    #[default]
    ItsButton,
    TheStart,
    TheMiddle,
    TheEnd,
}

#[derive(Clone)]
pub enum Launched<M> {
    Leafed(Leafed<M>),
    Tile(AppTile<M>),
    Row(FoundRow<M>),
    Best(Best<M>),
    Evenly(Evenly<M>),
    Placed(Placed<M>),
    Field(Icon, String),
    Single(Element<M>),
    Nothing(Icon, String, String),
}

#[derive(Clone)]
pub struct Leafed<M> {
    pub side: Element<M>,
    pub page: Element<M>,
    pub menu: Option<Menus<M>>,
}

#[derive(Clone)]
pub struct AppTile<M> {
    pub name: String,
    pub icon: Icon,
    pub picture: Option<Picture>,
    pub means: Option<M>,
    pub menu: Option<Menus<M>>,
}

#[derive(Clone)]
pub struct FoundRow<M> {
    pub icon: Icon,
    pub picture: Option<Picture>,
    pub name: String,
    pub sought: Vec<String>,
    pub about: String,
    pub means: Option<M>,
    pub menu: Option<Menus<M>>,
}

#[derive(Clone)]
pub struct Best<M> {
    pub icon: Icon,
    pub picture: Option<Picture>,
    pub name: String,
    pub is_a_number: bool,
    pub about: String,
    pub key: String,
    pub actions: Vec<(Icon, String, M)>,
    pub means: Option<M>,
    pub menu: Option<Menus<M>>,
}

#[derive(Clone)]
pub struct Evenly<M> {
    pub most: usize,
    pub least: f32,
    pub gap: f32,
    pub all: Vec<Element<M>>,
}

#[derive(Clone)]
pub struct Placed<M> {
    pub key: String,
    pub name: String,
    pub group: &'static str,
    pub is_in_a_grid: bool,
    pub can_leave: bool,
    pub is_chosen: bool,
    pub carried: Option<Turned<M, Shuffle>>,
    pub menu: Option<Menus<M>>,
    pub inner: Element<M>,
}

impl Joined {
    pub const fn to(bar: Edge) -> Self {
        Self {
            bar,
            reaches: Reaches::only(bar),
        }
    }

    pub const fn touches(&self, edge: Edge) -> bool {
        let Reaches {
            left,
            right,
            top,
            bottom,
        } = self.reaches;

        match edge {
            Edge::Left => left,
            Edge::Right => right,
            Edge::Top => top,
            Edge::Bottom => bottom,
        }
    }
}

impl Reaches {
    pub const fn only(edge: Edge) -> Self {
        Self {
            left: matches!(edge, Edge::Left),
            right: matches!(edge, Edge::Right),
            top: matches!(edge, Edge::Top),
            bottom: matches!(edge, Edge::Bottom),
        }
    }
}

impl<M> From<Launched<M>> for Element<M> {
    fn from(launched: Launched<M>) -> Self {
        Self::Launched(Box::new(launched))
    }
}

impl<M> From<Placed<M>> for Element<M> {
    fn from(placed: Placed<M>) -> Self {
        Launched::Placed(placed).into()
    }
}

impl<M> Launched<M> {
    pub(crate) fn each_inner<'a>(&'a self, done: &mut dyn FnMut(&'a Element<M>)) {
        match self {
            Self::Leafed(leafed) => {
                done(&leafed.side);
                done(&leafed.page);
            }

            Self::Evenly(evenly) => evenly.all.iter().for_each(done),
            Self::Placed(placed) => done(&placed.inner),
            Self::Single(inner) => done(inner),
            Self::Tile(_) | Self::Row(_) | Self::Best(_) | Self::Field(..) | Self::Nothing(..) => {}
        }
    }

    pub(crate) fn name(&self) -> &str {
        match self {
            Self::Leafed(_) => "leafed",
            Self::Single(_) => "single",
            Self::Evenly(_) => "evenly",
            Self::Tile(tile) => &tile.name,
            Self::Row(row) => &row.name,
            Self::Best(best) => &best.name,
            Self::Placed(placed) => &placed.name,
            Self::Field(_, text) | Self::Nothing(_, text, _) => text,
        }
    }
}
