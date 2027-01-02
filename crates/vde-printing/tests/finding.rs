use std::{sync::mpsc::Receiver, time::Duration};

use vde_printing::{Around, Error, Found, Printing, Reached, Told};

use crate::world::{
    CABLE, Cups, Folder, GET_DEVICES, Network, Step, WIRE, heard, next, recorded, until,
};

fn until_told(told: &Receiver<Told<Around>>, is_it: impl Fn(&Around) -> bool) -> Around {
    loop {
        match next(told) {
            Told::Now(around) if is_it(&around) => return around,
            Told::Now(_) => {}
            Told::Ended(ended) => panic!("{ended:?}"),
        }
    }
}

fn named<'a>(around: &'a Around, name: &str) -> &'a Found {
    around
        .printers
        .iter()
        .find(|found| found.called == name)
        .expect("it was found")
}

#[test]
fn printers_around_are_found_told_apart_and_go_again() {
    let network = Network::new();
    let (_listening, told) = heard(|told| network.printing().look_around(told));

    assert!(until_told(&told, |_| true).still_looking);

    for (name, kind, wire) in [
        ("Study Printer", "_ipp._tcp", WIRE),
        ("Study Printer", "_ipps._tcp", WIRE),
        ("Study Printer", "_ipp._tcp", 3),
        ("Example USB", "_ipp._tcp", CABLE),
        ("App", "_ipp._tcp", CABLE),
        ("App", "_ipp._tcp", WIRE),
        ("Study @ here", "_ipp._tcp", WIRE),
        ("Old one", "_ipp._tcp", WIRE),
        ("Not over IPP", "_ipp._tcp", WIRE),
        ("Lost", "_ipp._tcp", WIRE),
    ] {
        network.says("ItemNew", name, kind, wire);
    }

    network.has_told_all("_ipp._tcp");
    network.has_told_all("_ipps._tcp");

    let around = until_told(&told, |around| !around.still_looking);
    let names: Vec<&str> = around
        .printers
        .iter()
        .map(|found| found.called.as_str())
        .collect();

    assert_eq!(names, ["App", "Example USB", "Old one", "Study Printer"]);

    let study = named(&around, "Study Printer");

    assert_eq!(study.model.as_deref(), Some("Example Jet 4000"));
    assert_eq!(study.place.as_deref(), Some("By the window"));
    assert_eq!(study.reached, Reached::OverTheNetwork);
    assert_eq!(
        study.address.to_string(),
        "dnssd://Study%20Printer._ipps._tcp.local/?uuid=e8d4a350-fafc-355d-747c-e485e7ff9477"
    );
    assert!(study.works_without_a_driver);
    assert_eq!(
        (study.prints_colour, study.prints_both_sides),
        (Some(true), Some(false))
    );

    assert_eq!(named(&around, "Example USB").reached, Reached::ByCable);
    assert_eq!(named(&around, "App").reached, Reached::OnThisComputer);
    assert!(!named(&around, "Old one").works_without_a_driver);

    network.says("ItemRemove", "Old one", "_ipp._tcp", WIRE);
    until_told(&told, |around| around.printers.len() == 3);

    network.says("ItemRemove", "Study Printer", "_ipps._tcp", WIRE);

    let around = until_told(&told, |around| {
        named(around, "Study Printer")
            .address
            .to_string()
            .contains("._ipp._tcp.")
    });

    assert_eq!(around.printers.len(), 3);
}

#[test]
fn a_printer_that_was_added_already_is_known_again() {
    let network = Network::new();
    let (_listening, told) = heard(|told| network.printing().look_around(told));

    until_told(&told, |_| true);
    network.says("ItemNew", "Study Printer", "_ipp._tcp", WIRE);
    network.says("ItemNew", "App", "_ipp._tcp", WIRE);

    let around = until_told(&told, |around| around.printers.len() == 2);

    let cups = Cups::having(
        "[printer]\nprinter-name name One\n\
         device-uri uri dnssd://App._ipp._tcp.local/\n\
         [printer]\nprinter-name name Two\n\
         device-uri uri ipps://other/?uuid=E8D4A350-fafc-355d-747c-e485e7ff9477\n\
         [printer]\nprinter-name name Three",
    );
    let printers = cups.printing().printers().unwrap();
    let known = |name: &str| -> Vec<bool> {
        printers
            .iter()
            .map(|printer| named(&around, name).is(printer))
            .collect()
    };

    assert_eq!(known("App"), [true, false, false]);
    assert_eq!(known("Study Printer"), [false, true, false]);
}

#[test]
fn one_that_does_not_answer_keeps_nobody_waiting() {
    let network = Network::new();
    let (listening, told) = heard(|told| network.printing().look_around(told));

    until_told(&told, |_| true);
    network.says("ItemNew", "Silent", "_ipp._tcp", WIRE);
    network.says("ItemNew", "App", "_ipp._tcp", WIRE);
    network.has_told_all("_ipp._tcp");
    network.has_told_all("_ipps._tcp");

    assert!(until_told(&told, |around| around.printers.len() == 1).still_looking);

    network.says("ItemRemove", "Silent", "_ipp._tcp", WIRE);
    until_told(&told, |around| !around.still_looking);
    drop(listening);

    while let Ok(one) = told.recv_timeout(Duration::from_secs(5)) {
        assert!(matches!(one, Told::Now(_)));
    }
}

#[test]
fn a_network_that_cannot_be_looked_over_is_told() {
    let folder = Folder::new();
    let (_listening, told) = heard(|told| Printing::at(folder.place()).look_around(told));

    assert!(matches!(next(&told), Told::Ended(Err(Error::NotLooked(_)))));
}

#[test]
fn what_cups_finds_itself_is_read_and_its_empty_ways_are_passed_over() {
    let cups = Cups::raw(|asked| vec![Step::Send(recorded(asked, "devices")), Step::Hang]);

    assert_eq!(cups.printing().look_as_cups_does().unwrap(), []);

    let cups = Cups::having_devices(
        "[printer]\ndevice-class keyword direct\ndevice-info text Example LaserJet\n\
         device-make-and-model text Example LaserJet 1\n\
         device-uri uri usb://Example/LaserJet?serial=1\n\
         [printer]\ndevice-class keyword network\ndevice-info text Hall\n\
         device-make-and-model text Unknown\ndevice-location text Hall\n\
         device-uri uri dnssd://Hall._ipp._tcp.local/\n\
         [printer]\ndevice-class keyword network\ndevice-uri uri beh\n",
    );
    let found = cups.printing().look_as_cups_does().unwrap();

    assert_eq!(found.len(), 2);
    assert_eq!(found[0].called, "Example LaserJet");
    assert_eq!(found[0].reached, Reached::ByCable);
    assert!(!found[0].works_without_a_driver);
    assert_eq!(found[1].model, None);
    assert_eq!(found[1].place.as_deref(), Some("Hall"));
    assert!(found[1].works_without_a_driver);

    assert_eq!(cups.last(GET_DEVICES).one("include-schemes"), "");
    assert_eq!(cups.printing().look_at_the_cables().unwrap().len(), 2);
    assert_eq!(cups.last(GET_DEVICES).one("include-schemes"), "usb");

    let refused = cups.printing().add(&vde_printing::NewPrinter {
        name: "Laser".to_owned(),
        called: "Laser".to_owned(),
        place: String::new(),
        address: found[0].address.clone(),
    });

    assert!(matches!(refused, Err(Error::NotAnAddress { .. })));
}

#[test]
fn one_who_may_not_ask_cups_to_look_is_told_to_sign_in() {
    let cups = Cups::raw(|asked| vec![Step::Send(recorded(asked, "forbidden"))]);

    assert!(matches!(
        cups.printing().look_as_cups_does(),
        Err(Error::SignInNeeded)
    ));
}

impl Cups {
    fn having_devices(devices: &'static str) -> Self {
        Self::answering(move |asked| match asked.operation {
            GET_DEVICES => (0, devices.to_owned()),
            _ => (0, String::new()),
        })
    }
}

#[test]
fn nobody_looks_around_any_more_once_it_is_put_down() {
    let network = Network::new();

    assert!(!network.is_listened_to());

    let (listening, told) = heard(|told| network.printing().look_around(told));

    until_told(&told, |_| true);

    assert!(network.is_listened_to());

    drop(listening);
    until(|| !network.is_listened_to());
}

#[test]
fn a_network_that_is_looked_over_no_more_is_told() {
    let mut network = Network::new();

    let (_listening, told) = heard(|told| network.printing().look_around(told));

    until_told(&told, |_| true);
    network.goes_away();

    while !matches!(next(&told), Told::Ended(_)) {}
}
