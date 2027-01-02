use std::{path::Path, rc::Rc};

use vde_toolkit::{
    Area, Aside, Drawn, Element, Frame, SettingsTab, Spot, TabAsked, Text, Tone,
    key_of_a_tab_at_the_side,
    widgets::{Icon, Size, State, Tab, draw_the_panes_of},
};
use vde_vt::laid_bare;
use vde_words::common;

use super::above::quiet_sign;
use crate::{
    app::{Message, Terminals, There},
    words,
};

const SIGN: f32 = 22.0;
const BETWEEN_ROWS: f32 = 2.0;

pub fn with_tabs_beside(terminals: &Terminals, body: Element<Message>) -> Element<Message> {
    const USUAL: f32 = 200.0;
    const WIDEST: f32 = 1.5;

    let wide = terminals
        .own
        .now()
        .terminal
        .sidebar
        .map_or(USUAL * terminals.size_of_text().clamp(1.0, WIDEST), |wide| {
            wide as f32
        });

    Element::framed(Frame {
        aside: Some(Aside {
            view: Element::scrolled(
                "tabs at the side",
                Element::with_one_mark("tabs at the side", all(terminals)),
            ),
            foot: None,
            wide: Some(wide),
            is_a_rail: false,
            resized: Rc::new(Message::SideIsAsWideAs),
        }),
        head: None,
        body,
        foot: None,
    })
}

fn all(terminals: &Terminals) -> Element<Message> {
    let computers = terminals.computers();
    let settings = terminals.own.tab();
    let mut rows: Vec<Element<Message>> = Vec::new();

    if computers.is_empty() {
        rows.extend(rows_on(terminals, None));
    } else {
        rows.push(heading(words::this_computer(), Message::NewTab));
        rows.extend(rows_on(terminals, None));

        for there in &computers {
            let opens = Message::ThereOf(there.clone(), There::Tab);

            rows.push(heading(&there.name, opens));
            rows.extend(rows_on(terminals, Some(&there.name)));
        }
    }

    if settings != SettingsTab::Closed {
        rows.push(Element::Spot(Spot {
            is_chosen: settings == SettingsTab::InFront,
            end: Some((Icon::Close, Message::Tab(TabAsked::LeaveTheSettings))),
            ..Spot::of(
                Icon::Settings,
                common::settings(),
                Message::Tab(TabAsked::OpenTheSettings),
            )
        }));
    }

    if computers.is_empty() {
        rows.push(Element::Spot(Spot {
            tone: Tone::Faint,
            ..Spot::of(Icon::Plus, words::new_tab(), Message::NewTab)
        }));
    }

    let rows = rows
        .into_iter()
        .flat_map(|row| [row, Element::gap(BETWEEN_ROWS)])
        .collect();

    Element::stacked(rows)
}

fn rows_on(terminals: &Terminals, there: Option<&str>) -> Vec<Element<Message>> {
    terminals
        .tabs
        .open()
        .iter()
        .filter(|tab| computer_of(terminals, tab).as_deref() == there)
        .map(|tab| row(terminals, tab))
        .collect()
}

fn computer_of(terminals: &Terminals, tab: &Tab) -> Option<String> {
    let others = tab.panes().iter().map(|pane| pane.id);

    [tab.focused()]
        .into_iter()
        .chain(others)
        .find_map(|pane| terminals.reached_by_ssh(pane))
}

fn heading(name: &str, opens: Message) -> Element<Message> {
    const LEAST: f32 = 34.0;
    const BESIDE: f32 = 9.0;

    Area {
        least: LEAST,
        around: (BESIDE, 0.0),
        ..Area::of(
            format!("computer {name}"),
            Element::row(vec![
                Element::label(name),
                Element::Spread,
                quiet_sign(name, Icon::Plus, &opens_on(name), opens),
            ]),
        )
    }
    .into()
}

fn opens_on(name: &str) -> String {
    if name == words::this_computer() {
        words::new_tab().to_owned()
    } else {
        words::new_tab_on(name)
    }
}

fn row(terminals: &Terminals, tab: &Tab) -> Element<Message> {
    const ONE_LINE: f32 = 34.0;
    const TWO_LINES: f32 = 46.0;
    const BESIDE: f32 = 9.0;
    const BETWEEN: u16 = 8;

    let is_chosen = terminals.tabs.focused().id == tab.id && !terminals.own.is_in_front();
    let name = laid_bare(&tab.name().what);
    let (state, tone) = told_of(terminals, tab);
    let small = |text: String, tone| {
        Element::Text(Text {
            text,
            size: Size::Small,
            tone,
            is_bold: false,
        })
    };

    let mut head = vec![
        Element::Text(Text {
            text: name.clone(),
            tone: if is_chosen { Tone::Accent } else { Tone::Plain },
            ..Text::default()
        }),
        Element::Spread,
    ];

    if !state.is_empty() {
        head.push(small(state, tone));
    }

    match tab.state() {
        State::Done => head.push(done()),
        State::Called => head.push(called()),
        _ => {}
    }

    let below = match tab.state() {
        State::Running(percent) => {
            const WHOLE: f32 = 100.0;

            Some(Element::around(
                0.0,
                4.0,
                Element::Progress(f32::from(percent) / WHOLE),
            ))
        }

        _ => second_line(terminals, tab)
            .map(|text| small(text, if is_chosen { Tone::Accent } else { Tone::Faint })),
    };
    let least = if below.is_some() { TWO_LINES } else { ONE_LINE };
    let lines = [Element::row(head)].into_iter().chain(below).collect();

    let mut parts = vec![sign_of(terminals, tab, is_chosen), Element::close(lines)];

    if is_chosen {
        parts.push(quiet_sign(
            "the tab",
            Icon::Close,
            words::close_tab(),
            Message::Tab(TabAsked::Close(tab.id)),
        ));
    }

    let key = key_of_a_tab_at_the_side(tab.id);

    Element::from(Area {
        least,
        around: (BESIDE, 0.0),
        is_chosen,
        means: Some(Message::Tab(TabAsked::Focus(tab.id))),
        ..Area::of(key, Element::apart(BETWEEN, parts))
    })
    .called(name)
}

fn done() -> Element<Message> {
    const SIDE: f32 = 13.0;

    Element::Drawn(Drawn {
        wide: Some(SIDE),
        tall: SIDE,
        draw: Rc::new(move |rect, on| {
            let (ink, behind) = (on.wear.faint, on.wear.bar);

            on.icon_within(rect, SIDE, Icon::Check, ink, behind);
        }),
    })
}

fn called() -> Element<Message> {
    const SIDE: f32 = 7.0;

    Element::Drawn(Drawn {
        wide: Some(SIDE),
        tall: SIDE,
        draw: Rc::new(move |rect, on| {
            let warning = on.wear.warning;

            on.dot(rect, SIDE, warning);
        }),
    })
}

fn sign_of(terminals: &Terminals, tab: &Tab, is_chosen: bool) -> Element<Message> {
    const SIDE: f32 = 16.0;

    let icon = terminals.icon_of(tab);
    let tab = tab.clone();

    Element::Drawn(Drawn {
        wide: Some(SIGN),
        tall: SIGN,
        draw: Rc::new(move |rect, on| {
            let wear = *on.wear;
            let ink = if is_chosen {
                wear.accent_ink
            } else {
                wear.faint
            };

            if tab.is_split() {
                draw_the_panes_of(&tab, rect, (ink, ink), on);
            } else {
                on.icon_within(rect, SIDE, icon, ink, wear.bar);
            }
        }),
    })
}

fn told_of(terminals: &Terminals, tab: &Tab) -> (String, Tone) {
    match tab.state() {
        State::Waiting => (words::waiting().to_owned(), Tone::Warning),
        State::Failed => (words::failed().to_owned(), Tone::Danger),

        State::Running(_) | State::Working => (
            terminals
                .works_since(tab)
                .map(|since| clocked(since.elapsed().as_secs()))
                .unwrap_or_default(),
            Tone::Faint,
        ),

        State::Done | State::Called | State::Idle => (String::new(), Tone::Faint),
    }
}

fn second_line(terminals: &Terminals, tab: &Tab) -> Option<String> {
    if tab.is_split() {
        return Some(words::several_panes(tab.panes().len()));
    }

    let pane = terminals.panes.get(&tab.focused())?;

    pane.folder_there_or_here(&tab.pane(tab.focused())?.title)
        .map(|folder| laid_bare(&folder))
}

pub fn shortened(folder: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| folder.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Some(rest) => format!("~/{}", rest.display()),
        None => folder.display().to_string(),
    }
}

fn clocked(seconds: u64) -> String {
    const MINUTE: u64 = 60;
    const HOUR: u64 = 3600;

    let (hours, minutes) = (seconds / HOUR, seconds / MINUTE % MINUTE);
    let seconds = seconds % MINUTE;

    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{clocked, shortened};

    #[test]
    fn a_running_command_is_clocked_as_a_watch_shows_it() {
        assert_eq!(
            [0, 41, 728, 3_725].map(clocked),
            ["0:00", "0:41", "12:08", "1:02:05"]
        );
    }

    #[test]
    fn a_folder_below_home_is_written_from_there() {
        let home = Some(Path::new("/home/mara"));

        assert_eq!(shortened(Path::new("/home/mara"), home), "~");
        assert_eq!(shortened(Path::new("/home/mara/lake"), home), "~/lake");
        assert_eq!(shortened(Path::new("/etc"), home), "/etc");
    }
}
