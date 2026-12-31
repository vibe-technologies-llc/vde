mod desktops;
mod door;
mod error;
mod handing;
mod keeper;
mod memory;
mod run;
mod threshold;

use std::{
    env,
    path::{Path, PathBuf},
    process::ExitCode,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_greet::{DOOR, Ending};
use vde_password::{Checker, People};

use crate::{
    door::{Door, Host},
    error::{Error, Result},
    handing::Handing,
    memory::Memory,
    run::{CONSOLE, Run, SCREEN, SESSION},
    threshold::{Chosen, Threshold},
};

const DRAWS_THE_SCREEN: &str = "vde-greeter";

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();

    vde_core::outcome("vde-dm", done())
}

fn done() -> Result<()> {
    const REMEMBERS_AT: &str = "/var/lib/vde-dm/last";
    const FIRST_CONSOLE: u32 = 1;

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

    Door::opened(
        Path::new(DOOR),
        screen,
        Host {
            memory: Memory::kept_at(PathBuf::from(REMEMBERS_AT)),
            last: Arc::clone(&last),
            threshold: threshold.clone(),
        },
    )?
    .attended(checker);

    if run::is_open(SESSION) {
        tracing::info!("a session is open already");
        run::wait_for_the_open(SESSION)?;
    }

    run::stop(SCREEN);

    loop {
        let shown = until_somebody_is_in(&begins, screen, &threshold);

        match shown {
            Ok(chosen) => *last.lock() = Some(lived(chosen)?),

            Err(error) => {
                run::show_the_console(FIRST_CONSOLE);
                return Err(error);
            }
        }
    }
}

fn until_somebody_is_in(begins: &Path, screen: u32, threshold: &Threshold) -> Result<Chosen> {
    const TOO_OFTEN: usize = 5;
    const AT_ONCE: Duration = Duration::from_secs(20);
    const BETWEEN: Duration = Duration::from_millis(300);

    let mut ended_at_once = 0;

    while ended_at_once < TOO_OFTEN {
        let began = Instant::now();

        run::end_all_of(screen);
        threshold.awaits_one();
        run::show_the_console(CONSOLE);

        let status = Run::screen(DRAWS_THE_SCREEN, begins)?.ended()?;

        if let Some(chosen) = threshold.who_crossed() {
            return Ok(chosen);
        }

        tracing::warn!(%status, "the login screen ended and is begun again");

        ended_at_once = if began.elapsed() < AT_ONCE {
            ended_at_once + 1
        } else {
            0
        };
        thread::sleep(BETWEEN);
    }

    Err(Error::ScreenGaveUp)
}

fn lived(chosen: Chosen) -> Result<Ending> {
    const AT_ONCE: Duration = Duration::from_secs(5);

    let Chosen {
        person,
        found,
        password,
    } = chosen;
    let began = Instant::now();

    run::show_the_console(CONSOLE);
    run::unlock_the_home(&person, &password);
    tracing::info!(desktop = found.desktop.id, "a session begins");

    let handed = found
        .has_our_keyring()
        .then(|| Handing::begun(&person, password));
    let status = Run::session(&person, &found)?.ended()?;

    drop(handed);

    tracing::info!(%status, "the session ended");

    Ok(Ending {
        user: person.name.clone(),
        desktop: found.desktop.name.clone(),
        ended_at_once: !status.success() && began.elapsed() < AT_ONCE,
    })
}
