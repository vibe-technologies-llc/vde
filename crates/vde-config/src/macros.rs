use std::{borrow::Cow, fmt, str::FromStr};

use serde::{
    Deserialize, Deserializer, Serialize,
    de::{self, IgnoredAny, SeqAccess, Visitor},
};
use vde_core::{Chord, Held, Key, Media};

use crate::{bindings::Does, gamepads::GamepadButton};

pub const MAX_MACROS: usize = 128;
pub const MAX_STEPS: usize = 256;
pub const MAX_WAIT_MS: u32 = 30_000;
pub const MIN_REPEAT_ROUND_MS: u32 = 50;
pub const MAX_WHEEL_NOTCHES: i16 = 20;
pub const MAX_PROGRAMS: usize = 64;
pub const MAX_NAME_LEN: usize = 256;
pub const MAX_PROGRAM_LEN: usize = 256;

const NAMED_KEYS: [(&str, Key); 42] = [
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
    ("caps-lock", Key::CapsLock),
    ("scroll-lock", Key::ScrollLock),
    ("num-lock", Key::NumLock),
    ("ctrl", Key::Held(Held::LeftControl)),
    ("alt", Key::Held(Held::LeftAlt)),
    ("shift", Key::Held(Held::LeftShift)),
    ("super", Key::Held(Held::LeftSuper)),
    ("right-ctrl", Key::Held(Held::RightControl)),
    ("right-alt", Key::Held(Held::RightAlt)),
    ("right-shift", Key::Held(Held::RightShift)),
    ("right-super", Key::Held(Held::RightSuper)),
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

const KEY_ALIASES: [(&str, Key); 4] = [
    ("left-ctrl", Key::Held(Held::LeftControl)),
    ("left-alt", Key::Held(Held::LeftAlt)),
    ("left-shift", Key::Held(Held::LeftShift)),
    ("left-super", Key::Held(Held::LeftSuper)),
];

const LAST_FUNCTION: u8 = 24;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Side,
    Extra,
    Forward,
    Back,
    Task,
}

impl MouseButton {
    pub const ALL: [Self; 8] = [
        Self::Left,
        Self::Right,
        Self::Middle,
        Self::Side,
        Self::Extra,
        Self::Forward,
        Self::Back,
        Self::Task,
    ];

    pub const fn code(self) -> u16 {
        match self {
            Self::Left => 0x110,
            Self::Right => 0x111,
            Self::Middle => 0x112,
            Self::Side => 0x113,
            Self::Extra => 0x114,
            Self::Forward => 0x115,
            Self::Back => 0x116,
            Self::Task => 0x117,
        }
    }

    pub const fn from_code(code: u16) -> Option<Self> {
        Some(match code {
            0x110 => Self::Left,
            0x111 => Self::Right,
            0x112 => Self::Middle,
            0x113 => Self::Side,
            0x114 => Self::Extra,
            0x115 => Self::Forward,
            0x116 => Self::Back,
            0x117 => Self::Task,
            _ => return None,
        })
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Middle => "middle",
            Self::Side => "side",
            Self::Extra => "extra",
            Self::Forward => "forward",
            Self::Back => "back",
            Self::Task => "task",
        }
    }

    pub fn called(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|button| button.key() == name)
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct MacroKey(pub Key);

impl MacroKey {
    pub fn of(key: Key) -> Option<Self> {
        let key = match key {
            Key::Held(Held::LeftMeta) => Key::Held(Held::LeftSuper),
            Key::Held(Held::RightMeta) => Key::Held(Held::RightSuper),
            Key::Held(Held::LevelThree) => Key::Held(Held::RightAlt),
            other => other,
        };
        let is_named = NAMED_KEYS.iter().any(|(_, known)| *known == key);

        match key {
            _ if is_named => Some(Self(key)),

            Key::Letter(letter) if !letter.is_whitespace() && !letter.is_control() => {
                Some(Self(Key::Letter(letter.to_ascii_lowercase())))
            }

            Key::Function(number) if (1..=LAST_FUNCTION).contains(&number) => Some(Self(key)),
            _ => None,
        }
    }
}

impl fmt::Display for MacroKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some((name, _)) = NAMED_KEYS.iter().find(|(_, key)| *key == self.0) {
            return formatter.write_str(name);
        }

        match self.0 {
            Key::Letter(letter) => write!(formatter, "{letter}"),
            Key::Function(number) => write!(formatter, "f{number}"),
            _ => Ok(()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("no macro key is called {text:?}")]
pub struct NotAMacroKey {
    pub text: String,
}

impl FromStr for MacroKey {
    type Err = NotAMacroKey;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let refused = || NotAMacroKey {
            text: text.to_owned(),
        };
        let lower = text.trim().to_lowercase();
        let mut letters = lower.chars();

        let key = match (letters.next(), letters.next()) {
            (None, _) => return Err(refused()),

            (Some(letter), None) if !letter.is_whitespace() && !letter.is_control() => {
                Key::Letter(letter)
            }

            _ => NAMED_KEYS
                .iter()
                .chain(KEY_ALIASES.iter())
                .find(|(name, _)| *name == lower)
                .map(|(_, key)| *key)
                .or_else(|| {
                    lower
                        .strip_prefix('f')
                        .and_then(|number| number.parse().ok())
                        .filter(|number| (1..=LAST_FUNCTION).contains(number))
                        .map(Key::Function)
                })
                .ok_or_else(refused)?,
        };

        Ok(Self(key))
    }
}

impl TryFrom<String> for MacroKey {
    type Error = NotAMacroKey;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<MacroKey> for String {
    fn from(key: MacroKey) -> Self {
        key.to_string()
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MacroTrigger {
    Key(Chord),
    Button(MouseButton),
    Gamepad(GamepadButton),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MacroRepeat {
    #[default]
    Once,
    WhileHeld,
    UntilPressedAgain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MacroStep {
    KeyDown(MacroKey),
    KeyUp(MacroKey),
    ButtonDown(MouseButton),
    ButtonUp(MouseButton),
    Wheel {
        #[serde(default, skip_serializing_if = "is_zero_i16")]
        x: i16,
        #[serde(default, skip_serializing_if = "is_zero_i16")]
        y: i16,
    },
    Wait(u32),
    Shortcut(Does),
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum RawStep {
    KeyDown(MacroKey),
    KeyUp(MacroKey),
    ButtonDown(MouseButton),
    ButtonUp(MouseButton),
    Wheel(WheelDelta),
    Wait(WaitMs),
    Shortcut(Does),
}

struct WaitMs(u32);

impl<'de> Deserialize<'de> for WaitMs {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let ms = u32::deserialize(deserializer)?;

        if (1..=MAX_WAIT_MS).contains(&ms) {
            Ok(Self(ms))
        } else {
            Err(de::Error::custom("wait out of range"))
        }
    }
}

struct WheelDelta {
    x: i16,
    y: i16,
}

#[derive(Deserialize)]
struct RawWheel {
    #[serde(default)]
    x: i16,
    #[serde(default)]
    y: i16,
}

impl<'de> Deserialize<'de> for WheelDelta {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let RawWheel { x, y } = RawWheel::deserialize(deserializer)?;

        if (x == 0 && y == 0)
            || x.unsigned_abs() > MAX_WHEEL_NOTCHES as u16
            || y.unsigned_abs() > MAX_WHEEL_NOTCHES as u16
        {
            Err(de::Error::custom("wheel step out of range"))
        } else {
            Ok(Self { x, y })
        }
    }
}

impl<'de> Deserialize<'de> for MacroStep {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match RawStep::deserialize(deserializer)? {
            RawStep::KeyDown(key) => Self::KeyDown(key),
            RawStep::KeyUp(key) => Self::KeyUp(key),
            RawStep::ButtonDown(button) => Self::ButtonDown(button),
            RawStep::ButtonUp(button) => Self::ButtonUp(button),
            RawStep::Wheel(WheelDelta { x, y }) => Self::Wheel { x, y },
            RawStep::Wait(WaitMs(ms)) => Self::Wait(ms),
            RawStep::Shortcut(does) => Self::Shortcut(does),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Macro {
    #[serde(
        deserialize_with = "deserialize_name",
        skip_serializing_if = "String::is_empty"
    )]
    pub name: String,
    #[serde(rename = "on", skip_serializing_if = "is_true")]
    pub is_on: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger: Option<MacroTrigger>,
    #[serde(skip_serializing_if = "is_once")]
    pub repeat: MacroRepeat,
    #[serde(
        deserialize_with = "deserialize_programs",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub programs: Vec<String>,
    #[serde(
        deserialize_with = "deserialize_steps",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub steps: Vec<MacroStep>,
}

impl Default for Macro {
    fn default() -> Self {
        Self {
            name: String::new(),
            is_on: true,
            trigger: None,
            repeat: MacroRepeat::Once,
            programs: Vec::new(),
            steps: Vec::new(),
        }
    }
}

impl Macro {
    pub fn sanitized(&self) -> Self {
        let name = truncate_utf8(&self.name, MAX_NAME_LEN).to_owned();
        let programs = self
            .programs
            .iter()
            .filter(|program| !program.is_empty() && program.len() <= MAX_PROGRAM_LEN)
            .take(MAX_PROGRAMS)
            .cloned()
            .collect();
        let steps = self
            .steps
            .iter()
            .filter_map(sanitize_step)
            .take(MAX_STEPS)
            .collect();

        Self {
            name,
            is_on: self.is_on,
            trigger: self.trigger,
            repeat: self.repeat,
            programs,
            steps,
        }
    }

    pub fn matches_program(&self, app_id: &str, program: Option<&str>) -> bool {
        if self.programs.is_empty() {
            return true;
        }

        self.programs.iter().any(|wanted| {
            is_same_program(wanted, app_id)
                || program.is_some_and(|name| is_same_program(wanted, name))
        })
    }
}

pub fn push_recorded_step(
    steps: &mut Vec<MacroStep>,
    last_time: &mut Option<u32>,
    time: u32,
    step: MacroStep,
) -> bool {
    if steps.len() >= MAX_STEPS {
        return false;
    }

    if let Some(previous) = *last_time {
        let elapsed = time.saturating_sub(previous).min(MAX_WAIT_MS);

        if elapsed > 0 {
            if steps.len() + 1 >= MAX_STEPS {
                return false;
            }

            steps.push(MacroStep::Wait(elapsed));
        }
    }

    *last_time = Some(time);
    steps.push(step);
    true
}

fn sanitize_step(step: &MacroStep) -> Option<MacroStep> {
    match *step {
        MacroStep::Wait(ms) if (1..=MAX_WAIT_MS).contains(&ms) => Some(MacroStep::Wait(ms)),
        MacroStep::Wait(_) => None,

        MacroStep::Wheel { x, y } => {
            let x = x.clamp(-MAX_WHEEL_NOTCHES, MAX_WHEEL_NOTCHES);
            let y = y.clamp(-MAX_WHEEL_NOTCHES, MAX_WHEEL_NOTCHES);

            (x != 0 || y != 0).then_some(MacroStep::Wheel { x, y })
        }

        other => Some(other),
    }
}

fn truncate_utf8(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }

    let mut end = max_bytes;

    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }

    &text[..end]
}

fn is_same_program(program: &str, other: &str) -> bool {
    let plain = |name: &str| -> Cow<'_, str> {
        let name = name.strip_suffix(".desktop").unwrap_or(name);

        Cow::Owned(name.to_lowercase())
    };

    !program.is_empty() && !other.is_empty() && plain(program) == plain(other)
}

const fn is_true(value: &bool) -> bool {
    *value
}

const fn is_once(value: &MacroRepeat) -> bool {
    matches!(value, MacroRepeat::Once)
}

const fn is_zero_i16(value: &i16) -> bool {
    *value == 0
}

fn deserialize_name<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let name = String::deserialize(deserializer)?;

    if name.len() > MAX_NAME_LEN {
        Err(de::Error::custom("macro name too long"))
    } else {
        Ok(name)
    }
}

fn deserialize_programs<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<String>, D::Error> {
    struct ProgramsVisitor;

    impl<'de> Visitor<'de> for ProgramsVisitor {
        type Value = Vec<String>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a list of program names")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut programs = Vec::new();

            while programs.len() < MAX_PROGRAMS {
                let Some(program) = seq.next_element::<String>()? else {
                    return Ok(programs);
                };

                if !program.is_empty() && program.len() <= MAX_PROGRAM_LEN {
                    programs.push(program);
                }
            }

            while seq.next_element::<IgnoredAny>()?.is_some() {}

            Ok(programs)
        }
    }

    deserializer.deserialize_seq(ProgramsVisitor)
}

fn deserialize_steps<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<MacroStep>, D::Error> {
    struct StepsVisitor;

    impl<'de> Visitor<'de> for StepsVisitor {
        type Value = Vec<MacroStep>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a list of macro steps")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut steps = Vec::new();

            while steps.len() < MAX_STEPS {
                let Some(step) = seq.next_element::<MacroStep>()? else {
                    return Ok(steps);
                };

                steps.push(step);
            }

            while seq.next_element::<IgnoredAny>()?.is_some() {}

            Ok(steps)
        }
    }

    deserializer.deserialize_seq(StepsVisitor)
}

pub(crate) fn deserialize_macros<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<Macro>, D::Error> {
    struct MacrosVisitor;

    impl<'de> Visitor<'de> for MacrosVisitor {
        type Value = Vec<Macro>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a list of macros")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut macros = Vec::new();

            while macros.len() < MAX_MACROS {
                let Some(entry) = seq.next_element::<Macro>()? else {
                    return Ok(macros);
                };

                macros.push(entry);
            }

            while seq.next_element::<IgnoredAny>()?.is_some() {}

            Ok(macros)
        }
    }

    deserializer.deserialize_seq(MacrosVisitor)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use vde_core::{Held, Key};

    use super::{
        MAX_MACROS, MAX_NAME_LEN, MAX_STEPS, MAX_WAIT_MS, MAX_WHEEL_NOTCHES, Macro, MacroKey,
        MacroRepeat, MacroStep, MacroTrigger, MouseButton, push_recorded_step,
    };
    use crate::{Does, GamepadButton, Settings, understood::understood};

    #[test]
    fn an_older_file_loads_without_macros_and_usual_settings_write_nothing() {
        let (older, skipped) = understood::<Settings>("version = 1\naccent = \"blue\"\n").unwrap();

        assert!(skipped.is_empty());
        assert!(older.macros.is_empty());

        let written = Settings::default()
            .edited(Path::new("settings.toml"), "")
            .unwrap();

        assert!(!written.contains("macros"));
        assert!(!written.contains("stop-macros"));
    }

    #[test]
    fn macros_round_trip_every_trigger_repeat_and_step_kind() {
        let settings = Settings {
            macros: vec![
                Macro {
                    name: "Quick ping".to_owned(),
                    is_on: true,
                    trigger: Some(MacroTrigger::Button(MouseButton::Side)),
                    repeat: MacroRepeat::WhileHeld,
                    programs: vec!["steam_app_730".to_owned()],
                    steps: vec![
                        MacroStep::KeyDown("e".parse().unwrap()),
                        MacroStep::Wait(45),
                        MacroStep::ButtonDown(MouseButton::Left),
                        MacroStep::ButtonUp(MouseButton::Left),
                        MacroStep::Wait(120),
                        MacroStep::KeyUp("e".parse().unwrap()),
                    ],
                },
                Macro {
                    name: "Craft iron stack".to_owned(),
                    is_on: false,
                    trigger: Some(MacroTrigger::Gamepad(GamepadButton::RightBumper)),
                    repeat: MacroRepeat::UntilPressedAgain,
                    programs: vec!["factorio".to_owned(), "blender".to_owned()],
                    steps: vec![
                        MacroStep::KeyDown(MacroKey(Key::Held(Held::LeftControl))),
                        MacroStep::Wheel { x: 0, y: -2 },
                        MacroStep::Wheel { x: 1, y: 0 },
                        MacroStep::KeyUp(MacroKey(Key::Held(Held::LeftControl))),
                    ],
                },
                Macro {
                    name: "Mute mic".to_owned(),
                    is_on: true,
                    trigger: Some(MacroTrigger::Key("ctrl+shift+m".parse().unwrap())),
                    repeat: MacroRepeat::Once,
                    programs: Vec::new(),
                    steps: vec![MacroStep::Shortcut(Does::Microphone)],
                },
            ],
            ..Settings::default()
        };

        let written = settings.edited(Path::new("settings.toml"), "").unwrap();
        let (reloaded, skipped) = understood::<Settings>(&written).unwrap();

        assert!(skipped.is_empty(), "skipped: {skipped:?}\n{written}");
        assert_eq!(reloaded.macros, settings.macros);
    }

    #[test]
    fn hostile_macro_entries_fall_away_one_by_one_and_bounds_hold() {
        let huge_name = "x".repeat(MAX_NAME_LEN + 10);
        let text = format!(
            r#"
[[macros]]
name = "Valid"
on = "nope"
trigger = {{ button = "banana" }}
repeat = "forever"
programs = ["factorio", "", "blender"]
steps = [
    {{ key-down = "e" }},
    {{ wait = 0 }},
    {{ wait = {too_long} }},
    {{ wheel = {{ x = 0, y = 0 }} }},
    {{ wheel = {{ y = {too_fast} }} }},
    {{ key-down = "not-a-real-key" }},
    {{ shortcut = "not-a-shortcut" }},
    {{ button-down = "left" }},
    {{ wait = 25 }},
    {{ button-up = "left" }},
    {{ key-up = "e" }},
]

[[macros]]
name = "{huge_name}"
trigger = {{ key = "f9" }}
steps = [{{ shortcut = "microphone" }}]
"#,
            too_long = MAX_WAIT_MS + 1,
            too_fast = MAX_WHEEL_NOTCHES + 1,
        );

        let (settings, skipped) = understood::<Settings>(&text).unwrap();

        assert_eq!(settings.macros.len(), 2);

        let first = &settings.macros[0];

        assert_eq!(first.name, "Valid");
        assert!(first.is_on);
        assert_eq!(first.trigger, None);
        assert_eq!(first.repeat, MacroRepeat::Once);
        assert_eq!(
            first.programs,
            ["factorio", "blender"],
            "skipped: {skipped:?}"
        );
        assert_eq!(
            first.steps,
            [
                MacroStep::KeyDown("e".parse().unwrap()),
                MacroStep::ButtonDown(MouseButton::Left),
                MacroStep::Wait(25),
                MacroStep::ButtonUp(MouseButton::Left),
                MacroStep::KeyUp("e".parse().unwrap()),
            ]
        );

        let second = &settings.macros[1];

        assert_eq!(second.name, "");
        assert_eq!(
            second.trigger,
            Some(MacroTrigger::Key("f9".parse().unwrap()))
        );
        assert_eq!(second.steps, [MacroStep::Shortcut(Does::Microphone)]);
        assert!(!skipped.is_empty());
    }

    #[test]
    fn too_many_macros_and_too_many_steps_are_bounded() {
        let mut text = String::new();

        for i in 0..(MAX_MACROS + 20) {
            text.push_str(&format!("[[macros]]\nname = \"m{i}\"\n"));
        }

        let (settings, skipped) = understood::<Settings>(&text).unwrap();

        assert!(skipped.is_empty());
        assert_eq!(settings.macros.len(), MAX_MACROS);

        let many_steps = (0..(MAX_STEPS + 50))
            .map(|_| "{ wait = 10 }")
            .collect::<Vec<_>>()
            .join(", ");
        let steps_text = format!("[[macros]]\nname = \"big\"\nsteps = [{many_steps}]\n");
        let (settings, skipped) = understood::<Settings>(&steps_text).unwrap();

        assert!(skipped.is_empty());
        assert_eq!(settings.macros[0].steps.len(), MAX_STEPS);
    }

    #[test]
    fn recorded_steps_insert_clamped_waits_and_respect_the_step_limit() {
        let mut steps = Vec::new();
        let mut last = None;

        assert!(push_recorded_step(
            &mut steps,
            &mut last,
            100,
            MacroStep::KeyDown("e".parse().unwrap())
        ));
        assert!(push_recorded_step(
            &mut steps,
            &mut last,
            145,
            MacroStep::ButtonDown(MouseButton::Left)
        ));
        assert!(push_recorded_step(
            &mut steps,
            &mut last,
            145,
            MacroStep::ButtonUp(MouseButton::Left)
        ));
        assert!(push_recorded_step(
            &mut steps,
            &mut last,
            100_000,
            MacroStep::KeyUp("e".parse().unwrap())
        ));

        assert_eq!(
            steps,
            [
                MacroStep::KeyDown("e".parse().unwrap()),
                MacroStep::Wait(45),
                MacroStep::ButtonDown(MouseButton::Left),
                MacroStep::ButtonUp(MouseButton::Left),
                MacroStep::Wait(MAX_WAIT_MS),
                MacroStep::KeyUp("e".parse().unwrap()),
            ]
        );
    }
}
