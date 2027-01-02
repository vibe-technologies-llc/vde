use vde_core::{Modifiers, Picture};
use vde_toolkit::{
    Element, Emblem, Input, Offer, Offers, OnTheFoot, Password, Quick, SecretTyping, widgets::Icon,
};
use vde_words::common;

pub fn emblem_of(picture: Option<Picture>, otherwise: Icon) -> Emblem {
    picture.map_or(Emblem::Sign(otherwise), Emblem::Picture)
}

pub fn password<M>(
    typing: SecretTyping<M>,
    (is_wrong, is_busy): (bool, bool),
    show: impl Into<Option<M>>,
) -> Element<M> {
    Quick::Password(Password {
        typing: SecretTyping {
            icon: None,
            ..typing
        },
        is_wrong,
        is_busy,
        show: show.into(),
    })
    .into()
}

pub fn caps_lock<M>(is_on: bool) -> Option<Element<M>> {
    is_on.then(|| Element::warned(common::caps_lock_is_on()))
}

pub fn caps_lock_turned(input: Input<'_>, was_on: bool) -> Option<bool> {
    let Input::Held(held) = input else {
        return None;
    };
    let is_on = held.has(Modifiers::CAPS_LOCK);

    (is_on != was_on).then_some(is_on)
}

pub fn how_long<M>(all: Vec<(&str, M)>, chosen: Option<usize>) -> OnTheFoot<M> {
    OnTheFoot::Offers(Offers {
        all: all
            .into_iter()
            .map(|(text, means)| Offer {
                text: text.to_owned(),
                picture: None,
                means,
            })
            .collect(),
        chosen,
        unless_chosen: String::new(),
    })
}
