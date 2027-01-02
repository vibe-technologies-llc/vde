use std::rc::Rc;

use vde_toolkit::{
    Answer, Answered, Dialog, Element, Password, Quick, SecretTyping, Tick, Ticked, Tone, Typing,
    widgets::Icon,
};
use vde_words::common;

use super::parts::{View, bold, choices, fill, pictured, small};
use crate::{
    app::{FetchApp, Message, Of, Signing},
    fetches::name_in,
    words,
};

const USER: &str = "user";
const PASSWORD: &str = "password";

pub fn dialog(app: &FetchApp, signing: &Signing) -> Dialog<Message> {
    const WIDE: f32 = 440.0;
    const AS_TALL_AS_WHAT_IT_HOLDS: f32 = 0.0;

    let means = signing.is_filled().then_some(Message::SignsInNow);
    let remembers = Tick {
        ticked: if signing.is_remembered {
            Ticked::Yes
        } else {
            Ticked::No
        },
        text: words::remember().to_owned(),
        means: Some(Message::TogglesRemember),
    };
    let answers = vec![
        Answer::quiet(common::cancel(), Message::PutsAway),
        Answer::main(words::sign_in(), means),
    ];

    Dialog {
        title: words::sign_in().to_owned(),
        icon: Icon::Key,
        view: Answered::by(
            Element::column(vec![asked_for(app, signing), fields(app, signing)]),
            answers,
        )
        .with_a_tick(signing.browser.is_none().then_some(remembers))
        .into(),
        wide: WIDE * app.grown(),
        tall: AS_TALL_AS_WHAT_IT_HOLDS,
        closed: Message::PutsAway,
    }
}

fn asked_for(app: &FetchApp, signing: &Signing) -> View {
    const SIDE: u32 = 32;

    let name = match &signing.of {
        Of::Download(number) => app
            .told
            .downloads
            .iter()
            .find(|download| download.number == *number)
            .map_or_else(String::new, |download| download.name.clone()),

        Of::Link(link) => name_in(link),
    };
    let kind = app.kind_of(&name, false);

    Element::apart(
        14,
        vec![
            pictured(app.icon_at(&kind, SIDE), SIDE as f32),
            fill(
                "asked for",
                Element::stacked(vec![
                    bold(name),
                    small(words::host_needs_sign_in(&signing.host), Tone::Faint),
                ]),
            ),
        ],
    )
}

fn fields(app: &FetchApp, signing: &Signing) -> View {
    let browsers = app.behind.browsers();
    let mut all = Vec::new();

    if !browsers.is_empty() {
        let ways = [(words::password().to_owned(), None)].into_iter().chain(
            browsers
                .iter()
                .map(|browser| (words::cookies_from(browser), Some(browser.clone()))),
        );
        let ways = ways
            .map(|(name, browser)| {
                (
                    name,
                    signing.browser == browser,
                    Message::SignsInBy(browser),
                )
            })
            .collect();

        all.push(choices(ways));
    }

    if let Some(browser) = &signing.browser {
        all.push(Element::prose(words::cookies_about(browser), Tone::Faint));
        return Element::column(all);
    }

    all.extend([
        Element::Typing(Typing {
            key: USER.to_owned(),
            text: signing.user.clone(),
            unless_typed: words::user_name().to_owned(),
            icon: None,
            takes_the_keys: true,
            is_wide: true,
            selects: None,
            typed: Rc::new(Message::UserTyped),
            entered: signing.is_filled().then_some(Message::SignsInNow),
        }),
        Element::from(Quick::Password(Password {
            typing: SecretTyping {
                key: PASSWORD.to_owned(),
                text: signing.password.clone(),
                unless_typed: words::password().to_owned(),
                icon: None,
                takes_the_keys: false,
                is_wide: true,
                is_hidden: !signing.shows,
                typed: Rc::new(Message::PasswordTyped),
                entered: signing.is_filled().then_some(Message::SignsInNow),
            },
            is_wrong: signing.is_wrong,
            is_busy: false,
            show: Some(Message::TogglesPassword),
        })),
    ]);

    if signing.is_wrong {
        all.push(small(words::wrong_password(), Tone::Danger));
    }

    Element::column(all)
}
