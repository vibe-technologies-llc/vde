use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use vde_core::{Chord, Holding, Key, Modifiers};

pub const THE_TASK_MANAGER: &str = "vde:task-manager";
pub const THE_SECOND_SCREEN: &str = "vde:second-screen";
pub const THE_COLOR_PICKER: &str = "vde:color-picker";
pub const THE_SCREEN_KEYBOARD: &str = "vde:screen-keyboard";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Does {
    SwitchWindows,
    SwitchWindowsBack,
    SwitchWindowsOfTheProgram,
    SwitchWindowsOfTheProgramBack,
    Close,
    Minimize,
    Maximize,
    FillTheScreen,
    StayOnTop,
    SendBehind,
    Float,
    TurnTheSplit,
    StepLeft,
    StepRight,
    StepUp,
    StepDown,
    SendLeft,
    SendRight,
    SendUp,
    SendDown,
    DesktopBefore,
    DesktopAfter,
    TakeToTheDesktopBefore,
    TakeToTheDesktopAfter,
    ShowTheDesktop,
    ShowAllWindows,
    ArrangeTheDesktop,
    Search,
    Clipboard,
    Emoji,
    Lock,
    Files,
    Settings,
    Terminal,
    TaskManager,
    SecondScreen,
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
    PickAColor,
    Enlarge,
    Reduce,
    UsualSize,
    ScreenReader,
    PressByLetters,
    StopMacros,
    ScreenKeyboard,
    PointerLeft,
    PointerRight,
    PointerUp,
    PointerDown,
    PointerClick,
    PointerRightClick,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SuperAlone {
    #[default]
    Menu,
    AllWindows,
    Nothing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SuperScroll {
    #[default]
    Magnifies,
    Desktops,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Numbered {
    Button,
    Desktop,
    TakeToTheDesktop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fixed {
    GoesToAConsole,
    Leaves,
    HearsTheKeysAgain,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct AskedFor {
    pub about: String,
    pub keys: Option<Chord>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Taken {
    Always(Fixed),
    Does(Does),
    Begins(String),
    AskedForBy { program: String, about: String },
    Numbered(Numbered, char),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Numbers {
    buttons: Holding,
    desktops: Holding,
    take_to_desktops: Holding,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Bindings {
    pub programs: BTreeMap<Chord, String>,
    pub asked: BTreeMap<String, BTreeMap<String, AskedFor>>,
    pub super_alone: SuperAlone,
    pub super_scroll: SuperScroll,
    pub numbers: Numbers,
    #[serde(flatten)]
    changed: BTreeMap<Does, Vec<Chord>>,
}

impl Fixed {
    pub const ALL: [Self; 3] = [Self::HearsTheKeysAgain, Self::GoesToAConsole, Self::Leaves];

    fn of(chord: Chord) -> Option<Self> {
        const WITH_ALT: Modifiers = Modifiers::CONTROL.with(Modifiers::ALT);

        match (chord.held & !Modifiers::SHIFT, chord.key) {
            (WITH_ALT, Key::Function(1..=12)) => Some(Self::GoesToAConsole),
            (WITH_ALT, Key::Backspace) => Some(Self::Leaves),
            (Modifiers::SUPER, Key::Escape) => Some(Self::HearsTheKeysAgain),
            _ => None,
        }
    }
}

impl Default for Numbers {
    fn default() -> Self {
        const FOR_DESKTOPS: Modifiers = Modifiers::CONTROL.with(Modifiers::SUPER);

        Self {
            buttons: Holding(Modifiers::SUPER),
            desktops: Holding(FOR_DESKTOPS),
            take_to_desktops: Holding(FOR_DESKTOPS.with(Modifiers::SHIFT)),
        }
    }
}

impl Numbered {
    pub const ALL: [Self; 3] = [Self::Button, Self::Desktop, Self::TakeToTheDesktop];

    pub const fn written(self) -> &'static str {
        match self {
            Self::Button => "buttons",
            Self::Desktop => "desktops",
            Self::TakeToTheDesktop => "take-to-desktops",
        }
    }
}

impl Numbers {
    pub const fn of(&self, numbered: Numbered) -> Holding {
        match numbered {
            Numbered::Button => self.buttons,
            Numbered::Desktop => self.desktops,
            Numbered::TakeToTheDesktop => self.take_to_desktops,
        }
    }

    pub fn change(&mut self, numbered: Numbered, holding: Holding) {
        let before = self.of(numbered);
        let other = Numbered::ALL.into_iter().find(|other| {
            *other != numbered && !holding.0.is_empty() && self.of(*other) == holding
        });

        if let Some(other) = other {
            *self.at(other) = before;
        }

        *self.at(numbered) = holding;
    }

    const fn at(&mut self, numbered: Numbered) -> &mut Holding {
        match numbered {
            Numbered::Button => &mut self.buttons,
            Numbered::Desktop => &mut self.desktops,
            Numbered::TakeToTheDesktop => &mut self.take_to_desktops,
        }
    }
}

impl Does {
    pub const ALL: [Self; 64] = [
        Self::SwitchWindows,
        Self::SwitchWindowsBack,
        Self::SwitchWindowsOfTheProgram,
        Self::SwitchWindowsOfTheProgramBack,
        Self::Close,
        Self::Minimize,
        Self::Maximize,
        Self::FillTheScreen,
        Self::StayOnTop,
        Self::SendBehind,
        Self::Float,
        Self::TurnTheSplit,
        Self::StepLeft,
        Self::StepRight,
        Self::StepUp,
        Self::StepDown,
        Self::SendLeft,
        Self::SendRight,
        Self::SendUp,
        Self::SendDown,
        Self::DesktopBefore,
        Self::DesktopAfter,
        Self::TakeToTheDesktopBefore,
        Self::TakeToTheDesktopAfter,
        Self::ShowTheDesktop,
        Self::ShowAllWindows,
        Self::ArrangeTheDesktop,
        Self::Search,
        Self::Clipboard,
        Self::Emoji,
        Self::Lock,
        Self::Files,
        Self::Settings,
        Self::Terminal,
        Self::TaskManager,
        Self::SecondScreen,
        Self::Louder,
        Self::Quieter,
        Self::Silent,
        Self::Microphone,
        Self::Brighter,
        Self::Darker,
        Self::PlayOrPause,
        Self::Stop,
        Self::Next,
        Self::Previous,
        Self::Picture,
        Self::PictureOfTheScreen,
        Self::PictureOfTheWindow,
        Self::Film,
        Self::PickAColor,
        Self::Enlarge,
        Self::Reduce,
        Self::UsualSize,
        Self::ScreenReader,
        Self::PressByLetters,
        Self::StopMacros,
        Self::ScreenKeyboard,
        Self::PointerLeft,
        Self::PointerRight,
        Self::PointerUp,
        Self::PointerDown,
        Self::PointerClick,
        Self::PointerRightClick,
    ];

    const fn written(self) -> &'static str {
        match self {
            Self::Close => "alt+f4",
            Self::Minimize => "super+page-down",
            Self::Maximize => "super+page-up",
            Self::FillTheScreen => "super+f",
            Self::StayOnTop => "super+t",
            Self::SendBehind => "alt+escape",
            Self::Float => "super+g",
            Self::TurnTheSplit => "super+j",
            Self::StepLeft => "super+left",
            Self::StepRight => "super+right",
            Self::StepUp => "super+up",
            Self::StepDown => "super+down",
            Self::SendLeft => "shift+super+left",
            Self::SendRight => "shift+super+right",
            Self::SendUp => "shift+super+up",
            Self::SendDown => "shift+super+down",
            Self::DesktopBefore => "ctrl+super+left",
            Self::DesktopAfter => "ctrl+super+right",
            Self::TakeToTheDesktopBefore => "ctrl+shift+super+left",
            Self::TakeToTheDesktopAfter => "ctrl+shift+super+right",
            Self::ShowTheDesktop => "super+d",
            Self::ShowAllWindows => "super+w super+tab",
            Self::ArrangeTheDesktop => "shift+super+g",
            Self::Search => "alt+space",
            Self::Clipboard => "super+v",
            Self::Emoji => "super+.",
            Self::Lock => "super+l",
            Self::Files => "super+e",
            Self::Settings => "super+i",
            Self::Terminal => "ctrl+alt+t",
            Self::TaskManager => "ctrl+shift+escape",
            Self::SecondScreen => "super+p",
            Self::SwitchWindows => "alt+tab",
            Self::SwitchWindowsBack => "alt+shift+tab",
            Self::SwitchWindowsOfTheProgram => "alt+`",
            Self::SwitchWindowsOfTheProgramBack => "alt+shift+`",
            Self::Louder => "volume-up",
            Self::Quieter => "volume-down",
            Self::Silent => "mute",
            Self::Microphone => "microphone",
            Self::Brighter => "brightness-up",
            Self::Darker => "brightness-down",
            Self::PlayOrPause => "play-pause",
            Self::Stop => "stop",
            Self::Next => "next",
            Self::Previous => "previous",
            Self::Picture => "print",
            Self::PictureOfTheScreen => "shift+print",
            Self::PictureOfTheWindow => "alt+print",
            Self::Film => "shift+super+r",
            Self::PickAColor => "shift+super+c",
            Self::Enlarge => "super+plus",
            Self::Reduce => "super+minus",
            Self::UsualSize => "super+0",
            Self::ScreenReader => "super+alt+s",
            Self::PressByLetters => "super+u",
            Self::StopMacros => "ctrl+super+escape",
            Self::ScreenKeyboard => "super+alt+k",
            Self::PointerLeft
            | Self::PointerRight
            | Self::PointerUp
            | Self::PointerDown
            | Self::PointerClick
            | Self::PointerRightClick => "",
        }
    }

    pub fn usual(self) -> Vec<Chord> {
        self.written()
            .split_whitespace()
            .filter_map(|chord| chord.parse().ok())
            .collect()
    }
}

impl Bindings {
    pub fn of(&self, does: Does) -> Vec<Chord> {
        self.changed
            .get(&does)
            .cloned()
            .unwrap_or_else(|| self.usual(does))
    }

    fn usual(&self, does: Does) -> Vec<Chord> {
        const BESIDE_THE_TENTH_DESKTOP: Chord = Chord {
            held: Modifiers::SUPER,
            key: Key::Backspace,
        };

        let goes_to_the_tenth_desktop = |chord: &Chord| {
            chord.key == Key::Letter('0')
                && [Numbered::Desktop, Numbered::TakeToTheDesktop]
                    .into_iter()
                    .any(|numbered| self.numbers.of(numbered) == Holding(chord.held))
        };
        let usual = does.usual();

        if does == Does::UsualSize && usual.iter().any(goes_to_the_tenth_desktop) {
            vec![BESIDE_THE_TENTH_DESKTOP]
        } else {
            usual
        }
    }

    pub fn taken(&self, chord: Chord) -> Option<Taken> {
        let by_a_number = || {
            let Key::Letter(number @ '0'..='9') = chord.key else {
                return None;
            };

            Numbered::ALL
                .into_iter()
                .find(|numbered| self.numbers.of(*numbered) == Holding(chord.held))
                .map(|numbered| Taken::Numbered(numbered, number))
        };

        Fixed::of(chord)
            .map(Taken::Always)
            .or_else(|| self.programs.get(&chord).cloned().map(Taken::Begins))
            .or_else(|| {
                self.all_asked_for()
                    .find(|(.., asked)| asked.keys == Some(chord))
                    .map(|(program, _, asked)| Taken::AskedForBy {
                        program: program.to_owned(),
                        about: asked.about.clone(),
                    })
            })
            .or_else(|| {
                Does::ALL
                    .into_iter()
                    .find(|does| self.of(*does).contains(&chord))
                    .map(Taken::Does)
            })
            .or_else(by_a_number)
    }

    pub fn all_asked_for(&self) -> impl Iterator<Item = (&str, &str, &AskedFor)> {
        self.asked.iter().flat_map(|(program, asked)| {
            asked
                .iter()
                .map(move |(id, asked)| (program.as_str(), id.as_str(), asked))
        })
    }

    pub fn ask(&mut self, program: &str, id: &str, asked: AskedFor) {
        if let Some(chord) = asked.keys {
            self.take_from_all(&[chord], None);
        }

        self.asked
            .entry(program.to_owned())
            .or_default()
            .insert(id.to_owned(), asked);
    }

    pub fn forget(&mut self, program: &str, id: &str) {
        if let Some(asked) = self.asked.get_mut(program) {
            asked.remove(id);

            if asked.is_empty() {
                self.asked.remove(program);
            }
        }
    }

    pub fn begin(&mut self, command: String, chord: Chord) {
        self.take_from_all(&[chord], None);
        self.programs.insert(chord, command);
    }

    pub fn change(&mut self, does: Does, chords: Vec<Chord>) {
        self.take_from_all(&chords, Some(does));
        self.put(does, chords);
    }

    fn take_from_all(&mut self, chords: &[Chord], but: Option<Does>) {
        self.programs.retain(|chord, _| !chords.contains(chord));

        for asked in self.asked.values_mut().flat_map(BTreeMap::values_mut) {
            asked.keys.take_if(|chord| chords.contains(chord));
        }

        for other in Does::ALL.into_iter().filter(|other| Some(*other) != but) {
            let mut kept = self.of(other);

            let before = kept.len();

            kept.retain(|chord| !chords.contains(chord));

            if kept.len() != before {
                self.put(other, kept);
            }
        }
    }

    pub fn unless_usual(&self, does: Does) -> Option<&Vec<Chord>> {
        self.changed.get(&does)
    }

    fn put(&mut self, does: Does, chords: Vec<Chord>) {
        if chords == self.usual(does) {
            self.changed.remove(&does);
        } else {
            self.changed.insert(does, chords);
        }
    }
}

#[cfg(test)]
mod tests {
    use vde_core::Holding;

    use super::{AskedFor, Bindings, Does, Fixed, Numbered, Taken};

    #[test]
    fn everything_has_a_key_of_its_own_from_the_start() {
        let mut seen = Vec::new();

        let has_none = [
            Does::PointerLeft,
            Does::PointerRight,
            Does::PointerUp,
            Does::PointerDown,
            Does::PointerClick,
            Does::PointerRightClick,
        ];

        for does in Does::ALL {
            let usual = does.usual();

            if has_none.contains(&does) {
                assert!(usual.is_empty(), "{does:?}");

                continue;
            }

            assert_eq!(usual.len(), does.written().split(' ').count(), "{does:?}");
            assert!(usual.iter().all(|chord| !seen.contains(chord)), "{does:?}");
            assert!(
                usual.iter().all(|chord| Fixed::of(*chord).is_none()),
                "{does:?}"
            );

            seen.extend(usual);
        }
    }

    #[test]
    fn who_has_a_key_is_known_before_it_is_taken() {
        let mut bindings = Bindings::default();
        let taken = |bindings: &Bindings, chord: &str| bindings.taken(chord.parse().unwrap());

        assert_eq!(taken(&bindings, "super+k"), None);
        assert_eq!(taken(&bindings, "super+l"), Some(Taken::Does(Does::Lock)));
        assert_eq!(
            taken(&bindings, "ctrl+alt+f3"),
            Some(Taken::Always(Fixed::GoesToAConsole))
        );
        assert_eq!(
            taken(&bindings, "super+3"),
            Some(Taken::Numbered(Numbered::Button, '3'))
        );

        assert_eq!(
            taken(&bindings, "ctrl+super+0"),
            Some(Taken::Numbered(Numbered::Desktop, '0'))
        );

        bindings.begin("kate".to_owned(), "super+l".parse().unwrap());

        assert_eq!(
            taken(&bindings, "super+l"),
            Some(Taken::Begins("kate".to_owned()))
        );
        assert!(bindings.of(Does::Lock).is_empty());

        bindings.ask(
            "org.example.Talk",
            "talk",
            AskedFor {
                about: "Push to talk".to_owned(),
                keys: "super+l".parse().ok(),
            },
        );

        assert_eq!(
            taken(&bindings, "super+l"),
            Some(Taken::AskedForBy {
                program: "org.example.Talk".to_owned(),
                about: "Push to talk".to_owned(),
            })
        );
        assert!(bindings.programs.is_empty());

        bindings.change(Does::Lock, Does::Lock.usual());

        assert_eq!(bindings.asked["org.example.Talk"]["talk"].keys, None);

        bindings.forget("org.example.Talk", "talk");

        assert_eq!(bindings, Bindings::default());
    }

    #[test]
    fn super_and_0_shows_the_usual_size_unless_numbers_with_super_go_to_desktops() {
        let mut bindings = Bindings::default();
        let taken = |bindings: &Bindings, chord: &str| bindings.taken(chord.parse().unwrap());

        assert_eq!(
            taken(&bindings, "super+0"),
            Some(Taken::Does(Does::UsualSize))
        );
        assert_eq!(taken(&bindings, "super+backspace"), None);

        let of_buttons = bindings.numbers.of(Numbered::Button);

        bindings.numbers.change(Numbered::Desktop, of_buttons);

        assert_eq!(
            taken(&bindings, "super+0"),
            Some(Taken::Numbered(Numbered::Desktop, '0'))
        );
        assert_eq!(
            taken(&bindings, "super+backspace"),
            Some(Taken::Does(Does::UsualSize))
        );

        bindings.change(Does::UsualSize, vec!["super+0".parse().unwrap()]);

        assert_eq!(
            taken(&bindings, "super+0"),
            Some(Taken::Does(Does::UsualSize))
        );
    }

    #[test]
    fn what_is_held_with_a_number_is_exchanged_and_never_means_two_things() {
        let mut numbers = Bindings::default().numbers;

        let (of_buttons, of_desktops) =
            (numbers.of(Numbered::Button), numbers.of(Numbered::Desktop));

        numbers.change(Numbered::Desktop, of_buttons);

        assert_eq!(numbers.of(Numbered::Desktop), of_buttons);
        assert_eq!(numbers.of(Numbered::Button), of_desktops);

        let nothing = Holding::try_from(String::new()).unwrap();

        numbers.change(Numbered::Desktop, nothing);
        numbers.change(Numbered::Button, nothing);

        assert_eq!(numbers.of(Numbered::Desktop), nothing);
        assert_eq!(numbers.of(Numbered::Button), nothing);
    }

    #[test]
    fn a_key_does_one_thing_and_is_taken_from_what_it_did() {
        let mut bindings = Bindings::default();
        let lock = Does::Lock.usual();

        bindings.change(Does::Close, lock.clone());

        assert_eq!(bindings.of(Does::Close), lock);
        assert!(bindings.of(Does::Lock).is_empty());

        bindings.change(Does::Lock, lock);
        bindings.change(Does::Close, Does::Close.usual());

        assert_eq!(bindings, Bindings::default());
    }
}
