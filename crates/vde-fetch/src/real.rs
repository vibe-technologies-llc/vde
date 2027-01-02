mod others;
mod providers;
mod site;
mod torrents;

use std::{
    env, fs,
    path::{Path, PathBuf},
    process,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, channel},
    },
    time::{Duration, Instant},
};

use sha1::{Digest, Sha1};
use vde_asking::{Asker, Trust};
use vde_core::{Key, KeyEvent, Modifiers, Secret};
use vde_fetching::{Proxies, Setup};
use vde_services::{InMemory, Keyring, Keys, Shelf};
use vde_toolkit::{
    App, Desk, Offscreen, Pick, config::Settings, render::Renderer, wayland::Pointed,
};

use self::{
    site::{Answer, Bytes, Site, noise},
    torrents::{described, shared_by_another, tracker},
};
use crate::{
    app::{FetchApp, Limited, LookedUp, Message},
    behind::Behind,
    engine::{Provided, begun_with},
    fetches::{
        Checksum, DAYS, Download, Event, HOURS, Hour, NotFound, Number, Order, Speeds, Stand, Told,
        Wish,
    },
    kinds::Sort,
    made_up::{app_with, download, told, usual},
    prefs::Prefs,
    providers::{AGENT, Pace, Places},
};

const MB: usize = 1_000_000;
const PATIENCE: Duration = Duration::from_secs(30);

type Window = Offscreen<FetchApp>;

struct Person {
    folder: PathBuf,
    prefs: Prefs,
    app: FetchApp,
    desk: Desk<Message>,
    behind: Arc<Behind>,
    heard: Receiver<Event>,
    ended: Vec<Event>,
    keyring: Arc<InMemory>,
}

impl Person {
    fn new() -> Self {
        Self::preferring(|_| {})
    }

    fn preferring(prefers: impl FnOnce(&mut Prefs)) -> Self {
        let folder = env::temp_dir().join(format!("vde-fetch-{}", process::id()));
        let _ = fs::remove_dir_all(&folder);

        fs::create_dir_all(folder.join("got")).unwrap();

        let mut prefs = Prefs {
            folder: Some(folder.join("got")),
            ..Prefs::default()
        };

        prefers(&mut prefs);

        let keyring = Arc::<InMemory>::default();
        let (behind, heard) = begun(&folder, &prefs, &keyring);

        Self {
            app: FetchApp::new(Arc::clone(&behind), prefs.clone(), Vec::new()),
            desk: Desk::default(),
            behind,
            heard,
            ended: Vec::new(),
            keyring,
            folder,
            prefs,
        }
    }

    fn ends_and_starts_again(&mut self) {
        self.behind.ends();
        (self.behind, self.heard) = begun(&self.folder, &self.prefs, &self.keyring);
        self.app = FetchApp::new(Arc::clone(&self.behind), self.prefs.clone(), Vec::new());
    }

    fn says(&mut self, message: Message) {
        self.app.update(message, &mut self.desk);
    }

    fn until(&mut self, what: &str, holds: impl Fn(&FetchApp) -> bool) {
        let begun = Instant::now();

        while !holds(&self.app) {
            let event = self
                .heard
                .recv_timeout(PATIENCE.saturating_sub(begun.elapsed()));

            match event {
                Ok(event) => {
                    if matches!(
                        event,
                        Event::Finished(_) | Event::Failed(_) | Event::FolderNotMade { .. }
                    ) {
                        self.ended.push(event.clone());
                    }

                    self.says(Message::Heard(event));
                }

                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                    panic!("never {what}: {:?}", self.app.told.downloads)
                }
            }
        }
    }

    fn brings(&mut self, links: Vec<String>) {
        self.says(Message::Brings(links));
        self.until("looked up", |app| {
            app.adding.as_ref().is_some_and(|adding| {
                adding
                    .looked
                    .iter()
                    .all(|looked| looked.stand != LookedUp::Looking)
            })
        });
    }

    fn adds(&mut self, link: String) -> Number {
        let before = self.app.told.downloads.len();

        self.brings(vec![link]);
        self.says(Message::AddsNow);

        assert!(self.app.adding.is_none(), "it cannot be added");

        self.until("in the list", |app| app.told.downloads.len() > before);
        self.app.told.downloads[before].number
    }

    fn row(&self, number: Number) -> Arc<Download> {
        Arc::clone(of(&self.app, number).unwrap())
    }

    fn comes_to(&mut self, number: Number, what: &str, holds: impl Fn(&Download) -> bool) {
        self.until(what, |app| of(app, number).is_some_and(|row| holds(row)));
    }

    fn finishes(&mut self, number: Number) -> PathBuf {
        self.comes_to(number, "finished", |row| row.stand.is_finished());
        self.row(number).path()
    }

    fn fails(&mut self, number: Number) -> String {
        self.comes_to(number, "failed", |row| {
            matches!(row.stand, Stand::Failed(_))
        });

        match &self.row(number).stand {
            Stand::Failed(why) => why.short.clone(),
            _ => unreachable!(),
        }
    }

    fn chooses(&mut self, number: Number) {
        let at = self
            .app
            .shown
            .iter()
            .position(|row| {
                row.download()
                    .is_some_and(|at| self.app.told.downloads[at].number == number)
            })
            .unwrap();

        self.says(Message::Picked(Pick::Only(at)));
    }

    fn what_was_got(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.folder.join("got"))
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();

        names.sort();
        names
    }

    fn writes(&self, name: &str, bytes: &[u8]) -> String {
        let path = self.folder.join(name);

        fs::write(&path, bytes).unwrap();
        path.display().to_string()
    }
}

impl Drop for Person {
    fn drop(&mut self) {
        self.behind.ends();

        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn begun(folder: &Path, prefs: &Prefs, keyring: &Arc<InMemory>) -> (Arc<Behind>, Receiver<Event>) {
    let (says, heard) = channel();
    let mut setup = Setup::new(folder.join("state"), |_| {});

    setup.proxies = Proxies::None;
    setup.attempts = 3;
    setup.meeting_points.clear();

    let places = Places {
        shelf: Shelf::at(folder.join("providers")),
        keys: Keys::in_a("vde-test", Arc::clone(keyring) as Arc<dyn Keyring>),
    };
    let provided = Provided {
        places: places.clone(),
        asker: Asker::new(AGENT, vde_asking::Proxies::None, Trust::System)
            .with_patience(Duration::from_secs(3)),
        pace: Pace {
            second: Duration::from_millis(1),
            old_after: Duration::from_secs(1800),
            new_again_after: Duration::ZERO,
        },
    };

    let behind = Behind::begun(|tells| {
        let tells = Arc::new(move |event: Event| {
            let _ = says.send(event.clone());

            tells(event);
        });

        begun_with(setup, Some(provided), prefs, tells)
    })
    .unwrap();

    behind.finds_providers_in(places);
    (behind, heard)
}

fn of(app: &FetchApp, number: Number) -> Option<&Arc<Download>> {
    app.told.downloads.iter().find(|row| row.number == number)
}

fn slow(bytes: &Bytes, by_second: usize) -> Answer {
    Answer::File {
        bytes: Arc::clone(bytes),
        by_second: Some(by_second as u64),
        cut_after: None,
    }
}

fn assert_same(path: &Path, bytes: &[u8]) {
    assert!(
        fs::read(path).unwrap() == bytes,
        "{} differs",
        path.display()
    );
}

#[test]
fn a_download_that_is_paused_goes_on_where_it_was() {
    let bytes = noise(8 * MB, 1);
    let served = Arc::clone(&bytes);
    let site = Site::answering(move |_| slow(&served, MB));
    let mut person = Person::new();

    let number = person.adds(site.link("kestrel.iso"));

    person.comes_to(number, "half way", |row| row.done > 2 * MB as u64);
    person.chooses(number);
    person.says(Message::PausesOrGoesOn);
    person.comes_to(number, "paused", |row| row.stand == Stand::Paused);

    let done = person.row(number).done;

    std::thread::sleep(Duration::from_millis(600));

    assert_eq!(person.row(number).done, done);
    assert!(person.app.goes_on_next());

    person.says(Message::PausesOrGoesOn);

    let path = person.finishes(number);

    assert_same(&path, &bytes);

    assert!(site.sent() < 12 * MB as u64, "{} were sent", site.sent());
    assert_eq!(person.what_was_got(), ["kestrel.iso"]);
}

#[test]
fn a_link_that_leads_nowhere_says_why_before_it_is_added_and_after() {
    let is_there = Arc::new(AtomicBool::new(true));
    let (bytes, there) = (noise(MB, 2), Arc::clone(&is_there));
    let served = Arc::clone(&bytes);

    let site = Site::answering(move |request| match request.path.as_str() {
        "/gone.zip" => Answer::Status(404),
        "/secret.zip" => Answer::Status(403),
        _ if there.swap(false, Ordering::Relaxed) => Answer::file(&served),
        _ => Answer::Status(404),
    });
    let mut person = Person::new();

    person.brings(vec![site.link("gone.zip"), site.link("secret.zip")]);

    let why: Vec<String> = person
        .app
        .adding
        .as_ref()
        .unwrap()
        .looked
        .iter()
        .map(|looked| match &looked.stand {
            LookedUp::Not(NotFound::Failed(why)) => why.short.clone(),
            other => panic!("{other:?}"),
        })
        .collect();

    assert_eq!(why, ["File not found", "Access denied"]);

    person.says(Message::AddsNow);

    assert!(person.app.adding.is_some());

    person.says(Message::PutsAway);

    let number = person.adds(site.link("moved.zip"));

    assert_eq!(person.fails(number), "File not found");
    assert_eq!(person.what_was_got(), [""; 0]);

    is_there.store(true, Ordering::Relaxed);
    person.chooses(number);
    person.says(Message::PausesOrGoesOn);

    let path = person.finishes(number);

    assert_same(&path, &bytes);
}

#[test]
fn a_server_that_breaks_off_again_and_again_is_asked_for_the_rest() {
    let bytes = noise(3 * MB, 3);
    let served = Arc::clone(&bytes);
    let site = Site::answering(move |request| match request.path.as_str() {
        "/dead.zip" => Answer::Announces(1_000),
        _ => Answer::File {
            bytes: Arc::clone(&served),
            by_second: None,
            cut_after: Some(400_000),
        },
    });
    let mut person = Person::new();

    let (weak, dead) = (
        person.adds(site.link("weak.zip")),
        person.adds(site.link("dead.zip")),
    );
    let path = person.finishes(weak);

    assert_same(&path, &bytes);

    assert!(site.sent() < 5 * MB as u64, "{} were sent", site.sent());
    assert_eq!(person.fails(dead), "Connection lost");
    assert_eq!(person.what_was_got(), ["weak.zip"]);
}

#[test]
fn what_is_larger_than_the_drive_fails_at_once_and_leaves_nothing() {
    let site = Site::answering(|_| Answer::Announces(9_000_000_000_000_000_000));
    let mut person = Person::new();

    let number = person.adds(site.link("huge.iso"));

    assert_eq!(person.fails(number), "Disk full");
    assert_eq!(person.what_was_got(), [""; 0]);
}

#[test]
fn a_file_that_is_there_already_is_left_alone_and_the_row_has_the_new_name() {
    let bytes = noise(MB, 5);
    let served = Arc::clone(&bytes);
    let site = Site::answering(move |_| Answer::file(&served));
    let mut person = Person::new();

    fs::write(person.folder.join("got/letter.pdf"), "mine").unwrap();

    let number = person.adds(site.link("letter.pdf"));
    let path = person.finishes(number);

    assert_same(&path, &bytes);
    assert_same(&person.folder.join("got/letter.pdf"), b"mine");

    assert_eq!(person.what_was_got().len(), 2);
    assert_ne!(person.row(number).name, "letter.pdf");
}

#[test]
fn a_thousand_links_are_pasted_looked_up_and_loaded() {
    const COUNT: usize = 1_000;
    const A_FRAME: Duration = Duration::from_millis(50);

    let bytes = noise(2_000, 6);
    let site = Site::answering(move |_| Answer::file(&bytes));
    let pasted: Vec<String> = (0..COUNT)
        .map(|number| site.link(&format!("picture-{number:04}.jpg")))
        .collect();
    let mut person = Person::new();
    let begun = Instant::now();

    person.says(Message::Brings(pasted));

    assert!(begun.elapsed() < A_FRAME * 4, "{:?}", begun.elapsed());

    let drawn = Instant::now();
    let _ = person.app.dialog();

    assert!(drawn.elapsed() < A_FRAME, "{:?}", drawn.elapsed());

    person.until("looked up", |app| {
        app.adding.as_ref().unwrap().looked.iter().all(
            |looked| matches!(&looked.stand, LookedUp::Found(found) if found.size == Some(2_000)),
        )
    });

    assert!(site.most_open() <= 48, "{} at once", site.most_open());

    person.says(Message::AddsNow);
    person.until("all finished", |app| app.counts.finished == COUNT);

    assert_eq!(person.what_was_got().len(), COUNT);
    assert_eq!(person.app.counts.failed, 0);

    let names: Vec<&str> = person
        .app
        .told
        .downloads
        .iter()
        .map(|row| row.name.as_str())
        .collect();

    assert!(names.is_sorted());
}

#[test]
fn a_torrent_comes_from_another_person_goes_on_after_a_restart_and_leaves_out_what_is_not_ticked() {
    let (maps, film, song) = (noise(MB, 7), noise(12 * MB, 8), noise(2 * MB, 9));

    let files: &[(&str, &[u8])] = &[
        ("Films/strait.mp4", &film),
        ("Maps/north.bin", &maps),
        ("song.mp3", &song),
    ];
    let tracker = tracker();

    let torrent = described(files, &tracker);
    let mut person = Person::preferring(|prefs| prefs.limits.down = 4);

    let _other = shared_by_another(&person.folder, &torrent, files);
    let link = person.writes("Atlas.torrent", &torrent);

    person.brings(vec![link]);

    let adding = person.app.adding.as_ref().unwrap();
    let song_at = adding
        .tree
        .nodes
        .iter()
        .position(|node| node.name == "song.mp3")
        .unwrap();

    assert!(adding.only_torrent().is_some());

    person.says(Message::TicksAFile(song_at));
    person.says(Message::AddsNow);
    person.until("half way", |app| {
        app.told
            .downloads
            .first()
            .is_some_and(|row| row.done > 4 * MB as u64)
    });

    let row = Arc::clone(&person.app.told.downloads[0]);

    assert!(row.is_torrent && row.has_files);
    assert_eq!(row.size, Some(13 * MB as u64));

    person.ends_and_starts_again();
    person.until("there again", |app| !app.told.downloads.is_empty());

    let number = person.app.told.downloads[0].number;

    person.comes_to(number, "going on", |row| row.done > 3 * MB as u64);

    let path = person.finishes(number);

    assert_same(&path.join("Films/strait.mp4"), &film);
    assert_same(&path.join("Maps/north.bin"), &maps);

    assert!(!path.join("song.mp3").exists());
    assert_eq!(person.what_was_got(), ["Atlas"]);

    person.chooses(number);
    person.says(Message::TellsDetails);
    person.until("details", |app| app.details.is_some());

    let details = person.app.details.as_ref().unwrap();
    let wanted: Vec<bool> = details.files.iter().map(|file| file.is_wanted).collect();

    assert_eq!(wanted, [true, true, false]);
}

#[test]
fn a_magnet_link_shows_its_files_before_anything_is_loaded() {
    let film = noise(3 * MB, 10);
    let files: &[(&str, &[u8])] = &[("strait.mp4", &film), ("read me.txt", b"Ahoy")];
    let tracker = tracker();

    let torrent = described(files, &tracker);
    let mut person = Person::new();

    let _other = shared_by_another(&person.folder, &torrent, files);
    let magnet = vde_fetching::Source::torrent(&torrent).unwrap().to_string();

    assert!(magnet.starts_with("magnet:?"), "{magnet}");

    person.brings(vec![magnet.clone()]);

    let adding = person.app.adding.as_ref().unwrap();

    assert_eq!(adding.only_torrent().unwrap().files.len(), 2);
    assert_eq!(person.what_was_got(), [""; 0]);

    person.says(Message::AddsNow);
    person.until("in the list", |app| !app.told.downloads.is_empty());

    let number = person.app.told.downloads[0].number;
    let path = person.finishes(number);

    assert_same(&path.join("strait.mp4"), &film);

    assert_eq!(person.behind.link_of(number), Some(magnet));
}

#[test]
fn a_download_goes_on_after_the_program_was_ended_in_the_middle_of_it() {
    let bytes = noise(8 * MB, 11);
    let served = Arc::clone(&bytes);
    let site = Site::answering(move |_| slow(&served, MB));
    let mut person = Person::new();

    let number = person.adds(site.link("storm.7z"));

    person.comes_to(number, "half way", |row| row.done > 3 * MB as u64);
    person.ends_and_starts_again();
    person.until("there again", |app| !app.told.downloads.is_empty());

    let number = person.app.told.downloads[0].number;
    let path = person.finishes(number);

    assert_same(&path, &bytes);

    assert!(site.sent() < 12 * MB as u64, "{} were sent", site.sent());
    assert_eq!(person.what_was_got(), ["storm.7z"]);
}

#[test]
fn a_limit_holds_until_it_is_taken_away_and_an_hour_without_downloads_stops_all() {
    let bytes = noise(30 * MB, 12);
    let served = Arc::clone(&bytes);
    let site = Site::answering(move |_| Answer::file(&served));
    let mut person = Person::preferring(|prefs| prefs.limits.down = 2);
    let begun = Instant::now();

    let number = person.adds(site.link("film.mp4"));

    person.comes_to(number, "a little", |row| row.done > 5 * MB as u64);

    assert!(
        begun.elapsed() > Duration::from_millis(1800),
        "{:?}",
        begun.elapsed()
    );
    assert!(person.row(number).speed < 3 * MB as u64);

    person.app.prefs.limits.has_schedule = false;
    person
        .app
        .prefs
        .limits
        .week
        .paints(((0, 0), (DAYS - 1, HOURS - 1)), Hour::Paused);
    person.says(Message::Limits(Limited::Schedule));
    person.comes_to(number, "stopped by the hour", |row| {
        row.stand == Stand::WaitsForTheHour
    });
    person.says(Message::Limits(Limited::Schedule));
    person.says(Message::Limits(Limited::Down(0)));

    let freed = Instant::now();
    let path = person.finishes(number);

    assert!(
        freed.elapsed() < Duration::from_secs(5),
        "{:?}",
        freed.elapsed()
    );

    assert_same(&path, &bytes);
}

#[test]
fn one_limited_download_keeps_to_its_rate_while_another_beside_it_does_not() {
    let bytes = noise(4 * MB, 20);
    let served = Arc::clone(&bytes);
    let site = Site::answering(move |_| Answer::file(&served));
    let mut person = Person::preferring(|prefs| prefs.begins_at_once = false);

    let (slowed, free) = (
        person.adds(site.link("slowed.bin")),
        person.adds(site.link("free.bin")),
    );

    person.chooses(slowed);
    person.says(Message::AsksForALimit);
    person.says(Message::LimitsDownload(1));
    person.says(Message::PutsAway);
    person.comes_to(slowed, "limited", |row| row.limits.down == 1);
    person.says(Message::StepBack);
    person.says(Message::StepBack);

    let begun = Instant::now();

    person.says(Message::GoesOn);
    person.finishes(free);

    let free_took = begun.elapsed();

    assert!(free_took < Duration::from_millis(1500), "{free_took:?}");
    assert!(!person.row(slowed).stand.is_finished());

    let path = person.finishes(slowed);
    let slowed_took = begun.elapsed();

    assert!(
        slowed_took > Duration::from_millis(3000) && slowed_took < Duration::from_secs(8),
        "{slowed_took:?}"
    );

    assert_same(&path, &bytes);
}

#[test]
fn the_limit_of_a_download_is_still_there_and_still_holds_after_the_engine_started_again() {
    let bytes = noise(3 * MB, 21);
    let served = Arc::clone(&bytes);
    let site = Site::answering(move |_| Answer::file(&served));
    let mut person = Person::preferring(|prefs| prefs.begins_at_once = false);

    let number = person.adds(site.link("slowed.bin"));

    person.chooses(number);
    person.says(Message::AsksForALimit);
    person.says(Message::LimitsDownload(1));
    person.says(Message::LimitsUpload(2));
    person.says(Message::PutsAway);
    person.comes_to(number, "limited", |row| row.limits.down == 1);
    person.ends_and_starts_again();
    person.until("there again", |app| !app.told.downloads.is_empty());

    let number = person.app.told.downloads[0].number;

    assert_eq!(person.row(number).limits, Speeds { down: 1, up: 2 });

    let begun = Instant::now();

    person.chooses(number);
    person.says(Message::GoesOn);

    let path = person.finishes(number);

    assert!(
        begun.elapsed() > Duration::from_millis(2000),
        "{:?}",
        begun.elapsed()
    );

    assert_same(&path, &bytes);
}

#[test]
fn of_the_limit_of_one_download_and_that_of_all_the_lower_one_rules() {
    let bytes = noise(3 * MB, 24);
    let served = Arc::clone(&bytes);
    let site = Site::answering(move |_| Answer::file(&served));

    for (of_all, of_one) in [(1, 8), (8, 1)] {
        let mut person = Person::preferring(|prefs| {
            prefs.begins_at_once = false;
            prefs.limits.down = of_all;
        });

        let number = person.adds(site.link("slowed.bin"));

        person.chooses(number);
        person.says(Message::AsksForALimit);
        person.says(Message::LimitsDownload(of_one));
        person.says(Message::PutsAway);
        person.comes_to(number, "limited", |row| row.limits.down == of_one);

        let begun = Instant::now();

        person.says(Message::GoesOn);
        person.finishes(number);

        assert!(
            begun.elapsed() > Duration::from_millis(2000),
            "{of_all} of all and {of_one} of one took {:?}",
            begun.elapsed()
        );
    }
}

#[test]
fn a_folder_of_a_kind_that_is_gone_is_made_again() {
    let bytes = noise(MB, 22);
    let served = Arc::clone(&bytes);
    let site = Site::answering(move |_| Answer::file(&served));
    let mut person = Person::new();

    let music = person.folder.join("gone/music");

    person.app.prefs.folders.insert(Sort::Music, music.clone());

    let number = person.adds(site.link("song.mp3"));
    let path = person.finishes(number);

    assert_eq!(path, music.join("song.mp3"));

    assert_same(&path, &bytes);
}

#[test]
fn where_the_folder_of_a_kind_cannot_be_made_the_usual_one_is_used_and_that_is_said() {
    let bytes = noise(MB, 23);
    let served = Arc::clone(&bytes);
    let site = Site::answering(move |_| Answer::file(&served));
    let mut person = Person::new();

    let file = person.folder.join("in-the-way");

    fs::write(&file, "x").unwrap();
    person
        .app
        .prefs
        .folders
        .insert(Sort::Music, file.join("music"));

    let number = person.adds(site.link("song.mp3"));
    let path = person.finishes(number);

    assert_eq!(path, person.folder.join("got/song.mp3"));

    assert_same(&path, &bytes);

    assert!(person.ended.contains(&Event::FolderNotMade {
        folder: file.join("music"),
        instead: person.folder.join("got"),
    }));
}

#[test]
fn a_checksum_of_a_metalink_is_compared_and_a_damaged_file_is_told_of() {
    let bytes = noise(MB, 13);
    let served = Arc::clone(&bytes);
    let site = Site::answering(move |_| Answer::file(&served));
    let right: String = Sha1::digest(&**bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let wrong = "0".repeat(40);
    let file = |name: &str, sum: &str| {
        format!(
            "<file name=\"{name}\"><size>{MB}</size><hash type=\"sha-1\">{sum}</hash><url>{}</url></file>",
            site.link(name)
        )
    };

    let metalink = format!(
        "<?xml version=\"1.0\"?><metalink xmlns=\"urn:ietf:params:xml:ns:metalink\">{}{}</metalink>",
        file("right.bin", &right),
        file("wrong.bin", &wrong)
    );
    let mut person = Person::new();

    let link = person.writes("both.meta4", metalink.as_bytes());

    person.says(Message::Brings(vec![link]));
    person.until("two links", |app| {
        app.adding.as_ref().unwrap().looked.len() == 2
    });
    person.brings(Vec::new());
    person.says(Message::AddsNow);
    person.until("both in the list", |app| app.told.downloads.len() == 2);

    let numbers: Vec<Number> = person
        .app
        .told
        .downloads
        .iter()
        .map(|row| row.number)
        .collect();
    let path = person.finishes(numbers[0]);

    assert_same(&path, &bytes);

    assert_eq!(person.fails(numbers[1]), "Damaged");
    assert_eq!(person.what_was_got(), ["right.bin"]);

    person.chooses(numbers[0]);
    person.says(Message::TellsDetails);
    person.until("details", |app| {
        app.details
            .as_ref()
            .is_some_and(|details| details.checksum == Checksum::Matches)
    });
}

#[test]
fn a_page_for_members_is_signed_in_to_and_a_wrong_password_is_told_of() {
    let bytes = noise(MB, 14);
    let served = Arc::clone(&bytes);
    let site = Site::answering(move |request| {
        if request.is_signed_in() {
            Answer::file(&served)
        } else {
            Answer::AsksForASignIn
        }
    });
    let mut person = Person::new();

    let signs_in = |person: &mut Person, password: &str| {
        person.says(Message::TogglesRemember);
        person.says(Message::UserTyped("ines".to_owned()));
        person.says(Message::PasswordTyped(Secret::of(password)));
        person.says(Message::SignsInNow);
    };

    person.brings(vec![site.link("photos.zip")]);

    assert!(!person.app.signing.as_ref().unwrap().is_wrong);

    signs_in(&mut person, "ship");
    person.until("refused", |app| {
        app.signing.as_ref().is_some_and(|signing| signing.is_wrong)
    });
    signs_in(&mut person, "boat");
    person.until("looked up", |app| {
        app.adding.as_ref().unwrap().count() == 1
            && matches!(
                app.adding.as_ref().unwrap().looked[0].stand,
                LookedUp::Found(_)
            )
    });
    person.says(Message::AddsNow);
    person.until("in the list", |app| !app.told.downloads.is_empty());

    let number = person.app.told.downloads[0].number;
    let path = person.finishes(number);

    assert_same(&path, &bytes);
}

#[test]
fn what_is_removed_while_it_loads_leaves_nothing_behind() {
    let bytes = noise(8 * MB, 15);
    let site = Site::answering(move |_| slow(&bytes, MB));
    let mut person = Person::new();

    let number = person.adds(site.link("unwanted.zip"));

    person.comes_to(number, "begun", |row| row.done > MB as u64);

    assert_ne!(person.what_was_got(), [""; 0]);

    person.says(Message::RemovesNow(vec![number]));
    person.until("gone", |app| app.told.downloads.is_empty());

    let folder = person.folder.join("got");

    torrents::waits(|| fs::read_dir(&folder).unwrap().next().is_none());
}

#[test]
#[ignore = "needs a GPU and measures"]
fn a_list_of_a_thousand_answers_keys_and_the_wheel_within_a_frame_while_it_loads() {
    const COUNT: usize = 1_000;
    const TIMES: usize = 200;
    const ROUNDS: usize = 3;
    const A_FRAME_AT_144: Duration = Duration::from_micros(6_900);

    let bytes = noise(40 * MB, 16);
    let site = Site::answering(move |_| slow(&bytes, MB / 2));
    let mut person = Person::preferring(|prefs| prefs.limits.at_once = 12);

    let orders = (0..COUNT)
        .map(|number| Order {
            link: site.link(&format!("film-{number:04}.mkv")),
            folder: person.folder.join("got"),
            instead: None,
            wanted: None,
            sign_in: None,
            is_paused: false,
            through: None,
        })
        .collect();

    person.behind.wishes(Wish::Add(orders));
    person.until("all there", |app| {
        app.told.downloads.len() == COUNT && app.counts.downloading == 12
    });

    let renderer = Renderer::open_to_draw().unwrap();
    let settings = Settings::default();
    let app = FetchApp::new(Arc::clone(&person.behind), person.prefs.clone(), Vec::new());

    let measure = Window::measure_of(&renderer, &settings);
    let mut window = Window::of(app, &settings, measure);

    window.is_sized(1000, 660);
    window.points(Pointed::Moved { x: 600.0, y: 250.0 });

    for _ in 0..30 {
        window.hears_what_is_posted();

        let _ = window.pictured(&renderer).unwrap();

        std::thread::sleep(Duration::from_millis(10));
    }

    let mut measured = |what: &str, does: &dyn Fn(&mut Window)| {
        let mut took: Vec<Duration> = (0..TIMES)
            .map(|_| {
                let begun = Instant::now();

                window.hears_what_is_posted();
                does(&mut window);

                let _ = window.pictured(&renderer).unwrap();
                let took = begun.elapsed();

                std::thread::sleep(Duration::from_millis(5));
                took
            })
            .collect();

        took.sort();
        println!(
            "{what} to frame: middle {:?}, 99 of 100 {:?}, longest {:?}",
            took[TIMES / 2],
            took[TIMES * 99 / 100],
            took[TIMES - 1]
        );
        took[TIMES / 2]
    };

    let mut at_best = |what: &str, does: &dyn Fn(&mut Window)| {
        (0..ROUNDS)
            .map(|_| measured(what, does))
            .min()
            .unwrap_or(Duration::MAX)
    };

    let key = at_best("key", &|window| {
        window.types(&KeyEvent::pressed(Key::Down, Modifiers::NONE))
    });
    let wheel = at_best("wheel", &|window| {
        window.points(Pointed::Scrolled {
            across: 0.0,
            down: 40.0,
            is_smooth: true,
        });
    });

    assert!(key < A_FRAME_AT_144 && wheel < A_FRAME_AT_144);
}

#[test]
#[ignore = "needs a GPU and measures"]
fn the_first_picture_and_a_tick_while_it_loads() {
    const TIMES: usize = 40;

    let renderer = Renderer::open_to_draw().unwrap();
    let settings = Settings::default();

    let measure = Window::measure_of(&renderer, &settings);

    let told_after = |tick: usize, count: u64| {
        let mut all = usual();

        all.extend((0..count).map(|number| {
            download(
                100 + number,
                &format!("survey-sheet-{number:05}.tar.zst"),
                40_000_000,
                Stand::Waiting,
            )
        }));

        all[0].speed += tick as u64 * 1_000_000;
        all[0].done += tick as u64 * 5_000_000;
        told(all)
    };
    let middle = |mut all: Vec<Duration>| {
        all.sort();
        all[all.len() / 2]
    };

    for count in [0, 1_000] {
        let (mut first, mut ticks, mut moves) = (Vec::new(), Vec::new(), Vec::new());

        for _ in 0..TIMES {
            let (app, _) = app_with(told_after(0, count));
            let begun = Instant::now();
            let mut window = Window::of(app, &settings, measure.clone());

            window.is_sized(1000, 660);

            let begins = Told {
                lately: Arc::from([]),
                ..told_after(0, count)
            };

            window.says(Message::Heard(Event::Told(begins)));

            let _ = window.pictured(&renderer).unwrap();

            first.push(begun.elapsed());

            for tick in 1..6 {
                let later = told_after(tick, count);
                let begun = Instant::now();

                window.says(Message::Heard(Event::Told(later)));

                let _ = window.pictured(&renderer).unwrap();

                ticks.push(begun.elapsed());
            }

            for place in 4..9 {
                let begun = Instant::now();

                window.says(Message::Picked(Pick::Only(place)));

                let _ = window.pictured(&renderer).unwrap();

                moves.push(begun.elapsed());
            }
        }

        println!(
            "{count} more waiting: first picture {:?}, a tick {:?}, another selected {:?}",
            middle(first),
            middle(ticks),
            middle(moves)
        );
    }
}
