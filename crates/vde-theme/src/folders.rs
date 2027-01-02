use vde_core::Rgb;

use crate::oklch::Oklch;

pub const FOLDERS: [(&str, Rgb); 16] = [
    ("Violet", Rgb::new(0x7e, 0x57, 0xc2)),
    ("Indigo", Rgb::new(0x5c, 0x6b, 0xc0)),
    ("Blue", Rgb::new(0x52, 0x94, 0xe2)),
    ("Cyan", Rgb::new(0x00, 0xbc, 0xd4)),
    ("Teal", Rgb::new(0x16, 0xa0, 0x85)),
    ("Green", Rgb::new(0x87, 0xb1, 0x58)),
    ("Yellow", Rgb::new(0xf9, 0xbd, 0x30)),
    ("Orange", Rgb::new(0xee, 0x92, 0x3a)),
    ("Deeporange", Rgb::new(0xeb, 0x66, 0x37)),
    ("Red", Rgb::new(0xe2, 0x52, 0x52)),
    ("Pink", Rgb::new(0xf0, 0x62, 0x92)),
    ("Magenta", Rgb::new(0xca, 0x71, 0xdf)),
    ("Brown", Rgb::new(0xae, 0x8e, 0x6c)),
    ("Grey", Rgb::new(0x8e, 0x8e, 0x8e)),
    ("Bluegrey", Rgb::new(0x60, 0x7d, 0x8b)),
    ("Black", Rgb::new(0x4f, 0x4f, 0x4f)),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FolderShades {
    pub front: [Rgb; 2],
    pub back: [Rgb; 2],
}

pub fn shades_of_folders(colour: Rgb) -> FolderShades {
    const MOST_COLOUR: f32 = 0.11;
    const YELLOW: f32 = 95.0;
    const NEAR_YELLOW: f32 = 55.0;
    const YELLOW_IS_LIGHTER_BY: f32 = 0.12;

    let Oklch { chroma, hue, .. } = Oklch::from(colour);

    let chroma = chroma.min(MOST_COLOUR);
    let yellow = if chroma < Oklch::GREY {
        0.0
    } else {
        (1.0 - Oklch::from(colour).away_from(YELLOW) / NEAR_YELLOW).max(0.0)
    };

    let shade = |light: f32, share: f32| {
        Rgb::from(Oklch {
            light: light + yellow * YELLOW_IS_LIGHTER_BY,
            chroma: chroma * share,
            hue,
        })
    };

    FolderShades {
        front: [shade(0.68, 1.25), shade(0.55, 1.4)],
        back: [shade(0.5, 1.3), shade(0.4, 1.2)],
    }
}

pub fn folders_like(colour: Rgb) -> &'static str {
    const PALE: f32 = 0.075;
    const NO_COLOUR: &str = "Grey";

    let colour = Oklch::from(colour);

    if colour.is_grey() {
        return NO_COLOUR;
    }

    FOLDERS
        .iter()
        .map(|(name, folder)| (*name, Oklch::from(*folder)))
        .filter(|(_, folder)| folder.chroma > PALE)
        .min_by(|(_, one), (_, other)| {
            colour
                .away_from(one.hue)
                .total_cmp(&colour.away_from(other.hue))
        })
        .map_or(NO_COLOUR, |(name, _)| name)
}

#[cfg(test)]
mod tests {
    use super::{FOLDERS, folders_like, shades_of_folders};
    use crate::{Accent, Appearance, luminance};

    #[test]
    fn the_front_of_a_folder_is_lighter_than_its_back_in_every_colour() {
        for (name, colour) in FOLDERS {
            let shades = shades_of_folders(colour);
            let lights = [
                shades.front[0],
                shades.front[1],
                shades.back[0],
                shades.back[1],
            ]
            .map(luminance);

            assert!(lights.is_sorted_by(|one, other| one > other), "{name}");
        }
    }

    #[test]
    fn folders_have_the_colour_that_comes_closest_to_the_accent() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            for (accent, folders) in [
                (Accent::Purple, "Violet"),
                (Accent::Blue, "Blue"),
                (Accent::Teal, "Teal"),
                (Accent::Green, "Green"),
                (Accent::Yellow, "Yellow"),
                (Accent::Red, "Red"),
                (Accent::Grey, "Grey"),
            ] {
                let colour = accent.seen_in(appearance, None);

                assert_eq!(folders_like(colour), folders, "{accent} {appearance:?}");
            }
        }
    }
}
