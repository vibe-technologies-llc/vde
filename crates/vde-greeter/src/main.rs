mod error;
mod greeter;
mod looks;
#[cfg(test)]
mod pictures;
mod reading;
mod talk;
mod ways_in;
mod words;

use std::{
    process::ExitCode,
    sync::{Arc, OnceLock},
};

use rustix::process::{DumpableBehavior, set_dumpable_behavior};
use vde_status::Keyholes;
use vde_toolkit::{
    Ready,
    wayland::{Gate, Gated},
};

use crate::{
    error::{Error, Result},
    greeter::{Greeter, Host, Message, Teller, dress_of},
    looks::Looks,
    talk::{Talk, Told},
    ways_in::WaysIn,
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

    let settings = Ready::new()?.settings();
    let dress = dress_of(&settings);
    let teller = Teller::default();
    let of_the_talk = teller.clone();

    let heard_by: Arc<OnceLock<WaysIn>> = Arc::default();
    let hears = Arc::clone(&heard_by);

    let talk = Talk::begun(move |heard| {
        if let Told::Finger(news) = heard {
            if let Some(ways) = hears.get() {
                ways.hears_of_a_finger(news);
            }

            return;
        }

        if let Told::Welcome(welcome) = &heard {
            let teller = of_the_talk.clone();

            Looks::found(welcome.clone(), dress.clone(), move |looks| {
                teller.tell(Message::Looks(Arc::new(looks)));
            });
        }

        of_the_talk.tell(Message::Told(heard));
    });

    let ways = WaysIn::new(talk.clone(), teller.clone(), Keyholes::of_the_machine());

    ways.heeds_who_is_there();

    let _ = heard_by.set(ways.clone());

    reading::heard_for(teller.clone(), settings.ease.reads_the_screen);

    let host = Host {
        teller,
        talk,
        ways,
        wears: looks::worn(),
    };

    vde_toolkit::run_on_each_named_screen(move |screen| Greeter::new(host.clone(), screen))?;

    Err(Error::Closed)
}
