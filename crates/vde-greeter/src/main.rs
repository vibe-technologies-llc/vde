mod error;
mod greeter;
mod looks;
#[cfg(test)]
mod pictures;
mod talk;
mod words;

use std::{process::ExitCode, sync::Arc};

use rustix::process::{DumpableBehavior, set_dumpable_behavior};
use vde_toolkit::{
    Ready,
    wayland::{Gate, Gated},
};

use crate::{
    error::{Error, Result},
    greeter::{Greeter, Host, Message, Teller, dress_of},
    looks::Looks,
    talk::{Talk, Told},
};

fn main() -> ExitCode {
    if let Some(made) = vde_picture::makes_pictures(&vde_toolkit::render::Pages) {
        return made;
    }

    vde_toolkit::config::speak();

    vde_core::outcome("vde-greeter", done())
}

fn done() -> Result<()> {
    if let Err(errno) = set_dumpable_behavior(DumpableBehavior::NotDumpable) {
        eprintln!("vde-greeter: other programs may look into it: {errno}");
    }

    let mut gate = Gate::kept()?;

    while !gate.wait()?.contains(&Gated::IsLocked) {}

    let dress = dress_of(Ready::new()?.settings().as_ref());
    let teller = Teller::default();
    let of_the_talk = teller.clone();

    let talk = Talk::begun(move |heard| {
        if let Told::Welcome(welcome) = &heard {
            let teller = of_the_talk.clone();

            Looks::found(welcome.clone(), dress.clone(), move |looks| {
                teller.tell(Message::Looks(Arc::new(looks)));
            });
        }

        of_the_talk.tell(Message::Told(heard));
    });
    let host = Host { teller, talk };

    vde_toolkit::run_on_each_named_screen(move |screen| Greeter::new(host.clone(), screen))?;

    Err(Error::Closed)
}
