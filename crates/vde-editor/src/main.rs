mod app;
mod asked;
mod disk;
mod error;
mod keeper;
mod kept;
mod marks;
#[cfg(test)]
mod pictures;
mod recent;
mod remembered;
#[cfg(test)]
mod scenes;
mod seeker;
#[cfg(test)]
mod speed;
mod view;
mod words;

use std::{
    env,
    io::{self, IsTerminal},
    process::ExitCode,
    sync::Arc,
};

use vde_toolkit::{Alone, Arrival, Started};

use crate::{app::Editor, asked::Asked, error::Result, kept::Safekeeping};

fn main() -> ExitCode {
    if let Some(made) = vde_picture::makes_pictures(&vde_toolkit::render::Pages) {
        return made;
    }

    vde_toolkit::config::speak();
    vde_core::outcome("vde-editor", done())
}

fn done() -> Result<()> {
    let said = Asked::by(env::args_os().skip(1)).said();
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
        Arrival::Asked(said) => Editor::asked_for(Asked::heard(&said), Arc::clone(&safekeeping)),

        Arrival::Moved(parcel) => Editor::welcoming(parcel, Arc::clone(&safekeeping)),
    })?;

    Ok(())
}
