use vde_services::Asked;
use vde_toolkit::{App, Desk};

use super::{added, begun};
use crate::{
    app::{FetchApp, Message, With},
    fetches::{Download, Event, NotFound, Stand},
    made_up::{Shelved, atlas, download, found, says, told},
};

const MAGNET: &str = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567";

fn offered(app: &FetchApp) -> Vec<String> {
    app.providers_for(app.adding.as_ref().unwrap())
        .iter()
        .map(|known| known.provider.name.clone())
        .collect()
}

fn chosen(app: &FetchApp) -> Option<String> {
    app.provider_chosen(app.adding.as_ref().unwrap())
        .map(|known| known.id.clone())
}

fn knows(app: &mut FetchApp, shelved: &Shelved, desk: &mut Desk<Message>) {
    shelved.stands_in(app);
    app.update(shelved.told(), desk);
}

#[test]
fn only_providers_that_are_on_and_take_the_link_are_offered() {
    let (mut app, _, mut desk) = begun(told(Vec::new()));
    let shelved = Shelved::with_three("offered");

    app.update(Message::Brings(vec![MAGNET.to_owned()]), &mut desk);

    assert!(offered(&app).is_empty());

    knows(&mut app, &shelved, &mut desk);

    assert_eq!(offered(&app), ["Atoll"]);
    assert_eq!(chosen(&app), None);

    app.adding = None;
    app.update(
        Message::Brings(vec!["https://mirror.kestrel.example/a.iso".to_owned()]),
        &mut desk,
    );

    assert!(offered(&app).is_empty());
}

#[test]
fn the_usual_provider_is_chosen_and_only_this_download_goes_another_way() {
    let (mut app, engine, mut desk) = begun(told(Vec::new()));
    let shelved = Shelved::with_three("usual");

    knows(&mut app, &shelved, &mut desk);
    app.update(Message::UsualProvider(Some("atoll".to_owned())), &mut desk);
    app.update(Message::Brings(vec![MAGNET.to_owned()]), &mut desk);

    assert_eq!(chosen(&app).as_deref(), Some("atoll"));

    app.update(says(MAGNET, found("Atlas", 38_000, atlas())), &mut desk);
    engine.takes();
    app.update(Message::AddsNow, &mut desk);

    let orders = added(&engine);
    let through = orders[0].through.as_ref().unwrap();

    assert_eq!(
        (through.provider.as_str(), through.name.as_str()),
        ("atoll", "Atlas")
    );

    app.update(Message::Brings(vec![MAGNET.to_owned()]), &mut desk);
    app.update(says(MAGNET, found("Atlas", 38_000, atlas())), &mut desk);
    app.update(Message::DownloadsWith(With::Direct), &mut desk);

    assert_eq!(chosen(&app), None);

    engine.takes();
    app.update(Message::AddsNow, &mut desk);

    assert_eq!(added(&engine)[0].through, None);
    assert_eq!(app.prefs.usual_provider.as_deref(), Some("atoll"));
}

#[test]
fn what_cannot_be_looked_up_here_can_still_be_handed_to_a_provider() {
    let (mut app, engine, mut desk) = begun(told(Vec::new()));
    let shelved = Shelved::with_three("closed");
    let link = "https://files.atoll.example/a.zip".to_owned();

    knows(&mut app, &shelved, &mut desk);
    app.update(Message::Brings(vec![link.clone()]), &mut desk);
    app.update(
        Message::Heard(Event::Found(
            link,
            Err(NotFound::NeedsSignIn {
                host: "files.atoll.example".to_owned(),
            }),
        )),
        &mut desk,
    );
    app.update(
        Message::DownloadsWith(With::Provider("atoll".to_owned())),
        &mut desk,
    );
    engine.takes();
    app.update(Message::AddsNow, &mut desk);

    assert_eq!(
        added(&engine)[0].through.as_ref().unwrap().provider,
        "atoll"
    );
}

#[test]
fn a_provider_that_is_turned_off_is_no_longer_offered() {
    let (mut app, _, mut desk) = begun(told(Vec::new()));
    let shelved = Shelved::with_three("turned");

    knows(&mut app, &shelved, &mut desk);
    app.update(Message::UsualProvider(Some("atoll".to_owned())), &mut desk);
    app.update(
        Message::Providers(Asked::Turn("atoll".to_owned(), false)),
        &mut desk,
    );
    app.update(Message::Brings(vec![MAGNET.to_owned()]), &mut desk);

    assert!(offered(&app).is_empty());
    assert_eq!(chosen(&app), None);
}

#[test]
fn a_row_with_a_provider_counts_as_waiting_and_has_no_speed_limit() {
    let row = Download {
        number: Download::FIRST_WITH_A_PROVIDER + 1,
        ..download(
            0,
            "Atlas",
            5,
            Stand::WithProvider {
                name: "Atoll".to_owned(),
                word: "waiting".to_owned(),
                percent: Some(43),
            },
        )
    };
    let (app, ..) = begun(told(vec![row.clone()]));

    assert_eq!((app.counts.waiting, app.counts.failed), (1, 0));
    assert!(!row.can_be_limited() && row.stand.can_be_paused());
}
