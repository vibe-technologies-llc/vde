use vde_core::{Edge, Picture};
use vde_widgets::{Icon, Size};

use crate::{
    element::{Element, Menus, Pen, Shuffle, Sign, Tone, Turned},
    launched::StandsAt,
    previews::Peek,
    quick::Square,
    soft_graph::{Kept, SoftGraph},
};

pub const THE_PARTS: &str = "parts of the bar";
pub const THE_ICONS: &str = "icons of the bar";
pub const THE_PROGRAMS: &str = "programs of the bar";

#[derive(Clone)]
pub struct Dock<M> {
    pub thick: f32,
    pub edge: Edge,
    pub parts: Vec<Docked<M>>,
}

#[derive(Clone)]
pub struct Model<M> {
    pub dock: Dock<M>,
    pub behind: Pen,
    pub floats: bool,
    pub shown_through: f32,
    pub leaf: Option<LeafOfAModel<M>>,
}

#[derive(Clone)]
pub struct LeafOfAModel<M> {
    pub view: Element<M>,
    pub wide: f32,
    pub tall: f32,
    pub stands: StandsAt,
    pub button: Option<String>,
}

#[derive(Clone)]
pub enum Docked<M> {
    Knob(Knob<M>),
    Desks(Box<Desktops<M>>),
    Parting,
    Program(Box<Tile<M>>),
    Space,
    Small(Box<Small<M>>),
    Music(Box<Music<M>>),
    Running(Box<Running<M>>),
    Half(Box<Half<M>>),
    Block(Box<Block<M>>),
}

#[derive(Clone)]
pub struct Block<M> {
    pub key: String,
    pub name: String,
    pub group: &'static str,
    pub stands_among: Option<&'static str>,
    pub inner: Vec<Docked<M>>,
    pub is_a_space: bool,
    pub is_coming: bool,
    pub is_chosen: bool,
    pub pressed: M,
    pub carried: Turned<M, Shuffle>,
}

#[derive(Clone)]
pub struct Knob<M> {
    pub icon: Icon,
    pub told: String,
    pub leaf: &'static str,
    pub menu: Option<Menus<M>>,
}

#[derive(Clone)]
pub struct Desktops<M> {
    pub all: Vec<DeskTile<M>>,
    pub are_maps: bool,
    pub menu: Option<Menus<M>>,
}

#[derive(Clone, Debug)]
pub struct DeskTile<M> {
    pub name: String,
    pub windows: Vec<OnAMap>,
    pub is_shown: bool,
    pub asks_to_be_seen: bool,
    pub means: M,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnAMap {
    pub left: f32,
    pub top: f32,
    pub wide: f32,
    pub tall: f32,
    pub is_active: bool,
}

#[derive(Clone)]
pub struct Tile<M> {
    pub key: String,
    pub name: String,
    pub title: String,
    pub shows_its_name: bool,
    pub icon: Icon,
    pub picture: Option<Picture>,
    pub windows: Vec<String>,
    pub is_chosen: bool,
    pub is_put_away: bool,
    pub is_beginning: bool,
    pub asks_to_be_seen: bool,
    pub is_hung: bool,
    pub count: Option<u32>,
    pub percent: Option<u8>,
    pub means: Option<M>,
    pub another: Option<M>,
    pub menu: Option<Menus<M>>,
    pub shuffled: Option<Turned<M, Shuffle>>,
    pub peek: Option<Peek<M>>,
}

#[derive(Clone)]
pub struct Small<M> {
    pub key: String,
    pub sign: Sign<M>,
    pub told: String,
    pub leaf: Option<&'static str>,
    pub order: Option<Ordered<M>>,
}

#[derive(Clone)]
pub enum Ordered<M> {
    Taken(Turned<M, Shuffle>),
    Apart(Turned<M, Shuffle>),
    Passed,
}

#[derive(Clone)]
pub struct Music<M> {
    pub cover: Option<Picture>,
    pub title: Option<String>,
    pub told: String,
    pub leaf: &'static str,
    pub buttons: Vec<Square<M>>,
    pub menu: Option<Menus<M>>,
    pub carried: Option<Turned<M, Shuffle>>,
}

#[derive(Clone)]
pub struct Running<M> {
    pub key: String,
    pub curve: Option<(SoftGraph, Kept)>,
    pub text: String,
    pub told: String,
    pub leaf: &'static str,
    pub menu: Option<Menus<M>>,
}

#[derive(Clone)]
pub struct Half<M> {
    pub key: String,
    pub leaf: &'static str,
    pub parts: Vec<Told<M>>,
    pub menu: Option<Menus<M>>,
}

#[derive(Clone)]
pub enum Told<M> {
    Sign(Sign<M>, String),
    Count {
        text: String,
        told: String,
        is_quiet: bool,
    },
    Lines(Box<Lines>),
    Carried(Box<CarriedSign<M>>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lines {
    pub all: Vec<(String, Tone)>,
    pub are_in_a_row: bool,
    pub size: Size,
    pub told: String,
}

#[derive(Clone)]
pub struct CarriedSign<M> {
    pub key: String,
    pub told: Told<M>,
    pub said: Turned<M, Shuffle>,
}

impl<M> From<Dock<M>> for Element<M> {
    fn from(dock: Dock<M>) -> Self {
        Self::Dock(Box::new(dock))
    }
}

impl<M> From<Model<M>> for Element<M> {
    fn from(model: Model<M>) -> Self {
        Self::Model(Box::new(model))
    }
}
