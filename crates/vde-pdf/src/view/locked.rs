use std::rc::Rc;

use vde_paged::Trouble;
use vde_toolkit::{
    Area, Button, Element, Password, Quick, Room, SecretTyping, Text, Tone, Wide,
    widgets::{Icon, Size},
};
use vde_words::common;

use crate::{app::Message, paper::Paper, words};

const PASSWORD: &str = "password";

pub fn trouble_told(trouble: &Trouble) -> String {
    match trouble {
        Trouble::Damaged => words::damaged().to_owned(),
        Trouble::LockedInAnUnknownWay => words::locked_in_an_unknown_way().to_owned(),
        Trouble::TooLarge { most, .. } => words::too_large(most >> 20),
        Trouble::WithoutPages => words::without_pages().to_owned(),
        Trouble::Broke => words::stopped_working().to_owned(),
    }
}

pub fn refused(paper: &Paper, why: String) -> Element<Message> {
    const ABOVE_THE_MIDDLE: f32 = 40.0;

    Element::stacked(vec![
        Element::Spread,
        Element::Hollow(Icon::Trouble, words::cannot_be_opened(&paper.name), why),
        Element::middle(Element::row(vec![
            Element::button(common::close(), Message::CloseTheTab),
            Element::button(words::try_again(), Message::Again),
        ])),
        Element::gap(ABOVE_THE_MIDDLE),
        Element::Spread,
    ])
}

pub fn password(paper: &Paper, was_wrong: bool, is_tried: bool, shows: bool) -> Element<Message> {
    const FIELD: f32 = 240.0;
    const ABOVE_THE_MIDDLE: f32 = 60.0;
    const ABOVE_WHAT_WENT_WRONG: f32 = 5.0;

    let can_unlock = !paper.typed.is_empty() && !is_tried;
    let unlocks = || can_unlock.then_some(Message::Unlock);

    let field = Element::from(Quick::Password(Password {
        typing: SecretTyping {
            key: PASSWORD.to_owned(),
            text: paper.typed.clone(),
            unless_typed: words::password().to_owned(),
            icon: None,
            takes_the_keys: true,
            is_wide: true,
            is_hidden: !shows,
            typed: Rc::new(Message::Password),
            entered: unlocks(),
        },
        is_wrong: was_wrong,
        is_busy: is_tried,
        show: Some(Message::ShowThePassword),
    }));
    let told = if was_wrong {
        words::wrong_password()
    } else {
        ""
    };

    let asks = Element::stacked(vec![
        Element::joined(vec![
            Element::from(Area {
                wide: Wide::Fixed(FIELD),
                ..Area::of(PASSWORD, field)
            }),
            Element::blank(8.0, 1.0),
            Element::Button(Button {
                text: words::unlock().to_owned(),
                icon: None,
                is_main: true,
                means: unlocks(),
            }),
        ]),
        Element::with_room(
            Room {
                above: ABOVE_WHAT_WENT_WRONG,
                ..Room::default()
            },
            Element::Text(Text {
                text: told.to_owned(),
                size: Size::Small,
                tone: Tone::Danger,
                is_bold: false,
            }),
        ),
    ]);

    Element::stacked(vec![
        Element::Spread,
        Element::Hollow(
            Icon::Lock,
            words::locked().to_owned(),
            words::locked_about().to_owned(),
        ),
        Element::middle(asks),
        Element::gap(ABOVE_THE_MIDDLE),
        Element::Spread,
    ])
}
