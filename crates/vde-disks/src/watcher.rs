use std::{
    collections::HashMap,
    sync::mpsc::channel,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use vde_drives::{Disk, Drives, Health, Readings, Told, Verdict};
use vde_programs::own_icons;
use vde_status::{Heeded, Tidings};

use crate::{
    history::{History, Worse},
    words,
};

pub const WATCHES: &str = "--watches";

#[derive(Clone, Copy, Debug)]
struct LookedAt {
    when: Instant,
    verdict: Verdict,
    bad_sectors: u64,
}

#[derive(Debug, Default)]
struct Watcher(HashMap<String, LookedAt>);

impl Watcher {
    fn is_due(&mut self, disk: &Disk, now: Instant) -> bool {
        const EVERY: Duration = Duration::from_secs(6 * 60 * 60);

        let Some(&Health {
            verdict,
            bad_sectors,
            looked_at,
            ..
        }) = disk.health.as_ref()
        else {
            return false;
        };

        let has_rested = self.0.get(disk.id()).is_none_or(|before| {
            now.saturating_duration_since(before.when) >= EVERY
                || (before.verdict, before.bad_sectors) != (verdict, bad_sectors)
        });
        let is_due = looked_at > 0 && has_rested;

        if is_due {
            self.0.insert(
                disk.id().to_owned(),
                LookedAt {
                    when: now,
                    verdict,
                    bad_sectors,
                },
            );
        }

        is_due
    }
}

pub fn watches() {
    const UNTIL_THE_DESKTOP_IS_THERE: Duration = Duration::from_secs(120);

    thread::sleep(UNTIL_THE_DESKTOP_IS_THERE);

    let (tells, told) = channel();
    let drives = Drives::watched(move |told| tells.send(told).is_ok());
    let mut watcher = Watcher::default();

    for told in told {
        match told {
            Told::All { disks, .. } => {
                for disk in &disks {
                    if watcher.is_due(disk, Instant::now()) {
                        drives.reads_the_health_of(disk);
                    }
                }
            }

            Told::Readings(disk, Ok(readings)) => remembers(&disk, &readings),
            Told::Readings(_, Err(error)) => eprintln!("vde-disks: {error}"),
            Told::Can(_) | Told::Done(..) | Told::Lost => {}
        }
    }
}

fn remembers(disk: &Disk, readings: &Readings) {
    let mut history = History::read();

    let worse = history.learns(disk, readings, today());

    if let Err(error) = history.is_kept() {
        eprintln!("vde-disks: the numbers of a drive are not kept: {error}");
        return;
    }

    if let Some(worse) = worse {
        notice_of(disk, worse).told_once_somebody_shows_it(own_icons::DISKS, |heeded| {
            if let Heeded::Pressed { token } = heeded {
                opens_the_window(token);
            }
        });
    }
}

pub fn notice_of(disk: &Disk, worse: Worse) -> Tidings {
    let (title, body) = match worse {
        Worse::IsFailing => (
            words::told_is_failing(&disk.name),
            words::is_failing_about(),
        ),
        Worse::HasErrors => (
            words::told_has_errors(&disk.name),
            words::told_has_errors_about(),
        ),
        Worse::IsWorn => (words::told_is_worn(&disk.name), words::is_worn_about()),
    };

    Tidings {
        program: words::disks().to_owned(),
        icon: own_icons::DISKS.to_owned(),
        does: words::show_the_drive().to_owned(),
        is_urgent: worse == Worse::IsFailing,
        body: body.to_owned(),
        title,
    }
}

fn opens_the_window(token: Option<String>) {
    let Some(own) = vde_programs::own(own_icons::DISKS) else {
        return;
    };
    let environment: Vec<(&str, String)> = token
        .into_iter()
        .map(|token| ("XDG_ACTIVATION_TOKEN", token))
        .collect();

    if let Err(error) = vde_programs::start(&own, &environment) {
        eprintln!("vde-disks: {error}");
    }
}

fn today() -> u64 {
    const A_DAY: u64 = 24 * 60 * 60;

    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        / A_DAY
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Watcher, notice_of};
    use crate::{
        history::Worse,
        tests::{disk, seen},
    };

    #[test]
    fn a_drive_is_read_now_and_then_and_at_once_when_it_says_something_else() {
        let now = Instant::now();
        let mut watcher = Watcher::default();
        let mut drive = disk("Norden");

        assert!(watcher.is_due(&drive, now));
        assert!(!watcher.is_due(&drive, now + Duration::from_secs(600)));

        drive.health.as_mut().unwrap().bad_sectors = 1;

        assert!(watcher.is_due(&drive, now + Duration::from_secs(700)));
        assert!(!watcher.is_due(&drive, now + Duration::from_secs(800)));
        assert!(watcher.is_due(&drive, now + Duration::from_secs(7 * 60 * 60)));

        drive.health.as_mut().unwrap().looked_at = 0;
        drive.health.as_mut().unwrap().bad_sectors = 2;

        assert!(!watcher.is_due(&drive, now + Duration::from_secs(8 * 60 * 60)));
        assert!(!watcher.is_due(&seen().disks[2], now));
    }

    #[test]
    fn a_notice_names_the_drive_and_only_a_failing_one_is_urgent() {
        let drive = disk("Norden");
        let failing = notice_of(&drive, Worse::IsFailing);

        assert_eq!(failing.title, "“Norden M2 1 TB” is failing");
        assert!(failing.is_urgent);
        assert!(!notice_of(&drive, Worse::HasErrors).is_urgent);
        assert!(!notice_of(&drive, Worse::IsWorn).is_urgent);
    }
}
