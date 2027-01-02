use vde_core::{Edge, Picture};
use vde_widgets::Icon;

use crate::{
    element::{Element, Menus, Shuffle, Sign, Tone, Turned},
    previews::Peek,
    quick::Square,
};

pub const THE_PARTS: &str = "parts of the bar";
pub const THE_ICONS: &str = "icons of the bar";

#[derive(Clone)]
pub struct Dock<M> {
    pub thick: f32,
    pub edge: Edge,
    pub parts: Vec<Docked<M>>,
}

#[derive(Clone)]
pub enum Docked<M> {
    Knob(Knob),
    Desks(Vec<DeskTile<M>>),
    Parting,
    Program(Box<Tile<M>>),
    Space,
    Small(Box<Small<M>>),
    Music(Box<Music<M>>),
    Halves(Vec<Half<M>>),
    Block(Box<Block<M>>),
}

#[derive(Clone)]
pub struct Block<M> {
    pub key: String,
    pub name: String,
    pub inner: Vec<Docked<M>>,
    pub is_a_space: bool,
    pub is_coming: bool,
    pub pressed: M,
    pub looked_at: Turned<M, bool>,
    pub cross: (M, String),
    pub carried: Turned<M, Shuffle>,
}

#[derive(Clone, Debug)]
pub struct Knob {
    pub icon: Icon,
    pub told: String,
    pub leaf: &'static str,
}

#[derive(Clone, Debug)]
pub struct DeskTile<M> {
    pub name: String,
    pub is_shown: bool,
    pub asks_to_be_seen: bool,
    pub means: M,
}

#[derive(Clone)]
pub struct Tile<M> {
    pub key: String,
    pub name: String,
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
    pub told: String,
    pub leaf: &'static str,
    pub buttons: Vec<Square<M>>,
    pub carried: Option<Turned<M, Shuffle>>,
}

#[derive(Clone)]
pub struct Half<M> {
    pub leaf: &'static str,
    pub parts: Vec<Told<M>>,
}

#[derive(Clone)]
pub enum Told<M> {
    Sign(Sign<M>, String),
    Count { text: String, is_quiet: bool },
    Lines(Vec<(String, Tone)>, String),
    Carried(Box<CarriedSign<M>>),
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
