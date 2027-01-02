use std::rc::Rc;

use vde_toolkit::{
    Area, Element, Quick, SecretTyping, Tone, Unlock, Wide,
    widgets::{Icon, Size},
};
use vde_vault::Trouble;

use crate::{
    app::{Keyring, Message, PASSWORD, Unlocking},
    parts::{
        View, button, centred, fixed, gap, icon, needs_heed, pictured, small, spring, stacked,
    },
    words,
};

const OWN_SIGN: f32 = 44.0;
const FIELD: f32 = 270.0;

fn in_the_middle(all: Vec<View>) -> View {
    Element::row(
        std::iter::once(Element::Spread)
            .chain(all)
            .chain([Element::Spread])
            .collect(),
    )
}

fn page(parts: Vec<View>) -> View {
    const HIGHER_THAN_THE_MIDDLE: f32 = 40.0;

    stacked(
        std::iter::once(spring())
            .chain(parts)
            .chain([spring(), gap(HIGHER_THAN_THE_MIDDLE)])
            .collect(),
    )
}

fn sign(picture: View) -> View {
    Element::middle(picture)
}

fn title(text: &str) -> View {
    centred(text, Size::Large, Tone::Plain, true)
}

fn said(text: impl Into<String>) -> View {
    centred(text, Size::Plain, Tone::Faint, false)
}

fn note(text: impl Into<String>) -> View {
    centred(text, Size::Small, Tone::Faint, false)
}

fn own_sign(app: &Keyring, side: f32) -> View {
    sign(pictured(app.large_icon.as_ref(), Icon::Key, side))
}

pub fn reaching() -> View {
    page(vec![said(words::reaching())])
}

pub fn unreachable() -> View {
    without_a_keeper(words::unreachable_title(), words::unreachable_about())
}

pub fn not_verified() -> View {
    without_a_keeper(words::not_verified_title(), words::not_verified_about())
}

fn without_a_keeper(named: &'static str, about: &'static str) -> View {
    page(vec![
        sign(icon(Icon::Trouble, 40.0, Tone::Faint)),
        gap(18.0),
        title(named),
        gap(3.0),
        said(about),
        gap(16.0),
        in_the_middle(vec![button(words::try_again(), Some(Message::TriesAgain))]),
    ])
}

fn unless_locks_are_off(app: &Keyring) -> Option<String> {
    let minutes = u64::from(app.settings.locks_after);

    match (app.settings.locks_with_the_screen, minutes) {
        (true, 0) => Some(words::locks_with_the_screen().to_owned()),
        (true, minutes) => Some(words::locks_both(minutes)),
        (false, 0) => None,
        (false, minutes) => Some(words::locks_after_rest(minutes)),
    }
}

pub fn locked(app: &Keyring, has_a_former_password: bool) -> View {
    let (heading, about, unless_typed) = if has_a_former_password {
        (
            words::former_title(),
            words::former_about(),
            words::former_password(),
        )
    } else {
        (
            words::locked_title(),
            words::locked_about(),
            words::password(),
        )
    };
    let wrong = match app.unlocking {
        Unlocking::NotThePassword => Some(words::not_the_password()),
        Unlocking::NotTheFormer => Some(words::not_the_former_password()),
        Unlocking::CannotCheck => Some(words::cannot_check()),
        Unlocking::Awaited | Unlocking::Checked => None,
    };

    let field = Element::Quick(Box::new(Quick::Unlock(Unlock {
        typing: SecretTyping {
            key: PASSWORD.to_owned(),
            text: app.password.clone(),
            unless_typed: unless_typed.to_owned(),
            icon: None,
            takes_the_keys: true,
            is_wide: true,
            is_hidden: true,
            typed: Rc::new(Message::PasswordTyped),
            entered: (app.unlocking != Unlocking::Checked).then_some(Message::Unlocks),
        },
        is_wrong: wrong.is_some(),
    })));
    let below = match (wrong, app.unlocking) {
        (Some(wrong), _) => {
            let words = Element::row(vec![
                icon(Icon::Trouble, 14.0, Tone::Danger),
                small(wrong, Tone::Danger),
            ]);

            in_the_middle(vec![
                Area {
                    wide: Wide::Snug,
                    ..Area::of("wrong", words)
                }
                .into(),
            ])
        }

        (None, Unlocking::Checked) => note(words::a_moment()),
        (None, _) if has_a_former_password => gap(1.0),
        (None, _) => note(unless_locks_are_off(app).unwrap_or_default()),
    };

    let mut all = vec![
        own_sign(app, OWN_SIGN),
        gap(18.0),
        title(heading),
        gap(3.0),
        said(about),
        gap(16.0),
        in_the_middle(vec![fixed("password-field", FIELD, field)]),
        gap(12.0),
        below,
    ];

    if has_a_former_password {
        all.extend([
            gap(14.0),
            in_the_middle(vec![button(
                words::start_a_new_keyring(),
                Some(Message::BeginsAnew),
            )]),
            gap(8.0),
            note(words::old_one_is_put_aside()),
        ]);
    }

    page(all)
}

pub fn will_not_open(trouble: Trouble) -> View {
    const AROUND_THE_STRIP: f32 = 16.0;

    let why = match trouble {
        Trouble::IsDamaged => words::will_not_open(),
        Trouble::IsOfANewerVersion => words::is_of_a_newer_version(),
        Trouble::IsNotReached => words::file_not_reached(),
    };
    let strip = needs_heed(
        "heed",
        why,
        Some(button(
            words::bring_back_a_copy(),
            Some(Message::AsksToBringBack),
        )),
    );

    stacked(vec![
        Element::around(AROUND_THE_STRIP, AROUND_THE_STRIP, strip),
        spring(),
        sign(icon(Icon::Key, 32.0, Tone::Faint)),
        gap(10.0),
        centred(words::nothing_to_show(), Size::Plain, Tone::Plain, true),
        gap(1.0),
        said(words::file_left_as_it_was()),
        spring(),
        gap(40.0),
    ])
}
