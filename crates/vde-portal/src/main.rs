mod a11y;
mod asker;
mod awake;
mod background;
mod clipboard;
mod controlling;
mod eis;
mod error;
mod files;
mod focus;
mod hands;
mod keys;
mod killed;
mod leave;
mod looks;
mod macro_pads;
mod mice;
mod notification;
mod pads;
mod plugged;
mod power;
mod press;
mod reading;
mod refusals;
mod remote;
mod room;
mod seeing;
mod sending;
mod sent;
mod service;
mod sharing;
mod shots;
mod shown;
#[cfg(test)]
mod strangers;
mod surroundings;
mod wall;
mod wanting;
mod wishes;
mod words;

use std::{process::ExitCode, sync::Arc};

use vde_config::Settings;
use zbus::{block_on, connection::Builder};

use crate::{
    a11y::A11yHub,
    error::Result,
    focus::Focus,
    keys::Keys,
    looks::Looks,
    mice::Mice,
    pads::Pads,
    power::Power,
    press::Press,
    reading::{Finds, Reading},
    refusals::Refusals,
    seeing::Sight,
    wanting::Wants,
};

fn main() -> ExitCode {
    vde_config::speak();
    vde_core::outcome("vde-portal", done())
}

fn done() -> Result<()> {
    let mut looks = Looks::here();
    let settings = Settings::load().unwrap_or_default();

    service::dresses_others(&mut looks, &settings);

    let keys = Arc::<Keys>::default();
    let windows = background::Windows::default();

    let (bus, wishes) = service::offered(Builder::session(), &keys, &windows)?;

    if let Err(error) = block_on(surroundings::told_to_what_the_bus_starts(&bus)) {
        eprintln!("vde-portal: what the bus starts does not know this display: {error}");
    }

    block_on(service::shows_files(&bus))?;
    background::watches(&bus, &windows);

    let _drives = plugged::told_on(&bus)?;
    let mice = Mice::watch(settings.mice.clone());

    room::watches(&bus)?;
    killed::watches(&bus)?;

    let sight = Arc::<Sight>::default();
    let refusals = Refusals::told_on(&bus)?;

    let wants = Arc::new(Wants::taking_turns_with(sight.turns()));

    sight.settled(&settings.captures);
    refusals.settled(&settings.powers);
    wants.settled(&settings.powers);
    sight.is_kept(&refusals, &wants);

    let keeper = block_on(service::keeps_awake(&bus))?;
    let power = Power::watch(bus.clone(), keeper, settings.rest);
    let pads = Pads::watch(bus.clone(), &settings.gamepads, &settings.macros);

    let reading = Reading::over(&bus, Finds::HERE)?;

    reading.hears_the_compositor();

    let a11y = A11yHub::over(&bus);
    let focus = Focus::over_hub(Arc::clone(&a11y));

    focus.hears_the_compositor();

    let press = Press::over_hub(a11y);

    press.hears_the_compositor();

    service::tells_of_changes(
        &bus,
        &wishes,
        &keys,
        looks,
        &power,
        (&sight, &refusals, &wants, &reading, &mice, &pads),
    )
}
