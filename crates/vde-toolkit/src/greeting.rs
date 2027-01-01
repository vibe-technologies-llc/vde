use vde_core::Picture;
use vde_widgets::Icon;

use crate::element::{Element, SecretTyping, Tone};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hangs {
    At(f32),
    Below(f32),
}

#[derive(Clone)]
pub struct Hung<M> {
    pub column: Vec<(Hangs, Element<M>)>,
    pub corner: Vec<Element<M>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Face {
    Picture(Picture),
    Letter(char),
}

#[derive(Clone)]
pub struct Guest<M> {
    pub face: Face,
    pub name: String,
    pub about: String,
    pub is_chosen: bool,
    pub means: M,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tried {
    #[default]
    NotYet,
    IsChecked,
    WasWrong,
    MustWait,
}

#[derive(Clone)]
pub struct PasswordPill<M> {
    pub typing: SecretTyping<M>,
    pub shows: M,
    pub tried: Tried,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    pub icon: Option<Icon>,
    pub picture: Option<Picture>,
    pub text: String,
    pub leads: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Word {
    pub icon: Option<Icon>,
    pub text: String,
    pub tone: Tone,
}

#[derive(Clone)]
pub enum Greeting<M> {
    Hung(Hung<M>),
    Face(Face, f32),
    Guest(Guest<M>),
    Password(PasswordPill<M>),
    Tag(Tag),
    Word(Word),
    Refusal(Icon, String, String),
    Arriving(&'static str, Element<M>),
}

impl<M> Greeting<M> {
    pub(crate) fn name(&self) -> &str {
        match self {
            Self::Hung(_) => "Hung",
            Self::Face(..) => "Face",
            Self::Guest(guest) => &guest.name,
            Self::Password(password) => &password.typing.key,
            Self::Tag(tag) => &tag.text,
            Self::Word(word) => &word.text,
            Self::Refusal(_, title, _) => title,
            Self::Arriving(name, _) => name,
        }
    }

    pub(crate) fn each_inner(&self, done: &mut impl FnMut(&Element<M>)) {
        match self {
            Self::Hung(hung) => hung
                .column
                .iter()
                .map(|(_, inner)| inner)
                .chain(&hung.corner)
                .for_each(done),

            Self::Arriving(_, inner) => done(inner),
            _ => {}
        }
    }
}

impl<M> From<Greeting<M>> for Element<M> {
    fn from(greeting: Greeting<M>) -> Self {
        Self::Greeting(Box::new(greeting))
    }
}
