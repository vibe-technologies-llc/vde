use std::{fs, path::Path};

use vde_config::Icons;
use vde_core::{Picture, Rgb};
use vde_theme::{FOLDERS, folders_like, shades_of_folders};

use crate::fitted::{ACCENT, drawing};

const FOLDERS_OF_SIZES: [&str; 5] = ["16", "20", "24", "32", "scalable"];
const FRONT: [&str; 2] = ["#a485da", "#7f5bb6"];
const BACK: [&str; 2] = ["#6f4fa1", "#53347e"];

pub fn has(icon: &Path) -> bool {
    icon.iter()
        .any(|part| part == Icons::OWN || part == Icons::OWN_ON_LIGHT)
}

pub fn drawn(
    icon: &Path,
    size: u32,
    folders: Option<&str>,
    accent: Option<Rgb>,
) -> Option<Picture> {
    let name = icon.file_name()?;
    let sizes = icon.parent()?.parent()?;

    let replaced: Vec<(&str, Rgb)> = accent
        .map(|accent| (ACCENT, accent))
        .into_iter()
        .chain(
            colour_of_the_folders(folders, accent)
                .map(shades_of_folders)
                .into_iter()
                .flat_map(|shades| {
                    FRONT
                        .into_iter()
                        .chain(BACK)
                        .zip(shades.front.into_iter().chain(shades.back))
                }),
        )
        .collect();
    let fitted = FOLDERS_OF_SIZES.map(|size| {
        let drawing = fs::read_to_string(sizes.join(size).join(name)).ok()?;

        Some(replaced.iter().fold(drawing, |drawing, (usual, colour)| {
            drawing.replace(usual, &colour.to_string())
        }))
    });
    let [
        Some(tiny),
        Some(small),
        Some(middle),
        Some(large),
        Some(whole),
    ] = fitted
    else {
        return None;
    };

    drawing(size, [tiny, small, middle, large, whole])
}

fn colour_of_the_folders(named: Option<&str>, accent: Option<Rgb>) -> Option<Rgb> {
    let named = named?;

    accent
        .filter(|accent| folders_like(*accent).eq_ignore_ascii_case(named))
        .or_else(|| {
            FOLDERS
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(named))
                .map(|(_, colour)| *colour)
        })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use vde_core::Rgb;

    use super::{ACCENT, BACK, FRONT, colour_of_the_folders, has};

    #[test]
    fn folders_wear_the_accent_itself_where_they_follow_it_and_else_the_colour_that_was_chosen() {
        let accent = Rgb::new(0xc4, 0xa7, 0xe7);

        assert_eq!(
            colour_of_the_folders(Some("violet"), Some(accent)),
            Some(accent)
        );
        assert_ne!(
            colour_of_the_folders(Some("green"), Some(accent)),
            Some(accent)
        );
        assert_eq!(colour_of_the_folders(None, Some(accent)), None);
    }

    #[test]
    fn the_colours_that_are_replaced_stand_in_the_drawings() {
        let drawings = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/theme");
        let text = |name: &str| std::fs::read_to_string(drawings.join(name)).unwrap();

        for folder in ["folder.svg", "folder-16.svg", "folder-music-24.svg"] {
            let drawing = text(folder);

            assert!(
                FRONT
                    .iter()
                    .chain(&BACK)
                    .all(|colour| drawing.contains(colour)),
                "{folder}"
            );
        }

        assert!(text("device-usb.svg").contains(ACCENT));
    }

    #[test]
    fn only_icons_of_the_own_theme_are_drawn_in_its_colours() {
        assert!(has(Path::new("/usr/share/icons/VDE/places/16/folder.svg")));
        assert!(has(Path::new(
            "/usr/share/icons/VDE-Light/mimetypes/16/unknown.svg"
        )));
        assert!(!has(Path::new("/usr/share/icons/Papirus/16x16/folder.svg")));
    }
}
