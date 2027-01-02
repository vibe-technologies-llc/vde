use std::path::Path;

use vde_asking::FlawKind;

use super::{Errand, Provider, Stage, Taken};

const EXAMPLE: &str = include_str!("example.toml");

pub fn errand(name: &str, folder: &Path) -> Errand {
    Errand {
        id: 1,
        link: "magnet:?xt=urn:btih:00".to_owned(),
        provider: "atoll".to_owned(),
        provider_name: "Atoll".to_owned(),
        way: "torrent".to_owned(),
        name: name.to_owned(),
        folder: folder.to_owned(),
        begins_paused: false,
        unwanted: Vec::new(),
        stage: Stage::Waits,
        found: std::collections::BTreeMap::new(),
        is_chosen: false,
        began: 0,
        looks: 0,
        troubles: 0,
        size: None,
        percent: None,
        word: String::new(),
        files: Vec::new(),
        are_several: false,
        is_paused: false,
        trouble: None,
    }
}

#[test]
fn the_example_one_begins_with_can_be_read_and_takes_what_it_says() {
    let provider = Provider::read(EXAMPLE).unwrap();
    let way = |link: &str| {
        provider
            .way_for(Taken::of(link)?)
            .map(|way| way.name.clone())
    };

    assert_eq!(provider.hosts(), ["api.example.com"]);
    assert_eq!(
        way("magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567").as_deref(),
        Some("torrent")
    );
    assert_eq!(way("/home/ines/a.torrent").as_deref(), Some("torrent"));
    assert_eq!(way("https://files.example.com/a").as_deref(), Some("web"));
    assert_eq!(
        way("https://eu.files.example.com:8443/a").as_deref(),
        Some("web")
    );
    assert_eq!(way("https://notfiles.example.com/a"), None);
    assert_eq!(way("ftp://files.example.com/a"), None);
}

#[test]
fn what_is_missing_in_a_provider_is_told_with_its_line() {
    let without = |part: &str, with: &str| {
        assert!(EXAMPLE.contains(part), "{part}");

        let text = EXAMPLE.replace(part, with);
        let flaw = Provider::read(&text).unwrap_err();

        (flaw.kind.clone(), flaw.line_in(&text))
    };

    assert!(matches!(
        without("{id}/files", "{ident}/files"),
        (FlawKind::UnknownName { name }, Some(_)) if name == "ident"
    ));
    assert!(matches!(
        without("finds.link = \"data.url\"", ""),
        (FlawKind::Missing { name }, Some(_)) if name == "link.finds.link"
    ));
    assert!(matches!(
        without("ready = 'data.status == \"ready\"'\n", ""),
        (FlawKind::Missing { name }, Some(_)) if name == "state.ready"
    ));
    assert!(matches!(
        without("every-seconds = 10", "every-seconds = 0"),
        (FlawKind::Value { name }, Some(_)) if name == "every-seconds"
    ));
    assert!(matches!(
        without("takes = [\"links\"]", "takes = [\"everything\"]"),
        (FlawKind::NotToml { .. }, Some(_))
    ));
    assert!(matches!(
        without("Bearer {key}", "Bearer {token}"),
        (FlawKind::UnknownName { .. }, Some(7))
    ));
}

#[test]
#[ignore = "needs the path of a provider file in VDE_PROVIDER"]
fn a_provider_file_from_outside_can_be_read() {
    let path = std::env::var("VDE_PROVIDER").unwrap();
    let text = std::fs::read_to_string(path).unwrap();

    let provider = match Provider::read(&text) {
        Ok(provider) => provider,
        Err(flaw) => panic!(
            "line {:?}: {flaw}",
            flaw.line_in(&text).map(|line| line + 1)
        ),
    };

    assert!(provider.test.is_some());
    assert!(provider.way_for(Taken::Magnet).is_some());
    assert!(provider.way_for(Taken::TorrentFile).is_some());
    assert!(provider.way_for(Taken::Link("files.example")).is_some());

    println!("{} asks {:?}", provider.name, provider.hosts());
}
