use std::rc::Rc;

use vde_toolkit::{Button, Element, Tone, Typing, widgets::Icon};
use vde_words::common;

use super::DIALOG_FIELD_KEY;
use crate::{
    app::{Message, can_be_a_name},
    words,
};

pub fn new_folder_dialog(name: &str) -> Element<Message> {
    let valid = can_be_a_name(name.trim());
    let done = valid.then_some(Message::ConfirmNewFolder);

    Element::around(
        16.0,
        14.0,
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
        ]),
    )
}

pub fn rename_dialog(name: &str) -> Element<Message> {
    let valid = can_be_a_name(name.trim());
    let done = valid.then_some(Message::ConfirmRename);

    Element::around(
        16.0,
        14.0,
        Element::column(vec![
            Element::Typing(Typing {
                key: DIALOG_FIELD_KEY.to_owned(),
                text: name.to_owned(),
                unless_typed: common::name().to_owned(),
                icon: Some(Icon::Pencil),
                takes_the_keys: true,
                is_wide: true,
                selects: Some(name.len()),
                typed: Rc::new(Message::RenameTyped),
                entered: done.clone(),
            }),
            Element::gap(6.0),
            Element::answers(vec![
                Element::button(common::cancel(), Message::CancelDialog),
                Element::Button(Button {
                    text: common::rename().to_owned(),
                    icon: None,
                    is_main: true,
                    means: done,
                }),
            ]),
        ]),
    )
}

pub fn close_while_working_dialog() -> Element<Message> {
    Element::around(
        16.0,
        14.0,
        Element::column(vec![
            Element::prose(words::dialog_close_about(), Tone::Faint),
            Element::gap(8.0),
            Element::answers(vec![
                Element::button(common::not_now(), Message::CancelDialog),
                Element::button(words::dialog_stop_and_close(), Message::StopAndClose),
                Element::main_button(words::dialog_keep_going(), Message::KeepGoingBehind),
            ]),
        ]),
    )
}
