use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process,
};

use crate::colours::Colour;

pub const MOST: usize = 8;

pub fn place() -> Option<PathBuf> {
    const NAME: &str = "vde-colors";

    env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join(NAME))
}

pub fn picked(place: &Path) -> Vec<Colour> {
    fs::read_to_string(place)
        .unwrap_or_default()
        .lines()
        .filter_map(Colour::read)
        .take(MOST)
        .collect()
}

pub fn with(colour: Colour, before: &[Colour]) -> Vec<Colour> {
    let others = before.iter().copied().filter(|other| *other != colour);

    [colour].into_iter().chain(others).take(MOST).collect()
}

pub fn keep(place: &Path, picked: &[Colour]) -> io::Result<()> {
    let lines: String = picked.iter().map(|colour| colour.kept() + "\n").collect();
    let part = place.with_extension(format!("{}.part", process::id()));

    fs::write(&part, lines)?;
    fs::rename(&part, place).inspect_err(|_| drop(fs::remove_file(&part)))
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use super::{MOST, keep, picked, with};
    use crate::colours::Colour;

    #[test]
    fn the_last_few_colours_are_kept_newest_first_and_each_once() {
        let place = env::temp_dir().join(format!("vde-lately-{}", process::id()));
        let mut all = picked(&place);

        assert!(all.is_empty());

        for number in 0..12 {
            all = with(Colour::plain([number, 0, 0]), &all);
        }

        all = with(Colour::plain([7, 0, 0]), &all);
        keep(&place, &all).unwrap();

        let read = picked(&place);

        fs::remove_file(&place).unwrap();

        assert_eq!(read, all);
        assert_eq!(read.len(), MOST);
        assert_eq!(
            read[..3],
            [[7, 0, 0], [11, 0, 0], [10, 0, 0]].map(Colour::plain)
        );
        assert_eq!(read.iter().filter(|colour| colour.near[0] == 7).count(), 1);
    }

    #[test]
    fn lines_that_are_no_colour_are_passed_over() {
        let place = env::temp_dir().join(format!("vde-lately-spoilt-{}", process::id()));

        fs::write(&place, "#010203\nnothing\n\n#0a0b0c\n").unwrap();

        let read = picked(&place);

        fs::remove_file(&place).unwrap();

        assert_eq!(read, [[1, 2, 3], [10, 11, 12]].map(Colour::plain));
    }
}
