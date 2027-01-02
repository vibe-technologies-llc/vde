mod askers;
mod door;
mod error;
mod handed;
mod host;
mod memory;
mod notice;
mod paths;
mod portal;
mod questions;
mod safe;
mod service;
mod telling;
mod words;

use std::{
    path::PathBuf,
    process::ExitCode,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use rustix::process::{DumpableBehavior, set_dumpable_behavior};
use vde_config::{Settings, Watch};
use zbus::{block_on, connection::Builder};

use crate::{
    error::{Error, Result},
    host::Host,
    questions::Windows,
    safe::Safe,
};

static LOCKS_WITH_THE_SCREEN: AtomicBool = AtomicBool::new(true);

fn main() -> ExitCode {
    memory::stays_off_the_disk_and_is_wiped();
    vde_core::outcome("vde-secrets", done())
}

fn done() -> Result<()> {
    vde_config::speak();

    if let Err(errno) = set_dumpable_behavior(DumpableBehavior::NotDumpable) {
        eprintln!("vde-secrets: other programs may look into it: {errno}");
    }

    let safe = Safe::at(kept_at())
        .map_err(|source| Error::NoVault { source })?
        .that_marks_what_it_saw_at(seen_at());
    let safe = Arc::new(Mutex::new(safe));
    let news = safe.lock().listens();
    let host = Arc::new(Host::new(Arc::clone(&safe), Arc::new(Windows)));

    match Settings::load() {
        Ok(settings) => settled(&safe, &settings),
        Err(error) => eprintln!("vde-secrets: the settings are not read: {error}"),
    }

    door::attended(&vde_vault::door(), Arc::clone(&safe), || {
        LOCKS_WITH_THE_SCREEN.load(Ordering::Acquire)
    })?;

    handed::opens_with_the_login(&safe);

    let bus = block_on(service::offered(Builder::session(), host, news))?;

    block_on(service::takes_its_names(&bus, &safe));

    let (watched, asked) = (Arc::clone(&safe), Arc::clone(&safe));

    thread::spawn(move || follows_the_settings(&watched));
    thread::spawn(move || clears_what_was_taken_over(&asked));
    locks_after_a_rest(&safe)
}

fn kept_at() -> PathBuf {
    own_folder("XDG_DATA_HOME", ".local/share").join("secrets")
}

fn seen_at() -> PathBuf {
    own_folder("XDG_STATE_HOME", ".local/state").join("keyring-seen")
}

fn own_folder(said_by: &str, usual: &str) -> PathBuf {
    std::env::var_os(said_by)
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join(usual))
        .join("vde")
}

fn settled(safe: &Mutex<Safe>, settings: &Settings) {
    let mut safe = safe.lock();

    LOCKS_WITH_THE_SCREEN.store(settings.keyring.locks_with_the_screen, Ordering::Release);
    safe.rests(match settings.keyring.locks_after {
        0 => None,
        minutes => Some(Duration::from_secs(u64::from(minutes) * 60)),
    });

    if let Err(error) = safe.is_told_by_the_settings(settings.keyring.asks) {
        eprintln!("vde-secrets: {error}");
    }
}

fn follows_the_settings(safe: &Mutex<Safe>) {
    let watch = match Watch::new() {
        Ok(watch) => watch,

        Err(error) => {
            eprintln!("vde-secrets: the settings are not followed: {error}");
            return;
        }
    };

    while watch.wait().is_ok() {
        if let Ok(settings) = Settings::load() {
            settings.speak();
            settled(safe, &settings);
        }
    }
}

fn clears_what_was_taken_over(safe: &Mutex<Safe>) {
    let news = safe.lock().listens();

    while !safe.lock().has_taken_over_whether_it_asks() {
        if news.recv_blocking().is_err() {
            return;
        }
    }

    drop(news);

    let is_said = Settings::load().is_ok_and(|settings| !settings.keyring.asks);

    if is_said && let Err(error) = Settings::change(|settings| settings.keyring.asks = true) {
        eprintln!("vde-secrets: the settings still say that it does not ask: {error}");
    }
}

fn locks_after_a_rest(safe: &Mutex<Safe>) -> ! {
    const LOOKS_EVERY: Duration = Duration::from_secs(60);
    const LOOKS_AGAIN_AFTER: Duration = Duration::from_secs(1);

    loop {
        let pause = safe.lock().locks_within().unwrap_or(LOOKS_EVERY);

        thread::sleep(pause.clamp(LOOKS_AGAIN_AFTER, LOOKS_EVERY));

        let mut safe = safe.lock();

        let has_rested = safe.locks_within().is_some_and(|left| left.is_zero());
        let done = if has_rested && safe.is_open() {
            safe.closes()
        } else {
            safe.saves()
        };

        if let Err(error) = done {
            eprintln!("vde-secrets: {error}");
        }
    }
}
