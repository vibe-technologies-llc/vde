use std::rc::Rc;

use vde_toolkit::{
    Afloat, Drawn, Element, Sign, Toggle, Tone, Typing,
    widgets::{Icon, Ink, Size},
};
use vde_vt::{CommandSeen, laid_bare};
use vde_words::common;

use crate::{
    app::{Find, Message, Reach, Terminals},
    pane::{Output, Pane},
    searching::Found,
    words,
};

const FROM_THE_RIGHT: f32 = 16.0;
const FROM_ABOVE: f32 = 8.0;

pub fn with_what_lies_above(
    grid: Element<Message>,
    terminals: &Terminals,
    pane: &Pane,
) -> Element<Message> {
    let at_the_top = if terminals.finding.is_in(pane.id) {
        Some(find_card(terminals))
    } else {
        pane.command_above()
            .map(|(command, line)| command_strip(command, line))
    };
    let above: Vec<Afloat<Message>> = at_the_top
        .map(|inner| Afloat {
            place: Rc::new(|over, (width, _), measure| {
                (
                    over.right() - width - measure.of(FROM_THE_RIGHT),
                    over.y + measure.of(FROM_ABOVE),
                )
            }),
            inner,
        })
        .into_iter()
        .chain(address_strip(pane))
        .collect();

    if above.is_empty() {
        grid
    } else {
        grid.under(above)
    }
}

fn address_strip(pane: &Pane) -> Option<Afloat<Message>> {
    const WIDE: f32 = 480.0;
    const LOW_ROWS: f32 = 4.0;

    let (address, at) = pane.address_to_open()?;
    let is_low = at.row + LOW_ROWS >= pane.rows_shown();

    Some(Afloat {
        place: Rc::new(move |over, (_, height), measure| {
            let aside = measure.of(FROM_ABOVE);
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

fn command_strip(command: &CommandSeen, line: u64) -> Element<Message> {
    const WIDE: f32 = 420.0;

    let has_failed = command.ended.is_some_and(|ended| ended.code != 0);
    let (icon, tone) = if has_failed {
        (Icon::Warning, Tone::Danger)
    } else {
        (Icon::Terminal, Tone::Plain)
    };
    let text = laid_bare(command.text.lines().next().unwrap_or_default());

    Element::row(vec![
        Element::at_most(
            WIDE,
            Element::Sign(Sign {
                text,
                tone,
                means: Some(Message::Reach(Reach::Line(command.begins))),
                ..Sign::of(icon)
            }),
        )
        .told(words::go_to_the_command()),
        sign(
            Icon::Copy,
            words::copy_output(),
            Message::Reach(Reach::CopyOutput(Output::At(line))),
        ),
    ])
}

fn sign(icon: Icon, about: &str, means: Message) -> Element<Message> {
    Element::Sign(Sign {
        means: Some(means),
        ..Sign::of(icon)
    })
    .told(about)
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

fn find_card(terminals: &Terminals) -> Element<Message> {
    const WIDE: f32 = 432.0;
    const FIELD: f32 = 248.0;
    const TALLY: f32 = 72.0;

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
        icon: None,
        takes_the_keys: true,
        is_wide: true,
        selects: Some(finding.sought.len()),
        typed: Rc::new(|typed| Message::Find(Find::Sought(typed))),
        entered: Some(Message::Find(Find::Previous)),
    };
    let counted = Element::Drawn(Drawn {
        wide: Some(TALLY),
        tall: 20.0,
        draw: Rc::new(move |rect, on| {
            let ink = Ink::of(on.wear.faint, on.wear.raised).sized(Size::Small);

            on.middle(rect, &tally, ink);
        }),
    });

    Element::Floating(
        WIDE,
        Box::new(Element::close(vec![Element::around(
            0.0,
            1.0,
            Element::row(vec![
                Element::at_most(FIELD, Element::Toggled(sought, toggles)),
                counted.spoken(said),
                sign(
                    Icon::Above,
                    words::previous_match(),
                    Message::Find(Find::Previous),
                ),
                sign(Icon::Below, words::next_match(), Message::Find(Find::Next)),
                sign(Icon::Close, common::close(), Message::Find(Find::Close)),
            ]),
        )])),
    )
}
