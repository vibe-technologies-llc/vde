use vde_config::TileSize;
use vde_core::Picture;
use vde_widgets::{Icon, Number};

use crate::{
    element::{Element, Menus, SecretTyping, Tone, Turned},
    soft_graph::{Kept, SoftGraph},
};

#[derive(Clone)]
pub struct Switch<M> {
    pub size: TileSize,
    pub icon: Icon,
    pub name: String,
    pub about: String,
    pub is_on: bool,
    pub is_working: bool,
    pub failed: Option<String>,
    pub means: Option<M>,
    pub deeper: Option<M>,
    pub menu: Option<Menus<M>>,
}

#[derive(Clone)]
pub enum Lead<M> {
    Press {
        icon: Icon,
        means: Option<M>,
        told: String,
    },
    Named {
        icon: Icon,
        picture: Option<Picture>,
        name: String,
        is_long: bool,
    },
}

#[derive(Clone)]
pub struct Slider<M> {
    pub key: String,
    pub lead: Lead<M>,
    pub number: Number,
    pub said: String,
    pub is_muted: bool,
    pub slid: Turned<M, f64>,
    pub end: Option<(Icon, M, String)>,
    pub keeps_room: bool,
}

#[derive(Clone)]
pub struct Seek<M> {
    pub gone: String,
    pub whole: String,
    pub share: f64,
    pub sought: Option<Turned<M, f64>>,
}

#[derive(Clone)]
pub enum Mark {
    Icon(Icon),
    IconIn(Icon, f32),
    Picture(Picture, f32),
}

#[derive(Clone)]
pub enum RowEnd<M> {
    Nothing,
    Icon(Icon),
    Told(String),
    Into { told: String, is_unfolded: bool },
    Charge(u8),
    Press(String, M),
    Play(M),
    Act { icon: Icon, told: String, means: M },
    Working,
    Curve(Box<(SoftGraph, Kept)>),
    Switch(bool, M),
    Turning(bool, M),
    More { at_rest: String, means: M },
}

#[derive(Clone)]
pub struct Row<M> {
    pub lead: Option<Mark>,
    pub name: String,
    pub about: String,
    pub about_tone: Tone,
    pub end: RowEnd<M>,
    pub is_chosen: bool,
    pub means: Option<M>,
    pub menu: Option<Menus<M>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub name: String,
    pub about: String,
    pub is_bold: bool,
}

#[derive(Clone)]
pub struct Title<M> {
    pub name: String,
    pub back: Option<M>,
    pub turned: Option<(bool, M)>,
    pub working: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Beside {
    Nothing,
    Told(String, Tone),
    Working,
}

#[derive(Clone)]
pub struct Chip<M> {
    pub icon: Option<Icon>,
    pub text: String,
    pub aside: String,
    pub after: Option<Icon>,
    pub is_flat: bool,
    pub tone: Tone,
    pub means: Option<M>,
}

#[derive(Clone)]
pub struct Square<M> {
    pub icon: Icon,
    pub means: Option<M>,
    pub told: String,
}

#[derive(Clone)]
pub struct Heed<M> {
    pub icon: Icon,
    pub text: String,
    pub press: Option<(String, M)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blank {
    pub icon: Icon,
    pub title: String,
    pub text: String,
}

#[derive(Clone)]
pub struct Password<M> {
    pub typing: SecretTyping<M>,
    pub is_wrong: bool,
    pub is_busy: bool,
    pub show: Option<M>,
}

#[derive(Clone)]
pub struct Unlock<M> {
    pub typing: SecretTyping<M>,
    pub is_wrong: bool,
}

#[derive(Clone)]
pub enum Quick<M> {
    Pairs(Vec<Element<M>>),
    Rounded(f32, Element<M>),
    Squares(f32, Vec<Square<M>>),
    Signs(Vec<Square<M>>),
    Named(Named),
    Boxed(Element<M>),
    Opened(Element<M>),
    Footed(Element<M>),
    Arriving(&'static str, usize, Element<M>),
    Switch(Switch<M>),
    Slider(Slider<M>),
    Seek(Seek<M>),
    Row(Row<M>),
    Title(Title<M>),
    Heading(String, Beside),
    Chip(Chip<M>),
    Heed(Heed<M>),
    Blank(Blank),
    Digits(String),
    Centred(String),
    Password(Password<M>),
    Unlock(Unlock<M>),
}

impl<M> Row<M> {
    pub fn of(icon: Icon, name: impl Into<String>) -> Self {
        Self {
            lead: Some(Mark::Icon(icon)),
            name: name.into(),
            about: String::new(),
            about_tone: Tone::Faint,
            end: RowEnd::Nothing,
            is_chosen: false,
            means: None,
            menu: None,
        }
    }
}

impl<M> Chip<M> {
    pub fn of(text: impl Into<String>, means: M) -> Self {
        Self {
            icon: None,
            text: text.into(),
            aside: String::new(),
            after: None,
            is_flat: false,
            tone: Tone::Plain,
            means: Some(means),
        }
    }
}

impl<M> Quick<M> {
    pub(crate) fn name(&self) -> &str {
        match self {
            Self::Pairs(_) => "Pairs",
            Self::Rounded(..) => "Rounded",
            Self::Squares(..) => "Squares",
            Self::Signs(_) => "Signs",
            Self::Named(_) => "Named",
            Self::Boxed(_) => "Boxed",
            Self::Opened(_) => "Opened",
            Self::Footed(_) => "Footed",
            Self::Arriving(name, ..) => name,
            Self::Switch(toggle) => &toggle.name,
            Self::Slider(level) => &level.key,
            Self::Seek(seek) => &seek.gone,
            Self::Row(row) => &row.name,
            Self::Title(title) => &title.name,
            Self::Heading(text, _) => text,
            Self::Chip(chip) => &chip.text,
            Self::Heed(heed) => &heed.text,
            Self::Blank(blank) => &blank.title,
            Self::Digits(digits) => digits,
            Self::Centred(text) => text,
            Self::Password(password) => &password.typing.key,
            Self::Unlock(unlock) => &unlock.typing.key,
        }
    }

    pub(crate) const fn page(&self) -> Option<&Element<M>> {
        match self {
            Self::Arriving(.., inner) => Some(inner),
            _ => None,
        }
    }

    pub(crate) fn each_inner(&self, done: &mut impl FnMut(&Element<M>)) {
        match self {
            Self::Pairs(all) => all.iter().for_each(done),

            Self::Rounded(_, inner)
            | Self::Boxed(inner)
            | Self::Opened(inner)
            | Self::Footed(inner)
            | Self::Arriving(.., inner) => done(inner),

            _ => {}
        }
    }
}

impl<M> From<Quick<M>> for Element<M> {
    fn from(quick: Quick<M>) -> Self {
        Self::Quick(Box::new(quick))
    }
}
