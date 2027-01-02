use vde_core::Picture;
use vde_widgets::Icon;

use crate::{
    element::{Element, SecretTyping, Tone},
    quick::Square,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hangs {
    At(f32),
    Below(f32),
}

#[derive(Clone)]
pub struct Hung<M> {
    pub column: Vec<(Hangs, Element<M>)>,
    pub before: Vec<Element<M>>,
    pub after: Vec<Element<M>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Face {
    Picture(Picture),
    Letters(String),
}

#[derive(Clone)]
pub struct Guest<M> {
    pub face: Face,
    pub name: String,
    pub about: String,
    pub is_beside_more: bool,
    pub is_chosen: bool,
    pub means: M,
}

#[derive(Clone)]
pub struct Offered<M> {
    pub icon: Icon,
    pub picture: Option<Picture>,
    pub name: String,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Song {
    pub cover: Option<Picture>,
    pub title: String,
    pub by: String,
}

#[derive(Clone)]
pub enum Greeting<M> {
    Hung(Hung<M>),
    Face(Face, f32),
    Guest(Guest<M>),
    Password(PasswordPill<M>),
    Name(SecretTyping<M>),
    Way(String, M),
    Bare(Vec<Square<M>>),
    Song(Song),
    Offered(Offered<M>),
    Tag(Tag),
    Word(Word),
    Refusal(Icon, String, String),
    Arriving(&'static str, Element<M>),
}

impl Face {
    pub fn of_a_name(name: &str) -> Self {
        let mut names = name.split_whitespace();
        let first_of = |name: &str| {
            name.chars()
                .next()
                .into_iter()
                .flat_map(char::to_uppercase)
                .next()
        };

        let first = names.next().and_then(first_of);
        let last = names.next_back().and_then(first_of);

        let letters: String = first.into_iter().chain(last).collect();

        Self::Letters(if letters.is_empty() {
            "?".to_owned()
        } else {
            letters
        })
    }
}

impl<M> Greeting<M> {
    pub(crate) fn name(&self) -> &str {
        match self {
            Self::Hung(_) => "Hung",
            Self::Face(..) => "Face",
            Self::Guest(guest) => &guest.name,
            Self::Password(password) => &password.typing.key,
            Self::Name(typing) => &typing.key,
            Self::Way(name, _) => name,
            Self::Bare(_) => "Bare",
            Self::Song(song) => &song.title,
            Self::Offered(offered) => &offered.name,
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
                .chain(&hung.before)
                .chain(&hung.after)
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

#[cfg(test)]
mod tests {
    use super::Face;

    #[test]
    fn somebody_without_a_picture_is_shown_by_the_first_letters_of_their_first_and_last_name() {
        for (name, letters) in [
            ("Mara Lind", "ML"),
            ("élodie", "É"),
            ("Helga Kristín Þórðardóttir", "HÞ"),
            ("  ", "?"),
        ] {
            assert_eq!(Face::of_a_name(name), Face::Letters(letters.to_owned()));
        }
    }
}
