mod askers;
mod door;
mod error;
mod handed;
mod host;
mod notice;
mod paths;
mod portal;
mod questions;
mod safe;
mod service;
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
    vde_core::outcome("vde-secrets", done())
}

fn done() -> Result<()> {
    vde_config::speak();

    if let Err(errno) = set_dumpable_behavior(DumpableBehavior::NotDumpable) {
        eprintln!("vde-secrets: other programs may look into it: {errno}");
    }

    let safe = Safe::at(kept_at()).map_err(|source| Error::NoVault { source })?;
    let safe = Arc::new(Mutex::new(safe));
    let news = safe.lock().listens();
    let host = Arc::new(Host::new(Arc::clone(&safe), Arc::new(Windows)));

    settled(&safe, &Settings::load().unwrap_or_default());
    door::attended(&vde_vault::door(), Arc::clone(&safe), || {
        LOCKS_WITH_THE_SCREEN.load(Ordering::Acquire)
    })?;

    handed::opens_with_the_login(&safe);

    let bus = block_on(service::offered(Builder::session(), host, news))?;

    block_on(service::takes_its_names(&bus));

    let watched = Arc::clone(&safe);

    thread::spawn(move || follows_the_settings(&watched));
    locks_after_a_rest(&safe)
}

fn kept_at() -> PathBuf {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .unwrap_or_else(|| {
            std::env::home_dir()
                .unwrap_or_default()
                .join(".local/share")
        });

    data.join("vde").join("secrets")
}

fn settled(safe: &Mutex<Safe>, settings: &Settings) {
    let mut safe = safe.lock();

    LOCKS_WITH_THE_SCREEN.store(settings.keyring.locks_with_the_screen, Ordering::Release);
    safe.asks = settings.keyring.asks;
    safe.rests_for = match settings.keyring.locks_after {
        0 => None,
        minutes => Some(Duration::from_secs(u64::from(minutes) * 60)),
    };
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

fn locks_after_a_rest(safe: &Mutex<Safe>) -> ! {
    const LOOKS_EVERY: Duration = Duration::from_secs(60);

    loop {
        thread::sleep(LOOKS_EVERY);

        let mut safe = safe.lock();

        let has_rested = safe
            .rests_for
            .is_some_and(|rests_for| safe.has_rested_for() >= rests_for);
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
