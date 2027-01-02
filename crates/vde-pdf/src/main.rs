mod app;
mod contents;
mod covers;
mod error;
mod finding;
mod held;
mod layout;
mod marking;
mod opening;
mod paint;
mod paper;
#[cfg(test)]
mod pictures;
mod places;
#[cfg(test)]
mod tests;
mod view;
mod words;

use std::{
    env,
    io::{self, IsTerminal},
    process::ExitCode,
};

use vde_toolkit::{Alone, Arrival, Started};

use crate::{app::Reader, error::Result};

fn main() -> ExitCode {
    if let Some(done) = vde_apart::pours(&[&vde_paged::PAGES]) {
        return done;
    }

    if let Some(made) = vde_picture::makes_pictures(&vde_toolkit::render::Pages) {
        return made;
    }

    vde_toolkit::config::speak();
    vde_core::outcome("vde-pdf", done())
}

fn done() -> Result<()> {
    let said = opening::said_by(env::args_os().skip(1));
    let alone = if io::stdin().is_terminal() {
        None
    } else {
        match Started::as_the_only("vde-pdf", &said) {
            Ok(Started::Already) => return Ok(()),
            Ok(Started::Alone(alone)) => Some(alone),

            Err(error) => {
                eprintln!("vde-pdf: it runs on its own: {error}");
                None
            }
        }
    };

    opened(alone, said)
}

fn opened(alone: Option<Alone>, said: String) -> Result<()> {
    vde_toolkit::run_in_a_house(alone, said, |arrival| match arrival {
        Arrival::Asked(said) => Reader::opening(opening::heard(&said)),
        Arrival::Moved(parcel) => Reader::welcoming(parcel),
    })?;

    Ok(())
}
