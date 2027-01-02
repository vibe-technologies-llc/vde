use std::time::Duration;

use vde_printing::{Error, For, News, Place, Printing, Service, Told};

use crate::world::{Cups, FINE, Folder, Step, heard, next};

#[test]
fn nothing_fails_where_there_is_no_print_service() {
    let folder = Folder::new();
    let printing = Printing::at(folder.place());

    assert_eq!(printing.service(), Service::NotInstalled);
    assert_eq!(printing.printers().unwrap(), []);
    assert_eq!(printing.jobs().unwrap(), []);
    assert_eq!(printing.jobs_done_of_late(5).unwrap(), []);

    for refused in [
        printing.pause("Study"),
        printing.cancel(1),
        printing.make_default("Study", For::Me),
        printing.look_as_cups_does().map(drop),
        printing.print_test_page("Study", "Test").map(drop),
    ] {
        assert!(
            matches!(refused, Err(Error::NotThere { .. })),
            "{refused:?}"
        );
    }
}

#[test]
fn a_service_that_is_installed_but_does_not_run_is_told_apart() {
    for file in ["bin/cupsd", "units/cups.socket", "units/cups.service"] {
        let folder = Folder::new();

        folder.write(file, "");

        assert_eq!(
            Printing::at(folder.place()).service(),
            Service::NotRunning,
            "{file}"
        );
    }
}

#[test]
fn a_door_that_wakes_the_service_counts_as_running() {
    let cups = Cups::raw(|_| vec![Step::Hang]);

    assert_eq!(cups.printing().service(), Service::There);
}

#[test]
fn a_door_left_behind_by_a_dead_service_is_no_service() {
    let folder = Folder::new();

    drop(std::os::unix::net::UnixListener::bind(folder.path().join("s")).unwrap());
    folder.write("bin/cupsd", "");

    assert_eq!(Printing::at(folder.place()).service(), Service::NotRunning);
}

#[test]
fn a_service_that_goes_and_comes_back_is_told_and_the_news_go_on() {
    let mut cups = Cups::answering(|_| {
        (
            FINE,
            "[subscription]\nnotify-subscription-id integer 7".to_owned(),
        )
    });

    let printing = cups.printing();
    let (listening, told) = heard(|told| printing.news(told));

    assert!(matches!(
        next(&told),
        Told::Now(News::Changed {
            printers: true,
            jobs: true
        })
    ));

    cups.go_away();

    assert!(matches!(
        next(&told),
        Told::Now(News::Silent(Error::NotThere { .. }))
    ));
    assert!(told.recv_timeout(Duration::from_millis(400)).is_err());

    cups.come_back();

    assert!(matches!(next(&told), Told::Now(News::Back)));
    assert!(matches!(
        next(&told),
        Told::Now(News::Changed {
            printers: true,
            jobs: true
        })
    ));

    drop(listening);
}

#[test]
fn what_surrounds_who_asks_changes_nothing_of_the_place_of_the_system() {
    const HERE: &str = "VDE_PRINTING_ASKS_THE_SYSTEM";

    if std::env::var_os(HERE).is_some() {
        let (own, system) = (Place::of_this_computer(), Place::of_the_system());

        assert_eq!(own.socket.to_str(), Some("/nowhere/decoy"));
        assert_eq!(
            own.own_options.unwrap().to_str(),
            Some("/nowhere/.cups/lpoptions")
        );

        assert_eq!(system.socket.to_str(), Some("/run/cups/cups.sock"));
        assert_eq!(system.person.as_deref(), Some("root"));
        assert_eq!(system.own_options, None);

        return;
    }

    let again = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "service::what_surrounds_who_asks_changes_nothing_of_the_place_of_the_system",
        ])
        .envs([
            (HERE, "1"),
            ("CUPS_SERVER", "/nowhere/decoy"),
            ("HOME", "/nowhere"),
            ("USER", "somebody"),
            ("LOGNAME", "somebody"),
        ])
        .output()
        .unwrap();
    let told = String::from_utf8_lossy(&again.stdout);

    assert!(again.status.success(), "{told}");
    assert!(told.contains("1 passed"), "{told}");
}
