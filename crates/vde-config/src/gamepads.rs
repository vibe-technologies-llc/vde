use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize, de};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum GamepadButton {
    South,
    East,
    North,
    West,
    LeftBumper,
    RightBumper,
    LeftTrigger,
    RightTrigger,
    Back,
    Start,
    Guide,
    LeftStick,
    RightStick,
    DpadUp,
    DpadDown,
    DpadLeft,
    DpadRight,
    Share,
    Touchpad,
    Paddle1,
    Paddle2,
    Paddle3,
    Paddle4,
}

impl GamepadButton {
    pub const ALL: [Self; 23] = [
        Self::South,
        Self::East,
        Self::North,
        Self::West,
        Self::LeftBumper,
        Self::RightBumper,
        Self::LeftTrigger,
        Self::RightTrigger,
        Self::Back,
        Self::Start,
        Self::Guide,
        Self::LeftStick,
        Self::RightStick,
        Self::DpadUp,
        Self::DpadDown,
        Self::DpadLeft,
        Self::DpadRight,
        Self::Share,
        Self::Touchpad,
        Self::Paddle1,
        Self::Paddle2,
        Self::Paddle3,
        Self::Paddle4,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::South => "south",
            Self::East => "east",
            Self::North => "north",
            Self::West => "west",
            Self::LeftBumper => "left-bumper",
            Self::RightBumper => "right-bumper",
            Self::LeftTrigger => "left-trigger",
            Self::RightTrigger => "right-trigger",
            Self::Back => "back",
            Self::Start => "start",
            Self::Guide => "guide",
            Self::LeftStick => "left-stick",
            Self::RightStick => "right-stick",
            Self::DpadUp => "dpad-up",
            Self::DpadDown => "dpad-down",
            Self::DpadLeft => "dpad-left",
            Self::DpadRight => "dpad-right",
            Self::Share => "share",
            Self::Touchpad => "touchpad",
            Self::Paddle1 => "paddle1",
            Self::Paddle2 => "paddle2",
            Self::Paddle3 => "paddle3",
            Self::Paddle4 => "paddle4",
        }
    }

    pub fn called(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|button| button.key() == name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub struct AxisRange {
    pub min: i32,
    pub center: i32,
    pub max: i32,
}

impl AxisRange {
    pub const fn is_valid(self) -> bool {
        self.min < self.center && self.center < self.max
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub struct TriggerRange {
    pub min: i32,
    pub max: i32,
}

impl TriggerRange {
    pub const fn is_valid(self) -> bool {
        self.min < self.max
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct StickSettings {
    #[serde(deserialize_with = "deserialize_inner_dead_zone")]
    pub inner_dead_zone: f64,
    #[serde(deserialize_with = "deserialize_outer_dead_zone")]
    pub outer_dead_zone: f64,
    #[serde(deserialize_with = "deserialize_curve")]
    pub curve: f64,
    pub invert_x: bool,
    pub invert_y: bool,
    #[serde(deserialize_with = "deserialize_axis_range")]
    pub range_x: Option<AxisRange>,
    #[serde(deserialize_with = "deserialize_axis_range")]
    pub range_y: Option<AxisRange>,
}

impl StickSettings {
    pub const MAX_INNER_DEAD_ZONE: f64 = 0.9;
    pub const MAX_OUTER_DEAD_ZONE: f64 = 0.5;
    pub const MIN_CURVE: f64 = 0.25;
    pub const MAX_CURVE: f64 = 4.0;
    pub const MAX_COMBINED_DEAD_ZONE: f64 = 0.95;

    pub fn sanitized(&self) -> Self {
        let inner = valid_or(self.inner_dead_zone, 0.0, Self::MAX_INNER_DEAD_ZONE, 0.0);
        let raw_outer = valid_or(self.outer_dead_zone, 0.0, Self::MAX_OUTER_DEAD_ZONE, 0.0);

        let outer = if inner + raw_outer <= Self::MAX_COMBINED_DEAD_ZONE {
            raw_outer
        } else {
            0.0
        };

        Self {
            inner_dead_zone: inner,
            outer_dead_zone: outer,
            curve: valid_or(self.curve, Self::MIN_CURVE, Self::MAX_CURVE, 1.0),
            invert_x: self.invert_x,
            invert_y: self.invert_y,
            range_x: self.range_x.filter(|range| range.is_valid()),
            range_y: self.range_y.filter(|range| range.is_valid()),
        }
    }

    pub fn is_usual(&self) -> bool {
        self.sanitized() == Self::default()
    }
}

impl Default for StickSettings {
    fn default() -> Self {
        Self {
            inner_dead_zone: 0.0,
            outer_dead_zone: 0.0,
            curve: 1.0,
            invert_x: false,
            invert_y: false,
            range_x: None,
            range_y: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct TriggerSettings {
    #[serde(deserialize_with = "deserialize_inner_dead_zone")]
    pub inner_dead_zone: f64,
    #[serde(deserialize_with = "deserialize_outer_dead_zone")]
    pub outer_dead_zone: f64,
    #[serde(deserialize_with = "deserialize_curve")]
    pub curve: f64,
    pub invert: bool,
    #[serde(deserialize_with = "deserialize_trigger_range")]
    pub range: Option<TriggerRange>,
}

impl TriggerSettings {
    pub fn sanitized(&self) -> Self {
        let inner = valid_or(
            self.inner_dead_zone,
            0.0,
            StickSettings::MAX_INNER_DEAD_ZONE,
            0.0,
        );
        let raw_outer = valid_or(
            self.outer_dead_zone,
            0.0,
            StickSettings::MAX_OUTER_DEAD_ZONE,
            0.0,
        );

        let outer = if inner + raw_outer <= StickSettings::MAX_COMBINED_DEAD_ZONE {
            raw_outer
        } else {
            0.0
        };

        Self {
            inner_dead_zone: inner,
            outer_dead_zone: outer,
            curve: valid_or(
                self.curve,
                StickSettings::MIN_CURVE,
                StickSettings::MAX_CURVE,
                1.0,
            ),
            invert: self.invert,
            range: self.range.filter(|range| range.is_valid()),
        }
    }

    pub fn is_usual(&self) -> bool {
        self.sanitized() == Self::default()
    }
}

impl Default for TriggerSettings {
    fn default() -> Self {
        Self {
            inner_dead_zone: 0.0,
            outer_dead_zone: 0.0,
            curve: 1.0,
            invert: false,
            range: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Gamepad {
    pub left_stick: StickSettings,
    pub right_stick: StickSettings,
    pub left_trigger: TriggerSettings,
    pub right_trigger: TriggerSettings,
    pub swap_sticks: bool,
    pub swap_triggers: bool,
    pub buttons: BTreeMap<GamepadButton, GamepadButton>,
}

impl Gamepad {
    pub fn sanitized(&self) -> Self {
        let buttons = self
            .buttons
            .iter()
            .filter(|(from, to)| from != to)
            .map(|(from, to)| (*from, *to))
            .collect();

        Self {
            left_stick: self.left_stick.sanitized(),
            right_stick: self.right_stick.sanitized(),
            left_trigger: self.left_trigger.sanitized(),
            right_trigger: self.right_trigger.sanitized(),
            swap_sticks: self.swap_sticks,
            swap_triggers: self.swap_triggers,
            buttons,
        }
    }

    pub fn is_usual(&self) -> bool {
        self.sanitized() == Self::default()
    }

    pub fn has_dead_zone(&self) -> bool {
        let clean = self.sanitized();

        clean.left_stick.inner_dead_zone > 0.0
            || clean.right_stick.inner_dead_zone > 0.0
            || clean.left_trigger.inner_dead_zone > 0.0
            || clean.right_trigger.inner_dead_zone > 0.0
    }

    pub fn has_sdl_remapping(&self) -> bool {
        let clean = self.sanitized();

        clean.swap_sticks
            || clean.swap_triggers
            || clean.left_stick.invert_x
            || clean.left_stick.invert_y
            || clean.right_stick.invert_x
            || clean.right_stick.invert_y
            || clean.left_trigger.invert
            || clean.right_trigger.invert
            || !clean.buttons.is_empty()
    }
}

fn valid_or(value: f64, least: f64, most: f64, usual: f64) -> f64 {
    if value.is_finite() && (least..=most).contains(&value) {
        value
    } else {
        usual
    }
}

fn deserialize_bounded<'de, D>(deserializer: D, least: f64, most: f64) -> Result<f64, D::Error>
where
    D: Deserializer<'de>,
{
    let value = f64::deserialize(deserializer)?;

    if value.is_finite() && (least..=most).contains(&value) {
        Ok(value)
    } else {
        Err(de::Error::custom("out of range"))
    }
}

fn deserialize_inner_dead_zone<'de, D>(deserializer: D) -> Result<f64, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_bounded(deserializer, 0.0, StickSettings::MAX_INNER_DEAD_ZONE)
}

fn deserialize_outer_dead_zone<'de, D>(deserializer: D) -> Result<f64, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_bounded(deserializer, 0.0, StickSettings::MAX_OUTER_DEAD_ZONE)
}

fn deserialize_curve<'de, D>(deserializer: D) -> Result<f64, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_bounded(
        deserializer,
        StickSettings::MIN_CURVE,
        StickSettings::MAX_CURVE,
    )
}

fn deserialize_axis_range<'de, D>(deserializer: D) -> Result<Option<AxisRange>, D::Error>
where
    D: Deserializer<'de>,
{
    let range = Option::<AxisRange>::deserialize(deserializer)?;

    match range {
        Some(range) if !range.is_valid() => Err(de::Error::custom("invalid axis range")),
        other => Ok(other),
    }
}

fn deserialize_trigger_range<'de, D>(deserializer: D) -> Result<Option<TriggerRange>, D::Error>
where
    D: Deserializer<'de>,
{
    let range = Option::<TriggerRange>::deserialize(deserializer)?;

    match range {
        Some(range) if !range.is_valid() => Err(de::Error::custom("invalid trigger range")),
        other => Ok(other),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{AxisRange, Gamepad, GamepadButton, StickSettings, TriggerRange, TriggerSettings};
    use crate::{Settings, understood::understood};

    #[test]
    fn an_older_file_has_no_gamepads_and_usual_settings_write_none() {
        let (older, skipped) = understood::<Settings>("version = 1\naccent = \"blue\"\n").unwrap();

        assert!(skipped.is_empty());
        assert!(older.gamepads.is_empty());

        let mut usual = Settings::default();

        usual
            .gamepads
            .insert("045e:0b12:050f".to_owned(), Gamepad::default());

        let written = usual
            .edited(std::path::Path::new("settings.toml"), "")
            .unwrap();

        assert!(!written.contains("gamepads"));
    }

    #[test]
    fn strange_or_out_of_range_gamepad_values_fall_back_one_by_one() {
        let text = r#"
[gamepads."serial:aa:bb:cc:dd:ee:ff"]
swap-sticks = true
swap-triggers = "yes"

[gamepads."serial:aa:bb:cc:dd:ee:ff".left-stick]
inner-dead-zone = 1.5
outer-dead-zone = 0.1
curve = 0.0
invert-x = true
range-x = { min = 100, center = 0, max = -100 }
range-y = { min = -30000, center = 200, max = 31000 }

[gamepads."serial:aa:bb:cc:dd:ee:ff".left-trigger]
inner-dead-zone = -0.2
curve = 1.75
range = { min = 200, max = 100 }

[gamepads."serial:aa:bb:cc:dd:ee:ff".buttons]
south = "east"
north = "triangle-not-a-place"
"#;

        let (settings, skipped) = understood::<Settings>(text).unwrap();
        let pad = &settings.gamepads["serial:aa:bb:cc:dd:ee:ff"];

        assert!(pad.swap_sticks);
        assert!(!pad.swap_triggers);
        assert_eq!(pad.left_stick.inner_dead_zone, 0.0);
        assert_eq!(pad.left_stick.outer_dead_zone, 0.1);
        assert_eq!(pad.left_stick.curve, 1.0);
        assert!(pad.left_stick.invert_x);
        assert_eq!(pad.left_stick.range_x, None);
        assert_eq!(
            pad.left_stick.range_y,
            Some(AxisRange {
                min: -30000,
                center: 200,
                max: 31000,
            })
        );
        assert_eq!(pad.left_trigger.inner_dead_zone, 0.0);
        assert_eq!(pad.left_trigger.curve, 1.75);
        assert_eq!(pad.left_trigger.range, None);
        assert_eq!(
            pad.buttons,
            BTreeMap::from([(GamepadButton::South, GamepadButton::East)])
        );
        assert_eq!(skipped.len(), 7);
    }

    #[test]
    fn gamepad_settings_round_trip_and_drop_identity_remaps() {
        let mut settings = Settings::default();

        settings.gamepads.insert(
            "serial:aa:bb:cc:dd:ee:ff".to_owned(),
            Gamepad {
                left_stick: StickSettings {
                    inner_dead_zone: 0.12,
                    outer_dead_zone: 0.05,
                    curve: 1.5,
                    invert_x: false,
                    invert_y: true,
                    range_x: Some(AxisRange {
                        min: -31000,
                        center: 400,
                        max: 32000,
                    }),
                    range_y: None,
                },
                right_stick: StickSettings::default(),
                left_trigger: TriggerSettings {
                    inner_dead_zone: 0.08,
                    outer_dead_zone: 0.04,
                    curve: 0.8,
                    invert: true,
                    range: Some(TriggerRange { min: 10, max: 245 }),
                },
                right_trigger: TriggerSettings::default(),
                swap_sticks: true,
                swap_triggers: false,
                buttons: BTreeMap::from([
                    (GamepadButton::South, GamepadButton::East),
                    (GamepadButton::East, GamepadButton::South),
                    (GamepadButton::North, GamepadButton::North),
                ]),
            },
        );

        let written = settings
            .edited(std::path::Path::new("settings.toml"), "")
            .unwrap();
        let (reloaded, skipped) = understood::<Settings>(&written).unwrap();

        assert!(skipped.is_empty());
        assert_eq!(
            reloaded.gamepads["serial:aa:bb:cc:dd:ee:ff"],
            settings.gamepads["serial:aa:bb:cc:dd:ee:ff"].sanitized()
        );
        assert!(!written.contains("right-stick"));
        assert!(!written.contains("right-trigger"));
        assert!(!written.contains("north ="));
    }

    #[test]
    fn sanitizing_falls_back_for_nan_and_overlapping_dead_zones() {
        let strange = Gamepad {
            left_stick: StickSettings {
                inner_dead_zone: 0.8,
                outer_dead_zone: 0.3,
                curve: f64::NAN,
                invert_x: true,
                invert_y: false,
                range_x: Some(AxisRange {
                    min: 0,
                    center: 0,
                    max: 0,
                }),
                range_y: None,
            },
            ..Gamepad::default()
        };

        let clean = strange.sanitized();

        assert_eq!(clean.left_stick.inner_dead_zone, 0.8);
        assert_eq!(clean.left_stick.outer_dead_zone, 0.0);
        assert_eq!(clean.left_stick.curve, 1.0);
        assert!(clean.left_stick.invert_x);
        assert_eq!(clean.left_stick.range_x, None);
    }
}
