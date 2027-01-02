use std::{
    fs, io,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::Command,
};

use super::{Lockdown, LockdownUnit, LockedBy, NotHeld, tells_the_kernel};
use crate::{
    guarding::{
        Guards, Hardening, HardeningErrand, HardeningTrouble, serves, sysctl::Sysctl, unit::written,
    },
    scratch::Scratch,
};

const KERNEL: &str = "sys/kernel/security/lockdown";
const UNIT: &str = "etc/systemd/system/vde-lockdown.service";
const HOOK: &str = "etc/systemd/system/sysinit.target.wants/vde-lockdown.service";
const BUILT: &str = "boot/config-9.1-made-up";
const PTRACE: &str = "proc/sys/kernel/yama/ptrace_scope";

struct Computer {
    scratch: Scratch,
    guards: Guards,
}

fn said_as(level: Lockdown) -> String {
    let words = Lockdown::ALL.map(|known| {
        if known == level {
            format!("[{}]", known.word())
        } else {
            known.word().to_owned()
        }
    });

    format!("{}\n", words.join(" "))
}

fn only_raises(file: &Path, level: Lockdown) -> io::Result<()> {
    let now = Lockdown::ALL
        .into_iter()
        .find(|now| fs::read_to_string(file).unwrap() == said_as(*now))
        .unwrap();

    if level <= now {
        return Err(io::ErrorKind::PermissionDenied.into());
    }

    fs::write(file, said_as(level))
}

fn refuses(_: &Path, _: Lockdown) -> io::Result<()> {
    Err(io::ErrorKind::PermissionDenied.into())
}

impl Computer {
    fn with(name: &str, now: Lockdown) -> Self {
        let scratch = Scratch::new(&format!("lockdown-{name}"));
        let root = scratch.at(".");

        let computer = Self {
            guards: Guards {
                sysctl: Sysctl::below(root.clone()),
                lockdown: LockdownUnit::below(root).told_by(only_raises),
            },
            scratch,
        };

        computer.write(KERNEL, &said_as(now));
        computer.write("sys/kernel/security/lsm", "lockdown,capability,yama");
        computer.write("proc/cmdline", "quiet");
        computer.write("proc/sys/kernel/osrelease", "9.1-made-up");
        computer.write(
            BUILT,
            "CONFIG_LOCK_DOWN_KERNEL_FORCE_NONE=y\nCONFIG_LOCK_DOWN_IN_EFI_SECURE_BOOT=y\n",
        );
        fs::create_dir_all(computer.scratch.at("run/systemd/system")).unwrap();
        computer
    }

    fn write(&self, path: &str, said: &str) {
        let path = self.scratch.at(path);

        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, said).unwrap();
    }

    fn links(&self, path: &str, target: &str) {
        let path = self.scratch.at(path);

        fs::create_dir_all(path.parent().unwrap()).unwrap();
        symlink(target, path).unwrap();
    }

    fn sets(&self, level: Lockdown) -> Result<(), HardeningTrouble> {
        self.guards.does(HardeningErrand::Lockdown(level))
    }

    fn unit(&self) -> Option<String> {
        fs::read_to_string(self.scratch.at(UNIT)).ok()
    }

    fn is_hung(&self) -> bool {
        fs::read_link(self.scratch.at(HOOK)).is_ok_and(|to| to == Path::new("/").join(UNIT))
    }

    fn holds(&self) -> (Option<Lockdown>, Option<Lockdown>) {
        let stance = self.guards.lockdown();

        (stance.now, stance.after_a_restart)
    }

    fn restarts(&self) {
        let level = self
            .unit()
            .filter(|_| self.is_hung())
            .and_then(|text| super::level_of(&text))
            .unwrap_or(Lockdown::Off);

        self.write(KERNEL, &said_as(level));

        let _ = fs::remove_dir_all(self.scratch.at("run/vde"));
    }

    fn boots_securely(&self) {
        let path = "sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c";

        self.write(path, "\u{6}\0\0\0\u{1}");
    }
}

#[test]
fn each_level_holds_at_once_and_from_the_next_start_on() {
    for level in [Lockdown::Integrity, Lockdown::Confidentiality] {
        let computer = Computer::with(&format!("on-{}", level.word()), Lockdown::Off);
        let before = computer.guards.lockdown();

        assert_eq!(before.offered, Lockdown::ALL);
        assert!(!before.is_changed && !computer.guards.has_changes());

        computer.sets(level).unwrap();

        let stance = computer.guards.lockdown();
        let mode = fs::metadata(computer.scratch.at(UNIT))
            .unwrap()
            .permissions()
            .mode();

        assert_eq!(computer.unit(), Some(written(level)));
        assert!(computer.is_hung());
        assert_eq!(mode & 0o777, 0o644);
        assert_eq!((stance.now, stance.after_a_restart), (Some(level), None));
        assert_eq!((stance.locked_by, stance.not_held), (None, None));
        assert_eq!(stance.offered, Lockdown::ALL);
        assert!(stance.is_changed && computer.guards.has_changes());

        computer.restarts();

        assert_eq!(computer.holds(), (Some(level), None));
    }
}

#[test]
fn it_is_raised_at_once_and_lowered_from_the_next_start_on() {
    let computer = Computer::with("lowered", Lockdown::Off);

    computer.sets(Lockdown::Integrity).unwrap();
    computer.sets(Lockdown::Confidentiality).unwrap();

    assert_eq!(computer.holds(), (Some(Lockdown::Confidentiality), None));

    computer.sets(Lockdown::Integrity).unwrap();

    assert_eq!(computer.unit(), Some(written(Lockdown::Integrity)));
    assert_eq!(
        computer.holds(),
        (Some(Lockdown::Confidentiality), Some(Lockdown::Integrity))
    );

    computer.sets(Lockdown::Off).unwrap();

    let stance = computer.guards.lockdown();

    assert_eq!(computer.unit(), None);
    assert!(fs::symlink_metadata(computer.scratch.at(HOOK)).is_err());
    assert_eq!(
        (stance.now, stance.after_a_restart),
        (Some(Lockdown::Confidentiality), Some(Lockdown::Off))
    );
    assert_eq!((stance.locked_by, stance.is_changed), (None, false));
    assert_eq!(stance.offered, Lockdown::ALL);

    computer.restarts();

    assert_eq!(computer.holds(), (Some(Lockdown::Off), None));
}

#[test]
fn everything_given_back_takes_the_unit_away_with_the_values() {
    let computer = Computer::with("reset", Lockdown::Off);

    computer.write(PTRACE, "1");
    computer
        .guards
        .does(HardeningErrand::Set(Hardening::Tracing, 2))
        .unwrap();
    computer.sets(Lockdown::Integrity).unwrap();
    computer.guards.does(HardeningErrand::ResetAll).unwrap();

    assert_eq!(computer.unit(), None);
    assert!(!computer.is_hung() && !computer.guards.has_changes());
    assert_eq!(
        computer.holds(),
        (Some(Lockdown::Integrity), Some(Lockdown::Off))
    );
    assert_eq!(
        fs::read_to_string(computer.scratch.at(PTRACE)).unwrap(),
        "1\n"
    );
}

#[test]
fn a_unit_of_that_name_that_vde_did_not_write_stays_as_it_is() {
    const THEIRS: &str = "[Service]\nExecStart=/usr/bin/true\n";

    let computer = Computer::with("not-ours", Lockdown::Off);
    let file = PathBuf::from("/").join(UNIT);

    computer.write(UNIT, THEIRS);

    for level in Lockdown::ALL {
        assert_eq!(
            computer.sets(level),
            Err(HardeningTrouble::NotOurs { file: file.clone() })
        );
    }

    computer.guards.does(HardeningErrand::ResetAll).unwrap();

    let stance = computer.guards.lockdown();

    assert_eq!(computer.unit().as_deref(), Some(THEIRS));
    assert_eq!(computer.holds().0, Some(Lockdown::Off));
    assert_eq!(stance.not_ours, Some(file));
    assert!(stance.offered.is_empty() && !stance.is_changed);
}

#[test]
fn a_unit_switched_off_or_hung_in_by_the_administrator_stays_as_it_is() {
    for (name, path, target) in [
        ("masked", UNIT, "/dev/null"),
        ("hung", HOOK, "/usr/lib/systemd/system/vde-lockdown.service"),
    ] {
        let computer = Computer::with(name, Lockdown::Off);
        let file = PathBuf::from("/").join(path);

        computer.links(path, target);

        for level in [Lockdown::Integrity, Lockdown::Off] {
            assert_eq!(
                computer.sets(level),
                Err(HardeningTrouble::NotOurs { file: file.clone() })
            );
        }

        assert_eq!(
            fs::read_link(computer.scratch.at(path)).unwrap(),
            Path::new(target)
        );
    }
}

#[test]
fn what_the_kernel_refuses_puts_the_unit_back() {
    let mut computer = Computer::with("refused", Lockdown::Off);
    let not_taken = || {
        Err(HardeningTrouble::NotTaken {
            path: PathBuf::from("/").join(KERNEL).display().to_string(),
        })
    };

    computer.guards.lockdown = computer.guards.lockdown.clone().told_by(refuses);

    assert_eq!(computer.sets(Lockdown::Integrity), not_taken());
    assert_eq!(computer.unit(), None);
    assert!(fs::symlink_metadata(computer.scratch.at(HOOK)).is_err());

    computer.guards.lockdown = computer.guards.lockdown.clone().told_by(only_raises);
    computer.sets(Lockdown::Integrity).unwrap();
    computer.guards.lockdown = computer.guards.lockdown.clone().told_by(refuses);

    assert_eq!(computer.sets(Lockdown::Confidentiality), not_taken());
    assert_eq!(computer.unit(), Some(written(Lockdown::Integrity)));
    assert!(computer.is_hung());
    assert_eq!(computer.holds(), (Some(Lockdown::Integrity), None));
}

#[test]
fn what_cannot_be_hung_in_is_not_kept_and_the_kernel_is_not_told() {
    let computer = Computer::with("not-hung", Lockdown::Off);

    computer.write("etc/systemd/system/sysinit.target.wants", "a file");

    assert!(computer.sets(Lockdown::Integrity).is_err());
    assert_eq!(computer.unit(), None);
    assert_eq!(computer.guards.lockdown().now, Some(Lockdown::Off));
}

#[test]
fn a_kernel_without_lockdown_or_with_it_left_out_is_told_so() {
    let gone = Computer::with("no-lockdown", Lockdown::Off);
    let left_out = Computer::with("left-out", Lockdown::Off);

    fs::remove_file(gone.scratch.at(KERNEL)).unwrap();
    left_out.write("sys/kernel/security/lsm", "capability,yama");

    for computer in [gone, left_out] {
        let stance = computer.guards.lockdown();

        assert_eq!(stance.now, None);
        assert!(stance.offered.is_empty());
        assert_eq!(
            computer.sets(Lockdown::Integrity),
            Err(HardeningTrouble::NoLockdown)
        );
        assert_eq!(computer.unit(), None);
    }
}

#[test]
fn a_computer_without_systemd_is_told_so_and_left_alone() {
    let computer = Computer::with("no-systemd", Lockdown::Off);

    fs::remove_dir_all(computer.scratch.at("run/systemd")).unwrap();

    let stance = computer.guards.lockdown();

    assert!(!stance.has_systemd && stance.offered.is_empty());
    assert_eq!(
        computer.sets(Lockdown::Confidentiality),
        Err(HardeningTrouble::NoSystemd)
    );
    assert_eq!(computer.sets(Lockdown::Off), Ok(()));
    assert!(!computer.scratch.at("etc").exists());
    assert_eq!(computer.holds().0, Some(Lockdown::Off));
}

#[test]
fn what_the_command_line_sets_is_named_and_nothing_below_it_is_offered() {
    let computer = Computer::with("told", Lockdown::Integrity);

    computer.write(
        "proc/cmdline",
        "quiet lockdown=integrity -- lockdown=confidentiality",
    );

    let stance = computer.guards.lockdown();

    assert_eq!(stance.locked_by, Some(LockedBy::CommandLine));
    assert_eq!(stance.after_a_restart, None);
    assert_eq!(
        stance.offered,
        [Lockdown::Integrity, Lockdown::Confidentiality]
    );

    computer.sets(Lockdown::Confidentiality).unwrap();
    computer.sets(Lockdown::Off).unwrap();

    assert_eq!(
        computer.holds(),
        (Some(Lockdown::Confidentiality), Some(Lockdown::Integrity))
    );

    computer.write(KERNEL, &said_as(Lockdown::Confidentiality));
    computer.write(
        "proc/cmdline",
        "lockdown=integrity lockdown=confidentiality",
    );

    assert_eq!(
        computer.guards.lockdown().offered,
        [Lockdown::Confidentiality]
    );
}

#[test]
fn what_the_kernel_secure_boot_or_something_else_sets_is_named() {
    let built = Computer::with("built", Lockdown::Confidentiality);
    let secured = Computer::with("secured", Lockdown::Integrity);
    let unknown = Computer::with("unknown", Lockdown::Integrity);
    let likely = Computer::with("likely", Lockdown::Integrity);

    built.write(BUILT, "CONFIG_LOCK_DOWN_KERNEL_FORCE_CONFIDENTIALITY=y\n");
    secured.boots_securely();
    likely.boots_securely();
    fs::remove_file(likely.scratch.at(BUILT)).unwrap();

    for (computer, by) in [
        (built, LockedBy::Kernel),
        (secured, LockedBy::SecureBoot),
        (unknown, LockedBy::SomethingElse),
        (likely, LockedBy::SecureBoot),
    ] {
        let stance = computer.guards.lockdown();

        assert_eq!(stance.locked_by, Some(by));
        assert_eq!(stance.after_a_restart, None);
        assert!(!stance.offered.contains(&Lockdown::Off), "{by:?}");
    }
}

#[test]
fn a_unit_that_did_not_take_hold_or_was_skipped_is_told_apart() {
    let computer = Computer::with("not-held", Lockdown::Off);

    computer.sets(Lockdown::Integrity).unwrap();
    computer.write(KERNEL, &said_as(Lockdown::Off));

    let stance = computer.guards.lockdown();

    assert_eq!(stance.not_held, Some(NotHeld::Failed(Lockdown::Integrity)));
    assert_eq!(stance.after_a_restart, None);

    computer.write("proc/cmdline", "quiet vde.lockdown=off");

    assert_eq!(computer.guards.lockdown().not_held, Some(NotHeld::Skipped));

    computer.sets(Lockdown::Integrity).unwrap();

    assert_eq!(computer.guards.lockdown().not_held, None);
}

#[test]
fn a_unit_the_administrator_took_out_of_the_start_is_hung_in_again_when_chosen() {
    let computer = Computer::with("unhung", Lockdown::Off);

    computer.sets(Lockdown::Integrity).unwrap();
    fs::remove_file(computer.scratch.at(HOOK)).unwrap();

    assert_eq!(
        computer.holds(),
        (Some(Lockdown::Integrity), Some(Lockdown::Off))
    );

    computer.sets(Lockdown::Integrity).unwrap();

    assert!(computer.is_hung());
    assert_eq!(computer.holds(), (Some(Lockdown::Integrity), None));
}

#[test]
fn modules_without_a_trusted_signature_are_named_and_those_that_draw_apart() {
    let computer = Computer::with("modules", Lockdown::Off);

    for (module, taint) in [
        ("nvidia", "POE\n"),
        ("v4l2loopback", "OE\n"),
        ("signed_from_elsewhere", "O\n"),
        ("btrfs", "\n"),
    ] {
        computer.write(&format!("sys/module/{module}/taint"), taint);
    }

    fs::create_dir_all(computer.scratch.at("sys/module/built_in")).unwrap();
    computer.write("sys/bus/pci/devices/0000:01:00.0/class", "0x030000\n");
    computer.links(
        "sys/bus/pci/devices/0000:01:00.0/driver/module",
        "../../../../module/nvidia",
    );
    computer.write("sys/bus/pci/devices/0000:02:00.0/class", "0x040300\n");
    computer.links(
        "sys/bus/pci/devices/0000:02:00.0/driver/module",
        "../../../../module/v4l2loopback",
    );
    computer.links(
        "sys/class/drm/card0/device/driver/module",
        "../../../../module/btrfs",
    );

    let stance = computer.guards.lockdown();

    assert_eq!(stance.unsigned_modules, ["nvidia", "v4l2loopback"]);
    assert_eq!(stance.unsigned_graphics, ["nvidia"]);
}

#[test]
fn a_level_nobody_knows_is_refused_by_the_helper() {
    let computer = Computer::with("unknown-level", Lockdown::Off);
    let asked = |errand: &[u8]| {
        let length = (errand.len() as u64).to_le_bytes();

        [&length[..], errand].concat()
    };
    let known = postcard::to_stdvec(&HardeningErrand::Lockdown(Lockdown::Confidentiality)).unwrap();
    let mut unknown = known.clone();

    *unknown.last_mut().unwrap() += 1;

    assert!(serves(&computer.guards, &*asked(&unknown), io::sink()).is_err());
    assert_eq!(computer.unit(), None);
    assert_eq!(computer.holds(), (Some(Lockdown::Off), None));

    serves(&computer.guards, &*asked(&known), io::sink()).unwrap();

    assert_eq!(computer.holds().0, Some(Lockdown::Confidentiality));
}

#[test]
fn the_kernel_is_told_the_bare_word() {
    let scratch = Scratch::new("lockdown-word");
    let file = scratch.at("lockdown");

    fs::write(&file, said_as(Lockdown::Off)).unwrap();
    tells_the_kernel(&file, Lockdown::Integrity).unwrap();

    assert_eq!(fs::read_to_string(&file).unwrap(), "integrity\n");
    assert!(tells_the_kernel(&scratch.at("nowhere"), Lockdown::Integrity).is_err());
    assert!(!scratch.at("nowhere").exists());
}

#[test]
fn systemd_takes_the_unit() {
    for level in [Lockdown::Integrity, Lockdown::Confidentiality] {
        let scratch = Scratch::new(&format!("lockdown-verified-{}", level.word()));
        let file = scratch.at("vde-lockdown.service");

        fs::write(&file, written(level)).unwrap();

        let told = Command::new("systemd-analyze")
            .args(["verify", "--man=no"])
            .arg(&file)
            .output();
        let told = match told {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                eprintln!("skipped: systemd-analyze is not on this computer");
                return;
            }

            told => told.unwrap(),
        };
        let complaints = String::from_utf8_lossy(&told.stderr);

        assert!(
            told.status.success() && !complaints.contains("vde-lockdown"),
            "{complaints}"
        );
    }
}
