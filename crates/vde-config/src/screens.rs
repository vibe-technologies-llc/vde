use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fmt,
    ops::RangeInclusive,
    path::{Path, PathBuf},
    str::FromStr,
};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use vde_core::{Point, Turn};

use crate::{error, settings::place};

pub(crate) const PROFILES: &str = "profiles";

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Screen {
    #[serde(rename = "on")]
    pub is_on: bool,
    #[serde(rename = "main")]
    pub is_main: bool,
    pub mode: Option<WishedMode>,
    pub stands: Option<Stands>,
    pub repeats: Option<String>,
    #[serde(with = "turning")]
    pub turned: Turn,
    pub scale: Option<f64>,
    pub varies: Varies,
    pub tears: bool,
    #[serde(rename = "corrected")]
    pub is_corrected: bool,
    #[serde(rename = "hdr")]
    pub is_hdr: bool,
    pub white_nits: u32,
    pub range: ColourRange,
    pub profile: Option<String>,
    pub white: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ColourRange {
    #[default]
    Automatic,
    Full,
    Limited,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Varies {
    #[default]
    ForGames,
    WhenFilled,
    Always,
    Never,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WishedMode {
    pub width: u16,
    pub height: u16,
    pub hertz: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Above,
    Below,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stands {
    Beside(Side, String),
    At(Point),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("a mode is written like 2560x1440 or 2560x1440@165")]
pub struct NoMode;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("where a screen stands is written like `right-of DP-1` or `at 2560 0`")]
pub struct NoPlace;

impl Screen {
    pub const USUAL_WHITE_NITS: u32 = 203;
    pub const WHITES: RangeInclusive<u32> = 4000..=10_000;

    pub fn white_kelvin(&self) -> Option<u32> {
        self.white
            .map(|kelvin| kelvin.clamp(*Self::WHITES.start(), *Self::WHITES.end()))
    }

    pub fn may_not_be_seen_as(&self, before: &Self) -> bool {
        let shown = |screen: &Self| {
            (
                (screen.is_on, screen.is_hdr, screen.turned, screen.range),
                (screen.mode, screen.scale, screen.varies),
                screen.stands.clone(),
            )
        };

        shown(self) != shown(before)
    }
}

impl Default for Screen {
    fn default() -> Self {
        Self {
            is_on: true,
            is_main: false,
            mode: None,
            stands: None,
            repeats: None,
            turned: Turn::default(),
            scale: None,
            varies: Varies::default(),
            tears: true,
            is_corrected: true,
            is_hdr: false,
            white_nits: Self::USUAL_WHITE_NITS,
            range: ColourRange::default(),
            profile: None,
            white: None,
        }
    }
}

pub fn profiles_folder() -> error::Result<PathBuf> {
    Ok(place()?.with_file_name(PROFILES))
}

pub fn profile_in(folder: &Path, name: &str) -> Option<PathBuf> {
    let is_a_plain_name = Path::new(name).file_name() == Some(OsStr::new(name));

    is_a_plain_name.then(|| folder.join(name))
}

impl WishedMode {
    pub fn is_asked_of(&self, (width, height): (u16, u16)) -> bool {
        (self.width, self.height) == (width, height)
    }
}

impl Side {
    pub const ALL: [(Self, &str); 4] = [
        (Self::Left, "left-of"),
        (Self::Right, "right-of"),
        (Self::Above, "above"),
        (Self::Below, "below"),
    ];
}

impl fmt::Display for WishedMode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}x{}", self.width, self.height)?;

        match self.hertz {
            Some(hertz) => write!(formatter, "@{hertz}"),
            None => Ok(()),
        }
    }
}

impl FromStr for WishedMode {
    type Err = NoMode;

    fn from_str(text: &str) -> Result<Self, NoMode> {
        let (size, hertz) = match text.split_once('@') {
            Some((size, hertz)) => (size, Some(hertz.trim().parse::<f64>().map_err(|_| NoMode)?)),
            None => (text, None),
        };
        let (width, height) = size.split_once('x').ok_or(NoMode)?;
        let length = |text: &str| text.trim().parse().map_err(|_| NoMode);

        if hertz.is_some_and(|hertz| !hertz.is_finite() || hertz <= 0.0) {
            return Err(NoMode);
        }

        Ok(Self {
            width: length(width)?,
            height: length(height)?,
            hertz,
        })
    }
}

impl fmt::Display for Stands {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::At(Point { x, y }) => write!(formatter, "at {x} {y}"),

            Self::Beside(side, screen) => {
                let word = Side::ALL
                    .iter()
                    .find(|(known, _)| known == side)
                    .map_or("", |(_, word)| *word);

                write!(formatter, "{word} {screen}")
            }
        }
    }
}

impl FromStr for Stands {
    type Err = NoPlace;

    fn from_str(text: &str) -> Result<Self, NoPlace> {
        let (word, rest) = text.trim().split_once(' ').ok_or(NoPlace)?;
        let rest = rest.trim();

        if word == "at" {
            let (x, y) = rest.split_once(' ').ok_or(NoPlace)?;
            let length = |text: &str| text.trim().parse().map_err(|_| NoPlace);

            return Ok(Self::At(Point {
                x: length(x)?,
                y: length(y)?,
            }));
        }

        let (side, _) = Side::ALL
            .into_iter()
            .find(|(_, known)| *known == word)
            .ok_or(NoPlace)?;

        Ok(Self::Beside(side, rest.to_owned()))
    }
}

pub fn repeated_by<'a>(
    screens: &'a BTreeMap<String, Screen>,
    name: &str,
    is_here: impl Fn(&str) -> bool,
) -> Option<&'a str> {
    let repeats = |name: &str| {
        screens
            .get(name)
            .and_then(|screen| screen.repeats.as_deref())
            .filter(|of| is_here(of))
    };

    let mut last = repeats(name)?;

    for _ in 0..screens.len() {
        match repeats(last) {
            Some(next) => last = next,
            None => return (last != name).then_some(last),
        }
    }

    None
}

macro_rules! written_as_text {
    ($($kind:ty),*) => {
        $(
            impl Serialize for $kind {
                fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                    serializer.collect_str(self)
                }
            }

            impl<'de> Deserialize<'de> for $kind {
                fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                    String::deserialize(deserializer)?
                        .parse()
                        .map_err(de::Error::custom)
                }
            }
        )*
    };
}

written_as_text!(WishedMode, Stands);

pub mod turning {
    use serde::{Deserialize, Deserializer, de};
    use vde_core::Turn;

    pub const NAMES: [(Turn, &str); 4] = [
        (Turn::Upright, "upright"),
        (Turn::ThreeQuarters, "left"),
        (Turn::Quarter, "right"),
        (Turn::Half, "over"),
    ];

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Turn, D::Error> {
        let text = String::deserialize(deserializer)?;

        NAMES
            .iter()
            .find(|(_, name)| *name == text)
            .map(|(turn, _)| *turn)
            .ok_or_else(|| de::Error::unknown_variant(&text, &["upright", "left", "right", "over"]))
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, path::Path};

    use vde_core::Point;

    use super::{
        ColourRange, NoMode, NoPlace, Screen, Side, Stands, WishedMode, profile_in,
        profiles_folder, repeated_by,
    };

    #[test]
    fn a_profile_is_named_by_a_plain_file_name_and_lies_in_the_folder_of_profiles() {
        let folder = Path::new("/home/x/.config/vde/profiles");

        for name in ["panel.icc", "My screen (D65).icm", "..hidden", "a..b"] {
            assert_eq!(profile_in(folder, name), Some(folder.join(name)), "{name}");
        }

        for name in [
            "",
            ".",
            "..",
            "/",
            "/etc/passwd",
            "../panel.icc",
            "a/panel.icc",
            "panel.icc/",
            "panel.icc/.",
            "./panel.icc",
        ] {
            assert_eq!(profile_in(folder, name), None, "{name}");
        }
    }

    #[test]
    fn the_folder_of_profiles_is_beside_the_settings_file() {
        let folder = profiles_folder().unwrap();

        assert!(folder.ends_with("vde/profiles"), "{}", folder.display());
    }

    #[test]
    fn a_white_outside_the_daylight_that_can_be_chosen_is_taken_to_its_nearest() {
        let white = |white| {
            Screen {
                white,
                ..Screen::default()
            }
            .white_kelvin()
        };

        assert_eq!(white(None), None);
        assert_eq!(white(Some(5000)), Some(5000));
        assert_eq!(white(Some(1000)), Some(4000));
        assert_eq!(white(Some(u32::MAX)), Some(10_000));
    }

    #[test]
    fn changing_the_colour_range_may_leave_nothing_to_see() {
        let before = Screen::default();
        let after = Screen {
            range: ColourRange::Full,
            ..Screen::default()
        };

        assert!(after.may_not_be_seen_as(&before));
        assert!(!before.may_not_be_seen_as(&before));
    }

    #[test]
    fn a_screen_that_stands_elsewhere_is_asked_about() {
        let before = Screen::default();
        let after = Screen {
            stands: Some(Stands::At(Point { x: 2560, y: 0 })),
            ..Screen::default()
        };

        assert!(after.may_not_be_seen_as(&before));
    }

    #[test]
    fn a_screen_repeats_the_last_of_a_row_that_is_here_and_never_itself() {
        let wished = |pairs: &[(&str, &str)]| -> BTreeMap<String, Screen> {
            pairs
                .iter()
                .map(|(name, of)| {
                    let screen = Screen {
                        repeats: Some((*of).to_owned()),
                        ..Screen::default()
                    };

                    ((*name).to_owned(), screen)
                })
                .collect()
        };
        let row = wished(&[("A", "B"), ("B", "C")]);
        let circle = wished(&[("A", "B"), ("B", "A"), ("C", "A"), ("D", "D")]);

        assert_eq!(repeated_by(&row, "A", |_| true), Some("C"));
        assert_eq!(repeated_by(&row, "A", |name| name != "C"), Some("B"));
        assert_eq!(repeated_by(&row, "A", |name| name != "B"), None);
        assert_eq!(repeated_by(&row, "C", |_| true), None);

        for name in ["A", "B", "C", "D"] {
            assert_eq!(repeated_by(&circle, name, |_| true), None, "{name}");
        }
    }

    #[test]
    fn a_mode_is_read_as_it_is_written() {
        for text in ["2560x1440@164.9", "3840x2160", "1920x1080@60"] {
            assert_eq!(text.parse::<WishedMode>().unwrap().to_string(), text);
        }

        for text in [
            "",
            "2560",
            "2560x",
            "x1440",
            "2560x1440@",
            "1x1@-3",
            "1x1@inf",
        ] {
            assert_eq!(text.parse::<WishedMode>(), Err(NoMode), "{text}");
        }
    }

    #[test]
    fn where_a_screen_stands_is_read_as_it_is_written() {
        let places = [
            (
                "right-of DP-1",
                Stands::Beside(Side::Right, "DP-1".to_owned()),
            ),
            (
                "above HDMI-A-1",
                Stands::Beside(Side::Above, "HDMI-A-1".to_owned()),
            ),
            ("at -1920 40", Stands::At(Point { x: -1920, y: 40 })),
        ];

        for (text, place) in places {
            assert_eq!(text.parse(), Ok(place.clone()));
            assert_eq!(place.to_string(), text);
        }

        for text in ["", "right-of", "beside DP-1", "at 3", "at a b"] {
            assert_eq!(text.parse::<Stands>(), Err(NoPlace), "{text}");
        }
    }
}
