use std::rc::Rc;

use vde_toolkit::{
    Area, Drawn, Element, Ground, Room, Text, Tone, Wide, document::OneByte, widgets::Size,
};
use vde_words::common;

use super::told::region_of;
use crate::{
    app::{Editor, Message},
    disk::Foreign,
    words,
};

pub(super) fn page(editor: &Editor, foreign: &Foreign, chosen: OneByte) -> Element<Message> {
    const LIST: f32 = 320.0;

    let of_the_usual = (editor.own.share_of_the_text() as f32).max(1.0);
    let wide = if editor.is_narrow() {
        Wide::Stretched
    } else {
        Wide::Fixed(LIST * of_the_usual)
    };
    let head = Element::with_room(
        Room {
            before: 20.0,
            after: 20.0,
            above: 16.0,
            below: 14.0,
        },
        Element::stacked(vec![
            Element::Text(Text {
                text: words::choose_the_encoding().to_owned(),
                size: Size::Large,
                tone: Tone::Plain,
                is_bold: true,
            }),
            Element::gap(4.0),
            Element::prose(words::not_utf8_or_utf16_choose(), Tone::Faint),
        ]),
    );
    let list = Area {
        wide,
        is_from_the_top: true,
        ..Area::of("encodings", encodings(foreign, chosen))
    };
    let preview = Area {
        is_from_the_top: true,
        ..Area::of(
            "preview",
            Element::scrolled(
                "what it would read",
                Element::stacked(vec![
                    Element::gap(8.0),
                    Element::Text(Text {
                        text: words::how_it_would_read().to_owned(),
                        size: Size::Small,
                        tone: Tone::Faint,
                        is_bold: true,
                    }),
                    Element::gap(10.0),
                    Element::stacked(written(&foreign.would_read(chosen))),
                ]),
            ),
        )
    };

    let both = if editor.is_narrow() {
        Element::stacked(vec![
            list.into(),
            Element::gap(8.0),
            Element::around(10.0, 0.0, preview.into()),
        ])
    } else {
        Element::apart(20, vec![list.into(), rail(), preview.into()])
    };
    let answers = vec![
        Element::Spread,
        Element::Quiet {
            text: common::close().to_owned(),
            means: Some(Message::CloseTheTab),
            is_small: false,
        },
        Element::main_button(common::open(), Message::OpenInTheChosen),
    ];

    Element::stacked(vec![
        head,
        Element::with_room(
            Room {
                before: 12.0,
                after: 12.0,
                ..Room::default()
            },
            both,
        ),
        Area {
            ground: Ground::Foot,
            least: 50.0,
            around: (10.0, 0.0),
            ..Area::of("answers", Element::apart(8, answers))
        }
        .into(),
    ])
}

fn written(text: &str) -> Vec<Element<Message>> {
    text.lines()
        .map(|line| {
            Element::Prose(Text {
                text: line.to_owned(),
                size: Size::Fixed,
                tone: Tone::Plain,
                is_bold: false,
            })
        })
        .collect()
}

fn rail() -> Element<Message> {
    Element::Drawn(Drawn {
        wide: Some(1.0),
        tall: 1.0,
        draw: Rc::new(|rect, on| {
            let line = on.wear.line;

            on.fill(rect, line, 0.0);
        }),
    })
}

fn encodings(foreign: &Foreign, chosen: OneByte) -> Element<Message> {
    let others = OneByte::ALL
        .into_iter()
        .filter(|encoding| *encoding != foreign.guessed);
    let rows = [foreign.guessed]
        .into_iter()
        .chain(others)
        .map(|encoding| row(encoding, encoding == chosen, encoding == foreign.guessed))
        .collect();

    Element::with_one_mark("encodings", Element::stacked(rows))
}

fn row(encoding: OneByte, is_chosen: bool, is_guessed: bool) -> Element<Message> {
    const TALL: f32 = 34.0;

    let tone = if is_chosen { Tone::Accent } else { Tone::Faint };
    let mut row = vec![
        Element::toned(
            region_of(encoding),
            if is_chosen { Tone::Accent } else { Tone::Plain },
        ),
        Element::toned(encoding.name(), tone),
        Element::Spread,
    ];

    if is_guessed {
        row.push(Element::Text(Text {
            text: words::guessed().to_owned(),
            size: Size::Small,
            tone,
            is_bold: false,
        }));
    }

    Area {
        least: TALL,
        around: (10.0, 0.0),
        is_chosen,
        means: Some(Message::ChooseEncoding(encoding)),
        ..Area::of(
            format!("encoding {}", encoding.name()),
            Element::apart(12, row),
        )
    }
    .into()
}
