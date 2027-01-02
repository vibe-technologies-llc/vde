mod app;
mod choosing;
mod develop;
mod dials;
mod error;
mod eye;
mod filming;
mod holders;
mod kept;
mod parts;
#[cfg(test)]
mod pictures;
mod portal;
#[cfg(test)]
mod speed;
mod takes;
#[cfg(test)]
mod tests;
mod thumbs;
mod values;
mod view;
mod words;
mod world;

use std::{path::Path, process::ExitCode, rc::Rc};

use vde_toolkit::{Started, config::state_file, render::Pages};

use crate::{
    app::Camera,
    error::{Error, Result},
    kept::Kept,
    takes::Folders,
    world::Real,
};

fn main() -> ExitCode {
    if let Some(outcome) = vde_picture::makes_pictures(&Pages) {
        return outcome;
    }

    vde_toolkit::config::speak();
    vde_core::outcome("vde-camera", done())
}

fn done() -> Result<()> {
    let alone = match Started::as_the_only("vde-camera", "") {
        Ok(Started::Already) => return Ok(()),
        Ok(Started::Alone(alone)) => Some(alone),

        Err(error) => {
            eprintln!("vde-camera: nobody knows whether it is open already: {error}");
            None
        }
    };
    let folders = Folders::of_the_person().ok_or(Error::NoFolders)?;
    let kept_at = state_file("vde/camera");

    vde_toolkit::run_in_a_house(alone, String::new(), move |_| {
        Camera::new(
            Rc::new(Real { maps: &Pages }),
            folders.clone(),
            kept_at.as_deref().map_or_else(Kept::default, last_kept),
            kept_at.clone(),
        )
    })?;
    Ok(())
}

fn last_kept(path: &Path) -> Kept {
    Kept::read_from(path).unwrap_or_else(|error| {
        eprintln!("vde-camera: {error}");
        Kept::default()
    })
}
