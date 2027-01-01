use std::rc::Rc;

use vde_toolkit::{
    Area, Button, Element, Ground, Password, Quick, Room, SecretTyping, Tone, widgets::Icon,
};

use super::{PASSWORD_KEY, bold, fixed, foot, nav, room, sign, small, snug, stretched};
use crate::{
    app::{Archive, ArchiveApp, LockedState, Message},
    words,
};

pub(super) fn strip(locked: &LockedState) -> Element<Message> {
    const FIELD: f32 = 210.0;
    const AROUND: (f32, f32) = (10.0, 10.0);

    let (told, tone) = if locked.is_wrong {
        (words::password_wrong(), Tone::Danger)
    } else {
        (words::locked_strip(), Tone::Warning)
    };

    let row = Element::joined(vec![
        snug("lock", sign(Icon::Lock, Tone::Warning)),
        room(6.0),
        stretched("why", bold(told, tone)),
        room(12.0),
        fixed("password", FIELD, password(locked)),
        room(12.0),
        snug("unlock", unlock(locked)),
    ]);
    let strip = Element::from(Area {
        ground: Ground::Warning,
        around: (8.0, 5.0),
        ..Area::of("archive locked", row)
    });

    Element::stacked(vec![
        Element::around(
            AROUND.0,
            0.0,
            Element::stacked(vec![Element::gap(AROUND.1), strip]),
        ),
        Element::gap(2.0),
    ])
}

pub(super) fn whole_page(app: &ArchiveApp, archive: &Archive) -> Element<Message> {
    const FIELD: f32 = 240.0;
    const ABOVE_THE_MIDDLE: f32 = 40.0;

    let Some(locked) = &archive.locked else {
        return Element::Spread;
    };
    let told = if locked.is_wrong {
        words::password_wrong()
    } else {
        ""
    };

    let asks = Element::stacked(vec![
        Element::joined(vec![
            fixed("password", FIELD, password(locked)),
            room(8.0),
            unlock(locked),
        ]),
        Element::with_room(
            Room {
                above: 5.0,
                ..Room::default()
            },
            small(told, Tone::Danger),
        ),
    ]);

    Element::stacked(vec![
        nav(app, archive),
        Element::Spread,
        Element::Hollow(
            Icon::Lock,
            words::locked_title().to_owned(),
            words::locked_names_hidden().to_owned(),
        ),
        Element::middle(asks),
        Element::gap(ABOVE_THE_MIDDLE),
        Element::Spread,
        foot::view(app, archive),
    ])
}

fn password(locked: &LockedState) -> Element<Message> {
    Element::from(Quick::Password(Password {
        typing: SecretTyping {
            key: PASSWORD_KEY.to_owned(),
            text: locked.typed.clone(),
            unless_typed: words::password_placeholder().to_owned(),
            icon: None,
            takes_the_keys: true,
            is_wide: true,
            is_hidden: !locked.shows,
            typed: Rc::new(Message::PasswordTyped),
            entered: can_unlock(locked).then_some(Message::Unlock),
        },
        is_wrong: locked.is_wrong,
        is_busy: false,
        show: Some(Message::TogglePasswordVisible),
    }))
}

fn unlock(locked: &LockedState) -> Element<Message> {
    Element::Button(Button {
        text: words::unlock().to_owned(),
        icon: None,
        is_main: true,
        means: can_unlock(locked).then_some(Message::Unlock),
    })
}

fn can_unlock(locked: &LockedState) -> bool {
    !locked.typed.is_empty() && !locked.is_checked
}
