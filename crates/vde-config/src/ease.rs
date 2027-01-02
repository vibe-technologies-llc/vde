use std::time::Duration;

use serde::{Deserialize, Deserializer, Serialize, de};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Colours {
    #[default]
    AsTheyAre,
    Grey,
    ForWeakRed,
    ForWeakGreen,
    ForWeakBlue,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum FocusRing {
    #[default]
    Usual,
    Heavier,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MagnifierShape {
    #[default]
    WholeScreen,
    Lens,
    PartOfTheScreen,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Magnifier {
    pub shape: MagnifierShape,
    pub turns_light_to_dark: bool,
    pub follows_the_focus: bool,
}

impl Default for Magnifier {
    fn default() -> Self {
        Self {
            shape: MagnifierShape::default(),
            turns_light_to_dark: false,
            follows_the_focus: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Flash {
    #[default]
    Off,
    Window,
    Screen,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Hearing {
    #[serde(rename = "mono")]
    pub is_mono: bool,
    #[serde(deserialize_with = "read_balance")]
    pub balance: i8,
    pub flash: Flash,
    pub notices_stay: bool,
}

impl Hearing {
    pub const MOST_BALANCE: i8 = 100;

    pub fn balance(self) -> i8 {
        self.balance.clamp(-Self::MOST_BALANCE, Self::MOST_BALANCE)
    }
}

fn read_balance<'de, D: Deserializer<'de>>(deserializer: D) -> Result<i8, D::Error> {
    let value = i64::deserialize(deserializer)?;

    i8::try_from(value)
        .ok()
        .filter(|value| (-Hearing::MOST_BALANCE..=Hearing::MOST_BALANCE).contains(value))
        .ok_or_else(|| {
            de::Error::invalid_value(de::Unexpected::Signed(value), &"a balance from -100 to 100")
        })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum KeyboardSize {
    Small,
    #[default]
    Usual,
    Large,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Ease {
    #[serde(rename = "high-contrast")]
    pub is_in_high_contrast: bool,
    pub colours: Colours,
    pub focus_ring: FocusRing,
    #[serde(rename = "keys-stick")]
    pub do_keys_stick: bool,
    #[serde(rename = "keys-held-for")]
    pub are_keys_held_for: u32,
    #[serde(rename = "keys-rest-for")]
    pub do_keys_rest_for: u32,
    #[serde(rename = "shaking-finds-the-pointer")]
    pub enlarges_a_shaken_pointer: bool,
    #[serde(rename = "screen-reader")]
    pub reads_the_screen: bool,
    #[serde(rename = "press-by-letters")]
    pub presses_by_letters: bool,
    pub magnifier: Magnifier,
    pub hearing: Hearing,
    #[serde(rename = "screen-keyboard")]
    pub types_on_the_screen: bool,
    #[serde(rename = "screen-keyboard-size")]
    pub keyboard_size: KeyboardSize,
    #[serde(rename = "screen-keyboard-floats")]
    pub does_the_keyboard_float: bool,
    #[serde(rename = "screen-keyboard-proposes")]
    pub proposes_words: bool,
    #[serde(rename = "number-pad-moves-the-pointer")]
    pub steers_by_the_number_pad: bool,
    #[serde(rename = "keys-move-the-pointer-at")]
    pub steers_at: u32,
    #[serde(rename = "resting-clicks")]
    pub clicks_by_resting: bool,
    #[serde(rename = "resting-clicks-after")]
    pub clicks_after: u32,
}

impl Default for Ease {
    fn default() -> Self {
        Self {
            is_in_high_contrast: false,
            colours: Colours::default(),
            focus_ring: FocusRing::default(),
            do_keys_stick: false,
            are_keys_held_for: 0,
            do_keys_rest_for: 0,
            enlarges_a_shaken_pointer: true,
            reads_the_screen: false,
            presses_by_letters: true,
            magnifier: Magnifier::default(),
            hearing: Hearing::default(),
            types_on_the_screen: false,
            keyboard_size: KeyboardSize::default(),
            does_the_keyboard_float: false,
            proposes_words: true,
            steers_by_the_number_pad: false,
            steers_at: 1200,
            clicks_by_resting: false,
            clicks_after: 800,
        }
    }
}

impl Ease {
    pub const LONGEST: u32 = 1000;
    pub const SPEEDS: [u32; 2] = [200, 4000];
    pub const RESTS: [u32; 2] = [300, 3000];

    pub fn held_for(&self) -> Duration {
        Duration::from_millis(self.are_keys_held_for.min(Self::LONGEST).into())
    }

    pub fn rests_for(&self) -> Duration {
        Duration::from_millis(self.do_keys_rest_for.min(Self::LONGEST).into())
    }

    pub fn steers_at(&self) -> f64 {
        let [slowest, fastest] = Self::SPEEDS;

        self.steers_at.clamp(slowest, fastest).into()
    }

    pub fn clicks_once_rested_for(&self) -> Option<Duration> {
        let [shortest, longest] = Self::RESTS;

        self.clicks_by_resting
            .then(|| Duration::from_millis(self.clicks_after.clamp(shortest, longest).into()))
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{Flash, Hearing, Magnifier, MagnifierShape};
    use crate::Settings;

    fn read(text: &str) -> (Settings, Vec<String>) {
        let (settings, skipped) = Settings::parsed(Path::new("settings.toml"), text).unwrap();

        (settings, skipped.iter().map(ToString::to_string).collect())
    }

    #[test]
    fn a_file_of_before_the_shapes_has_the_magnifier_over_the_whole_screen() {
        let (settings, skipped) = read("version = 1\n\n[ease]\ncolours = \"grey\"\n");

        assert_eq!(settings.ease.magnifier, Magnifier::default());
        assert_eq!(settings.ease.magnifier.shape, MagnifierShape::WholeScreen);
        assert!(!settings.ease.magnifier.turns_light_to_dark);
        assert!(settings.ease.magnifier.follows_the_focus);
        assert!(skipped.is_empty(), "{skipped:?}");
    }

    #[test]
    fn a_shape_and_dark_for_light_are_read_and_strange_values_fall_back_to_the_usual() {
        let (settings, _) = read(
            "[ease.magnifier]\nshape = \"part-of-the-screen\"\nturns-light-to-dark = true\nfollows-the-focus = false\n",
        );

        assert_eq!(
            settings.ease.magnifier,
            Magnifier {
                shape: MagnifierShape::PartOfTheScreen,
                turns_light_to_dark: true,
                follows_the_focus: false,
            }
        );

        let written = settings.edited(Path::new("settings.toml"), "").unwrap();
        let (reread, skipped) = read(&written);

        assert_eq!(reread.ease.magnifier, settings.ease.magnifier);
        assert!(skipped.is_empty(), "{skipped:?}");

        let usual = Settings::default()
            .edited(Path::new("settings.toml"), "")
            .unwrap();

        assert!(!usual.contains("follows-the-focus"), "{usual}");

        let (settings, skipped) = read(
            "[ease]\ncolours = \"grey\"\n\n[ease.magnifier]\nshape = \"hexagon\"\nturns-light-to-dark = 3\nfollows-the-focus = \"sometimes\"\n",
        );

        assert_eq!(settings.ease.magnifier, Magnifier::default());
        assert_eq!(settings.ease.colours, crate::Colours::Grey);
        assert_eq!(
            skipped,
            [
                "ease.magnifier.follows-the-focus",
                "ease.magnifier.shape",
                "ease.magnifier.turns-light-to-dark",
            ]
        );
    }

    #[test]
    fn an_older_file_has_hearing_off_and_in_the_middle_and_nothing_written_when_usual() {
        let (settings, skipped) = read("version = 1\n\n[ease]\ncolours = \"grey\"\n");

        assert_eq!(settings.ease.hearing, Hearing::default());
        assert!(!settings.ease.hearing.is_mono);
        assert_eq!(settings.ease.hearing.balance, 0);
        assert_eq!(settings.ease.hearing.flash, Flash::Off);
        assert!(!settings.ease.hearing.notices_stay);
        assert!(skipped.is_empty(), "{skipped:?}");

        let written = Settings::default()
            .edited(Path::new("settings.toml"), "")
            .unwrap();

        assert!(!written.contains("hearing"), "{written}");
    }

    #[test]
    fn hearing_settings_are_read_written_and_strange_values_fall_back_to_the_usual() {
        let mut settings = Settings::default();

        settings.ease.hearing = Hearing {
            is_mono: true,
            balance: -35,
            flash: Flash::Window,
            notices_stay: true,
        };

        let written = settings.edited(Path::new("settings.toml"), "").unwrap();
        let (reread, skipped) = read(&written);

        assert_eq!(reread.ease.hearing, settings.ease.hearing);
        assert!(skipped.is_empty(), "{skipped:?}");

        let (fallback, skipped) = read(
            "[ease]\ncolours = \"grey\"\n\n[ease.hearing]\nmono = 3\nbalance = 120\nflash = \"strobe\"\nnotices-stay = \"yes\"\n",
        );

        assert_eq!(fallback.ease.hearing, Hearing::default());
        assert_eq!(fallback.ease.colours, crate::Colours::Grey);
        assert_eq!(
            skipped,
            [
                "ease.hearing.balance",
                "ease.hearing.flash",
                "ease.hearing.mono",
                "ease.hearing.notices-stay",
            ]
        );

        let (too_low, skipped) = read("[ease.hearing]\nbalance = -101\nflash = \"screen\"\n");

        assert_eq!(too_low.ease.hearing.balance, 0);
        assert_eq!(too_low.ease.hearing.flash, Flash::Screen);
        assert_eq!(skipped, ["ease.hearing.balance"]);
    }

    #[test]
    fn press_by_letters_is_on_by_default_can_be_turned_off_and_strange_values_fall_back() {
        let (older, skipped) = read("version = 1\n\n[ease]\ncolours = \"grey\"\n");

        assert!(older.ease.presses_by_letters);
        assert!(skipped.is_empty(), "{skipped:?}");

        let usual = Settings::default()
            .edited(Path::new("settings.toml"), "")
            .unwrap();

        assert!(!usual.contains("press-by-letters"), "{usual}");

        let mut settings = Settings::default();

        settings.ease.presses_by_letters = false;

        let written = settings.edited(Path::new("settings.toml"), "").unwrap();
        let (reread, skipped) = read(&written);

        assert!(!reread.ease.presses_by_letters);
        assert!(skipped.is_empty(), "{skipped:?}");

        let (fallback, skipped) = read("[ease]\npress-by-letters = \"always\"\n");

        assert!(fallback.ease.presses_by_letters);
        assert_eq!(skipped, ["ease.press-by-letters"]);
    }
}
