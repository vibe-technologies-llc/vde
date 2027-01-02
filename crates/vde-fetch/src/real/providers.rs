use std::{
    fs,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use serde_json::json;
use vde_core::Secret;
use vde_services::{Asked, Keyring, Keys, Shelf, listed};

use super::{
    MB, Person,
    site::{Answer, Bytes, Request, Site, noise},
    torrents::{described, tracker},
};
use crate::{
    app::{Message, With},
    fetches::{Number, Stand},
    providers::{Places, trade},
};

const KEY: &str = "tern-4711";
const MAGNET: &str = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Atlas";

const TORRENTS: &str = r#"
name = "Atoll"
ok = "fine == true"
error = "told"

[secrets]
key = "API key"

[headers]
Authorization = "Bearer {key}"

[ways.torrent]
takes = ["magnets", "torrents"]

[ways.torrent.send]
url = "HERE/send"
multipart = { magnet = "{magnet}" }
finds = { id = "data.id" }

[ways.torrent.send-file]
url = "HERE/send"
file = { field = "file", content = "{torrent}" }
finds = { id = "data.id" }

[ways.torrent.look]
url = "HERE/list"
query = { id = "{id}" }

[ways.torrent.state]
ready = "data.done and data.here"
failed = 'data.state == "dead"'
share = "data.share"
word = "data.state"
name = "data.name"
size = "data.size"
every-seconds = 20
at-most-hours = 1

[ways.torrent.files]
list = "data.files"
id = "id"
name = "name"
size = "size"

[ways.torrent.link]
url = "HERE/real"
query = { token = "{key}", id = "{id}", file = "{file_id}" }
finds = { link = "data" }

[ways.torrent.remove]
url = "HERE/control"
json = { id = "{id}", does = "delete" }

[ways.web]
takes = ["links"]
hosts = ["127.0.0.1"]

[ways.web.send]
url = "HERE/web"
form = { link = "{link}" }
finds = { id = "data.web" }

[ways.web.look]
url = "HERE/list"
query = { id = "{id}" }

[ways.web.state]
ready = "data.done"

[ways.web.link]
url = "HERE/real"
query = { token = "{key}", web = "{id}" }
finds = { link = "data" }
"#;

const UNLOCKS: &str = r#"
name = "Reef"
error = "error"

[secrets]
key = "Token"

[headers]
Authorization = "Bearer {key}"

[ways.torrent]
takes = ["magnets"]
choose-when = 'status == "waiting_files_selection"'

[ways.torrent.send]
url = "HERE/torrents/addMagnet"
form = { magnet = "{magnet}" }
finds = { id = "id" }

[ways.torrent.choose]
url = "HERE/torrents/selectFiles/{id}"
form = { files = "all" }

[ways.torrent.look]
url = "HERE/torrents/info/{id}"

[ways.torrent.state]
ready = 'status == "downloaded"'
failed = 'status in ["magnet_error", "error", "virus", "dead"]'
share = "progress"
share-whole = 100
name = "filename"
every-seconds = 5

[ways.torrent.files]
list = "links[*]"
id = "$"

[ways.torrent.link]
url = "HERE/unrestrict/link"
form = { link = "{file_id}" }
finds = { link = "download", name = "filename", size = "filesize" }
"#;

#[derive(Default)]
struct Seen {
    asked: Mutex<Vec<String>>,
    looks: AtomicU32,
    links: AtomicU32,
    is_ready: AtomicBool,
}

impl Seen {
    fn heard(&self, request: &Request) {
        self.asked.lock().push(format!(
            "{} {} {}",
            request.method,
            request.path,
            String::from_utf8_lossy(&request.body)
        ));
    }

    fn all(&self) -> String {
        self.asked.lock().join("\n")
    }
}

fn says(answer: &serde_json::Value) -> Answer {
    Answer::Says(200, answer.to_string())
}

fn here(request: &Request, path: &str) -> String {
    format!("http://{}{path}", request.field("host").unwrap_or_default())
}

fn atoll(seen: &Arc<Seen>, files: Vec<(&'static str, Bytes)>) -> Site {
    let seen = Arc::clone(seen);

    Site::answering(move |request| {
        let (path, _) = request.path.split_once('?').unwrap_or((&request.path, ""));

        if let Some(number) = path.strip_prefix("/files/") {
            return Answer::file(&files[number.parse::<usize>().unwrap()].1);
        }

        seen.heard(request);

        if request.field("authorization") != Some(&format!("Bearer {KEY}")) {
            return Answer::Says(401, json!({"told": "Who are you?"}).to_string());
        }

        match path {
            "/send" => says(&json!({"fine": true, "data": {"id": 7}})),
            "/web" => says(&json!({"fine": true, "data": {"web": 9}})),

            "/list" => {
                seen.looks.fetch_add(1, Ordering::Relaxed);

                let is_ready = seen.is_ready.load(Ordering::Relaxed);
                let listed: Vec<_> = files
                    .iter()
                    .enumerate()
                    .map(|(at, (name, bytes))| {
                        json!({"id": at, "name": format!("Atlas/{name}"), "size": bytes.len()})
                    })
                    .collect();

                says(&json!({"fine": true, "data": {
                    "done": is_ready, "here": is_ready, "name": "Atlas", "share": 0.43,
                    "state": "down_loading", "size": 5_000_000,
                    "files": if is_ready { json!(listed) } else { json!(null) },
                }}))
            }

            "/real" => {
                let number = seen.links.fetch_add(1, Ordering::Relaxed);
                let file = request
                    .path
                    .split("file=")
                    .nth(1)
                    .and_then(|rest| rest.split('&').next())
                    .unwrap_or("0")
                    .to_owned();

                says(&json!({
                    "fine": true,
                    "data": here(request, &format!("/files/{file}?pass={number}")),
                }))
            }

            _ => says(&json!({"fine": true})),
        }
    })
}

fn with_a_provider(text: &str, site: &Site) -> Person {
    let mut person = Person::preferring(|prefs| prefs.usual_provider = Some("atoll".to_owned()));

    person.has_a_provider("atoll", text, site);
    person
}

impl Person {
    fn places(&self) -> Places {
        Places {
            shelf: Shelf::at(self.folder.join("providers")),
            keys: Keys::in_a("vde-test", Arc::clone(&self.keyring) as Arc<dyn Keyring>),
        }
    }

    fn has_a_provider(&mut self, id: &str, text: &str, site: &Site) {
        let places = self.places();
        let here = site.link("");

        places
            .shelf
            .keeps(id, &text.replace("HERE", here.trim_end_matches('/')))
            .unwrap();
        self.has_the_key(id, KEY, site);
        self.knows_its_providers();
    }

    fn has_the_key(&self, id: &str, key: &str, site: &Site) {
        let host = site.link("").replace("http://", "").replace('/', "");

        self.places()
            .keys
            .keeps("Key".to_owned(), (id, "key", &[host]), &Secret::of(key))
            .unwrap();
    }

    fn knows_its_providers(&mut self) {
        let all = listed(&trade(self.places()));

        self.says(Message::Providers(Asked::Listed(all)));
    }

    fn gives_to_the_provider(&mut self, link: &str) -> Number {
        let before = self.app.told.downloads.len();

        self.says(Message::Brings(vec![link.to_owned()]));
        self.says(Message::AddsNow);

        assert!(self.app.adding.is_none(), "it cannot be added");

        self.until("with the provider", |app| app.told.downloads.len() > before);
        self.app.told.downloads[before].number
    }

    fn all_finish(&mut self, count: usize) {
        self.until("all finished", |app| {
            app.told.downloads.len() == count
                && app.told.downloads.iter().all(|row| row.stand.is_finished())
        });
    }

    fn written_anywhere(&self, sought: &str) -> Vec<String> {
        fn walks(folder: &Path, sought: &[u8], found: &mut Vec<String>) {
            for entry in fs::read_dir(folder).unwrap().flatten() {
                let path = entry.path();

                if path.is_dir() {
                    walks(&path, sought, found);
                } else if fs::read(&path)
                    .unwrap_or_default()
                    .windows(sought.len())
                    .any(|window| window == sought)
                {
                    found.push(path.display().to_string());
                }
            }
        }

        let mut found = Vec::new();

        walks(&self.folder, sought.as_bytes(), &mut found);
        found
    }
}

#[test]
fn a_magnet_is_handed_to_the_provider_and_its_files_come_into_a_folder_of_its_name() {
    let seen = Arc::<Seen>::default();
    let files = [noise(MB, 1), noise(MB / 2, 2)];

    let site = atoll(
        &seen,
        vec![
            ("north.zip", Arc::clone(&files[0])),
            ("maps/south.zip", Arc::clone(&files[1])),
        ],
    );
    let mut person = with_a_provider(TORRENTS, &site);

    let number = person.gives_to_the_provider(MAGNET);

    person.comes_to(number, "half way with the provider", |row| {
        row.stand
            == Stand::WithProvider {
                name: "Atoll".to_owned(),
                word: "down loading".to_owned(),
                percent: Some(43),
            }
    });

    assert_eq!(person.behind.link_of(number).as_deref(), Some(MAGNET));
    assert_eq!(person.row(number).size, Some(5_000_000));

    seen.is_ready.store(true, Ordering::Relaxed);
    person.all_finish(2);

    let folder = person.folder.join("got/Atlas");

    assert_eq!(fs::read(folder.join("north.zip")).unwrap(), *files[0]);
    assert_eq!(fs::read(folder.join("maps/south.zip")).unwrap(), *files[1]);
    assert!(seen.all().contains(MAGNET));

    for row in person.app.told.downloads.iter() {
        assert_eq!(person.behind.link_of(row.number).as_deref(), Some(MAGNET));
    }

    person.behind.ends();

    assert_eq!(person.written_anywhere(KEY), [""; 0]);
    assert_eq!(person.written_anywhere("?pass="), [""; 0]);
}

#[test]
fn a_torrent_file_is_sent_along_and_what_is_not_ticked_is_left_with_the_provider() {
    let seen = Arc::<Seen>::default();
    let files = [noise(MB, 3), noise(MB / 2, 4)];

    let site = atoll(
        &seen,
        vec![
            ("north.zip", Arc::clone(&files[0])),
            ("south.zip", Arc::clone(&files[1])),
        ],
    );
    let mut person = with_a_provider(TORRENTS, &site);
    let bytes = described(
        &[("north.zip", &files[0]), ("south.zip", &files[1])],
        &tracker(),
    );

    let path = person.writes("atlas.torrent", &bytes);

    seen.is_ready.store(true, Ordering::Relaxed);
    person.brings(vec![path]);

    let first = person.app.adding.as_ref().unwrap().looked[0]
        .files
        .iter()
        .position(|file| file.path.ends_with("north.zip"))
        .unwrap();

    person.says(Message::TicksAFile(first));
    person.says(Message::AddsNow);
    person.all_finish(1);

    assert!(
        seen.all()
            .contains("name=\"file\"; filename=\"atlas.torrent\"")
    );
    assert!(seen.all().contains("8:announce"));
    assert_eq!(
        person.row(person.app.told.downloads[0].number).name,
        "south.zip"
    );
}

#[test]
fn a_link_goes_over_the_provider_or_directly_as_the_person_says() {
    let seen = Arc::<Seen>::default();
    let site = atoll(&seen, vec![("a", noise(MB, 5))]);
    let mut person = with_a_provider(TORRENTS, &site);
    let link = site.link("files/0");

    seen.is_ready.store(true, Ordering::Relaxed);
    person.gives_to_the_provider(&link);
    person.all_finish(1);

    assert!(seen.all().contains("POST /web link=http%3A%2F%2F127.0.0.1"));
    assert!(seen.all().contains("web=9"));

    let asked = seen.asked.lock().len();

    person.says(Message::Brings(vec![link]));
    person.says(Message::DownloadsWith(With::Direct));
    person.says(Message::AddsNow);
    person.all_finish(2);

    assert_eq!(seen.asked.lock().len(), asked);
}

#[test]
fn files_are_chosen_once_they_are_known_and_every_link_is_unlocked_on_its_own() {
    let seen = Arc::<Seen>::default();
    let stage = Arc::new(AtomicU32::new(0));
    let (heard, files) = (Arc::clone(&seen), [noise(MB, 6), noise(MB, 7)]);
    let served = files.clone();

    let site = Site::answering(move |request| {
        if let Some(number) = request.path.strip_prefix("/files/") {
            return Answer::file(&served[number.parse::<usize>().unwrap()]);
        }

        heard.heard(request);

        match request.path.as_str() {
            "/torrents/addMagnet" => Answer::Says(201, json!({"id": "AB1"}).to_string()),

            "/torrents/selectFiles/AB1" => {
                stage.store(10, Ordering::Relaxed);
                Answer::Status(204)
            }

            "/torrents/info/AB1" => says(&match stage.fetch_add(1, Ordering::Relaxed) {
                ..2 => json!({"status": "magnet_conversion", "progress": 0}),
                2..10 => json!({"status": "waiting_files_selection", "progress": 0}),
                10..12 => json!({"status": "downloading", "progress": 60}),
                _ => json!({
                    "status": "downloaded", "progress": 100, "filename": "Atlas",
                    "links": ["https://far.example/d/0", "https://far.example/d/1"],
                }),
            }),

            "/unrestrict/link" => {
                let number = if request.body.ends_with(b"1") { 1 } else { 0 };

                says(&json!({
                    "filename": format!("part {number}.bin"),
                    "filesize": MB,
                    "download": here(request, &format!("/files/{number}")),
                }))
            }

            _ => Answer::Status(404),
        }
    });
    let mut person = with_a_provider(UNLOCKS, &site);

    person.gives_to_the_provider(MAGNET);
    person.all_finish(2);

    let folder = person.folder.join("got/Atlas");

    assert_eq!(fs::read(folder.join("part 0.bin")).unwrap(), *files[0]);
    assert_eq!(fs::read(folder.join("part 1.bin")).unwrap(), *files[1]);
    assert_eq!(seen.all().matches("selectFiles").count(), 1);
    assert!(seen.all().contains("files=all"));
}

#[test]
fn a_real_link_that_is_over_is_asked_for_again_and_the_download_goes_on() {
    let seen = Arc::<Seen>::default();
    let bytes = noise(8 * MB, 8);

    let (heard, served) = (Arc::clone(&seen), Arc::clone(&bytes));
    let is_over = Arc::new(AtomicBool::new(false));
    let over = Arc::clone(&is_over);

    let site = Site::answering(move |request| match request.path.split('?').next() {
        Some("/files/0") if request.path.ends_with("pass=0") && over.load(Ordering::Relaxed) => {
            Answer::Status(403)
        }

        Some("/files/0") => super::slow(&served, MB),
        Some("/web") => says(&json!({"fine": true, "data": {"web": 9}})),
        Some("/list") => says(&json!({"fine": true, "data": {"done": true}})),

        Some("/real") => {
            let number = heard.links.fetch_add(1, Ordering::Relaxed);

            says(&json!({
                "fine": true,
                "data": here(request, &format!("/files/0?pass={number}")),
            }))
        }

        _ => Answer::Status(404),
    });
    let mut person = with_a_provider(TORRENTS, &site);

    person.gives_to_the_provider(&site.link("files/0"));
    person.until("begun", |app| {
        app.told.downloads.iter().any(|row| row.done > MB as u64)
    });

    let number = person.app.told.downloads[0].number;

    person.chooses(number);
    person.says(Message::Pauses);
    person.comes_to(number, "paused", |row| row.stand == Stand::Paused);
    is_over.store(true, Ordering::Relaxed);
    person.says(Message::GoesOn);

    let path = person.finishes(number);

    assert_eq!(fs::read(path).unwrap(), *bytes);
    assert_eq!(seen.links.load(Ordering::Relaxed), 2);
    assert!(site.sent() < 11 * MB as u64, "{}", site.sent());
    assert!(
        person
            .ended
            .iter()
            .all(|event| !matches!(event, crate::fetches::Event::Failed(_)))
    );
}

#[test]
fn a_wrong_key_is_told_on_the_row_and_the_right_one_goes_on_with_retry() {
    let seen = Arc::<Seen>::default();
    let site = atoll(&seen, vec![("a.zip", noise(MB, 9))]);
    let mut person = with_a_provider(TORRENTS, &site);

    seen.is_ready.store(true, Ordering::Relaxed);
    person.has_the_key("atoll", "gull-1", &site);

    let number = person.gives_to_the_provider(MAGNET);

    assert_eq!(person.fails(number), "API key refused");

    let Stand::Failed(why) = person.row(number).stand.clone() else {
        unreachable!();
    };

    assert_eq!(why.about, "The API key was refused: Who are you?");
    assert_eq!(seen.asked.lock().len(), 1);

    person.has_the_key("atoll", KEY, &site);
    person.says(Message::Retries(number));
    person.all_finish(1);
}

#[test]
fn what_is_never_ready_ends_after_its_time_and_what_has_failed_there_says_so() {
    let seen = Arc::<Seen>::default();
    let site = atoll(&seen, Vec::new());
    let mut person = with_a_provider(TORRENTS, &site);

    let number = person.gives_to_the_provider(MAGNET);

    assert_eq!(person.fails(number), "Took too long");

    let looks = seen.looks.load(Ordering::Relaxed);

    thread::sleep(Duration::from_millis(300));

    assert!((3..200).contains(&looks), "{looks}");
    assert_eq!(seen.looks.load(Ordering::Relaxed), looks);

    let dead = Site::answering(|request| {
        says(&if request.path == "/send" {
            json!({"fine": true, "data": {"id": 7}})
        } else {
            json!({"fine": true, "data": {"state": "dead"}})
        })
    });

    person.has_a_provider("atoll", TORRENTS, &dead);

    let number = person.gives_to_the_provider(MAGNET);

    assert_eq!(person.fails(number), "Provider error");
}

#[test]
fn answers_that_are_broken_huge_or_lead_astray_fail_with_a_reason() {
    for (answer, looks) in [
        ("<html>".to_owned(), 0),
        ("x".repeat(5 * MB), 0),
        (json!({"fine": true, "data": {}}).to_string(), 0),
        (json!({"fine": true, "data": {"done": true, "here": true, "files": []}}).to_string(), 1),
        (
            json!({"fine": true, "data": {"done": true, "here": true, "files": [{"id": "..", "name": "a"}]}})
                .to_string(),
            2,
        ),
        (json!({"fine": true, "data": "ftp://127.0.0.1/a"}).to_string(), 2),
        (json!({"fine": true, "data": format!("http://127.0.0.1/a?{KEY}")}).to_string(), 2),
    ] {
        let site = Site::answering(move |request| {
            let path = request.path.split('?').next().unwrap();

            match (path, looks) {
                ("/send", 1 | 2) => says(&json!({"fine": true, "data": {"id": 7}})),
                ("/list", 2) => says(&json!({"fine": true, "data": {
                    "done": true, "here": true, "files": [{"id": 1, "name": "a"}],
                }})),
                _ => Answer::Says(200, answer.clone()),
            }
        });
        let mut person = with_a_provider(TORRENTS, &site);

        let number = person.gives_to_the_provider(MAGNET);

        assert_eq!(person.fails(number), "Provider error");
        assert_eq!(person.app.told.downloads.len(), 1);
    }
}

#[test]
fn the_provider_is_asked_on_after_a_restart_and_not_while_paused() {
    let seen = Arc::<Seen>::default();
    let site = atoll(&seen, vec![("a.zip", noise(MB, 10))]);
    let mut person = with_a_provider(TORRENTS, &site);

    let number = person.gives_to_the_provider(MAGNET);

    person.comes_to(number, "looked at", |row| {
        matches!(
            row.stand,
            Stand::WithProvider {
                percent: Some(_),
                ..
            }
        )
    });
    person.chooses(number);
    person.says(Message::Pauses);
    person.comes_to(number, "paused", |row| row.stand == Stand::Paused);
    thread::sleep(Duration::from_millis(60));

    let looks = seen.looks.load(Ordering::Relaxed);

    person.ends_and_starts_again();
    person.until("there again", |app| app.told.downloads.len() == 1);
    thread::sleep(Duration::from_millis(200));

    assert_eq!(seen.looks.load(Ordering::Relaxed), looks);
    assert_eq!(person.row(number).stand, Stand::Paused);

    seen.is_ready.store(true, Ordering::Relaxed);
    person.chooses(number);
    person.says(Message::GoesOn);
    person.all_finish(1);

    assert_eq!(seen.all().matches("POST /send").count(), 1);
}

#[test]
fn what_is_removed_here_is_removed_there_where_the_file_says_how() {
    let seen = Arc::<Seen>::default();
    let site = atoll(&seen, Vec::new());
    let mut person = with_a_provider(TORRENTS, &site);

    let number = person.gives_to_the_provider(MAGNET);

    person.comes_to(number, "looked at", |row| {
        matches!(
            row.stand,
            Stand::WithProvider {
                percent: Some(_),
                ..
            }
        )
    });
    person.says(Message::RemovesNow(vec![number]));
    person.until("gone", |app| app.told.downloads.is_empty());

    for _ in 0..100 {
        if seen.all().contains("/control") {
            break;
        }

        thread::sleep(Duration::from_millis(20));
    }

    let asked = seen.all();
    let (_, told) = asked.split_once("POST /control ").unwrap();

    assert!(told.starts_with(r#"{"does":"delete","id":7}"#), "{told}");
}
