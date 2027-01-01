use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};

use crate::{
    error::{Error, Result},
    keys::{Key, KeyEvent, Keypad, Media, Modifiers, Stroke},
};

const HELD: [(&str, Modifiers); 4] = [
    ("ctrl", Modifiers::CONTROL),
    ("alt", Modifiers::ALT),
    ("shift", Modifiers::SHIFT),
    ("super", Modifiers::SUPER),
];
const NAMED: [(&str, Key); 31] = [
    ("enter", Key::Enter),
    ("tab", Key::Tab),
    ("backspace", Key::Backspace),
    ("escape", Key::Escape),
    ("insert", Key::Insert),
    ("delete", Key::Delete),
    ("home", Key::Home),
    ("end", Key::End),
    ("page-up", Key::PageUp),
    ("page-down", Key::PageDown),
    ("up", Key::Up),
    ("down", Key::Down),
    ("left", Key::Left),
    ("right", Key::Right),
    ("menu", Key::Menu),
    ("space", Key::Letter(' ')),
    ("plus", Key::Letter('+')),
    ("minus", Key::Letter('-')),
    ("print", Key::PrintScreen),
    ("pause", Key::Pause),
    ("volume-up", Key::Media(Media::RaiseVolume)),
    ("volume-down", Key::Media(Media::LowerVolume)),
    ("mute", Key::Media(Media::Mute)),
    ("microphone", Key::Media(Media::Microphone)),
    ("brightness-up", Key::Media(Media::Brighter)),
    ("brightness-down", Key::Media(Media::Darker)),
    ("play-pause", Key::Media(Media::PlayPause)),
    ("stop", Key::Media(Media::Stop)),
    ("next", Key::Media(Media::Next)),
    ("previous", Key::Media(Media::Previous)),
    ("record", Key::Media(Media::Record)),
];
const LAST_FUNCTION: u8 = 35;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct Chord {
    pub held: Modifiers,
    pub key: Key,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct Holding(pub Modifiers);

impl Chord {
    pub const fn new(held: Modifiers, key: Key) -> Self {
        Self { held, key }
    }

    pub fn told(self) -> String {
        in_capitals(&self.to_string())
    }

    pub fn is_needed_to_type(self) -> bool {
        let is_held_alone = (self.held & !Modifiers::SHIFT).is_empty();

        is_held_alone
            && !matches!(
                self.key,
                Key::Function(_) | Key::Media(_) | Key::PrintScreen | Key::Pause | Key::Menu
            )
    }

    pub fn can_be_spared_when_typing(self) -> bool {
        self.is_needed_to_type()
            && matches!(
                self.key,
                Key::Home | Key::End | Key::PageUp | Key::PageDown | Key::Insert | Key::Delete
            )
    }

    pub fn is_struck_by(self, event: &KeyEvent) -> bool {
        if event.stroke == Stroke::Release {
            return false;
        }

        let held = event.modifiers.without_locks();

        if held == self.held && event.key == self.key {
            return true;
        }

        let Key::Letter(wanted) = self.key else {
            return false;
        };

        if held == self.held && held == Modifiers::CONTROL && zooms_as_well(wanted, event.key) {
            return true;
        }

        let is_latin = matches!(event.key, Key::Letter(letter) if letter.is_ascii());
        let by_place = !is_latin && event.on_a_latin_layout == Some(wanted);
        let by_what_is_typed = event.shifted == Some(wanted)
            && held.has(Modifiers::SHIFT)
            && (held & !Modifiers::SHIFT) == (self.held & !Modifiers::SHIFT);

        held == self.held && by_place || by_what_is_typed
    }
}

fn zooms_as_well(wanted: char, struck: Key) -> bool {
    matches!(
        (wanted, struck),
        ('+', Key::Letter('=') | Key::Keypad(Keypad::Add))
            | ('-', Key::Keypad(Keypad::Subtract))
            | ('0', Key::Keypad(Keypad::Digit(0)))
    )
}

impl fmt::Display for Chord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (name, modifier) in HELD {
            if self.held.has(modifier) {
                write!(formatter, "{name}+")?;
            }
        }

        if let Some((name, _)) = NAMED.iter().find(|(_, key)| *key == self.key) {
            return formatter.write_str(name);
        }

        match self.key {
            Key::Letter(letter) => write!(formatter, "{letter}"),
            Key::Function(number) => write!(formatter, "f{number}"),
            _ => Ok(()),
        }
    }
}

impl FromStr for Chord {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        let refused = || Error::NotAChord {
            text: text.to_owned(),
        };

        let lower = text.trim().to_lowercase();
        let (held, rest) = held_in(&lower);
        let mut letters = rest.chars();

        let key = match (letters.next(), letters.next()) {
            (None, _) => return Err(refused()),
            (Some(letter), None) if !letter.is_whitespace() => Key::Letter(letter),

            _ => NAMED
                .iter()
                .find(|(name, _)| *name == rest)
                .map(|(_, key)| *key)
                .or_else(|| {
                    rest.strip_prefix('f')
                        .and_then(|number| number.parse().ok())
                        .filter(|number| (1..=LAST_FUNCTION).contains(number))
                        .map(Key::Function)
                })
                .ok_or_else(refused)?,
        };

        Ok(Self { held, key })
    }
}

impl fmt::Display for Holding {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<&str> = HELD
            .into_iter()
            .filter(|(_, modifier)| self.0.has(*modifier))
            .map(|(name, _)| name)
            .collect();

        formatter.write_str(&names.join("+"))
    }
}

impl TryFrom<String> for Holding {
    type Error = Error;

    fn try_from(text: String) -> Result<Self> {
        let lower = format!("{}+", text.trim().to_lowercase());

        match held_in(&lower) {
            (held, "") => Ok(Self(held)),
            (_, "+") => Ok(Self(Modifiers::NONE)),
            _ => Err(Error::NothingToHold { text }),
        }
    }
}

impl From<Holding> for String {
    fn from(holding: Holding) -> Self {
        holding.to_string()
    }
}

impl TryFrom<String> for Chord {
    type Error = Error;

    fn try_from(text: String) -> Result<Self> {
        text.parse()
    }
}

impl From<Chord> for String {
    fn from(chord: Chord) -> Self {
        chord.to_string()
    }
}

fn in_capitals(keys: &str) -> String {
    let capital = |key: &str| {
        let mut letters = key.chars();

        letters.next().map_or_else(String::new, |first| {
            first.to_uppercase().chain(letters).collect()
        })
    };
    let keys: Vec<String> = keys.split('+').map(capital).collect();

    keys.join(" + ")
}

fn held_in(mut text: &str) -> (Modifiers, &str) {
    let mut held = Modifiers::NONE;

    while let Some((modifier, after)) = HELD.iter().find_map(|(name, modifier)| {
        text.strip_prefix(name)
            .and_then(|after| after.strip_prefix('+'))
            .map(|after| (*modifier, after))
    }) {
        held |= modifier;
        text = after;
    }

    (held, text)
}

#[cfg(test)]
mod tests {
    use super::{Chord, Holding};
    use crate::{Key, KeyEvent, Keypad, Modifiers};

    fn read(text: &str) -> Chord {
        text.parse().unwrap()
    }

    #[test]
    fn a_chord_reads_back_as_it_was_written() {
        for text in [
            "ctrl+shift+c",
            "alt+1",
            "ctrl+page-up",
            "f11",
            "ctrl+plus",
            "ctrl+minus",
            "super+space",
            "ctrl+,",
            "alt+print",
            "volume-up",
        ] {
            assert_eq!(read(text).to_string(), text);
        }

        assert_eq!(read(" Shift+CTRL+C "), read("ctrl+shift+c"));
    }

    #[test]
    fn what_is_held_reads_back_as_it_was_written() {
        let read = |text: &str| Holding::try_from(text.to_owned());

        for text in ["super", "ctrl+super", ""] {
            assert_eq!(read(text).unwrap().to_string(), text);
        }

        assert_eq!(read("Super+Ctrl").unwrap(), read("ctrl+super").unwrap());
        assert!(read("super+3").is_err());
        assert!(read("hyper").is_err());
    }

    #[test]
    fn a_key_that_writes_is_needed_unless_another_is_held_with_it() {
        for (text, is_needed) in [
            ("a", true),
            ("shift+a", true),
            ("left", true),
            ("super+a", false),
            ("f5", false),
            ("print", false),
            ("shift+volume-up", false),
        ] {
            assert_eq!(self::read(text).is_needed_to_type(), is_needed);
        }
    }

    #[test]
    fn only_a_key_that_writes_nothing_can_be_spared() {
        for (text, can_be_spared) in [
            ("home", true),
            ("shift+end", true),
            ("insert", true),
            ("delete", true),
            ("page-up", true),
            ("page-down", true),
            ("super+home", false),
            ("f7", false),
            ("a", false),
            ("space", false),
            ("enter", false),
            ("tab", false),
            ("backspace", false),
            ("escape", false),
            ("left", false),
        ] {
            assert_eq!(
                self::read(text).can_be_spared_when_typing(),
                can_be_spared,
                "{text}"
            );
        }
    }

    #[test]
    fn larger_and_smaller_are_struck_without_shift_and_on_the_keypad_as_well() {
        let control = |key| Chord::new(Modifiers::CONTROL, key);
        let struck = |held, key| KeyEvent::pressed(key, held);
        let (larger, smaller) = (control(Key::Letter('+')), control(Key::Letter('-')));

        assert!(larger.is_struck_by(&struck(Modifiers::CONTROL, Key::Letter('='))));
        assert!(larger.is_struck_by(&struck(Modifiers::CONTROL, Key::Keypad(Keypad::Add))));
        assert!(smaller.is_struck_by(&struck(Modifiers::CONTROL, Key::Keypad(Keypad::Subtract))));
        assert!(!larger.is_struck_by(&struck(Modifiers::NONE, Key::Keypad(Keypad::Add))));
        assert!(!smaller.is_struck_by(&struck(Modifiers::CONTROL, Key::Letter('='))));
    }

    #[test]
    fn what_is_no_chord_is_refused() {
        for text in ["", "ctrl+", "ctrl", "hyper+c", "f0", "f99", "ctrl+cc", " "] {
            assert!(text.parse::<Chord>().is_err(), "{text:?}");
        }
    }

    #[test]
    fn a_chord_is_struck_by_its_key_on_any_layout() {
        let copy = read("ctrl+shift+c");
        let held = Modifiers::CONTROL | Modifiers::SHIFT;
        let cyrillic = KeyEvent {
            on_a_latin_layout: Some('c'),
            ..KeyEvent::pressed(Key::Letter('с'), held)
        };
        let dvorak = KeyEvent {
            on_a_latin_layout: Some('c'),
            ..KeyEvent::pressed(Key::Letter('j'), held)
        };
        let with_num_lock = KeyEvent::pressed(Key::Letter('c'), held | Modifiers::NUM_LOCK);

        assert!(copy.is_struck_by(&with_num_lock));
        assert!(copy.is_struck_by(&cyrillic));
        assert!(!copy.is_struck_by(&dvorak));
        assert!(!copy.is_struck_by(&KeyEvent::pressed(Key::Letter('c'), Modifiers::CONTROL)));
    }

    #[test]
    fn a_letter_typed_with_shift_strikes_a_chord_that_names_it() {
        let plus = KeyEvent {
            shifted: Some('+'),
            ..KeyEvent::pressed(Key::Letter('='), Modifiers::CONTROL | Modifiers::SHIFT)
        };

        assert!(read("ctrl+plus").is_struck_by(&plus));
    }
}
