mod by_itself;
mod desktops;
mod door;
mod error;
mod handing;
mod keeper;
mod looks;
mod machine;
mod memory;
mod other_ways;
mod run;
mod seating;
mod seats_door;
mod sessions_door;
mod signed_in;
mod threshold;

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{Arc, mpsc::channel},
    time::Instant,
};

use parking_lot::Mutex;
use vde_greet::{DOOR, SEATS_DOOR, SESSIONS_DOOR, WithoutAPassword};
use vde_password::{
    Checker, KeptWays, KeyCounts, People, Person, SecurityKeys, person_named,
    who_logs_in_by_themselves,
};

use crate::{
    desktops::Desktops,
    door::{Door, Host},
    error::{Error, Result},
    machine::Computer,
    memory::Memory,
    other_ways::{Machine, OtherWays},
    run::{CONSOLES, SCREEN},
    seating::Seating,
    seats_door::SeatsDoor,
    sessions_door::{Served, SessionsDoor},
    signed_in::SignedIn,
    threshold::{Chosen, Threshold},
};

const DRAWS_THE_SCREEN: &str = "vde-greeter";
const ANSWERS_ON_THE_BUS: &str = "vde-seats";
pub const REMEMBERS_AT: &str = "/var/lib/vde-dm/last";

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();

    vde_core::outcome("vde-dm", done())
}

fn done() -> Result<()> {
    const STARTED_AT: &str = "/var/lib/vde-dm/started-at-boot";
    const THIS_BOOT: &str = "/proc/sys/kernel/random/boot_id";

    if !rustix::process::geteuid().is_root() {
        return Err(Error::NotRoot);
    }

    let checker = Checker::found()?;
    let screen = People::here()?
        .named(DRAWS_THE_SCREEN)
        .map(|person| person.number)
        .ok_or(Error::NoAccountForTheScreen {
            name: DRAWS_THE_SCREEN,
        })?;
    let begins = env::current_exe()
        .map_err(|source| Error::Unplaced { source })?
        .with_file_name("vde-session");
    let last = Arc::new(Mutex::new(None));
    let threshold = Threshold::default();
    let signed_in = SignedIn::default();
    let is_just_started = by_itself::is_the_first_start_since_the_boot(
        Path::new(STARTED_AT),
        &fs::read_to_string(THIS_BOOT).unwrap_or_default(),
    );
    let (events, heard) = channel();

    let computer = Computer::new(begins, screen, threshold.clone(), events.clone());

    for console in CONSOLES {
        let unit = run::unit_of(console);

        if !run::is_open(&unit) {
            continue;
        }

        let person = run::person_of(&unit).and_then(|name| person_named(&name).ok().flatten());

        if let Some(person) = person {
            tracing::info!(console, "a session is open already");
            signed_in.enters(console, &person.name, person.number);
            computer.awaits_the_end(console, person.name);
        } else {
            tracing::error!(console, "whose session is open on the console is not known");
        }
    }

    Door::opened(
        Path::new(DOOR),
        screen,
        Host {
            memory: Memory::kept_at(PathBuf::from(REMEMBERS_AT)),
            last: Arc::clone(&last),
            threshold,
            signed_in: signed_in.clone(),
        },
    )?
    .attended(checker.clone(), ways_of, || OtherWays::new(machine()));

    let on_the_bus = People::here()?
        .named(ANSWERS_ON_THE_BUS)
        .map(|person| person.number);

    if let Some(on_the_bus) = on_the_bus {
        SeatsDoor::opened(
            Path::new(SEATS_DOOR),
            on_the_bus,
            seats_door::Served {
                signed_in: signed_in.clone(),
                events: events.clone(),
                front_console: run::console_in_front,
                locks: run::locks_the_session_on,
            },
        )?
        .attended();
    } else {
        tracing::warn!("other programs cannot ask for the login screen on the bus");
    }

    SessionsDoor::opened(
        Path::new(SESSIONS_DOOR),
        Served {
            signed_in: signed_in.clone(),
            events,
            leader_of: |console| run::leader_of(&run::unit_of(console)).ok().flatten(),
            may_another_sign_in: door::may_another_sign_in,
        },
    )?
    .attended();

    run::stop(SCREEN);

    let chosen = (is_just_started && signed_in.is_empty())
        .then(|| who_is_in_by_themselves(&checker))
        .flatten();
    let mut seating = Seating::new(computer, signed_in, last);

    seating.starts(chosen, Instant::now())?;

    for event in heard {
        seating.hears(event, Instant::now())?;
    }

    Ok(())
}

fn machine() -> Machine {
    const COUNTS_AT: &str = "/var/lib/vde-dm/security-key-counts";

    Machine {
        ways: KeptWays::of_the_system(),
        keys: SecurityKeys::of_the_system(),
        counts: KeyCounts::kept_at(PathBuf::from(COUNTS_AT)),
        reads_fingers: run::reading_fingers,
        is_the_screen_in_front: run::is_the_screen_in_front,
    }
}

fn ways_of(person: &Person) -> WithoutAPassword {
    machine().offers(person)
}

fn who_is_in_by_themselves(checker: &Checker) -> Option<Chosen> {
    let person = who_logs_in_by_themselves()
        .and_then(|name| name.map_or(Ok(None), |name| person_named(&name)))
        .inspect_err(|error| {
            tracing::warn!(
                error = error as &dyn std::error::Error,
                "nobody is logged in by themselves"
            );
        })
        .ok()??;

    by_itself::chosen(
        person,
        checker,
        &Memory::kept_at(PathBuf::from(REMEMBERS_AT)),
        &Desktops::here(),
    )
}
