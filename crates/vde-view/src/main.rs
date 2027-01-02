mod crop;
mod cropping;
mod days;
mod details;
mod error;
mod folder;
mod loading;
#[cfg(test)]
mod pictures;
mod playing;
mod programs;
#[cfg(test)]
mod scratch;
mod seen_as;
#[cfg(test)]
mod speed;
mod squares;
mod thumbs;
mod turning;
mod viewer;
mod words;

use std::{
    env,
    ffi::OsStr,
    path::{self, PathBuf},
    process::ExitCode,
};

use vde_programs::{Mimes, PICTURES_SHOWN, own_folder};
use vde_toolkit::config::Settings;
use vde_work::{Asked, Choosing, Rule, Sort};

use crate::{
    error::{Error, Result},
    folder::Order,
    viewer::Viewer,
};

enum Named {
    Picture(PathBuf),
    NoneIn(PathBuf),
}

fn main() -> ExitCode {
    if let Some(made) = vde_picture::makes_pictures(&vde_toolkit::render::Pages) {
        return made;
    }

    vde_picture::warms_up();
    vde_toolkit::config::speak();
    vde_core::outcome("vde-view", done())
}

fn done() -> Result<()> {
    let settings = Settings::load().unwrap_or_default();
    let mimes = Mimes::load();

    let named = match env::args_os().nth(1) {
        Some(said) => Some(named(&said, &settings, &mimes)?),
        None => chosen()?.map(Named::Picture),
    };
    let viewer = match named {
        Some(Named::Picture(picture)) => Viewer::of(picture, settings, mimes),
        Some(Named::NoneIn(folder)) => Viewer::of_an_empty(folder, settings, mimes),
        None => return Ok(()),
    };

    Ok(vde_toolkit::run(viewer)?)
}

pub fn chosen() -> Result<Option<PathBuf>> {
    let choosing = Choosing {
        title: words::choose_a_picture().to_owned(),
        folder: own_folder("XDG_PICTURES_DIR", "Pictures").filter(|folder| folder.is_dir()),
        sorts: vec![Sort {
            name: words::pictures_it_shows().to_owned(),
            rules: PICTURES_SHOWN
                .map(|kind| Rule::OfAKind(kind.to_owned()))
                .into(),
        }],
        ..Choosing::default()
    };
    let chosen = choosing
        .put(&Asked::default())
        .map_err(|source| Error::NotStarted {
            program: "vde-files",
            source,
        })?;

    Ok(chosen.and_then(|chosen| chosen.paths.into_iter().next()))
}

fn named(said: &OsStr, settings: &Settings, mimes: &Mimes) -> Result<Named> {
    let path = said
        .to_str()
        .and_then(vde_core::path_of)
        .unwrap_or_else(|| PathBuf::from(said));
    let path = path::absolute(path).map_err(|source| Error::NoFolder { source })?;

    if !path.is_dir() {
        return Ok(Named::Picture(path));
    }

    match folder::first_in(&path, &Order::of_the_person(settings.files.clone()), mimes) {
        Ok(first) => Ok(Named::Picture(first)),
        Err(Error::NoneThere { folder }) => Ok(Named::NoneIn(folder)),
        Err(error) => Err(error),
    }
}
