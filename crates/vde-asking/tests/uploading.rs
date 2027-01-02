use std::{
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

use serde_json::{Value as Json, json};
use vde_asking::{
    Asker, Attached, Proxies, Stop, Trouble, Trust, Uploaded, Uploader, Value, Values,
    sharex::{Brought, NotBrought, brought},
};
use vde_core::Secret;

use crate::service::{Answer, Asked, Service};

const KEY: &str = "tern-4711-gull";
const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\n\0\xffpicture";

fn picture() -> Attached {
    Attached {
        name: "Screen 2026-12-30.png".to_owned(),
        kind: "image/png".to_owned(),
        bytes: PICTURE.into(),
    }
}

fn asker() -> Asker {
    Asker::new("vde-test/1", Proxies::None, Trust::System).with_patience(Duration::from_secs(5))
}

fn uploads(text: &str, secrets: &Values) -> Result<Uploaded, Trouble> {
    let uploader = Uploader::read(text).unwrap_or_else(|flaw| panic!("{flaw}\n{text}"));

    uploader.uploads(
        &asker(),
        picture(),
        secrets,
        (&Stop::new(), &Arc::default()),
    )
}

fn uploader(service: &Service, rest: &str) -> String {
    format!(
        "name = \"Beach\"\nerror = \"error\"\n[secrets]\nkey = \"API key\"\n[upload]\nurl = \"http://{}/new\"\nheaders.Authorization = \"Bearer {{key}}\"\n{rest}",
        service.address
    )
}

fn secrets() -> Values {
    Values::default().with("key", Value::Secret(Secret::of(KEY)))
}

fn import(file: &Json) -> Result<Brought, NotBrought> {
    brought("beach.sxcu", file.to_string().as_bytes())
}

fn imported_and_sent(file: &Json) -> Result<Uploaded, Trouble> {
    let brought = import(file).unwrap();

    for (_, secret) in &brought.secrets {
        assert!(!brought.text.contains(secret.reveal()), "{}", brought.text);
    }

    let secrets = brought
        .secrets
        .into_iter()
        .map(|(name, secret)| (name, Value::Secret(secret)))
        .collect();

    uploads(&brought.text, &secrets)
}

fn holds(asked: &Asked, wanted: &[u8]) -> bool {
    asked
        .body
        .windows(wanted.len())
        .any(|window| window == wanted)
}

fn fine(_: &Asked) -> Answer {
    Answer::json(&json!({
        "data": {"id": "a7", "link": "https://beach.example/a7.png", "gone": "https://beach.example/gone/a7"},
        "files": [{"url": "https://beach.example/first"}],
    }))
    .with("X-Place", "https://beach.example/header")
}

#[test]
fn a_picture_is_sent_as_part_of_a_form_and_its_links_are_found() {
    let service = Service::answering(fine);
    let text = uploader(
        &service,
        r#"multipart = { title = "{filename}" }
file = { field = "image", content = "{picture}" }
finds = { link = "data.link", deletion = "data.gone", thumbnail = "data.small" }
"#,
    );
    let uploaded = uploads(&text, &secrets()).unwrap();

    assert_eq!(uploaded.link, "https://beach.example/a7.png");
    assert_eq!(
        uploaded.deletion.as_deref(),
        Some("https://beach.example/gone/a7")
    );
    assert_eq!(uploaded.thumbnail, None);

    let asked = &service.asked()[0];

    assert_eq!(asked.method, "POST");
    assert_eq!(asked.header("authorization"), Some("Bearer tern-4711-gull"));
    assert!(holds(asked, PICTURE));
    assert!(holds(asked, b"filename=\"Screen 2026-12-30.png\""));
    assert!(holds(asked, b"name=\"title\""));
}

#[test]
fn a_picture_is_sent_alone_and_its_link_is_built() {
    let service = Service::answering(fine);
    let text = uploader(
        &service,
        r#"method = "PUT"
raw = "{picture}"
finds.link = { build = "https://beach.example/{id}/{filename}", from = { id = "data.id" } }
"#,
    );

    assert_eq!(
        uploads(&text, &secrets()).unwrap().link,
        "https://beach.example/a7/Screen%202026-12-30.png"
    );

    let asked = &service.asked()[0];

    assert_eq!(asked.method, "PUT");
    assert_eq!(asked.body, PICTURE);
    assert_eq!(asked.header("content-type"), Some("image/png"));
}

#[test]
fn what_goes_wrong_is_told_without_the_key_and_no_strange_link_is_taken() {
    let raw = "raw = \"{picture}\"\nfinds.link = \"link\"\n";
    let told = |answer: fn(&Asked) -> Answer| {
        let service = Service::answering(answer);
        let trouble = uploads(&uploader(&service, raw), &secrets()).unwrap_err();

        assert!(!format!("{trouble:?} {trouble}").contains(KEY));
        trouble
    };

    assert!(matches!(
        told(|_| Answer::text(401, &json!({"error": format!("no {KEY}")}).to_string())),
        Trouble::KeyRefused { .. }
    ));
    assert!(matches!(
        told(|_| Answer::text(500, "")),
        Trouble::RefusedWithoutWords { .. }
    ));
    assert!(matches!(
        told(|_| Answer::json(&json!({}))),
        Trouble::NotFound { .. }
    ));

    for link in [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "https://a.example/\nb",
        "https://a.example/?k=tern-4711-gull",
    ] {
        let service = Service::answering(move |_| Answer::json(&json!({"link": link})));

        assert_eq!(
            uploads(&uploader(&service, raw), &secrets()),
            Err(Trouble::NotAnAddress),
            "{link}"
        );
    }
}

#[test]
fn a_picture_is_not_sent_on_to_another_server() {
    let other = Service::answering(fine);
    let place = format!("http://{}/new", other.address);
    let service = Service::answering(move |_| Answer::leads_to(307, &place));
    let text = uploader(
        &service,
        "raw = \"{picture}\"\nfinds.link = \"data.link\"\n",
    );
    let _ = uploads(&text, &secrets());

    for asked in other.asked() {
        assert!(asked.header("authorization").is_none());
        assert!(!holds(&asked, PICTURE));
    }
}

#[test]
fn what_is_sent_of_a_picture_is_counted() {
    let service = Service::answering(fine);
    let text = uploader(
        &service,
        "raw = \"{picture}\"\nfinds.link = \"data.link\"\n",
    );
    let sent = Arc::default();

    Uploader::read(&text)
        .unwrap()
        .uploads(&asker(), picture(), &secrets(), (&Stop::new(), &sent))
        .unwrap();

    assert_eq!(sent.load(Ordering::Relaxed), PICTURE.len() as u64);
}

#[test]
fn a_sharex_file_of_today_is_imported_and_works() {
    let service = Service::answering(fine);
    let uploaded = imported_and_sent(&json!({
        "Version": "17.0.0",
        "Name": "Beach",
        "DestinationType": "ImageUploader, FileUploader",
        "RequestMethod": "POST",
        "RequestURL": format!("http://{}/new?token={KEY}&kind=shot", service.address),
        "Parameters": {"as": "{filename}"},
        "Headers": {"Authorization": format!("Bearer {KEY}"), "X-Plain": "a\\{b\\}"},
        "Body": "MultipartFormData",
        "Arguments": {"title": "{filename}", "api_key": "sand-and-sea"},
        "FileFormName": "file",
        "URL": "https://beach.example/{json:data.id}.png",
        "ThumbnailURL": "{json:{response}|files[0].url}",
        "DeletionURL": "{header:X-Place}",
        "ErrorMessage": "{json:error}",
    }))
    .unwrap();

    assert_eq!(uploaded.link, "https://beach.example/a7.png");
    assert_eq!(
        uploaded.thumbnail.as_deref(),
        Some("https://beach.example/first")
    );
    assert_eq!(
        uploaded.deletion.as_deref(),
        Some("https://beach.example/header")
    );

    let asked = &service.asked()[0];

    assert_eq!(asked.header("authorization"), Some("Bearer tern-4711-gull"));
    assert_eq!(asked.header("x-plain"), Some("a{b}"));
    assert!(asked.path.contains("token=tern-4711-gull"));
    assert!(asked.path.contains("kind=shot"));
    assert!(asked.path.contains("as=Screen%202026-12-30.png"));
    assert!(holds(asked, b"sand-and-sea"));
    assert!(holds(asked, PICTURE));
}

#[test]
fn a_sharex_file_with_dollars_is_imported_and_works() {
    let service = Service::answering(fine);
    let uploaded = imported_and_sent(&json!({
        "Version": "13.1.0",
        "DestinationType": "ImageUploader",
        "RequestMethod": "POST",
        "RequestURL": format!("http://{}/new", service.address),
        "Headers": {"authorization": KEY},
        "Body": "MultipartFormData",
        "FileFormName": "file",
        "Arguments": {"name": "$filename$"},
        "URL": "$json:files[0].url$?{x}",
        "DeletionURL": "$regex:\"gone\":\"([^\"]+)\"|1$",
    }))
    .unwrap();

    assert_eq!(uploaded.link, "https://beach.example/first?{x}");
    assert_eq!(
        uploaded.deletion.as_deref(),
        Some("https://beach.example/gone/a7")
    );
    assert_eq!(
        service.asked()[0].header("authorization"),
        Some("tern-4711-gull")
    );
}

#[test]
fn a_sharex_file_that_sends_the_picture_alone_takes_the_answer_as_link() {
    let service = Service::answering(|_| Answer::text(200, "https://beach.example/b\n"));
    let uploaded = imported_and_sent(&json!({
        "Version": "15.0.0",
        "RequestMethod": "PUT",
        "RequestURL": format!("http://{}/{{filename}}", service.address),
        "Body": "Binary",
    }))
    .unwrap();

    assert_eq!(uploaded.link, "https://beach.example/b");
    assert_eq!(service.asked()[0].path, "/Screen%202026-12-30.png");
    assert_eq!(service.asked()[0].body, PICTURE);
}

#[test]
fn a_sharex_file_with_json_or_a_form_sends_the_picture_in_letters() {
    for (body, data) in [
        (
            "JSON",
            json!({"Data": "{\"image\": \"{input}\", \"name\": \"{filename}\", \"secret\": \"sand-and-sea\", \"n\": [1, true]}"}),
        ),
        (
            "FormURLEncoded",
            json!({"Arguments": {"image": "{base64:{input}}", "secret": "sand-and-sea"}}),
        ),
    ] {
        let service = Service::answering(fine);
        let mut file = json!({
            "Version": "16.0.0",
            "RequestURL": format!("http://{}/new", service.address),
            "Body": body,
            "URL": "{json:$.data['link']}",
        });

        file.as_object_mut()
            .unwrap()
            .extend(data.as_object().unwrap().clone());

        let uploaded = imported_and_sent(&file).unwrap();
        let sent = service.asked()[0].text();

        assert_eq!(uploaded.link, "https://beach.example/a7.png");
        assert!(
            sent.contains("iVBORw0KGgoA") && sent.contains("sand-and-sea"),
            "{sent}"
        );
    }
}

#[test]
fn what_cannot_be_imported_is_named_and_nothing_is_half_done() {
    let plain = || {
        json!({
            "Version": "17.0.0",
            "RequestURL": "https://up.beach.example/new",
            "Body": "MultipartFormData",
            "FileFormName": "file",
            "URL": "{json:link}",
        })
    };
    let refused = |name: &str, value: Json| {
        let mut file = plain();

        file[name] = value;
        import(&file).unwrap_err()
    };
    let function = |refused: NotBrought| match refused {
        NotBrought::Function { said, field } => format!("{field} {said}"),
        other => panic!("{other:?}"),
    };

    assert!(import(&plain()).is_ok());

    for (name, value, told) in [
        ("URL", json!("{xml:/a/b}"), "URL xml"),
        ("URL", json!("{responseurl}"), "URL responseurl"),
        ("URL", json!("{json:a[?(@.b)]}"), "URL json:a[?(@.b)]"),
        ("URL", json!("{regex:(a}"), "URL regex:(a"),
        ("URL", json!("{json:a"), "URL json"),
        ("DeletionURL", json!("{output:hello}"), "DeletionURL output"),
        (
            "RequestURL",
            json!("https://a.example/{select:a|b}"),
            "RequestURL select",
        ),
        ("Headers", json!({"X": "{random:a|b}"}), "Headers random"),
        (
            "Headers",
            json!({"Authorization": "{prompt}"}),
            "Headers prompt",
        ),
        ("Arguments", json!({"at": "%y-%mo"}), "Arguments %mo"),
        ("Parameters", json!({"a": "{json:b}"}), "Parameters json"),
    ] {
        assert_eq!(function(refused(name, value)), told);
    }

    assert_eq!(
        refused("DestinationType", json!("URLShortener, TextUploader")),
        NotBrought::NotForPictures
    );
    assert_eq!(
        refused("Body", json!("XML")),
        NotBrought::Body {
            said: "XML".to_owned()
        }
    );
    assert_eq!(refused("Body", json!("None")), NotBrought::SendsNoPicture);
    assert_eq!(
        refused("FileFormName", json!("")),
        NotBrought::SendsNoPicture
    );
    assert_eq!(refused("RequestURL", json!("")), NotBrought::NoAddress);
    assert_eq!(brought("a", b"nonsense").unwrap_err(), NotBrought::NotRead);
    assert_eq!(brought("a", b"[1]").unwrap_err(), NotBrought::NotRead);
}

#[test]
fn keys_in_a_sharex_file_are_taken_out_wherever_they_stand() {
    let brought = import(&json!({
        "Version": "17.0.0",
        "RequestURL": "https://up.beach.example/hooks/8fK2mQ9xLr41ZtVbN6cW0dEa/new",
        "Headers": {
            "Authorization": "{base64:tern:sea-4711}",
            "X-Api-Key": "gull-1",
            "Content-Type": "text/plain",
            "Accept": "application/json",
        },
        "Body": "MultipartFormData",
        "FileFormName": "file",
        "Arguments": {"password": "gull-2", "album": "north"},
    }))
    .unwrap();

    let names: Vec<&str> = brought
        .secrets
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();

    assert_eq!(names, ["key", "key-2", "x-api-key", "password"]);

    for secret in ["8fK2mQ9x", "dGVybjpzZWEtNDcxMQ", "gull-1", "gull-2"] {
        assert!(!brought.text.contains(secret), "{}", brought.text);
        assert!(!format!("{brought:?}").contains(secret));
    }

    assert!(brought.text.contains("north") && !brought.text.contains("text/plain"));

    let uploader = Uploader::read(&brought.text).unwrap();

    assert_eq!(uploader.name, "up.beach.example");
    assert_eq!(uploader.secrets.len(), 4);
}

#[test]
fn a_pattern_that_looks_around_is_written_anew() {
    let service =
        Service::answering(|_| Answer::text(200, "<a href=\"https://beach.example/c\">there</a>"));

    for url in [
        "{regex:(?<=href=\").+(?=\">)}",
        "{regex:href=\"(.+)\">|1}",
        "{regex:href=\"(?<url>.+)\">|url}",
    ] {
        let uploaded = imported_and_sent(&json!({
            "Version": "17.0.0",
            "RequestURL": format!("http://{}/new", service.address),
            "Body": "MultipartFormData",
            "FileFormName": "file",
            "URL": url,
        }));

        assert_eq!(uploaded.unwrap().link, "https://beach.example/c", "{url}");
    }
}
