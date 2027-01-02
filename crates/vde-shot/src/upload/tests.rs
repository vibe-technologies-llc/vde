use std::{
    cell::RefCell,
    collections::VecDeque,
    env, fs,
    io::{Read, Write},
    net::{SocketAddr, TcpListener},
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_asking::{Asker, Proxies, Trust};
use vde_core::Secret;
use vde_services::{InMemory, Keys, Shelf, Uploaders};

use super::{
    CANCELS, COPIES, COPIES_THE_DELETION, Deeds, OPENS_THE_LINK, RETRIES, Said, Speaks, UPLOADS,
    Uploading,
};
use crate::kept::{Note, OPENS, SHOWS, Showing};

const KEY: &str = "tern-4711";
const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\npicture";

#[derive(Clone, Debug, PartialEq, Eq)]
struct Shown {
    title: String,
    about: String,
    actions: Vec<&'static str>,
    showing: Showing,
}

#[derive(Default)]
struct Spoken {
    shown: RefCell<Vec<Shown>>,
    answers: RefCell<VecDeque<Said>>,
    has_left: RefCell<bool>,
}

#[derive(Default)]
struct Done {
    all: RefCell<Vec<String>>,
    cannot_copy: bool,
}

struct Desktop {
    folder: PathBuf,
    uploaders: Uploaders,
    speaks: Spoken,
    deeds: Done,
    asked: Arc<Mutex<Vec<Vec<u8>>>>,
}

impl Speaks for Spoken {
    fn shows(&self, note: &Note<'_>, showing: Showing) {
        self.shown.borrow_mut().push(Shown {
            title: note.title.clone(),
            about: note.about.clone(),
            actions: note.actions.iter().map(|(action, _)| *action).collect(),
            showing,
        });
    }

    fn hears(&self, within: Option<Duration>) -> Said {
        let next = self.answers.borrow_mut().pop_front();

        next.unwrap_or(if within.is_some() {
            Said::Nothing
        } else {
            Said::Over
        })
    }

    fn leaves(&self) {
        *self.has_left.borrow_mut() = true;
    }
}

impl Deeds for Done {
    fn copies(&self, link: &str) -> bool {
        self.all.borrow_mut().push(format!("copies {link}"));
        !self.cannot_copy
    }

    fn opens(&self, link: &str) {
        self.all.borrow_mut().push(format!("opens {link}"));
    }

    fn shows_in_its_folder(&self, path: &Path) {
        self.all
            .borrow_mut()
            .push(format!("shows {}", path.display()));
    }
}

impl Desktop {
    fn with(name: &str, answers: &[&str], status: &'static str, said: &'static str) -> Self {
        let folder = env::temp_dir().join(format!("vde-shot-upload-{name}"));
        let _ = fs::remove_dir_all(&folder);
        let asked = Arc::<Mutex<Vec<Vec<u8>>>>::default();
        let address = serves(Arc::clone(&asked), status, said);

        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("a b.png"), PICTURE).unwrap();

        let uploaders = Uploaders {
            shelf: Shelf::at(folder.join("uploaders")),
            keys: Keys::in_a("vde-test", Arc::new(InMemory::default())),
        };
        let text = format!(
            "name = \"Beach\"\nerror = \"error\"\nsecrets.key = \"API key\"\n[upload]\nurl = \"http://{address}/new\"\nheaders.Authorization = \"Bearer {{key}}\"\nfile = {{ field = \"file\", content = \"{{picture}}\" }}\nfinds = {{ link = \"link\", deletion = \"gone\" }}\n"
        );

        uploaders.shelf.keeps("beach", &text).unwrap();
        uploaders
            .keys
            .keeps(
                "Beach".to_owned(),
                ("beach", "key", &[address.to_string()]),
                &Secret::of(KEY),
            )
            .unwrap();

        let desktop = Self {
            folder,
            uploaders,
            speaks: Spoken::default(),
            deeds: Done::default(),
            asked,
        };

        desktop.answers(answers);
        desktop
    }

    fn answers(&self, answers: &[&str]) {
        self.speaks.answers.borrow_mut().extend(
            answers
                .iter()
                .map(|answer| Said::Chosen((*answer).to_owned())),
        );
    }

    fn uploads(&self) {
        self.uploads_and_copies(true);
    }

    fn uploads_and_copies(&self, copies_the_link: bool) {
        Uploading {
            path: &self.picture(),
            uploaders: &self.uploaders,
            asker: Asker::new("vde-test/1", Proxies::None, Trust::System)
                .with_patience(Duration::from_secs(5)),
            wanted: None,
            copies_the_link,
            agreed: self.folder.join("agreed"),
        }
        .runs(&self.speaks, &self.deeds);
    }

    fn picture(&self) -> PathBuf {
        self.folder.join("a b.png")
    }

    fn last(&self) -> Shown {
        self.speaks.shown.borrow().last().unwrap().clone()
    }

    fn done(&self) -> Vec<String> {
        self.deeds.all.borrow().clone()
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn serves(asked: Arc<Mutex<Vec<Vec<u8>>>>, status: &'static str, said: &'static str) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();

    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut heard = Vec::new();
            let mut part = [0; 4096];

            while !heard.ends_with(b"--\r\n") {
                match stream.read(&mut part) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => heard.extend_from_slice(&part[..count]),
                }
            }

            asked.lock().push(heard);

            if status.is_empty() {
                thread::sleep(Duration::from_secs(20));
            }

            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{said}",
                said.len()
            );
        }
    });
    address
}

const FINE: &str = r#"{"link": "https://beach.example/a", "gone": "https://beach.example/x"}"#;

#[test]
fn a_picture_is_only_sent_once_its_server_was_agreed_to_and_that_is_asked_once() {
    let desktop = Desktop::with("asked", &[UPLOADS], "200 Fine", FINE);

    desktop.uploads();

    let first = desktop.speaks.shown.borrow()[0].clone();

    assert_eq!(first.title, "Upload to 127.0.0.1?");
    assert_eq!(first.actions, [UPLOADS, CANCELS]);
    assert!(first.showing.stays);
    assert_eq!(desktop.last().title, "Link copied");
    assert_eq!(desktop.last().about, "https://beach.example/a");
    assert_eq!(
        desktop.last().actions,
        [OPENS, OPENS_THE_LINK, COPIES_THE_DELETION]
    );
    assert_eq!(desktop.done(), ["copies https://beach.example/a"]);

    let sent = desktop.asked.lock()[0].clone();
    let holds = |wanted: &[u8]| sent.windows(wanted.len()).any(|part| part == wanted);

    assert!(holds(PICTURE) && holds(b"a b.png") && holds(b"Bearer tern-4711"));

    desktop.speaks.shown.borrow_mut().clear();
    desktop.uploads();

    assert_eq!(desktop.speaks.shown.borrow()[0].title, "Uploading…");
    assert_eq!(desktop.speaks.shown.borrow()[0].showing.share, Some(0));
    assert_eq!(desktop.asked.lock().len(), 2);
}

#[test]
fn nothing_is_sent_when_the_question_is_answered_with_no_or_not_at_all() {
    for answers in [&[CANCELS][..], &[]] {
        let desktop = Desktop::with("refused", answers, "200 Fine", FINE);

        desktop.uploads();

        assert!(desktop.asked.lock().is_empty());
        assert!(desktop.done().is_empty());
        assert!(*desktop.speaks.has_left.borrow());
        assert!(!desktop.folder.join("agreed").exists());
    }
}

#[test]
fn an_uploader_that_names_another_server_is_asked_about_again() {
    let desktop = Desktop::with("moved", &[UPLOADS], "200 Fine", FINE);

    desktop.uploads();

    let text = desktop.uploaders.shelf.one("beach").unwrap().text;
    let begins = text.find("http://").unwrap();

    let ends = begins + text[begins..].find("/new").unwrap();
    let moved = text.replace(&text[begins..ends], "http://127.0.0.2:9");

    desktop.uploaders.shelf.keeps("beach", &moved).unwrap();
    desktop.uploads();

    assert_eq!(desktop.last().title, "Upload to 127.0.0.2?");
    assert_eq!(desktop.asked.lock().len(), 1);
}

#[test]
fn a_failure_tells_its_reason_keeps_the_picture_and_can_be_tried_again() {
    let desktop = Desktop::with(
        "failed",
        &[UPLOADS],
        "413 Large",
        r#"{"error": "tern-4711 may send 1 MB"}"#,
    );

    desktop.uploads();

    let told = desktop.last();

    assert_eq!(told.title, "Upload failed");
    assert!(told.about.contains("may send 1 MB") && !told.about.contains(KEY));
    assert_eq!(told.actions, [RETRIES, SHOWS]);
    assert_eq!(fs::read(desktop.picture()).unwrap(), PICTURE);

    desktop
        .speaks
        .answers
        .borrow_mut()
        .extend([Said::Nothing, Said::Chosen(SHOWS.to_owned())]);
    desktop.answers(&[RETRIES]);
    desktop.speaks.answers.borrow_mut().pop_front();
    desktop.uploads();

    assert!(desktop.asked.lock().len() >= 2);
}

#[test]
fn a_key_that_is_missing_is_told_before_anything_is_sent() {
    let desktop = Desktop::with("keyless", &[UPLOADS], "200 Fine", FINE);

    desktop.uploaders.keys.forgets("beach").unwrap();
    desktop.uploads();

    assert!(desktop.last().about.contains("API key"));
    assert!(desktop.asked.lock().is_empty());
}

#[test]
fn an_upload_that_is_canceled_ends_at_once_and_says_nothing_more() {
    let desktop = Desktop::with("canceled", &[UPLOADS, CANCELS], "", "");
    let begun = Instant::now();

    desktop.uploads();

    assert!(begun.elapsed() < Duration::from_secs(4));
    assert_eq!(desktop.last().title, "Uploading…");
    assert!(*desktop.speaks.has_left.borrow());
    assert!(desktop.done().is_empty());
}

#[test]
fn the_link_is_only_copied_if_that_is_wanted_and_opened_when_asked() {
    let desktop = Desktop::with("open", &[UPLOADS], "200 Fine", FINE);

    desktop.uploads_and_copies(false);

    assert_eq!(desktop.last().title, "Uploaded");
    assert_eq!(
        desktop.last().actions,
        [OPENS, OPENS_THE_LINK, COPIES, COPIES_THE_DELETION]
    );
    assert!(desktop.done().is_empty());
}

#[test]
fn what_is_chosen_under_the_link_is_done() {
    let desktop = Desktop::with("chosen", &[UPLOADS], "200 Fine", FINE);

    desktop.uploads_and_copies(false);
    desktop.speaks.shown.borrow_mut().clear();

    let uploaded = vde_asking::Uploaded {
        link: "https://beach.example/a".to_owned(),
        thumbnail: None,
        deletion: Some("https://beach.example/x".to_owned()),
    };

    desktop.answers(&[OPENS, OPENS_THE_LINK, COPIES, COPIES_THE_DELETION]);

    Uploading {
        path: &desktop.picture(),
        uploaders: &desktop.uploaders,
        asker: Asker::new("vde-test/1", Proxies::None, Trust::System),
        wanted: None,
        copies_the_link: false,
        agreed: desktop.folder.join("agreed"),
    }
    .tells_the_link(&uploaded, &desktop.speaks, &desktop.deeds);

    assert_eq!(
        desktop.done(),
        [
            "opens https://beach.example/a",
            "opens https://beach.example/a",
            "copies https://beach.example/a",
            "copies https://beach.example/x",
        ]
    );
}

#[test]
fn without_an_uploader_that_is_said() {
    let desktop = Desktop::with("none", &[], "200 Fine", FINE);

    desktop.uploaders.shelf.turns("beach", false).unwrap();
    desktop.uploads();

    assert_eq!(desktop.last().title, "Upload failed");
    assert!(desktop.asked.lock().is_empty());
}
