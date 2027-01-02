use vde_printing::{
    Activity, Cause, Colour, Level, Paper, Quality, Rgb, Severity, Sides, Stuff, Tray, Trouble,
};

use crate::world::{Cups, GET_PRINTERS, Step, recorded};

const OFFICE: &str = "
[printer]
printer-name name Office
printer-info text Office on the 2nd floor
printer-location text By the lift
printer-make-and-model text Example Jet 4000
printer-type integer 131100
printer-state enum 5
printer-state-message text The tray is empty.
printer-state-reasons keyword media-empty-error | marker-supply-low-warning | cover-open | \
paused | cups-waiting-for-job-completed | cups-ipp-conformance-failure-report | \
spool-area-full-report | media-empty-report
printer-is-accepting-jobs boolean false
printer-is-shared boolean true
printer-is-temporary boolean false
queued-job-count integer 3
device-uri uri ipp://192.0.2.7/ipp/print
auth-info-required keyword username | password
marker-names name Cyan ink | Tri-colour | Waste | Drum | Black toner | Staples
marker-types keyword ink-cartridge | ink | waste-ink | opc | toner | staples
marker-colors name #00FFFF | #00FFFF#FF00FF#FFFF00 | none | none | #000000 | rubbish#12
marker-levels integer 8 | 55 | 96 | -1 | -3 | 300
marker-low-levels integer 10 | 10 | 0 | 5 | 10 | 1
marker-high-levels integer 100 | 100 | 95 | 100 | 100 | 100

[printer]
printer-name name All
printer-type integer 1
printer-state enum 4
printer-state-reasons keyword none

[printer]
printer-name name not a name

[printer]
printer-info text Without a name
";

fn trouble(cause: Cause, severity: Severity) -> Trouble {
    Trouble { cause, severity }
}

#[test]
fn a_printer_tells_what_it_is_and_what_ails_it() {
    let cups = Cups::having(OFFICE);
    let all = cups.printing().printers().unwrap();
    let office = &all[0];

    assert_eq!(all.len(), 2);
    assert!(cups.last(GET_PRINTERS).is_signed());

    assert_eq!(office.name, "Office");
    assert_eq!(office.called, "Office on the 2nd floor");
    assert_eq!(office.place.as_deref(), Some("By the lift"));
    assert_eq!(office.model.as_deref(), Some("Example Jet 4000"));
    assert_eq!(office.address.as_deref(), Some("ipp://192.0.2.7/ipp/print"));
    assert_eq!(office.activity, Activity::Stopped);
    assert_eq!(office.said.as_deref(), Some("The tray is empty."));
    assert!(!office.takes_jobs && office.is_shared && !office.goes_away_unused);
    assert!(office.is_default && office.is_default_of_everyone);
    assert_eq!(office.jobs_waiting, 3);

    assert_eq!(
        office.troubles,
        [
            trouble(Cause::PaperOut, Severity::Error),
            trouble(Cause::CoverOpen, Severity::Error),
            trouble(Cause::Paused, Severity::Error),
            trouble(Cause::InkLow, Severity::Warning),
            trouble(Cause::Written("spool-area-full".to_owned()), Severity::Note),
            trouble(Cause::SignInNeeded, Severity::Note),
        ]
    );

    assert!(all[1].is_several && all[1].takes_jobs && !all[1].is_default);
    assert_eq!(all[1].called, "All");
    assert_eq!(all[1].activity, Activity::Printing);
    assert_eq!(all[1].troubles, []);
}

#[test]
fn every_reason_a_printer_gives_has_its_meaning() {
    for (reason, cause, severity) in [
        ("media-low-warning", Cause::PaperLow, Severity::Warning),
        ("media-needed-error", Cause::PaperOut, Severity::Error),
        ("media-jam-error", Cause::PaperJam, Severity::Error),
        ("door-open-report", Cause::CoverOpen, Severity::Note),
        ("interlock-open-error", Cause::CoverOpen, Severity::Error),
        ("toner-low-report", Cause::InkLow, Severity::Note),
        ("toner-empty-error", Cause::InkOut, Severity::Error),
        ("marker-supply-empty", Cause::InkOut, Severity::Error),
        ("offline-report", Cause::NotReached, Severity::Note),
        ("connecting-to-device", Cause::NotReached, Severity::Note),
        ("timed-out", Cause::NotReached, Severity::Error),
        ("moving-to-paused", Cause::Paused, Severity::Error),
        (
            "cups-missing-filter-warning",
            Cause::Written("cups-missing-filter".to_owned()),
            Severity::Warning,
        ),
    ] {
        let cups = Cups::answering(move |_| {
            (
                0,
                format!("[printer]\nprinter-name name One\nprinter-state-reasons keyword {reason}"),
            )
        });
        let printer = cups.printing().printer("One").unwrap();

        assert_eq!(printer.troubles, [trouble(cause, severity)], "{reason}");
    }
}

#[test]
fn ink_and_toner_tell_their_colours_and_how_much_is_left() {
    let cups = Cups::having(OFFICE);
    let office = cups.printing().printer("Office").unwrap();
    let told: Vec<_> = office
        .supplies
        .iter()
        .map(|one| (one.stuff, one.level, one.wants_care, one.colours.len()))
        .collect();

    assert_eq!(
        told,
        [
            (Stuff::Ink, Level::Percent(8), true, 1),
            (Stuff::Ink, Level::Percent(55), false, 3),
            (Stuff::Waste, Level::Percent(96), true, 0),
            (Stuff::Other, Level::Unknown, false, 0),
            (Stuff::Toner, Level::SomeLeft, false, 1),
            (Stuff::Other, Level::Unknown, false, 0),
        ]
    );
    assert_eq!(office.supplies[0].name.as_deref(), Some("Cyan ink"));
    assert_eq!(
        office.supplies[0].colours,
        [Rgb {
            red: 0,
            green: 255,
            blue: 255
        }]
    );
}

#[test]
fn a_printer_is_read_from_the_bytes_cups_sends() {
    let cups = Cups::raw(|asked| vec![Step::Send(recorded(asked, "printers-all")), Step::Hang]);
    let study = cups.printing().printer("Study").unwrap();
    let choices = &study.choices;

    assert_eq!(study.called, "Study Printer");
    assert_eq!(study.place.as_deref(), Some("By the window"));
    assert_eq!(study.model.as_deref(), Some("Printer - IPP Everywhere"));
    assert_eq!(study.activity, Activity::Ready);
    assert_eq!(study.troubles, []);
    assert!(study.takes_jobs && study.goes_away_unused);
    assert!(!study.is_shared && !study.is_default && !study.is_several);

    let names = |papers: &[Paper]| -> Vec<String> {
        papers.iter().map(|paper| paper.name.clone()).collect()
    };

    assert!(names(&choices.paper.offered).contains(&"A4".to_owned()));
    assert_eq!(choices.paper.chosen().unwrap().name, "Letter");
    assert_eq!(
        names(&choices.paper_loaded),
        ["Number 10", "Legal", "Letter"]
    );
    assert_eq!(
        choices.sides.offered,
        [
            Sides::One,
            Sides::BothTurnedOverTheLongEdge,
            Sides::BothTurnedOverTheShortEdge
        ]
    );
    assert_eq!(choices.sides.chosen(), Some(&Sides::One));
    assert_eq!(
        choices.colour.offered,
        [Colour::Monochrome, Colour::InColour]
    );
    assert_eq!(choices.colour.chosen(), Some(&Colour::InColour));
    assert_eq!(
        choices.quality.offered,
        [Quality::Draft, Quality::Normal, Quality::Best]
    );
    assert_eq!(choices.quality.chosen(), Some(&Quality::Normal));
    assert_eq!(
        choices.tray.offered,
        [Tray::Automatic, Tray::Main, Tray::Photos]
    );
}

#[test]
fn a_service_without_printers_has_none() {
    let cups = Cups::raw(|asked| vec![Step::Send(recorded(asked, "no-printers")), Step::Hang]);

    assert_eq!(cups.printing().printers().unwrap(), []);
}

#[test]
fn words_that_would_turn_the_line_around_are_taken_out() {
    let cups = Cups::having(
        "[printer]\nprinter-name name One\n\
         printer-info text-in-a-language Dru\u{202e}karka\u{1b}[2J\u{7}\n",
    );

    assert_eq!(
        cups.printing().printer("One").unwrap().called,
        "Drukarka[2J"
    );
}

#[test]
fn a_printer_that_is_not_there_is_said_to_be_missing() {
    let cups = Cups::having(OFFICE);

    assert!(matches!(
        cups.printing().printer("Attic"),
        Err(vde_printing::Error::NoSuchPrinter { name }) if name == "Attic"
    ));
}
