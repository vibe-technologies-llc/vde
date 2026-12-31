use std::rc::Rc;

use vde_toolkit::{Afloat, Element, Text, Tone, widgets::Size};
use vde_words::common;

use crate::{
    app::{Message, PreviewState},
    words,
    worker::PreviewContent,
};

pub(super) fn preview_overlay(preview: &PreviewState) -> Afloat<Message> {
    let body = if preview.loading {
        Element::around(
            0.0,
            24.0,
            Element::Waiting(1, words::preview_loading().to_owned()),
        )
    } else {
        match &preview.content {
            PreviewContent::Image(picture) => {
                Element::middle(Element::Picture(picture.clone(), 280.0))
            }

            PreviewContent::Text(text) => Element::no_taller_than(
                280.0,
                "archive-preview-text",
                Element::Prose(Text {
                    text: text.clone(),
                    size: Size::Code,
                    tone: Tone::Plain,
                    is_bold: false,
                }),
            ),
            PreviewContent::Unavailable => Element::around(
                0.0,
                20.0,
                Element::toned(words::preview_unavailable(), Tone::Faint),
            ),
        }
    };
    let content = Element::column(vec![
        Element::heading(&preview.name),
        body,
        Element::answers(vec![
            Element::button(common::close(), Message::ClosePreview),
            Element::main_button(
                words::preview_open(),
                Message::OpenEntry(preview.path.clone()),
            ),
        ]),
    ]);
    let card = Element::Floating(460.0, Box::new(Element::around(10.0, 10.0, content)));

    Afloat {
        place: Rc::new(|bounds, (width, height), _| {
            (
                bounds.x + (bounds.width - width).max(0.0) * 0.5,
                bounds.y + (bounds.height - height).max(0.0) * 0.5,
            )
        }),
        inner: card,
    }
}
