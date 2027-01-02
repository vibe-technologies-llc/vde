use std::{
    io::{Read, Write},
    net::TcpStream,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use serde_json::{Value, json};

use super::{
    PATIENCE, Person,
    site::{Answer, Site, noise},
};
use crate::{behind::Listening, rpc::SecretFile};

struct Program {
    port: u16,
    token: String,
}

impl Program {
    fn asks(&self, method: &str, mut params: Vec<Value>) -> Value {
        params.insert(0, self.token.clone().into());

        let body =
            json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string();
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();

        write!(
            stream,
            "POST /jsonrpc HTTP/1.1\r\nHost: localhost:{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.port,
            body.len()
        )
        .unwrap();

        let mut reply = String::new();

        stream.read_to_string(&mut reply).unwrap();

        let (_, said) = reply.split_once("\r\n\r\n").unwrap();
        let said: Value = serde_json::from_str(said).unwrap();

        assert!(said.get("error").is_none(), "{method}: {said}");
        said["result"].clone()
    }

    fn waits_for(&self, gid: &Value, wanted: &str) -> Value {
        let until = Instant::now() + PATIENCE;

        loop {
            let status = self.asks("aria2.tellStatus", vec![gid.clone()]);

            if status["status"] == wanted {
                return status;
            }

            assert!(Instant::now() < until, "never {wanted}: {status}");

            thread::sleep(Duration::from_millis(20));
        }
    }
}

fn let_in(person: &Person) -> Program {
    let mut prefs = person.prefs.clone();

    prefs.other_programs.may_add = true;
    prefs.other_programs.port = 0;
    person.behind.knows(&prefs);
    person.behind.lives_in(
        SecretFile::at(person.folder.join("secret")),
        person.folder.clone(),
    );
    person.behind.serves();

    let Listening::On(port) = person.behind.listening() else {
        panic!("not listening");
    };

    Program {
        port,
        token: format!("token:{}", person.behind.secret().unwrap().reveal()),
    }
}

#[test]
fn a_link_handed_over_by_another_program_is_loaded_to_the_end_and_told_complete() {
    let bytes = noise(3_000_000, 5);
    let served = Arc::clone(&bytes);
    let site = Site::answering(move |_| Answer::file(&served));
    let mut person = Person::new();

    let program = let_in(&person);

    let gid = program.asks("aria2.addUri", vec![json!([site.link("kestrel.iso")])]);
    let status = program.waits_for(&gid, "complete");

    person.until("listed", |app| {
        app.told
            .downloads
            .iter()
            .any(|download| download.name == "kestrel.iso")
    });

    assert!(person.app.adding.is_none());

    assert_eq!(status["completedLength"], "3000000");
    assert_eq!(status["errorCode"], "0");
    assert_eq!(person.what_was_got(), ["kestrel.iso"]);
    assert!(std::fs::read(person.folder.join("got/kestrel.iso")).unwrap() == *bytes);
    assert_eq!(
        status["files"][0]["path"],
        person.folder.join("got/kestrel.iso").display().to_string()
    );
    assert_eq!(
        program.asks(
            "aria2.tellStopped",
            vec![json!(0), json!(9), json!(["gid"])]
        ),
        json!([{ "gid": gid }])
    );
}

#[test]
fn a_gid_stays_what_it_was_when_the_program_starts_again() {
    let bytes = noise(100_000, 6);
    let served = Arc::clone(&bytes);
    let site = Site::answering(move |_| Answer::file(&served));
    let mut person = Person::new();

    let program = let_in(&person);

    let gid = program.asks("aria2.addUri", vec![json!([site.link("a.bin")])]);

    program.waits_for(&gid, "complete");
    person.ends_and_starts_again();

    let again = let_in(&person);

    assert_eq!(
        again.asks("aria2.tellStatus", vec![gid.clone(), json!(["status"])]),
        json!({ "status": "complete" })
    );
}

#[test]
fn cookies_and_the_referrer_a_program_gives_go_to_the_host_of_the_link_alone() {
    let bytes = noise(100_000, 7);
    let heard = Arc::new(Mutex::new(
        Vec::<(String, Option<String>, Option<String>)>::new(),
    ));

    let other_heard = Arc::clone(&heard);
    let served = Arc::clone(&bytes);

    let other = Site::answering(move |request| {
        other_heard.lock().push((
            "other".to_owned(),
            request.field("cookie").map(str::to_owned),
            request.field("referer").map(str::to_owned),
        ));
        Answer::file(&served)
    });
    let elsewhere = other.link("c.bin").replace("127.0.0.1", "localhost");

    let first_heard = Arc::clone(&heard);
    let first = Site::answering(move |request| {
        first_heard.lock().push((
            "first".to_owned(),
            request.field("cookie").map(str::to_owned),
            request.field("referer").map(str::to_owned),
        ));
        Answer::MovedTo(elsewhere.clone())
    });

    let person = Person::new();
    let program = let_in(&person);
    let gid = program.asks(
        "aria2.addUri",
        vec![
            json!([first.link("c.bin")]),
            json!({ "header": ["Cookie: id=7"], "referer": "http://127.0.0.1/page" }),
        ],
    );

    program.waits_for(&gid, "complete");

    let heard = heard.lock();

    assert!(
        heard
            .iter()
            .filter(|(who, ..)| who == "first")
            .all(|(_, cookie, referer)| {
                cookie.as_deref() == Some("id=7")
                    && referer.as_deref() == Some("http://127.0.0.1/page")
            })
    );
    assert!(heard.iter().any(|(who, ..)| who == "other"));
    assert!(
        heard
            .iter()
            .filter(|(who, ..)| who == "other")
            .all(|(_, cookie, referer)| { cookie.is_none() && referer.is_none() })
    );
}
