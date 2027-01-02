use std::{fs, os::unix::fs::PermissionsExt};

use vde_printing::{Chosen, Colour, Error, For, Paper, Quality, Sides, Subject, Tray};

use crate::world::{
    ADD_CLASS, ADD_PRINTER, Asked, Cups, FINE, GET_FILE, GET_PRINTERS, SET_DEFAULT, Step, fine,
    http, message, recorded,
};

const MINE: &str = "home/.cups/lpoptions";
const OFFICE: &str = "
[printer]
printer-name name Office
printer-type integer 131072
media-supported keyword iso_a4_210x297mm | na_letter_8.5x11in | iso_a5_148x210mm | \
custom_min_76.2x127mm | custom_max_216x356mm
media-default keyword na_letter_8.5x11in
media-ready keyword iso_a4_210x297mm
sides-supported keyword one-sided | two-sided-long-edge | two-sided-short-edge
sides-default keyword one-sided
print-color-mode-supported keyword auto | color | monochrome | bi-level
print-color-mode-default keyword auto
print-quality-supported enum 3 | 4 | 5
print-quality-default enum 4
media-source-supported keyword auto | main | tray-2 | by-pass
media-col-default begin
media-size begin
x-dimension integer 21590
y-dimension integer 27940
end
media-source keyword tray-2
end
media-default keyword iso_a5_148x210mm
[printer]
printer-name name Kitchen
printer-type integer 1
sides-supported keyword one-sided | two-sided-long-edge
";

fn four(cups: &Cups) -> [(Option<String>, Option<String>); 5] {
    let choices = cups.printing().printer("Office").unwrap().choices;
    let named = |paper: Option<Paper>| paper.map(|paper| paper.name);

    fn shown<T: std::fmt::Debug>(one: Option<T>) -> Option<String> {
        one.map(|one| format!("{one:?}"))
    }

    [
        (named(choices.paper.mine), named(choices.paper.of_everyone)),
        (shown(choices.sides.mine), shown(choices.sides.of_everyone)),
        (
            shown(choices.colour.mine),
            shown(choices.colour.of_everyone),
        ),
        (
            shown(choices.quality.mine),
            shown(choices.quality.of_everyone),
        ),
        (shown(choices.tray.mine), shown(choices.tray.of_everyone)),
    ]
}

fn both(mine: Option<&str>, of_everyone: &str) -> (Option<String>, Option<String>) {
    (mine.map(str::to_owned), Some(of_everyone.to_owned()))
}

fn a4(cups: &Cups) -> Chosen {
    Chosen::Paper(
        cups.printing()
            .printer("Office")
            .unwrap()
            .choices
            .paper
            .offered[0]
            .clone(),
    )
}

fn every(cups: &Cups) -> [Chosen; 5] {
    [
        a4(cups),
        Chosen::Sides(Sides::BothTurnedOverTheLongEdge),
        Chosen::Colour(Colour::Monochrome),
        Chosen::Quality(Quality::Best),
        Chosen::Tray(Tray::Main),
    ]
}

#[test]
fn what_a_printer_offers_and_what_is_usual_is_read() {
    let cups = Cups::having(OFFICE);
    let choices = cups.printing().printer("Office").unwrap().choices;

    assert_eq!(choices.paper.offered.len(), 3);
    assert_eq!(choices.paper_loaded, choices.paper.offered[..1]);
    assert_eq!(
        choices.colour.offered,
        [
            Colour::AsTheDocumentIs,
            Colour::InColour,
            Colour::Monochrome
        ]
    );
    assert_eq!(
        choices.tray.offered,
        [
            Tray::Automatic,
            Tray::Main,
            Tray::Numbered(2),
            Tray::Written("by-pass".to_owned())
        ]
    );
    assert!(choices.paper.is_offered());
    assert_eq!(
        four(&cups),
        [
            both(None, "Letter"),
            both(None, "One"),
            both(None, "AsTheDocumentIs"),
            both(None, "Normal"),
            both(None, "Numbered(2)"),
        ]
    );
}

#[test]
fn the_choices_of_one_person_are_kept_in_their_own_file() {
    let cups = Cups::having(OFFICE);
    let printing = cups.printing();

    for chosen in every(&cups) {
        printing.choose("Office", &chosen, For::Me).unwrap();
    }

    assert_eq!(
        cups.folder.read(MINE),
        "Dest Office sides=two-sided-long-edge print-color-mode=monochrome print-quality=5 \
         media=iso_a4_210x297mm media-col={media-source=main}\n"
    );
    assert!(!cups.was_asked(ADD_PRINTER));
    assert_eq!(
        four(&cups),
        [
            both(Some("A4"), "Letter"),
            both(Some("BothTurnedOverTheLongEdge"), "One"),
            both(Some("Monochrome"), "AsTheDocumentIs"),
            both(Some("Best"), "Normal"),
            both(Some("Main"), "Numbered(2)"),
        ]
    );

    let folder = fs::metadata(cups.folder.path().join("home/.cups")).unwrap();

    assert_eq!(folder.permissions().mode() & 0o777, 0o700);

    for subject in [
        Subject::Paper,
        Subject::Sides,
        Subject::Colour,
        Subject::Quality,
        Subject::Tray,
    ] {
        printing.forget_my_choice("Office", subject).unwrap();
    }

    assert_eq!(cups.folder.read(MINE), "");
    assert_eq!(four(&cups)[0], both(None, "Letter"));
}

#[test]
fn choices_written_by_other_programs_are_understood_and_replaced() {
    let cups = Cups::having(OFFICE);

    cups.folder.write(
        MINE,
        "Dest Office PageSize=A4 Duplex=DuplexTumble ColorModel=Gray cupsPrintQuality=Draft \
         InputSlot=Tray2 number-up=2\n",
    );
    cups.folder.write(
        "lpoptions",
        "Dest Office media=A5 sides=two-sided-long-edge\n",
    );

    assert_eq!(
        four(&cups),
        [
            both(Some("A4"), "A5"),
            both(
                Some("BothTurnedOverTheShortEdge"),
                "BothTurnedOverTheLongEdge"
            ),
            both(Some("Monochrome"), "AsTheDocumentIs"),
            both(Some("Draft"), "Normal"),
            both(Some("Numbered(2)"), "Numbered(2)"),
        ]
    );

    cups.printing()
        .choose("Office", &Chosen::Sides(Sides::One), For::Me)
        .unwrap();

    assert_eq!(
        cups.folder.read(MINE),
        "Dest Office PageSize=A4 ColorModel=Gray cupsPrintQuality=Draft InputSlot=Tray2 \
         number-up=2 sides=one-sided\n"
    );
}

#[test]
fn the_file_keeps_its_place_and_its_rights_when_it_is_written() {
    let cups = Cups::having(OFFICE);
    let real = cups.folder.path().join("kept/options");
    let link = cups.folder.path().join(MINE);

    cups.folder.write("kept/options", "Dest Attic media=A4\n");
    fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();

    cups.printing().make_default("Office", For::Me).unwrap();

    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(
        fs::metadata(&real).unwrap().permissions().mode() & 0o777,
        0o640
    );
    assert_eq!(
        cups.folder.read("kept/options"),
        "Dest Attic media=A4\nDefault Office\n"
    );
    assert_eq!(fs::read_dir(real.parent().unwrap()).unwrap().count(), 1);
}

#[test]
fn the_choices_of_everyone_are_asked_of_the_service() {
    let cups = Cups::having(OFFICE);

    for (chosen, asked) in every(&cups).into_iter().zip([
        "media-default=iso_a4_210x297mm",
        "sides-default=two-sided-long-edge",
        "print-color-mode-default=monochrome",
        "print-quality-default=5",
        "media-col-default={media-source=main}",
    ]) {
        cups.printing()
            .choose("Office", &chosen, For::Everyone)
            .unwrap();

        let last = cups.last(ADD_PRINTER);

        assert_eq!(last.in_group(4), [asked]);
        assert_eq!(last.one("printer-uri"), "ipp://localhost/printers/Office");
    }

    assert_eq!(cups.folder.read(MINE), "");

    cups.printing()
        .choose("Kitchen", &Chosen::Sides(Sides::One), For::Everyone)
        .unwrap();

    assert_eq!(
        cups.last(ADD_CLASS).one("printer-uri"),
        "ipp://localhost/classes/Kitchen"
    );
}

#[test]
fn the_description_of_the_printer_is_changed_with_the_choice_of_everyone() {
    const DESCRIPTION: &str = "*PPD-Adobe: \"4.3\"\n*DefaultDuplex: None\n\
                               *Duplex None/Off: \"\"\n*Duplex DuplexNoTumble/On: \"\"\n";

    let cups = Cups::raw(|asked| {
        vec![Step::Send(if asked.operation == GET_FILE {
            http(200, "", DESCRIPTION.as_bytes())
        } else {
            fine(&message(asked, FINE, OFFICE))
        })]
    });
    let both_sides = Chosen::Sides(Sides::BothTurnedOverTheLongEdge);

    cups.printing()
        .choose("Office", &both_sides, For::Everyone)
        .unwrap();

    assert!(
        cups.last(GET_FILE)
            .head
            .starts_with("GET /printers/Office.ppd HTTP/1.1\r\n")
    );
    assert_eq!(
        String::from_utf8(cups.last(ADD_PRINTER).document).unwrap(),
        DESCRIPTION.replace("DefaultDuplex: None", "DefaultDuplex: DuplexNoTumble")
    );

    cups.printing()
        .choose("Office", &Chosen::Sides(Sides::One), For::Everyone)
        .unwrap();

    assert!(cups.last(ADD_PRINTER).document.is_empty());
}

#[test]
fn what_cups_answers_after_the_choices_of_everyone_were_set_is_read() {
    let cups = Cups::raw(|asked| {
        let recorded = recorded(asked, "defaults-set");
        let at = recorded
            .windows(18)
            .position(|some| some == b"\x04\x34\x00\x11media-col-defa")
            .unwrap();

        let named = [
            crate::world::encoded(
                "[printer]\nprinter-name name Office\n\
                 media-supported keyword iso_a4_210x297mm\nmedia-source-supported keyword main",
            ),
            recorded[at + 1..].to_vec(),
        ]
        .concat();
        let mut body = message(asked, FINE, "");

        body.pop();
        body.extend(named);

        vec![Step::Send(fine(&body))]
    });

    assert_eq!(
        four(&cups),
        [
            both(None, "A4"),
            both(None, "BothTurnedOverTheLongEdge"),
            both(None, "Monochrome"),
            both(None, "Best"),
            both(None, "Main"),
        ]
    );
}

#[test]
fn what_the_printer_does_not_offer_is_not_chosen() {
    let cups = Cups::having(OFFICE);

    for whose in [For::Me, For::Everyone] {
        for chosen in [
            Chosen::Tray(Tray::Top),
            Chosen::Tray(Tray::Written("x y}".to_owned())),
        ] {
            assert!(matches!(
                cups.printing().choose("Office", &chosen, whose),
                Err(Error::NotAChoice { .. })
            ));
        }
    }

    assert!(!cups.was_asked(ADD_PRINTER));
    assert_eq!(cups.folder.read(MINE), "");
}

#[test]
fn a_word_that_would_break_the_file_is_not_written_even_if_offered() {
    let cups = Cups::having(
        "[printer]\nprinter-name name Office\n\
         media-source-supported keyword a b}\u{20}#x | main",
    );
    let offered = cups
        .printing()
        .printer("Office")
        .unwrap()
        .choices
        .tray
        .offered;

    assert!(matches!(
        cups.printing()
            .choose("Office", &Chosen::Tray(offered[0].clone()), For::Me),
        Err(Error::NotAChoice { .. })
    ));
}

#[test]
fn ones_own_default_goes_before_that_of_everyone() {
    let cups = Cups::having(OFFICE);
    let printing = cups.printing();
    let defaults = || {
        printing
            .printers()
            .unwrap()
            .into_iter()
            .map(|printer| (printer.is_default, printer.is_default_of_everyone))
            .collect::<Vec<_>>()
    };

    assert_eq!(defaults(), [(true, true), (false, false)]);

    printing.make_default("Kitchen", For::Me).unwrap();

    assert_eq!(cups.folder.read(MINE), "Default Kitchen\n");
    assert_eq!(defaults(), [(false, true), (true, false)]);

    printing.forget_my_default().unwrap();

    assert_eq!(defaults(), [(true, true), (false, false)]);

    cups.folder.write("lpoptions", "Default Kitchen\n");

    assert_eq!(defaults(), [(false, false), (true, true)]);

    cups.folder.write(MINE, "Default Long_gone\n");

    assert_eq!(defaults(), [(false, false), (true, true)]);
}

#[test]
fn the_default_of_everyone_is_asked_of_the_service() {
    let cups = Cups::having(OFFICE);

    cups.printing()
        .make_default("Kitchen", For::Everyone)
        .unwrap();

    assert_eq!(
        cups.last(SET_DEFAULT).one("printer-uri"),
        "ipp://localhost/classes/Kitchen"
    );
    assert_eq!(cups.folder.read(MINE), "");
}

#[test]
fn a_person_without_a_home_is_told_that_nothing_can_be_kept() {
    let cups = Cups::having(OFFICE);
    let mut place = cups.folder.place();

    place.own_options = None;

    assert!(matches!(
        vde_printing::Printing::at(place).make_default("Office", For::Me),
        Err(Error::NoHome)
    ));
}

#[test]
fn a_file_that_cannot_be_read_is_not_written_over() {
    let cups = Cups::having(OFFICE);

    fs::create_dir_all(cups.folder.path().join(MINE)).unwrap();

    assert_eq!(cups.printing().printers().unwrap().len(), 2);
    assert!(matches!(
        cups.printing().make_default("Office", For::Me),
        Err(Error::NotRead { .. })
    ));

    fs::remove_dir(cups.folder.path().join(MINE)).unwrap();
    fs::File::create(cups.folder.path().join(MINE))
        .unwrap()
        .set_len(2 * 1024 * 1024)
        .unwrap();

    assert!(matches!(
        cups.printing().make_default("Office", For::Me),
        Err(Error::TooLarge { .. })
    ));
}

#[test]
fn nothing_of_the_person_is_asked_but_their_name() {
    let cups = Cups::having(OFFICE);
    let asked: fn(&Asked) -> bool = |asked| asked.one("requesting-user-name") == "person";

    cups.printing().printers().unwrap();

    let last = cups.last(GET_PRINTERS);

    assert!(asked(&last));
    assert!(last.head.contains(concat!(
        "User-Agent: vde-printing/",
        env!("CARGO_PKG_VERSION"),
        "\r\n"
    )));
    assert_eq!(
        last.said
            .iter()
            .map(|(_, name, _)| name.as_str())
            .collect::<Vec<_>>(),
        [
            "attributes-charset",
            "attributes-natural-language",
            "requesting-user-name",
            "requested-attributes"
        ]
    );
}
