use std::{
    fs, io,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
};

use super::{Guards, Hardening, HardeningErrand, HardeningTrouble, serves};
use crate::{
    helper::{hear_secret, say_secret},
    scratch::Scratch,
};

const OWN: &str = "etc/sysctl.d/90-vde.conf";
const PTRACE: &str = "proc/sys/kernel/yama/ptrace_scope";
const INTERFACES: [&str; 5] = ["all", "default", "lo", "eth0", "wlan0.1"];

struct Computer {
    scratch: Scratch,
    guards: Guards,
}

impl Computer {
    fn with(name: &str, files: &[(&str, &str)]) -> Self {
        let scratch = Scratch::new(&format!("sysctl-{name}"));
        let computer = Self {
            guards: Guards::below(scratch.at(".")),
            scratch,
        };

        for (path, said) in files {
            computer.write(path, said);
        }

        computer
    }

    fn write(&self, path: &str, said: &str) {
        let path = self.scratch.at(path);

        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, said).unwrap();
    }

    fn of_interfaces(&self, family: &str, name: &str, values: [&str; 5]) {
        for (interface, value) in INTERFACES.iter().zip(values) {
            self.write(
                &format!("proc/sys/net/{family}/conf/{interface}/{name}"),
                &format!("{value}\n"),
            );
        }
    }

    fn says(&self, path: &str) -> String {
        fs::read_to_string(self.scratch.at(path))
            .unwrap()
            .trim()
            .to_owned()
    }

    fn of_each_interface(&self, family: &str, name: &str) -> [String; 5] {
        INTERFACES
            .map(|interface| self.says(&format!("proc/sys/net/{family}/conf/{interface}/{name}")))
    }

    fn sets(&self, hardening: Hardening, value: i64) -> Result<(), HardeningTrouble> {
        self.guards.does(HardeningErrand::Set(hardening, value))
    }
}

#[test]
fn a_value_holds_at_once_and_after_a_restart_and_is_given_back_as_it_was() {
    let computer = Computer::with("once", &[(PTRACE, "1\n")]);

    computer.sets(Hardening::Tracing, 2).unwrap();

    assert_eq!(computer.says(PTRACE), "2");
    assert!(
        computer
            .says(OWN)
            .ends_with("\nkernel.yama.ptrace_scope = 2")
    );
    assert!(computer.guards.has_changes());

    let mode = fs::metadata(computer.scratch.at(OWN))
        .unwrap()
        .permissions()
        .mode();

    assert_eq!(mode & 0o777, 0o644);

    computer.sets(Hardening::Tracing, 0).unwrap();

    let stance = computer.guards.stance(Hardening::Tracing).unwrap();

    assert_eq!((stance.now, stance.after_a_restart), (Some(0), None));
    assert!(stance.is_changed);

    computer
        .guards
        .does(HardeningErrand::Reset(Hardening::Tracing))
        .unwrap();

    assert_eq!(computer.says(PTRACE), "1");
    assert!(!computer.scratch.at(OWN).exists());
}

#[test]
fn everything_is_given_back_as_the_distribution_says_or_as_it_was() {
    let computer = Computer::with(
        "all",
        &[
            (PTRACE, "1"),
            ("proc/sys/kernel/sysrq", "438"),
            ("proc/sys/kernel/dmesg_restrict", "1"),
            ("usr/lib/sysctl.d/50-default.conf", "kernel.sysrq = 16\n"),
        ],
    );

    computer.sets(Hardening::Tracing, 0).unwrap();
    computer.sets(Hardening::SysRq, 0).unwrap();
    computer.sets(Hardening::KernelMessages, 0).unwrap();
    computer.guards.does(HardeningErrand::ResetAll).unwrap();

    assert_eq!(computer.says(PTRACE), "1");
    assert_eq!(computer.says("proc/sys/kernel/sysrq"), "16");
    assert_eq!(computer.says("proc/sys/kernel/dmesg_restrict"), "1");
    assert!(!computer.guards.has_changes());
}

#[test]
fn one_value_given_back_leaves_the_others() {
    let computer = Computer::with(
        "one",
        &[(PTRACE, "1"), ("proc/sys/kernel/kptr_restrict", "0")],
    );

    computer.sets(Hardening::Tracing, 2).unwrap();
    computer.sets(Hardening::KernelAddresses, 2).unwrap();
    computer
        .guards
        .does(HardeningErrand::Reset(Hardening::KernelAddresses))
        .unwrap();

    assert_eq!(computer.says("proc/sys/kernel/kptr_restrict"), "0");
    assert_eq!(computer.says(PTRACE), "2");
    assert!(!computer.says(OWN).contains("kptr_restrict"));

    computer.guards.does(HardeningErrand::ResetAll).unwrap();

    assert_eq!(computer.says(PTRACE), "1");
}

#[test]
fn a_later_file_of_the_administrator_wins_and_is_named_and_left_alone() {
    const THEIRS: &str = "etc/sysctl.d/ptrace.conf";

    let computer = Computer::with(
        "theirs",
        &[
            (PTRACE, "3"),
            (THEIRS, "kernel/yama/ptrace_scope=2\n"),
            (
                "usr/lib/sysctl.d/ptrace.conf",
                "kernel.yama.ptrace_scope=0\n",
            ),
        ],
    );
    let file = PathBuf::from("/").join(THEIRS);
    let stance = computer.guards.stance(Hardening::Tracing).unwrap();

    assert_eq!(stance.set_by, Some(file.clone()));
    assert_eq!(
        (stance.now, stance.after_a_restart),
        (Some(3), Some(2)),
        "{stance:?}"
    );
    assert!(stance.holds_until_a_restart);
    assert_eq!(
        computer.sets(Hardening::Tracing, 1),
        Err(HardeningTrouble::SetElsewhere { file })
    );
    assert!(!computer.scratch.at(OWN).exists());
    assert_eq!(computer.says(PTRACE), "3");
}

#[test]
fn a_file_of_that_name_that_vde_did_not_write_stays_as_it_is() {
    let theirs = "kernel.yama.ptrace_scope = 1";
    let computer = Computer::with("not-ours", &[(PTRACE, "1"), (OWN, theirs)]);
    let file = PathBuf::from("/").join(OWN);

    for errand in [
        HardeningErrand::Set(Hardening::Tracing, 2),
        HardeningErrand::ResetAll,
    ] {
        assert_eq!(
            computer.guards.does(errand),
            Err(HardeningTrouble::NotOurs { file: file.clone() })
        );
    }

    assert_eq!(computer.says(OWN), theirs);
    assert_eq!(
        computer.guards.stance(Hardening::Tracing).unwrap().set_by,
        Some(file)
    );
}

#[test]
fn a_file_switched_off_by_the_administrator_says_nothing() {
    let computer = Computer::with(
        "masked",
        &[
            (PTRACE, "1"),
            (
                "usr/lib/sysctl.d/99-late.conf",
                "kernel.yama.ptrace_scope = 0\n",
            ),
        ],
    );

    fs::create_dir_all(computer.scratch.at("etc/sysctl.d")).unwrap();
    symlink(
        "/dev/null",
        computer.scratch.at("etc/sysctl.d/99-late.conf"),
    )
    .unwrap();

    assert_eq!(
        computer.guards.stance(Hardening::Tracing).unwrap().set_by,
        None
    );
}

#[test]
fn only_known_values_of_what_the_kernel_has_are_taken() {
    let computer = Computer::with("unknown", &[(PTRACE, "1")]);

    for value in [-1, 3, 7] {
        assert_eq!(
            computer.sets(Hardening::Tracing, value),
            Err(HardeningTrouble::NotKnown {
                hardening: Hardening::Tracing,
                value
            })
        );
    }

    assert_eq!(
        computer.sets(Hardening::UserNamespaces, 0),
        Err(HardeningTrouble::NotSupported {
            hardening: Hardening::UserNamespaces
        })
    );
    assert_eq!(computer.guards.stance(Hardening::UserNamespaces), None);
    assert!(!computer.guards.has_changes());
}

#[test]
fn what_the_kernel_holds_until_a_restart_is_given_back_after_it() {
    const KEXEC: &str = "proc/sys/kernel/kexec_load_disabled";

    let computer = Computer::with("until", &[(KEXEC, "0")]);

    computer.sets(Hardening::Kexec, 1).unwrap();

    assert_eq!(computer.says(KEXEC), "1");

    computer.sets(Hardening::Kexec, 0).unwrap();

    let stance = computer.guards.stance(Hardening::Kexec).unwrap();

    assert_eq!((stance.now, stance.after_a_restart), (Some(1), Some(0)));
    assert!(stance.holds_until_a_restart);

    computer.guards.does(HardeningErrand::ResetAll).unwrap();

    assert_eq!(computer.says(KEXEC), "1");
    assert!(!computer.guards.has_changes());
}

#[test]
fn each_network_gets_the_value_and_its_own_back_and_the_weakest_counts() {
    let computer = Computer::with(
        "network",
        &[(
            "usr/lib/sysctl.d/50-default.conf",
            "net.ipv4.conf.default.rp_filter = 2\nnet.ipv4.conf.*.rp_filter = 2\n\
             -net.ipv4.conf.all.rp_filter\n",
        )],
    );
    let before = ["0", "2", "2", "2", "0"];

    computer.of_interfaces("ipv4", "rp_filter", before);

    let now = || computer.guards.stance(Hardening::ReversePath).unwrap().now;

    assert_eq!(now(), Some(0));

    computer.sets(Hardening::ReversePath, 1).unwrap();

    assert_eq!(computer.of_each_interface("ipv4", "rp_filter"), ["1"; 5]);
    assert_eq!(now(), Some(1));
    assert!(
        computer
            .says(OWN)
            .ends_with("net.ipv4.conf.*.rp_filter = 1")
    );

    computer.guards.does(HardeningErrand::ResetAll).unwrap();

    assert_eq!(
        computer.of_each_interface("ipv4", "rp_filter"),
        ["0", "2", "2", "2", "2"]
    );
}

#[test]
fn a_network_that_came_later_gets_what_new_ones_had() {
    let computer = Computer::with("later", &[]);
    let of_the_new = "proc/sys/net/ipv6/conf/tun0/accept_redirects";

    computer.of_interfaces("ipv6", "accept_redirects", ["1", "1", "1", "0", "1"]);

    assert_eq!(
        computer.guards.stance(Hardening::Redirects).unwrap().now,
        Some(1)
    );

    computer.sets(Hardening::Redirects, 0).unwrap();
    computer.write(of_the_new, "0");
    computer.guards.does(HardeningErrand::ResetAll).unwrap();

    assert_eq!(
        computer.of_each_interface("ipv6", "accept_redirects"),
        ["1", "1", "1", "0", "1"]
    );
    assert_eq!(computer.says(of_the_new), "1");
}

#[test]
fn what_the_kernel_does_not_take_is_not_kept_either() {
    const SYMLINKS: &str = "proc/sys/fs/protected_symlinks";

    let computer = Computer::with("refused", &[("proc/sys/fs/protected_hardlinks", "0")]);
    let refuses = computer.scratch.at(SYMLINKS);

    computer.write(SYMLINKS, "0");
    fs::set_permissions(&refuses, fs::Permissions::from_mode(0o444)).unwrap();

    assert_eq!(
        computer.sets(Hardening::Links, 1),
        Err(HardeningTrouble::NotTaken {
            path: "fs/protected_symlinks".to_owned()
        })
    );
    assert_eq!(computer.says("proc/sys/fs/protected_hardlinks"), "0");
    assert!(!computer.scratch.at(OWN).exists());
}

#[test]
fn perf_for_administrators_alone_is_offered_only_where_the_kernel_knows_it() {
    const PERF: &str = "proc/sys/kernel/perf_event_paranoid";

    let usual = Computer::with("perf", &[(PERF, "2")]);
    let of_debian = Computer::with("perf-debian", &[(PERF, "3")]);
    let offered = |computer: &Computer| {
        computer
            .guards
            .stance(Hardening::Performance)
            .unwrap()
            .offered
    };

    assert_eq!(offered(&usual), [1, 2]);
    assert_eq!(offered(&of_debian), [1, 2, 3]);

    of_debian.sets(Hardening::Performance, 1).unwrap();

    assert_eq!(offered(&of_debian), [1, 2, 3]);
}

#[test]
fn an_errand_goes_over_the_pipe_and_what_came_of_it_comes_back() {
    let computer = Computer::with("pipe", &[(PTRACE, "1")]);
    let (mut asked, mut asks) = io::pipe().unwrap();
    let (mut heard, tells) = io::pipe().unwrap();

    for (value, expected) in [
        (2, Ok(())),
        (
            9,
            Err(HardeningTrouble::NotKnown {
                hardening: Hardening::Tracing,
                value: 9,
            }),
        ),
    ] {
        say_secret(&mut asks, &HardeningErrand::Set(Hardening::Tracing, value)).unwrap();
        serves(&computer.guards, &mut asked, &tells).unwrap();

        assert_eq!(
            hear_secret::<Result<(), HardeningTrouble>>(&mut heard).unwrap(),
            expected
        );
    }

    assert_eq!(computer.says(PTRACE), "2");
    assert!(Path::new(&computer.scratch.at(OWN)).is_file());
}
