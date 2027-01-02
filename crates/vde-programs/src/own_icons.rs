use vde_core::{Picture, Rgb};

use crate::fitted::{ACCENT, FITTED, drawing};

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
    fitted: [&'static str; FITTED.len()],
}

macro_rules! own {
    ($name:expr, $file:literal) => {
        OwnIcon {
            name: $name,
            fitted: [
                include_str!(concat!("../assets/own/", $file, "-16.svg")),
                include_str!(concat!("../assets/own/", $file, "-20.svg")),
                include_str!(concat!("../assets/own/", $file, "-24.svg")),
                include_str!(concat!("../assets/own/", $file, "-32.svg")),
                include_str!(concat!("../assets/own/", $file, ".svg")),
            ],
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

pub fn is_own(name: &str) -> bool {
    ALL.iter().any(|icon| icon.name == name)
}

pub fn drawn(name: &str, size: u32, accent: Option<Rgb>) -> Option<Picture> {
    let icon = ALL.iter().find(|icon| icon.name == name)?;

    drawing(
        size,
        icon.fitted.map(|drawing| match accent {
            Some(accent) => drawing.replace(ACCENT, &accent.to_string()),
            None => drawing.to_owned(),
        }),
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
}
