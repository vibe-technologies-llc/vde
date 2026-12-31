mod app;
mod error;
mod kept;
#[cfg(test)]
mod pictures;
mod programmer;
mod sheet;
#[cfg(test)]
mod tests;
mod units;
mod view;
mod words;

use std::process::ExitCode;

use vde_toolkit::Started;

use crate::{app::Calculator, error::Result};

fn main() -> ExitCode {
    vde_toolkit::config::speak();
    vde_core::outcome("vde-calculator", done())
}

fn done() -> Result<()> {
    let alone = match Started::as_the_only("vde-calculator", "") {
        Ok(Started::Already) => return Ok(()),
        Ok(Started::Alone(alone)) => Some(alone),

        Err(error) => {
            eprintln!("vde-calculator: nobody knows whether it is open already: {error}");
            None
        }
    };

    Ok(vde_toolkit::run(Calculator::to_be_served(alone))?)
}
