use std::{
    fs,
    path::Path,
    sync::{Arc, LazyLock},
};

use vde_core::Secret;
use vde_services::Asked;
use vde_toolkit::{Offscreen, OwnAsked, Pick, render::Renderer, theme::Appearance};
use vde_words::Language;

use super::{NARROW, Stage, USUAL, few, links, no_files};
use crate::{
    app::{FetchApp, Message, With},
    fetches::{Checksum, Details, Download, Event, Stand, Told},
    made_up::{Shelved, atlas, details as details_of, download, failed, found, says, told},
};

const TALL: (u32, u32) = (1000, 1100);

fn with_rows() -> Told {
    let mut all: Vec<Download> = few()
        .downloads
        .iter()
        .map(|row| Download::clone(row))
        .collect();
    let with = |number: u64, name: &str, size, stand| Download {
        number: Download::FIRST_WITH_A_PROVIDER + number,
        ..download(number, name, size, stand)
    };
    let waits = |word: &str, percent| Stand::WithProvider {
        name: "Atoll".to_owned(),
        word: word.to_owned(),
        percent,
    };

    all.push(with(1, "Coral field guide", 0, waits("waiting", None)));
    all.push(with(
        2,
        "Open Harbour Atlas 2027",
        38_000_000_000,
        waits("downloading", Some(43)),
    ));
    all.push(with(
        3,
        "Ferry timetables.zip",
        12_000_000,
        failed("API key refused", "The API key was refused: Who are you?"),
    ));

    let at = all.len() - 3;

    all[at].size = None;
    told(all)
}

fn draws(stage: &Stage<'_>) {
    let empty = Shelved::empty("empty");
    let three = Shelved::with_three("three");
    let links = links();
    let magnet = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567".to_owned();
    let own = |asked| Message::Providers(asked);

    let window = |shelved: &Shelved, told, size| {
        let mut window: Offscreen<FetchApp> = stage.window(told, size);

        shelved.stands_in(window.app_mut());
        window.says(shelved.told());
        window
    };
    let settings = |name, shelved: &Shelved, size, all: Vec<Message>| {
        let mut window = window(shelved, few(), size);

        window.says(Message::Own(OwnAsked::Open));

        for message in all {
            window.says(message);
        }

        stage.takes(name, &mut window);
    };

    settings("40-providers-none", &empty, TALL, Vec::new());
    settings("41-providers", &three, TALL, Vec::new());
    settings("42-providers-narrow", &three, NARROW, Vec::new());
    settings(
        "43-provider",
        &three,
        TALL,
        vec![own(Asked::Open("atoll".to_owned()))],
    );
    settings(
        "44-provider-usual-size",
        &three,
        USUAL,
        vec![own(Asked::Open("atoll".to_owned()))],
    );
    settings(
        "45-provider-narrow",
        &three,
        NARROW,
        vec![
            own(Asked::Open("reef".to_owned())),
            own(Asked::TypeKey("key".to_owned(), Secret::of("gull"))),
            own(Asked::ShowKey("key".to_owned())),
        ],
    );
    settings(
        "46-provider-error",
        &three,
        TALL,
        vec![own(Asked::Open("old".to_owned()))],
    );
    settings("47-provider-added", &three, TALL, vec![own(Asked::Add)]);

    let adds = |name, size, all: Vec<Message>| {
        let mut window = window(&three, few(), size);

        for message in all {
            window.says(message);
        }

        stage.takes(name, &mut window);
    };
    let torrent = || {
        vec![
            Message::Brings(vec![magnet.clone()]),
            says(&magnet, found("Open Harbour Atlas 2027", 38_000, atlas())),
        ]
    };
    let chosen = || Message::DownloadsWith(With::Provider("atoll".to_owned()));

    adds("50-add-direct", USUAL, torrent());
    adds("51-add-with", USUAL, [torrent(), vec![chosen()]].concat());
    adds(
        "52-add-with-narrow",
        NARROW,
        [torrent(), vec![chosen()]].concat(),
    );
    adds(
        "53-add-without-a-provider-for-it",
        USUAL,
        vec![
            Message::Brings(links[..1].to_vec()),
            says(&links[0], no_files("kestrel-26.12-desktop.iso", 4_700)),
        ],
    );

    for (name, size) in [("54-rows", USUAL), ("55-rows-narrow", NARROW)] {
        stage.takes(name, &mut window(&three, with_rows(), size));
    }

    let mut details = window(&three, with_rows(), USUAL);

    details.says(Message::SearchTyped("atlas".to_owned()));
    details.says(Message::Picked(Pick::Only(3)));
    details.says(Message::TellsDetails);

    let Event::Details(told) = details_of(2, false) else {
        unreachable!();
    };

    details.says(Message::Heard(Event::Details(Details {
        number: Download::FIRST_WITH_A_PROVIDER + 2,
        host: "Atoll".to_owned(),
        servers: Arc::from([]),
        filling: Arc::from([]),
        there: Arc::from([]),
        checksum: Checksum::NotGiven,
        ..told
    })));
    stage.takes("56-details", &mut details);
}

#[test]
#[ignore = "needs a GPU"]
fn every_state_with_a_provider_is_drawn_to_look_at() {
    let renderer = Renderer::open_to_draw().unwrap();

    fs::create_dir_all(Path::new(super::INTO)).unwrap();
    vde_words::settle(Some(Language::English));

    for (name, appearance, text) in [
        ("dark", Appearance::Dark, 1.0),
        ("light", Appearance::Light, 1.0),
        ("large", Appearance::Dark, 1.5),
    ] {
        draws(&Stage {
            renderer: &renderer,
            name,
            appearance,
            text,
        });
    }
}

#[test]
fn providers_pass_the_window_check() {
    let three = Shelved::with_three("checked");
    let (mut app, _) = crate::made_up::app_with(with_rows());

    LazyLock::force(&app.kinds);
    three.stands_in(&mut app);

    let mut window = Offscreen::of(
        app,
        &vde_toolkit::config::Settings::default(),
        vde_toolkit::widgets::Measure::like(1.0, 8.0, 17.0),
    );

    window.is_sized(1000, 1100);
    window.says(three.told());
    window.check().assert_clean();
    window.says(Message::Own(OwnAsked::Open));
    window.check().assert_clean();

    for id in ["atoll", "old"] {
        window.says(Message::Providers(Asked::Open(id.to_owned())));
        window.check().assert_clean();
        window.says(Message::Providers(Asked::Back));
    }
}
