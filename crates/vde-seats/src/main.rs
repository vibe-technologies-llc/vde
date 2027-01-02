mod bus;
mod error;
mod fingers;
mod login_manager;

use std::{env, process::ExitCode};

use crate::{
    error::{Error, Result},
    login_manager::LoginManager,
};

fn main() -> ExitCode {
    vde_core::outcome("vde-seats", done())
}

fn done() -> Result<()> {
    let said: Vec<String> = env::args().skip(1).collect();

    match said.as_slice() {
        [] => bus::answers(LoginManager::of_the_system()),
        [what, person] if what == "fingers" => fingers::are_read_for(person),
        _ => Err(Error::SaidNothingKnown),
    }
}
