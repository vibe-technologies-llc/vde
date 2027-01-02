mod admin;
mod apart;
mod asking;
mod behind;
mod beside;
mod by_day;
mod checksum;
mod choosing;
mod completing;
mod counts;
mod doing;
#[cfg(test)]
mod drawn;
mod drive;
mod error;
mod facts;
mod files;
#[cfg(test)]
mod filmed;
mod finding;
mod foot;
mod glancing;
mod going;
mod head;
mod keeper;
mod keeping;
mod keys;
mod media;
mod menus;
mod moving;
mod origin;
mod pace;
mod packing;
mod pictures;
mod places;
mod plugged;
mod previews;
mod properties;
#[cfg(test)]
mod redesigned;
mod renaming;
mod rpm;
mod running;
mod seen;
mod shares;
mod side;
mod sidebar;
mod sizes;
mod squashfs;
mod telling;
#[cfg(test)]
mod timed;
mod unfolded;
mod view;
mod weighing;
mod words;

use std::{env, ffi::OsString, io, path::PathBuf, process::ExitCode};

use vde_toolkit::{Arrival, Started};
use vde_work::Choosing;

use crate::{
    error::{Error, Result},
    files::Files,
};

const SHOWS: &str = "--show";
const TELLS_ABOUT: &str = "--about";
const OPENS_THE_DRIVE: &str = "--drive";

fn main() -> ExitCode {
    if let Some(made) = vde_picture::makes_pictures(&vde_toolkit::render::Pages) {
        return made;
    }

    if let Some(read) = vde_work::reads_apart() {
        return read;
    }

    if let Some(read) = vde_apart::serves(&[&media::SONGS, &vde_work::DOCUMENTS]) {
        return read;
    }

    vde_toolkit::config::speak();
    vde_core::outcome("vde-files", done())
}

fn done() -> Result<()> {
    let mut given = env::args_os().skip(1).peekable();

    if given.peek().is_some_and(|said| said == Choosing::ASKED_BY) {
        let asked =
            Choosing::heard(io::stdin().lock()).map_err(|source| Error::NotAsked { source })?;

        return Ok(vde_toolkit::run(Files::choosing(asked))?);
    }

    let how = given
        .next_if(|said| {
            [SHOWS, TELLS_ABOUT, OPENS_THE_DRIVE]
                .iter()
                .any(|how| said == how)
        })
        .and_then(|said| said.into_string().ok())
        .unwrap_or_default();
    let mut paths: Vec<PathBuf> = given.map(path_said).collect();

    if how.is_empty() {
        paths.truncate(1);

        if paths.is_empty() {
            paths.push(env::home_dir().ok_or(Error::NoHome)?);
        }
    }

    opened(format!("{how}\n{}", vde_toolkit::paths_as_said(&paths)))
}

fn opened(said: String) -> Result<()> {
    let alone = match Started::as_the_only("vde-files", &said) {
        Ok(Started::Already) => return Ok(()),
        Ok(Started::Alone(alone)) => Some(alone),

        Err(error) => {
            eprintln!("vde-files: it runs on its own: {error}");
            None
        }
    };

    vde_toolkit::run_in_a_house(alone, said, |arrival| match arrival {
        Arrival::Asked(said) => asked_for(&said),
        Arrival::Moved(parcel) => Files::welcoming(parcel),
    })?;

    Ok(())
}

fn asked_for(said: &str) -> Files {
    let (how, paths) = said.split_once('\n').unwrap_or((said, ""));
    let paths = vde_toolkit::paths_heard(paths);

    match how {
        SHOWS => Files::showing(&paths, false),
        TELLS_ABOUT => Files::showing(&paths, true),
        OPENS_THE_DRIVE if !paths.is_empty() => Files::opening_the_drive(paths[0].clone()),
        _ => Files::new(
            paths
                .into_iter()
                .next()
                .unwrap_or_else(|| PathBuf::from("/")),
        ),
    }
}

fn path_said(said: OsString) -> PathBuf {
    let path = said
        .to_str()
        .and_then(vde_core::path_of)
        .unwrap_or_else(|| PathBuf::from(&said));

    std::path::absolute(&path).unwrap_or(path)
}
