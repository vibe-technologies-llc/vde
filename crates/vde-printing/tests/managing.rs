use std::fs;

use vde_printing::{Address, Chosen, Error, For, NewPrinter, Printing, Sides};

use crate::world::{
    ACCEPT_JOBS, ADD_CLASS, ADD_PRINTER, CANCEL_JOB, Cups, DELETE_CLASS, DELETE_PRINTER, FINE,
    GET_PRINTERS, PAUSE_PRINTER, PRINT_JOB, REJECT_JOBS, RESUME_PRINTER, Step, http, recorded,
};

const PRINTERS: &str = "
[printer]
printer-name name Office
printer-type integer 0
media-supported keyword iso_a4_210x297mm | iso_a5_148x210mm
media-default keyword iso_a4_210x297mm
sides-supported keyword one-sided | two-sided-long-edge
media-source-supported keyword auto | main
print-color-mode-supported keyword color | monochrome
print-quality-supported enum 3 | 5
[printer]
printer-name name Łazienka
printer-type integer 1
";
const MINE: &str = "home/.cups/lpoptions";

fn attic() -> NewPrinter {
    NewPrinter {
        name: "Attic".to_owned(),
        called: "Attic, by the stairs".to_owned(),
        place: "Attic".to_owned(),
        address: Address::typed("attic.example").unwrap(),
    }
}

fn answering(operation: u16, recording: &'static str) -> Cups {
    Cups::raw(move |asked| {
        if asked.operation == operation {
            return vec![Step::Send(recorded(asked, recording)), Step::Hang];
        }

        vec![Step::Send(crate::world::fine(&crate::world::message(
            asked, FINE, PRINTERS,
        )))]
    })
}

fn refusing(status: u16) -> Cups {
    Cups::answering(move |asked| match asked.operation {
        GET_PRINTERS => (FINE, PRINTERS.to_owned()),
        _ => (status, "status-message text Said so.".to_owned()),
    })
}

#[test]
fn a_printer_is_added_without_a_driver_and_not_shared() {
    let cups = answering(ADD_PRINTER, "added");

    cups.printing().add(&attic()).unwrap();

    let asked = cups.last(ADD_PRINTER);

    assert!(asked.is_signed());
    assert_eq!(asked.one("printer-uri"), "ipp://localhost/printers/Attic");
    assert_eq!(
        asked.in_group(4),
        [
            "device-uri=ipp://attic.example/ipp/print",
            "ppd-name=everywhere",
            "printer-info=Attic, by the stairs",
            "printer-location=Attic",
            "printer-is-shared=false",
            "printer-is-accepting-jobs=true",
            "printer-state=3",
        ]
    );
}

#[test]
fn a_printer_that_cannot_be_reached_is_told_and_not_added() {
    let cups = answering(ADD_PRINTER, "add-unreachable");

    assert!(matches!(
        cups.printing().add(&attic()),
        Err(Error::PrinterNotReached { said }) if said.contains("Unable to connect")
    ));
}

#[test]
fn a_name_that_is_taken_or_is_none_never_reaches_the_service() {
    let cups = Cups::having(PRINTERS);

    for (name, is_taken) in [
        ("office", true),
        ("Łazienka", true),
        ("a b", false),
        ("", false),
    ] {
        let told = cups.printing().add(&NewPrinter {
            name: name.to_owned(),
            ..attic()
        });

        assert!(
            matches!(
                (&told, is_taken),
                (Err(Error::NameTaken { .. }), true) | (Err(Error::NotAName { .. }), false)
            ),
            "{name}: {told:?}"
        );
    }

    assert!(!cups.was_asked(ADD_PRINTER));
}

#[test]
fn an_address_typed_by_hand_is_one_of_a_printer_or_none() {
    for (typed, told) in [
        ("192.0.2.7", "ipp://192.0.2.7/ipp/print"),
        (" printer.local:631 ", "ipp://printer.local:631/ipp/print"),
        (
            "IPPS://[2001:db8::1]/ipp/one",
            "ipps://[2001:db8::1]/ipp/one",
        ),
    ] {
        assert_eq!(Address::typed(typed).unwrap().to_string(), told);
    }

    for typed in [
        "",
        "/",
        "file:///etc/passwd",
        "http://printer/",
        "usb://x",
        "a b",
        "user@host",
        "-oops",
        "host/a b",
    ] {
        assert_eq!(Address::typed(typed), None, "{typed}");
    }
}

#[test]
fn a_printer_is_removed_and_is_ones_own_default_no_more() {
    let cups = Cups::having(PRINTERS);

    cups.folder.write(
        MINE,
        "Default Office media=A4\nDest Attic sides=one-sided\n",
    );
    cups.printing().remove("Office").unwrap();

    assert_eq!(
        cups.last(DELETE_PRINTER).one("printer-uri"),
        "ipp://localhost/printers/Office"
    );
    assert_eq!(
        cups.folder.read(MINE),
        "Dest Office media=A4\nDest Attic sides=one-sided\n"
    );

    cups.printing().remove("Łazienka").unwrap();

    assert_eq!(
        cups.last(DELETE_CLASS).one("printer-uri"),
        "ipp://localhost/classes/%C5%81azienka"
    );
}

#[test]
fn a_printer_is_called_something_else_and_keeps_its_name() {
    let cups = Cups::having(PRINTERS);

    cups.printing()
        .rename("Office", "Biuro na piętrze")
        .unwrap();

    let asked = cups.last(ADD_PRINTER);

    assert_eq!(asked.one("printer-uri"), "ipp://localhost/printers/Office");
    assert_eq!(asked.in_group(4), ["printer-info=Biuro na piętrze"]);

    cups.printing().rename("Łazienka", "Both").unwrap();

    assert_eq!(cups.last(ADD_CLASS).in_group(4), ["printer-info=Both"]);
}

#[test]
fn one_that_is_not_there_is_never_made_by_renaming_it() {
    let cups = Cups::having(PRINTERS);

    for told in [
        cups.printing().rename("Attic", "Loft"),
        cups.printing().make_default("Attic", For::Me),
        cups.printing()
            .choose("Attic", &Chosen::Sides(Sides::One), For::Everyone),
    ] {
        assert!(matches!(told, Err(Error::NoSuchPrinter { name }) if name == "Attic"));
    }

    assert!(!cups.was_asked(ADD_PRINTER));
    assert_eq!(cups.folder.read(MINE), "");
}

#[test]
fn a_printer_is_paused_resumed_closed_and_opened() {
    let cups = Cups::having(PRINTERS);
    let printing = cups.printing();

    printing.pause("Office").unwrap();
    printing.resume("Office").unwrap();
    printing.take_jobs("Office", false).unwrap();
    printing.take_jobs("Office", true).unwrap();

    for operation in [PAUSE_PRINTER, RESUME_PRINTER, REJECT_JOBS, ACCEPT_JOBS] {
        assert_eq!(
            cups.last(operation).one("printer-uri"),
            "ipp://localhost/printers/Office"
        );
    }
}

#[test]
fn every_refusal_has_its_own_error() {
    for (status, expected) in [
        (0x0401, "SignInNeeded"),
        (0x0402, "SignInNeeded"),
        (0x0403, "SignInNeeded"),
        (0x0404, "NotPossible { said: \"Said so.\" }"),
        (0x0406, "NoSuchPrinter { name: \"Office\" }"),
        (0x0504, "PrinterNotReached { said: \"Said so.\" }"),
        (0x0506, "TakesNoJobs { name: \"Office\" }"),
        (
            0x0500,
            "Refused { status: Status(1280), said: \"Said so.\" }",
        ),
    ] {
        let cups = refusing(status);
        let error = cups.printing().pause("Office").unwrap_err();

        assert_eq!(format!("{error:?}"), expected);
    }
}

#[test]
fn a_person_who_may_not_manage_printers_is_told_to_sign_in() {
    let cups = answering(PAUSE_PRINTER, "forbidden");

    assert!(matches!(
        cups.printing().pause("Office"),
        Err(Error::SignInNeeded)
    ));
}

#[test]
fn a_certificate_of_the_service_is_shown_where_the_socket_is_not_enough() {
    let cups = Cups::raw(|asked| {
        let is_shown = asked
            .head
            .contains("\r\nAuthorization: Local 0123456789abcdef\r\n");

        vec![Step::Send(if is_shown {
            crate::world::fine(&crate::world::message(asked, FINE, PRINTERS))
        } else {
            http(
                401,
                "WWW-Authenticate: Basic realm=\"CUPS\", PeerCred, Local trc=\"y\"\r\n",
                b"",
            )
        })]
    });

    assert!(matches!(
        cups.printing().pause("Office"),
        Err(Error::SignInNeeded)
    ));

    cups.folder.write("certificate", "0123456789abcdef");
    cups.printing().pause("Office").unwrap();

    cups.folder.write("certificate", "bad\r\nX-Header: 1");

    assert!(matches!(
        cups.printing().pause("Office"),
        Err(Error::SignInNeeded)
    ));
}

#[test]
fn a_name_that_would_break_the_line_is_not_sent() {
    let cups = Cups::having(PRINTERS);
    let mut place = cups.folder.place();

    place.person = Some("a\r\nX-Header: 1".to_owned());

    Printing::at(place).printers().unwrap();

    assert!(!cups.last(GET_PRINTERS).head.contains("X-Header"));
    assert!(!cups.last(GET_PRINTERS).head.contains("Authorization"));
}

#[test]
fn a_socket_one_may_not_open_is_told_apart() {
    use std::os::unix::fs::PermissionsExt;

    let cups = Cups::having(PRINTERS);

    fs::set_permissions(cups.socket(), fs::Permissions::from_mode(0o0)).unwrap();

    assert!(matches!(
        cups.printing().printers(),
        Err(Error::NotAllowed { .. })
    ));
}

#[test]
fn a_test_page_is_printed_as_the_person_prints() {
    let cups = answering(PRINT_JOB, "printed");

    cups.folder.write(
        MINE,
        "Dest Office media=iso_a5_148x210mm sides=one-sided print-quality=5 \
         print-color-mode=monochrome media-col={media-source=main}\n",
    );

    assert_eq!(
        cups.printing().print_test_page("Office", "Próba").unwrap(),
        1
    );

    let asked = cups.last(PRINT_JOB);
    let page = String::from_utf8(asked.document.clone()).unwrap();

    assert_eq!(asked.one("job-name"), "Próba");
    assert_eq!(asked.one("document-format"), "application/pdf");
    assert_eq!(
        asked.in_group(2),
        [
            "media=iso_a5_148x210mm",
            "sides=one-sided",
            "print-color-mode=monochrome",
            "print-quality=5",
            "media-col={ media-source main }",
        ]
    );
    assert!(page.starts_with("%PDF-1.4\n") && page.ends_with("%%EOF\n"));
    assert!(page.contains("/MediaBox [0 0 419.53 595.28]"));
}

#[test]
fn a_test_page_leaves_to_the_service_what_the_person_did_not_choose() {
    let cups = answering(PRINT_JOB, "printed");

    cups.printing().print_test_page("Office", "Test").unwrap();

    assert!(cups.last(PRINT_JOB).in_group(2).is_empty());
    assert!(!cups.was_asked(CANCEL_JOB));
}

#[test]
fn an_address_is_read_again_only_as_a_printer_is_reached() {
    let long = format!("dnssd://{}._ipp._tcp.local/", "a".repeat(600));

    for address in [
        "ipp://192.0.2.7/ipp/print",
        "ipps://[2001:db8::1]/ipp/one",
        "dnssd://Study%20Printer._ipps._tcp.local/?uuid=e8d4a350-fafc-355d-747c-e485e7ff9477",
        "dnssd://App._ipp._tcp.local/",
    ] {
        assert_eq!(Address::read(address).unwrap().to_string(), address);
    }

    for address in [
        "",
        "192.0.2.7",
        "file:///etc/shadow",
        "usb://Example/LaserJet?serial=1",
        "socket://192.0.2.7:9100/",
        "beh:/1/3/5/ipp://192.0.2.7/",
        "ipp://somebody:word@192.0.2.7/ipp/print",
        "ipp://192.0.2.7/ipp/print more",
        "ipp://192.0.2.\u{202e}7/ipp/print",
        "dnssd://",
        "dnssd://App/",
        "dnssd://App._ipp._tcp.local",
        "dnssd://._ipp._tcp.local/",
        "dnssd://App._http._tcp.local/",
        "dnssd://App._ipp._tcp.local/cups",
        "dnssd://App._ipp._tcp.local/?uuid=",
        "dnssd://App._ipp._tcp.local/?uuid=1&more=2",
        "dnssd://A pp._ipp._tcp.local/",
        long.as_str(),
    ] {
        assert!(Address::read(address).is_none(), "{address}");
    }
}
