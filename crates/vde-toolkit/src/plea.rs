use std::rc::Rc;

use vde_core::Picture;
use vde_widgets::{Icon, Rect};

use crate::element::{Button, Drawn, Element, Text, Tone};

#[derive(Clone, Debug)]
pub struct Plea<M> {
    pub icon: Icon,
    pub picture: Option<Picture>,
    pub title: String,
    pub about: Vec<String>,
    pub within: Vec<Element<M>>,
    pub denies: (String, M),
    pub also: Option<(String, M)>,
    pub grants: (String, Option<M>),
}

impl<M: Clone> From<Plea<M>> for Element<M> {
    fn from(plea: Plea<M>) -> Self {
        const ABOVE_THE_BUTTONS: f32 = 6.0;

        let head = Self::asked(plea.icon, plea.picture, plea.title, plea.about);
        let (denies, means) = plea.denies;

        let grants = Self::Button(Button {
            text: plea.grants.0,
            icon: None,
            is_main: true,
            means: plea.grants.1,
        });
        let buttons = Self::answers(
            [Self::button(denies, means)]
                .into_iter()
                .chain(plea.also.map(|(also, means)| Self::button(also, means)))
                .chain([grants])
                .collect(),
        );

        Self::column(
            [head]
                .into_iter()
                .chain(plea.within)
                .chain([Self::around(0.0, ABOVE_THE_BUTTONS, buttons)])
                .collect(),
        )
    }
}

impl<M> Element<M> {
    pub fn asked(icon: Icon, picture: Option<Picture>, title: String, about: Vec<String>) -> Self {
        const SIDE: f32 = 38.0;

        let sign = picture.map_or_else(
            || sign_of(icon, SIDE),
            |picture| Self::Picture(picture, SIDE),
        );
        let title = Self::Prose(Text {
            text: title,
            is_bold: true,
            ..Text::default()
        });
        let about = about
            .into_iter()
            .filter(|about| !about.is_empty())
            .map(|about| Self::prose(about, Tone::Faint));

        let told = Self::close(std::iter::once(title).chain(about).collect());

        Self::beside(vec![sign, told])
    }
}

fn sign_of<M>(icon: Icon, side: f32) -> Element<M> {
    const WITHIN: f32 = 20.0;

    Element::Drawn(Drawn {
        wide: Some(side),
        tall: side,
        draw: Rc::new(move |whole, on| {
            let (ink, ground) = (on.wear.accent, on.wear.lifted);
            let across = on.of(side);
            let round = Rect {
                height: across,
                width: across,
                ..whole
            };

            on.fill(round, ground, across / 2.0);
            on.icon_within(round, WITHIN, icon, ink, ground);
        }),
    })
}

#[cfg(test)]
mod tests {
    use vde_widgets::Icon;

    use super::Plea;
    use crate::element::Element;

    #[test]
    fn the_answers_to_a_question_stand_at_the_end_of_their_row() {
        let plea = Plea {
            icon: Icon::Shield,
            picture: None,
            title: "May it?".to_owned(),
            about: Vec::new(),
            within: Vec::new(),
            denies: ("No".to_owned(), 0),
            also: Some(("Always".to_owned(), 1)),
            grants: ("Once".to_owned(), Some(2)),
        };
        let shown = format!("{:?}", Element::from(plea));
        let places = ["Spread", "\"No\"", "\"Always\"", "\"Once\""].map(|part| shown.find(part));

        assert!(places.iter().all(Option::is_some), "{shown}");
        assert!(places.is_sorted(), "{shown}");
    }
}
