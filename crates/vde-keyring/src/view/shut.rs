use std::rc::Rc;

use vde_toolkit::{
    Area, Element, Quick, SecretTyping, Tone, Unlock, Wide,
    widgets::{Icon, Size},
};
use vde_vault::Trouble;

use crate::{
    app::{Keyring, Message, PASSWORD, Unlocking, name_of},
    parts::{
        View, button, centred, fixed, gap, icon, needs_heed, padded, pictured, signed_button, small,
    },
    view::heeds,
    words,
};

const OWN_SIGN: f32 = 64.0;
const SMALLER_OWN_SIGN: f32 = 56.0;
const FIELD: f32 = 300.0;

fn in_the_middle(all: Vec<View>) -> View {
    Element::row(
        std::iter::once(Element::Spread)
            .chain(all)
            .chain([Element::Spread])
            .collect(),
    )
}

fn page(parts: Vec<View>) -> View {
    Element::column(
        std::iter::once(Element::Spread)
            .chain(parts)
            .chain([Element::Spread])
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
        title(named),
        said(about),
        gap(4.0),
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
        gap(4.0),
        title(heading),
        said(about),
        gap(4.0),
        in_the_middle(vec![fixed("password-field", FIELD, field)]),
        below,
    ];

    if has_a_former_password {
        all.extend([
            gap(4.0),
            in_the_middle(vec![button(
                words::start_a_new_keyring(),
                Some(Message::BeginsAnew),
            )]),
            note(words::old_one_is_put_aside()),
        ]);
    }

    page(all)
}

pub fn nothing_kept(app: &Keyring) -> View {
    let state = if app.settings.locks_with_the_screen {
        words::open_and_locks_with_the_screen()
    } else {
        words::open_now()
    };

    let mut ways = vec![signed_button(
        Icon::Upload,
        words::bring_back_a_copy_button(),
        Message::AsksToBringBack,
        false,
    )];

    ways.extend(app.others_that_keep().into_iter().map(|desktop| {
        signed_button(
            Icon::Key,
            words::bring_over_from(name_of(desktop)),
            Message::AsksToBringOver(desktop),
            false,
        )
    }));

    let middle = vec![
        own_sign(app, SMALLER_OWN_SIGN),
        gap(4.0),
        title(words::nothing_kept_title()),
        said(words::nothing_kept_about()),
        gap(4.0),
        in_the_middle(ways),
        note(state),
    ];
    let heeds = heeds(app);

    if heeds.is_empty() {
        return page(middle);
    }

    Element::column(
        heeds
            .into_iter()
            .chain([Element::Spread])
            .chain(middle)
            .chain([Element::Spread])
            .collect(),
    )
}

pub fn will_not_open(trouble: Trouble) -> View {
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

    Element::column(vec![
        padded("heed-around", (0.0, 0.0), 0.0, strip),
        Element::Spread,
        Element::row(vec![
            Element::Spread,
            icon(Icon::Key, 32.0, Tone::Faint),
            Element::Spread,
        ]),
        gap(4.0),
        centred(words::nothing_to_show(), Size::Plain, Tone::Plain, true),
        note(words::file_left_as_it_was()),
        Element::Spread,
    ])
}
