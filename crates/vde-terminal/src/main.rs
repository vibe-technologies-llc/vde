mod app;
mod asked;
mod cells;
mod error;
mod flood;
mod labels;
mod opening;
mod pane;
#[cfg(test)]
mod pictures;
mod schemes;
mod searching;
mod shell;
mod things;
mod view;
mod words;

use std::{
    env,
    io::{self, IsTerminal},
    process::ExitCode,
};

use vde_toolkit::{Arrival, Started};

use crate::{
    app::Terminals,
    asked::{Asked, HELP, Start},
    error::Result,
};

fn main() -> ExitCode {
    vde_toolkit::config::speak();
    vde_core::outcome("vde-terminal", done())
}

fn done() -> Result<()> {
    let start = match Asked::by(env::args_os().skip(1))? {
        Asked::Open(start) => start.asked_in(env::current_dir().ok()),

        Asked::Help => {
            print!("{HELP}");
            return Ok(());
        }

        Asked::Version => {
            println!("vde-terminal {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
    };
    let said = start.said();
    let alone = if io::stdin().is_terminal() {
        None
    } else {
        match Started::as_the_only("vde-terminal", &said) {
            Ok(Started::Already) => return Ok(()),
            Ok(Started::Alone(alone)) => Some(alone),

            Err(error) => {
                eprintln!("vde-terminal: it runs on its own: {error}");
                None
            }
        }
    };

    vde_toolkit::run_in_a_house(alone, said, |arrival| match arrival {
        Arrival::Asked(said) => Terminals::starting(Start::heard(&said)),
        Arrival::Moved(parcel) => Terminals::welcoming(parcel),
    })?;

    Ok(())
}
