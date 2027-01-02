use std::io;

use vde_printing::{
    Choices, Chosen, Colour, Printing, Quality, Sides, Tray,
    stand_in::{
        ACCEPT_JOBS, ADD_PRINTER, CANCEL_JOB, Cups, DELETE_PRINTER, FINE, GET_FILE, GET_PRINTERS,
        HOLD_JOB, PAUSE_PRINTER, REJECT_JOBS, RELEASE_JOB, RESUME_PRINTER, SET_DEFAULT,
    },
};

use super::{LONGEST_PRINTER_TEXT, PrintingErrand, PrintingTrouble, UsualChoice, serves};
use crate::helper::{hear, hear_secret, say, say_secret};

type Done = std::result::Result<(), PrintingTrouble>;

const OFFICE: &str = "
[printer]
printer-name name Office
printer-type integer 0
media-supported keyword iso_a4_210x297mm | iso_a5_148x210mm
sides-supported keyword one-sided | two-sided-long-edge
media-source-supported keyword auto | main
print-color-mode-supported keyword color | monochrome
print-quality-supported enum 3 | 5
";

fn text(text: &str) -> String {
    text.to_owned()
}

fn office() -> String {
    text("Office")
}

fn add(name: &str, called: &str, place: &str, address: &str) -> PrintingErrand {
    PrintingErrand::Add {
        name: text(name),
        called: text(called),
        place: text(place),
        address: text(address),
    }
}

fn choose(choice: UsualChoice) -> PrintingErrand {
    PrintingErrand::ChooseForEveryone {
        name: office(),
        choice,
    }
}

fn every_deed() -> Vec<(PrintingErrand, u16)> {
    let name = office;

    vec![
        (
            add(
                "Attic",
                "Attic, by the stairs",
                "",
                "ipp://attic.example/ipp/print",
            ),
            ADD_PRINTER,
        ),
        (PrintingErrand::Remove { name: name() }, DELETE_PRINTER),
        (
            PrintingErrand::Rename {
                name: name(),
                called: text("Drukarka w gabinecie"),
            },
            ADD_PRINTER,
        ),
        (PrintingErrand::Pause { name: name() }, PAUSE_PRINTER),
        (PrintingErrand::GoOn { name: name() }, RESUME_PRINTER),
        (
            PrintingErrand::TakeJobs {
                name: name(),
                takes: true,
            },
            ACCEPT_JOBS,
        ),
        (
            PrintingErrand::TakeJobs {
                name: name(),
                takes: false,
            },
            REJECT_JOBS,
        ),
        (
            PrintingErrand::UsualForEveryone { name: name() },
            SET_DEFAULT,
        ),
        (
            choose(UsualChoice::Paper(text("iso_a5_148x210mm"))),
            ADD_PRINTER,
        ),
        (
            choose(UsualChoice::Sides(text("two-sided-long-edge"))),
            ADD_PRINTER,
        ),
        (choose(UsualChoice::Colour(text("monochrome"))), ADD_PRINTER),
        (choose(UsualChoice::Quality(text("5"))), ADD_PRINTER),
        (choose(UsualChoice::Tray(text("main"))), ADD_PRINTER),
        (PrintingErrand::CancelJob(7), CANCEL_JOB),
        (PrintingErrand::HoldJob(7), HOLD_JOB),
        (PrintingErrand::ReleaseJob(7), RELEASE_JOB),
    ]
}

fn served(printing: &Printing, errand: &PrintingErrand) -> Done {
    let (from, mut asks) = io::pipe().unwrap();
    let (mut answers, into) = io::pipe().unwrap();

    say_secret(&mut asks, errand).unwrap();
    serves(printing, from, into).unwrap();
    hear(&mut answers).unwrap()
}

#[test]
fn every_deed_is_read_as_it_was_written_and_reaches_the_service() {
    for (errand, operation) in every_deed() {
        let (mut from, mut into) = io::pipe().unwrap();

        say_secret(&mut into, &errand).unwrap();

        assert_eq!(hear_secret::<PrintingErrand>(&mut from).unwrap(), errand);

        let cups = Cups::having(OFFICE);

        assert_eq!(served(&cups.printing(), &errand), Ok(()), "{errand:?}");

        let before = [GET_PRINTERS, GET_FILE];
        let changed: Vec<u16> = cups
            .asked
            .lock()
            .iter()
            .map(|asked| asked.operation)
            .filter(|operation| !before.contains(operation))
            .collect();

        assert_eq!(changed, [operation], "{errand:?}");
    }
}

#[test]
fn every_trouble_is_read_as_it_was_written() {
    let said = || text("Said so.");

    for trouble in [
        PrintingTrouble::SignInNeeded,
        PrintingTrouble::NotAName,
        PrintingTrouble::NotAText,
        PrintingTrouble::NotAnAddress,
        PrintingTrouble::NotAChoice,
        PrintingTrouble::NotAJob(0),
        PrintingTrouble::NameTaken,
        PrintingTrouble::NoSuchPrinter,
        PrintingTrouble::NoSuchJob(7),
        PrintingTrouble::NotReached { said: said() },
        PrintingTrouble::TakesNoJobs,
        PrintingTrouble::NotPossible { said: said() },
        PrintingTrouble::Refused {
            status: 0x0500,
            said: said(),
        },
        PrintingTrouble::NoService,
        PrintingTrouble::NoAnswer,
    ] {
        let (mut from, mut into) = io::pipe().unwrap();

        say(&mut into, &Done::Err(trouble.clone())).unwrap();

        assert_eq!(hear::<Done>(&mut from).unwrap(), Err(trouble));
    }
}

#[test]
fn what_is_malformed_or_too_long_is_refused_before_the_service_is_spoken_to() {
    const ADDRESS: &str = "ipp://attic.example/ipp/print";

    let cups = Cups::having(OFFICE);
    let printing = cups.printing();

    let long = "a".repeat(LONGEST_PRINTER_TEXT + 1);
    let all_named = |name: &str| {
        let name = || text(name);

        [
            add(&name(), "Attic", "", ADDRESS),
            PrintingErrand::Remove { name: name() },
            PrintingErrand::Rename {
                name: name(),
                called: text("Attic"),
            },
            PrintingErrand::Pause { name: name() },
            PrintingErrand::GoOn { name: name() },
            PrintingErrand::TakeJobs {
                name: name(),
                takes: true,
            },
            PrintingErrand::UsualForEveryone { name: name() },
            PrintingErrand::ChooseForEveryone {
                name: name(),
                choice: UsualChoice::Quality(text("5")),
            },
        ]
    };

    for name in [
        "",
        "a b",
        "../etc",
        "a#b",
        "a\nb",
        "a\u{202e}b",
        &"a".repeat(128),
    ] {
        for errand in all_named(name) {
            assert_eq!(
                served(&printing, &errand),
                Err(PrintingTrouble::NotAName),
                "{errand:?}"
            );
        }
    }

    for called in ["", "  ", "a\u{7}", "a\u{202e}b", long.as_str()] {
        let rename = PrintingErrand::Rename {
            name: office(),
            called: text(called),
        };

        for errand in [add("Attic", called, "", ADDRESS), rename] {
            assert_eq!(
                served(&printing, &errand),
                Err(PrintingTrouble::NotAText),
                "{errand:?}"
            );
        }
    }

    for place in ["a\nb", long.as_str()] {
        assert_eq!(
            served(&printing, &add("Attic", "Attic", place, ADDRESS)),
            Err(PrintingTrouble::NotAText)
        );
    }

    for address in [
        "",
        "file:///etc/shadow",
        "socket://192.0.2.7:9100/",
        "usb://Example/LaserJet?serial=1",
        "http://attic.example/",
        "attic.example",
        &format!("ipp://attic.example/{long}{long}{long}"),
    ] {
        assert_eq!(
            served(&printing, &add("Attic", "Attic", "", address)),
            Err(PrintingTrouble::NotAnAddress),
            "{address}"
        );
    }

    for choice in [
        UsualChoice::Paper(text("a4")),
        UsualChoice::Sides(text("three-sided")),
        UsualChoice::Colour(String::new()),
        UsualChoice::Quality(text("6")),
        UsualChoice::Tray(text("main} media-type={x")),
        UsualChoice::Tray(long.clone()),
    ] {
        let errand = choose(choice);

        assert_eq!(
            served(&printing, &errand),
            Err(PrintingTrouble::NotAChoice),
            "{errand:?}"
        );
    }

    for number in [0, u32::MAX] {
        for errand in [
            PrintingErrand::CancelJob(number),
            PrintingErrand::HoldJob(number),
            PrintingErrand::ReleaseJob(number),
        ] {
            assert_eq!(
                served(&printing, &errand),
                Err(PrintingTrouble::NotAJob(number))
            );
        }
    }

    assert!(cups.asked.lock().is_empty());
}

#[test]
fn what_the_printer_does_not_offer_is_refused_and_nothing_is_changed() {
    let cups = Cups::having(OFFICE);

    for choice in [
        UsualChoice::Paper(text("na_letter_8.5x11in")),
        UsualChoice::Sides(text("two-sided-short-edge")),
        UsualChoice::Colour(text("auto")),
        UsualChoice::Quality(text("4")),
        UsualChoice::Tray(text("photo")),
    ] {
        let errand = choose(choice);

        assert_eq!(
            served(&cups.printing(), &errand),
            Err(PrintingTrouble::NotAChoice),
            "{errand:?}"
        );
    }

    let nobody = PrintingErrand::Pause {
        name: text("Attic"),
    };

    assert_eq!(
        served(&cups.printing(), &nobody),
        Err(PrintingTrouble::NoSuchPrinter)
    );
    assert!(
        cups.asked
            .lock()
            .iter()
            .all(|asked| asked.operation == GET_PRINTERS)
    );
}

#[test]
fn bytes_that_are_no_errand_or_too_many_end_it_before_the_service_is_spoken_to() {
    let cups = Cups::having(OFFICE);
    let framed = |length: u64, bytes: &[u8]| [&length.to_le_bytes(), bytes].concat();

    for asked in [
        Vec::new(),
        framed(1, &[200]),
        framed(4, &[1, 255, 255, 255]),
        framed(9, &[1]),
        framed(u64::MAX, &[]),
        framed(1 << 21, &[0; 64]),
    ] {
        let mut answered = Vec::new();

        assert!(serves(&cups.printing(), asked.as_slice(), &mut answered).is_err());
        assert!(answered.is_empty());
    }

    assert!(cups.asked.lock().is_empty());
}

#[test]
fn one_who_may_not_is_told_to_sign_in_and_a_service_that_is_gone_is_told() {
    const NOT_AUTHORIZED: u16 = 0x0403;

    let mut cups = Cups::answering(|asked| match asked.operation {
        GET_PRINTERS => (FINE, OFFICE.to_owned()),
        _ => (NOT_AUTHORIZED, String::new()),
    });
    let pause = PrintingErrand::Pause { name: office() };

    assert_eq!(
        pause.done_by(&cups.printing()),
        Err(PrintingTrouble::SignInNeeded)
    );

    cups.go_away();

    assert_eq!(
        pause.done_by(&cups.printing()),
        Err(PrintingTrouble::NoService)
    );
}

#[test]
fn a_choice_is_told_in_the_word_it_is_known_by() {
    let cups = Cups::having(OFFICE);
    let Choices { paper, .. } = cups.printing().printer("Office").unwrap().choices;

    for (chosen, told) in [
        (
            Chosen::Paper(paper.offered[1].clone()),
            UsualChoice::Paper(text("iso_a5_148x210mm")),
        ),
        (
            Chosen::Sides(Sides::BothTurnedOverTheLongEdge),
            UsualChoice::Sides(text("two-sided-long-edge")),
        ),
        (
            Chosen::Colour(Colour::Monochrome),
            UsualChoice::Colour(text("monochrome")),
        ),
        (
            Chosen::Quality(Quality::Best),
            UsualChoice::Quality(text("5")),
        ),
        (Chosen::Tray(Tray::Main), UsualChoice::Tray(text("main"))),
    ] {
        assert_eq!(UsualChoice::from(&chosen), told);
        assert_eq!(told.checked(), Ok(chosen));
    }
}
