use std::rc::Rc;

use vde_toolkit::{
    Area, Drawn, Element, Menus, Room, Text, Tone, Wide,
    document::{Encoding, Ending},
    widgets::{Icon, Size},
};

use super::{
    GO_TO,
    find::typing,
    menus,
    told::{encoding_named, ending_named},
};
use crate::{
    app::{Editor, Message, Sheet},
    words,
};

pub(super) fn of(editor: &Editor, sheet: &Sheet) -> Element<Message> {
    const TALL: f32 = 30.0;

    let selection = sheet.document.selection();
    let text = sheet.document.text();

    let is_found = editor
        .needle()
        .is_some_and(|needle| needle.is_at(text, selection.range()));
    let place = if selection.is_empty() || is_found {
        words::line_column(
            text.column_of(selection.range().start) + 1,
            text.line_of(selection.range().start) + 1,
        )
    } else {
        {
            let chosen = selection.range();

            words::chosen(text.count_of_letters(chosen.end) - text.count_of_letters(chosen.start))
        }
    };
    let place = Element::Quiet {
        text: place,
        means: None,
        is_small: true,
    }
    .raises(GO_TO)
    .told(words::go_to_a_line());

    let mut row = vec![place, Element::Spread];

    let (encoding, ending) = (sheet.format.encoding, sheet.document.ending());
    let written = menus::Written::of(editor, sheet);

    if encoding != (Encoding::Utf8 { has_a_mark: false }) {
        row.push(leading(
            words::encoding(),
            encoding_named(encoding),
            Rc::new(move || menus::encodings(encoding)),
        ));
    }

    if ending != Ending::Lf {
        row.push(leading(
            words::line_endings(),
            ending_named(ending),
            Rc::new(move || menus::endings(ending)),
        ));
    }

    row.push(leading(
        words::language(),
        sheet.language().shown(),
        Rc::new(move || menus::of_the_text(written)),
    ));

    Area {
        least: TALL,
        ..Area::of(
            "foot",
            Element::with_room(
                Room {
                    before: 8.0,
                    after: 6.0,
                    ..Room::default()
                },
                Element::apart(2, row),
            ),
        )
    }
    .into()
}

fn leading(about: &str, value: &str, menu: Menus<Message>) -> Element<Message> {
    const TALL: f32 = 24.0;
    const BESIDE: f32 = 8.0;
    const CARET: f32 = 11.0;

    let text = Element::Text(Text {
        text: value.to_owned(),
        size: Size::Small,
        tone: Tone::Faint,
        is_bold: false,
    });
    let caret = Element::Drawn(Drawn {
        wide: Some(CARET),
        tall: CARET,
        draw: Rc::new(|rect, on| {
            let (ink, behind) = (on.wear.faint, on.wear.ground);

            on.icon_within(rect, CARET, Icon::Down, ink, behind);
        }),
    });

    Area {
        wide: Wide::Snug,
        least: TALL,
        around: (BESIDE, 0.0),
        menu: Some(menu),
        told: Some(about.to_owned()),
        ..Area::of(
            format!("foot {about}"),
            Element::apart(6, vec![text, caret]),
        )
    }
    .into()
}

pub(super) fn leaf(editor: &Editor) -> Element<Message> {
    const FIELD: f32 = 180.0;

    let line = typing(
        format!("line-{}", editor.finding.number),
        &editor.typed_line,
        (None, words::line()),
        true,
        Message::Line,
        Message::GoThere,
    );

    Element::around(
        2.0,
        2.0,
        Element::close(vec![
            Element::row(vec![
                Element::at_most(FIELD, Element::Typing(line)),
                Element::main_button(words::go(), Message::GoThere),
            ]),
            Element::around(
                6.0,
                3.0,
                Element::Text(Text {
                    text: words::line_or_column().to_owned(),
                    size: Size::Small,
                    tone: Tone::Faint,
                    is_bold: false,
                }),
            ),
        ]),
    )
}
