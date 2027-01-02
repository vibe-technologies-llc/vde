use std::rc::Rc;

use vde_toolkit::{Button, Element, Password, Quick, SecretTyping, Tone, widgets::Icon};
use vde_words::common;

use super::{
    PASSWORD_KEY, head, in_the_middle,
    pane::{Pane, main_foot},
    parts::{glyph, inset, title},
    stretched, toned,
};
use crate::{
    app::{Archive, ArchiveApp, LockedState, Message},
    words,
};

pub(super) fn pane(app: &ArchiveApp, locked: &LockedState) -> Pane {
    let mut body = vec![
        title(words::locked_title()),
        inset(toned(words::locked_about(), Tone::Faint)),
        Element::gap(12.0),
        inset(password(locked)),
    ];

    body.extend(what_is_said(app, locked).map(|(told, tone)| {
        inset(Element::with_room(
            vde_toolkit::Room {
                above: 10.0,
                ..vde_toolkit::Room::default()
            },
            Element::apart(
                7,
                vec![
                    glyph(Icon::Warning, tone),
                    stretched("what is wrong", super::small(told, tone)),
                ],
            ),
        ))
    }));

    Pane {
        key: "locked",
        body,
        foot: main_foot(unlock(locked)),
    }
}

pub(super) fn what_is_said(app: &ArchiveApp, locked: &LockedState) -> Option<(&'static str, Tone)> {
    if locked.is_wrong {
        Some((words::password_wrong(), Tone::Danger))
    } else {
        app.has_caps_lock
            .then(|| (common::caps_lock_is_on(), Tone::Warning))
    }
}

pub(super) fn page(app: &ArchiveApp, archive: &Archive) -> Element<Message> {
    Element::stacked(vec![
        head::of_the_archive(app, archive),
        in_the_middle(vec![Element::Hollow(
            Icon::Lock,
            words::locked_names_hidden().to_owned(),
            words::locked_names_hidden_about().to_owned(),
        )]),
    ])
}

pub(super) fn password(locked: &LockedState) -> Element<Message> {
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
        is_busy: locked.is_checked,
        show: Some(Message::TogglePasswordVisible),
    }))
}

pub(super) fn unlock(locked: &LockedState) -> Element<Message> {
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
