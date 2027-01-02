use std::{
    fs,
    os::unix::{fs::PermissionsExt, net::UnixListener},
    path::Path,
};

use vde_holds::{Error, Offer, Places, Reach, Socket, Standing};

use crate::world::Folder;

fn bound(path: &Path) -> UnixListener {
    fs::create_dir_all(path.parent().expect("a folder")).expect("made");
    UnixListener::bind(path).expect("bound")
}

fn program(folder: &Path, name: &str, script: &str) {
    let path = folder.join(name);

    fs::write(&path, script).expect("a program");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("to be run");
}

fn nowhere(folder: &Path) -> Places {
    Places {
        runtime: Some(folder.join("rt")),
        docker_host: None,
        system_docker: folder.join("system/docker.sock"),
        system_podman: folder.join("system/podman.sock"),
        programs: vec![folder.to_owned()],
    }
}

fn kinds(offers: &[Offer]) -> Vec<(Socket, Reach, Standing)> {
    offers
        .iter()
        .map(|offer| (offer.socket, offer.reach, offer.standing))
        .collect()
}

#[test]
fn the_sockets_that_are_there_are_offered_in_their_order_with_what_they_reach() {
    let folder = Folder::new();
    let mut places = nowhere(folder.path());
    let named = folder.path().join("elsewhere.sock");

    places.docker_host = Some(format!("unix://{}", named.display()));

    let empty = places.offers();
    let _bound = [
        bound(&places.system_podman),
        bound(&places.system_docker),
        bound(&folder.path().join("rt/docker.sock")),
        bound(&named),
        bound(&folder.path().join("rt/podman/podman.sock")),
    ];
    let full = places.offers();

    assert!(empty.is_empty());
    assert_eq!(
        kinds(&full),
        [
            (Socket::OwnPodman, Reach::Yours, Standing::Ready),
            (Socket::Named, Reach::Yours, Standing::Ready),
            (Socket::OwnDocker, Reach::Yours, Standing::Ready),
            (Socket::SystemDocker, Reach::Root, Standing::Ready),
            (Socket::SystemPodman, Reach::Root, Standing::Ready),
        ]
    );
}

#[test]
fn a_host_that_names_no_unix_socket_or_one_already_offered_is_passed_over() {
    let folder = Folder::new();
    let mut places = nowhere(folder.path());

    let _bound = bound(&places.system_docker);

    places.docker_host = Some("tcp://10.0.0.1:2375".to_owned());

    let over_the_net = places.offers();

    places.docker_host = Some(format!("unix://{}", places.system_docker.display()));

    let twice = places.offers();

    assert_eq!(over_the_net.len(), 1);
    assert_eq!(
        kinds(&twice),
        [(Socket::Named, Reach::Root, Standing::Ready)]
    );
}

#[test]
fn podman_that_is_installed_with_its_socket_off_is_offered_so() {
    let folder = Folder::new();

    program(folder.path(), "podman", "");

    let offers = nowhere(folder.path()).offers();

    assert_eq!(
        kinds(&offers),
        [(Socket::OwnPodman, Reach::Yours, Standing::SocketOff)]
    );
}

#[test]
fn the_socket_of_podman_is_started_only_when_asked() {
    let folder = Folder::new();
    let places = nowhere(folder.path());

    let without = places.start_own_podman();

    program(
        folder.path(),
        "systemctl",
        &format!(
            "#!/bin/sh\necho \"$@\" > {}/asked\n",
            folder.path().display()
        ),
    );
    places.offers();

    let untouched = folder.path().join("asked").exists();
    let started = places.start_own_podman();

    program(
        folder.path(),
        "systemctl",
        "#!/bin/sh\necho no unit >&2\nexit 5\n",
    );

    let failed = places.start_own_podman();

    assert!(matches!(without, Err(Error::NoCommandLine { .. })));
    assert!(!untouched);

    started.expect("started");

    assert_eq!(
        fs::read_to_string(folder.path().join("asked")).expect("what was asked"),
        "--user start podman.socket\n"
    );
    assert!(matches!(failed, Err(Error::NotStarted { said }) if said == "no unit "));
}
