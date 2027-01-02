use std::{collections::BTreeMap, path::PathBuf, time::Duration};

use vde_config::Settings;
use vde_toolkit::{Desk, Drops, Element, Setting, widgets::Question};
use vde_work::{
    Guards, Hardening, HardeningErrand, HardeningTrouble, Iommu, Lockdown, LockdownStance,
    LockedBy, Machine, NotHeld, SecureBoot, Stance, Standing, Weakness,
};

use super::{Asked, Found, SystemSecurity, fill, locking, question_before, said};
use crate::{
    Message,
    sheet::{Body, Row, Sheet},
    words,
};

fn stance(now: i64, offered: &[i64]) -> Stance {
    Stance {
        now: Some(now),
        after_a_restart: None,
        offered: offered.to_vec(),
        set_by: None,
        is_changed: false,
        holds_until_a_restart: false,
    }
}

pub fn locked(now: Lockdown) -> LockdownStance {
    LockdownStance {
        now: Some(now),
        after_a_restart: None,
        offered: Lockdown::ALL.to_vec(),
        locked_by: None,
        not_held: None,
        not_ours: None,
        has_systemd: true,
        is_changed: now != Lockdown::Off,
        unsigned_modules: Vec::new(),
        unsigned_graphics: Vec::new(),
    }
}

pub fn without_signatures(now: Lockdown, graphics: &[&str]) -> LockdownStance {
    let modules = ["vboxdrv", "vboxnetflt", "v4l2loopback"];
    let owned = |names: &[&str]| names.iter().map(|&name| name.to_owned()).collect();

    LockdownStance {
        unsigned_modules: owned(&[graphics, &modules].concat()),
        unsigned_graphics: owned(graphics),
        ..locked(now)
    }
}

pub fn found() -> Found {
    let usual: [(Hardening, i64); 14] = [
        (Hardening::Tracing, 1),
        (Hardening::UserNamespaces, 1),
        (Hardening::Performance, 2),
        (Hardening::Bpf, 2),
        (Hardening::CoreDumps, 2),
        (Hardening::KernelAddresses, 0),
        (Hardening::KernelMessages, 1),
        (Hardening::Kexec, 0),
        (Hardening::SysRq, 176),
        (Hardening::Links, 1),
        (Hardening::SharedFiles, 1),
        (Hardening::Redirects, 1),
        (Hardening::SourceRoutes, 0),
        (Hardening::ReversePath, 2),
    ];
    let weakness = |name: &str, said: &str, standing| Weakness {
        name: name.to_owned(),
        said: said.to_owned(),
        standing,
    };

    let mut stances: BTreeMap<Hardening, Stance> = usual
        .into_iter()
        .map(|(hardening, now)| (hardening, stance(now, hardening.values_from_the_weakest())))
        .collect();

    stances.get_mut(&Hardening::KernelAddresses).unwrap().set_by =
        Some(PathBuf::from("/etc/sysctl.d/99-hide-the-addresses.conf"));
    stances
        .entry(Hardening::Kexec)
        .and_modify(|stance| stance.after_a_restart = Some(1));
    stances
        .entry(Hardening::Tracing)
        .and_modify(|stance| stance.is_changed = true);

    Found {
        machine: Machine {
            secure_boot: SecureBoot::Off,
            needs_signed_modules: Some(true),
            security_modules: Some(vec!["landlock".to_owned(), "yama".to_owned()]),
            weaknesses: Some(vec![
                weakness("Inception", "Safe RET", Standing::Mitigated),
                weakness(
                    "Spectre variant 2",
                    "Enhanced / Automatic IBRS; IBPB: conditional; STIBP: always-on; \
                     PBRSB-eIBRS: Not affected; BHI: Vulnerable",
                    Standing::Vulnerable,
                ),
            ]),
            iommu: Iommu::On,
            has_shadow_stacks: true,
            tracks_branches: false,
            empties_what_is_given: Some(true),
            empties_what_is_freed: None,
        },
        lockdown: locked(Lockdown::Off),
        stances,
        has_changes: true,
    }
}

fn rows(page: &SystemSecurity) -> Vec<Row> {
    let mut sheet = Sheet::of(&Settings::default());

    fill(&mut sheet, page);
    sheet
        .groups
        .into_iter()
        .flat_map(|group| match group.body {
            Body::Rows(rows) => rows,
            Body::Free(_) => Vec::new(),
        })
        .collect()
}

fn named(page: &SystemSecurity, name: &str) -> (String, Setting<Message>, bool) {
    let row = rows(page).into_iter().find(|row| row.name == name).unwrap();

    match row.element {
        Element::Setting {
            control, before, ..
        } => (row.about, control, before.is_some()),
        _ => panic!("{name} is no setting"),
    }
}

fn is_told(control: &Setting<Message>, expected: &str) -> bool {
    matches!(control, Setting::Told(said) if said == expected)
}

#[test]
fn nothing_is_shown_before_the_computer_was_looked_at() {
    assert!(rows(&SystemSecurity::default()).is_empty());
}

#[test]
fn what_the_computer_says_is_told_and_cannot_be_pressed() {
    let page = SystemSecurity::having(found());

    for (name, expected) in [
        (words::hardening_secure_boot(), "Off"),
        (words::hardening_signed_modules(), "Required"),
        (words::hardening_security_modules(), "On"),
        (words::hardening_shadow_stacks(), "Available"),
        (words::hardening_branch_tracking(), "Not supported"),
        (words::hardening_iommu(), "On"),
        (words::hardening_memory_given(), "On"),
        (words::hardening_memory_freed(), "Unknown"),
        (words::hardening_syn_cookies(), "Not supported"),
    ] {
        let (about, control, _) = named(&page, name);

        assert!(is_told(&control, expected), "{name}");
        assert!(!about.is_empty(), "{name}");
    }

    let (about, ..) = named(&page, words::hardening_security_modules());

    assert!(about.ends_with("Landlock, Yama"));
}

#[test]
fn a_weakness_that_is_open_is_seen_without_unfolding_and_the_others_after_it() {
    let mut page = SystemSecurity::having(found());
    let names = |page: &SystemSecurity| {
        rows(page)
            .into_iter()
            .map(|row| row.name)
            .filter(|name| ["Inception", "Spectre variant 2"].contains(&&**name))
            .collect::<Vec<_>>()
    };

    assert_eq!(names(&page), ["Spectre variant 2"]);
    assert_eq!(
        named(&page, words::hardening_weaknesses()).0,
        "1 of 2 not fully mitigated"
    );

    page.take(Asked::Unfold, false, &mut Desk::default());

    assert_eq!(names(&page), ["Inception", "Spectre variant 2"]);
}

#[test]
fn what_a_file_of_the_administrator_sets_is_told_with_its_name_and_not_offered() {
    let page = SystemSecurity::having(found());
    let (about, control, can_be_reset) = named(&page, words::hardening_addresses());

    assert!(is_told(&control, "Visible"));
    assert!(about.starts_with("Set by /etc/sysctl.d/99-hide-the-addresses.conf"));
    assert!(!can_be_reset);
}

#[test]
fn a_row_says_what_holds_now_and_after_a_restart_and_a_value_of_nobody_is_shown_as_it_is() {
    let page = SystemSecurity::having(found());
    let (about, control, _) = named(&page, words::hardening_kexec());

    assert!(about.starts_with("After a restart: Off"));
    assert!(matches!(
        control,
        Setting::Switch {
            is_on: true,
            turned: Message::SystemSecurity(Asked::Choose(Hardening::Kexec, 1)),
        }
    ));
    assert!(named(&page, words::hardening_tracing()).2);

    let (_, control, _) = named(&page, words::hardening_sysrq());
    let Setting::Drops {
        text,
        drops: Drops::Menu(menu),
    } = control
    else {
        panic!("nothing to choose from");
    };
    let offered: Vec<String> = menu()
        .into_iter()
        .flatten()
        .map(|entry| entry.text)
        .collect();

    assert_eq!(text, "Custom (176)");
    assert_eq!(offered, ["On", "Sync only", "Off"]);
}

#[test]
fn every_value_that_can_be_chosen_has_a_name() {
    for hardening in Hardening::ALL {
        let mut names: Vec<String> = hardening
            .values_from_the_weakest()
            .iter()
            .map(|value| said::value(hardening, *value))
            .collect();

        assert!(
            names.iter().all(|name| !name.starts_with("Custom")),
            "{hardening:?}"
        );

        names.sort();
        names.dedup();

        assert_eq!(names.len(), hardening.values_from_the_weakest().len());
    }
}

#[test]
fn what_stops_programs_or_cannot_be_taken_back_is_asked_about_first() {
    let asks: Vec<(Hardening, i64)> = Hardening::ALL
        .into_iter()
        .flat_map(|hardening| {
            hardening
                .values_from_the_weakest()
                .iter()
                .map(move |value| (hardening, *value))
        })
        .filter(|(hardening, value)| question_before(*hardening, *value).is_some())
        .collect();

    assert_eq!(
        asks,
        [
            (Hardening::Tracing, 2),
            (Hardening::UserNamespaces, 0),
            (Hardening::Kexec, 1),
        ]
    );
}

#[test]
fn the_wanted_value_is_shown_at_once_and_what_went_wrong_is_taken_back() {
    const PATIENCE: Duration = Duration::from_secs(10);

    let nowhere = Guards::below(PathBuf::from("/nowhere"));
    let mut desk = Desk::default();
    let mut page = SystemSecurity {
        door: Some((nowhere, |errand| {
            assert_eq!(errand, HardeningErrand::Set(Hardening::Links, 0));
            Err(HardeningTrouble::Dismissed)
        })),
        ..SystemSecurity::having(found())
    };
    let is_on = |page: &SystemSecurity| {
        matches!(
            named(page, words::hardening_links()).1,
            Setting::Switch { is_on: true, .. }
        )
    };

    assert!(is_on(&page));

    page.take(Asked::Choose(Hardening::Links, 0), false, &mut desk);

    assert!(!is_on(&page));
    assert!(
        named(&page, words::hardening_links())
            .0
            .starts_with(words::keys_awaits_the_password())
    );

    page.take(Asked::Do(HardeningErrand::ResetAll), false, &mut desk);

    let Some(Message::SystemSecurity(done @ Asked::Done(_))) = desk.next_posted(PATIENCE) else {
        panic!("nothing came of it");
    };

    page.take(done, false, &mut desk);

    assert!(is_on(&page));
}

fn lockdown_row(stance: LockdownStance) -> (String, Setting<Message>, bool) {
    let page = SystemSecurity::having(Found {
        lockdown: stance,
        ..found()
    });

    named(&page, words::hardening_lockdown())
}

fn levels_offered(control: Setting<Message>) -> Vec<String> {
    let Setting::Drops {
        drops: Drops::Menu(menu),
        ..
    } = control
    else {
        return Vec::new();
    };

    menu()
        .into_iter()
        .flatten()
        .map(|entry| entry.text)
        .collect()
}

fn asked_before(level: Lockdown, stance: &LockdownStance) -> Question<Message> {
    locking::question_before(level, stance, true).unwrap()
}

#[test]
fn lockdown_is_offered_as_far_as_it_can_be_changed_and_who_set_it_is_named() {
    const ALL: [&str; 3] = ["Off", "Integrity", "Confidentiality"];

    let locked_by = |now, by, offered: &[Lockdown]| LockdownStance {
        locked_by: Some(by),
        offered: offered.to_vec(),
        is_changed: false,
        ..locked(now)
    };
    let higher = [Lockdown::Integrity, Lockdown::Confidentiality];

    for (stance, said, offered) in [
        (locked(Lockdown::Off), "Administrators can change", &ALL[..]),
        (
            locked(Lockdown::Integrity),
            "Even administrators cannot change the running kernel. Early startup is not covered.",
            &ALL,
        ),
        (
            LockdownStance {
                after_a_restart: Some(Lockdown::Off),
                is_changed: false,
                ..locked(Lockdown::Integrity)
            },
            "After a restart: Off",
            &ALL,
        ),
        (
            locked_by(Lockdown::Integrity, LockedBy::CommandLine, &higher),
            "Set on the kernel command line",
            &ALL[1..],
        ),
        (
            locked_by(Lockdown::Integrity, LockedBy::SecureBoot, &higher),
            "Turned on because Secure Boot is on",
            &ALL[1..],
        ),
        (
            locked_by(Lockdown::Confidentiality, LockedBy::Kernel, &higher[1..]),
            "Built into this kernel",
            &[],
        ),
        (
            locked_by(
                Lockdown::Confidentiality,
                LockedBy::SomethingElse,
                &higher[1..],
            ),
            "Turned on by something else on this computer",
            &[],
        ),
        (
            LockdownStance {
                not_held: Some(NotHeld::Failed(Lockdown::Integrity)),
                ..locked(Lockdown::Off)
            },
            "Integrity could not be turned on during startup",
            &ALL,
        ),
        (
            LockdownStance {
                not_held: Some(NotHeld::Skipped),
                ..locked(Lockdown::Off)
            },
            "Skipped because the kernel command line says vde.lockdown=off",
            &ALL,
        ),
        (
            LockdownStance {
                has_systemd: false,
                offered: Vec::new(),
                ..locked(Lockdown::Off)
            },
            "Changing it is not supported without systemd",
            &[],
        ),
        (
            LockdownStance {
                not_ours: Some(PathBuf::from("/etc/systemd/system/vde-lockdown.service")),
                offered: Vec::new(),
                ..locked(Lockdown::Off)
            },
            "Set by /etc/systemd/system/vde-lockdown.service",
            &[],
        ),
        (
            LockdownStance {
                now: None,
                offered: Vec::new(),
                ..locked(Lockdown::Off)
            },
            "This kernel does not have this setting",
            &[],
        ),
    ] {
        let is_changed = stance.is_changed;
        let (about, control, can_be_reset) = lockdown_row(stance);

        assert!(about.starts_with(said), "{about}");
        assert_eq!(levels_offered(control), offered, "{said}");
        assert_eq!(can_be_reset, is_changed, "{said}");
    }
}

#[test]
fn what_lockdown_stops_is_named_before_it_is_raised() {
    let integrity = asked_before(Lockdown::Integrity, &locked(Lockdown::Off));
    let stance = without_signatures(Lockdown::Off, &[]);
    let confidentiality = asked_before(Lockdown::Confidentiality, &stance);

    assert_eq!(integrity.asked, "Turn on kernel lockdown?");
    assert!(integrity.about.contains("add vde.lockdown=off to the"));
    assert!(integrity.rests_on_no());
    assert_eq!(
        integrity.lines(),
        [
            "Hibernation stops working",
            "Drivers without a valid signature are blocked",
        ]
    );
    assert_eq!(
        confidentiality.lines().join(" "),
        "Hibernation stops working \
         bpftrace and perf stop working or show less \
         Drivers without a valid signature are blocked \
         Probably missing after a restart: VirtualBox, v4l2loopback"
    );
    assert!(matches!(
        confidentiality.means,
        Message::SystemSecurity(Asked::Do(HardeningErrand::Lockdown(
            Lockdown::Confidentiality
        )))
    ));

    let without = locking::question_before(Lockdown::Integrity, &stance, false).unwrap();

    assert!(!without.lines().concat().contains("Hibernation"));
}

#[test]
fn a_graphics_driver_that_would_be_missing_is_called_out_by_itself() {
    let stance = without_signatures(Lockdown::Off, &["nvidia", "nvidia_drm"]);

    for level in [Lockdown::Integrity, Lockdown::Confidentiality] {
        let question = asked_before(level, &stance);

        assert_eq!(
            question.asked,
            "Turn on kernel lockdown without your graphics driver?"
        );
        assert!(question.about.contains("NVIDIA has no valid signature"));
        assert!(question.about.contains("the desktop will not start"));
        assert!(question.about.contains("vde.lockdown=off"));
        assert_eq!(question.yes, "Turn on anyway");
        assert!(question.rests_on_no());
        assert!(
            question
                .lines()
                .join(" ")
                .contains("NVIDIA, VirtualBox, v4l2loopback")
        );
    }
}

#[test]
fn raising_lockdown_is_asked_about_and_lowering_it_is_not() {
    let on = locked(Lockdown::Integrity);
    let lowered = LockdownStance {
        after_a_restart: Some(Lockdown::Off),
        ..locked(Lockdown::Integrity)
    };
    let asks = |level, stance| locking::question_before(level, stance, true).is_some();

    assert_eq!(
        asked_before(Lockdown::Confidentiality, &on).asked,
        "Raise kernel lockdown to confidentiality?"
    );
    assert!(!asks(Lockdown::Integrity, &on) && !asks(Lockdown::Off, &on));
    assert!(asks(Lockdown::Integrity, &lowered) && !asks(Lockdown::Off, &lowered));
}

#[test]
fn the_wanted_level_is_shown_while_the_password_is_awaited() {
    const PATIENCE: Duration = Duration::from_secs(10);

    let nowhere = Guards::below(PathBuf::from("/nowhere"));
    let mut desk = Desk::default();
    let mut page = SystemSecurity {
        door: Some((nowhere, |errand| {
            assert_eq!(errand, HardeningErrand::Lockdown(Lockdown::Integrity));
            Err(HardeningTrouble::NoSystemd)
        })),
        ..SystemSecurity::having(found())
    };
    let shown = |page: &SystemSecurity| match named(page, words::hardening_lockdown()).1 {
        Setting::Drops { text, .. } => text,
        _ => panic!("nothing to choose from"),
    };

    page.take(Asked::Lock(Lockdown::Integrity), true, &mut desk);

    assert_eq!(shown(&page), "Off");

    let question = desk.question().cloned().unwrap();
    let Message::SystemSecurity(agreed) = question.means else {
        panic!("it asks for something else");
    };

    page.take(agreed, true, &mut desk);

    assert_eq!(shown(&page), "Integrity");

    let Some(Message::SystemSecurity(done @ Asked::Done(_))) = desk.next_posted(PATIENCE) else {
        panic!("nothing came of it");
    };

    page.take(done, true, &mut desk);

    assert_eq!(shown(&page), "Off");
}
