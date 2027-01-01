use std::error::Error as StdError;

use crate::{
    graphics::Graphics,
    monitor::Monitor,
    outside::kms::{self, LENDS_HEADSETS},
    shell::{HeadsetsOf, Shell},
};

pub fn lend_the_headsets(cards: &mut [Graphics], shell: &mut Shell) {
    if !LENDS_HEADSETS {
        return;
    }

    shell.knows_the_headsets(cards.iter().map(|graphics| HeadsetsOf {
        card: graphics.number,
        is_ours: graphics.is_ours(),
        here: &graphics.headsets,
    }));

    for graphics in cards.iter_mut().filter(|graphics| graphics.is_ours()) {
        hear_of_leases_that_ended(graphics, shell);
        take_back_what_was_given_back(graphics, shell);
        let_programs_look_through(graphics, shell);
        lend_what_is_wished(graphics, shell);
    }
}

fn hear_of_leases_that_ended(graphics: &mut Graphics, shell: &mut Shell) {
    if !std::mem::take(&mut graphics.may_a_lease_be_over) {
        return;
    }

    match graphics.card.leases_that_go_on() {
        Ok(going_on) => shell.only_these_leases_go_on(graphics.number, &going_on),
        Err(error) => warn(&error, "which headsets are still lent is not known"),
    }
}

fn take_back_what_was_given_back(graphics: &mut Graphics, shell: &mut Shell) {
    for id in shell.leases_to_take_back(graphics.number) {
        match graphics.card.take_back(id) {
            Ok(()) => tracing::info!("a headset is taken back"),
            Err(error) if error.is_for_want_of_the_screen() => return,

            Err(error) => {
                warn(&error, "a headset that was taken back is not dark yet");
                graphics.has_to_be_cleared();
            }
        }

        shell.lease_was_taken_back(graphics.number, id);
        graphics.has_room_for_the_dark();
    }
}

fn let_programs_look_through(graphics: &Graphics, shell: &mut Shell) {
    while let Some(device) = shell.who_wants_to_look_through(graphics.number) {
        let file = graphics
            .card
            .file_to_look_through()
            .inspect_err(|error| warn(error, "a program is told of no headset"));

        if matches!(&file, Err(error) if error.is_for_want_of_a_master()) {
            return;
        }

        shell.lets_look_through(&device, file.as_ref().ok());
    }
}

fn lend_what_is_wished(graphics: &Graphics, shell: &mut Shell) {
    while let Some(wish) = shell.next_wish_for_a_headset(graphics.number) {
        let outputs: Vec<_> = graphics.monitors.iter().map(Monitor::output).collect();

        match graphics.card.lend(&wish.headsets(), &outputs) {
            Ok(lent) => {
                tracing::info!("a headset is lent");
                shell.lends_headsets(wish, &lent);
            }

            Err(error) => {
                warn(&error, "a headset is not lent");
                wish.refuse();
            }
        }
    }
}

fn warn(error: &kms::Error, what: &'static str) {
    tracing::warn!(error = error as &dyn StdError, "{what}");
}
