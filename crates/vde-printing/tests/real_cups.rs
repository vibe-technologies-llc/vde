use std::{
    env, fs,
    path::Path,
    process::{Command, Output},
    sync::mpsc::Receiver,
    thread,
    time::Duration,
};

use vde_printing::{
    Activity, Address, Chosen, Error, For, Hold, Job, JobState, NewPrinter, News, Place, Printer,
    Printing, Quality, Reached, Service, Sides, Told, Tray, Whose,
};

use crate::world::{Folder, PERSON, heard};

const PODMAN: &str = "/usr/bin/podman";
const IMAGE: &str = "localhost/cups-of-a-test";
const NAME: &str = "cups-of-a-test";
const A_WHILE: Duration = Duration::from_secs(60);
const MINE: &str = "door/home/.cups/lpoptions";
const JOB_FOR_ROOT: &str = "JOB_FOR_ROOT";

struct Real {
    folder: Folder,
}

impl Real {
    fn begun() -> Self {
        let real = Self {
            folder: Folder::new(),
        };

        for name in [
            "home",
            "config/containers",
            "data",
            "rt",
            "tmp",
            "net",
            "door/bus",
            "door/home",
        ] {
            fs::create_dir_all(real.folder.path().join(name)).expect("a folder of its own");
        }

        fs::copy(
            "/etc/containers/policy.json",
            real.folder.path().join("config/containers/policy.json"),
        )
        .expect("a policy");

        let recipe = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/real");
        let door = real.folder.path().join("door");
        let begin = recipe.join("begin.sh");
        let number = rustix::process::geteuid().as_raw().to_string();

        real.podman(&["build", "--tag", IMAGE, &recipe.display().to_string()]);
        real.podman(&[
            "run",
            "--detach",
            "--name",
            NAME,
            "--network=none",
            "--cap-add=NET_ADMIN",
            "--userns=keep-id",
            "--user=root",
            "--security-opt=label=disable",
            &format!("--volume={}:/door", door.display()),
            &format!("--volume={}:/run/dbus", door.join("bus").display()),
            &format!("--volume={}:/begin.sh:ro", begin.display()),
            IMAGE,
            "bash",
            "/begin.sh",
            &number,
        ]);

        real
    }

    fn place(&self) -> Place {
        let door = self.folder.path().join("door");

        Place {
            socket: door.join("s"),
            certificate: door.join("certificate"),
            person: Some(PERSON.to_owned()),
            own_options: Some(self.folder.path().join(MINE)),
            options_of_everyone: door.join("none"),
            bus: Some(format!(
                "unix:path={}",
                door.join("bus/system_bus_socket").display()
            )),
            patience: Duration::from_secs(30),
            patience_with_a_printer: Duration::from_secs(60),
            pause_at_rest: Duration::from_secs(1),
            lease_of_news: Duration::from_secs(4),
            ..Place::of_this_computer()
        }
    }

    fn podman_with(&self, arguments: &[&str]) -> Output {
        let folder = self.folder.path();

        Command::new(PODMAN)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", folder.join("home"))
            .env("XDG_CONFIG_HOME", folder.join("config"))
            .env("XDG_DATA_HOME", folder.join("data"))
            .env("XDG_RUNTIME_DIR", folder.join("rt"))
            .env("TMPDIR", folder.join("tmp"))
            .arg("--root")
            .arg(folder.join("root"))
            .arg("--runroot")
            .arg(folder.join("run"))
            .arg("--tmpdir")
            .arg(folder.join("rt/libpod-tmp"))
            .arg("--network-config-dir")
            .arg(folder.join("net"))
            .args(["--cgroup-manager", "cgroupfs", "--events-backend", "file"])
            .args(arguments)
            .output()
            .expect("podman runs")
    }

    fn podman(&self, arguments: &[&str]) -> String {
        let told = self.podman_with(arguments);

        assert!(
            told.status.success(),
            "{arguments:?}: {}",
            String::from_utf8_lossy(&told.stderr)
        );
        String::from_utf8_lossy(&told.stdout).into_owned()
    }

    fn inside(&self, command: &str) -> String {
        self.podman(&["exec", NAME, "bash", "-c", command])
    }

    fn inside_as(&self, person: &str, command: &str) -> String {
        self.podman(&[
            "exec",
            "--user",
            person,
            "--env=HOME=/door/home",
            NAME,
            "bash",
            "-c",
            command,
        ])
    }

    fn does_as_root(&self, test: &str, number: u32) {
        let here = env::current_exe().expect("the program of this test");
        let door = self.folder.path().join("door/suite");

        fs::copy(here, door).expect("a copy of the program of this test");

        let told = self.podman(&[
            "exec",
            "--user=root",
            "--env=HOME=/door/home",
            "--env=CUPS_SERVER=/door/nowhere",
            &format!("--env={JOB_FOR_ROOT}={number}"),
            NAME,
            "/door/suite",
            "--exact",
            "--include-ignored",
            test,
        ]);

        assert!(told.contains("1 passed"), "{told}");
    }

    fn may_manage(&self, may: bool) {
        self.inside(if may {
            "usermod --append --groups operators person"
        } else {
            "gpasswd --delete person operators"
        });
    }
}

impl Drop for Real {
    fn drop(&mut self) {
        let of_it = |name: &str| self.folder.path().join(name).display().to_string();

        self.podman_with(&["rm", "--all", "--force", "--time=0"]);
        self.podman_with(&[
            "unshare",
            "rm",
            "-rf",
            &of_it("root"),
            &of_it("run"),
            &of_it("door"),
        ]);
        self.podman_with(&["system", "migrate"]);

        let _ = Command::new("/usr/bin/pkill")
            .args(["--signal", "KILL", "--full"])
            .arg(format!("{}/", self.folder.path().display()))
            .status();
    }
}

fn in_time<T>(what: &str, mut told: impl FnMut() -> Option<T>) -> T {
    let pause = Duration::from_millis(200);

    for _ in 0..A_WHILE.as_millis() / pause.as_millis() {
        if let Some(told) = told() {
            return told;
        }

        thread::sleep(pause);
    }

    panic!("{what} never came to be");
}

fn news_of(told: &Receiver<Told<News>>, is_it: impl Fn(&News) -> bool) {
    loop {
        match told.recv_timeout(A_WHILE).expect("news in time") {
            Told::Now(news) if is_it(&news) => return,
            Told::Now(_) => {}
            Told::Ended(ended) => panic!("{ended:?}"),
        }
    }
}

fn study(address: Address) -> NewPrinter {
    NewPrinter {
        name: "Study".to_owned(),
        called: "Study Printer".to_owned(),
        place: "By the window".to_owned(),
        address,
    }
}

fn job(printing: &Printing, number: u32) -> Option<Job> {
    printing
        .jobs()
        .unwrap()
        .into_iter()
        .chain(printing.jobs_done_of_late(50).unwrap())
        .find(|job| job.number == number)
}

fn number_of(printed: &str) -> u32 {
    printed
        .split_whitespace()
        .find_map(|word| word.strip_prefix("Study-"))
        .and_then(|number| number.parse().ok())
        .expect("a number of a job")
}

fn needs_signing_in<T: std::fmt::Debug>(told: Result<T, Error>) {
    assert!(matches!(told, Err(Error::SignInNeeded)), "{told:?}");
}

#[test]
#[ignore = "runs a CUPS of its own in a container, built from packages of the net"]
fn a_cups_of_its_own_is_seen_and_steered() {
    if !Path::new(PODMAN).exists() {
        println!("no Podman is installed here");
        return;
    }

    let real = Real::begun();
    let printing = Printing::at(real.place());

    in_time("the service", || {
        (printing.service() == Service::There).then_some(())
    });

    assert_eq!(printing.printers().unwrap(), []);
    assert_eq!(printing.jobs().unwrap(), []);

    only_one_who_may_adds_a_printer(&real, &printing);

    let (listening, told) = heard(|told| printing.news(told));

    news_of(&told, |news| matches!(news, News::Changed { .. }));

    a_printer_is_called_otherwise_and_made_the_default(&printing, &told);
    choices_are_honoured_by_cups(&real, &printing);
    jobs_are_dealt_with(&real, &printing);
    root_may_what_a_person_may_not(&real, &printing);
    a_printer_is_found_and_added_by_its_name_on_the_network(&printing);
    news_go_on_after_cups_begins_again(&real, &printing, &told);

    drop(listening);

    a_certificate_opens_what_the_socket_does_not(&real, &printing);

    for name in ["Study", "Found"] {
        printing.remove(name).unwrap();
    }

    assert_eq!(printing.printers().unwrap(), []);
    assert!(!real.folder.read(MINE).contains("Default"));
}

fn only_one_who_may_adds_a_printer(real: &Real, printing: &Printing) {
    let address = Address::typed("localhost:8631").unwrap();

    needs_signing_in(printing.add(&study(address.clone())));
    needs_signing_in(printing.look_as_cups_does());

    real.may_manage(true);

    printing.add(&study(address.clone())).unwrap();

    let told = printing.printers().unwrap();

    assert_eq!(told.len(), 1);
    assert_eq!(told[0].called, "Study Printer");
    assert_eq!(told[0].place.as_deref(), Some("By the window"));
    assert_eq!(told[0].activity, Activity::Ready);
    assert!(told[0].takes_jobs && !told[0].is_shared && !told[0].goes_away_unused);

    let again = printing.add(&study(address));

    assert!(matches!(again, Err(Error::NameTaken { .. })), "{again:?}");

    let nowhere = printing.add(&NewPrinter {
        name: "Nowhere".to_owned(),
        ..study(Address::typed("localhost:9").unwrap())
    });

    assert!(
        matches!(nowhere, Err(Error::PrinterNotReached { .. })),
        "{nowhere:?}"
    );
    assert_eq!(printing.printers().unwrap().len(), 1);

    let devices = printing.look_as_cups_does().unwrap();

    assert!(
        devices
            .iter()
            .all(|found| found.address.to_string().contains(':'))
    );
}

fn a_printer_is_called_otherwise_and_made_the_default(
    printing: &Printing,
    told: &Receiver<Told<News>>,
) {
    let study = || printing.printer("Study").unwrap();

    printing.rename("Study", "Drukarka w gabinecie").unwrap();
    news_of(told, |news| {
        matches!(news, News::Changed { printers: true, .. })
    });

    assert_eq!(study().called, "Drukarka w gabinecie");
    assert!(!study().is_default);

    printing.make_default("Study", For::Everyone).unwrap();

    assert!(study().is_default && study().is_default_of_everyone);

    printing.make_default("Study", For::Me).unwrap();
}

fn choices_are_honoured_by_cups(real: &Real, printing: &Printing) {
    let choices = || printing.printer("Study").unwrap().choices;
    let paper = |name: &str| {
        let all = choices().paper.offered;

        Chosen::Paper(all.into_iter().find(|paper| paper.name == name).unwrap())
    };

    for chosen in [
        paper("A4"),
        Chosen::Sides(Sides::BothTurnedOverTheLongEdge),
        Chosen::Quality(Quality::Best),
        Chosen::Tray(Tray::Main),
    ] {
        printing.choose("Study", &chosen, For::Everyone).unwrap();
    }

    printing.choose("Study", &paper("A5"), For::Me).unwrap();
    printing
        .choose("Study", &Chosen::Tray(Tray::Photos), For::Me)
        .unwrap();

    let now = choices();

    assert_eq!(now.paper.of_everyone.unwrap().name, "A4");
    assert_eq!(now.paper.mine.unwrap().name, "A5");
    assert_eq!(
        now.sides.of_everyone,
        Some(Sides::BothTurnedOverTheLongEdge)
    );
    assert_eq!(now.quality.of_everyone, Some(Quality::Best));
    assert_eq!(now.tray.of_everyone, Some(Tray::Main));
    assert_eq!(now.tray.mine, Some(Tray::Photos));

    printing.pause("Study").unwrap();

    let printed = real.inside_as(
        "person",
        "echo Hello > /tmp/letter.txt; lp -h /door/s -t Letter /tmp/letter.txt",
    );
    let number = number_of(&printed);

    printing.resume("Study").unwrap();
    in_time("the letter", || {
        job(printing, number).filter(|job| job.state == JobState::Done)
    });

    let said = real.inside(&format!(
        "grep -F '[Job {number}]' /var/log/cups/error_log | grep -F 'argv[5]='"
    ));

    for word in [
        "media=iso_a5_148x210mm",
        "InputSlot=Photo",
        "Duplex=DuplexNoTumble",
        "print-quality=5",
    ] {
        assert!(said.contains(word), "{word} in {said}");
    }
}

fn jobs_are_dealt_with(real: &Real, printing: &Printing) {
    let state = |number| job(printing, number).map(|job| job.state);

    printing.pause("Study").unwrap();

    let mine = printing.print_test_page("Study", "Strona próbna").unwrap();
    let hers = number_of(&real.inside_as("anna", "echo Hers > /tmp/hers; lp -h /door/s /tmp/hers"));
    let told = job(printing, mine).unwrap();

    assert_eq!(told.whose, Whose::Mine);
    assert_eq!(told.document.as_deref(), Some("Strona próbna"));
    assert_eq!(told.printer, "Study");
    assert_eq!(told.state, JobState::Waiting);

    printing.hold(mine).unwrap();

    assert_eq!(state(mine), Some(JobState::Held(Hold::UntilReleased)));

    printing.release(mine).unwrap();

    assert_eq!(state(mine), Some(JobState::Waiting));

    real.may_manage(false);

    let told = job(printing, hers).unwrap();

    assert_eq!((told.whose, told.document), (Whose::Hidden, None));

    needs_signing_in(printing.cancel(hers));
    needs_signing_in(printing.resume("Study"));

    real.may_manage(true);

    printing.cancel(hers).unwrap();

    assert_eq!(state(hers), Some(JobState::Cancelled));
    assert!(matches!(
        printing.cancel(hers),
        Err(Error::NotPossible { .. })
    ));
    assert!(matches!(
        printing.cancel(9999),
        Err(Error::NoSuchJob { number: 9999 })
    ));

    let wait_for = || {
        in_time("the test page", || {
            job(printing, mine).filter(|job| job.state == JobState::Done)
        })
    };

    printing.resume("Study").unwrap();

    let done = wait_for();

    assert!(done.can_be_tried_again && done.ended.is_some());

    printing.try_again(mine).unwrap();
    wait_for();

    assert_eq!(printing.jobs_done_of_late(1).unwrap()[0].number, mine);

    printing.take_jobs("Study", false).unwrap();

    assert!(!printing.printer("Study").unwrap().takes_jobs);
    assert!(matches!(
        printing.print_test_page("Study", "No"),
        Err(Error::TakesNoJobs { .. })
    ));

    printing.take_jobs("Study", true).unwrap();
}

fn root_may_what_a_person_may_not(real: &Real, printing: &Printing) {
    printing.pause("Study").unwrap();

    let hers = number_of(&real.inside_as("anna", "echo Hers > /tmp/hers; lp -h /door/s /tmp/hers"));

    real.may_manage(false);

    needs_signing_in(printing.cancel(hers));
    needs_signing_in(printing.rename("Study", "Of root"));
    needs_signing_in(printing.add(&NewPrinter {
        name: "Root".to_owned(),
        ..study(Address::typed("localhost:8631").unwrap())
    }));

    real.does_as_root("real_cups::root_does_it_on_the_socket_of_the_system", hers);

    assert_eq!(
        job(printing, hers).map(|job| job.state),
        Some(JobState::Cancelled)
    );

    let known = printing.printers().unwrap();
    let now = printing.printer("Study").unwrap();

    assert_eq!(known.len(), 1);
    assert_eq!(now.called, "Of root");
    assert_eq!(now.activity, Activity::Ready);
    assert_eq!(now.choices.quality.of_everyone, Some(Quality::Draft));

    real.may_manage(true);
}

#[test]
#[ignore = "runs as root in the container of the test of a CUPS of its own"]
fn root_does_it_on_the_socket_of_the_system() {
    let Ok(number) = env::var(JOB_FOR_ROOT) else {
        println!("nobody asks for it");
        return;
    };
    let number: u32 = number.parse().unwrap();

    let printing = Printing::at(Place {
        certificate: "/door/no-certificate".into(),
        ..Place::of_the_system()
    });

    printing
        .add(&NewPrinter {
            name: "Root".to_owned(),
            ..study(Address::typed("localhost:8631").unwrap())
        })
        .unwrap();
    printing.make_default("Root", For::Everyone).unwrap();

    assert!(printing.printer("Root").unwrap().is_default_of_everyone);

    printing.take_jobs("Root", false).unwrap();
    printing.remove("Root").unwrap();
    printing.make_default("Study", For::Everyone).unwrap();
    printing.rename("Study", "Of root").unwrap();
    printing
        .choose("Study", &Chosen::Quality(Quality::Draft), For::Everyone)
        .unwrap();
    printing.hold(number).unwrap();
    printing.release(number).unwrap();
    printing.cancel(number).unwrap();
    printing.pause("Study").unwrap();
    printing.resume("Study").unwrap();
}

fn a_printer_is_found_and_added_by_its_name_on_the_network(printing: &Printing) {
    let (listening, told) = heard(|told| printing.look_around(told));

    let around = loop {
        match told.recv_timeout(A_WHILE).expect("printers in time") {
            Told::Now(around) if !around.still_looking => break around,
            Told::Now(_) => {}
            Told::Ended(ended) => panic!("{ended:?}"),
        }
    };

    drop(listening);

    let found = around
        .printers
        .iter()
        .find(|found| found.called == "Study Printer")
        .expect("the printer around");

    assert_eq!(found.reached, Reached::OnThisComputer);
    assert!(found.works_without_a_driver);
    assert_eq!(found.place.as_deref(), Some("By the window"));

    printing
        .add(&NewPrinter {
            name: "Found".to_owned(),
            ..study(found.address.clone())
        })
        .unwrap();

    let known: Vec<Printer> = printing
        .printers()
        .unwrap()
        .into_iter()
        .filter(|printer| found.is(printer))
        .collect();

    assert_eq!(known.len(), 1);
    assert_eq!(known[0].name, "Found");

    let number = printing.print_test_page("Found", "Found").unwrap();

    in_time("the page of the printer found", || {
        job(printing, number).filter(|job| job.state == JobState::Done)
    });
}

fn news_go_on_after_cups_begins_again(
    real: &Real,
    printing: &Printing,
    told: &Receiver<Told<News>>,
) {
    real.inside("pkill -x cupsd");

    news_of(told, |news| matches!(news, News::Silent(_)));
    news_of(told, |news| matches!(news, News::Back));
    news_of(told, |news| matches!(news, News::Changed { .. }));

    thread::sleep(Duration::from_secs(3));
    while told.try_recv().is_ok() {}

    let quiet = told.recv_timeout(Duration::from_secs(8));

    assert!(quiet.is_err(), "{quiet:?}");

    printing.pause("Study").unwrap();
    news_of(told, |news| {
        matches!(news, News::Changed { printers: true, .. })
    });
}

fn a_certificate_opens_what_the_socket_does_not(real: &Real, printing: &Printing) {
    real.inside(
        "sed -i 's/^PeerCred on/PeerCred off/' /etc/cups/cups-files.conf; pkill -x cupsd; sleep 1",
    );
    in_time("the service", || {
        (printing.service() == Service::There).then_some(())
    });

    needs_signing_in(printing.resume("Study"));

    real.inside("cp /run/cups/certs/0 /door/certificate; chmod 644 /door/certificate");

    printing.resume("Study").unwrap();

    assert_eq!(printing.printer("Study").unwrap().activity, Activity::Ready);
}
