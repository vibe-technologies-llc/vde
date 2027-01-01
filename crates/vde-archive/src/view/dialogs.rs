use std::rc::Rc;

use vde_toolkit::{Button, Dialog, Element, Tone, Typing, widgets::Icon};
use vde_words::common;

use super::{DIALOG_FIELD_KEY, bold, picture_of};
use crate::{
    app::{ActiveDialog, ArchiveApp, Message, Properties, can_be_a_name},
    words,
};

pub fn dialog(app: &ArchiveApp, active: &ActiveDialog) -> Dialog<Message> {
    const AS_TALL_AS_WHAT_IT_HOLDS: f32 = 0.0;

    match active {
        ActiveDialog::NewFolder(name) => Dialog {
            title: words::dialog_new_folder().to_owned(),
            icon: Icon::Folder,
            view: new_folder(name),
            wide: 400.0,
            tall: AS_TALL_AS_WHAT_IT_HOLDS,
            closed: Message::CancelDialog,
        },

        ActiveDialog::Properties(properties) => Dialog {
            title: words::menu_properties().to_owned(),
            icon: Icon::Info,
            view: about(app, properties),
            wide: 420.0,
            tall: AS_TALL_AS_WHAT_IT_HOLDS,
            closed: Message::CancelDialog,
        },

        ActiveDialog::CloseWhileWorking(_) => Dialog {
            title: words::dialog_close_title().to_owned(),
            icon: Icon::Hourglass,
            view: close_while_working(),
            wide: 480.0,
            tall: AS_TALL_AS_WHAT_IT_HOLDS,
            closed: Message::CancelDialog,
        },
    }
}

fn new_folder(name: &str) -> Element<Message> {
    let done = can_be_a_name(name.trim()).then_some(Message::ConfirmNewFolder);

    Element::column(vec![
        Element::Typing(Typing {
            key: DIALOG_FIELD_KEY.to_owned(),
            text: name.to_owned(),
            unless_typed: words::dialog_new_folder().to_owned(),
            icon: Some(Icon::Folder),
            takes_the_keys: true,
            is_wide: true,
            selects: None,
            typed: Rc::new(Message::NewFolderTyped),
            entered: done.clone(),
        }),
        Element::gap(6.0),
        Element::answers(vec![
            Element::button(common::cancel(), Message::CancelDialog),
            Element::Button(Button {
                text: words::dialog_create().to_owned(),
                icon: None,
                is_main: true,
                means: done,
            }),
        ]),
    ])
}

fn about(app: &ArchiveApp, properties: &Properties) -> Element<Message> {
    const SIDE: u32 = 32;

    Element::column(vec![
        Element::row(vec![
            picture_of(app, &properties.icon, SIDE),
            bold(properties.name.as_str(), Tone::Plain),
        ]),
        Element::Facts(properties.facts.clone()),
        Element::answers(vec![Element::main_button(
            common::close(),
            Message::CancelDialog,
        )]),
    ])
}

fn close_while_working() -> Element<Message> {
    Element::column(vec![
        Element::prose(words::dialog_close_about(), Tone::Faint),
        Element::gap(8.0),
        Element::answers(vec![
            Element::button(common::not_now(), Message::CancelDialog),
            Element::button(words::dialog_stop_and_close(), Message::StopAndClose),
            Element::main_button(words::dialog_keep_going(), Message::KeepGoingBehind),
        ]),
    ])
}
