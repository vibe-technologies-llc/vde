mod acting;
mod administrator;
mod app;
mod error;
mod faces;
mod graph;
mod heat;
mod journal;
mod log;
mod menus;
mod naming;
mod opening;
mod parts;
mod people;
#[cfg(test)]
mod pictures;
mod roster;
mod rows;
mod services;
mod startup;
#[cfg(test)]
mod tests;
mod threads;
mod traffic;
mod view;
mod watch;
mod words;

use std::process::ExitCode;

use vde_toolkit::Started;

use crate::{app::Tasks, error::Result};

fn main() -> ExitCode {
    if let Some(made) = vde_picture::makes_pictures(&vde_toolkit::render::Pages) {
        return made;
    }

    vde_toolkit::config::speak();
    vde_core::outcome("vde-tasks", done())
}

fn done() -> Result<()> {
    let alone = match Started::as_the_only("vde-tasks", "") {
        Ok(Started::Already) => return Ok(()),
        Ok(Started::Alone(alone)) => Some(alone),

        Err(error) => {
            eprintln!("vde-tasks: nobody knows whether it is open already: {error}");
            None
        }
    };

    Ok(vde_toolkit::run(Tasks::the_only(alone))?)
}
