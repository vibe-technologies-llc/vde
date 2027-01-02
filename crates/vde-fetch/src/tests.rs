mod providers;

use std::{path::PathBuf, sync::Arc};

use vde_core::Secret;
use vde_document::Action;
use vde_toolkit::{
    App, Desk, Input, Offscreen, Pick, Shuffle, Stroke, Wish as Asked,
    config::{Settings, WeekBegins},
    widgets::{Measure, Rect, Shape},
};

use crate::{
    app::{Column, FetchApp, Group, LookedUp, Message, Part, Place, Row},
    behind::Listening,
    fetches::{Event, Found, Hour, Limits, NotFound, Order, SignIn, Speeds, Stand, Told, Wish},
    kinds::Sort,
    made_up::{MadeUp, app_with, atlas, details, download, found, many, says, told, usual},
    rpc::SecretFile,
};

fn begun(told: Told) -> (FetchApp, Arc<MadeUp>, Desk<Message>) {
    let (mut app, engine) = app_with(told);
    let mut desk = Desk::default();

    app.begin(&mut desk);
    engine.takes();
    (app, engine, desk)
}

fn names(app: &FetchApp) -> Vec<String> {
    app.shown
        .iter()
        .filter_map(|row| row.download())
        .map(|at| app.told.downloads[at].name.clone())
        .collect()
}

fn chooses(app: &mut FetchApp, number: u64, desk: &mut Desk<Message>) {
    let place = app
        .shown
        .iter()
        .position(|row| {
            row.download()
                .is_some_and(|at| app.told.downloads[at].number == number)
        })
        .unwrap();

    app.update(Message::Picked(Pick::Only(place)), desk);
}

fn wishes(engine: &MadeUp) -> Vec<Wish> {
    engine
        .takes()
        .into_iter()
        .filter(|wish| !matches!(wish, Wish::Watch(_) | Wish::ForgetTheLinks))
        .collect()
}

fn added(engine: &MadeUp) -> Vec<Order> {
    match wishes(engine).as_slice() {
        [Wish::Add(orders)] => orders.clone(),
        others => panic!("nothing was added but {others:?} was wished"),
    }
}

#[test]
fn the_sidebar_counts_what_runs_waits_is_finished_and_has_failed() {
    let (mut app, _, mut desk) = begun(told(usual()));
    let counts = &app.counts;

    assert_eq!(
        (
            counts.downloading,
            counts.waiting,
            counts.finished,
            counts.failed
        ),
        (3, 2, 4, 1)
    );
    assert_eq!(
        counts
            .folders
            .iter()
            .map(|saved| saved.name.as_str())
            .collect::<Vec<_>>(),
        ["Downloads", "Disk images", "Videos"]
    );

    app.update(Message::Goes(Place::Of(Group::Waiting)), &mut desk);

    assert_eq!(
        names(&app),
        ["harbour-map-tiles.tar.zst", "Storm over the pier, raw.7z"]
    );

    app.update(Message::Goes(Place::All), &mut desk);
    app.update(Message::SearchTyped("LIGHT".to_owned()), &mut desk);

    assert_eq!(names(&app), ["Lighthouse documentary, uncut.mp4"]);
}

#[test]
fn what_is_selected_stays_selected_while_others_come_and_go() {
    let (mut app, _, mut desk) = begun(told(usual()));

    chooses(&mut app, 4, &mut desk);

    let mut later = usual();

    later.remove(0);
    later.insert(0, download(40, "new.zip", 1, Stand::Waiting));
    later.insert(0, download(41, "newer.zip", 1, Stand::Waiting));
    app.update(Message::Heard(Event::Told(told(later))), &mut desk);

    assert_eq!(app.only_chosen().unwrap().number, 4);

    app.update(Message::Picked(Pick::Letter('s')), &mut desk);

    assert_eq!(app.only_chosen().unwrap().number, 5);
}

#[test]
fn a_dragged_row_moves_at_once_within_its_group_and_the_engine_is_told_when_it_is_let_go() {
    let mut downloads = usual();

    downloads.insert(4, download(40, "second.zip", 1, Stand::Waiting));

    let (mut app, engine, mut desk) = begun(told(downloads.clone()));
    let waiting = |app: &FetchApp| names(app)[3..6].to_vec();

    chooses(&mut app, 5, &mut desk);
    app.update(Message::Carried(5, Shuffle::To(6)), &mut desk);
    app.update(Message::Carried(5, Shuffle::To(0)), &mut desk);

    assert_eq!(waiting(&app)[0], "Storm over the pier, raw.7z");
    assert_eq!(app.only_chosen().unwrap().number, 5);

    app.update(Message::Heard(Event::Told(told(downloads))), &mut desk);

    assert_eq!(waiting(&app)[0], "Storm over the pier, raw.7z");
    assert_eq!(wishes(&engine), []);

    app.update(Message::Carried(5, Shuffle::LetGo), &mut desk);

    assert_eq!(wishes(&engine), [Wish::Move(5, 3)]);
}

#[test]
fn a_group_folds_and_its_downloads_are_still_counted_in_the_totals() {
    let (mut app, _, mut desk) = begun(told(usual()));
    let all = names(&app).len();
    let before = app.totals;

    assert!(matches!(app.shown[0], Row::Heading(Group::Downloading, 3)));

    app.update(Message::Folds(Group::Downloading), &mut desk);

    assert_eq!(names(&app).len(), all - 3);
    assert_eq!(app.totals, before);

    app.update(Message::Picked(Pick::Open(0)), &mut desk);

    assert_eq!(names(&app).len(), all);

    app.update(Message::Goes(Place::Of(Group::Failed)), &mut desk);

    assert!(!app.shown.iter().any(|row| matches!(row, Row::Heading(..))));
}

#[test]
fn selecting_everything_selects_the_downloads_and_not_their_headings() {
    let (mut app, engine, mut desk) = begun(told(usual()));

    app.update(Message::Picked(Pick::All), &mut desk);

    assert_eq!(app.chosen_downloads().len(), 10);

    app.update(Message::Pauses, &mut desk);

    assert_eq!(wishes(&engine), [Wish::Pause(vec![1, 2, 3, 4])]);
}

#[test]
fn what_is_sorted_is_not_dragged_and_keeps_what_is_selected() {
    let (mut app, engine, mut desk) = begun(told(usual()));

    chooses(&mut app, 1, &mut desk);
    app.update(Message::Sorts(Column::Size), &mut desk);

    assert_eq!(names(&app)[0], "Open Harbour Atlas 2027");
    assert_eq!(app.only_chosen().unwrap().number, 1);

    app.update(Message::Moves(-1), &mut desk);

    assert_eq!(wishes(&engine), []);
}

#[test]
fn several_pasted_links_are_looked_up_and_only_the_ticked_ones_are_added() {
    let (mut app, engine, mut desk) = begun(Told::default());
    let (one, two) = ("https://one.example/a.iso", "https://two.example/b.zip");

    app.update(Message::Pastes, &mut desk);

    assert!(desk.take_wishes().contains(&Asked::Paste));

    app.hears(
        Input::Text(&format!("{one}\n{two}")),
        Rect::default(),
        &Measure::like(1.0, 8.0, 17.0),
        &mut desk,
    );

    assert_eq!(
        wishes(&engine),
        [
            Wish::LookInto(one.to_owned(), None),
            Wish::LookInto(two.to_owned(), None)
        ]
    );
    assert!(app.adding.as_ref().unwrap().written.is_some());

    app.update(says(one, found("a.iso", 10, Arc::from([]))), &mut desk);
    app.update(Message::Ticks(1), &mut desk);
    app.update(Message::AddsNow, &mut desk);

    let orders = added(&engine);

    assert_eq!(orders.len(), 1);
    assert_eq!(orders[0].link, one);
    assert_eq!(orders[0].folder, PathBuf::from("/home/ines/Downloads"));
    assert!(app.adding.is_none());
}

#[test]
fn typing_a_second_link_opens_the_box_with_several_lines() {
    let (mut app, engine, mut desk) = begun(Told::default());

    app.update(Message::Adds, &mut desk);
    app.update(
        Message::LinkTyped("https://one.example/a".to_owned()),
        &mut desk,
    );

    assert!(app.adding.as_ref().unwrap().written.is_none());

    app.update(
        Message::LinkTyped("https://one.example/a https://two.example/b".to_owned()),
        &mut desk,
    );
    app.update(
        Message::LinksWritten(Action::Paste("\nhttps://three.example/c".to_owned())),
        &mut desk,
    );

    assert_eq!(app.adding.as_ref().unwrap().looked.len(), 3);
    assert_eq!(wishes(&engine).len(), 3);
}

#[test]
fn files_of_a_torrent_that_are_not_ticked_are_not_wanted() {
    let (mut app, engine, mut desk) = begun(Told::default());
    let magnet = "magnet:?xt=urn:btih:00";

    app.update(Message::Brings(vec![magnet.to_owned()]), &mut desk);
    app.update(
        says(magnet, found("Open Harbour Atlas 2027", 38_000, atlas())),
        &mut desk,
    );

    let adding = app.adding.as_ref().unwrap();
    let maps = adding
        .tree
        .nodes
        .iter()
        .position(|node| node.name == "Maps")
        .unwrap();

    assert!(adding.only_torrent().is_some());

    engine.takes();
    app.update(Message::TicksAFile(maps), &mut desk);
    app.update(Message::AddsNow, &mut desk);

    let orders = added(&engine);

    assert_eq!(
        orders[0].wanted.as_deref(),
        Some(&[false, false, true, false, true][..])
    );
}

#[test]
fn one_tick_and_one_folder_are_for_all_the_links_that_are_picked() {
    let (mut app, engine, mut desk) = begun(Told::default());
    let links: Vec<String> = (0..4)
        .map(|at| format!("https://one.example/{at}.iso"))
        .collect();
    let ticked = |app: &FetchApp| -> Vec<bool> {
        let looked = &app.adding.as_ref().unwrap().looked;

        looked.iter().map(|looked| looked.is_ticked).collect()
    };

    app.update(Message::Brings(links.clone()), &mut desk);

    for link in &links {
        app.update(says(link, found("a.iso", 10, Arc::from([]))), &mut desk);
    }

    app.update(
        Message::PicksToAdd(Pick::Within {
            items: vec![1, 2],
            keeps: false,
        }),
        &mut desk,
    );
    app.update(Message::Ticks(2), &mut desk);

    assert_eq!(ticked(&app), [true, false, false, true]);

    app.update(Message::Ticks(0), &mut desk);

    assert_eq!(ticked(&app), [false, false, false, true]);

    app.update(Message::PicksToAdd(Pick::Letter(' ')), &mut desk);

    assert_eq!(ticked(&app), [false, true, true, true]);
    assert_eq!(
        app.adding.as_ref().unwrap().all_ticked(),
        vde_toolkit::Ticked::Partly
    );

    app.update(Message::TicksAll, &mut desk);

    assert_eq!(ticked(&app), [true; 4]);

    app.update(Message::TicksAll, &mut desk);

    assert_eq!(ticked(&app), [false; 4]);

    app.update(Message::TicksAll, &mut desk);
    app.update(Message::SavesOneTo(1, "/media/films".into()), &mut desk);
    engine.takes();
    app.update(Message::AddsNow, &mut desk);

    let folders: Vec<bool> = added(&engine)
        .iter()
        .map(|order| order.folder == *"/media/films")
        .collect();

    assert_eq!(folders, [false, true, true, false]);
}

#[test]
fn picked_files_of_a_torrent_are_ticked_together_and_stay_picked_while_a_folder_unfolds() {
    let (mut app, _, mut desk) = begun(Told::default());
    let magnet = "magnet:?xt=urn:btih:00";

    app.update(Message::Brings(vec![magnet.to_owned()]), &mut desk);
    app.update(
        says(magnet, found("Open Harbour Atlas 2027", 38_000, atlas())),
        &mut desk,
    );

    let wanted = |app: &FetchApp| {
        let files = &app.adding.as_ref().unwrap().looked[0].files;

        files.iter().filter(|file| file.is_wanted).count()
    };
    let last = app.adding.as_ref().unwrap().tree.shown(&app.unfolded).len() - 1;

    app.update(Message::PicksAFile(Pick::Only(0)), &mut desk);
    app.update(Message::PicksAFile(Pick::Also(last)), &mut desk);
    app.update(Message::PicksAFile(Pick::Open(0)), &mut desk);

    let picked: Vec<usize> = app.picked_files().items().collect();

    assert_eq!(picked[0], 0);
    assert!(picked[1] > last);

    app.update(Message::TicksAll, &mut desk);

    assert_eq!(wanted(&app), atlas().len());

    app.update(Message::TicksAFile(0), &mut desk);

    assert_eq!(wanted(&app), atlas().len() - 3);

    app.update(Message::TicksAll, &mut desk);

    assert_eq!(wanted(&app), atlas().len());

    app.update(Message::TicksAll, &mut desk);

    assert_eq!(wanted(&app), 0);
}

#[test]
fn a_link_that_asks_for_a_sign_in_is_looked_up_again_with_it() {
    let (mut app, engine, mut desk) = begun(Told::default());
    let link = "https://members.example/photos.zip";
    let needs = || {
        Message::Heard(Event::Found(
            link.to_owned(),
            Err(NotFound::NeedsSignIn {
                host: "members.example".to_owned(),
            }),
        ))
    };

    app.update(Message::Brings(vec![link.to_owned()]), &mut desk);
    app.update(needs(), &mut desk);

    assert!(!app.signing.as_ref().unwrap().is_wrong);

    engine.takes();
    app.update(Message::UserTyped("ines".to_owned()), &mut desk);
    app.update(Message::PasswordTyped(Secret::of("boat")), &mut desk);
    app.update(Message::SignsInNow, &mut desk);

    assert_eq!(
        wishes(&engine),
        [Wish::LookInto(
            link.to_owned(),
            Some(SignIn::Password {
                user: "ines".to_owned(),
                password: Secret::of("boat"),
                is_remembered: true,
            })
        )]
    );

    app.update(needs(), &mut desk);

    assert!(app.signing.as_ref().unwrap().is_wrong);

    app.update(Message::PutsAway, &mut desk);

    assert!(app.adding.is_none() && app.signing.is_none());
}

#[test]
fn a_link_that_cannot_be_read_is_never_added() {
    let (mut app, engine, mut desk) = begun(Told::default());
    let link = "https://one.example/gone.zip";

    app.update(Message::Brings(vec![link.to_owned()]), &mut desk);
    engine.takes();

    let why = match crate::made_up::failed("File not found", "") {
        Stand::Failed(why) => why,
        _ => unreachable!(),
    };

    app.update(
        Message::Heard(Event::Found(link.to_owned(), Err(NotFound::Failed(why)))),
        &mut desk,
    );
    app.update(Message::AddsNow, &mut desk);

    assert_eq!(wishes(&engine), []);
    assert!(matches!(
        app.adding.as_ref().unwrap().looked[0].stand,
        LookedUp::Not(_)
    ));
}

#[test]
fn with_nothing_selected_pause_is_for_all_and_with_all_paused_it_resumes() {
    let (mut app, engine, mut desk) = begun(told(usual()));

    app.update(Message::PausesOrGoesOn, &mut desk);

    assert_eq!(wishes(&engine), [Wish::Pause(vec![1, 2, 3, 4])]);

    chooses(&mut app, 5, &mut desk);
    app.update(Message::PausesOrGoesOn, &mut desk);

    assert_eq!(wishes(&engine), [Wish::GoOn(vec![5])]);
}

#[test]
fn what_is_finished_is_removed_at_once_and_what_is_half_done_only_after_a_question() {
    let (mut app, engine, mut desk) = begun(told(usual()));

    chooses(&mut app, 7, &mut desk);
    app.update(Message::Removes, &mut desk);

    assert!(!desk.is_asking());
    assert_eq!(
        wishes(&engine),
        [Wish::Remove {
            numbers: vec![7],
            with_what_is_there: false,
        }]
    );

    chooses(&mut app, 1, &mut desk);
    app.update(Message::Removes, &mut desk);

    assert!(desk.is_asking());
    assert_eq!(wishes(&engine), []);
}

#[test]
fn closing_asks_only_while_something_is_not_finished() {
    let (mut app, _, mut desk) = begun(told(usual()));

    app.asked_to_close(&mut desk);

    assert!(desk.is_asking());

    let (mut app, _, mut desk) = begun(told(vec![download(1, "a", 1, Stand::Paused)]));

    app.asked_to_close(&mut desk);

    assert!(!desk.is_asking());
}

#[test]
fn hours_are_painted_as_the_pointer_goes_and_told_once_it_is_let_go() {
    let (mut app, engine, mut desk) = begun(Told::default());
    let at = |day: f32, hour: f32| ((hour + 0.5) / 24.0, (day + 0.5) / 7.0);
    let (across, down) = at(0.0, 8.0);

    app.update(Message::Paints(Stroke::Begins { across, down }), &mut desk);

    for (day, hour) in [(6.0, 20.0), (4.0, 17.0)] {
        let (across, down) = at(day, hour);

        app.update(Message::Paints(Stroke::Goes { across, down }), &mut desk);
    }

    let week = &app.prefs.limits.week;

    assert_eq!(week.hour(4, 17), Hour::Limited);
    assert_eq!(week.hour(5, 17), Hour::Unlimited);
    assert_eq!(week.hour(0, 18), Hour::Unlimited);
    assert_eq!(wishes(&engine), []);

    app.update(Message::Paints(Stroke::Ends), &mut desk);

    assert!(matches!(wishes(&engine).as_slice(), [Wish::Limit(_)]));
}

#[test]
fn the_schedule_begins_on_the_chosen_day_of_the_week() {
    let (mut app, _, mut desk) = begun(Told::default());
    let mut settings = Settings::default();

    settings.time.week_begins = WeekBegins::Sunday;
    app.settled(&settings, &mut desk);

    assert_eq!(app.day_of_row(0), 6);
    assert_eq!(app.day_of_row(1), 0);
    assert_eq!(app.day_of_row(6), 5);

    let at = |row: f32, hour: f32| ((hour + 0.5) / 24.0, (row + 0.5) / 7.0);
    let (across, down) = at(0.0, 9.0);

    app.update(Message::Paints(Stroke::Begins { across, down }), &mut desk);

    let (across, down) = at(1.0, 10.0);

    app.update(Message::Paints(Stroke::Goes { across, down }), &mut desk);
    app.update(Message::Paints(Stroke::Ends), &mut desk);

    let week = &app.prefs.limits.week;

    assert_eq!(week.hour(6, 9), Hour::Limited);
    assert_eq!(week.hour(0, 10), Hour::Limited);
    assert_eq!(week.hour(1, 9), Hour::Unlimited);
    assert_eq!(week.hour(5, 9), Hour::Unlimited);

    settings.time.week_begins = WeekBegins::Saturday;
    app.settled(&settings, &mut desk);

    assert_eq!(app.day_of_row(0), 5);
    assert_eq!(app.day_of_row(1), 6);
    assert_eq!(app.day_of_row(2), 0);
}

#[test]
fn details_are_only_asked_for_while_their_page_is_open() {
    let (mut app, engine, mut desk) = begun(told(usual()));

    chooses(&mut app, 3, &mut desk);

    assert_eq!(engine.takes(), []);

    app.update(Message::TellsDetails, &mut desk);

    assert_eq!(engine.takes().last(), Some(&Wish::Watch(Some(3))));

    app.update(Message::Heard(details(3, true)), &mut desk);
    app.update(Message::Turns(Part::Files), &mut desk);

    assert_eq!(app.tree.nodes.len(), 7);
    assert_eq!(app.unfolded.len(), 2);

    app.update(Message::StepBack, &mut desk);

    assert_eq!(engine.takes().last(), Some(&Wish::Watch(None)));
    assert!(app.details.is_none());
    assert_eq!(app.only_chosen().unwrap().number, 3);
}

#[test]
fn the_page_of_a_download_acts_on_it_whatever_is_listed_and_closes_once_it_is_removed() {
    let (mut app, engine, mut desk) = begun(told(usual()));

    app.update(Message::Goes(Place::Of(Group::Downloading)), &mut desk);
    chooses(&mut app, 2, &mut desk);
    app.update(Message::TellsDetails, &mut desk);

    let mut later = usual();

    later[1].stand = Stand::Paused;
    app.update(Message::Heard(Event::Told(told(later.clone()))), &mut desk);

    assert_eq!(names(&app).len(), 2);
    assert_eq!(app.only_chosen().unwrap().number, 2);

    engine.takes();
    app.update(Message::PausesOrGoesOn, &mut desk);

    assert_eq!(wishes(&engine), [Wish::GoOn(vec![2])]);

    later.remove(1);
    app.update(Message::Heard(Event::Told(told(later))), &mut desk);

    assert!(app.opened.is_none() && app.only_chosen().is_none());
}

#[test]
fn the_speed_goes_on_to_be_told_after_the_last_download_until_it_is_gone_from_sight() {
    let (mut app, _, mut desk) = begun(told(usual()));

    assert_eq!(app.catches_up_at(), None);

    app.update(Message::Goes(Place::Speed), &mut desk);

    assert_eq!(app.past.len(), 60);
    assert_eq!(app.catches_up_at(), None);

    app.update(
        Message::Heard(Event::Told(told(vec![download(1, "a", 1, Stand::Paused)]))),
        &mut desk,
    );

    assert!(app.catches_up_at().is_some());

    app.past = [crate::fetches::Pace::default(); 60].into();

    assert_eq!(app.catches_up_at(), None);
}

#[test]
fn the_end_of_a_row_retries_or_signs_in_without_selecting_it_first() {
    let mut downloads = usual();

    downloads.push(download(
        40,
        "tides.ods",
        1,
        crate::made_up::failed("File not found", ""),
    ));

    let (mut app, engine, mut desk) = begun(told(downloads));

    app.update(Message::Retries(40), &mut desk);

    assert_eq!(wishes(&engine), [Wish::GoOn(vec![40])]);

    app.update(Message::SignsInTo(6), &mut desk);

    assert_eq!(
        app.signing.as_ref().unwrap().host,
        "members.rowingclub.example"
    );
}

#[test]
fn a_limit_from_the_menu_leaves_the_one_for_uploads_as_it_is() {
    let mut downloads = usual();

    downloads[2].limits = Speeds { down: 0, up: 3 };

    let (mut app, engine, mut desk) = begun(told(downloads));

    chooses(&mut app, 3, &mut desk);
    app.update(Message::LimitsTo(50), &mut desk);

    assert_eq!(
        wishes(&engine),
        [Wish::LimitEach(vec![(3, Speeds { down: 50, up: 3 })])]
    );
}

#[test]
fn one_of_several_links_is_saved_where_it_alone_is_told_to() {
    let (mut app, engine, mut desk) = begun(Told::default());
    let links = ["https://one.example/a", "https://two.example/b"].map(str::to_owned);

    app.update(Message::Brings(links.to_vec()), &mut desk);
    app.update(
        Message::SavesOneTo(1, PathBuf::from("/mnt/boat")),
        &mut desk,
    );
    engine.takes();
    app.update(Message::AddsNow, &mut desk);

    let folders: Vec<PathBuf> = added(&engine)
        .into_iter()
        .map(|order| order.folder)
        .collect();

    assert_eq!(folders, [usual_folder(), PathBuf::from("/mnt/boat")]);
}

#[test]
fn ten_thousand_downloads_are_told_and_drawn_in_no_time() {
    use std::time::{Duration, Instant};

    let (mut app, _, mut desk) = begun(many(10_000));

    chooses(&mut app, 5_000, &mut desk);

    let begun = Instant::now();

    for _ in 0..20 {
        app.update(Message::Heard(Event::Told(many(10_000))), &mut desk);

        let _ = app.view();
    }

    assert!(begun.elapsed() < Duration::from_secs(4));
    assert_eq!(app.only_chosen().unwrap().number, 5_000);
}

fn with_folders(app: &mut FetchApp) {
    for (sort, folder) in [(Sort::Music, "Music"), (Sort::Pictures, "Pictures")] {
        app.prefs
            .folders
            .insert(sort, PathBuf::from("/home/ines").join(folder));
    }
}

fn adds_what_is_found(found_of: Option<Found>, link: &str) -> Order {
    let (mut app, engine, mut desk) = begun(Told::default());

    with_folders(&mut app);
    app.update(Message::Brings(vec![link.to_owned()]), &mut desk);

    if let Some(found_of) = found_of {
        app.update(says(link, found_of), &mut desk);
    }

    engine.takes();
    app.update(Message::AddsNow, &mut desk);
    added(&engine).remove(0)
}

fn usual_folder() -> PathBuf {
    PathBuf::from("/home/ines/Downloads")
}

#[test]
fn a_download_goes_to_the_folder_of_its_kind_by_the_name_the_server_told() {
    let order = adds_what_is_found(
        Some(found("Seagulls.mp3", 5, Arc::from([]))),
        "https://one.example/download?id=7",
    );

    assert_eq!(order.folder, PathBuf::from("/home/ines/Music"));
    assert_eq!(order.instead, Some(usual_folder()));
}

#[test]
fn what_is_of_no_kind_or_of_a_kind_without_a_folder_goes_to_the_usual_one() {
    for name in ["notes.xyz", "Storm.mkv", "README"] {
        let order =
            adds_what_is_found(Some(found(name, 5, Arc::from([]))), "https://one.example/a");

        assert_eq!((order.folder, order.instead), (usual_folder(), None));
    }
}

#[test]
fn what_nobody_has_told_a_name_of_yet_goes_to_the_usual_folder() {
    let order = adds_what_is_found(None, "https://one.example/Seagulls.mp3");

    assert_eq!((order.folder, order.instead), (usual_folder(), None));
}

#[test]
fn a_torrent_of_several_files_goes_to_the_usual_folder_and_one_of_one_by_its_kind() {
    let several = adds_what_is_found(
        Some(found("Harbour.mp3", 5, atlas())),
        "magnet:?xt=urn:btih:01",
    );

    assert_eq!((several.folder, several.instead), (usual_folder(), None));

    let one: Arc<[_]> = Arc::from(&atlas()[..1]);
    let one = adds_what_is_found(
        Some(found("Seagulls.mp3", 5, one)),
        "magnet:?xt=urn:btih:02",
    );

    assert_eq!(one.folder, PathBuf::from("/home/ines/Music"));
}

#[test]
fn a_folder_chosen_by_hand_wins_over_the_kind_and_the_dialog_shows_where_it_goes() {
    let (mut app, engine, mut desk) = begun(Told::default());
    let link = "https://one.example/a";

    with_folders(&mut app);
    app.update(Message::Brings(vec![link.to_owned()]), &mut desk);

    assert_eq!(app.shown_folder(), usual_folder());

    app.update(
        says(link, found("Seagulls.mp3", 5, Arc::from([]))),
        &mut desk,
    );

    assert_eq!(app.shown_folder(), PathBuf::from("/home/ines/Music"));

    app.update(Message::SavesTo(PathBuf::from("/mnt/boat")), &mut desk);

    assert_eq!(app.shown_folder(), PathBuf::from("/mnt/boat"));

    engine.takes();
    app.update(Message::AddsNow, &mut desk);

    let order = added(&engine).remove(0);

    assert_eq!(
        (order.folder, order.instead),
        (PathBuf::from("/mnt/boat"), None)
    );
}

#[test]
fn several_links_of_different_kinds_each_go_to_their_own_folder() {
    let (mut app, engine, mut desk) = begun(Told::default());
    let (one, two) = ("https://one.example/a", "https://two.example/b");

    with_folders(&mut app);
    app.update(
        Message::Brings(vec![one.to_owned(), two.to_owned()]),
        &mut desk,
    );
    app.update(
        says(one, found("Seagulls.mp3", 5, Arc::from([]))),
        &mut desk,
    );
    app.update(says(two, found("Pier.jpg", 5, Arc::from([]))), &mut desk);
    engine.takes();
    app.update(Message::AddsNow, &mut desk);

    let folders: Vec<PathBuf> = added(&engine)
        .into_iter()
        .map(|order| order.folder)
        .collect();

    assert_eq!(
        folders,
        [
            PathBuf::from("/home/ines/Music"),
            PathBuf::from("/home/ines/Pictures")
        ]
    );
}

#[test]
fn a_folder_of_a_kind_is_chosen_and_put_back_in_the_settings() {
    let (mut app, _, mut desk) = begun(Told::default());

    app.update(
        Message::FolderOf(Sort::Videos, PathBuf::from("/mnt/films")),
        &mut desk,
    );

    assert_eq!(
        app.prefs.folder_for("a.mkv"),
        Some(std::path::Path::new("/mnt/films"))
    );

    app.update(Message::UsualFolderFor(Sort::Videos), &mut desk);

    assert!(app.prefs.folders.is_empty());
}

#[test]
fn a_limit_is_set_for_all_that_are_selected_and_taken_away_in_one_step() {
    let mut downloads = usual();

    downloads[0].limits = Speeds { down: 2, up: 0 };

    let (mut app, engine, mut desk) = begun(told(downloads));

    chooses(&mut app, 1, &mut desk);
    app.update(Message::Picked(Pick::UpTo(3)), &mut desk);
    engine.takes();
    app.update(Message::AsksForALimit, &mut desk);

    let limiting = app.limiting.clone().unwrap();

    assert_eq!(limiting.down(), None);
    assert!(limiting.sends);
    assert!(app.dialog().is_some());

    app.update(Message::LimitsDownload(5), &mut desk);

    assert_eq!(
        wishes(&engine),
        [Wish::LimitEach(vec![
            (1, Speeds { down: 5, up: 0 }),
            (2, Speeds { down: 5, up: 0 }),
            (3, Speeds { down: 5, up: 0 }),
        ])]
    );

    app.update(Message::LimitsUpload(1), &mut desk);
    wishes(&engine);
    app.update(Message::RemovesTheLimits, &mut desk);

    assert_eq!(
        wishes(&engine),
        [Wish::LimitEach(vec![
            (1, Speeds::default()),
            (2, Speeds::default()),
            (3, Speeds::default()),
        ])]
    );
    assert_eq!(app.limiting.as_ref().unwrap().down(), Some(0));

    app.update(Message::PutsAway, &mut desk);

    assert!(app.limiting.is_none());
}

#[test]
fn what_is_done_has_no_limit_and_what_is_not_torrent_has_none_for_sending() {
    let (mut app, engine, mut desk) = begun(told(usual()));

    chooses(&mut app, 7, &mut desk);
    engine.takes();
    app.update(Message::AsksForALimit, &mut desk);

    assert!(app.limiting.is_none() && !app.can_be_limited());

    chooses(&mut app, 1, &mut desk);
    app.update(Message::AsksForALimit, &mut desk);

    assert!(!app.limiting.as_ref().unwrap().sends);
}

#[test]
fn with_no_folder_for_any_kind_everything_goes_to_the_usual_one_as_ever() {
    let (mut app, engine, mut desk) = begun(Told::default());
    let link = "https://one.example/a";

    app.update(Message::Brings(vec![link.to_owned()]), &mut desk);
    app.update(
        says(link, found("Seagulls.mp3", 5, Arc::from([]))),
        &mut desk,
    );
    engine.takes();
    app.update(Message::AddsNow, &mut desk);

    let order = added(&engine).remove(0);

    assert_eq!((order.folder, order.instead), (usual_folder(), None));
}

#[test]
fn other_programs_are_let_in_from_the_settings_and_kept_out_again() {
    let folder = std::env::temp_dir().join(format!("vde-fetch-settings-{}", std::process::id()));
    let (mut app, _, mut desk) = begun(Told::default());

    app.behind
        .lives_in(SecretFile::at(folder.join("secret")), folder.clone());
    app.prefs.other_programs.port = 0;

    app.update(Message::TogglesOtherPrograms, &mut desk);

    assert!(app.prefs.other_programs.may_add);
    assert!(matches!(app.behind.listening(), Listening::On(_)));

    let first = app.behind.secret().unwrap();

    desk.take_wishes();
    app.update(Message::CopiesTheSecret, &mut desk);

    assert!(
        desk.take_wishes()
            .contains(&Asked::Copy(first.reveal().to_owned()))
    );

    app.update(Message::MakesANewSecret, &mut desk);

    assert_ne!(app.behind.secret().unwrap(), first);

    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port();

    app.update(Message::PortTyped(port.to_string()), &mut desk);

    assert_eq!(app.prefs.other_programs.port, 0);

    app.update(Message::UsesThePort, &mut desk);

    assert_eq!(app.prefs.other_programs.port, port);
    assert_eq!(app.behind.listening(), Listening::PortTaken(port));

    for rubbish in ["0", "65536", "a port", ""] {
        app.update(Message::PortTyped(rubbish.to_owned()), &mut desk);
        app.update(Message::UsesThePort, &mut desk);

        assert_eq!(app.prefs.other_programs.port, port, "{rubbish:?}");
    }

    app.update(Message::TogglesOtherPrograms, &mut desk);

    assert_eq!(app.behind.listening(), Listening::Off);
    assert!(app.behind.secret().is_none());

    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_limit_set_by_another_program_is_shown_by_the_window() {
    let (mut app, _, mut desk) = begun(Told::default());
    let limits = Limits {
        down: 7,
        ..Limits::default()
    };

    app.update(Message::LimitsAre(limits.clone()), &mut desk);

    assert_eq!(app.prefs.limits, limits);
}

#[test]
fn a_tick_draws_only_the_numbers_bars_and_blocks_that_changed() {
    const FEW: usize = 12;

    let after = |tick: u64| {
        let mut all = usual();

        all[0].done += tick * 1_000_000;
        all[0].speed += tick * 1_000_000;
        told(all)
    };
    let (app, _) = app_with(after(0));
    let mut window = Offscreen::of(app, &Settings::default(), Measure::like(1.0, 8.0, 17.0));
    let changed = |before: &[Shape], after: &[Shape]| {
        after.iter().filter(|shape| !before.contains(shape)).count()
    };

    window.is_sized(1000, 660);
    window.says(Message::Heard(Event::Told(after(0))));

    let listed = window.shapes();

    window.says(Message::Heard(Event::Told(after(1))));

    let ticked = window.shapes();

    assert!(listed.len() > 100);
    assert!((1..=FEW).contains(&changed(&listed, &ticked)));

    window.says(Message::Picked(Pick::Only(1)));
    window.says(Message::TellsDetails);
    window.says(Message::Heard(details(1, false)));
    window.waits(std::time::Duration::from_secs(1));

    let opened = window.shapes();

    let Event::Details(mut later) = details(1, false) else {
        panic!("details are told otherwise");
    };
    let mut filling = later.filling.to_vec();

    filling[0].at += 15_000_000;
    later.there = later
        .there
        .iter()
        .enumerate()
        .map(|(at, part)| part.start..if at == 0 { filling[0].at } else { part.end })
        .collect();
    later.filling = filling.into();
    window.says(Message::Heard(Event::Details(later)));

    let filled = window.shapes();

    assert!(opened.len() > 392);
    assert!((1..=FEW).contains(&changed(&opened, &filled)));
}
