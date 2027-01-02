use std::time::Duration;

use serde::{Deserialize, Serialize};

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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Magnifier {
    pub shape: MagnifierShape,
    pub turns_light_to_dark: bool,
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
    pub magnifier: Magnifier,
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
            magnifier: Magnifier::default(),
        }
    }
}

impl Ease {
    pub const LONGEST: u32 = 1000;

    pub fn held_for(&self) -> Duration {
        Duration::from_millis(self.are_keys_held_for.min(Self::LONGEST).into())
    }

    pub fn rests_for(&self) -> Duration {
        Duration::from_millis(self.do_keys_rest_for.min(Self::LONGEST).into())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{Magnifier, MagnifierShape};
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
        assert!(skipped.is_empty(), "{skipped:?}");
    }

    #[test]
    fn a_shape_and_dark_for_light_are_read_and_strange_values_fall_back_to_the_usual() {
        let (settings, _) =
            read("[ease.magnifier]\nshape = \"part-of-the-screen\"\nturns-light-to-dark = true\n");

        assert_eq!(
            settings.ease.magnifier,
            Magnifier {
                shape: MagnifierShape::PartOfTheScreen,
                turns_light_to_dark: true,
            }
        );

        let (settings, skipped) = read(
            "[ease]\ncolours = \"grey\"\n\n[ease.magnifier]\nshape = \"hexagon\"\nturns-light-to-dark = 3\n",
        );

        assert_eq!(settings.ease.magnifier, Magnifier::default());
        assert_eq!(settings.ease.colours, crate::Colours::Grey);
        assert_eq!(
            skipped,
            ["ease.magnifier.shape", "ease.magnifier.turns-light-to-dark"]
        );
    }
}
