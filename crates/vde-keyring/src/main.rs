mod app;
mod error;
mod keeper;
mod looking;
#[cfg(test)]
mod measures;
mod menus;
mod model;
mod parts;
#[cfg(test)]
mod pictures;
#[cfg(test)]
mod tests;
mod times;
mod view;
mod words;

use std::process::ExitCode;

use vde_toolkit::Started;

use crate::{app::Keyring, error::Result};

fn main() -> ExitCode {
    if let Some(made) = vde_picture::makes_pictures(&vde_toolkit::render::Pages) {
        return made;
    }

    vde_toolkit::config::speak();
    vde_core::outcome("vde-keyring", done())
}

fn done() -> Result<()> {
    let alone = match Started::as_the_only("vde-keyring", "") {
        Ok(Started::Already) => return Ok(()),
        Ok(Started::Alone(alone)) => Some(alone),

        Err(error) => {
            eprintln!("vde-keyring: nobody knows whether it is open already: {error}");
            None
        }
    };

    Ok(vde_toolkit::run(Keyring::to_be_served(alone))?)
}
