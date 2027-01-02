mod clicks;
mod deeds;
mod error;
mod keyboard;
#[cfg(test)]
mod pictures;
mod places;
mod proposals;
mod words;

use std::{
    env,
    io::{self, Read},
    process::{self, ExitCode},
    thread,
};

use crate::error::{Error, Result};

fn main() -> ExitCode {
    match shown(env::args().nth(1).as_deref()) {
        Ok(()) => ExitCode::SUCCESS,

        Err(error) => {
            eprintln!("vde-hands: {error}");
            ExitCode::FAILURE
        }
    }
}

fn shown(what: Option<&str>) -> Result<()> {
    match what {
        Some("keyboard") => {
            leaves_with_who_began_it();
            keyboard::shown()
        }

        Some("clicks") => {
            leaves_with_who_began_it();
            clicks::shown()
        }

        _ => Err(Error::NothingAsked),
    }
}

fn leaves_with_who_began_it() {
    thread::spawn(|| {
        let _ = io::stdin().read_to_end(&mut Vec::new());

        process::exit(0);
    });
}
