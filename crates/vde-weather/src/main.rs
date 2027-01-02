mod app;
mod asking;
mod error;
#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod pictures;
#[cfg(test)]
mod tests;
mod told;
mod view;
mod words;

use std::process::ExitCode;

use vde_toolkit::Started;

use crate::{app::Weather, error::Result};

fn main() -> ExitCode {
    vde_toolkit::config::speak();
    vde_core::outcome("vde-weather", done())
}

fn done() -> Result<()> {
    let alone = match Started::as_the_only("vde-weather", "") {
        Ok(Started::Already) => return Ok(()),
        Ok(Started::Alone(alone)) => Some(alone),

        Err(error) => {
            eprintln!("vde-weather: nobody knows whether it is open already: {error}");
            None
        }
    };

    Ok(vde_toolkit::run(Weather::to_be_served(alone))?)
}
