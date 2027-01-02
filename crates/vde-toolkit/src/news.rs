use std::time::Instant;

use vde_core::{Edge, Picture};
use vde_widgets::{GrowsFrom, Icon};

use crate::element::{Element, Menus, Turned, Typing};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cut {
    #[default]
    Loose,
    Row,
    Kept,
}

#[derive(Clone)]
pub struct Pile<M> {
    pub lies: Lies,
    pub grows_from: GrowsFrom,
    pub all: Vec<Element<M>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lies {
    Start,
    Middle,
    #[default]
    End,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Weight {
    Filled,
    #[default]
    Plain,
    Bare,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Art {
    pub picture: Picture,
    pub is_wide: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Act<M> {
    pub text: String,
    pub icon: Option<Icon>,
    pub is_the_icon_alone: bool,
    pub weight: Weight,
    pub means: M,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Left {
    Runs { from: Instant, until: Instant },
    Rests(f32),
}

#[derive(Clone)]
pub struct Reply<M> {
    pub typing: Typing<M>,
    pub sent: Option<M>,
    pub began: M,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifting {
    Off,
    Taken,
    PutBack,
}

#[derive(Clone)]
pub struct Lift<M> {
    pub toward: Edge,
    pub told: String,
    pub said: Turned<M, Lifting>,
}

#[derive(Clone)]
pub struct News<M> {
    pub key: u64,
    pub cut: Cut,
    pub from: String,
    pub icon: Option<Picture>,
    pub symbol: Option<Icon>,
    pub is_urgent: bool,
    pub age: String,
    pub title: String,
    pub body: String,
    pub is_whole: bool,
    pub art: Option<Art>,
    pub share: Option<f32>,
    pub acts: Vec<Act<M>>,
    pub reply: Option<Reply<M>>,
    pub left: Option<Left>,
    pub under: usize,
    pub more: Option<String>,
    pub pressed: Option<M>,
    pub unfolds: Option<M>,
    pub dismissed: M,
    pub hovered: Option<Turned<M, bool>>,
    pub menu: Option<Menus<M>>,
    pub lift: Option<Lift<M>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Level<M> {
    pub key: u64,
    pub icon: Icon,
    pub name: String,
    pub percent: Option<u8>,
    pub is_off: bool,
    pub told: String,
    pub stops: Option<M>,
}

#[derive(Clone)]
pub struct Caption<M> {
    pub key: u64,
    pub is_a_card: bool,
    pub icon: Option<Picture>,
    pub name: String,
    pub count: usize,
    pub turn: Option<(String, Option<Icon>, M)>,
    pub is_silenced: bool,
    pub cleared: M,
    pub told: String,
    pub hovered: Option<Turned<M, bool>>,
}

impl<M> News<M> {
    pub fn of(key: u64, title: impl Into<String>, dismissed: M) -> Self {
        Self {
            key,
            cut: Cut::Loose,
            from: String::new(),
            icon: None,
            symbol: None,
            is_urgent: false,
            age: String::new(),
            title: title.into(),
            body: String::new(),
            is_whole: false,
            art: None,
            share: None,
            acts: Vec::new(),
            reply: None,
            left: None,
            under: 0,
            more: None,
            pressed: None,
            unfolds: None,
            dismissed,
            hovered: None,
            menu: None,
            lift: None,
        }
    }
}
