use std::rc::Rc;

use vde_core::{Chord, Key, Modifiers};
use vde_toolkit::{
    Command, Element, Halves, Pen, Text, Tone,
    widgets::{Entry, Icon, Landing, Pane as Place, PaneId, Rect, Side, Size, Sketch, SplitShape},
};

use crate::{
    app::{Message, Paning, Terminals},
    keybinds,
    pane::Pane,
    view::{self, entry, shown},
    words,
};

pub fn of(terminals: &Terminals) -> Element<Message> {
    let tab = terminals.tabs.focused();

    if tab.is_filled_by_one {
        return held(terminals, tab.focused());
    }

    parted(terminals, &tab.split().shape(&mut |pane| pane), &mut (0..))
}

fn parted(
    terminals: &Terminals,
    shape: &SplitShape<PaneId>,
    lines: &mut std::ops::RangeFrom<usize>,
) -> Element<Message> {
    let (is_across, share, both) = match shape {
        SplitShape::One(pane) => return held(terminals, *pane),

        SplitShape::Two {
            is_across,
            share,
            both,
        } => (*is_across, *share, both),
    };
    let line = lines.next().unwrap_or_default();
    let [first, second] = &**both;

    Element::halves(Halves {
        first: parted(terminals, first, lines),
        second: parted(terminals, second, lines),
        share: Some(share),
        is_stacked: !is_across,
        shared: Rc::new(move |share| Message::Panes(Paning::Share(line, share))),
    })
}

fn held(terminals: &Terminals, id: PaneId) -> Element<Message> {
    let tab = terminals.tabs.focused();
    let Some((pane, place)) = terminals.panes.get(&id).zip(tab.pane(id)) else {
        return Element::Spread;
    };

    let mut letters = shown(terminals, pane, &place.title);

    if let Some(name) = pane.lost() {
        letters = Element::close(vec![letters, said_after_the_end(pane, name)]);
    }

    if tab.is_split() {
        Element::close(vec![bar(terminals, place), letters])
    } else {
        Element::stacked(vec![letters])
    }
}

fn said_after_the_end(pane: &Pane, name: &str) -> Element<Message> {
    const BESIDE: f32 = 10.0;
    const ABOVE: f32 = 8.0;

    let text = match pane.shell().and_then(|shell| shell.transfer()) {
        Some(transfer) => format!("{} {}", transfer.failed(), words::enter_tries_again()),
        None => words::connection_ended(name),
    };
    let said = Element::prose(text, Tone::Plain);

    Element::around(BESIDE, ABOVE, said)
}

pub fn shows_who_has_the_keys(shown: &mut Element<Message>, terminals: &Terminals, pane: PaneId) {
    if let Element::Grid(grid) = shown {
        grid.takes_the_keys = terminals.tabs.focused().focused() == pane;
        grid.over = terminals.lands_on(pane).map(marked);
    }
}

fn marked(landing: Landing) -> Pen {
    let side = match landing {
        Landing::Beside(_, side) => Some(side),
        Landing::InPlaceOf(_) => None,
    };

    Rc::new(move |rect: Rect, on: &mut Sketch<'_>| {
        Landing::draw(side.map_or(rect, |side| side.half_of(rect)), on);
    })
}

fn bar(terminals: &Terminals, place: &Place) -> Element<Message> {
    const BESIDE: f32 = 8.0;
    const ABOVE: f32 = 2.0;

    let id = place.id;
    let tab = terminals.tabs.focused();

    let is_in_use = tab.focused() == id;

    let name = Element::row(vec![
        Element::Text(Text {
            text: place.title.clone(),
            size: Size::default(),
            tone: if is_in_use { Tone::Plain } else { Tone::Faint },
            is_bold: is_in_use,
        }),
        Element::Spread,
    ])
    .stroked(move |stroke| Message::Panes(Paning::Pulled(id, stroke)));
    let (fills, told) = if tab.is_filled_by_one {
        (Icon::Restore, words::show_all_panes())
    } else {
        (Icon::Maximize, words::maximize_pane())
    };

    let button = |icon, means, told| Element::icon(icon, Some(Message::Panes(means))).told(told);
    let typing = tab.is_typing_in_all().then(|| {
        button(
            Icon::Together,
            Paning::TypeInAll,
            words::stop_typing_in_all_panes(),
        )
    });

    let parts = [name]
        .into_iter()
        .chain(typing)
        .chain([
            button(fills, Paning::Fill(id), told),
            button(Icon::Close, Paning::Close(id), words::close_pane()),
        ])
        .collect();

    Element::around(BESIDE, ABOVE, Element::row(parts))
}

pub fn menu_of(
    terminals: &Terminals,
    pane: &Pane,
) -> impl Fn() -> Vec<Vec<Entry<Message>>> + use<> {
    const BEFORE_THE_TABS: usize = 2;

    let id = pane.id;
    let offered = pane.offered();
    let tab = terminals.tabs.focused();
    let is_filled = tab.is_split().then_some(tab.is_filled_by_one);
    let types_in_all = tab.types_in_all;
    let keys = terminals.own.now().terminal.keys.clone();
    let on = terminals.reached_by_ssh(id);

    move || {
        let mut all = view::menu_of(&offered);

        let before = all.len().saturating_sub(BEFORE_THE_TABS);

        all.insert(before, of_panes(id, is_filled, types_in_all));

        if let Some(name) = &on {
            all.insert(before, view::entries_there(name));
        }
        keybinds::in_a_menu(all, &keys)
    }
}

fn of_panes(pane: PaneId, is_filled: Option<bool>, types_in_all: bool) -> Vec<Entry<Message>> {
    let does =
        |icon, text: &str, keys: &str, paning| entry(icon, text, keys, Message::Panes(paning));

    let mut panes = vec![
        does(
            Icon::SplitRight,
            words::split_right(),
            "Ctrl+Shift+D",
            Paning::Split(Side::Right),
        ),
        does(
            Icon::SplitDown,
            words::split_down(),
            "Ctrl+Shift+E",
            Paning::Split(Side::Below),
        ),
    ];

    if let Some(is_filled) = is_filled {
        let (fills, filling) = if is_filled {
            (Icon::Restore, words::show_all_panes())
        } else {
            (Icon::Maximize, words::maximize_pane())
        };
        let typing = if types_in_all {
            words::stop_typing_in_all_panes()
        } else {
            words::type_in_all_panes()
        };

        panes.extend([
            does(fills, filling, "Ctrl+Shift+Enter", Paning::Fill(pane)),
            does(Icon::Together, typing, "Ctrl+Shift+I", Paning::TypeInAll),
            does(
                Icon::Plus,
                words::move_to_new_tab(),
                "",
                Paning::MoveToATab(pane),
            ),
            does(
                Icon::Close,
                words::close_pane(),
                "Ctrl+Shift+W",
                Paning::Close(pane),
            ),
        ]);
    }

    panes
}

pub fn commands(terminals: &Terminals) -> Vec<Command<Message>> {
    const NEXT: usize = 1;

    let shift = Modifiers::CONTROL | Modifiers::SHIFT;
    let alt = Modifiers::CONTROL | Modifiers::ALT;
    let all = alt | Modifiers::SHIFT;
    let does = |icon, text, held, key, paning| {
        Command::new(icon, text, Message::Panes(paning)).on(Chord::new(held, key))
    };

    let mut commands = vec![
        does(
            Icon::SplitRight,
            words::split_right(),
            shift,
            Key::Letter('d'),
            Paning::Split(Side::Right),
        ),
        does(
            Icon::SplitDown,
            words::split_down(),
            shift,
            Key::Letter('e'),
            Paning::Split(Side::Below),
        ),
    ];

    if !terminals.is_split() {
        return commands;
    }

    let tab = terminals.tabs.focused();
    let before = tab.panes().len() - NEXT;

    for (key, side, turns, grows) in [
        (
            Key::Left,
            Side::Left,
            words::pane_to_the_left(),
            words::move_divider_left(),
        ),
        (
            Key::Right,
            Side::Right,
            words::pane_to_the_right(),
            words::move_divider_right(),
        ),
        (
            Key::Up,
            Side::Above,
            words::pane_above(),
            words::move_divider_up(),
        ),
        (
            Key::Down,
            Side::Below,
            words::pane_below(),
            words::move_divider_down(),
        ),
    ] {
        commands.extend([
            does(Icon::Arrow, turns, alt, key, Paning::TurnTo(side)),
            does(Icon::Halves, grows, all, key, Paning::Grow(side)),
        ]);
    }

    commands.extend([
        does(
            Icon::Maximize,
            words::maximize_pane(),
            shift,
            Key::Enter,
            Paning::Fill(tab.focused()),
        ),
        does(
            Icon::Together,
            words::type_in_all_panes(),
            shift,
            Key::Letter('i'),
            Paning::TypeInAll,
        ),
        does(
            Icon::Left,
            words::swap_with_previous_pane(),
            alt,
            Key::PageUp,
            Paning::Swap(before),
        ),
        does(
            Icon::Right,
            words::swap_with_next_pane(),
            alt,
            Key::PageDown,
            Paning::Swap(NEXT),
        ),
        does(
            Icon::Halves,
            words::make_panes_equal(),
            alt,
            Key::Letter('0'),
            Paning::EvenOut,
        ),
        Command::new(
            Icon::Plus,
            words::move_to_new_tab(),
            Message::Panes(Paning::MoveToATab(tab.focused())),
        ),
    ]);
    commands
}
