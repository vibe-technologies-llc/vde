use std::{fmt::Write, time::Duration};

use vde_config::Page;
use vde_core::Key;
use vde_printing::{
    Cause, Printer, Severity, Trouble,
    stand_in::{
        ACCEPT_JOBS, ADD_PRINTER, CANCEL_JOB, Cups, DELETE_PRINTER, GET_DEVICES, GET_FILE,
        GET_JOBS, GET_NOTIFICATIONS, GET_PRINTERS, HOLD_JOB, PAUSE_PRINTER, PRINT_JOB, REJECT_JOBS,
        RELEASE_JOB, RENEW, RESUME_PRINTER, SET_DEFAULT, SUBSCRIBE, UNSUBSCRIBE,
    },
};
use vde_toolkit::App;
use vde_work::{PrintingErrand, PrintingTrouble, UsualChoice};

use super::{
    Asked, Concern, Printers,
    said::{standing, troubles},
    stage::{ATTIC, HALL, JOBS, STUDY, Stage, Window, World},
};
use crate::Message;

const MINE: &str = "home/.cups/lpoptions";

fn with_jobs(needs_an_administrator: bool) -> World {
    World {
        jobs: JOBS.to_owned(),
        needs_an_administrator,
        ..World::having(&[STUDY])
    }
}

fn opened(stage: &Stage, name: &str) -> Window {
    let mut window = Window::open(stage.door());

    window.until("the printers", Printers::has_read);
    window.presses(name);
    window.until_it_says("Your print settings");
    window
}

fn changes(stage: &Stage) -> Vec<(u16, String)> {
    const READS: [u16; 9] = [
        GET_DEVICES,
        GET_FILE,
        GET_JOBS,
        GET_NOTIFICATIONS,
        GET_PRINTERS,
        PRINT_JOB,
        RENEW,
        SUBSCRIBE,
        UNSUBSCRIBE,
    ];

    stage
        .cups
        .asked
        .lock()
        .iter()
        .filter(|asked| !READS.contains(&asked.operation))
        .map(|asked| {
            (
                asked.operation,
                asked.one("requesting-user-name").to_owned(),
            )
        })
        .collect()
}

fn by_the_person(operations: &[u16]) -> Vec<(u16, String)> {
    operations
        .iter()
        .map(|operation| (*operation, "person".to_owned()))
        .collect()
}

fn study() -> String {
    "Study".to_owned()
}

#[test]
fn each_empty_state_says_what_it_is_and_the_one_thing_to_do() {
    let mut stage = Stage::with(World::default());

    stage.cups.go_away();

    let mut window = Window::open(stage.door());

    window.until_it_says("Printing is not installed");

    assert!(window.reads().contains("Install CUPS to use printers."));
    assert!(!window.reads().contains("Nearby printers"));

    stage.cups.folder.write("bin/cupsd", "");

    let mut window = Window::open(stage.door());

    window.until_it_says("Printing is not running");
    window.goes_by_keys_to("Start");

    stage.cups.come_back();

    let mut window = Window::open(stage.door());

    window.until_it_says("No printers");
    window.until_it_says("Looking for printers…");
    window.until("the looking", Printers::is_looking);
    stage.has_found_all();
    window.until_it_says("No new printers found");
    window.goes_by_keys_to("Add by address");

    stage.network.goes_away();
    window.until_it_says("Nearby printers cannot be found");

    assert!(window.reads().contains("Add one by its address."));
}

#[test]
fn a_service_that_does_not_run_is_started_and_its_printers_come() {
    let mut stage = Stage::with(World::having(&[STUDY]));

    stage.cups.go_away();
    stage.cups.folder.write("bin/cupsd", "");

    let mut window = Window::open(stage.door());

    window.until_it_says("Printing is not running");
    stage.cups.come_back();
    window.presses("Start");
    window.until_it_says("Study, default printer");
}

#[test]
fn printers_that_cannot_be_read_are_told_and_read_again() {
    let refusing = Cups::answering(|_| (0x0500, String::new()));
    let stage = Stage::with(World::default());

    let mut window = Window::open(stage.door_at(refusing.folder.place()));

    window.until_it_says("Printers could not be loaded");
    window.goes_by_keys_to("Try again");
}

#[test]
fn many_are_listed_with_the_default_first_and_what_ails_them() {
    let stage = Stage::with(World::having(&[HALL, ATTIC, STUDY]));
    let mut window = Window::open(stage.door());

    window.until_it_says("Study, default printer");

    let told = window.reads();
    let place = |words: &str| told.find(words).unwrap();

    assert!(place("Study, By the window, Ready") < place("Attic, Printing"));
    assert!(place("Attic, Printing") < place("Hall, First floor, Out of paper"));
}

#[test]
fn one_line_says_the_worst_that_ails_a_printer_before_what_it_does() {
    let cups = Cups::having(STUDY);
    let study = cups.printing().printer("Study").unwrap();

    for (cause, severity, told) in [
        (Cause::PaperLow, Severity::Warning, "Paper is low"),
        (Cause::PaperOut, Severity::Error, "Out of paper"),
        (Cause::PaperJam, Severity::Error, "Paper jam"),
        (Cause::CoverOpen, Severity::Error, "A cover is open"),
        (Cause::InkLow, Severity::Warning, "Ink is low"),
        (Cause::InkOut, Severity::Error, "Out of ink"),
        (Cause::NotReached, Severity::Error, "Not responding"),
        (Cause::NotReached, Severity::Note, "Ready"),
        (Cause::Paused, Severity::Error, "Ready"),
        (Cause::SignInNeeded, Severity::Note, "Ready"),
        (
            Cause::Written("<b>fuser</b>".to_owned()),
            Severity::Error,
            "Needs attention",
        ),
    ] {
        let ailing = Printer {
            troubles: vec![Trouble { cause, severity }],
            ..study.clone()
        };

        assert_eq!(standing(&ailing).told, told);
    }

    let cups = Cups::having(HALL);
    let hall = cups.printing().printer("Hall").unwrap();
    let told: Vec<String> = troubles(&hall).into_iter().map(|one| one.told).collect();

    assert_eq!(told, ["Out of paper", "Toner is low"]);
}

#[test]
fn one_printer_shows_its_ink_its_jobs_and_only_the_choices_it_offers() {
    let stage = Stage::with(World {
        printers: [STUDY, HALL].concat(),
        ..with_jobs(false)
    });
    let mut window = opened(&stage, "Study, default printer");

    let told = window.reads();

    for words in [
        "Black",
        "64 %",
        "8 %, low",
        "Holiday plans.odt",
        "Printing, 3 of 12 pages",
        "Waiting · anna",
        "Hidden document",
        "On hold · Another user",
        "Paper size",
        "Two-sided printing",
        "Color",
        "Quality",
        "Paper tray",
    ] {
        assert!(told.contains(words), "{words}");
    }

    window.types(Key::Escape);
    window.until_it_says("Nearby printers");
    window.presses("Hall");
    window.until_it_says("Your print settings");

    let told = window.reads();

    assert!(told.contains("The printer says:") && told.contains("Load paper into tray 2."));
    assert!(!told.contains("Paper size") && !told.contains("Print jobs"));
}

#[test]
fn each_press_asks_for_its_own_deed_and_as_the_person_first() {
    let stage = Stage::with(with_jobs(false));
    let mut window = opened(&stage, "Study, default printer");

    for name in [
        "Pause",
        "Resume",
        "Hold Invoice 2026-114.pdf",
        "Resume Hidden document",
        "Cancel Holiday plans.odt",
    ] {
        window.presses(name);
        window.rests();
    }

    assert_eq!(
        changes(&stage),
        by_the_person(&[
            PAUSE_PRINTER,
            RESUME_PRINTER,
            HOLD_JOB,
            RELEASE_JOB,
            CANCEL_JOB
        ])
    );
    assert_eq!(
        stage.cups.last(HOLD_JOB).one("job-uri"),
        "ipp://localhost/jobs/12"
    );
    assert_eq!(
        stage.cups.last(RELEASE_JOB).one("job-uri"),
        "ipp://localhost/jobs/13"
    );
    assert_eq!(
        stage.cups.last(CANCEL_JOB).one("job-uri"),
        "ipp://localhost/jobs/11"
    );

    window.presses("Print test page");
    window.rests();

    assert_eq!(stage.cups.last(PRINT_JOB).one("job-name"), "Test page");

    window.presses("Settings for all users");
    window.presses("Accept new jobs");
    window.rests();

    assert!(stage.cups.was_asked(REJECT_JOBS));
    assert!(!stage.cups.was_asked(ACCEPT_JOBS));
    assert!(stage.helped.lock().is_empty());
}

#[test]
fn what_one_chooses_for_oneself_is_kept_in_the_own_file_and_taken_back() {
    let stage = Stage::with(World {
        needs_an_administrator: true,
        ..World::having(&[STUDY, HALL])
    });
    let mut window = opened(&stage, "Study, default printer");

    window.presses("Two-sided printing");
    window.types(Key::Down);
    window.types(Key::Enter);
    window.rests();

    let kept = stage.cups.folder.read(MINE);

    assert!(kept.contains("sides=two-sided-"), "{kept}");

    window.presses("Undo");
    window.rests();

    assert!(!stage.cups.folder.read(MINE).contains("sides"));

    window.types(Key::Escape);
    window.presses("Hall");
    window.presses("Set as default");
    window.rests();

    assert_eq!(stage.cups.folder.read(MINE).trim(), "Default Hall");

    window.presses("Undo");
    window.rests();

    assert!(!stage.cups.folder.read(MINE).contains("Default"));

    assert_eq!(changes(&stage), []);
    assert!(stage.helped.lock().is_empty());
}

#[test]
fn choices_pressed_one_after_another_are_kept_in_their_order() {
    let stage = Stage::with(World::having(&[STUDY]));
    let mut window = opened(&stage, "Study, default printer");

    let offered = window
        .page()
        .opened()
        .unwrap()
        .choices
        .sides
        .offered
        .clone();

    for at in 0..40 {
        let chosen = vde_printing::Chosen::Sides(offered[at % offered.len()]);

        window.says(Asked::Do(Box::new(super::Deed::ForMe(
            super::ForMe::Choose(study(), chosen),
        ))));
    }

    window.rests();

    let sides = &window.page().opened().unwrap().choices.sides;

    assert_eq!(sides.mine, Some(offered[39 % offered.len()]));
}

#[test]
fn what_only_an_administrator_may_goes_the_same_through_the_helper() {
    let stage = Stage::with(with_jobs(true));
    let mut window = opened(&stage, "Study, default printer");

    window.presses("Pause");
    window.rests();

    assert!(window.reads().contains("Paused"));
    assert_eq!(
        changes(&stage),
        [
            (PAUSE_PRINTER, "person".to_owned()),
            (PAUSE_PRINTER, "root".to_owned())
        ]
    );

    window.presses("Cancel Invoice 2026-114.pdf");
    window.rests();
    window.presses("Settings for all users");
    window.presses("Accept new jobs");
    window.rests();

    assert_eq!(
        *stage.helped.lock(),
        [
            PrintingErrand::Pause { name: study() },
            PrintingErrand::CancelJob(12),
            PrintingErrand::TakeJobs {
                name: study(),
                takes: false
            },
        ]
    );

    let asked = stage.cups.asked.lock();
    let both: Vec<Vec<String>> = asked
        .iter()
        .filter(|asked| asked.operation == REJECT_JOBS)
        .map(|asked| {
            asked
                .in_group(1)
                .into_iter()
                .filter(|said| !said.starts_with("requesting-user-name"))
                .collect()
        })
        .collect();

    assert_eq!(both.len(), 2);
    assert_eq!(both[0], both[1]);
}

#[test]
fn a_choice_and_a_default_for_everybody_are_deeds_for_everybody() {
    let stage = Stage::with(World {
        needs_an_administrator: true,
        ..World::having(&[HALL, &STUDY.replace("131072", "0")])
    });
    let mut window = opened(&stage, "Study");
    let chosen = vde_printing::Chosen::Quality(vde_printing::Quality::Best);

    window.says(Asked::UnfoldForEveryone);
    window.says(Asked::Do(Box::new(super::chosen_for_everyone(
        "Study", &chosen,
    ))));
    window.rests();
    window.goes_by_keys_to("Accept new jobs");

    window
        .shown
        .says(super::for_everyone(PrintingErrand::UsualForEveryone {
            name: study(),
        }));
    window.rests();

    assert_eq!(
        *stage.helped.lock(),
        [
            PrintingErrand::ChooseForEveryone {
                name: study(),
                choice: UsualChoice::Quality("5".to_owned())
            },
            PrintingErrand::UsualForEveryone { name: study() },
        ]
    );
    assert_eq!(
        stage.cups.last(ADD_PRINTER).one("print-quality-default"),
        "5"
    );
    assert!(stage.cups.was_asked(SET_DEFAULT));
    assert_eq!(stage.cups.folder.read(MINE), "");
}

#[test]
fn one_who_does_not_give_the_password_leaves_all_as_it_was_and_hears_nothing() {
    for (trouble, told) in [
        (PrintingTrouble::Dismissed, None),
        (
            PrintingTrouble::NotAllowed,
            Some("You are not allowed to change printers"),
        ),
    ] {
        let stage = Stage::with(with_jobs(true));

        *stage.answers.lock() = Some(trouble);

        let mut window = opened(&stage, "Study, default printer");
        let before = stage.world.lock().printers.clone();

        window.presses("Pause");
        window.rests();

        assert_eq!(
            *stage.helped.lock(),
            [PrintingErrand::Pause { name: study() }]
        );
        assert_eq!(stage.world.lock().printers, before);

        window.goes_by_keys_to("Pause");

        let reads = window.reads();

        assert!(reads.contains("Ready") && !reads.contains("Paused"));
        assert_eq!(reads.contains("not allowed"), told.is_some(), "{reads}");
    }
}

#[test]
fn a_printer_is_removed_only_once_the_question_is_answered() {
    let stage = Stage::with(World {
        needs_an_administrator: true,
        ..World::having(&[STUDY, HALL])
    });

    stage.cups.folder.write(MINE, "Default Study\n");

    let mut window = opened(&stage, "Study, default printer");

    window.presses("Remove");
    window.until_it_says("Remove Study?");

    let printer = window.page().opened().unwrap();

    assert_eq!(
        super::question_before_removing(printer).about,
        "All users lose this printer with its settings and waiting print jobs."
    );

    window.types(Key::Escape);

    assert!(!stage.cups.was_asked(DELETE_PRINTER));

    window.presses("Remove");
    window.until_it_says("Remove Study?");
    window.goes_by_keys_to("Cancel");
    window.presses("Remove");
    window.until("the end of it", |page| page.opened().is_none());
    window.rests();

    assert_eq!(
        *stage.helped.lock(),
        [PrintingErrand::Remove { name: study() }]
    );
    assert!(!window.reads().contains("Study"));
    assert_eq!(stage.cups.folder.read(MINE), "Dest Study\n");
}

#[test]
fn a_printer_is_renamed_once_its_new_name_is_one() {
    let stage = Stage::with(World::having(&[STUDY]));
    let mut window = opened(&stage, "Study, default printer");

    assert!(!window.reads().contains("Save"));

    for name in ["Study", "  ", "a\u{202e}b", &"a".repeat(256)] {
        window.says(Asked::TypeName(name.to_owned()));

        assert!(window.page().renaming().is_none(), "{name:?}");

        window.says(Asked::KeepName);
    }

    assert_eq!(changes(&stage), []);

    window.says(Asked::TypeName(" Library ".to_owned()));
    window.presses("Save");
    window.rests();

    let asked = stage.cups.last(ADD_PRINTER);

    assert_eq!(asked.one("printer-info"), "Library");
    assert_eq!(asked.one("printer-uri"), "ipp://localhost/printers/Study");
}

#[test]
fn what_is_found_is_offered_until_it_is_added_and_what_needs_a_driver_is_not() {
    let stage = Stage::with(World {
        needs_an_administrator: true,
        devices: "[printer]\ndevice-class keyword direct\ndevice-info text Example LaserJet\n\
                  device-make-and-model text Example LaserJet\n\
                  device-uri uri usb://Example/LaserJet?serial=1\n"
            .to_owned(),
        ..World::default()
    });
    let mut window = Window::open(stage.door());

    window.until("the looking", Printers::is_looking);
    stage.finds(&["Study Printer", "Old one"]);
    window.until("what is found", |page| page.offers() == 3);

    let told = window.reads();

    assert!(told.contains("Add Study Printer") && told.contains("Needs a driver"));
    assert!(!told.contains("Add Old one") && !told.contains("Add Example LaserJet"));

    window.presses("Add Study Printer");
    window.rests();
    window.until("the one added", |page| page.offers() == 2);

    assert!(!window.reads().contains("Add Study Printer"));

    let asked = stage.cups.last(ADD_PRINTER);

    assert_eq!(asked.one("requesting-user-name"), "root");
    assert_eq!(asked.one("printer-location"), "By the window");
    assert_eq!(
        *stage.helped.lock(),
        [PrintingErrand::Add {
            name: "Study_Printer".to_owned(),
            called: "Study Printer".to_owned(),
            place: "By the window".to_owned(),
            address: "dnssd://Study%20Printer._ipp._tcp.local/\
                      ?uuid=e8d4a350-fafc-355d-747c-e485e7ff9477"
                .to_owned(),
        }]
    );
}

#[test]
fn an_address_is_the_last_resort_and_a_wrong_one_is_told_where_it_is_typed() {
    let stage = Stage::with(World::having(&[STUDY]));
    let mut window = Window::open(stage.door());

    window.until_it_says("Study, default printer");

    assert!(!window.reads().contains("Address\n"));

    window.presses("Add by address");
    window.goes_by_keys_to("Address");

    window.says(Asked::TypeAddress("file:///etc/shadow".to_owned()));
    window.presses("Add");

    assert!(
        window
            .reads()
            .contains("This is not the address of a printer")
    );
    assert_eq!(changes(&stage), []);

    window.says(Asked::TypeAddress("192.0.2.7".to_owned()));
    window.says(Asked::TypeNameOfTheAddress("Study".to_owned()));
    window.presses("Add");
    window.rests();

    let asked = stage.cups.last(ADD_PRINTER);

    assert_eq!(asked.one("device-uri"), "ipp://192.0.2.7/ipp/print");
    assert_eq!(asked.one("printer-uri"), "ipp://localhost/printers/Study_2");
    assert!(!window.page().by_address.is_open);
}

#[test]
fn news_come_by_themselves_and_end_as_the_page_is_left() {
    let stage = Stage::with(World::having(&[STUDY]));
    let mut window = Window::open(stage.door());

    window.until_it_says("Study, default printer");
    window.until("the looking", Printers::is_looking);

    {
        let mut world = stage.world.lock();

        world.printers = STUDY.replace("printer-state enum 3", "printer-state enum 4");
        world.events += 1;
    }

    window.until_it_says("Study, By the window, Printing");

    assert!(stage.network.is_listened_to());

    window.shown.says(Message::Turn(Page::Sound));
    stage.waits_until_nobody_listens();

    let asked = stage.cups.asked.lock().len();

    std::thread::sleep(Duration::from_millis(500));

    assert_eq!(stage.cups.asked.lock().len(), asked);
}

#[test]
fn nothing_listens_while_the_window_is_out_of_sight_or_before_the_page_is_open() {
    let stage = Stage::with(World::having(&[STUDY]));
    let mut window = Window::open(stage.door());

    window.until("the looking", Printers::is_looking);

    let app = &mut window.shown.app_mut().0;
    let mut desk = vde_toolkit::Desk::default();

    app.comes_into_sight(false, &mut desk);
    stage.waits_until_nobody_listens();

    window.shown.app_mut().0.comes_into_sight(true, &mut desk);

    vde_printing::stand_in::until(|| stage.network.is_listened_to());

    let closed = Stage::with(World::having(&[STUDY]));
    let mut app = crate::SettingsApp {
        printers: Printers::through(closed.door()),
        ..crate::SettingsApp::default()
    };

    app.update(Message::Turn(Page::Sound), &mut desk);

    assert!(closed.cups.asked.lock().is_empty());
}

#[test]
fn looking_around_ends_on_the_page_of_one_printer_and_begins_again_after() {
    let stage = Stage::with(World::having(&[STUDY]));
    let mut window = Window::open(stage.door());

    window.until("the looking", Printers::is_looking);
    window.presses("Study, default printer");
    vde_printing::stand_in::until(|| !stage.network.is_listened_to());

    assert!(!stage.cups.was_asked(UNSUBSCRIBE));

    window.types(Key::Escape);
    vde_printing::stand_in::until(|| stage.network.is_listened_to());
}

#[test]
fn an_older_reading_never_takes_the_place_of_a_newer_one() {
    let stage = Stage::with(World::having(&[STUDY]));
    let door = stage.door();
    let older = door.sees();

    stage.world.lock().printers.clear();

    let newer = door.sees();
    let mut page = Printers::default();

    page.sees(Box::new(newer));
    page.sees(Box::new(older));

    assert_eq!(page.seen.unwrap().all(), []);
}

#[test]
fn a_second_press_while_the_first_is_done_asks_for_nothing_more() {
    let stage = Stage::with(with_jobs(false));
    let mut window = opened(&stage, "Study, default printer");
    let cancel = || super::for_everyone(PrintingErrand::CancelJob(11));

    for _ in 0..5 {
        window.shown.says(cancel());
    }

    assert!(window.page().awaited(&Concern::Job(11)).is_some());
    assert!(window.reads().contains("Cancelling…"));

    window.rests();

    assert_eq!(stage.was_asked_by(CANCEL_JOB), ["person"]);
}

#[test]
fn all_of_it_is_reached_by_keys_and_has_a_name_whatever_printers_are_called() {
    let mut odd = String::new();
    let long = "Łazienka na piętrze ".repeat(10);

    for (at, name) in [long.trim_end(), "طابعة المكتب", "<b>Bold</b> &amp;"]
        .iter()
        .enumerate()
    {
        write!(
            odd,
            "{}",
            STUDY
                .replace("name Study", &format!("name Odd{at}"))
                .replace("text Study", &format!("text {name}"))
                .replace("text By the window", &format!("text {name}"))
                .replace("131072", "0")
        )
        .unwrap();
    }

    let stage = Stage::with(World {
        jobs: JOBS
            .replace("printers/Study", "printers/Odd0")
            .replace("Holiday plans.odt", long.trim_end()),
        ..World::having(&[&odd])
    });
    let mut window = Window::open(stage.door());

    window.until("the looking", Printers::is_looking);
    stage.finds(&["Study Printer", "Old one"]);
    window.until("what is found", |page| page.offers() == 2);
    window.says(Asked::UnfoldTheAddress);
    window.says(Asked::TypeAddress("192.0.2.7".to_owned()));

    assert!(window.reads().contains("<b>Bold</b> &amp;"));
    assert!(window.reads().contains("طابعة المكتب"));

    window.is_walked_through();

    for name in ["Odd0", "Odd1", "Odd2"] {
        window.says(Asked::Open(name.to_owned()));
        window.says(Asked::UnfoldForEveryone);
        window.says(Asked::TypeName("Another".to_owned()));
        window.is_walked_through();
    }
}

#[test]
fn the_search_finds_the_page_by_what_people_type() {
    let mut window = Window::open(Stage::with(World::default()).door());

    for sought in ["printer", "print", "ink"] {
        window.shown.says(Message::Seek(sought.to_owned()));

        assert!(window.shown.app().0.finds(Page::Printers), "{sought}");
    }

    window.shown.says(Message::Seek("scanner".to_owned()));

    assert!(!window.shown.app().0.finds(Page::Printers));
}
