use std::{
    fmt::Write as _,
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process,
    sync::mpsc::{self, Sender},
    thread::{self, JoinHandle},
};

use vde_core::Rect;
use vde_wm::Placement;

use super::returning::{name_of_a_placement, placement_named};

const MOST_SESSIONS: usize = 256;
const MOST_WINDOWS: usize = 1024;
const MOST_WINDOWS_OF_A_SESSION: usize = 64;
const LONGEST_NAME: usize = 256;
const LONGEST_FILE: u64 = 1 << 20;
const BYTES_OF_AN_ID: usize = 16;
const HEADER: &str = "vde window sessions 1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub floating: Rect,
    pub placement: Placement,
    pub is_minimized: bool,
    pub desk: u32,
    pub above: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionId(String);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Session {
    id: SessionId,
    windows: Vec<(String, Place)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    least_used_first: Vec<Session>,
}

#[derive(Debug)]
pub struct Store {
    texts: Option<Sender<String>>,
    writer: Option<JoinHandle<()>>,
}

impl SessionId {
    pub fn drawn() -> Result<Self, getrandom::Error> {
        let mut bytes = [0; BYTES_OF_AN_ID];

        getrandom::fill(&mut bytes)?;
        Ok(Self(hex(&bytes)))
    }

    pub fn parse(text: &str) -> Option<Self> {
        let is_one = text.len() == 2 * BYTES_OF_AN_ID
            && text
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));

        is_one.then(|| Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Place {
    fn written(&self) -> String {
        let Rect { origin, size } = self.floating;

        format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            origin.x,
            origin.y,
            size.width,
            size.height,
            name_of_a_placement(self.placement),
            self.is_minimized,
            self.desk,
            self.above,
        )
    }

    fn read(parts: &[&str]) -> Option<Self> {
        const FARTHEST: i32 = 1 << 20;
        const LARGEST: i32 = 1 << 15;
        const MOST_DESKS: u32 = 64;

        let &[
            x,
            y,
            width,
            height,
            placement,
            is_minimized,
            desk,
            ref above @ ..,
        ] = parts
        else {
            return None;
        };
        let within = |text: &str, least: i32, most: i32| {
            text.parse()
                .ok()
                .filter(|number| (least..=most).contains(number))
        };

        Some(Self {
            floating: Rect::new(
                within(x, -FARTHEST, FARTHEST)?,
                within(y, -FARTHEST, FARTHEST)?,
                within(width, 1, LARGEST)?,
                within(height, 1, LARGEST)?,
            ),
            placement: placement_named(placement)?,
            is_minimized: is_minimized.parse().ok()?,
            desk: desk.parse().ok().filter(|desk| *desk < MOST_DESKS)?,
            above: match above {
                [] => 0,
                [above] => above.parse().ok()?,
                _ => return None,
            },
        })
    }
}

impl Kept {
    pub fn read(text: &str) -> Self {
        let mut lines = text.lines();
        let mut kept = Self::default();

        if lines.next() != Some(HEADER) {
            return kept;
        }

        let mut id = None;

        for line in lines {
            let parts: Vec<&str> = line.split('\t').collect();

            match parts.as_slice() {
                ["session", name] => id = SessionId::parse(name),

                ["window", name, place @ ..] => {
                    let window = unhex(name).zip(Place::read(place));

                    if let Some((id, (name, place))) = id.as_ref().zip(window) {
                        kept.keep(id, &name, place);
                    }
                }

                _ => id = None,
            }
        }

        kept
    }

    pub fn written(&self) -> String {
        let mut text = format!("{HEADER}\n");

        for session in &self.least_used_first {
            let _ = writeln!(text, "session\t{}", session.id.as_str());

            for (name, place) in &session.windows {
                let _ = writeln!(
                    text,
                    "window\t{}\t{}",
                    hex(name.as_bytes()),
                    place.written()
                );
            }
        }

        text
    }

    pub fn holds(&self, id: &SessionId) -> bool {
        self.session(id).is_some()
    }

    pub fn place_of(&self, id: &SessionId, name: &str) -> Option<Place> {
        self.session(id)?
            .windows
            .iter()
            .find(|(known, _)| known == name)
            .map(|(_, place)| *place)
    }

    pub fn keep(&mut self, id: &SessionId, name: &str, place: Place) -> bool {
        if name.len() > LONGEST_NAME || self.place_of(id, name) == Some(place) {
            return false;
        }

        let mut session = self.taken(id).unwrap_or_else(|| Session {
            id: id.clone(),
            windows: Vec::new(),
        });

        match session.windows.iter_mut().find(|(known, _)| known == name) {
            Some((_, known)) => *known = place,
            None => session.windows.push((name.to_owned(), place)),
        }

        if session.windows.len() > MOST_WINDOWS_OF_A_SESSION {
            session.windows.remove(0);
        }

        self.least_used_first.push(session);
        self.forget_the_least_used();
        true
    }

    pub fn rename(&mut self, id: &SessionId, from: &str, to: &str) -> bool {
        let Some(place) = self.place_of(id, from).filter(|_| to.len() <= LONGEST_NAME) else {
            return false;
        };

        self.forget_a_window(id, from);
        self.keep(id, to, place);
        true
    }

    pub fn forget_a_window(&mut self, id: &SessionId, name: &str) -> bool {
        let Some(at) = self.least_used_first.iter().position(|one| one.id == *id) else {
            return false;
        };
        let windows = &mut self.least_used_first[at].windows;
        let before = windows.len();

        windows.retain(|(known, _)| known != name);

        let is_less = windows.len() < before;

        if windows.is_empty() {
            self.least_used_first.remove(at);
        }

        is_less
    }

    pub fn forget(&mut self, id: &SessionId) -> bool {
        self.taken(id).is_some()
    }

    pub fn used(&mut self, id: &SessionId) -> bool {
        let is_the_last = self
            .least_used_first
            .last()
            .is_some_and(|last| last.id == *id);

        if is_the_last {
            return false;
        }

        match self.taken(id) {
            Some(session) => {
                self.least_used_first.push(session);
                true
            }

            None => false,
        }
    }

    fn session(&self, id: &SessionId) -> Option<&Session> {
        self.least_used_first.iter().find(|one| one.id == *id)
    }

    fn taken(&mut self, id: &SessionId) -> Option<Session> {
        let at = self.least_used_first.iter().position(|one| one.id == *id)?;

        Some(self.least_used_first.remove(at))
    }

    fn forget_the_least_used(&mut self) {
        let mut windows: usize = self
            .least_used_first
            .iter()
            .map(|one| one.windows.len())
            .sum();

        while self.least_used_first.len() > MOST_SESSIONS || windows > MOST_WINDOWS {
            windows -= self.least_used_first.remove(0).windows.len();
        }
    }
}

impl Store {
    pub fn at(path: PathBuf) -> io::Result<Self> {
        let (texts, heard) = mpsc::channel::<String>();

        let writer = thread::Builder::new()
            .name("window sessions".to_owned())
            .spawn(move || {
                while let Ok(mut text) = heard.recv() {
                    while let Ok(newer) = heard.try_recv() {
                        text = newer;
                    }

                    if let Err(error) = write(&path, &text) {
                        tracing::warn!(
                            path = %path.display(),
                            error = &error as &dyn std::error::Error,
                            "programs will not find their windows where they were"
                        );
                    }
                }
            })?;

        Ok(Self {
            texts: Some(texts),
            writer: Some(writer),
        })
    }

    pub fn write(&self, text: String) {
        if let Some(texts) = &self.texts
            && texts.send(text).is_err()
        {
            tracing::warn!("nothing writes down where the windows of programs were any more");
        }
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        self.texts = None;

        if let Some(writer) = self.writer.take()
            && writer.join().is_err()
        {
            tracing::warn!("where the windows of programs were was not written to the end");
        }
    }
}

pub fn load(path: &Path) -> Kept {
    let read = || -> io::Result<Option<String>> {
        if !fs::symlink_metadata(path)?.is_file() {
            return Ok(None);
        }

        let mut text = String::new();

        File::open(path)?
            .take(LONGEST_FILE + 1)
            .read_to_string(&mut text)?;
        Ok((text.len() as u64 <= LONGEST_FILE).then_some(text))
    };

    match read() {
        Ok(Some(text)) => Kept::read(&text),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Kept::default(),

        Ok(None) => {
            tracing::warn!(path = %path.display(), "this is no file of window sessions");
            Kept::default()
        }

        Err(error) => {
            tracing::warn!(
                path = %path.display(),
                error = &error as &dyn std::error::Error,
                "where the windows of programs were is not known"
            );
            Kept::default()
        }
    }
}

fn write(path: &Path, text: &str) -> io::Result<()> {
    const ONLY_THE_OWNER: u32 = 0o600;
    const ONLY_THEIR_FOLDER: u32 = 0o700;

    let beside = path.with_added_extension(format!("{}.new", process::id()));

    if let Some(folder) = path.parent() {
        DirBuilder::new()
            .recursive(true)
            .mode(ONLY_THEIR_FOLDER)
            .create(folder)?;
    }

    match fs::remove_file(&beside) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }

    let done = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(ONLY_THE_OWNER)
        .open(&beside)
        .and_then(|mut file| {
            file.write_all(text.as_bytes())?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&beside, path));

    if done.is_err() {
        let _ = fs::remove_file(&beside);
    }

    done
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex(text: &str) -> Option<String> {
    if !text.len().is_multiple_of(2) || text.len() > 2 * LONGEST_NAME || !text.is_ascii() {
        return None;
    }

    let bytes: Option<Vec<u8>> = (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok())
        .collect();

    String::from_utf8(bytes?).ok()
}

#[cfg(test)]
mod tests {
    use std::{env, fs, os::unix::fs::PermissionsExt, process};

    use vde_core::Rect;
    use vde_wm::Placement;

    use super::{
        HEADER, Kept, MOST_SESSIONS, MOST_WINDOWS_OF_A_SESSION, Place, SessionId, Store, load,
    };

    const PLACE: Place = Place {
        floating: Rect::new(-3, 4, 500, 600),
        placement: Placement::Maximized,
        is_minimized: true,
        desk: 2,
        above: 3,
    };

    fn id(number: usize) -> SessionId {
        SessionId::parse(&format!("{number:032x}")).unwrap()
    }

    #[test]
    fn a_name_that_is_drawn_is_one_that_is_understood_and_never_the_same_twice() {
        let (one, other) = (SessionId::drawn().unwrap(), SessionId::drawn().unwrap());

        assert_eq!(SessionId::parse(one.as_str()), Some(one.clone()));
        assert_ne!(one, other);
        assert_eq!(SessionId::parse("../../etc/passwd"), None);
        assert_eq!(SessionId::parse(&"F".repeat(32)), None);
    }

    #[test]
    fn where_windows_were_is_read_as_it_was_written() {
        let mut kept = Kept::default();

        kept.keep(&id(1), "a name\twith a gap\nand a line", PLACE);
        kept.keep(&id(2), "", PLACE);

        assert_eq!(Kept::read(&kept.written()), kept);
    }

    #[test]
    fn what_is_broken_is_never_read() {
        let good = format!(
            "session\t{:032x}\nwindow\t61\t1\t2\t3\t4\tfloating\tfalse\t0\n",
            1
        );

        assert_eq!(Kept::read(&good), Kept::default());
        assert!(Kept::read(&format!("{HEADER}\n{good}")).holds(&id(1)));

        for broken in [
            "window\t61\t1\t2\t0\t4\tfloating\tfalse\t0",
            "window\t61\t1\t2\t3\t4\tsideways\tfalse\t0",
            "window\tzz\t1\t2\t3\t4\tfloating\tfalse\t0",
            "window\t6\t1\t2\t3\t4\tfloating\tfalse\t0",
            "window\t61\t1\t2\t3\t4\tfloating\tfalse\t999",
            "window\t61\t1\t2\t3\t4",
            "window\t61\t1\t2\t3\t4\tfloating\tfalse\t0\thigh",
            "window\t61\t1\t2\t3\t4\tfloating\tfalse\t0\t1\t2",
        ] {
            let text = format!("{HEADER}\nsession\t{:032x}\n{broken}\n", 1);

            assert_eq!(Kept::read(&text), Kept::default(), "{broken}");
        }

        let after_nonsense = format!("{HEADER}\nsession\t{:032x}\nnonsense\n{}", 1, &good[41..]);

        assert_eq!(Kept::read(&after_nonsense), Kept::default());
    }

    #[test]
    fn the_least_used_are_forgotten_once_there_are_too_many() {
        let mut kept = Kept::default();

        for number in 0..MOST_SESSIONS {
            kept.keep(&id(number), "window", PLACE);
        }

        assert!(kept.used(&id(0)));

        kept.keep(&id(MOST_SESSIONS), "window", PLACE);

        assert!(kept.holds(&id(0)));
        assert!(!kept.holds(&id(1)));

        for number in 0..=MOST_WINDOWS_OF_A_SESSION {
            kept.keep(&id(0), &number.to_string(), PLACE);
        }

        assert_eq!(kept.place_of(&id(0), "window"), None);
        assert_eq!(kept.place_of(&id(0), "0"), None);
        assert_eq!(kept.place_of(&id(0), "1"), Some(PLACE));
        assert!(!kept.keep(&id(0), &"a".repeat(257), PLACE));
    }

    #[test]
    fn the_file_is_the_owners_alone_and_written_to_the_end_before_it_is_let_go() {
        let folder = env::temp_dir().join(format!("vde-kept-sessions-{}", process::id()));
        let path = folder.join("state/window-sessions");
        let mut kept = Kept::default();

        kept.keep(&id(7), "window", PLACE);

        let store = Store::at(path.clone()).unwrap();

        store.write(Kept::default().written());
        store.write(kept.written());
        drop(store);

        let mode =
            |path: &std::path::Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;

        assert_eq!(load(&path), kept);
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);

        fs::write(&path, vec![b'a'; 2 << 20]).unwrap();

        assert_eq!(load(&path), Kept::default());
        assert_eq!(load(&folder), Kept::default());

        fs::remove_dir_all(&folder).unwrap();
    }
}
