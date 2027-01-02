use std::{
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    sync::mpsc::Receiver,
    time::Duration,
};

use vde_printing::{Around, Error, Found, Printing, Reached, Told};
use zbus::{Connection, OwnedObjectPath, block_on, connection::Builder, fdo, interface};

use crate::world::{Cups, Folder, GET_DEVICES, Step, heard, next, recorded};

const BROWSER: &str = "org.freedesktop.Avahi.ServiceBrowser";
const LOCAL: u32 = 8;
const CABLE: i32 = 1;
const WIRE: i32 = 2;

type Resolved = (
    i32,
    i32,
    String,
    String,
    String,
    String,
    i32,
    String,
    u16,
    Vec<Vec<u8>>,
    u32,
);

struct Bus {
    daemon: Child,
    avahi: Connection,
    folder: Folder,
}

struct Avahi;

fn words(name: &str) -> (u16, u32, &'static [&'static str]) {
    match name {
        "Study Printer" => (
            631,
            0,
            &[
                "txtvers=1",
                "rp=ipp/print",
                "ty=Example Jet 4000",
                "note=By the window",
                "pdl=application/postscript,image/urf",
                "UUID=e8d4a350-fafc-355d-747c-e485e7ff9477",
                "Color=T",
                "Duplex=F",
                "no value",
            ],
        ),
        "Example USB" => (60_000, LOCAL, &["ty=Example USB 1", "pdl=image/pwg-raster"]),
        "App" => (8_631, LOCAL, &["ty=App", "pdl=application/pdf"]),
        "Study @ here" => (631, LOCAL, &["rp=printers/Study", "pdl=application/pdf"]),
        "Old one" => (631, 0, &["rp=ipp/print", "pdl=application/postscript"]),
        "Not over IPP" => (0, 0, &[]),
        _ => panic!("{name}"),
    }
}

#[interface(name = "org.freedesktop.Avahi.Server")]
impl Avahi {
    fn service_browser_new(
        &self,
        _wire: i32,
        _protocol: i32,
        kind: &str,
        _domain: &str,
        _flags: u32,
    ) -> OwnedObjectPath {
        OwnedObjectPath::try_from(format!("/browser/{}", kind.replace(['.', '_'], ""))).unwrap()
    }

    #[expect(clippy::too_many_arguments, reason = "this is how Avahi is asked")]
    async fn resolve_service(
        &self,
        wire: i32,
        protocol: i32,
        name: String,
        kind: String,
        domain: String,
        _wanted: i32,
        _flags: u32,
    ) -> fdo::Result<Resolved> {
        if name == "Silent" {
            std::future::pending::<()>().await;
        }

        if name == "Lost" {
            return Err(fdo::Error::Failed("Timeout reached".to_owned()));
        }

        let (port, flags, words) = words(&name);

        Ok((
            wire,
            protocol,
            name,
            kind,
            domain,
            "printer.local".to_owned(),
            0,
            "192.0.2.7".to_owned(),
            port,
            words.iter().map(|word| word.as_bytes().to_vec()).collect(),
            flags,
        ))
    }
}

impl Bus {
    fn new() -> Self {
        let folder = Folder::new();
        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address"])
            .arg(format!(
                "--address=unix:path={}/bus",
                folder.path().display()
            ))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut address = String::new();

        BufReader::new(daemon.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();

        let avahi = block_on(
            Builder::address(address.trim())
                .name("org.freedesktop.Avahi")
                .serve_at("/", Avahi)
                .build(),
        )
        .unwrap();

        Self {
            daemon,
            avahi,
            folder,
        }
    }

    fn printing(&self) -> Printing {
        Printing::at(self.folder.place())
    }

    fn says(&self, member: &str, name: &str, kind: &str, wire: i32) {
        block_on(self.avahi.emit_signal(
            None::<&str>,
            format!("/browser/{}", kind.replace(['.', '_'], "")).as_str(),
            BROWSER,
            member,
            &(wire, 0, name, kind, "local", 0_u32),
        ))
        .unwrap();
    }

    fn has_told_all(&self, kind: &str) {
        block_on(self.avahi.emit_signal(
            None::<&str>,
            format!("/browser/{}", kind.replace(['.', '_'], "")).as_str(),
            BROWSER,
            "AllForNow",
            &(),
        ))
        .unwrap();
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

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
    let bus = Bus::new();
    let (_listening, told) = heard(|told| bus.printing().look_around(told));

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
        bus.says("ItemNew", name, kind, wire);
    }

    bus.has_told_all("_ipp._tcp");
    bus.has_told_all("_ipps._tcp");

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

    bus.says("ItemRemove", "Old one", "_ipp._tcp", WIRE);
    until_told(&told, |around| around.printers.len() == 3);

    bus.says("ItemRemove", "Study Printer", "_ipps._tcp", WIRE);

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
    let bus = Bus::new();
    let (_listening, told) = heard(|told| bus.printing().look_around(told));

    until_told(&told, |_| true);
    bus.says("ItemNew", "Study Printer", "_ipp._tcp", WIRE);
    bus.says("ItemNew", "App", "_ipp._tcp", WIRE);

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
    let bus = Bus::new();
    let (listening, told) = heard(|told| bus.printing().look_around(told));

    until_told(&told, |_| true);
    bus.says("ItemNew", "Silent", "_ipp._tcp", WIRE);
    bus.says("ItemNew", "App", "_ipp._tcp", WIRE);
    bus.has_told_all("_ipp._tcp");
    bus.has_told_all("_ipps._tcp");

    assert!(until_told(&told, |around| around.printers.len() == 1).still_looking);

    bus.says("ItemRemove", "Silent", "_ipp._tcp", WIRE);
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
