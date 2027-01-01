mod app;
mod disk;
mod error;
mod keeper;
mod kept;
#[cfg(test)]
mod pictures;
mod recent;
mod remembered;
mod seeker;
#[cfg(test)]
mod speed;
mod view;
mod words;

use std::{
    env,
    ffi::OsString,
    io::{self, IsTerminal},
    path::PathBuf,
    process::ExitCode,
    sync::Arc,
};

use vde_toolkit::{Alone, Arrival, Started};

use crate::{app::Editor, error::Result, kept::Safekeeping};

fn main() -> ExitCode {
    if let Some(made) = vde_picture::makes_pictures(&vde_toolkit::render::Pages) {
        return made;
    }

    vde_toolkit::config::speak();
    vde_core::outcome("vde-editor", done())
}

fn done() -> Result<()> {
    let paths: Vec<PathBuf> = env::args_os().skip(1).map(path_said).collect();
    let said = vde_toolkit::paths_as_said(&paths);
    let alone = if io::stdin().is_terminal() {
        None
    } else {
        match Started::as_the_only("vde-editor", &said) {
            Ok(Started::Already) => return Ok(()),
            Ok(Started::Alone(alone)) => Some(alone),

            Err(error) => {
                eprintln!("vde-editor: it runs on its own: {error}");
                None
            }
        }
    };

    opened(alone, said)
}

fn opened(alone: Option<Alone>, said: String) -> Result<()> {
    let safekeeping = Arc::new(Safekeeping::default());

    vde_toolkit::run_in_a_house(alone, said, move |arrival| match arrival {
        Arrival::Asked(said) => {
            Editor::kept_with(vde_toolkit::paths_heard(&said), Arc::clone(&safekeeping))
        }

        Arrival::Moved(parcel) => Editor::welcoming(parcel, Arc::clone(&safekeeping)),
    })?;

    Ok(())
}

fn path_said(said: OsString) -> PathBuf {
    let path = said
        .to_str()
        .and_then(vde_core::path_of)
        .unwrap_or_else(|| PathBuf::from(&said));

    std::path::absolute(&path).unwrap_or(path)
}
