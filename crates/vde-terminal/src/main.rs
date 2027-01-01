mod app;
mod asked;
#[cfg(test)]
mod cell_pictures;
mod cells;
mod error;
mod flood;
mod keeper;
mod kept;
mod labels;
mod opening;
mod pane;
mod paned;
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
    sync::Arc,
};

use vde_toolkit::{Arrival, Started, config::Settings};

use crate::{
    app::{AGAIN, Terminals},
    asked::{Asked, HELP, Start},
    error::Result,
    keeper::{Keeper, Places},
};

fn main() -> ExitCode {
    vde_toolkit::config::speak();
    vde_core::outcome("vde-terminal", done())
}

fn done() -> Result<()> {
    let (start, asks_for_nothing) = match Asked::by(env::args_os().skip(1))? {
        Asked::Open(start) => {
            let asks_for_nothing = start == Start::default();

            (start.asked_in(env::current_dir().ok()), asks_for_nothing)
        }

        Asked::Help => {
            print!("{HELP}");
            return Ok(());
        }

        Asked::Version => {
            println!("vde-terminal {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
    };
    let again = if asks_for_nothing { AGAIN } else { "" };
    let said = format!("{again}{}", start.said());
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

    let keeper = alone.as_ref().and_then(|_| kept_in(Places::usual()?));

    vde_toolkit::run_in_a_house(alone, said, move |arrival| match arrival {
        Arrival::Asked(said) => Terminals::asked(&said, keeper.as_ref()),
        Arrival::Moved(parcel) => Terminals::welcoming(parcel).kept_by(keeper.as_ref()),
    })?;

    Ok(())
}

fn kept_in(places: Places) -> Option<Arc<Keeper>> {
    let settings = Settings::load().unwrap_or_default();
    let keeper = Arc::new(Keeper::over(places, settings.terminal.restores));

    keeper.saves_by_itself();
    Some(keeper)
}
