mod acts;
mod app;
mod asking;
mod bench;
mod draft;
mod error;
mod history;
#[cfg(test)]
mod imagined;
mod listing;
mod measured;
mod moves;
mod naming;
mod parts;
#[cfg(test)]
mod pictures;
mod sizing;
#[cfg(test)]
mod tests;
mod values;
mod view;
mod watcher;
mod words;

use std::{env, process::ExitCode};

use vde_toolkit::Started;

use crate::{app::Disks, error::Result};

fn main() -> ExitCode {
    if let Some(read) = vde_drives::reads_apart() {
        return read;
    }

    vde_toolkit::config::speak();

    if env::args().nth(1).as_deref() == Some(watcher::WATCHES) {
        watcher::watches();
        return ExitCode::FAILURE;
    }

    vde_core::outcome("vde-disks", done())
}

fn done() -> Result<()> {
    let alone = match Started::as_the_only("vde-disks", "") {
        Ok(Started::Already) => return Ok(()),
        Ok(Started::Alone(alone)) => Some(alone),

        Err(error) => {
            eprintln!("vde-disks: nobody knows whether it is open already: {error}");
            None
        }
    };

    vde_toolkit::run_in_a_house(alone, String::new(), |_| Disks::default())?;
    Ok(())
}
