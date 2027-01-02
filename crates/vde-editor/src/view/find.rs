use std::rc::Rc;

use vde_toolkit::{
    Area, Element, Ground, Room, Text, Toggle, Tone, Typing, Wide,
    page_head::Quiet,
    widgets::{Icon, Size},
};
use vde_words::common;

use crate::{
    app::{Editor, Message},
    words,
};

const SIGN: f32 = 30.0;

pub(super) fn typing(
    key: String,
    text: &str,
    (icon, unless_typed): (Option<Icon>, &str),
    takes_the_keys: bool,
    typed: fn(String) -> Message,
    entered: Message,
) -> Typing<Message> {
    Typing {
        key,
        text: text.to_owned(),
        unless_typed: unless_typed.to_owned(),
        icon,
        takes_the_keys,
        is_wide: true,
        selects: Some(text.len()),
        typed: Rc::new(typed),
        entered: Some(entered),
    }
}

fn tally_of(editor: &Editor) -> String {
    let finding = &editor.finding;

    match finding.tally {
        _ if finding.sought.is_empty() => String::new(),
        None => "…".to_owned(),
        Some(tally) if tally.count == 0 => words::not_found().to_owned(),
        Some(tally) => match tally.place {
            Some(place) => words::place_of(tally.count, place),
            None => words::found(tally.count),
        },
    }
}

pub(super) fn strip(editor: &Editor, replaces: bool) -> Element<Message> {
    const BESIDE: f32 = 8.0;
    const ABOVE: f32 = 7.0;
    const LEAST: f32 = 44.0;
    const BETWEEN: f32 = 8.0;
    const ALONE: f32 = 300.0;
    const ALONE_WHILE_NARROW: f32 = 250.0;
    const BESIDE_ANOTHER: f32 = 246.0;
    const WITH: f32 = 178.0;

    let is_in_two_rows = replaces && editor.is_tight();
    let is_in_one_row = replaces && !is_in_two_rows;
    let field = if is_in_one_row {
        BESIDE_ANOTHER
    } else if editor.is_narrow() {
        ALONE_WHILE_NARROW
    } else {
        ALONE
    };
    let turn = if replaces { Icon::Down } else { Icon::Right };

    let mut row = vec![
        sign(
            "unfold",
            turn,
            words::replace(),
            Message::Replaces(!replaces),
        ),
        Element::at_most(field, sought(editor)),
    ];

    if is_in_one_row {
        row.push(Element::at_most(WITH, replacement(editor)));
        row.extend(replacing());
        row.push(Element::Spread);
    }

    row.extend([
        counted(editor),
        sign(
            "find the one before",
            Icon::Above,
            words::the_one_before(),
            Message::FindPrevious,
        ),
        sign(
            "find the next one",
            Icon::Below,
            words::the_next_one(),
            Message::FindNext,
        ),
    ]);

    if !is_in_one_row {
        row.push(Element::Spread);
    }

    row.push(sign(
        "stop finding",
        Icon::Close,
        common::close(),
        Message::Dismiss,
    ));

    let inner = if is_in_two_rows {
        let second = [
            Element::blank(SIGN, 1.0),
            Element::at_most(field, replacement(editor)),
        ]
        .into_iter()
        .chain(replacing())
        .chain([Element::Spread])
        .collect();

        Element::stacked(vec![
            Element::apart(4, row),
            Element::gap(BETWEEN),
            Element::apart(4, second),
        ])
    } else {
        Element::apart(4, row)
    };

    Element::uncovered(
        "the strip to find with",
        Area {
            ground: Ground::Band,
            around: (BESIDE, ABOVE),
            least: LEAST,
            ..Area::of("find", inner)
        }
        .into(),
    )
}

fn sign(key: &'static str, icon: Icon, told: &str, means: Message) -> Element<Message> {
    Quiet {
        has_words: false,
        ..Quiet::of(key, icon, told, Some(means))
    }
    .element()
}

fn sought(editor: &Editor) -> Element<Message> {
    let finding = &editor.finding;
    let toggles = vec![
        Toggle {
            text: "Aa".to_owned(),
            is_underlined: false,
            is_on: finding.matches_case,
            told: words::match_case().to_owned(),
            means: Message::MatchCase(!finding.matches_case),
        },
        Toggle {
            text: "ab".to_owned(),
            is_underlined: true,
            is_on: finding.whole_words,
            told: words::whole_words().to_owned(),
            means: Message::WholeWords(!finding.whole_words),
        },
    ];
    let typing = typing(
        format!("find-{}", finding.number),
        &finding.sought,
        (Some(Icon::Search), words::find()),
        true,
        Message::Seek,
        Message::FindNext,
    );

    Element::Toggled(typing, toggles)
}

fn replacement(editor: &Editor) -> Element<Message> {
    let finding = &editor.finding;

    Element::Typing(typing(
        format!("with-{}", finding.number),
        &finding.with,
        (Some(Icon::Bend), words::replace_with()),
        false,
        Message::With,
        Message::ReplaceOne,
    ))
}

fn replacing() -> [Element<Message>; 4] {
    let apart = || Element::blank(0.0, 1.0);

    [
        apart(),
        Element::button(words::replace(), Message::ReplaceOne),
        apart(),
        Element::button(words::replace_all(), Message::ReplaceEverywhere),
    ]
}

fn counted(editor: &Editor) -> Element<Message> {
    const BESIDE: f32 = 8.0;

    let told = tally_of(editor);
    let text = Element::Text(Text {
        text: told.clone(),
        size: Size::Small,
        tone: Tone::Faint,
        is_bold: false,
    });

    Element::from(Area {
        wide: Wide::Snug,
        ..Area::of(
            "how many were found",
            Element::with_room(
                Room {
                    before: BESIDE,
                    after: BESIDE,
                    ..Room::default()
                },
                text,
            ),
        )
    })
    .spoken(told)
}
