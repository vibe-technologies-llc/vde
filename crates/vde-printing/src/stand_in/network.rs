use std::{
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
};

use zbus::{Connection, OwnedObjectPath, block_on, connection::Builder, fdo, interface};

use super::Folder;
use crate::{Place, Printing};

const BROWSER: &str = "org.freedesktop.Avahi.ServiceBrowser";
const LOCAL: u32 = 8;
pub const CABLE: i32 = 1;
pub const WIRE: i32 = 2;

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

pub struct Network {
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

impl Default for Network {
    fn default() -> Self {
        Self::new()
    }
}

impl Network {
    pub fn new() -> Self {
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

    pub fn place(&self) -> Place {
        self.folder.place()
    }

    pub fn printing(&self) -> Printing {
        Printing::at(self.place())
    }

    pub fn is_listened_to(&self) -> bool {
        const AVAHI_ITSELF: usize = 1;

        let all: Vec<String> = block_on(self.avahi.call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "ListNames",
            &(),
        ))
        .unwrap()
        .body()
        .deserialize()
        .unwrap();

        all.iter().filter(|name| name.starts_with(':')).count() > AVAHI_ITSELF
    }

    pub fn says(&self, member: &str, name: &str, kind: &str, wire: i32) {
        block_on(self.avahi.emit_signal(
            None::<&str>,
            format!("/browser/{}", kind.replace(['.', '_'], "")).as_str(),
            BROWSER,
            member,
            &(wire, 0, name, kind, "local", 0_u32),
        ))
        .unwrap();
    }

    pub fn goes_away(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }

    pub fn has_told_all(&self, kind: &str) {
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

impl Drop for Network {
    fn drop(&mut self) {
        self.goes_away();
    }
}
