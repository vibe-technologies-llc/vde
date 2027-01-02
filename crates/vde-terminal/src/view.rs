pub mod above;
pub mod aside;
pub mod drawn;
mod offered;
mod schemed;

use std::rc::Rc;

use vde_core::Chord;
use vde_toolkit::{
    Element, OwnAsked, Rows, Setting, Text, TitleButton,
    config::{self, TerminalCursor, TerminalRightClick, TerminalTabs},
    sheet::{self, Change, POINTS, Reach, Row, Sheet as Page},
    widgets::{Entry, Icon, Side, Size},
};
use vde_words::common;

pub use self::offered::menu as menu_of;
use crate::{
    app::{Computer, Find, Message, Terminals, There},
    keybinds::{self, Keying, Keys},
    pane::{Pane, Stands},
    paned, shells, words,
};

pub fn of(terminals: &Terminals) -> Element<Message> {
    let is_at_the_side = terminals.has_tabs_at_the_side();
    let page = page(terminals, is_at_the_side);

    if is_at_the_side {
        aside::with_tabs_beside(terminals, page)
    } else {
        page
    }
}

fn page(terminals: &Terminals, is_at_the_side: bool) -> Element<Message> {
    if terminals.own.is_in_front() {
        return if terminals.shows_keys {
            keybinds::page(terminals.own.now())
        } else {
            settings_page(terminals)
        };
    }

    let tab = terminals.tabs.focused();
    let strip = "tabs of the window";
    let page = (terminals.tabs.focused_place(), format!("{:?}", tab.id));
    let panes = paned::of(terminals);

    if is_at_the_side {
        Element::entry_of(strip, page, panes)
    } else {
        Element::tab_of(strip, page, panes)
    }
}

pub fn shown(terminals: &Terminals, pane: &Pane, title: &str) -> Element<Message> {
    let id = pane.id;
    let tab = terminals.tabs.focused();

    let is_focused = tab.focused() == id;

    let stands = Stands {
        covered_by: above::covered_by(terminals, pane),
        steps_back: tab.is_split() && !is_focused && !tab.is_typing_in_all(),
        landing: terminals.lands_on(id),
    };
    let mut grid = pane.view(
        title.to_owned(),
        move |said| Message::Grid(id, said),
        Rc::new(paned::menu_of(terminals, pane)),
        stands,
    );

    if let Element::Grid(grid) = &mut grid {
        grid.takes_the_keys = is_focused;
    }

    above::with_what_lies_above(grid, terminals, pane)
}

fn menu(has_a_selection: bool) -> Vec<Vec<Entry<Message>>> {
    let mut text = vec![
        entry(Icon::Paste, common::paste(), "Ctrl+Shift+V", Message::Paste),
        entry(
            Icon::List,
            common::select_all(),
            "Ctrl+Shift+A",
            Message::SelectAll,
        ),
    ];

    if has_a_selection {
        text.insert(
            0,
            entry(Icon::Copy, common::copy(), "Ctrl+Shift+C", Message::Copy),
        );
    }

    vec![
        text,
        vec![entry(
            Icon::Broom,
            words::clear_scrollback(),
            "Ctrl+Shift+K",
            Message::ClearTheScrollback,
        )],
    ]
}

pub fn there(name: &str) -> [(Icon, String, There); 4] {
    [
        (Icon::Plus, words::new_tab_on(name), There::Tab),
        (Icon::Window, words::new_window_on(name), There::Window),
        (
            Icon::SplitRight,
            words::split_right_on(name),
            There::Split(Side::Right),
        ),
        (
            Icon::SplitDown,
            words::split_down_on(name),
            There::Split(Side::Below),
        ),
    ]
}

pub fn entries_there(name: &str) -> Vec<Entry<Message>> {
    there(name)
        .into_iter()
        .map(|(icon, text, there)| entry(icon, &text, "", Message::There(there)))
        .collect()
}

pub fn menu_of_tab(computer: Option<Computer>) -> Vec<Vec<Entry<Message>>> {
    computer
        .into_iter()
        .map(|computer| {
            vec![
                entry(
                    Icon::Plus,
                    &words::new_tab_on(&computer.name),
                    "",
                    Message::ThereOf(computer.clone(), There::Tab),
                ),
                entry(
                    Icon::Window,
                    &words::new_window_on(&computer.name),
                    "",
                    Message::ThereOf(computer, There::Window),
                ),
            ]
        })
        .collect()
}

pub fn menu_of_new_tab(computers: Vec<Computer>, keys: &Keys) -> Vec<Vec<Entry<Message>>> {
    let here = entry(
        Icon::Plus,
        words::new_tab(),
        "Ctrl+Shift+T",
        Message::NewTab,
    );
    let there = computers
        .into_iter()
        .map(|computer| {
            entry(
                Icon::Plus,
                &words::new_tab_on(&computer.name),
                "",
                Message::ThereOf(computer, There::Tab),
            )
        })
        .collect();

    keybinds::in_a_menu(vec![vec![here], there], keys)
}

pub fn finds(chord: Option<Chord>) -> TitleButton<Message> {
    TitleButton {
        chord,
        means: Some(Message::Find(Find::Open)),
        ..TitleButton::of(Icon::Search, words::find())
    }
}

pub fn more(keys: Keys, on: Option<String>) -> TitleButton<Message> {
    TitleButton {
        menu: Some(Rc::new(move || {
            let mut all = vec![
                vec![
                    entry(
                        Icon::Plus,
                        words::new_tab(),
                        "Ctrl+Shift+T",
                        Message::NewTab,
                    ),
                    entry(
                        Icon::Window,
                        words::new_window(),
                        "Ctrl+Shift+N",
                        Message::NewWindow,
                    ),
                ],
                vec![
                    entry(
                        Icon::Settings,
                        common::settings(),
                        "Ctrl+,",
                        OwnAsked::Open.into(),
                    ),
                    entry(Icon::Info, words::about_terminal(), "", Message::About),
                ],
            ];

            if let Some(name) = &on {
                all.insert(1, entries_there(name));
            }

            keybinds::in_a_menu(all, &keys)
        })),
        ..TitleButton::of(Icon::More, words::more())
    }
}

pub fn entry(icon: Icon, text: &str, key: &str, means: Message) -> Entry<Message> {
    Entry {
        means,
        icon,
        text: text.to_owned(),
        about: String::new(),
        chords: (!key.is_empty())
            .then(|| key.to_owned())
            .into_iter()
            .collect(),
        marked: None,
    }
}

fn settings_page(terminals: &Terminals) -> Element<Message> {
    const WIDE: f32 = 680.0;
    const ACROSS: f32 = 16.0;
    const DOWN: f32 = 20.0;
    const BELOW_THE_TITLE: f32 = 12.0;

    let mut rows = terminals.own.rows();

    settings(&mut rows, terminals.shows_all_schemes);

    let head = Element::Text(Text {
        text: common::settings().to_owned(),
        size: Size::Large,
        is_bold: true,
        ..Text::default()
    });
    let page = Element::stacked(vec![
        head,
        Element::gap(BELOW_THE_TITLE),
        sheet::laid(rows.sheet.groups),
    ]);

    Element::stacked(vec![Element::scrolled(
        "own settings",
        Element::around(
            ACROSS,
            DOWN,
            Element::row(vec![
                Element::Spread,
                Element::at_most(WIDE, page),
                Element::Spread,
            ]),
        ),
    )])
}

fn settings(rows: &mut Rows<'_, Message>, shows_all_schemes: bool) {
    const KEPT: [u32; 6] = [0, 1_000, 10_000, 50_000, 100_000, 1_000_000];

    let zoom = rows.sheet.now(|settings| &mut settings.terminal).zoomed();
    let usual = f64::from(config::Terminal::USUAL);
    let points = |zoom: u32| f64::from(zoom) / usual * POINTS;
    let zoomed = move |points: f64| {
        let zoom = (points / POINTS * usual).round() as u32;

        Change::by(move |settings| settings.terminal.zoom = zoom)
    };
    let reach = Reach {
        least: points(config::Terminal::SMALLEST),
        most: points(config::Terminal::LARGEST),
        ..Reach::OF_LETTERS
    };

    let undo = (zoom != config::Terminal::USUAL).then(|| zoomed(POINTS));

    let shapes = [
        (words::block(), TerminalCursor::Block),
        (words::bar(), TerminalCursor::Bar),
        (words::underline(), TerminalCursor::Underline),
    ]
    .map(|(name, shape)| (name.to_owned(), shape))
    .to_vec();
    let lines = rows
        .sheet
        .now(|settings| &mut settings.terminal.scrollback_lines);
    let kept = KEPT
        .into_iter()
        .chain((!KEPT.contains(&lines)).then_some(lines))
        .map(|lines| (grouped(lines), lines))
        .collect();
    let places = [
        (words::at_the_top(), TerminalTabs::Top),
        (words::at_the_side(), TerminalTabs::Side),
    ]
    .map(|(name, place)| (name.to_owned(), place))
    .to_vec();

    let text = vec![
        rows.fixed_font(words::font()),
        Page::slid((words::size(), ""), (points(zoom), reach), undo, zoomed),
        weight(rows),
        rows.sheet
            .switch(words::ligatures(), words::ligatures_about(), |settings| {
                &mut settings.terminal.ligatures
            }),
    ];
    let cursor = vec![
        rows.sheet.drops(words::shape(), "", shapes, |settings| {
            &mut settings.terminal.cursor
        }),
        rows.sheet.switch(words::blinking_cursor(), "", |settings| {
            &mut settings.terminal.cursor_blinks
        }),
    ];
    let scrolling = vec![rows.sheet.drops(
        words::scrollback_lines(),
        words::scrollback_about(),
        kept,
        |settings| &mut settings.terminal.scrollback_lines,
    )];
    let window = vec![
        rows.sheet.drops(words::tabs(), "", places, |settings| {
            &mut settings.terminal.tabs
        }),
        padding(rows),
    ];
    let behaviour = behaviour(rows);
    let around = vec![rows.font(), rows.text_size()];

    schemed::pictured(rows, shows_all_schemes);
    rows.sheet.group(words::text(), text);
    rows.sheet.group(words::cursor(), cursor);
    rows.sheet.group(words::scrolling(), scrolling);
    rows.sheet.group(words::window(), window);
    rows.sheet.group(words::behavior(), behaviour);
    rows.sheet.group(words::menus_and_buttons(), around);
}

fn weight(rows: &mut Rows<'_, Message>) -> Row<Message> {
    let named = [
        (words::light(), 300),
        (words::regular(), 400),
        (words::medium(), 500),
        (words::semibold(), 600),
        (words::bold(), 700),
    ];
    let weight = rows.sheet.now(|settings| &mut settings.terminal.weight);
    let weights = named
        .iter()
        .map(|(name, weight)| ((*name).to_owned(), *weight))
        .chain(
            (!named.iter().any(|(_, known)| *known == weight))
                .then(|| (weight.to_string(), weight)),
        )
        .collect();

    rows.sheet
        .drops(words::font_weight(), "", weights, |settings| {
            &mut settings.terminal.weight
        })
}

fn padding(rows: &mut Rows<'_, Message>) -> Row<Message> {
    let reach = Reach {
        least: 0,
        most: config::Terminal::MOST_PADDING,
        step: 1.0,
        unit: "px",
    };

    rows.sheet.number(
        words::padding(),
        words::padding_about(),
        reach,
        |settings| &mut settings.terminal.padding,
    )
}

fn behaviour(rows: &mut Rows<'_, Message>) -> Vec<Row<Message>> {
    let right_clicks = [
        (words::show_menu(), TerminalRightClick::Menu),
        (common::paste(), TerminalRightClick::Paste),
        (words::extend_selection(), TerminalRightClick::Extend),
    ]
    .map(|(name, click)| (name.to_owned(), click))
    .to_vec();
    let shell = rows.sheet.now(|settings| &mut settings.terminal.shell);
    let installed = shells::installed();
    let another = shell
        .filter(|shell| !installed.iter().any(|(_, path)| path == shell))
        .map(|shell| (shells::name_of(&shell).to_owned(), Some(shell)));

    let shells = [(words::default_shell().to_owned(), None)]
        .into_iter()
        .chain(
            installed
                .iter()
                .map(|(name, path)| (name.clone(), Some(path.clone()))),
        )
        .chain(another)
        .collect();

    let changed = rows.sheet.now(|settings| &mut settings.terminal.keys).len();
    let shortcuts_about = if changed == 0 {
        words::keyboard_shortcuts_about().to_owned()
    } else {
        words::keys_changed(changed)
    };
    let shortcuts = Row::of(
        words::keyboard_shortcuts(),
        &shortcuts_about,
        Element::setting(
            words::keyboard_shortcuts(),
            &shortcuts_about,
            Setting::Press {
                text: common::open().to_owned(),
                means: Some(Message::Keys(Keying::Open)),
            },
            None,
        ),
    );

    vec![
        rows.sheet
            .drops(words::shell(), words::shell_about(), shells, |settings| {
                &mut settings.terminal.shell
            }),
        rows.sheet
            .drops(words::right_click(), "", right_clicks, |settings| {
                &mut settings.terminal.right_click
            }),
        rows.sheet.switch(
            words::copy_on_select(),
            words::copy_on_select_about(),
            |settings| &mut settings.terminal.copies_on_select,
        ),
        rows.sheet.switch(
            words::apps_can_copy(),
            words::apps_can_copy_about(),
            |settings| &mut settings.terminal.lets_programs_copy,
        ),
        rows.sheet
            .switch(words::bell(), words::bell_about(), |settings| {
                &mut settings.terminal.rings
            }),
        rows.sheet.switch(
            words::ask_before_closing(),
            words::ask_before_closing_about(),
            |settings| &mut settings.terminal.asks_before_closing,
        ),
        rows.sheet
            .switch(words::restores(), words::restores_about(), |settings| {
                &mut settings.terminal.restores
            }),
        shortcuts,
    ]
}

fn grouped(lines: u32) -> String {
    let digits = lines.to_string();
    let mut told = String::new();

    for (place, digit) in digits.chars().enumerate() {
        if place > 0 && (digits.len() - place).is_multiple_of(3) {
            told.push(',');
        }

        told.push(digit);
    }

    told
}

#[cfg(test)]
mod tests {
    use super::grouped;

    #[test]
    fn many_lines_are_written_in_groups() {
        assert_eq!(
            [0, 999, 1_000, 50_000, 1_000_000].map(grouped),
            ["0", "999", "1,000", "50,000", "1,000,000"]
        );
    }
}
