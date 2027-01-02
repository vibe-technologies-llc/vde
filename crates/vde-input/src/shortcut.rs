use evdev::KeyCode;
use vde_core::{Chord, Edge, Key, Modifiers};

use crate::{keys::Keys, steering::Steer};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Knob {
    Louder,
    Quieter,
    Silent,
    Microphone,
    Brighter,
    Darker,
    PlayOrPause,
    Stop,
    Next,
    Previous,
    Picture,
    PictureOfTheScreen,
    PictureOfTheWindow,
    Film,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Turn {
        knob: Knob,
        is_pressed: bool,
    },
    SwitchTo {
        console: u32,
    },
    Leave,
    OpenTheLauncher,
    ShowWhatWasCopied,
    PickAnEmoji,
    Lock,
    Search,
    CloseTheWindow,
    MinimizeTheWindow,
    MaximizeTheWindow,
    FillTheScreen,
    StayOnTop,
    FloatTheWindow,
    TurnTheSplit,
    ArrangeTheDesk,
    ShowTheDesk,
    ShowAllWindows,
    OpenTheFiles,
    OpenTheSettings,
    OpenATerminal,
    OpenTheTaskManager,
    ChooseWhatTheScreensShow,
    PickAColor,
    BeginAProgram {
        place: usize,
    },
    StrikeForAProgram {
        place: usize,
        is_pressed: bool,
    },
    StrikeAButton {
        place: usize,
    },
    GoToTheDesk {
        place: usize,
        takes_the_window: bool,
    },
    HearThemAgain,
    StopMacros,
    Enlarge,
    Reduce,
    ShowTheUsualSize,
    TurnTheScreenReader,
    PressByLetters,
    StepTheWindow {
        toward: Edge,
    },
    SendTheWindow {
        toward: Edge,
    },
    StepTheDesk {
        is_backwards: bool,
        takes_the_window: bool,
    },
    SwitchWindows {
        is_backwards: bool,
    },
    SwitchWindowsOfTheProgram {
        is_backwards: bool,
    },
    StrideToward {
        edge: Edge,
    },
    CloseTheChosen,
    SendTheWindowBehind,
    TakeTheWindow,
    KeepTheWindow,
    TurnTheScreenKeyboard,
    SteerThePointer {
        steer: Steer,
        is_pressed: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Numbered {
    Button,
    Desk { takes_the_window: bool },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chords {
    pub struck: Vec<(Chord, Command)>,
    pub numbered: Vec<(Modifiers, Numbered)>,
    pub super_alone: Option<Command>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Bound {
    held: Modifiers,
    code: u16,
    does: Command,
    writes_nothing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Switching {
    held: Modifiers,
    code: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shortcuts {
    bound: Vec<Bound>,
    numbered: Vec<(Modifiers, Numbered)>,
    super_alone: Option<Command>,
    controls: [bool; 2],
    alts: [bool; 2],
    supers: [bool; 2],
    shifts: [bool; 2],
    is_tapped: bool,
    switching: Option<Switching>,
    held: Vec<(u16, Command)>,
}

impl Knob {
    pub const fn takes_a_picture(self) -> bool {
        matches!(
            self,
            Self::Picture | Self::PictureOfTheScreen | Self::PictureOfTheWindow | Self::Film
        )
    }
}

impl Command {
    const fn let_go_of(self) -> Option<Self> {
        Some(match self {
            Self::Turn { knob, .. } => Self::Turn {
                knob,
                is_pressed: false,
            },
            Self::StrikeForAProgram { place, .. } => Self::StrikeForAProgram {
                place,
                is_pressed: false,
            },
            Self::SteerThePointer { steer, .. } => Self::SteerThePointer {
                steer,
                is_pressed: false,
            },
            _ => return None,
        })
    }
}

impl Numbered {
    const fn command(self, place: usize) -> Command {
        match self {
            Self::Button => Command::StrikeAButton { place },
            Self::Desk { takes_the_window } => Command::GoToTheDesk {
                place,
                takes_the_window,
            },
        }
    }
}

impl Switching {
    fn is_over(self, held: Modifiers, code: u16, is_pressed: bool) -> bool {
        if self.held.is_empty() {
            code == self.code && !is_pressed
        } else {
            !held.has(self.held)
        }
    }
}

const fn while_switching(key: KeyCode) -> Option<Command> {
    Some(match key {
        KeyCode::KEY_LEFT => Command::StrideToward { edge: Edge::Left },
        KeyCode::KEY_RIGHT => Command::StrideToward { edge: Edge::Right },
        KeyCode::KEY_UP => Command::StrideToward { edge: Edge::Top },
        KeyCode::KEY_DOWN => Command::StrideToward { edge: Edge::Bottom },
        KeyCode::KEY_DELETE => Command::CloseTheChosen,
        KeyCode::KEY_ENTER | KeyCode::KEY_KPENTER | KeyCode::KEY_SPACE => Command::TakeTheWindow,
        _ => return None,
    })
}

impl Shortcuts {
    pub fn bound(&mut self, chords: Chords, keys: &Keys) {
        self.numbered = chords
            .numbered
            .into_iter()
            .filter(|(held, _)| !held.is_empty())
            .collect();
        self.super_alone = chords.super_alone;
        self.bound = chords
            .struck
            .into_iter()
            .flat_map(|(chord, does)| {
                [
                    keys.code_of(chord.key),
                    keys.code_on_the_number_pad(chord.key),
                ]
                .into_iter()
                .flatten()
                .map(move |code| Bound {
                    held: chord.held,
                    code,
                    does,
                    writes_nothing: matches!(chord.key, Key::Media(_) | Key::PrintScreen),
                })
            })
            .collect();
    }

    pub fn let_go(&mut self) {
        *self = Self {
            bound: std::mem::take(&mut self.bound),
            numbered: std::mem::take(&mut self.numbered),
            super_alone: self.super_alone,
            ..Self::default()
        };
    }

    pub fn bound_as(&mut self, other: &Self) {
        self.bound.clone_from(&other.bound);
        self.numbered.clone_from(&other.numbered);
        self.super_alone = other.super_alone;
    }

    pub const fn is_switching(&self) -> bool {
        self.switching.is_some()
    }

    pub fn holds_super_alone(&self) -> bool {
        self.holding() == Modifiers::SUPER
    }

    fn holding(&self) -> Modifiers {
        [
            (self.controls.contains(&true), Modifiers::CONTROL),
            (self.alts[0], Modifiers::ALT),
            (self.shifts.contains(&true), Modifiers::SHIFT),
            (self.supers.contains(&true), Modifiers::SUPER),
        ]
        .into_iter()
        .filter(|(is_held, _)| *is_held)
        .fold(Modifiers::NONE, |held, (_, modifier)| held | modifier)
    }

    fn does(&self, code: u16) -> Option<Command> {
        let held = self.holding();
        let with_either_alt = if self.alts[1] {
            held | Modifiers::ALT
        } else {
            held
        };
        let mut of_this_key = self.bound.iter().filter(|bound| bound.code == code);

        of_this_key
            .clone()
            .find(|bound| {
                bound.held
                    == if bound.writes_nothing {
                        with_either_alt
                    } else {
                        held
                    }
            })
            .map(|bound| bound.does)
            .or_else(|| self.numbered_by(held, KeyCode(code)))
            .or_else(|| {
                of_this_key
                    .find(|bound| bound.writes_nothing && bound.held.is_empty())
                    .map(|bound| bound.does)
            })
    }

    fn numbered_by(&self, held: Modifiers, key: KeyCode) -> Option<Command> {
        const NUMBERS: [KeyCode; 10] = [
            KeyCode::KEY_1,
            KeyCode::KEY_2,
            KeyCode::KEY_3,
            KeyCode::KEY_4,
            KeyCode::KEY_5,
            KeyCode::KEY_6,
            KeyCode::KEY_7,
            KeyCode::KEY_8,
            KeyCode::KEY_9,
            KeyCode::KEY_0,
        ];

        let place = NUMBERS.iter().position(|known| *known == key)?;

        self.numbered
            .iter()
            .find(|(wanted, _)| *wanted == held)
            .map(|(_, numbered)| numbered.command(place))
    }

    fn whatever_was_chosen(&self, key: KeyCode) -> Option<Command> {
        const CONSOLES: [KeyCode; 12] = [
            KeyCode::KEY_F1,
            KeyCode::KEY_F2,
            KeyCode::KEY_F3,
            KeyCode::KEY_F4,
            KeyCode::KEY_F5,
            KeyCode::KEY_F6,
            KeyCode::KEY_F7,
            KeyCode::KEY_F8,
            KeyCode::KEY_F9,
            KeyCode::KEY_F10,
            KeyCode::KEY_F11,
            KeyCode::KEY_F12,
        ];

        if key == KeyCode::KEY_COFFEE {
            return Some(Command::Lock);
        }

        if key == KeyCode::KEY_ESC && self.holding() == Modifiers::SUPER {
            return Some(Command::HearThemAgain);
        }

        if !self.controls.contains(&true) || !self.alts.contains(&true) {
            return None;
        }

        if key == KeyCode::KEY_BACKSPACE {
            return Some(Command::Leave);
        }

        (1..)
            .zip(CONSOLES)
            .find(|(_, known)| *known == key)
            .map(|(console, _)| Command::SwitchTo { console })
    }

    pub const fn interrupted(&mut self) {
        self.is_tapped = false;
    }

    pub fn heard(&mut self, code: u16, is_pressed: bool) -> Option<Command> {
        let key = KeyCode(code);

        match key {
            KeyCode::KEY_LEFTCTRL => self.controls[0] = is_pressed,
            KeyCode::KEY_RIGHTCTRL => self.controls[1] = is_pressed,
            KeyCode::KEY_LEFTALT => self.alts[0] = is_pressed,
            KeyCode::KEY_RIGHTALT => self.alts[1] = is_pressed,
            KeyCode::KEY_LEFTMETA => self.supers[0] = is_pressed,
            KeyCode::KEY_RIGHTMETA => self.supers[1] = is_pressed,
            KeyCode::KEY_LEFTSHIFT => self.shifts[0] = is_pressed,
            KeyCode::KEY_RIGHTSHIFT => self.shifts[1] = is_pressed,
            _ => {}
        }

        let is_super = matches!(key, KeyCode::KEY_LEFTMETA | KeyCode::KEY_RIGHTMETA);

        if is_super && !is_pressed && std::mem::take(&mut self.is_tapped) {
            return self.super_alone;
        }

        if is_pressed {
            self.is_tapped =
                is_super && !self.controls.contains(&true) && !self.alts.contains(&true);
        }

        if !is_pressed && let Some(at) = self.held.iter().position(|(held, _)| *held == code) {
            return self.held.remove(at).1.let_go_of();
        }

        let held = self.holding();

        if self
            .switching
            .take_if(|switching| switching.is_over(held, code, is_pressed))
            .is_some()
        {
            return Some(Command::TakeTheWindow);
        }

        if !is_pressed {
            return None;
        }

        if key == KeyCode::KEY_ESC && self.switching.take().is_some() {
            return Some(Command::KeepTheWindow);
        }

        if self.switching.is_some()
            && let Some(command) = while_switching(key)
        {
            return Some(command);
        }

        let command = self.whatever_was_chosen(key).or_else(|| self.does(code))?;

        match command {
            Command::Turn { .. }
            | Command::StrikeForAProgram { .. }
            | Command::SteerThePointer { .. } => {
                self.held.push((code, command));
            }

            Command::SwitchWindows { .. } | Command::SwitchWindowsOfTheProgram { .. } => {
                self.switching = Some(Switching {
                    held: held & !Modifiers::SHIFT,
                    code,
                });
            }

            _ => {}
        }

        Some(command)
    }
}

#[cfg(test)]
mod tests {
    use evdev::KeyCode;
    use vde_core::{Edge, Modifiers};

    use super::{Chords, Command, Knob, Numbered, Shortcuts};
    use crate::keys::Keys;

    fn typed(keys: &[(KeyCode, i32)]) -> Vec<Command> {
        const fn turns(knob: Knob) -> Command {
            Command::Turn {
                knob,
                is_pressed: true,
            }
        }

        typed_with(
            &[
                ("super+l", Command::Lock),
                (
                    "alt+tab",
                    Command::SwitchWindows {
                        is_backwards: false,
                    },
                ),
                (
                    "alt+shift+tab",
                    Command::SwitchWindows { is_backwards: true },
                ),
                ("volume-up", turns(Knob::Louder)),
                ("print", turns(Knob::Picture)),
                ("shift+print", turns(Knob::PictureOfTheScreen)),
                ("alt+print", turns(Knob::PictureOfTheWindow)),
            ],
            keys,
        )
    }

    fn typed_with(bound: &[(&str, Command)], keys: &[(KeyCode, i32)]) -> Vec<Command> {
        let mut held = Shortcuts::default();

        held.bound(
            Chords {
                struck: bound
                    .iter()
                    .map(|(chord, command)| (chord.parse().unwrap(), *command))
                    .collect(),
                numbered: vec![
                    (Modifiers::SUPER, Numbered::Button),
                    (
                        Modifiers::SUPER | Modifiers::CONTROL,
                        Numbered::Desk {
                            takes_the_window: false,
                        },
                    ),
                    (Modifiers::NONE, Numbered::Button),
                ],
                super_alone: Some(Command::OpenTheLauncher),
            },
            &Keys::of(Some("us"), "", &[]),
        );

        keys.iter()
            .filter_map(|(key, value)| held.heard(key.0, *value == 1))
            .collect()
    }

    #[test]
    fn control_and_alt_with_a_function_key_name_a_console() {
        assert_eq!(
            typed(&[
                (KeyCode::KEY_LEFTCTRL, 1),
                (KeyCode::KEY_RIGHTALT, 1),
                (KeyCode::KEY_F3, 1),
                (KeyCode::KEY_F3, 0),
                (KeyCode::KEY_F12, 1),
                (KeyCode::KEY_BACKSPACE, 1),
            ]),
            [
                Command::SwitchTo { console: 3 },
                Command::SwitchTo { console: 12 },
                Command::Leave
            ]
        );
    }

    #[test]
    fn the_super_key_opens_the_launcher_only_when_it_is_struck_alone() {
        const SUPER: KeyCode = KeyCode::KEY_LEFTMETA;

        assert_eq!(typed(&[(SUPER, 1), (SUPER, 0)]), [Command::OpenTheLauncher]);

        for other in [KeyCode::KEY_A, KeyCode::KEY_LEFTSHIFT] {
            assert_eq!(typed(&[(SUPER, 1), (other, 1), (other, 0), (SUPER, 0)]), []);
        }

        assert_eq!(
            typed(&[(KeyCode::KEY_LEFTALT, 1), (SUPER, 1), (SUPER, 0)]),
            []
        );

        let mut held = Shortcuts::default();

        held.heard(SUPER.0, true);
        held.interrupted();

        assert_eq!(held.heard(SUPER.0, false), None);
    }

    #[test]
    fn a_chord_does_what_it_is_bound_to_with_exactly_what_is_held() {
        const SUPER: KeyCode = KeyCode::KEY_LEFTMETA;

        let left = Command::StepTheWindow { toward: Edge::Left };
        let before = Command::StepTheDesk {
            is_backwards: true,
            takes_the_window: false,
        };

        let bound = [("super+left", left), ("ctrl+super+left", before)];

        assert_eq!(
            typed_with(
                &bound,
                &[
                    (SUPER, 1),
                    (KeyCode::KEY_LEFT, 1),
                    (KeyCode::KEY_LEFT, 0),
                    (KeyCode::KEY_LEFTCTRL, 1),
                    (KeyCode::KEY_LEFT, 1),
                    (KeyCode::KEY_LEFTSHIFT, 1),
                    (KeyCode::KEY_LEFT, 1),
                    (SUPER, 0),
                    (KeyCode::KEY_LEFT, 1),
                ]
            ),
            [left, before]
        );
    }

    #[test]
    fn a_letter_is_where_the_layout_has_it() {
        let struck = |layout, code: KeyCode| {
            let mut held = Shortcuts::default();

            held.bound(
                Chords {
                    struck: vec![("super+q".parse().unwrap(), Command::CloseTheWindow)],
                    ..Chords::default()
                },
                &Keys::of(Some(layout), "", &[]),
            );
            held.heard(KeyCode::KEY_LEFTMETA.0, true);
            held.heard(code.0, true)
        };

        assert_eq!(struck("us", KeyCode::KEY_Q), Some(Command::CloseTheWindow));
        assert_eq!(struck("fr", KeyCode::KEY_A), Some(Command::CloseTheWindow));
        assert_eq!(struck("fr", KeyCode::KEY_Q), None);
        assert_eq!(struck("ru", KeyCode::KEY_Q), Some(Command::CloseTheWindow));
    }

    #[test]
    fn super_and_a_number_strike_a_button_of_the_panel() {
        assert_eq!(
            typed(&[
                (KeyCode::KEY_RIGHTMETA, 1),
                (KeyCode::KEY_3, 1),
                (KeyCode::KEY_ESC, 1),
                (KeyCode::KEY_LEFTSHIFT, 1),
                (KeyCode::KEY_3, 1),
                (KeyCode::KEY_LEFTSHIFT, 0),
                (KeyCode::KEY_LEFTCTRL, 1),
                (KeyCode::KEY_4, 1),
                (KeyCode::KEY_LEFTCTRL, 0),
                (KeyCode::KEY_RIGHTMETA, 0),
                (KeyCode::KEY_5, 1),
            ]),
            [
                Command::StrikeAButton { place: 2 },
                Command::HearThemAgain,
                Command::GoToTheDesk {
                    place: 3,
                    takes_the_window: false
                }
            ]
        );
    }

    #[test]
    fn windows_are_switched_by_any_chord_until_what_it_holds_is_let_go_of() {
        const SUPER: KeyCode = KeyCode::KEY_LEFTMETA;
        const ON: Command = Command::SwitchWindows {
            is_backwards: false,
        };

        assert_eq!(
            typed_with(
                &[("super+tab", ON)],
                &[
                    (SUPER, 1),
                    (KeyCode::KEY_TAB, 1),
                    (KeyCode::KEY_TAB, 0),
                    (SUPER, 0)
                ]
            ),
            [ON, Command::TakeTheWindow]
        );
        assert_eq!(
            typed_with(
                &[("f7", ON)],
                &[
                    (KeyCode::KEY_F7, 1),
                    (KeyCode::KEY_F7, 0),
                    (KeyCode::KEY_F7, 0)
                ]
            ),
            [ON, Command::TakeTheWindow]
        );
    }

    #[test]
    fn a_knob_turned_by_another_key_stops_with_that_key() {
        let turned = |is_pressed| Command::Turn {
            knob: Knob::Louder,
            is_pressed,
        };

        assert_eq!(
            typed_with(
                &[("super+up", turned(true))],
                &[
                    (KeyCode::KEY_LEFTMETA, 1),
                    (KeyCode::KEY_UP, 1),
                    (KeyCode::KEY_LEFTMETA, 0),
                    (KeyCode::KEY_UP, 0),
                    (KeyCode::KEY_VOLUMEUP, 1),
                ]
            ),
            [turned(true), turned(false)]
        );
    }

    #[test]
    fn super_and_l_lock_the_session() {
        const SUPER: KeyCode = KeyCode::KEY_LEFTMETA;

        assert_eq!(
            typed(&[
                (SUPER, 1),
                (KeyCode::KEY_L, 1),
                (KeyCode::KEY_L, 0),
                (SUPER, 0),
                (KeyCode::KEY_L, 1),
            ]),
            [Command::Lock]
        );
    }

    #[test]
    fn alt_and_tab_go_through_the_windows_until_alt_is_let_go_of() {
        const ALT: KeyCode = KeyCode::KEY_LEFTALT;
        const TAB: KeyCode = KeyCode::KEY_TAB;
        const ON: Command = Command::SwitchWindows {
            is_backwards: false,
        };
        const BACK: Command = Command::SwitchWindows { is_backwards: true };

        assert_eq!(
            typed(&[
                (ALT, 1),
                (TAB, 1),
                (TAB, 0),
                (KeyCode::KEY_LEFTSHIFT, 1),
                (TAB, 1),
                (KeyCode::KEY_LEFTSHIFT, 0),
                (ALT, 0),
                (TAB, 1),
            ]),
            [ON, BACK, Command::TakeTheWindow]
        );
        assert_eq!(
            typed(&[(ALT, 1), (TAB, 1), (KeyCode::KEY_ESC, 1), (ALT, 0)]),
            [ON, Command::KeepTheWindow]
        );
        assert_eq!(typed(&[(KeyCode::KEY_RIGHTALT, 1), (TAB, 1)]), []);
        assert_eq!(
            typed_with(
                &[("alt+f4", Command::CloseTheWindow)],
                &[(ALT, 1), (KeyCode::KEY_F4, 1)]
            ),
            [Command::CloseTheWindow]
        );
    }

    #[test]
    fn a_knob_is_turned_whatever_else_is_held() {
        let turned = |is_pressed| Command::Turn {
            knob: Knob::Louder,
            is_pressed,
        };

        assert_eq!(
            typed(&[
                (KeyCode::KEY_LEFTALT, 1),
                (KeyCode::KEY_VOLUMEUP, 1),
                (KeyCode::KEY_VOLUMEUP, 0),
            ]),
            [turned(true), turned(false)]
        );
    }

    #[test]
    fn what_is_held_says_what_the_picture_is_of() {
        const PRINT: KeyCode = KeyCode::KEY_SYSRQ;

        let taken = |knob| {
            [Command::Turn {
                knob,
                is_pressed: true,
            }]
        };

        assert_eq!(typed(&[(PRINT, 1)]), taken(Knob::Picture));
        assert_eq!(
            typed(&[(KeyCode::KEY_RIGHTSHIFT, 1), (PRINT, 1)]),
            taken(Knob::PictureOfTheScreen)
        );
        assert_eq!(
            typed(&[(KeyCode::KEY_LEFTALT, 1), (PRINT, 1)]),
            taken(Knob::PictureOfTheWindow)
        );
    }

    #[test]
    fn a_key_let_go_of_no_longer_counts() {
        assert_eq!(typed(&[(KeyCode::KEY_F3, 1)]), []);
        assert_eq!(
            typed(&[
                (KeyCode::KEY_LEFTCTRL, 1),
                (KeyCode::KEY_LEFTALT, 1),
                (KeyCode::KEY_LEFTCTRL, 0),
                (KeyCode::KEY_BACKSPACE, 1),
            ]),
            []
        );
    }

    #[test]
    fn a_sign_is_struck_on_the_letters_and_on_the_number_pad() {
        for (layout, plus) in [("us", KeyCode::KEY_EQUAL), ("it", KeyCode::KEY_RIGHTBRACE)] {
            let mut held = Shortcuts::default();

            held.bound(
                Chords {
                    struck: vec![("super+plus".parse().unwrap(), Command::Enlarge)],
                    ..Chords::default()
                },
                &Keys::of(Some(layout), "", &[]),
            );
            held.heard(KeyCode::KEY_LEFTMETA.0, true);

            assert_eq!(held.heard(plus.0, true), Some(Command::Enlarge));
            assert_eq!(
                held.heard(KeyCode::KEY_KPPLUS.0, true),
                Some(Command::Enlarge)
            );
        }
    }

    #[test]
    fn while_windows_are_switched_the_arrows_choose_delete_closes_and_enter_takes() {
        let mut held = Shortcuts::default();
        let toward = |edge| Some(Command::StrideToward { edge });

        held.bound(
            Chords {
                struck: vec![(
                    "alt+tab".parse().unwrap(),
                    Command::SwitchWindows {
                        is_backwards: false,
                    },
                )],
                ..Chords::default()
            },
            &Keys::of(Some("us"), "", &[]),
        );
        held.heard(KeyCode::KEY_LEFTALT.0, true);

        assert_eq!(held.heard(KeyCode::KEY_RIGHT.0, true), None);

        held.heard(KeyCode::KEY_TAB.0, true);

        for (key, does) in [
            (KeyCode::KEY_LEFT, toward(Edge::Left)),
            (KeyCode::KEY_RIGHT, toward(Edge::Right)),
            (KeyCode::KEY_UP, toward(Edge::Top)),
            (KeyCode::KEY_DOWN, toward(Edge::Bottom)),
            (KeyCode::KEY_DELETE, Some(Command::CloseTheChosen)),
            (KeyCode::KEY_ENTER, Some(Command::TakeTheWindow)),
        ] {
            assert_eq!(held.heard(key.0, true), does);
        }
    }
}
