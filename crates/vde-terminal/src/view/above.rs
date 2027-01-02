use std::rc::Rc;

use vde_toolkit::{
    Afloat, Area, Drawn, Element, Ground, Room, Text, Toggle, Tone, Typing, Wide,
    in_a_card::small_sign,
    widgets::{Icon, Ink, PaneId, Rect, Size},
};
use vde_vt::{CommandSeen, laid_bare};
use vde_words::common;

use super::drawn::{in_words, write_in_cells};
use crate::{
    app::{Find, Message, Reach, Terminals},
    pane::{Output, Pane},
    paned,
    searching::Found,
    words,
};

const TALL_OF_THE_FIND_ROW: f32 = 44.0;
const TALL_OF_THE_COMMAND_ROW: f32 = 34.0;
const SIDE_OF_A_HINT: f32 = 12.0;

pub fn covered_by(terminals: &Terminals, pane: &Pane) -> f32 {
    if terminals.finding.is_in(pane.id) {
        TALL_OF_THE_FIND_ROW
    } else if pane.command_above().is_some() {
        TALL_OF_THE_COMMAND_ROW
    } else {
        0.0
    }
}

pub fn with_what_lies_above(
    grid: Element<Message>,
    terminals: &Terminals,
    pane: &Pane,
) -> Element<Message> {
    let at_the_top = if terminals.has_its_bar_out(pane.id) {
        Some(paned::bar(terminals, pane.id))
    } else if terminals.finding.is_in(pane.id) {
        Some(find_row(terminals))
    } else {
        pane.command_above()
            .map(|(command, line)| command_row(pane, command, line))
    };
    let above: Vec<Afloat<Message>> = at_the_top
        .map(|inner| Afloat {
            place: Rc::new(|over, _, _| (over.x, over.y)),
            inner,
        })
        .into_iter()
        .chain(address_strip(pane))
        .chain(how_to_choose(pane))
        .collect();

    if above.is_empty() {
        grid
    } else {
        grid.under(above)
    }
}

pub fn row_over_the_text(
    key: &str,
    tall: f32,
    (before, after): (f32, f32),
    parts: Vec<Element<Message>>,
) -> Element<Message> {
    Area {
        ground: Ground::Band,
        around: (0.0, 0.0),
        least: tall,
        ..Area::of(
            key,
            Element::with_room(
                Room {
                    before,
                    after,
                    ..Room::default()
                },
                Element::apart(0, parts),
            ),
        )
    }
    .into()
}

fn address_strip(pane: &Pane) -> Option<Afloat<Message>> {
    const WIDE: f32 = 480.0;
    const LOW_ROWS: f32 = 4.0;

    let (address, at) = pane.address_to_open()?;
    let is_low = at.row + LOW_ROWS >= pane.rows_shown();

    Some(Afloat {
        place: Rc::new(move |over, (_, height), measure| {
            let aside = measure.of(SIDE_OF_A_HINT);
            let y = if is_low {
                over.y + aside
            } else {
                over.bottom() - height - aside
            };

            (over.x + aside, y)
        }),
        inner: Element::at_most(WIDE, Element::toned(laid_bare(address), Tone::Faint)),
    })
}

fn how_to_choose(pane: &Pane) -> Option<Afloat<Message>> {
    const BESIDE: f32 = 6.0;
    const ABOVE: f32 = 2.0;
    const BETWEEN: u16 = 8;
    const APART: u16 = 16;

    let (first, last) = pane.first_and_last_label()?;
    let told = |keys: Vec<Element<Message>>, text: &str| {
        let parts = keys.into_iter().chain([Element::text(text)]).collect();

        Element::apart(BETWEEN, parts)
    };

    let opens = if first == last {
        vec![key(&first)]
    } else {
        vec![key(&first), Element::text(words::to()), key(&last)]
    };

    Some(Afloat {
        place: Rc::new(|over, (_, height), measure| {
            let aside = measure.of(SIDE_OF_A_HINT);

            (over.x + aside, over.bottom() - height - aside)
        }),
        inner: Element::around(
            BESIDE,
            ABOVE,
            Element::apart(
                APART,
                vec![
                    told(opens, common::open()),
                    told(vec![key("Shift")], words::copy_instead()),
                    told(vec![key("Esc")], words::cancel()),
                ],
            ),
        ),
    })
}

fn key(name: &str) -> Element<Message> {
    const LEAST: f32 = 22.0;
    const BESIDE: f32 = 7.0;

    Area {
        ground: Ground::Button,
        wide: Wide::Snug,
        around: (BESIDE, 0.0),
        least: LEAST,
        ..Area::of(
            format!("key {name}"),
            Element::Text(Text {
                text: name.to_owned(),
                size: Size::Small,
                tone: Tone::Plain,
                is_bold: true,
            }),
        )
    }
    .into()
}

fn command_row(pane: &Pane, command: &CommandSeen, line: u64) -> Element<Message> {
    const BEFORE: f32 = 14.0;
    const AFTER: f32 = 3.0;
    const BEFORE_A_SIGN: f32 = 6.0;

    let words = pane.in_coloured_words(&command.line);
    let lettered = pane.lettered().clone();
    let typed = laid_bare(command.text.lines().next().unwrap_or_default());

    let drawn = Element::Drawn(Drawn {
        wide: None,
        tall: 24.0,
        draw: Rc::new(move |rect, on| {
            let height = on.measure.cells_of(&lettered).height;
            let at = Rect {
                y: (rect.y + (rect.height - height) / 2.0).round(),
                height: 0.0,
                ..rect
            };
            let outer = on.clip_within(rect);

            write_in_cells(words.clone(), &lettered, (at, on.wear.bar), on);
            on.clip_to(outer);
        }),
    })
    .spoken(typed);
    let how = command.ended.and_then(in_words).map(|(text, has_failed)| {
        let tone = if has_failed {
            Tone::Danger
        } else {
            Tone::Faint
        };

        Element::with_room(
            Room {
                before: SIDE_OF_A_HINT,
                after: BEFORE_A_SIGN,
                ..Room::default()
            },
            Element::Text(Text {
                text,
                size: Size::Small,
                tone,
                is_bold: false,
            }),
        )
    });

    let parts = [drawn]
        .into_iter()
        .chain(how)
        .chain([
            sign(
                Icon::Copy,
                words::copy_output(),
                Message::Reach(Reach::CopyOutput(Output::At(line))),
            ),
            sign(
                Icon::Above,
                words::go_to_the_command(),
                Message::Reach(Reach::Line(command.begins)),
            ),
        ])
        .collect();

    row_over_the_text(
        "the command above",
        TALL_OF_THE_COMMAND_ROW,
        (BEFORE, AFTER),
        parts,
    )
}

pub fn sign(icon: Icon, about: &str, means: Message) -> Element<Message> {
    Element::bar_button(icon, Some(means)).told(about)
}

pub fn quiet_sign(key: &str, icon: Icon, about: &str, means: Message) -> Element<Message> {
    const LEAST: f32 = 24.0;
    const BESIDE: f32 = 6.0;

    Area {
        wide: Wide::Snug,
        around: (BESIDE, 0.0),
        least: LEAST,
        means: Some(means),
        told: Some(about.to_owned()),
        ..Area::of(format!("{key} {about}"), small_sign(icon, Tone::Faint))
    }
    .into()
}

fn tally_of(terminals: &Terminals) -> String {
    let finding = &terminals.finding;

    match finding.found {
        _ if finding.sought.is_empty() => String::new(),
        None => "…".to_owned(),
        Some(Found::NoPattern) => words::invalid_pattern().to_owned(),
        Some(Found::Matches { count: 0, .. }) => words::not_found().to_owned(),
        Some(Found::Matches { count, place }) => match place {
            Some(place) => words::place_of(count, place),
            None => words::found(count),
        },
    }
}

fn find_row(terminals: &Terminals) -> Element<Message> {
    const FIELD: f32 = 320.0;
    const LEAST_TALLY: f32 = 58.0;
    const A_LETTER: f32 = 7.0;
    const BEFORE: f32 = 10.0;
    const AFTER: f32 = 3.0;
    const BEFORE_THE_TALLY: f32 = 10.0;

    let finding = &terminals.finding;
    let options = finding.options;
    let tally = tally_of(terminals);
    let said = tally.clone();
    let toggle = |text: &str, told: &str, is_on, means: fn(bool) -> Find| Toggle {
        text: text.to_owned(),
        is_underlined: false,
        is_on,
        told: told.to_owned(),
        means: Message::Find(means(!is_on)),
    };

    let toggles = vec![
        toggle(
            "Aa",
            words::match_case(),
            options.minds_case,
            Find::MatchCase,
        ),
        Toggle {
            is_underlined: true,
            ..toggle(
                "ab",
                words::whole_words(),
                options.whole_words,
                Find::WholeWords,
            )
        },
        toggle(
            ".*",
            words::regular_expression(),
            options.is_regex,
            Find::Pattern,
        ),
    ];
    let sought = Typing {
        key: format!("find-{}", finding.number),
        text: finding.sought.clone(),
        unless_typed: words::find().to_owned(),
        icon: Some(Icon::Search),
        takes_the_keys: true,
        is_wide: true,
        selects: Some(finding.sought.len()),
        typed: Rc::new(|typed| Message::Find(Find::Sought(typed))),
        entered: Some(Message::Find(Find::Previous)),
    };
    let size = terminals.size_of_text();
    let wide = BEFORE_THE_TALLY + size * A_LETTER * tally.chars().count() as f32;

    let counted = Element::Drawn(Drawn {
        wide: Some(wide.max(size * LEAST_TALLY)),
        tall: 20.0,
        draw: Rc::new(move |rect, on| {
            let before = on.of(BEFORE_THE_TALLY);
            let at = Rect {
                x: rect.x + before,
                width: rect.width - before,
                ..rect
            };

            on.left(at, &tally, Ink::of(on.wear.faint, on.wear.bar).small());
        }),
    });

    row_over_the_text(
        "find in the text",
        TALL_OF_THE_FIND_ROW,
        (BEFORE, AFTER),
        vec![
            Element::at_most(FIELD, Element::Toggled(sought, toggles)),
            counted.spoken(said),
            sign(
                Icon::Above,
                words::previous_match(),
                Message::Find(Find::Previous),
            ),
            sign(Icon::Below, words::next_match(), Message::Find(Find::Next)),
            Element::Spread,
            sign(Icon::Close, common::close(), Message::Find(Find::Close)),
        ],
    )
}

pub fn name_of_a_bar(pane: PaneId) -> String {
    format!("bar of {pane:?}")
}
