use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::unix::fs::symlink,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{
    guarding::{
        HardeningTrouble,
        machine::{Root, SecureBoot},
        unit::{SKIPPED_BY, is_ours, level_of, written},
    },
    whole::{gone, held, made, settled, written_whole},
};

const SAID_IN: &str = "sys/kernel/security/lockdown";
const UNITS: &str = "etc/systemd/system";
const HUNG_IN: &str = "etc/systemd/system/sysinit.target.wants";
const NAME: &str = "vde-lockdown.service";
const LOWERED: &str = "run/vde/lockdown-lowered";

type Result<T> = std::result::Result<T, HardeningTrouble>;
type Tells = fn(&Path, Lockdown) -> io::Result<()>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub enum Lockdown {
    Off,
    Integrity,
    Confidentiality,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockedBy {
    CommandLine,
    Kernel,
    SecureBoot,
    SomethingElse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotHeld {
    Skipped,
    Failed(Lockdown),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockdownStance {
    pub now: Option<Lockdown>,
    pub after_a_restart: Option<Lockdown>,
    pub offered: Vec<Lockdown>,
    pub locked_by: Option<LockedBy>,
    pub not_held: Option<NotHeld>,
    pub not_ours: Option<PathBuf>,
    pub has_systemd: bool,
    pub is_changed: bool,
    pub unsigned_modules: Vec<String>,
    pub unsigned_graphics: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct LockdownUnit {
    root: PathBuf,
    tells: Tells,
}

#[derive(Debug, Default)]
struct Unit {
    text: Option<String>,
    is_hung: bool,
}

impl Lockdown {
    pub const ALL: [Self; 3] = [Self::Off, Self::Integrity, Self::Confidentiality];

    pub(super) const fn word(self) -> &'static str {
        match self {
            Self::Off => "none",
            Self::Integrity => "integrity",
            Self::Confidentiality => "confidentiality",
        }
    }

    pub(super) fn of_the_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|level| level.word() == word)
    }
}

impl Unit {
    fn level(&self) -> Option<Lockdown> {
        self.text.as_deref().and_then(level_of)
    }

    fn holds_from_the_start(&self) -> Lockdown {
        self.level()
            .filter(|_| self.is_hung)
            .unwrap_or(Lockdown::Off)
    }
}

impl LockdownUnit {
    pub const fn below(root: PathBuf) -> Self {
        Self {
            root,
            tells: tells_the_kernel,
        }
    }

    #[cfg(test)]
    pub fn told_by(self, tells: Tells) -> Self {
        Self {
            tells,
            root: self.root,
        }
    }

    pub fn is_there(&self) -> bool {
        self.unit().is_ok_and(|unit| unit.text.is_some())
    }

    pub fn stance(&self) -> LockdownStance {
        let machine = Root(&self.root);
        let now = machine.lockdown();
        let has_systemd = self.has_systemd();
        let (unit, not_ours) = match self.unit() {
            Ok(unit) => (unit, None),
            Err(file) => (Unit::default(), Some(file)),
        };

        let unsigned_modules = machine.unsigned_modules();
        let unsigned_graphics = machine
            .modules_that_draw()
            .into_iter()
            .filter(|module| unsigned_modules.contains(module))
            .collect();
        let held = now.unwrap_or(Lockdown::Off);
        let floor = self.floor(held, &unit);
        let not_held = unit.level().filter(|level| *level > held).map(|level| {
            if machine.is_told(SKIPPED_BY) {
                NotHeld::Skipped
            } else {
                NotHeld::Failed(level)
            }
        });

        let lowest = floor.map_or(Lockdown::Off, |(level, _)| level);
        let locked_by = floor.map(|(_, by)| by);
        let next = lowest.max(unit.holds_from_the_start());
        let is_known = not_held.is_none() && locked_by != Some(LockedBy::SomethingElse);
        let can_be_changed = now.is_some() && has_systemd && not_ours.is_none();

        LockdownStance {
            now,
            after_a_restart: Some(next).filter(|next| is_known && *next != held),
            offered: Lockdown::ALL
                .into_iter()
                .filter(|level| can_be_changed && *level >= lowest)
                .collect(),
            locked_by,
            not_held,
            not_ours,
            has_systemd,
            is_changed: unit.text.is_some(),
            unsigned_modules,
            unsigned_graphics,
        }
    }

    pub fn sets(&self, level: Lockdown) -> Result<()> {
        if level == Lockdown::Off {
            return self.takes_away();
        }

        let Some(now) = Root(&self.root).lockdown() else {
            return Err(HardeningTrouble::NoLockdown);
        };

        if !self.has_systemd() {
            return Err(HardeningTrouble::NoSystemd);
        }

        let _held = self.held()?;
        let before = self.ours()?;

        self.keeps_or_puts_back(Some(&written(level)), &before)?;

        if level > now {
            if (self.tells)(&self.root.join(SAID_IN), level).is_err() && !self.has_reached(level) {
                self.keeps(before.text.as_deref(), before.is_hung)
                    .map_err(not_kept)?;
                return Err(HardeningTrouble::NotTaken {
                    path: Path::new("/").join(SAID_IN).display().to_string(),
                });
            }
        } else if level < now {
            self.notes_what_was_lowered(&before, now);
        }

        Ok(())
    }

    pub fn is_given_back(&self) -> Result<()> {
        if self.is_there() {
            self.takes_away()
        } else {
            Ok(())
        }
    }

    fn takes_away(&self) -> Result<()> {
        let unit = self.ours()?;

        if unit.text.is_none() && !unit.is_hung {
            return Ok(());
        }

        let _held = self.held()?;
        let before = self.ours()?;

        self.keeps_or_puts_back(None, &before)?;

        if let Some(now) = Root(&self.root).lockdown() {
            self.notes_what_was_lowered(&before, now);
        }

        Ok(())
    }

    fn has_reached(&self, level: Lockdown) -> bool {
        Root(&self.root).lockdown().is_some_and(|now| now >= level)
    }

    fn notes_what_was_lowered(&self, before: &Unit, now: Lockdown) {
        let note = self.root.join(LOWERED);

        if now == Lockdown::Off || before.level().is_none_or(|level| level < now) {
            return;
        }

        let _ = note
            .parent()
            .map_or(Ok(()), made)
            .and_then(|()| File::create(&note).map(drop));
    }

    fn floor(&self, now: Lockdown, unit: &Unit) -> Option<(Lockdown, LockedBy)> {
        let machine = Root(&self.root);
        let is_booted_securely = machine.secure_boot() == SecureBoot::On;
        let built = machine.how_the_kernel_was_built();
        let is_built_with = |line: &str| {
            built
                .as_deref()
                .is_some_and(|built| built.lines().any(|said| said == line))
        };

        let secured = is_booted_securely
            && (is_built_with("CONFIG_LOCK_DOWN_IN_EFI_SECURE_BOOT=y")
                || is_built_with("CONFIG_LOCK_DOWN_IN_SECURE_BOOT=y"));
        let forced = if is_built_with("CONFIG_LOCK_DOWN_KERNEL_FORCE_CONFIDENTIALITY=y") {
            Some(Lockdown::Confidentiality)
        } else {
            is_built_with("CONFIG_LOCK_DOWN_KERNEL_FORCE_INTEGRITY=y")
                .then_some(Lockdown::Integrity)
        };

        let known = [
            secured.then_some((Lockdown::Integrity, LockedBy::SecureBoot)),
            forced.map(|level| (level, LockedBy::Kernel)),
            machine
                .lockdown_it_was_told()
                .map(|level| (level, LockedBy::CommandLine)),
        ]
        .into_iter()
        .flatten()
        .filter(|(level, _)| *level <= now)
        .max_by_key(|(level, _)| *level);

        let is_explained = now == Lockdown::Off
            || known.is_some_and(|(level, _)| level == now)
            || unit.level().is_some_and(|level| level >= now)
            || self.root.join(LOWERED).exists();

        if is_explained {
            return known;
        }

        let likely = if is_booted_securely && built.is_none() {
            LockedBy::SecureBoot
        } else {
            LockedBy::SomethingElse
        };

        Some((now, likely))
    }

    fn has_systemd(&self) -> bool {
        const SYSTEMD_RUNS: &str = "run/systemd/system";

        self.root.join(SYSTEMD_RUNS).is_dir()
    }

    fn ours(&self) -> Result<Unit> {
        self.unit()
            .map_err(|file| HardeningTrouble::NotOurs { file })
    }

    fn unit(&self) -> std::result::Result<Unit, PathBuf> {
        let is_missing = |error: &io::Error| error.kind() == io::ErrorKind::NotFound;
        let path = self.root.join(UNITS).join(NAME);

        let text = match fs::symlink_metadata(&path) {
            Ok(said) if said.is_file() => {
                let text = fs::read_to_string(&path).map_err(|_| unit_file())?;

                if !is_ours(&text) {
                    return Err(unit_file());
                }

                Some(text)
            }

            Err(error) if is_missing(&error) => None,
            _ => return Err(unit_file()),
        };
        let is_hung = match fs::read_link(self.hook()) {
            Ok(target) if target == unit_file() || target == Path::new("..").join(NAME) => true,
            Err(error) if is_missing(&error) => false,
            _ => return Err(Path::new("/").join(HUNG_IN).join(NAME)),
        };

        Ok(Unit { text, is_hung })
    }

    fn keeps_or_puts_back(&self, text: Option<&str>, before: &Unit) -> Result<()> {
        self.keeps(text, text.is_some()).map_err(|error| {
            let _ = self.keeps(before.text.as_deref(), before.is_hung);

            not_kept(error)
        })
    }

    fn keeps(&self, text: Option<&str>, is_hung: bool) -> io::Result<()> {
        if !is_hung {
            gone(&self.hook())?;
        }

        match text {
            Some(text) => written_whole(&self.root.join(UNITS).join(NAME), text)?,
            None => gone(&self.root.join(UNITS).join(NAME))?,
        }

        if is_hung && fs::read_link(self.hook()).is_err() {
            made(&self.root.join(HUNG_IN))?;
            symlink(unit_file(), self.hook())?;
        }

        settled(&self.root.join(HUNG_IN))?;
        settled(&self.root.join(UNITS))
    }

    fn held(&self) -> Result<File> {
        held(&self.root.join(UNITS)).map_err(not_kept)
    }

    fn hook(&self) -> PathBuf {
        self.root.join(HUNG_IN).join(NAME)
    }
}

pub fn tells_the_kernel(file: &Path, level: Lockdown) -> io::Result<()> {
    OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(file)?
        .write_all(format!("{}\n", level.word()).as_bytes())
}

fn not_kept(_: io::Error) -> HardeningTrouble {
    HardeningTrouble::NotKept { file: unit_file() }
}

fn unit_file() -> PathBuf {
    Path::new("/").join(UNITS).join(NAME)
}

#[cfg(test)]
mod tests;
