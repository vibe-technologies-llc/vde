use std::{
    sync::{Arc, atomic::Ordering},
    thread,
    time::{Duration, Instant},
};

use serde::Deserialize;
use serde_json::json;
use toml::Spanned;
use vde_asking::{
    Asker, Attached, Flaw, FlawKind, Proxies, Request, Scope, Stop, Trouble, Trust, Value, Values,
    Written, read,
};
use vde_core::Secret;

use crate::service::{Answer, Asked, Service};

const KEY: &str = "tern 47/11";

#[derive(Deserialize)]
struct One {
    request: Spanned<Written>,
}

fn flawed(text: &str) -> Flaw {
    described(text).unwrap_err()
}

fn described(text: &str) -> Result<Request, Flaw> {
    let one: One = read(text)?;

    Request::read(
        &one.request,
        &Scope::of(&["link", "key", "name"], &["file"]),
        None,
    )
}

fn request(service: &Service, text: &str) -> Request {
    let text = text.replace("HERE", &format!("http://{}", service.address));

    described(&format!("[request]\n{text}")).unwrap()
}

fn values() -> Values {
    Values::default()
        .with("key", Value::Secret(Secret::of(KEY)))
        .with("link", Value::text("magnet:?xt=1&dn=a \"b\""))
        .with("name", Value::text("harbour"))
        .with(
            "file",
            Value::File(Attached {
                name: "a\"\r\nb.torrent".to_owned(),
                kind: "application/x-bittorrent".to_owned(),
                bytes: b"d4:infoe\0\xff".as_slice().into(),
            }),
        )
}

fn asker() -> Asker {
    Asker::new("vde-test/1", Proxies::None, Trust::System).with_patience(Duration::from_secs(5))
}

fn asks(request: &Request) -> Result<Values, Trouble> {
    let found = asker().asks(request, &values(), &Stop::new())?;

    request.values_in(&found)
}

fn fine(_: &Asked) -> Answer {
    Answer::json(&json!({"success": true, "data": {"id": 7, "name": "x"}}))
}

#[test]
fn a_request_is_sent_as_it_was_described_and_its_answer_is_searched() {
    let service = Service::answering(fine);
    let request = request(
        &service,
        r#"
        url = "HERE/v1/{name}/send?plain=yes"
        query = { link = "{link}" }
        headers = { Authorization = "Bearer {key}" }
        form = { magnet = "{link}", "odd name" = "1" }
        finds = { id = "data.id", whole = { text = true }, number = { pattern = '"id":(\d+)', group = 1 } }
        ok = "success == true"
        "#,
    );

    let found = asks(&request).unwrap();
    let asked = &service.asked()[0];

    assert_eq!(asked.method, "POST");
    assert_eq!(
        asked.path,
        "/v1/harbour/send?plain=yes&link=magnet%3A%3Fxt%3D1%26dn%3Da%20%22b%22"
    );
    assert_eq!(
        asked.header("authorization"),
        Some(format!("Bearer {KEY}").as_str())
    );
    assert_eq!(asked.header("user-agent"), Some("vde-test/1"));
    assert_eq!(
        asked.text(),
        "magnet=magnet%3A%3Fxt%3D1%26dn%3Da%20%22b%22&odd%20name=1"
    );
    assert_eq!(found.written("id").as_deref(), Some("7"));
    assert_eq!(found.written("number").as_deref(), Some("7"));
    assert!(found.written("whole").unwrap().contains("success"));
}

#[test]
fn a_number_that_was_found_stays_a_number_in_json() {
    let service = Service::answering(fine);
    let scope = Scope::of(&["id", "link"], &[]);
    let text = format!(
        "[request]\nurl = \"http://{}/x\"\njson = {{ id = \"{{id}}\", links = [\"{{link}}\"], said = \"no {{id}}\", on = true }}",
        service.address
    );
    let one: One = read(&text).unwrap();

    let request = Request::read(&one.request, &scope, None).unwrap();

    asker()
        .asks(
            &request,
            &values().with("id", Value::Exact(json!(7))),
            &Stop::new(),
        )
        .unwrap();

    let asked = &service.asked()[0];

    assert_eq!(asked.header("content-type"), Some("application/json"));
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&asked.body).unwrap(),
        json!({"id": 7, "links": ["magnet:?xt=1&dn=a \"b\""], "said": "no 7", "on": true})
    );
}

#[test]
fn a_file_is_sent_among_fields_or_alone() {
    let service = Service::answering(fine);

    asks(&request(
        &service,
        r#"
        url = "HERE/parts"
        multipart = { seed = "{name}" }
        file = { field = "file", content = "{file}" }
        "#,
    ))
    .unwrap();
    asks(&request(
        &service,
        "url = \"HERE/raw\"\nmethod = \"PUT\"\nraw = \"{file}\"",
    ))
    .unwrap();

    let asked = service.asked();
    let kind = asked[0].header("content-type").unwrap();
    let boundary = kind.strip_prefix("multipart/form-data; boundary=").unwrap();
    let text = asked[0].text();

    assert_eq!(text.matches(boundary).count(), 3);
    assert!(text.contains("name=\"seed\"\r\n\r\nharbour\r\n"));
    assert!(text.contains(
        "name=\"file\"; filename=\"a%22%0D%0Ab.torrent\"\r\nContent-Type: application/x-bittorrent\r\n\r\nd4:infoe"
    ));
    assert!(text.ends_with(&format!("--{boundary}--\r\n")));
    assert_eq!(asked[1].method, "PUT");
    assert_eq!(asked[1].body, b"d4:infoe\0\xff");
    assert_eq!(
        asked[1].header("content-type"),
        Some("application/x-bittorrent")
    );
}

#[test]
fn what_is_sent_is_counted_while_it_goes() {
    let service = Service::answering(fine);
    let request = request(&service, "url = \"HERE/raw\"\nraw = \"{file}\"");
    let sent = Arc::default();
    let bytes: Arc<[u8]> = vec![7; 3_000_000].into();
    let values = values().with(
        "file",
        Value::File(Attached {
            name: "a.png".to_owned(),
            kind: "image/png".to_owned(),
            bytes: Arc::clone(&bytes),
        }),
    );

    asker()
        .asks_and_counts(&request, &values, &Stop::new(), &sent)
        .unwrap();

    assert_eq!(sent.load(Ordering::Relaxed), 3_000_000);
    assert_eq!(service.asked()[0].body, &*bytes);
}

#[test]
fn what_the_service_says_is_told_without_the_key() {
    let answers = |status: u16, body: &'static str| {
        let service = Service::answering(move |_| Answer::text(status, body));

        asks(&request(
            &service,
            r#"
            url = "HERE/x"
            headers = { Authorization = "{key}" }
            error = ["detail", "error.text"]
            ok = "success"
            "#,
        ))
        .unwrap_err()
    };
    let said = |trouble: &Trouble| trouble.said().map(|said| said.words().to_owned());

    let wrong = answers(401, r#"{"detail": "no key tern 47/11 or tern%2047%2F11"}"#);

    assert!(matches!(wrong, Trouble::KeyRefused { .. }));
    assert_eq!(said(&wrong).as_deref(), Some("no key … or …"));
    assert!(!format!("{wrong:?} {wrong}").contains("47"));

    let full = answers(200, r#"{"success": false, "error": {"text": "Too many"}}"#);

    assert!(matches!(full, Trouble::Refused { status: 200, .. }));
    assert_eq!(said(&full).as_deref(), Some("Too many"));
    assert!(matches!(
        answers(403, "{}"),
        Trouble::KeyRefused { said: None }
    ));
    assert!(matches!(
        answers(500, "<html>"),
        Trouble::RefusedWithoutWords { status: 500 }
    ));
    assert_eq!(answers(200, "<html>"), Trouble::NotReadable);
}

#[test]
fn a_key_never_goes_along_to_another_server() {
    let other = Service::answering(fine);
    let place = format!("http://{}/there", other.address);

    for (status, place) in [(302, place.clone()), (307, place.clone())] {
        let service = Service::answering(move |_| Answer::leads_to(status, &place));

        asks(&request(
            &service,
            "url = \"HERE/x\"\nheaders = { Authorization = \"{key}\", X-Key = \"{key}\" }",
        ))
        .unwrap();
    }

    for asked in other.asked() {
        assert!(!format!("{asked:?}").contains("tern"), "{asked:?}");
    }

    let told = format!("{place}?key=tern%2047%2F11");

    for (status, place) in [(302, told), (307, place)] {
        let service = Service::answering(move |_| Answer::leads_to(status, &place));
        let refused = asks(&request(
            &service,
            "url = \"HERE/x\"\nform = { key = \"{key}\" }",
        ));

        assert!(matches!(refused, Err(Trouble::LeadsElsewhere { .. })));
    }

    assert_eq!(other.asked().len(), 2);
}

#[test]
fn a_redirect_on_the_same_server_is_followed_and_an_endless_one_is_not() {
    let service = Service::answering(|asked| match asked.path.as_str() {
        "/x" => Answer::leads_to(308, "/y"),
        "/y" => fine(asked),
        _ => Answer::leads_to(302, "/round"),
    });

    asks(&request(
        &service,
        "url = \"HERE/x\"\nheaders = { X-Key = \"{key}\" }\ntext = \"{link}\"",
    ))
    .unwrap();

    let second = &service.asked()[1];

    assert_eq!(
        (second.method.as_str(), second.path.as_str()),
        ("POST", "/y")
    );
    assert_eq!(second.header("x-key"), Some(KEY));
    assert_eq!(second.text(), "magnet:?xt=1&dn=a \"b\"");
    assert!(matches!(
        asks(&request(&service, "url = \"HERE/round\"")),
        Err(Trouble::TooManyRedirects { .. })
    ));
}

#[test]
fn answers_that_are_huge_broken_or_never_come_end_in_an_error() {
    let huge = Service::answering(|_| Answer::text(200, &"x".repeat(5_000_000)));

    assert!(matches!(
        asks(&request(&huge, "url = \"HERE/x\"")),
        Err(Trouble::TooLarge { .. })
    ));

    let deep = Service::answering(|_| Answer::text(200, &"[".repeat(100_000)));

    assert_eq!(
        asks(&request(&deep, "url = \"HERE/x\"\nok = \"a\"")).unwrap_err(),
        Trouble::NotReadable
    );
    assert!(matches!(
        asks(&request(&deep, "url = \"HERE/x\"\nfinds = { id = \"data.id\" }")),
        Err(Trouble::NotFound { name }) if name == "id"
    ));

    let silent = Service::answering(|asked| {
        thread::sleep(Duration::from_secs(3));
        fine(asked)
    });
    let request = request(&silent, "url = \"HERE/x\"");
    let patient = asker().with_patience(Duration::from_millis(150));

    assert!(matches!(
        patient.asks(&request, &values(), &Stop::new()),
        Err(Trouble::TooSlow { .. })
    ));

    let (stop, began) = (Stop::new(), Instant::now());
    let stops = stop.clone();

    thread::spawn(move || {
        thread::sleep(Duration::from_millis(100));
        stops.stop();
    });

    assert!(matches!(
        asker().asks(&request, &values(), &stop),
        Err(Trouble::Stopped)
    ));
    assert!(began.elapsed() < Duration::from_secs(2));
}

#[test]
fn what_is_wrong_in_a_request_is_told_before_it_runs() {
    let flaw = |text: &str| flawed(&format!("[request]\n{text}")).kind;

    for host in [
        "https://{name}/x",
        "https://one.{name}.example/x",
        "https://one.example{name}",
    ] {
        assert_eq!(flaw(&format!("url = \"{host}\"")), FlawKind::HostIsFilled);
    }

    assert!(matches!(
        flaw("url = \"http://one.example/x\""),
        FlawKind::NotEncrypted { .. }
    ));
    assert!(matches!(
        flaw("url = \"https://me@one.example/x\""),
        FlawKind::Address { .. }
    ));
    assert!(matches!(
        flaw("url = \"ftp://one.example/x\""),
        FlawKind::Address { .. }
    ));
    assert!(matches!(
        flaw("url = \"https://one.example/{nobody}\""),
        FlawKind::UnknownName { name } if name == "nobody"
    ));

    for (more, wanted) in [
        ("method = \"BREW\"", "Method"),
        ("method = \"GET\"\nform = {}", "BodyWithGet"),
        ("form = {}\njson = {}", "SeveralBodies"),
        ("headers = { Host = \"x\" }", "Header"),
        ("headers = { \"a b\" = \"x\" }", "Header"),
        ("raw = \"{name}\"", "File"),
        ("finds = { id = \"a..b\" }", "Path"),
        ("finds = { id = 7 }", "Finder"),
        ("finds = { id = { pattern = \"(\" } }", "Pattern"),
        ("finds = { id = { pattern = \"a\", group = 1 } }", "Pattern"),
        ("ok = \"a = 1\"", "Condition"),
        ("json = { at = 2027-01-02 }", "BodyValue"),
        ("nonsense = 1", "NotToml"),
    ] {
        let found = flaw(&format!("url = \"https://one.example/\"\n{more}"));

        assert!(format!("{found:?}").starts_with(wanted), "{found:?}");
    }

    let text =
        "[request]\nurl = \"https://one.example/\"\n\n[request.query]\na = \"1\"\nb = \"{who}\"\n";

    assert_eq!(flawed(text).line_in(text), Some(5));
}

#[test]
fn only_this_computer_and_the_network_around_it_may_be_asked_without_encryption() {
    for near in [
        "http://localhost:8000/x",
        "http://127.0.0.1/x",
        "http://[::1]:90/x",
        "http://192.168.1.7/x",
        "http://nas/x",
        "http://nas.local/x",
    ] {
        assert!(
            described(&format!("[request]\nurl = \"{near}\"")).is_ok(),
            "{near}"
        );
    }

    for far in [
        "http://8.8.8.8/x",
        "http://one.example/x",
        "http://[2001:db8::1]/x",
    ] {
        assert!(
            described(&format!("[request]\nurl = \"{far}\"")).is_err(),
            "{far}"
        );
    }
}
