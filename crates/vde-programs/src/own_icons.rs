use vde_core::{Drawing, Picture, Pixels, Rgb};
use vde_picture::decoded;

pub const ARCHIVE: &str = "vde-archive";
pub const CALCULATOR: &str = "vde-calculator";
pub const CAMERA: &str = "vde-camera";
pub const DISKS: &str = "vde-disks";
pub const EDITOR: &str = "vde-editor";
pub const FETCH: &str = "vde-fetch";
pub const FILES: &str = "vde-files";
pub const FONTS: &str = "vde-fonts";
pub const KEYRING: &str = "vde-keyring";
pub const PDF: &str = "vde-pdf";
pub const SETTINGS: &str = "vde-settings";
pub const SHOT: &str = "vde-shot";
pub const SPACE: &str = "vde-space";
pub const TASKS: &str = "vde-tasks";
pub const TERMINAL: &str = "vde-terminal";
pub const VIEW: &str = "vde-view";
pub const WEATHER: &str = "vde-weather";

struct OwnIcon {
    name: &'static str,
    fitted: [(u32, &'static str); 4],
    whole: &'static str,
}

macro_rules! own {
    ($name:expr, $file:literal) => {
        OwnIcon {
            name: $name,
            fitted: [
                (
                    16,
                    include_str!(concat!("../assets/own/", $file, "-16.svg")),
                ),
                (
                    20,
                    include_str!(concat!("../assets/own/", $file, "-20.svg")),
                ),
                (
                    24,
                    include_str!(concat!("../assets/own/", $file, "-24.svg")),
                ),
                (
                    32,
                    include_str!(concat!("../assets/own/", $file, "-32.svg")),
                ),
            ],
            whole: include_str!(concat!("../assets/own/", $file, ".svg")),
        }
    };
}

static ALL: [OwnIcon; 17] = [
    own!(ARCHIVE, "vde-archive"),
    own!(CALCULATOR, "vde-calculator"),
    own!(CAMERA, "vde-camera"),
    own!(DISKS, "vde-disks"),
    own!(EDITOR, "vde-editor"),
    own!(FETCH, "vde-fetch"),
    own!(FILES, "vde-files"),
    own!(FONTS, "vde-fonts"),
    own!(KEYRING, "vde-keyring"),
    own!(PDF, "vde-pdf"),
    own!(SETTINGS, "vde-settings"),
    own!(SHOT, "vde-shot"),
    own!(SPACE, "vde-space"),
    own!(TASKS, "vde-tasks"),
    own!(TERMINAL, "vde-terminal"),
    own!(VIEW, "vde-view"),
    own!(WEATHER, "vde-weather"),
];

impl OwnIcon {
    fn drawing_for(&self, size: u32) -> &'static str {
        const WHOLE_FROM: u32 = 44;

        if size >= WHOLE_FROM {
            return self.whole;
        }

        self.fitted
            .iter()
            .rfind(|(side, _)| *side <= size)
            .map_or(self.fitted[0].1, |(_, drawing)| *drawing)
    }

    fn pixels(&self, size: u32, accent: Option<Rgb>) -> Option<Pixels> {
        const ACCENT: &str = "#c4a7e7";

        let drawing = self.drawing_for(size);

        let coloured = match accent {
            Some(accent) => drawing.replace(ACCENT, &accent.to_string()),
            None => drawing.to_owned(),
        };

        decoded(coloured.as_bytes(), size).ok()
    }
}

pub fn is_own(name: &str) -> bool {
    ALL.iter().any(|icon| icon.name == name)
}

pub fn drawn(name: &str, size: u32, accent: Option<Rgb>) -> Option<Picture> {
    let icon = ALL.iter().find(|icon| icon.name == name)?;

    Picture::of_a_drawing(
        size as i32,
        Drawing {
            fitted: &[16, 20, 24, 32, 64],
            draw: Box::new(move |side| icon.pixels(side.unsigned_abs(), accent)),
        },
    )
}

#[cfg(test)]
mod tests {
    use vde_core::Rgb;

    use super::{ALL, drawn};

    #[test]
    fn every_icon_is_drawn_in_every_size_and_wears_the_accent() {
        let green = Rgb::new(0x20, 0xd0, 0x40);

        for icon in &ALL {
            for size in [16, 18, 20, 24, 32, 40, 48, 64, 96, 256] {
                let usual = drawn(icon.name, size, None).unwrap();
                let worn = drawn(icon.name, size, Some(green)).unwrap();

                assert_eq!(usual.size.width, size as i32, "{}", icon.name);
                assert_ne!(usual.bytes, worn.bytes, "{}", icon.name);
            }
        }

        assert!(drawn("firefox", 32, None).is_none());
    }

    #[test]
    fn small_ones_are_drawn_from_what_was_fitted_to_their_size() {
        let icon = &ALL[0];

        assert_eq!(icon.drawing_for(12), icon.fitted[0].1);
        assert_eq!(icon.drawing_for(18), icon.fitted[0].1);
        assert_eq!(icon.drawing_for(24), icon.fitted[2].1);
        assert_eq!(icon.drawing_for(40), icon.fitted[3].1);
        assert_eq!(icon.drawing_for(48), icon.whole);
    }
}
