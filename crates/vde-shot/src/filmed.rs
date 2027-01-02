use std::{
    env,
    ffi::OsString,
    fs::{self, OpenOptions},
    io::{ErrorKind, Read},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::{self, Command, Stdio},
};

use vde_core::{Rect, Size, address_of, door_of_the_film};
use vde_toolkit::{
    config::Films,
    wayland::{Pass, ToCast},
};
use vde_words::common;
use zbus::block_on;

use crate::{
    error::{Error, Result},
    kept::{self, Note, OPENS, SHOWS},
    screens::{Piece, Screens},
    words,
};

const SEEN: &str = "--seen";
const FALLBACK: &str = "--fallback";

#[derive(Debug)]
pub enum Filmed {
    Part(String, Rect),
    Across(Size, Vec<(String, Piece)>),
    Window(String),
}

impl Filmed {
    pub fn part_of(screens: &Screens, area: Rect) -> Result<Self> {
        let size = screens.size_of(area);
        let mut pieces: Vec<_> = screens
            .pieces(area)
            .into_iter()
            .map(|piece| (screens.get(piece.screen).name.clone(), piece))
            .collect();

        let is_of_one_screen = matches!(
            &pieces[..],
            [(_, piece)] if piece.to == Rect::new(0, 0, size.width, size.height)
        );

        match pieces.pop() {
            Some((name, piece)) if is_of_one_screen => Ok(Self::Part(name, piece.from)),

            Some(last) => {
                pieces.push(last);
                Ok(Self::Across(size, pieces))
            }

            None => Err(Error::NothingChosen),
        }
    }

    fn seen(&self) -> Vec<ToCast> {
        match self {
            Self::Part(screen, _) => vec![ToCast::Screen(screen.clone())],
            Self::Window(window) => vec![ToCast::Window(window.clone())],

            Self::Across(_, pieces) => pieces
                .iter()
                .map(|(screen, _)| ToCast::Screen(screen.clone()))
                .collect(),
        }
    }

    fn arguments(&self, path: &Path) -> Vec<OsString> {
        let numbers = |Rect { origin, size }: Rect| {
            [origin.x, origin.y, size.width, size.height].map(|number| number.to_string().into())
        };
        let path = path.as_os_str().to_owned();

        match self {
            Self::Window(window) => vec!["window".into(), window.into(), path],

            Self::Part(screen, part) => ["screen".into(), screen.into(), path, "--part".into()]
                .into_iter()
                .chain(numbers(*part))
                .collect(),

            Self::Across(size, pieces) => {
                let sized = format!("{}x{}", size.width, size.height);
                let pieces = pieces.iter().flat_map(|(screen, piece)| {
                    ["--piece".into(), screen.into()]
                        .into_iter()
                        .chain(numbers(piece.from))
                        .chain(numbers(piece.to))
                });

                ["screens".into(), sized.into(), path]
                    .into_iter()
                    .chain(pieces)
                    .collect()
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderFallback {
    Gone,
    ReadOnly,
    Full,
}

const LEAST_FREE: u64 = 1024 * 1024;

pub fn ends() -> bool {
    door_of_the_film().is_some_and(|door| UnixStream::connect(door).is_ok())
}

pub fn usual_folder() -> Result<PathBuf> {
    vde_programs::own_folder("XDG_VIDEOS_DIR", "Videos")
        .ok_or(Error::NoHome)
        .map(|videos| videos.join("Screencasts"))
}

pub fn choose_folder(
    chosen: Option<&Path>,
    fallback: &Path,
    free_bytes: impl Fn(&Path) -> Option<u64>,
) -> (PathBuf, Option<FolderFallback>) {
    let Some(chosen) = chosen else {
        return (fallback.to_path_buf(), None);
    };

    if !chosen.is_dir() {
        return (fallback.to_path_buf(), Some(FolderFallback::Gone));
    }

    if free_bytes(chosen).is_some_and(|free| free < LEAST_FREE) {
        return (fallback.to_path_buf(), Some(FolderFallback::Full));
    }

    let probe = chosen.join(format!(".vde-film-check-{}", process::id()));

    match OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            (chosen.to_path_buf(), None)
        }

        Err(error) if error.kind() == ErrorKind::StorageFull => {
            (fallback.to_path_buf(), Some(FolderFallback::Full))
        }

        Err(_) => (fallback.to_path_buf(), Some(FolderFallback::ReadOnly)),
    }
}

fn available_bytes(path: &Path) -> Option<u64> {
    let stats = rustix::fs::statvfs(path).ok()?;

    Some(stats.f_bavail.saturating_mul(stats.f_frsize))
}

pub fn begins(
    what: &Filmed,
    films: &Films,
    recordings: Option<&Path>,
    seen: Option<&Path>,
) -> Result<()> {
    let usual = usual_folder()?;
    let (folder, fell_back) = choose_folder(recordings, &usual, available_bytes);
    let not_kept = |source| Error::NotKept {
        path: folder.clone(),
        source,
    };

    fs::create_dir_all(&folder).map_err(not_kept)?;

    let path = kept::unused(&folder, &kept::name_now(""), "mp4");
    let this = env::current_exe().map_err(not_kept)?;
    let pass = Pass::for_these(&what.seen())
        .inspect_err(|error| eprintln!("vde-shot: nothing is let in to what is filmed: {error}"))
        .ok();
    let mut camera = Command::new(this.with_file_name("vde-film"));

    camera
        .args(what.arguments(&path))
        .envs(pass.as_ref().map(Pass::handed_over));

    for (is_wanted, said) in [
        (films.shows_the_pointer, "--pointer"),
        (films.has_the_sound, "--sound"),
        (films.has_the_microphone, "--microphone"),
    ] {
        if is_wanted {
            camera.arg(said);
        }
    }

    camera.arg("--then").arg(this).arg(crate::FILMED);

    if let Some(seen) = seen {
        camera.arg(SEEN).arg(seen);
    }

    if fell_back.is_some() {
        camera.arg(FALLBACK);
    }

    let mut camera = camera
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(not_kept)?;

    let began = camera
        .stdout
        .take()
        .is_some_and(|mut says| says.read_exact(&mut [0; 1]).is_ok());

    if began {
        return Ok(());
    }

    tell(&Note {
        title: words::nothing_filmed().to_owned(),
        about: words::nothing_filmed_about().to_owned(),
        picture: None,
        actions: Vec::new(),
    });
    Err(Error::NotFilmed)
}

fn parse_offered(
    mut said: impl Iterator<Item = OsString>,
) -> Result<(Option<PathBuf>, bool, PathBuf)> {
    let mut seen = None;
    let mut fell_back = false;

    while let Some(arg) = said.next() {
        if arg == SEEN {
            seen = Some(said.next().map(PathBuf::from).ok_or(Error::NothingChosen)?);
        } else if arg == FALLBACK {
            fell_back = true;
        } else {
            return Ok((seen, fell_back, PathBuf::from(arg)));
        }
    }

    Err(Error::NothingChosen)
}

fn note_for_offered<'a>(path: &Path, seen: Option<&'a Path>, fell_back: bool) -> Note<'a> {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let about = if fell_back {
        words::film_saved_in_usual_folder(&name)
    } else {
        name
    };

    Note {
        title: words::film_saved().to_owned(),
        about,
        picture: seen,
        actions: vec![
            (OPENS, common::open()),
            (SHOWS, words::show_in_its_folder()),
        ],
    }
}

pub fn offered(said: impl Iterator<Item = OsString>) -> Result<()> {
    let (seen, fell_back, path) = parse_offered(said)?;

    let note = note_for_offered(&path, seen.as_deref(), fell_back);

    if let Err(error) = block_on(kept::told_and_heard(&note, |action| {
        if action == SHOWS {
            kept::show_in_its_folder(&path);
        } else {
            kept::open_with_its_program(&path, "video/mp4");
        }
    })) {
        eprintln!(
            "vde-shot: nobody was told of {}: {error}",
            address_of(&path)
        );
    }

    Ok(())
}

fn tell(note: &Note<'_>) {
    if let Err(error) = block_on(kept::told(note)) {
        eprintln!("vde-shot: nobody was told that nothing is filmed: {error}");
    }
}

#[cfg(test)]
mod tests {
    use std::{env, ffi::OsString, fs, os::unix::fs::PermissionsExt, path::Path, process};

    use vde_core::Rect;

    use super::{
        FALLBACK, Filmed, FolderFallback, LEAST_FREE, SEEN, choose_folder, note_for_offered,
        parse_offered,
    };
    use crate::screens::tests::two_like_the_desk;

    fn said(area: Rect) -> String {
        Filmed::part_of(&two_like_the_desk(), area)
            .unwrap()
            .arguments(Path::new("/a.mp4"))
            .join(&OsString::from(" "))
            .into_string()
            .unwrap()
    }

    #[test]
    fn a_film_of_one_screen_is_of_its_part_and_one_across_screens_is_put_together_from_pieces() {
        assert_eq!(
            said(Rect::new(2660, 400, 300, 200)),
            "screen DP-2 /a.mp4 --part 100 40 300 200"
        );
        assert_eq!(
            said(Rect::new(2460, 300, 200, 100)),
            "screens 200x100 /a.mp4 --piece DP-1 2460 300 100 100 0 0 100 100 \
             --piece DP-2 0 0 100 40 100 60 100 40"
        );
        assert_eq!(
            said(Rect::new(2660, 300, 300, 100)),
            "screens 300x100 /a.mp4 --piece DP-2 100 0 300 40 0 60 300 40"
        );
    }

    #[test]
    fn recordings_go_to_the_chosen_folder_or_fall_back_when_gone_full_or_read_only() {
        let root = env::temp_dir().join(format!("vde-shot-recordings-{}", process::id()));
        let chosen = root.join("chosen");
        let fallback = root.join("fallback");
        let gone = root.join("gone");
        let readonly = root.join("readonly");

        let _ = fs::remove_dir_all(&root);

        fs::create_dir_all(&chosen).unwrap();
        fs::create_dir_all(&fallback).unwrap();
        fs::create_dir_all(&readonly).unwrap();
        fs::set_permissions(&readonly, fs::Permissions::from_mode(0o555)).unwrap();

        assert_eq!(
            choose_folder(None, &fallback, |_| Some(LEAST_FREE * 10)),
            (fallback.clone(), None)
        );
        assert_eq!(
            choose_folder(Some(&chosen), &fallback, |_| Some(LEAST_FREE * 10)),
            (chosen.clone(), None)
        );
        assert_eq!(
            choose_folder(Some(&gone), &fallback, |_| Some(LEAST_FREE * 10)),
            (fallback.clone(), Some(FolderFallback::Gone))
        );
        assert_eq!(
            choose_folder(Some(&chosen), &fallback, |_| Some(0)),
            (fallback.clone(), Some(FolderFallback::Full))
        );
        assert_eq!(
            choose_folder(Some(&readonly), &fallback, |_| Some(LEAST_FREE * 10)),
            (fallback.clone(), Some(FolderFallback::ReadOnly))
        );

        fs::set_permissions(&readonly, fs::Permissions::from_mode(0o755)).unwrap();
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_fallback_recording_is_told_once_when_the_film_ends() {
        let args = [
            SEEN,
            "/tmp/thumb.png",
            FALLBACK,
            "/tmp/Videos/Screencasts/a.mp4",
        ]
        .map(OsString::from);
        let (seen, fell_back, path) = parse_offered(args.into_iter()).unwrap();

        assert_eq!(seen.as_deref(), Some(Path::new("/tmp/thumb.png")));
        assert!(fell_back);
        assert_eq!(path, Path::new("/tmp/Videos/Screencasts/a.mp4"));

        let fallback_note = note_for_offered(&path, seen.as_deref(), true);
        let normal_note = note_for_offered(&path, seen.as_deref(), false);

        assert_eq!(fallback_note.title, "Recording saved");
        assert!(fallback_note.about.contains("a.mp4"));
        assert!(fallback_note.about.contains("default folder"));
        assert_eq!(normal_note.title, "Recording saved");
        assert_eq!(normal_note.about, "a.mp4");
    }
}
