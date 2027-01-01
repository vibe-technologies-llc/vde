use std::{
    fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use sha1::{Digest, Sha1};
use vde_fetching::{Fetcher, Limits, Order, Proxies, Setup, Source, State};

use super::{
    PATIENCE,
    site::{Answer, Site},
};

const PIECE: usize = 256 * 1024;

pub type Files<'a> = &'a [(&'a str, &'a [u8])];

fn adds_bytes(onto: &mut Vec<u8>, bytes: &[u8]) {
    onto.extend_from_slice(format!("{}:", bytes.len()).as_bytes());
    onto.extend_from_slice(bytes);
}

pub fn described(files: Files<'_>, tracker: &Site) -> Vec<u8> {
    let content: Vec<u8> = files
        .iter()
        .flat_map(|(_, bytes)| bytes.iter().copied())
        .collect();
    let hashes: Vec<u8> = content
        .chunks(PIECE)
        .flat_map(|piece| <[u8; 20]>::from(Sha1::digest(piece)))
        .collect();
    let mut all = b"d8:announce".to_vec();

    adds_bytes(&mut all, tracker.link("announce").as_bytes());
    all.extend_from_slice(b"4:infod5:filesl");

    for (path, content) in files {
        all.extend_from_slice(format!("d6:lengthi{}e4:pathl", content.len()).as_bytes());

        for step in path.split('/') {
            adds_bytes(&mut all, step.as_bytes());
        }

        all.extend_from_slice(b"ee");
    }

    all.extend_from_slice(format!("e4:name5:Atlas12:piece lengthi{PIECE}e6:pieces").as_bytes());
    adds_bytes(&mut all, &hashes);
    all.extend_from_slice(b"ee");
    all
}

pub fn tracker() -> Site {
    let people = Mutex::new(Vec::<u16>::new());

    Site::answering(move |request| {
        let port = request
            .path
            .split(['?', '&'])
            .find_map(|pair| pair.strip_prefix("port=")?.parse().ok())
            .unwrap();
        let mut people = people.lock();

        if !people.contains(&port) {
            people.push(port);
        }

        let packed: Vec<u8> = people
            .iter()
            .flat_map(|port| [127, 0, 0, 1].into_iter().chain(port.to_be_bytes()))
            .collect();
        let mut body = b"d8:completei1e10:incompletei1e8:intervali60e5:peers".to_vec();

        adds_bytes(&mut body, &packed);
        body.push(b'e');
        Answer::Whole(body)
    })
}

pub fn shared_by_another(folder: &Path, torrent: &[u8], files: Files<'_>) -> Fetcher {
    let (given, taken) = (folder.join("given"), folder.join("given state"));
    let mut setup = Setup::new(taken, |_| {});

    setup.proxies = Proxies::None;
    setup.meeting_points.clear();
    setup.limits = Limits {
        share_until_ratio: Some(100.0),
        ..Limits::default()
    };

    let fetcher = Fetcher::start(setup).unwrap();
    let id = fetcher
        .add(Order::new(Source::torrent(torrent).unwrap(), &given))
        .unwrap();

    let comes_to = |wanted: fn(&State) -> bool| {
        waits(|| {
            fetcher
                .snapshot()
                .get(id)
                .is_some_and(|download| wanted(&download.state))
        });
    };

    comes_to(|state| *state == State::Downloading);
    fetcher.pause(&[id]);

    let journal: PathBuf = given.join(".Atlas.part-journal");

    waits(|| journal.exists());
    fs::remove_file(journal).unwrap();

    for (path, content) in files {
        let path = given.join("Atlas.part").join(path);

        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fetcher.resume(&[id]);
    comes_to(|state| *state == State::Sharing);
    fetcher
}

pub fn waits(holds: impl Fn() -> bool) {
    let begun = Instant::now();

    while !holds() {
        assert!(begun.elapsed() < PATIENCE, "it never came to that");

        thread::sleep(Duration::from_millis(5));
    }
}
