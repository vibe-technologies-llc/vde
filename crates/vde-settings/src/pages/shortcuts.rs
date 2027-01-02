use std::rc::Rc;

use vde_config::{
    AskedFor, Bindings, Does, Fixed, Numbered, Settings, SuperAlone, SuperScroll, Taken,
};
use vde_core::{Chord, Holding};
use vde_programs::Entry;
use vde_toolkit::{
    Drops, Element, Setting, Tone, in_a_card,
    widgets::{self, Icon, Question, keys_in_words},
};
use vde_words::common;

use crate::{
    Message, SettingsApp,
    pages::parts::Part,
    sheet::{Change, Row, Sheet},
    words,
};

pub const PROGRAM: &str = "program for a key";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Group {
    Windows,
    Desktops,
    Programs,
    Pictures,
    Media,
    Magnifier,
    Pointer,
}

impl Group {
    fn name(self) -> &'static str {
        match self {
            Self::Windows => words::group_windows(),
            Self::Desktops => words::group_desktops(),
            Self::Programs => words::shortcuts_group_programs(),
            Self::Pictures => words::shortcuts_group_pictures(),
            Self::Media => words::shortcuts_group_media(),
            Self::Magnifier => words::ease_group_magnifier(),
            Self::Pointer => words::ease_group_without_a_mouse(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wanted {
    Does(Does),
    Begins {
        command: String,
        before: Option<Chord>,
    },
    AskedFor {
        program: String,
        id: String,
        asked: AskedFor,
    },
}

#[derive(Debug, Default)]
pub struct Shortcuts {
    pub programs: Vec<Entry>,
    adding: Vec<String>,
}

#[derive(Debug)]
pub enum Struck {
    Needed,
    Always(Fixed),
    Taken(Box<Question<Message>>),
    Missed(Box<Question<Message>>),
    Free,
}

impl Wanted {
    fn is_there(&self, keys: &Bindings, chord: Chord) -> bool {
        match self {
            Self::Does(does) => keys.of(*does).contains(&chord),
            Self::Begins { before, .. } => *before == Some(chord),
            Self::AskedFor { asked, .. } => asked.keys == Some(chord),
        }
    }

    pub fn change(&self, chord: Option<Chord>) -> Change {
        let wanted = self.clone();

        Change::by(move |settings| {
            let keys = &mut settings.keys;

            match &wanted {
                Self::Does(does) => keys.change(*does, chord.into_iter().collect()),

                Self::Begins { command, before } => {
                    if let Some(before) = before {
                        keys.programs.remove(before);
                    }

                    if let Some(chord) = chord {
                        keys.begin(command.clone(), chord);
                    }
                }

                Self::AskedFor { program, id, asked } => keys.ask(
                    program,
                    id,
                    AskedFor {
                        about: asked.about.clone(),
                        keys: chord,
                    },
                ),
            }
        })
    }
}

impl Shortcuts {
    pub fn add(&mut self, command: String) {
        if !command.trim().is_empty() && !self.adding.contains(&command) {
            self.adding.push(command);
        }
    }

    pub fn was_given(&mut self, wanted: &Wanted) {
        if let Wanted::Begins {
            command,
            before: None,
        } = wanted
        {
            self.adding.retain(|adding| adding != command);
        }
    }

    pub fn struck(&self, wanted: Wanted, chord: Option<Chord>, settings: &Settings) -> Struck {
        let keys = &settings.keys;
        let Some(chord) = chord else {
            return Struck::Free;
        };

        if chord.is_needed_to_type() && !chord.can_be_spared_when_typing() {
            return Struck::Needed;
        }

        if wanted.is_there(keys, chord) {
            return Struck::Free;
        }

        match keys.taken(chord) {
            None if chord.can_be_spared_when_typing() => {
                let question = Question::new(
                    words::shortcuts_missed_title(keys_in_words(&chord.to_string())),
                    words::shortcuts_missed_body().to_owned(),
                    words::shortcuts_use_here(),
                    Message::Bind(wanted, Some(chord)),
                );

                Struck::Missed(Box::new(question.or(words::shortcuts_leave_it())))
            }

            None => Struck::Free,
            Some(Taken::Always(fixed)) => Struck::Always(fixed),

            Some(taken) => {
                let question = Question::new(
                    words::shortcuts_taken_title(keys_in_words(&chord.to_string())),
                    words::shortcuts_taken_body(self.told(&taken, settings.windows.are_arranged)),
                    words::shortcuts_use_here(),
                    Message::Bind(wanted, Some(chord)),
                );

                Struck::Taken(Box::new(question.or(words::shortcuts_leave_it())))
            }
        }
    }

    pub fn told(&self, taken: &Taken, are_arranged: bool) -> String {
        match taken {
            Taken::Always(fixed) => told_of_the_fixed(*fixed).0.to_owned(),

            Taken::Does(does) => {
                let (group, name) = (told(*does).0, name_of(*does, are_arranged));

                if matches!(group, Group::Windows | Group::Desktops) {
                    format!("{}: {}", group.name(), name)
                } else {
                    name.to_owned()
                }
            }

            Taken::Begins(command) => self.name_of(command),

            Taken::AskedForBy { program, about } => {
                format!("{}: {about}", self.name_of_a_window(program))
            }

            Taken::Numbered(numbered, number) => {
                words::shortcuts_numbered(told_of_numbers(*numbered), number)
            }
        }
    }

    pub fn program_of(&self, asked: &Message) -> Option<&Entry> {
        match asked {
            Message::AddAKeyFor(command) => self.program_begun_by(command),
            _ => None,
        }
    }

    pub fn program_called(&self, name: &str) -> Option<&Entry> {
        called(&self.programs, name)
    }

    fn program_begun_by(&self, command: &str) -> Option<&Entry> {
        let id = id_of(command);

        self.programs.iter().find(|entry| entry.id == id)
    }

    fn name_of(&self, command: &str) -> String {
        self.program_begun_by(command)
            .map_or_else(|| id_of(command).to_owned(), |entry| entry.name.clone())
    }

    fn name_of_a_window(&self, program: &str) -> String {
        match vde_programs::of_a_window(&self.programs, program) {
            Some(entry) => entry.name.clone(),
            None if program.is_empty() => words::shortcuts_unnamed_programs().to_owned(),
            None => program.to_owned(),
        }
    }

    pub fn options(&self, typed: &str) -> Vec<(String, Message)> {
        let typed = typed.trim();
        let own = (!typed.is_empty()).then(|| {
            (
                words::shortcuts_run_command(typed),
                Message::AddAKeyFor(typed.to_owned()),
            )
        });

        self.programs
            .iter()
            .map(|entry| (entry.name.clone(), Message::AddAKeyFor(entry.file())))
            .chain(own)
            .collect()
    }
}

fn id_of(command: &str) -> &str {
    command.strip_suffix(".desktop").unwrap_or(command)
}

pub fn why_needed() -> &'static str {
    words::shortcuts_why_needed()
}

pub fn why_always(fixed: Fixed) -> String {
    let (does, _) = told_of_the_fixed(fixed);

    words::shortcuts_why_always(vde_words::mid_sentence(does))
}

pub fn called<'a>(programs: &'a [Entry], name: &str) -> Option<&'a Entry> {
    programs
        .iter()
        .find(|entry| entry.name.eq_ignore_ascii_case(name))
        .or_else(|| vde_programs::of_a_window(programs, name))
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp, part: Option<Part>) {
    let keys = sheet.now(|settings| &mut settings.keys);

    match part {
        Some(Part::OwnKeys) => of_ones_own(sheet, app, &keys),
        Some(Part::FixedKeys) => sheet.group("", the_fixed()),
        Some(Part::DesktopKeys) => of_a_group(sheet, Group::Desktops, &keys),
        Some(Part::AppKeys) => of_a_group(sheet, Group::Programs, &keys),
        Some(Part::ScreenshotKeys) => of_a_group(sheet, Group::Pictures, &keys),
        Some(Part::MediaKeys) => of_a_group(sheet, Group::Media, &keys),
        Some(Part::MagnifierKeys) => of_a_group(sheet, Group::Magnifier, &keys),
        _ => of_a_group(sheet, Group::Windows, &keys),
    }

    if part != Some(Part::FixedKeys) {
        sheet.note(words::shortcuts_how_to());
    }
}

pub fn head() -> Element<Message> {
    in_a_card::acting(
        "add a shortcut",
        Icon::Plus,
        words::shortcuts_add(),
        Message::Part(Part::OwnKeys),
    )
    .raises(PROGRAM)
}

const fn is_about_snapping(does: Does) -> bool {
    matches!(
        does,
        Does::StepLeft
            | Does::StepRight
            | Does::StepUp
            | Does::StepDown
            | Does::SendLeft
            | Does::SendRight
            | Does::SendUp
            | Does::SendDown
    )
}

fn of_ones_own(sheet: &mut Sheet, app: &SettingsApp, keys: &Bindings) {
    sheet.group("", own(keys, app));

    for (program, asked) in &keys.asked {
        let rows = asked
            .iter()
            .map(|(id, asked)| asked_for(program, id, asked, app))
            .collect();

        sheet.group(app.shortcuts.name_of_a_window(program), rows);
    }
}

fn of_a_group(sheet: &mut Sheet, group: Group, keys: &Bindings) {
    let mut before: Vec<Row> = Vec::new();

    if group == Group::Programs {
        let alone = [
            (words::shortcuts_start_menu(), SuperAlone::Menu),
            (words::shortcuts_all_windows(), SuperAlone::AllWindows),
            (words::nothing(), SuperAlone::Nothing),
        ]
        .map(|(name, alone)| (name.to_owned(), alone))
        .to_vec();

        before.push(sheet.drops(
            words::shortcuts_super_alone_opens(),
            "",
            alone,
            |settings| &mut settings.keys.super_alone,
        ));
        before.push(with_a_number(keys, Numbered::Button));
    }

    let does: Vec<Does> = Does::ALL
        .into_iter()
        .filter(|does| told(*does).0 == group)
        .collect();
    let (snaps, others): (Vec<Does>, Vec<Does>) =
        does.into_iter().partition(|does| is_about_snapping(*does));

    before.extend(others.into_iter().map(|does| row_of(sheet, keys, does)));
    sheet.group("", before);

    if group == Group::Windows {
        let are_arranged = sheet.now(|settings| &mut settings.windows.are_arranged);
        let name = if are_arranged {
            words::shortcuts_focus_and_move()
        } else {
            words::shortcuts_snap_and_move()
        };
        let rows = snaps
            .into_iter()
            .map(|does| row_of(sheet, keys, does))
            .collect();

        sheet.group(name, rows);
    }

    if group == Group::Desktops {
        let wheel = [
            (words::shortcuts_scroll_magnifies(), SuperScroll::Magnifies),
            (words::shortcuts_scroll_desktops(), SuperScroll::Desktops),
        ]
        .map(|(name, scroll)| (name.to_owned(), scroll))
        .to_vec();
        let numbers = Numbered::ALL
            .into_iter()
            .filter(|numbered| *numbered != Numbered::Button)
            .map(|numbered| with_a_number(keys, numbered))
            .collect::<Vec<_>>();
        let scroll = sheet.drops(words::shortcuts_super_scroll(), "", wheel, |settings| {
            &mut settings.keys.super_scroll
        });

        sheet.group(
            words::shortcuts_numbers_and_wheel(),
            numbers.into_iter().chain([scroll]).collect(),
        );
    }
}

fn the_fixed() -> Vec<Row> {
    Fixed::ALL
        .into_iter()
        .map(|fixed| {
            let (does, by) = told_of_the_fixed(fixed);

            Row::of(
                does,
                by,
                Element::apart(
                    12,
                    vec![in_a_card::words(does, ""), Element::toned(by, Tone::Faint)],
                ),
            )
        })
        .collect()
}

pub fn row_of(sheet: &mut Sheet, keys: &Bindings, does: Does) -> Row {
    let undo = keys
        .unless_usual(does)
        .map(|_| back_to_the_usual(does).into());

    let are_arranged = sheet.now(|settings| &mut settings.windows.are_arranged);

    sheet.chords(
        name_of(does, are_arranged),
        keys.of(does),
        undo,
        move |chord| Message::Strike(Wanted::Does(does), chord),
    )
}

fn back_to_the_usual(does: Does) -> Change {
    Change::by(move |settings| settings.keys.change(does, does.usual()))
}

fn own(keys: &Bindings, app: &SettingsApp) -> Vec<Row> {
    const BETWEEN: u16 = 12;

    let SettingsApp {
        shortcuts, faces, ..
    } = app;

    let row = |command: &str, before: Option<Chord>| {
        let name = shortcuts.name_of(command);
        let about = if before.is_some() {
            ""
        } else {
            words::shortcuts_click_to_press()
        };
        let wanted = Wanted::Begins {
            command: command.to_owned(),
            before,
        };
        let struck = wanted.clone();
        let chords = Setting::Chords {
            chords: before.into_iter().collect(),
            struck: Rc::new(move |chord| Message::Strike(struck.clone(), chord)),
        };

        let parts = vec![
            Element::setting(name.clone(), about, chords, None),
            in_a_card::taking_away(words::take_it_away(), Some(Message::Bind(wanted, None))),
        ];

        Row::of(
            &name,
            command,
            faces.in_a_card_beside(
                shortcuts.program_begun_by(command),
                Element::apart(BETWEEN, parts),
            ),
        )
    };
    let add = Row::of(
        words::shortcuts_add(),
        words::shortcuts_add_search(),
        in_a_card::adding("add a shortcut", words::shortcuts_add(), PROGRAM),
    );

    keys.programs
        .iter()
        .map(|(chord, command)| row(command, Some(*chord)))
        .chain(shortcuts.adding.iter().map(|command| row(command, None)))
        .chain([add])
        .collect()
}

fn asked_for(program: &str, id: &str, asked: &AskedFor, app: &SettingsApp) -> Row {
    let entry = vde_programs::of_a_window(&app.shortcuts.programs, program);
    let wanted = Wanted::AskedFor {
        program: program.to_owned(),
        id: id.to_owned(),
        asked: asked.clone(),
    };
    let chords = Setting::Chords {
        chords: asked.keys.into_iter().collect(),
        struck: Rc::new(move |chord| Message::Strike(wanted.clone(), chord)),
    };
    let (program, id) = (program.to_owned(), id.to_owned());

    let forget = Change::by(move |settings| settings.keys.forget(&program, &id));

    Row::of(
        &asked.about,
        "",
        app.faces.in_a_card_beside(
            entry,
            Element::apart(
                12,
                vec![
                    Element::setting(asked.about.clone(), "", chords, None),
                    in_a_card::taking_away(words::shortcuts_forget_asked(), Some(forget.into())),
                ],
            ),
        ),
    )
}

fn with_a_number(keys: &Bindings, numbered: Numbered) -> Row {
    const HELD: [&str; 9] = [
        "super",
        "ctrl+super",
        "alt+super",
        "shift+super",
        "ctrl+shift+super",
        "ctrl+alt",
        "alt",
        "ctrl",
        "",
    ];

    let shown = |held: Holding| {
        if held.0.is_empty() {
            common::none().to_owned()
        } else {
            format!("{} + 1 … 9, 0", keys_in_words(&held.to_string()))
        }
    };
    let now = keys.numbers.of(numbered);
    let changed = move |held: Holding| {
        Change::by(move |settings: &mut Settings| settings.keys.numbers.change(numbered, held))
    };

    let menu = Rc::new(move || {
        let entries = HELD
            .into_iter()
            .filter_map(|held| Holding::try_from(held.to_owned()).ok())
            .map(|held| widgets::Entry {
                means: changed(held).into(),
                icon: if held == now {
                    Icon::Check
                } else {
                    Icon::Blank
                },
                text: shown(held),
                about: String::new(),
                chords: Vec::new(),
                marked: None,
            })
            .collect();

        vec![entries]
    });
    let usual = Bindings::default().numbers.of(numbered);
    let undo = (now != usual).then(|| changed(usual).into());
    let name = told_of_numbers(numbered);
    let control = Setting::Drops {
        text: shown(now),
        drops: Drops::Menu(menu),
    };

    Row::of(name, "number", Element::setting(name, "", control, undo))
}

fn told_of_numbers(numbered: Numbered) -> &'static str {
    match numbered {
        Numbered::Button => words::shortcuts_num_button(),
        Numbered::Desktop => words::shortcuts_num_desktop(),
        Numbered::TakeToTheDesktop => words::shortcuts_num_take_to_desktop(),
    }
}

fn told_of_the_fixed(fixed: Fixed) -> (&'static str, &'static str) {
    match fixed {
        Fixed::HearsTheKeysAgain => (words::shortcuts_fixed_keys_back(), "Super + Escape"),
        Fixed::GoesToAConsole => (words::shortcuts_fixed_console(), "Ctrl + Alt + F1 … F12"),
        Fixed::Leaves => (words::shortcuts_fixed_leave(), "Ctrl + Alt + Backspace"),
    }
}

pub fn name_of(does: Does, are_arranged: bool) -> &'static str {
    match does {
        Does::StepLeft if are_arranged => words::does_focus_left(),
        Does::StepRight if are_arranged => words::does_focus_right(),
        Does::StepUp if are_arranged => words::does_focus_up(),
        Does::StepDown if are_arranged => words::does_focus_down(),
        Does::SendLeft if are_arranged => words::does_move_left(),
        Does::SendRight if are_arranged => words::does_move_right(),
        Does::SendUp if are_arranged => words::does_move_up(),
        Does::SendDown if are_arranged => words::does_move_down(),
        _ => told(does).1,
    }
}

fn told(does: Does) -> (Group, &'static str) {
    match does {
        Does::SwitchWindows => (Group::Windows, words::does_switch_windows()),
        Does::SwitchWindowsBack => (Group::Windows, words::does_switch_windows_back()),
        Does::SwitchWindowsOfTheProgram => (Group::Windows, words::does_switch_app()),
        Does::SwitchWindowsOfTheProgramBack => (Group::Windows, words::does_switch_app_back()),
        Does::Close => (Group::Windows, common::close()),
        Does::Minimize => (Group::Windows, words::does_minimize()),
        Does::Maximize => (Group::Windows, words::does_maximize()),
        Does::FillTheScreen => (Group::Windows, words::does_fill_screen()),
        Does::StayOnTop => (Group::Windows, words::does_stay_on_top()),
        Does::SendBehind => (Group::Windows, words::does_send_behind()),
        Does::Float => (Group::Windows, words::does_float()),
        Does::TurnTheSplit => (Group::Windows, words::does_turn_split()),
        Does::ArrangeTheDesktop => (Group::Desktops, words::does_arrange_desktop()),
        Does::StepLeft => (Group::Windows, words::does_step_left()),
        Does::StepRight => (Group::Windows, words::does_step_right()),
        Does::StepUp => (Group::Windows, words::does_step_up()),
        Does::StepDown => (Group::Windows, words::does_step_down()),
        Does::SendLeft => (Group::Windows, words::does_send_left()),
        Does::SendRight => (Group::Windows, words::does_send_right()),
        Does::SendUp => (Group::Windows, words::does_send_up()),
        Does::SendDown => (Group::Windows, words::does_send_down()),
        Does::DesktopBefore => (Group::Desktops, words::does_desktop_before()),
        Does::DesktopAfter => (Group::Desktops, words::does_desktop_after()),
        Does::TakeToTheDesktopBefore => (Group::Desktops, words::does_take_desktop_before()),
        Does::TakeToTheDesktopAfter => (Group::Desktops, words::does_take_desktop_after()),
        Does::ShowAllWindows => (Group::Desktops, words::does_show_all_windows()),
        Does::ShowTheDesktop => (Group::Desktops, words::does_show_desktop()),
        Does::Search => (Group::Programs, common::search()),
        Does::Clipboard => (Group::Programs, words::clipboard()),
        Does::Emoji => (Group::Programs, words::emoji()),
        Does::Lock => (Group::Programs, common::lock()),
        Does::Files => (Group::Programs, common::files()),
        Does::Settings => (Group::Programs, common::settings()),
        Does::Terminal => (Group::Programs, words::does_terminal()),
        Does::TaskManager => (Group::Programs, words::does_task_manager()),
        Does::SecondScreen => (Group::Programs, words::second_screen()),
        Does::ScreenReader => (Group::Programs, words::does_screen_reader()),
        Does::PressByLetters => (Group::Programs, words::does_press_by_letters()),
        Does::StopMacros => (Group::Programs, words::does_stop_macros()),
        Does::ScreenKeyboard => (Group::Programs, words::does_screen_keyboard()),
        Does::PointerLeft => (Group::Pointer, words::does_pointer_left()),
        Does::PointerRight => (Group::Pointer, words::does_pointer_right()),
        Does::PointerUp => (Group::Pointer, words::does_pointer_up()),
        Does::PointerDown => (Group::Pointer, words::does_pointer_down()),
        Does::PointerClick => (Group::Pointer, words::does_pointer_click()),
        Does::PointerRightClick => (Group::Pointer, words::does_pointer_right_click()),
        Does::Picture => (Group::Pictures, words::does_picture()),
        Does::PictureOfTheScreen => (Group::Pictures, words::does_picture_screen()),
        Does::PictureOfTheWindow => (Group::Pictures, words::does_picture_window()),
        Does::Film => (Group::Pictures, words::does_film()),
        Does::PickAColor => (Group::Pictures, words::does_pick_a_color()),
        Does::Enlarge => (Group::Magnifier, words::does_enlarge()),
        Does::Reduce => (Group::Magnifier, words::does_reduce()),
        Does::UsualSize => (Group::Magnifier, words::does_usual_size()),
        Does::Louder => (Group::Media, words::does_louder()),
        Does::Quieter => (Group::Media, words::does_quieter()),
        Does::Silent => (Group::Media, words::does_silent()),
        Does::Microphone => (Group::Media, words::does_microphone()),
        Does::Brighter => (Group::Media, words::does_brighter()),
        Does::Darker => (Group::Media, words::does_darker()),
        Does::PlayOrPause => (Group::Media, words::does_play_or_pause()),
        Does::Stop => (Group::Media, common::stop()),
        Does::Next => (Group::Media, words::does_next()),
        Does::Previous => (Group::Media, words::does_previous()),
    }
}

#[cfg(test)]
mod tests {
    use vde_config::{Does, Settings};

    use super::{Shortcuts, Struck, Wanted};

    #[test]
    fn a_key_is_given_asked_about_or_refused() {
        let mut settings = Settings::default();
        let mut shortcuts = Shortcuts::default();
        let wanted = Wanted::Begins {
            command: "org.kde.kate.desktop".to_owned(),
            before: None,
        };

        shortcuts.add("org.kde.kate.desktop".to_owned());

        let struck = |settings: &Settings, chord: &str| {
            shortcuts.struck(wanted.clone(), chord.parse().ok(), settings)
        };

        assert!(matches!(struck(&settings, "k"), Struck::Needed));
        assert!(matches!(struck(&settings, "super+l"), Struck::Taken(_)));
        assert!(matches!(struck(&settings, "super+2"), Struck::Taken(_)));
        assert!(matches!(
            struck(&settings, "ctrl+alt+backspace"),
            Struck::Always(_)
        ));

        assert!(matches!(struck(&settings, "super+k"), Struck::Free));
        assert!(matches!(struck(&settings, "f7"), Struck::Free));
        assert!(matches!(struck(&settings, "home"), Struck::Missed(_)));
        assert!(matches!(struck(&settings, "super+home"), Struck::Free));
        assert!(matches!(struck(&settings, "left"), Struck::Needed));

        wanted.change("super+k".parse().ok()).make(&mut settings);

        assert_eq!(settings.keys.programs.len(), 1);

        let moved = Wanted::Begins {
            command: "org.kde.kate.desktop".to_owned(),
            before: "super+k".parse().ok(),
        };

        moved.change("super+l".parse().ok()).make(&mut settings);

        assert_eq!(settings.keys.programs.len(), 1);
        assert!(settings.keys.of(Does::Lock).is_empty());

        shortcuts.was_given(&wanted);

        assert!(shortcuts.adding.is_empty());
    }

    #[test]
    fn a_key_that_is_missed_in_a_text_is_given_once_that_was_agreed_to() {
        let mut settings = Settings::default();
        let shortcuts = Shortcuts::default();
        let home = "home".parse().ok();
        let picture = Wanted::Does(Does::Picture);
        let film = Wanted::Does(Does::Film);

        picture.change(home).make(&mut settings);

        assert_eq!(settings.keys.of(Does::Picture), Vec::from_iter(home));
        assert!(matches!(
            shortcuts.struck(picture, home, &settings),
            Struck::Free
        ));
        assert!(matches!(
            shortcuts.struck(film, home, &settings),
            Struck::Taken(_)
        ));
    }
}
