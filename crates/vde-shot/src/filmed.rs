use std::{
    env,
    ffi::OsString,
    fs,
    io::Read,
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::{Command, Stdio},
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

pub fn ends() -> bool {
    door_of_the_film().is_some_and(|door| UnixStream::connect(door).is_ok())
}

pub fn begins(what: &Filmed, films: &Films, seen: Option<&Path>) -> Result<()> {
    let folder = vde_programs::own_folder("XDG_VIDEOS_DIR", "Videos")
        .ok_or(Error::NoHome)?
        .join("Screencasts");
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
        title: words::nothing_filmed(),
        about: words::nothing_filmed_about().to_owned(),
        picture: None,
        actions: Vec::new(),
    });
    Err(Error::NotFilmed)
}

pub fn offered(mut said: impl Iterator<Item = OsString>) -> Result<()> {
    let first = said.next().ok_or(Error::NothingChosen)?;
    let (seen, path) = if first == SEEN {
        (said.next().map(PathBuf::from), said.next())
    } else {
        (None, Some(first))
    };
    let path = path.map(PathBuf::from).ok_or(Error::NothingChosen)?;

    let note = Note {
        title: words::film_saved(),
        about: path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        picture: seen.as_deref(),
        actions: vec![
            (OPENS, common::open()),
            (SHOWS, words::show_in_its_folder()),
        ],
    };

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
    use std::{ffi::OsString, path::Path};

    use vde_core::Rect;

    use super::Filmed;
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
}
