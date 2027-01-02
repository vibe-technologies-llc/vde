use std::collections::BTreeMap;

use vde_core::{Chord, Key, Modifiers};
use vde_toolkit::{
    Command, Element, Tone,
    config::Settings,
    in_a_card,
    sheet::{Change, Group as SheetGroup, Row, Sheet},
    widgets::{Entry, PaneId, Question, Side, keys_in_words},
};
use vde_vt::Scroll;
use vde_words::common;

use crate::{
    app::{Carry, Find, Message, Paning, Reach, There},
    pane::Output,
    words,
};

pub type Keys = BTreeMap<String, Chord>;

const CTRL: Modifiers = Modifiers::CONTROL;
const SHIFT: Modifiers = Modifiers::SHIFT;
const CTRL_SHIFT: Modifiers = Modifiers::CONTROL.with(Modifiers::SHIFT);
const CTRL_ALT: Modifiers = Modifiers::CONTROL.with(Modifiers::ALT);
const CTRL_ALT_SHIFT: Modifiers = CTRL_ALT.with(Modifiers::SHIFT);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Text,
    Tabs,
    Panes,
    Scrolling,
    Prompts,
    Zoom,
}

impl Group {
    pub const ALL: [Self; 6] = [
        Self::Tabs,
        Self::Panes,
        Self::Prompts,
        Self::Text,
        Self::Scrolling,
        Self::Zoom,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Text => words::text(),
            Self::Tabs => words::keys_group_tabs(),
            Self::Panes => words::keys_group_panes(),
            Self::Scrolling => words::scrolling(),
            Self::Prompts => words::keys_group_prompts(),
            Self::Zoom => words::keys_group_zoom(),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Action {
    pub name: &'static str,
    pub group: Group,
    pub label: fn() -> &'static str,
    pub usual: Option<Chord>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub means: fn() -> Message,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keying {
    Open,
    Close,
    Strike(&'static str, Option<Chord>),
    Bind(&'static str, Option<Chord>),
    Reset(&'static str),
    ResetAll,
}

#[derive(Debug)]
pub enum Struck {
    Needed,
    Shell,
    Desktop(Chord),
    Taken(Box<Question<Message>>),
    Free,
}

pub const ALL: &[Action] = &[
    Action {
        name: "copy",
        group: Group::Text,
        label: common::copy,
        usual: Some(Chord::new(CTRL_SHIFT, Key::Letter('c'))),
        means: || Message::Copy,
    },
    Action {
        name: "paste",
        group: Group::Text,
        label: common::paste,
        usual: Some(Chord::new(CTRL_SHIFT, Key::Letter('v'))),
        means: || Message::Paste,
    },
    Action {
        name: "paste-selection",
        group: Group::Text,
        label: words::paste_selection,
        usual: Some(Chord::new(SHIFT, Key::Insert)),
        means: || Message::PastePrimary,
    },
    Action {
        name: "select-all",
        group: Group::Text,
        label: common::select_all,
        usual: Some(Chord::new(CTRL_SHIFT, Key::Letter('a'))),
        means: || Message::SelectAll,
    },
    Action {
        name: "search",
        group: Group::Text,
        label: words::find,
        usual: Some(Chord::new(CTRL_SHIFT, Key::Letter('f'))),
        means: || Message::Find(Find::Open),
    },
    Action {
        name: "open-by-letters",
        group: Group::Text,
        label: words::open_links_by_keys,
        usual: Some(Chord::new(CTRL_SHIFT, Key::Letter('g'))),
        means: || Message::Reach(Reach::ByLetters),
    },
    Action {
        name: "open-tab",
        group: Group::Tabs,
        label: words::new_tab,
        usual: Some(Chord::new(CTRL_SHIFT, Key::Letter('t'))),
        means: || Message::NewTab,
    },
    Action {
        name: "open-window",
        group: Group::Tabs,
        label: words::new_window,
        usual: Some(Chord::new(CTRL_SHIFT, Key::Letter('n'))),
        means: || Message::NewWindow,
    },
    Action {
        name: "full-screen",
        group: Group::Tabs,
        label: words::full_screen,
        usual: Some(Chord::new(Modifiers::NONE, Key::Function(11))),
        means: || Message::FillTheScreen,
    },
    Action {
        name: "open-tab-there",
        group: Group::Tabs,
        label: words::new_tab_on_the_same,
        usual: None,
        means: || Message::There(There::Tab),
    },
    Action {
        name: "open-window-there",
        group: Group::Tabs,
        label: words::new_window_on_the_same,
        usual: None,
        means: || Message::There(There::Window),
    },
    Action {
        name: "send-files",
        group: Group::Tabs,
        label: words::send_files,
        usual: None,
        means: || Message::Carry(Carry::ChooseFiles),
    },
    Action {
        name: "close-tab",
        group: Group::Tabs,
        label: words::close_tab,
        usual: Some(Chord::new(CTRL_SHIFT, Key::Letter('w'))),
        means: || Message::CloseTheTab,
    },
    Action {
        name: "next-tab",
        group: Group::Tabs,
        label: words::next_tab,
        usual: Some(Chord::new(CTRL, Key::PageDown)),
        means: || Message::NextTab,
    },
    Action {
        name: "previous-tab",
        group: Group::Tabs,
        label: words::previous_tab,
        usual: Some(Chord::new(CTRL, Key::PageUp)),
        means: || Message::PreviousTab,
    },
    Action {
        name: "split-right",
        group: Group::Panes,
        label: words::split_right,
        usual: Some(Chord::new(CTRL_SHIFT, Key::Letter('d'))),
        means: || Message::Panes(Paning::Split(Side::Right)),
    },
    Action {
        name: "split-down",
        group: Group::Panes,
        label: words::split_down,
        usual: Some(Chord::new(CTRL_SHIFT, Key::Letter('e'))),
        means: || Message::Panes(Paning::Split(Side::Below)),
    },
    Action {
        name: "split-right-there",
        group: Group::Panes,
        label: words::split_right_on_the_same,
        usual: None,
        means: || Message::There(There::Split(Side::Right)),
    },
    Action {
        name: "split-down-there",
        group: Group::Panes,
        label: words::split_down_on_the_same,
        usual: None,
        means: || Message::There(There::Split(Side::Below)),
    },
    Action {
        name: "pane-left",
        group: Group::Panes,
        label: words::pane_to_the_left,
        usual: Some(Chord::new(CTRL_ALT, Key::Left)),
        means: || Message::Panes(Paning::TurnTo(Side::Left)),
    },
    Action {
        name: "pane-right",
        group: Group::Panes,
        label: words::pane_to_the_right,
        usual: Some(Chord::new(CTRL_ALT, Key::Right)),
        means: || Message::Panes(Paning::TurnTo(Side::Right)),
    },
    Action {
        name: "pane-up",
        group: Group::Panes,
        label: words::pane_above,
        usual: Some(Chord::new(CTRL_ALT, Key::Up)),
        means: || Message::Panes(Paning::TurnTo(Side::Above)),
    },
    Action {
        name: "pane-down",
        group: Group::Panes,
        label: words::pane_below,
        usual: Some(Chord::new(CTRL_ALT, Key::Down)),
        means: || Message::Panes(Paning::TurnTo(Side::Below)),
    },
    Action {
        name: "divider-left",
        group: Group::Panes,
        label: words::move_divider_left,
        usual: Some(Chord::new(CTRL_ALT_SHIFT, Key::Left)),
        means: || Message::Panes(Paning::Grow(Side::Left)),
    },
    Action {
        name: "divider-right",
        group: Group::Panes,
        label: words::move_divider_right,
        usual: Some(Chord::new(CTRL_ALT_SHIFT, Key::Right)),
        means: || Message::Panes(Paning::Grow(Side::Right)),
    },
    Action {
        name: "divider-up",
        group: Group::Panes,
        label: words::move_divider_up,
        usual: Some(Chord::new(CTRL_ALT_SHIFT, Key::Up)),
        means: || Message::Panes(Paning::Grow(Side::Above)),
    },
    Action {
        name: "divider-down",
        group: Group::Panes,
        label: words::move_divider_down,
        usual: Some(Chord::new(CTRL_ALT_SHIFT, Key::Down)),
        means: || Message::Panes(Paning::Grow(Side::Below)),
    },
    Action {
        name: "even-panes",
        group: Group::Panes,
        label: words::make_panes_equal,
        usual: Some(Chord::new(CTRL_ALT, Key::Letter('0'))),
        means: || Message::Panes(Paning::EvenOut),
    },
    Action {
        name: "fill-the-tab",
        group: Group::Panes,
        label: words::maximize_pane,
        usual: Some(Chord::new(CTRL_SHIFT, Key::Enter)),
        means: || Message::Panes(Paning::Fill(PaneId::another())),
    },
    Action {
        name: "pane-to-tab",
        group: Group::Panes,
        label: words::move_to_new_tab,
        usual: None,
        means: || Message::Panes(Paning::MoveToATab(PaneId::another())),
    },
    Action {
        name: "type-in-all",
        group: Group::Panes,
        label: words::type_in_all_panes,
        usual: Some(Chord::new(CTRL_SHIFT, Key::Letter('i'))),
        means: || Message::Panes(Paning::TypeInAll),
    },
    Action {
        name: "scroll-page-up",
        group: Group::Scrolling,
        label: words::scroll_up,
        usual: Some(Chord::new(SHIFT, Key::PageUp)),
        means: || Message::Scroll(Scroll::PageUp),
    },
    Action {
        name: "scroll-page-down",
        group: Group::Scrolling,
        label: words::scroll_down,
        usual: Some(Chord::new(SHIFT, Key::PageDown)),
        means: || Message::Scroll(Scroll::PageDown),
    },
    Action {
        name: "scroll-to-the-top",
        group: Group::Scrolling,
        label: words::scroll_to_the_top,
        usual: Some(Chord::new(SHIFT, Key::Home)),
        means: || Message::Scroll(Scroll::ToTheTop),
    },
    Action {
        name: "scroll-to-the-bottom",
        group: Group::Scrolling,
        label: words::scroll_to_the_bottom,
        usual: Some(Chord::new(SHIFT, Key::End)),
        means: || Message::Scroll(Scroll::ToTheBottom),
    },
    Action {
        name: "clear-scrollback",
        group: Group::Scrolling,
        label: words::clear_scrollback,
        usual: Some(Chord::new(CTRL_SHIFT, Key::Letter('k'))),
        means: || Message::ClearTheScrollback,
    },
    Action {
        name: "previous-prompt",
        group: Group::Prompts,
        label: words::previous_prompt,
        usual: Some(Chord::new(CTRL_SHIFT, Key::Left)),
        means: || Message::Reach(Reach::OlderPrompt),
    },
    Action {
        name: "next-prompt",
        group: Group::Prompts,
        label: words::next_prompt,
        usual: Some(Chord::new(CTRL_SHIFT, Key::Right)),
        means: || Message::Reach(Reach::NewerPrompt),
    },
    Action {
        name: "copy-output",
        group: Group::Prompts,
        label: words::copy_last_output,
        usual: Some(Chord::new(CTRL_SHIFT, Key::Letter('o'))),
        means: || Message::Reach(Reach::CopyOutput(Output::Last)),
    },
    Action {
        name: "select-output",
        group: Group::Prompts,
        label: words::select_last_output,
        usual: None,
        means: || Message::Reach(Reach::SelectOutput(Output::Last)),
    },
    Action {
        name: "larger-text",
        group: Group::Zoom,
        label: words::larger_text,
        usual: Some(Chord::new(CTRL, Key::Letter('+'))),
        means: || Message::Zoom(1),
    },
    Action {
        name: "smaller-text",
        group: Group::Zoom,
        label: words::smaller_text,
        usual: Some(Chord::new(CTRL, Key::Letter('-'))),
        means: || Message::Zoom(-1),
    },
    Action {
        name: "text-as-set",
        group: Group::Zoom,
        label: words::text_of_usual_size,
        usual: Some(Chord::new(CTRL, Key::Letter('0'))),
        means: || Message::UsualZoom,
    },
];

pub const fn name_of(message: &Message) -> Option<&'static str> {
    Some(match message {
        Message::Copy => "copy",
        Message::Paste => "paste",
        Message::PastePrimary => "paste-selection",
        Message::SelectAll => "select-all",
        Message::NewTab => "open-tab",
        Message::NewWindow => "open-window",
        Message::FillTheScreen => "full-screen",
        Message::There(There::Tab) => "open-tab-there",
        Message::There(There::Window) => "open-window-there",
        Message::There(There::Split(Side::Right)) => "split-right-there",
        Message::There(There::Split(Side::Below)) => "split-down-there",
        Message::Carry(Carry::ChooseFiles) => "send-files",
        Message::CloseTheTab => "close-tab",
        Message::NextTab => "next-tab",
        Message::PreviousTab => "previous-tab",
        Message::ClearTheScrollback => "clear-scrollback",
        Message::Scroll(Scroll::PageUp) => "scroll-page-up",
        Message::Scroll(Scroll::PageDown) => "scroll-page-down",
        Message::Scroll(Scroll::ToTheTop) => "scroll-to-the-top",
        Message::Scroll(Scroll::ToTheBottom) => "scroll-to-the-bottom",
        Message::Zoom(1) => "larger-text",
        Message::Zoom(-1) => "smaller-text",
        Message::UsualZoom => "text-as-set",
        Message::Find(Find::Open) => "search",
        Message::Reach(Reach::ByLetters) => "open-by-letters",
        Message::Reach(Reach::OlderPrompt) => "previous-prompt",
        Message::Reach(Reach::NewerPrompt) => "next-prompt",
        Message::Reach(Reach::CopyOutput(Output::Last)) => "copy-output",
        Message::Reach(Reach::SelectOutput(Output::Last)) => "select-output",
        Message::Panes(paning) => return name_of_paning(paning),
        _ => return None,
    })
}

const fn name_of_paning(paning: &Paning) -> Option<&'static str> {
    Some(match paning {
        Paning::Split(Side::Right) => "split-right",
        Paning::Split(Side::Below) => "split-down",
        Paning::TurnTo(Side::Left) => "pane-left",
        Paning::TurnTo(Side::Right) => "pane-right",
        Paning::TurnTo(Side::Above) => "pane-up",
        Paning::TurnTo(Side::Below) => "pane-down",
        Paning::Grow(Side::Left) => "divider-left",
        Paning::Grow(Side::Right) => "divider-right",
        Paning::Grow(Side::Above) => "divider-up",
        Paning::Grow(Side::Below) => "divider-down",
        Paning::EvenOut => "even-panes",
        Paning::Fill(_) => "fill-the-tab",
        Paning::MoveToATab(_) => "pane-to-tab",
        Paning::TypeInAll => "type-in-all",
        Paning::Close(_) => "close-tab",
        _ => return None,
    })
}

fn action(name: &str) -> Option<&'static Action> {
    ALL.iter().find(|action| action.name == name)
}

pub fn chord_for(name: &str, keys: &Keys) -> Option<Chord> {
    if let Some(chosen) = keys.get(name) {
        return Some(*chosen);
    }

    let usual = action(name)?.usual?;

    (!keys.values().any(|taken| *taken == usual)).then_some(usual)
}

pub fn as_chosen(commands: Vec<Command<Message>>, keys: &Keys) -> Vec<Command<Message>> {
    commands
        .into_iter()
        .map(|command| match name_of(&command.means) {
            Some(name) => Command {
                chord: chord_for(name, keys),
                ..command
            },
            None => command,
        })
        .collect()
}

pub fn in_a_menu(mut menu: Vec<Vec<Entry<Message>>>, keys: &Keys) -> Vec<Vec<Entry<Message>>> {
    for entry in menu.iter_mut().flatten() {
        if let Some(name) = name_of(&entry.means) {
            entry.chords = chord_for(name, keys)
                .map(|chord| chord.told().replace(" + ", "+"))
                .into_iter()
                .collect();
        }
    }

    menu
}

fn is_without_modifier(chord: Chord) -> bool {
    let without_modifier = (chord.held & !Modifiers::SHIFT).is_empty();
    let is_usual_non_letter = !matches!(chord.key, Key::Letter(_))
        && ALL.iter().any(|action| action.usual == Some(chord));

    without_modifier && !matches!(chord.key, Key::Function(_)) && !is_usual_non_letter
}

fn is_needed_by_shell(chord: Chord) -> bool {
    chord.held == Modifiers::CONTROL
        && matches!(chord.key, Key::Letter(letter) if letter.is_alphabetic())
}

pub fn struck(name: &'static str, chord: Option<Chord>, settings: &Settings) -> Struck {
    let Some(chord) = chord else {
        return Struck::Free;
    };

    if is_without_modifier(chord) {
        return Struck::Needed;
    }

    if is_needed_by_shell(chord) {
        return Struck::Shell;
    }

    let keys = &settings.terminal.keys;

    if chord_for(name, keys) == Some(chord) {
        return Struck::Free;
    }

    if settings.keys.taken(chord).is_some() {
        return Struck::Desktop(chord);
    }

    if let Some(other) = ALL
        .iter()
        .find(|other| other.name != name && chord_for(other.name, keys) == Some(chord))
    {
        let question = Question::new(
            words::keys_taken_title(keys_in_words(&chord.to_string())),
            words::keys_taken_body((other.label)()),
            words::keys_use_here(),
            Message::Keys(Keying::Bind(name, Some(chord))),
        )
        .or(words::cancel());

        return Struck::Taken(Box::new(question));
    }

    Struck::Free
}

pub fn bind(name: &'static str, chord: Option<Chord>) -> Change {
    Change::by(move |settings| {
        let keys = &mut settings.terminal.keys;

        match chord {
            None => {
                keys.remove(name);
            }

            Some(chord) => {
                keys.retain(|other, existing| other == name || *existing != chord);

                if action(name).and_then(|action| action.usual) == Some(chord) {
                    keys.remove(name);
                } else {
                    keys.insert(name.to_owned(), chord);
                }
            }
        }
    })
}

pub fn reset(name: &'static str) -> Change {
    Change::by(move |settings| {
        settings.terminal.keys.remove(name);
    })
}

pub fn reset_all() -> Change {
    Change::by(|settings| {
        settings.terminal.keys.clear();
    })
}

pub fn page(settings: &Settings) -> Element<Message> {
    const WIDE: f32 = 640.0;
    const ACROSS: f32 = 16.0;
    const DOWN: f32 = 16.0;

    let keys = &settings.terminal.keys;
    let reset_all = (!keys.is_empty()).then(|| {
        in_a_card::button(
            "reset all shortcuts",
            words::reset_all(),
            (Tone::Plain, None),
            Some(Message::Keys(Keying::ResetAll)),
        )
    });
    let head = in_a_card::back_head(
        Message::Keys(Keying::Close),
        words::back(),
        words::keyboard_shortcuts(),
        reset_all,
    );

    let mut sheet = Sheet::of(settings);

    for group in Group::ALL {
        let rows: Vec<Row<Message>> = ALL
            .iter()
            .filter(|action| action.group == group)
            .map(|action| row(&mut sheet, keys, action))
            .collect();

        sheet.group(group.name(), rows);
    }

    let groups = sheet.groups.into_iter().map(SheetGroup::view);
    let page = Element::column([head].into_iter().chain(groups).collect());

    Element::stacked(vec![Element::scrolled(
        "own settings keys",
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

fn row(sheet: &mut Sheet<Message>, keys: &Keys, action: &'static Action) -> Row<Message> {
    let chords = chord_for(action.name, keys).into_iter().collect();
    let undo = keys
        .contains_key(action.name)
        .then_some(Message::Keys(Keying::Reset(action.name)));
    let name = action.name;

    sheet.chords((action.label)(), chords, undo, move |chord| {
        Message::Keys(Keying::Strike(name, chord))
    })
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, env, fs, path::PathBuf, process};

    use vde_core::Chord;
    use vde_toolkit::{
        Command,
        config::Settings,
        widgets::{Icon, PaneId, Side},
    };
    use vde_vt::Scroll;

    use super::{
        ALL, Keys, Struck, as_chosen, bind, chord_for, in_a_menu, name_of, reset, reset_all, struck,
    };
    use crate::{
        app::{Carry, Find, Message, Paning, Reach, There},
        pane::Output,
    };

    fn chord(text: &str) -> Chord {
        text.parse().unwrap()
    }

    struct TempFile(PathBuf);

    impl TempFile {
        fn new(name: &str, text: &str) -> Self {
            let folder =
                env::temp_dir().join(format!("vde-terminal-keys-{name}-{}", process::id()));

            fs::create_dir_all(&folder).unwrap();

            let path = folder.join("settings.toml");

            fs::write(&path, text).unwrap();
            Self(path)
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            if let Some(parent) = self.0.parent() {
                let _ = fs::remove_dir_all(parent);
            }
        }
    }

    #[test]
    fn name_of_and_the_list_agree_with_each_other() {
        let mut names = BTreeSet::new();
        let mut usuals = BTreeSet::new();
        let settings = Settings::default();

        for action in ALL {
            assert!(names.insert(action.name), "duplicate name {}", action.name);
            assert!(!(action.label)().is_empty(), "empty label {}", action.name);
            assert_eq!(name_of(&(action.means)()), Some(action.name));

            if let Some(usual) = action.usual {
                assert!(usuals.insert(usual), "duplicate usual chord {usual}");
                assert!(
                    matches!(struck(action.name, Some(usual), &settings), Struck::Free),
                    "usual chord {usual} for {} was refused",
                    action.name
                );
            }
        }

        let all_named = [
            Message::Copy,
            Message::Paste,
            Message::PastePrimary,
            Message::SelectAll,
            Message::NewTab,
            Message::NewWindow,
            Message::FillTheScreen,
            Message::There(There::Tab),
            Message::There(There::Window),
            Message::There(There::Split(Side::Right)),
            Message::There(There::Split(Side::Below)),
            Message::Carry(Carry::ChooseFiles),
            Message::CloseTheTab,
            Message::NextTab,
            Message::PreviousTab,
            Message::ClearTheScrollback,
            Message::Scroll(Scroll::PageUp),
            Message::Scroll(Scroll::PageDown),
            Message::Scroll(Scroll::ToTheTop),
            Message::Scroll(Scroll::ToTheBottom),
            Message::Zoom(1),
            Message::Zoom(-1),
            Message::UsualZoom,
            Message::Find(Find::Open),
            Message::Reach(Reach::ByLetters),
            Message::Reach(Reach::OlderPrompt),
            Message::Reach(Reach::NewerPrompt),
            Message::Reach(Reach::CopyOutput(Output::Last)),
            Message::Reach(Reach::SelectOutput(Output::Last)),
            Message::Panes(Paning::Split(Side::Right)),
            Message::Panes(Paning::Split(Side::Below)),
            Message::Panes(Paning::TurnTo(Side::Left)),
            Message::Panes(Paning::TurnTo(Side::Right)),
            Message::Panes(Paning::TurnTo(Side::Above)),
            Message::Panes(Paning::TurnTo(Side::Below)),
            Message::Panes(Paning::Grow(Side::Left)),
            Message::Panes(Paning::Grow(Side::Right)),
            Message::Panes(Paning::Grow(Side::Above)),
            Message::Panes(Paning::Grow(Side::Below)),
            Message::Panes(Paning::EvenOut),
            Message::Panes(Paning::Fill(PaneId::another())),
            Message::Panes(Paning::MoveToATab(PaneId::another())),
            Message::Panes(Paning::TypeInAll),
            Message::Panes(Paning::Close(PaneId::another())),
        ];

        let mut seen = BTreeSet::new();

        for message in &all_named {
            let name = name_of(message).expect("every named message has a name");

            assert!(names.contains(name), "{name} missing from ALL");

            seen.insert(name);
        }

        assert_eq!(seen, names);
    }

    #[test]
    fn a_chosen_key_takes_the_place_of_the_usual_one_everywhere() {
        let keys = Keys::from([("copy".to_owned(), chord("ctrl+shift+v"))]);
        let command = |means| Command::new(Icon::Copy, "", means);

        let chosen: Vec<Option<Chord>> = as_chosen(
            vec![
                command(Message::Copy),
                command(Message::Paste),
                command(Message::NewTab),
            ],
            &keys,
        )
        .into_iter()
        .map(|command| command.chord)
        .collect();

        assert_eq!(
            chosen,
            [
                Some(chord("ctrl+shift+v")),
                None,
                Some(chord("ctrl+shift+t"))
            ]
        );

        let menu = in_a_menu(
            vec![vec![
                command(Message::Copy).into(),
                command(Message::Paste).into(),
            ]],
            &keys,
        );

        assert_eq!(menu[0][0].chords, ["Ctrl+Shift+V"]);
        assert!(menu[0][1].chords.is_empty());
    }

    #[test]
    fn refused_keys_and_desktop_keys_are_rejected_and_allowed_ones_pass() {
        let settings = Settings::default();

        for refused in ["a", "shift+a", "enter", "space", "home", "insert", "left"] {
            assert!(
                matches!(
                    struck("copy", Some(chord(refused)), &settings),
                    Struck::Needed
                ),
                "{refused} should be refused as needed for typing"
            );
        }

        for shell in ["ctrl+c", "ctrl+d", "ctrl+z", "ctrl+l", "ctrl+r"] {
            assert!(
                matches!(struck("copy", Some(chord(shell)), &settings), Struck::Shell),
                "{shell} should be refused as needed by the shell"
            );
        }

        for desktop in ["super+l", "ctrl+alt+backspace", "super+1"] {
            assert!(
                matches!(
                    struck("copy", Some(chord(desktop)), &settings),
                    Struck::Desktop(_)
                ),
                "{desktop} should be reported as taken by the desktop"
            );
        }

        for allowed in ["f2", "shift+f3", "ctrl+alt+c", "alt+c", "ctrl+shift+y"] {
            assert!(
                matches!(
                    struck("copy", Some(chord(allowed)), &settings),
                    Struck::Free
                ),
                "{allowed} should be allowed"
            );
        }

        assert!(matches!(
            struck("copy", Some(chord("shift+insert")), &settings),
            Struck::Taken(_)
        ));
        assert!(matches!(
            struck("paste-selection", Some(chord("shift+insert")), &settings),
            Struck::Free
        ));
        assert!(matches!(
            struck("larger-text", Some(chord("ctrl+plus")), &settings),
            Struck::Free
        ));
    }

    #[test]
    fn taken_terminal_keys_ask_and_binding_takes_them_over() {
        let mut settings = Settings::default();

        let Struck::Taken(question) = struck("copy", Some(chord("ctrl+shift+v")), &settings) else {
            panic!("expected taken question");
        };

        assert!(question.about.contains("Paste"));

        bind("copy", Some(chord("ctrl+shift+v"))).make(&mut settings);

        assert_eq!(
            chord_for("copy", &settings.terminal.keys),
            Some(chord("ctrl+shift+v"))
        );
        assert_eq!(chord_for("paste", &settings.terminal.keys), None);

        let Struck::Taken(question) = struck("paste", Some(chord("ctrl+shift+v")), &settings)
        else {
            panic!("expected taken question for copy");
        };

        assert!(question.about.contains("Copy"));

        bind("paste", Some(chord("ctrl+shift+v"))).make(&mut settings);

        assert!(settings.terminal.keys.is_empty());
        assert_eq!(
            chord_for("copy", &settings.terminal.keys),
            Some(chord("ctrl+shift+c"))
        );
        assert_eq!(
            chord_for("paste", &settings.terminal.keys),
            Some(chord("ctrl+shift+v"))
        );
    }

    #[test]
    fn writing_going_back_and_reading_an_older_file_all_hold() {
        let file = TempFile::new(
            "older",
            "[terminal.keys]\ncopy = \"ctrl+alt+c\"\nselect-output = \"f9\"\n",
        );

        let read = Settings::read(&file.0).unwrap();

        assert_eq!(
            chord_for("copy", &read.terminal.keys),
            Some(chord("ctrl+alt+c"))
        );
        assert_eq!(
            chord_for("select-output", &read.terminal.keys),
            Some(chord("f9"))
        );

        Settings::change_at(&file.0, |settings| {
            bind("open-tab", Some(chord("ctrl+alt+t"))).make(settings);
        })
        .unwrap();

        let written = fs::read_to_string(&file.0).unwrap();

        assert!(written.contains("open-tab = \"ctrl+alt+t\""));

        Settings::change_at(&file.0, |settings| {
            reset("open-tab").make(settings);
        })
        .unwrap();

        let after_reset = Settings::read(&file.0).unwrap();
        let written = fs::read_to_string(&file.0).unwrap();

        assert!(!after_reset.terminal.keys.contains_key("open-tab"));
        assert!(!written.contains("open-tab"));

        Settings::change_at(&file.0, |settings| {
            reset_all().make(settings);
        })
        .unwrap();

        let after_all = Settings::read(&file.0).unwrap();

        assert!(after_all.terminal.keys.is_empty());
    }
}
