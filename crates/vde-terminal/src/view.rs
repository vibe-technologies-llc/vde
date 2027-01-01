mod above;
mod offered;

use std::rc::Rc;

use vde_toolkit::{
    Element, OwnAsked, Rows, TitleButton,
    config::{self, TerminalCursor},
    sheet::{Change, POINTS, Reach, Sheet as Page},
    widgets::{Entry, Icon},
};
use vde_words::common;

pub use self::offered::menu as menu_of;
use crate::{
    app::{Message, Terminals},
    keybinds::{self, Keys},
    pane::Pane,
    paned,
    schemes::SCHEMES,
    words,
};

pub fn of(terminals: &Terminals) -> Element<Message> {
    if terminals.own.is_in_front() {
        return terminals.own.view(words::terminal(), settings);
    }

    paned::of(terminals)
}

pub fn shown(terminals: &Terminals, pane: &Pane, title: &str) -> Element<Message> {
    let id = pane.id;

    let mut grid = pane.view(
        title.to_owned(),
        move |said| Message::Grid(id, said),
        Rc::new(paned::menu_of(terminals, pane)),
    );

    paned::shows_who_has_the_keys(&mut grid, terminals, id);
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
        vec![entry(
            Icon::Broom,
            words::clear_scrollback(),
            "Ctrl+Shift+K",
            Message::ClearTheScrollback,
        )],
    ]
}

pub fn more(keys: Keys) -> TitleButton<Message> {
    TitleButton {
        menu: Some(Rc::new(move || {
            let all = vec![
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

fn settings(rows: &mut Rows<'_, Message>) {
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

    let schemes = [(words::as_the_desktop().to_owned(), None)]
        .into_iter()
        .chain(
            SCHEMES
                .iter()
                .map(|scheme| (scheme.name.to_owned(), Some(scheme.id.to_owned()))),
        )
        .collect();
    let cursors = [
        (words::block(), TerminalCursor::Block),
        (words::bar(), TerminalCursor::Bar),
        (words::underline(), TerminalCursor::Underline),
    ];
    let lines = rows
        .sheet
        .now(|settings| &mut settings.terminal.scrollback_lines);
    let kept = KEPT
        .into_iter()
        .chain((!KEPT.contains(&lines)).then_some(lines))
        .map(|lines| (grouped(lines), lines))
        .collect();

    let undo = (zoom != config::Terminal::USUAL).then(|| zoomed(POINTS));
    let text = vec![
        rows.fixed_font(words::font()),
        Page::slid((words::size(), ""), (points(zoom), reach), undo, zoomed),
    ];
    let colours = vec![
        rows.sheet
            .drops(words::color_scheme(), "", schemes, |settings| {
                &mut settings.terminal.colours
            }),
        rows.sheet
            .choice(words::cursor(), "", &cursors, |settings| {
                &mut settings.terminal.cursor
            }),
    ];
    let scrolling = vec![rows.sheet.drops(
        words::scrollback_lines(),
        words::scrollback_about(),
        kept,
        |settings| &mut settings.terminal.scrollback_lines,
    )];
    let starting =
        vec![
            rows.sheet
                .switch(words::restores(), words::restores_about(), |settings| {
                    &mut settings.terminal.restores
                }),
        ];
    let around = vec![rows.font(), rows.text_size()];

    rows.sheet.group(words::text(), text);
    rows.sheet.group(words::colors(), colours);
    rows.sheet.group(words::scrolling(), scrolling);
    rows.sheet.group(words::starting(), starting);
    rows.sheet.group(words::menus_and_buttons(), around);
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
