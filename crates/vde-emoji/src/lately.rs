use std::{
    collections::BTreeMap,
    fmt::Write as _,
    fs, io,
    path::{Path, PathBuf},
};

use crate::{
    error::{Error, Result},
    tones::{Tone, Tones},
};

pub const KEPT: usize = 32;

const FIRST_LINE: &str = "vde-emoji\t1";
const COUNTED_NO_FURTHER: u32 = 100;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lately {
    latest_first: Vec<String>,
    most_used_first: Vec<(String, u32)>,
    on_every: Option<Tones>,
    on_each: BTreeMap<String, Option<Tones>>,
}

impl Lately {
    pub fn load() -> Result<Self> {
        Self::load_from(&place()?)
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        let damaged = |line| Error::Damaged {
            path: path.to_path_buf(),
            line,
        };
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) if error.kind() == io::ErrorKind::InvalidData => return Err(damaged(1)),

            Err(source) => {
                return Err(Error::Unread {
                    path: path.to_path_buf(),
                    source,
                });
            }
        };

        Self::read(&text).map_err(damaged)
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&place()?)
    }

    pub fn save_to(&self, path: &Path) -> Result<()> {
        vde_config::replaced(path, &self.written()).map_err(|source| Error::NotKept {
            path: path.to_path_buf(),
            source,
        })
    }

    pub fn add(&mut self, text: &str) {
        if !can_be_written(text) {
            return;
        }

        self.latest_first.retain(|used| used != text);
        self.latest_first.insert(0, text.to_owned());
        self.latest_first.truncate(KEPT);
        self.count(text);
    }

    pub fn latest(&self) -> impl Iterator<Item = &str> {
        self.latest_first.iter().map(String::as_str)
    }

    pub fn often_then_latest(&self, places: usize) -> Vec<&str> {
        const LEFT_FOR_THE_LATEST: usize = 2;
        const IS_OFTEN: u32 = 2;

        let often: Vec<&str> = self
            .most_used_first
            .iter()
            .take_while(|(_, times)| *times >= IS_OFTEN)
            .take(places.saturating_sub(LEFT_FOR_THE_LATEST))
            .map(|(used, _)| used.as_str())
            .collect();
        let others = self.latest().filter(|used| !often.contains(used));

        often.iter().copied().chain(others).take(places).collect()
    }

    pub fn tones_of(&self, text: &str) -> Option<Tones> {
        self.on_each.get(text).copied().unwrap_or(self.on_every)
    }

    pub const fn tones_on_every(&self) -> Option<Tones> {
        self.on_every
    }

    pub fn wear(&mut self, text: &str, tones: Option<Tones>) {
        if can_be_written(text) {
            self.on_each.insert(text.to_owned(), tones);
        }
    }

    pub fn wear_on_every(&mut self, tones: Option<Tones>) {
        self.on_every = tones;
        self.on_each.clear();
    }

    fn count(&mut self, text: &str) {
        let latest = &self.latest_first;

        self.most_used_first
            .retain(|(used, _)| latest.contains(used));

        let mut place = self
            .most_used_first
            .iter()
            .position(|(used, _)| used == text)
            .unwrap_or_else(|| {
                self.most_used_first.push((text.to_owned(), 0));
                self.most_used_first.len() - 1
            });

        self.most_used_first[place].1 += 1;

        while place > 0 && self.most_used_first[place - 1].1 < self.most_used_first[place].1 {
            self.most_used_first.swap(place - 1, place);
            place -= 1;
        }

        if self.most_used_first[place].1 >= COUNTED_NO_FURTHER {
            for (_, times) in &mut self.most_used_first {
                *times = times.div_ceil(2);
            }
        }
    }

    fn read(text: &str) -> std::result::Result<Self, usize> {
        let mut lines = text.split_inclusive('\n').zip(1..);
        let mut lately = Self::default();

        if lines.next().map(|(line, _)| line.strip_suffix('\n')) != Some(Some(FIRST_LINE)) {
            return Err(1);
        }

        for (line, number) in lines {
            let parts: Vec<&str> = line.strip_suffix('\n').ok_or(number)?.split('\t').collect();

            match parts[..] {
                ["every", tones] => lately.on_every = tones_read(tones).ok_or(number)?,

                ["used", used] if !used.is_empty() => {
                    lately.latest_first.push(used.to_owned());
                }

                ["times", used, times] if !used.is_empty() => {
                    let times = times.parse().map_err(|_| number)?;

                    lately.most_used_first.push((used.to_owned(), times));
                }

                ["each", used, tones] if !used.is_empty() => {
                    lately
                        .on_each
                        .insert(used.to_owned(), tones_read(tones).ok_or(number)?);
                }

                _ => return Err(number),
            }
        }

        lately.latest_first.truncate(KEPT);
        Ok(lately)
    }

    fn written(&self) -> String {
        let mut written = format!("{FIRST_LINE}\nevery\t{}\n", tones_written(self.on_every));

        for used in &self.latest_first {
            let _ = writeln!(written, "used\t{used}");
        }

        for (used, times) in &self.most_used_first {
            let _ = writeln!(written, "times\t{used}\t{times}");
        }

        for (used, tones) in &self.on_each {
            let _ = writeln!(written, "each\t{used}\t{}", tones_written(*tones));
        }

        written
    }
}

fn place() -> Result<PathBuf> {
    vde_config::state_file("vde/emoji").ok_or(Error::NoStateFolder)
}

fn can_be_written(text: &str) -> bool {
    !text.is_empty() && !text.contains(['\t', '\n', '\r'])
}

fn tones_written(tones: Option<Tones>) -> String {
    let digit = |tone| {
        Tone::ALL
            .iter()
            .position(|known| *known == tone)
            .map_or(0, |place| place + 1)
    };

    match tones {
        None => "0".to_owned(),
        Some(Tones::Both(tone)) => digit(tone).to_string(),
        Some(Tones::Each(first, second)) => format!("{}{}", digit(first), digit(second)),
    }
}

fn tones_read(written: &str) -> Option<Option<Tones>> {
    let tone = |digit: u8| {
        Tone::ALL
            .get(usize::from(digit.checked_sub(b'1')?))
            .copied()
    };

    match *written.as_bytes() {
        [b'0'] => Some(None),
        [both] => Some(Some(Tones::Both(tone(both)?))),
        [first, second] => Some(Some(Tones::of(tone(first)?, tone(second)?))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::PathBuf, process};

    use super::{KEPT, Lately};
    use crate::{Error, Tone, Tones};

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            Self(env::temp_dir().join(format!("vde-emoji-{name}-{}", process::id())))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn what_was_used_last_comes_first_and_only_so_much_is_kept() {
        let mut lately = Lately::default();

        lately.add("a");
        lately.add("b");
        lately.add("a");
        lately.add("");
        lately.add("two\nlines");

        assert_eq!(lately.latest().collect::<Vec<_>>(), ["a", "b"]);

        for number in 0..KEPT {
            lately.add(&number.to_string());
        }

        assert_eq!(lately.latest().count(), KEPT);
        assert_eq!(
            lately.latest().next(),
            Some((KEPT - 1).to_string().as_str())
        );
        assert!(!lately.latest().any(|used| used == "a"));
    }

    #[test]
    fn what_is_used_often_comes_first_and_the_latest_keep_two_places() {
        let mut lately = Lately::default();

        for used in ["a", "b", "c", "d"] {
            lately.add(used);
        }

        assert_eq!(lately.often_then_latest(4), ["d", "c", "b", "a"]);

        for used in ["b", "a", "a", "c", "e", "f"] {
            lately.add(used);
        }

        assert_eq!(lately.often_then_latest(5), ["a", "b", "c", "f", "e"]);
        assert_eq!(lately.often_then_latest(4), ["a", "b", "f", "e"]);
    }

    #[test]
    fn using_one_again_does_not_move_it_past_one_used_as_often() {
        let mut lately = Lately::default();

        for used in ["a", "a", "a", "b", "b", "b"] {
            lately.add(used);
        }

        assert_eq!(lately.often_then_latest(4)[..2], ["a", "b"]);

        lately.add("b");

        assert_eq!(lately.often_then_latest(4)[..2], ["b", "a"]);

        lately.add("a");

        assert_eq!(lately.often_then_latest(4)[..2], ["b", "a"]);
    }

    #[test]
    fn counts_are_halved_before_they_grow_without_end() {
        let mut lately = Lately::default();

        for _ in 0..3 * super::COUNTED_NO_FURTHER {
            lately.add("a");
        }

        assert!(lately.most_used_first[0].1 < super::COUNTED_NO_FURTHER);
    }

    #[test]
    fn what_is_no_longer_kept_is_counted_no_more() {
        let mut lately = Lately::default();

        lately.add("a");
        lately.add("a");

        for number in 0..KEPT {
            lately.add(&number.to_string());
        }

        assert_eq!(lately.most_used_first.len(), KEPT);
        assert!(!lately.often_then_latest(8).contains(&"a"));
    }

    #[test]
    fn a_tone_is_remembered_for_one_or_for_all() {
        let mut lately = Lately::default();
        let dark = Some(Tones::Both(Tone::Dark));
        let light = Some(Tones::Both(Tone::Light));

        lately.wear("👋", dark);

        assert_eq!(lately.tones_of("👋"), dark);
        assert_eq!(lately.tones_of("👍"), None);

        lately.wear_on_every(light);

        assert_eq!(lately.tones_of("👋"), light);
        assert_eq!(lately.tones_of("👍"), light);

        lately.wear("👋", None);

        assert_eq!(lately.tones_of("👋"), None);
        assert_eq!(lately.tones_of("👍"), light);
        assert_eq!(lately.tones_on_every(), light);
    }

    #[test]
    fn what_is_saved_is_there_again() {
        let folder = Folder::new("saved");
        let path = folder.0.join("vde/emoji");

        assert_eq!(Lately::load_from(&path).unwrap(), Lately::default());

        let mut lately = Lately::default();

        lately.add("→");
        lately.add("👋");
        lately.wear("👋", None);
        lately.wear("🤝", Some(Tones::Each(Tone::Light, Tone::MediumDark)));
        lately.save_to(&path).unwrap();

        assert_eq!(Lately::load_from(&path).unwrap(), lately);
        assert_eq!(fs::read_dir(folder.0.join("vde")).unwrap().count(), 1);
    }

    #[test]
    fn a_damaged_file_is_told_and_begun_anew() {
        let folder = Folder::new("damaged");
        let path = folder.0.join("emoji");
        let mut lately = Lately::default();

        fs::create_dir_all(&folder.0).unwrap();

        for (bytes, broken_at) in [
            (&b""[..], 1),
            (b"something else\n", 1),
            (b"\xff\xfe", 1),
            (b"vde-emoji\t1\nused\ta\nused\tb", 3),
            (b"vde-emoji\t1\nevery\t9\n", 2),
            (b"vde-emoji\t1\nevery\t0\neach\ta\n", 3),
            (b"vde-emoji\t1\ntimes\ta\tmany\n", 2),
        ] {
            fs::write(&path, bytes).unwrap();

            assert!(
                matches!(
                    Lately::load_from(&path),
                    Err(Error::Damaged { line, .. }) if line == broken_at
                ),
                "{bytes:?}"
            );
        }

        lately.add("a");
        lately.save_to(&path).unwrap();

        assert_eq!(Lately::load_from(&path).unwrap(), lately);
    }
}
