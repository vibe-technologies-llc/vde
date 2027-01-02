use vde_core::Picture;
use vde_widgets::Size;

use crate::{
    element::{Element, Text, Tone},
    words,
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const PICTURE: f32 = 48.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct About {
    pub name: &'static str,
    pub sentence: &'static str,
    pub picture: Option<Picture>,
}

impl About {
    pub(crate) fn view<M: Clone + 'static>(&self) -> Element<M> {
        let named = Element::stacked(vec![
            Element::Text(Text {
                text: self.name.to_owned(),
                size: Size::Large,
                is_bold: true,
                tone: Tone::Plain,
            }),
            Element::Text(Text {
                text: words::version(VERSION),
                size: Size::Small,
                is_bold: false,
                tone: Tone::Faint,
            }),
        ]);
        let picture = self
            .picture
            .clone()
            .map(|picture| Element::Picture(picture, PICTURE));

        let facts = [
            (words::part_of(), "VDE"),
            (words::licence(), words::gnu_agpl()),
            (words::built_with(), "Rust, Vulkan, Wayland"),
        ]
        .map(|(name, value)| (name.to_owned(), value.to_owned()));

        Element::close(vec![
            Element::row(picture.into_iter().chain([named]).collect()),
            Element::gap(10.0),
            Element::prose(self.sentence, Tone::Plain),
            Element::gap(12.0),
            Element::Facts(facts.into()),
        ])
    }
}
