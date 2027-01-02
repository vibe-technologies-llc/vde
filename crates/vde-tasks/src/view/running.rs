use std::rc::Rc;

use vde_toolkit::{Button, Dialog, Element, Tone, Typing, widgets::Icon};
use vde_words::common;

use crate::{
    app::{Message, Tasks},
    words,
};

pub fn dialog(app: &Tasks) -> Option<Dialog<Message>> {
    const AS_TALL_AS_WHAT_IT_HOLDS: f32 = 0.0;

    let typed = app.runs.as_ref()?;
    let runs = (!typed.trim().is_empty()).then_some(Message::Runs);

    let view = Element::column(vec![
        Element::prose(words::run_about(), Tone::Faint),
        Element::Typing(Typing {
            key: "run".to_owned(),
            text: typed.clone(),
            unless_typed: words::run_field().to_owned(),
            icon: None,
            takes_the_keys: true,
            is_wide: true,
            selects: None,
            typed: Rc::new(Message::TypesWhatToRun),
            entered: runs.clone(),
        }),
        Element::gap(6.0),
        Element::answers(vec![
            Element::button(common::cancel(), Message::GivesUpRunning),
            Element::Button(Button {
                text: words::run().to_owned(),
                icon: None,
                is_main: true,
                means: runs,
            }),
        ]),
    ]);

    Some(Dialog {
        title: words::run_new_task().to_owned(),
        icon: Icon::Plus,
        view,
        wide: 420.0,
        tall: AS_TALL_AS_WHAT_IT_HOLDS,
        closed: Message::GivesUpRunning,
    })
}
