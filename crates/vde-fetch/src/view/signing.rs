use std::rc::Rc;

use vde_toolkit::{
    Dialog, Element, Password, Quick, SecretTyping, Text, Ticked, Tone, Typing, Way,
    widgets::{Icon, Size},
};
use vde_words::common;

use super::parts::{Segment, View, fill, fixed, main_button, pictured, segments, small};
use crate::{
    app::{FetchApp, Message, Of, Signing},
    fetches::name_in,
    words,
};

const USER: &str = "user";
const PASSWORD: &str = "password";

pub fn dialog(app: &FetchApp, signing: &Signing) -> Dialog<Message> {
    const WIDE: f32 = 520.0;
    const AS_TALL_AS_WHAT_IT_HOLDS: f32 = 0.0;
    const LEFT: f32 = 172.0;

    let body = Element::Several(
        Way::Beside,
        vec![
            fixed("asked for", LEFT * app.grown(), asked_for(app, signing)),
            fill("answers of the sign-in", fields(app, signing)),
        ],
    );
    let means = signing.is_filled().then_some(Message::SignsInNow);

    Dialog {
        title: words::sign_in().to_owned(),
        icon: Icon::Key,
        view: Element::column(vec![
            body,
            Element::gap(4.0),
            Element::answers(vec![
                Element::button(common::cancel(), Message::PutsAway),
                main_button(words::sign_in(), None, means),
            ]),
        ]),
        wide: WIDE * app.grown(),
        tall: AS_TALL_AS_WHAT_IT_HOLDS,
        closed: Message::PutsAway,
    }
}

fn asked_for(app: &FetchApp, signing: &Signing) -> View {
    const SIDE: u32 = 40;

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

    Element::stacked(vec![
        pictured(app.icon_at(&kind, SIDE), SIDE as f32),
        Element::gap(10.0),
        Element::Prose(Text {
            text: name,
            is_bold: true,
            ..Text::default()
        }),
        Element::gap(4.0),
        Element::Prose(Text {
            text: words::host_needs_sign_in(&signing.host),
            size: Size::Small,
            tone: Tone::Faint,
            is_bold: false,
        }),
    ])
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
            .map(|(name, browser)| Segment {
                sign: None,
                name,
                is_chosen: signing.browser == browser,
                means: Message::SignsInBy(browser),
            })
            .collect();

        all.push(segments("ways to sign in", ways, true));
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

    all.push(Element::tick(
        words::remember(),
        if signing.is_remembered {
            Ticked::Yes
        } else {
            Ticked::No
        },
        Message::TogglesRemember,
    ));
    Element::column(all)
}
