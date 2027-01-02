use std::{
    fs,
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
};

use vde_printing::stand_in::{Cups, Folder, PAUSE_PRINTER};
use vde_work::{PrintingErrand, PrintingTrouble};

const WALLS: &str = "/usr/bin/bwrap";
const OFFICE: &str = "[printer]\nprinter-name name Office\nprinter-type integer 0";

fn asked_as_root(
    system: &Cups,
    decoy: &Cups,
    home: &Folder,
    errand: &PrintingErrand,
) -> Result<(), PrintingTrouble> {
    let home = home.path();
    let mut helper = Command::new(WALLS)
        .args(["--unshare-all", "--die-with-parent", "--uid", "0"])
        .args(["--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc"])
        .args(["--tmpfs", "/run", "--dir", "/run/cups"])
        .arg("--bind")
        .args([home, home])
        .arg("--bind")
        .args([system.socket().as_path(), Path::new("/run/cups/cups.sock")])
        .args([env!("CARGO_BIN_EXE_vde-helper"), "printing", "en"])
        .env("CUPS_SERVER", decoy.socket())
        .env("HOME", home)
        .env("USER", "somebody")
        .env("LOGNAME", "somebody")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();

    let bytes = postcard::to_stdvec(errand).unwrap();
    let mut asks = helper.stdin.take().unwrap();
    let mut answer = Vec::new();

    asks.write_all(&(bytes.len() as u64).to_le_bytes()).unwrap();
    asks.write_all(&bytes).unwrap();
    helper
        .stdout
        .take()
        .unwrap()
        .read_to_end(&mut answer)
        .unwrap();

    assert!(helper.wait().unwrap().success());

    postcard::from_bytes(&answer[8..]).unwrap()
}

#[test]
fn the_helper_speaks_as_root_to_the_system_alone_whatever_surrounds_it() {
    if !Path::new(WALLS).exists() {
        println!("no bubblewrap is installed here");
        return;
    }

    let system = Cups::having(OFFICE);
    let decoy = Cups::having(OFFICE);
    let home = Folder::new();
    let pause = |name: &str| PrintingErrand::Pause {
        name: name.to_owned(),
    };

    let asked = |errand: &PrintingErrand| asked_as_root(&system, &decoy, &home, errand);

    assert_eq!(asked(&pause("../etc")), Err(PrintingTrouble::NotAName));
    assert!(system.asked.lock().is_empty());

    assert_eq!(asked(&pause("Office")), Ok(()));

    let told = system.last(PAUSE_PRINTER);

    assert_eq!(told.one("requesting-user-name"), "root");
    assert!(told.head.contains("\r\nAuthorization: PeerCred root\r\n"));

    assert!(decoy.asked.lock().is_empty());
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
}
