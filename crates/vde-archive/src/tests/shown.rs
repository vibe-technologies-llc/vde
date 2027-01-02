use std::{
    fs,
    path::{Path, PathBuf},
};

use vde_core::Secret;
use vde_packing::{Format, Kind, Level, Listed, Packing, Sort, Unwatched, pack_with};
use vde_toolkit::{
    App, Chosen, Desk, Offscreen, Pick, TabAsked, Wish,
    config::Settings,
    wayland::{Pointed, PointerButton},
    widgets::{Measure, Shape},
};

use super::{
    Scratch, diary, entry, extracting, is_read, kinded, lisbon, photos, pump_until, taxes, with,
};
use crate::{
    app::{Archive, ArchiveApp, Ended, Hindrance, Launch, Message, Reach, Reached, Where},
    tree::{ArchiveTree, SortBy},
    words,
    worker::There,
};

fn names(app: &ArchiveApp) -> Vec<String> {
    let tree = &app.shown().tree;

    tree.shown
        .iter()
        .map(|id| tree.nodes[*id].name.clone())
        .collect()
}

fn packed(scratch: &Scratch, format: Format, password: Option<&Secret>) -> PathBuf {
    let trip = scratch.at("trip");

    fs::create_dir_all(trip.join("notes")).unwrap();
    fs::write(trip.join("notes/plan.txt"), "bring a warm coat").unwrap();
    fs::write(trip.join("map.txt"), "north shore").unwrap();

    let archive = scratch.at(&format!("trip{}", format.ending()));

    pack_with(
        &[trip],
        &archive,
        &Packing {
            format,
            level: Level::Fast,
            password,
            watching: &Unwatched,
            ..Packing::default()
        },
    )
    .unwrap();
    archive
}

fn opened(archive: &Path, scratch: &Scratch) -> (ArchiveApp, Desk<Message>) {
    let mut app = ArchiveApp::new(Launch::Open(archive.to_path_buf()));
    let mut desk = Desk::default();

    app.bin = vde_work::Bin::at(scratch.at("Trash"));
    app.begin(&mut desk);
    pump_until(&mut app, &mut desk, is_read);
    app.downloads = scratch.at("out");
    fs::create_dir_all(&app.downloads).unwrap();
    (app, desk)
}

fn chooses(app: &mut ArchiveApp, desk: &mut Desk<Message>, name: &str) {
    let place = names(app).iter().position(|known| known == name).unwrap();

    app.update(Message::Picked(Pick::Only(place)), desk);
}

#[test]
fn a_hundred_thousand_entries_are_listed_by_folder_sorted_and_searched() {
    let mut tree = ArchiveTree::default();

    tree.insert_batch(
        (0..100_000_u32)
            .map(|at| {
                kinded(entry(
                    &format!("pkg/dir-{:03}/file-{at:06}.txt", at / 500),
                    u64::from(at + 1),
                ))
            })
            .collect(),
    );

    let rows = |tree: &mut ArchiveTree, folder: &str, query: &str| {
        tree.arranging(Path::new(folder), query)
            .rows(&Default::default())
            .unwrap()
    };

    assert_eq!(tree.summary.file_count, 100_000);
    assert_eq!(rows(&mut tree, "", "").len(), 1);
    assert_eq!(rows(&mut tree, "pkg", "").len(), 200);
    assert_eq!(
        tree.sizes_within(Path::new("pkg/dir-000")).0,
        (1..=500).sum()
    );

    tree.set_sort(SortBy::Size);

    let largest = rows(&mut tree, "pkg/dir-199", "")[0];
    let found = rows(&mut tree, "", "file-099999");

    assert_eq!(tree.nodes[largest].name, "file-099999.txt");
    assert_eq!(found.len(), 1);
    assert_eq!(tree.nodes[found[0]].lies_in(), Path::new("pkg/dir-199"));
}

#[test]
fn what_was_shown_stays_until_a_very_large_folder_is_sorted() {
    let mut archive = Archive::of(PathBuf::from("/a.zip"));

    archive.tree.insert_batch(
        (0..5_000_u32)
            .map(|at| kinded(entry(&format!("large/{at:04}"), u64::from(at))))
            .collect(),
    );

    let mut app = with(archive);
    let mut desk = Desk::default();

    app.update(Message::Sort(SortBy::Size), &mut desk);

    let before = app.shown().key_of_the_page();

    assert_eq!(names(&app), ["large"]);

    app.update(Message::Go(PathBuf::from("large")), &mut desk);

    assert!(app.shown().is_arranging());
    assert_eq!(names(&app), ["large"]);
    assert_eq!(app.shown().key_of_the_page(), before);

    pump_until(&mut app, &mut desk, is_read);

    assert_eq!(names(&app).len(), 5_000);
    assert_ne!(app.shown().key_of_the_page(), before);
}

#[test]
fn a_very_large_folder_is_searched_and_sorted_apart_while_the_window_goes_on() {
    let mut archive = Archive::of(PathBuf::from("/a.zip"));

    archive.tree.insert_batch(
        (0..5_000_u32)
            .map(|at| kinded(entry(&format!("{at:04}"), u64::from(at))))
            .collect(),
    );

    let mut app = with(archive);
    let mut desk = Desk::default();

    app.update(Message::Sort(SortBy::Name), &mut desk);

    assert!(app.shown().is_arranging());

    pump_until(&mut app, &mut desk, is_read);

    assert_eq!(names(&app)[0], "4999");

    app.update(Message::Picked(Pick::Only(1)), &mut desk);
    app.update(Message::Sort(SortBy::Name), &mut desk);
    pump_until(&mut app, &mut desk, is_read);

    assert_eq!(names(&app)[0], "0000");
    assert_eq!(app.shown().chosen.stands_at(), Some(4_998));

    app.update(Message::SearchTyped("49".to_owned()), &mut desk);
    app.update(Message::SearchTyped("4990".to_owned()), &mut desk);
    pump_until(&mut app, &mut desk, is_read);

    assert_eq!(names(&app), ["4990"]);
}

#[test]
fn of_several_entries_of_one_name_the_one_that_is_unpacked_is_shown() {
    let of_sort = |name: &str, size, sort| {
        kinded(Listed {
            sort,
            ..entry(name, size)
        })
    };
    let mut tree = ArchiveTree::default();

    tree.insert_batch(vec![
        kinded(entry("in/letter.txt", 9000)),
        kinded(entry("in/letter.txt", 7)),
        kinded(entry("in/kept", 30)),
        of_sort("in/kept", 1, Sort::Link),
        of_sort("in/aim", 1, Sort::Link),
        of_sort("in/aim", 0, Sort::Other),
        kinded(entry("in/aim", 40)),
        kinded(entry("in/sly", 60)),
        kinded(entry("in/sly/run.sh", 80)),
    ]);

    let node = |name: &str| tree.nodes.iter().find(|node| node.name == name).unwrap();

    assert_eq!(node("letter.txt").size, 7);
    assert_eq!(node("kept").size, 30);
    assert_eq!(node("aim").size, 40);
    assert!(node("sly").is_folder);
    assert_eq!(node("sly").size, 80);
    assert_eq!(node("in").size, 157);
    assert_eq!(node("in").file_count, 4);
    assert_eq!(tree.summary.unpacked_bytes, 157);
}

#[test]
fn a_folder_nobody_listed_is_dated_by_the_newest_file_in_it() {
    let app = with(lisbon());
    let tree = &app.shown().tree;
    let photos = &tree.nodes[tree.id_of(Path::new("Photos")).unwrap()];
    let tower = &tree.nodes[tree.id_of(Path::new("Photos/Belém/Tower.jpg")).unwrap()];

    assert_eq!(photos.changed, None);
    assert_eq!(photos.last_changed(), tower.changed);
}

#[test]
fn folders_are_entered_and_left_and_what_was_left_is_chosen() {
    let mut app = with(lisbon());
    let mut desk = Desk::default();

    chooses(&mut app, &mut desk, "Photos");
    app.update(Message::Picked(Pick::Open(0)), &mut desk);

    assert_eq!(app.shown().folder, Path::new("Photos"));
    assert_eq!(names(&app)[..3], ["Sintra", "Belém", "Viewpoints.png"]);

    app.update(Message::Picked(Pick::Open(0)), &mut desk);

    assert_eq!(app.shown().folder, Path::new("Photos/Sintra"));

    app.update(Message::Picked(Pick::Out), &mut desk);

    assert_eq!(app.shown().folder, Path::new("Photos"));
    assert_eq!(app.shown().chosen_paths(), [Path::new("Photos/Sintra")]);

    app.update(Message::GoBack, &mut desk);

    assert_eq!(app.shown().folder, Path::new("Photos/Sintra"));

    app.update(Message::GoForward, &mut desk);

    assert_eq!(app.shown().folder, Path::new("Photos"));
}

#[test]
fn a_real_archive_is_extracted_whole_and_dragged_out_piece_by_piece() {
    let scratch = Scratch::new("e2e");
    let archive = packed(&scratch, Format::Zip, None);

    let (mut app, mut desk) = opened(&archive, &scratch);

    assert_eq!(names(&app), ["trip"]);

    app.update(Message::Go(PathBuf::from("trip")), &mut desk);

    assert_eq!(names(&app), ["notes", "map.txt"]);

    chooses(&mut app, &mut desk, "map.txt");

    assert!(app.carry_deferred(&mut desk));

    let carry = desk
        .wishes()
        .iter()
        .find_map(|wish| match wish {
            Wish::CarryLater(deferred) => Some(deferred),
            _ => None,
        })
        .expect("lazy drag carry wish");
    let dragged = (carry.make)();

    assert_eq!(fs::read_to_string(&dragged[0]).unwrap(), "north shore");

    app.update(Message::Picked(Pick::Nothing), &mut desk);
    app.update(Message::Extract(Where::There, false), &mut desk);

    assert!(app.shown().working.is_some());

    app.update(Message::Go(PathBuf::from("trip/notes")), &mut desk);

    assert_eq!(names(&app), ["plan.txt"]);

    pump_until(&mut app, &mut desk, is_read);

    assert_eq!(
        fs::read_to_string(scratch.at("out/trip/notes/plan.txt")).unwrap(),
        "bring a warm coat"
    );
    assert!(matches!(
        app.shown().ended,
        Some(Ended::Extracted { files: 2, .. })
    ));
}

#[test]
fn what_lies_in_an_archive_is_dragged_from_the_empty_room_after_its_name() {
    const AFTER_THE_NAME: f32 = 300.0;

    let settings = Settings::default();
    let mut window = Offscreen::of(with(lisbon()), &settings, Measure::like(1.0, 8.0, 17.0));

    window.is_sized(920, 560);

    let down = window
        .shapes()
        .into_iter()
        .find_map(|shape| match shape {
            Shape::Text { y, text, .. } if text == "Budget.ods" => Some(y + 8.0),
            _ => None,
        })
        .unwrap();

    for (across, then) in [
        (AFTER_THE_NAME, None),
        (AFTER_THE_NAME + 6.0, Some(PointerButton::Left)),
    ] {
        let (x, y) = window.on_the_surface((across, down));

        window.points(Pointed::Moved { x, y });

        window.points(match then {
            Some(button) => Pointed::Released { button },
            None => Pointed::Pressed {
                button: PointerButton::Left,
                at: 0,
            },
        });
    }

    let shown = window.app().shown();
    let chosen: Vec<String> = shown
        .chosen
        .items()
        .map(|at| shown.tree.nodes[shown.tree.shown[at]].name.clone())
        .collect();

    assert_eq!(chosen, ["Budget.ods"]);
    assert!(
        window
            .wishes()
            .iter()
            .any(|wish| matches!(wish, Wish::CarryLater(_)))
    );
}

#[test]
fn what_is_chosen_is_extracted_without_the_folders_around_it() {
    let scratch = Scratch::new("chosen");
    let archive = packed(&scratch, Format::TarGzip, None);

    let (mut app, mut desk) = opened(&archive, &scratch);

    app.prefs.new_folder = false;

    app.update(Message::Go(PathBuf::from("trip")), &mut desk);
    app.update(Message::Picked(Pick::All), &mut desk);
    app.update(Message::Extract(Where::There, false), &mut desk);
    pump_until(&mut app, &mut desk, is_read);

    assert_eq!(
        fs::read_to_string(scratch.at("out/map.txt")).unwrap(),
        "north shore"
    );
    assert!(scratch.at("out/notes/plan.txt").exists());
    assert!(!scratch.at("out/trip").exists());
    assert!(
        fs::read_dir(scratch.at("out"))
            .unwrap()
            .flatten()
            .all(|one| !one.file_name().to_string_lossy().starts_with('.'))
    );
}

#[test]
fn an_archive_that_went_to_the_trash_after_extracting_comes_back_by_undo() {
    let scratch = Scratch::new("extract-bin");
    let archive = packed(&scratch, Format::Zip, None);

    let (mut app, mut desk) = opened(&archive, &scratch);

    app.update(Message::Extract(Where::Here, true), &mut desk);
    pump_until(&mut app, &mut desk, is_read);

    assert!(!archive.exists());
    assert!(app.shown().is_empty());

    app.update(Message::UndoLast, &mut desk);
    pump_until(&mut app, &mut desk, |app| {
        is_read(app) && !app.shown().is_empty()
    });

    assert!(archive.exists());
    assert_eq!(names(&app), ["trip"]);
}

#[test]
fn a_password_opens_hidden_names_and_a_wrong_one_is_told() {
    let scratch = Scratch::new("hidden");
    let secret = Secret::of("correct-pass");

    let archive = packed(&scratch, Format::SevenZip, Some(&secret));
    let (mut app, mut desk) = opened(&archive, &scratch);

    assert!(app.shown().hides_its_names());

    app.update(Message::PasswordTyped(Secret::of("wrong")), &mut desk);
    app.update(Message::Unlock, &mut desk);
    pump_until(&mut app, &mut desk, is_read);

    assert!(app.shown().locked.as_ref().unwrap().is_wrong);

    app.update(Message::PasswordTyped(secret), &mut desk);
    app.update(Message::Unlock, &mut desk);
    pump_until(&mut app, &mut desk, is_read);

    assert!(app.shown().locked.is_none());
    assert_eq!(names(&app), ["trip"]);
}

#[test]
fn a_locked_zip_shows_its_names_and_gives_nothing_before_the_password_is_right() {
    let scratch = Scratch::new("strip");
    let secret = Secret::of("correct-pass");

    let archive = packed(&scratch, Format::Zip, Some(&secret));
    let (mut app, mut desk) = opened(&archive, &scratch);
    let is_answered = |app: &ArchiveApp| {
        app.shown()
            .locked
            .as_ref()
            .is_none_or(|locked| !locked.is_checked)
    };

    assert_eq!(names(&app), ["trip"]);
    assert!(!app.shown().hides_its_names());
    assert_eq!(app.shown().why_nothing_comes_out(), Some(Hindrance::Locked));

    app.update(Message::Extract(Where::There, false), &mut desk);

    assert!(app.shown().working.is_none());

    app.update(Message::PasswordTyped(Secret::of("wrong")), &mut desk);
    app.update(Message::Unlock, &mut desk);
    pump_until(&mut app, &mut desk, is_answered);

    assert!(app.shown().locked.as_ref().unwrap().is_wrong);

    app.update(Message::PasswordTyped(secret), &mut desk);
    app.update(Message::Unlock, &mut desk);
    pump_until(&mut app, &mut desk, is_answered);

    assert!(app.shown().locked.is_none());

    app.update(Message::Extract(Where::There, false), &mut desk);
    pump_until(&mut app, &mut desk, is_read);

    assert!(scratch.at("out/trip/map.txt").exists());
}

#[test]
fn a_format_that_cannot_be_changed_says_so_and_stays_as_it_is() {
    let mut archive = lisbon();

    archive.kind = Some(Kind::Rar);
    archive.is_chosen_anew(Chosen::only(0));

    let mut app = with(archive);
    let mut desk = Desk::default();

    for message in [
        Message::Delete,
        Message::StartRename,
        Message::StartNewFolder,
        Message::AddFiles,
    ] {
        app.update(message, &mut desk);

        assert!(app.shown().working.is_none());
        assert!(app.shown().naming.is_none());
        assert!(app.dialog.is_none());
    }

    assert_eq!(
        app.shown()
            .why_it_cannot_be_changed()
            .map(Hindrance::told)
            .as_deref(),
        Some("RAR archives cannot be changed")
    );
}

#[test]
fn an_entry_is_renamed_where_it_stands_and_stays_chosen() {
    let scratch = Scratch::new("rename");
    let archive = packed(&scratch, Format::Zip, None);

    let (mut app, mut desk) = opened(&archive, &scratch);

    app.update(Message::Go(PathBuf::from("trip")), &mut desk);
    chooses(&mut app, &mut desk, "map.txt");
    app.update(Message::StartRename, &mut desk);

    assert_eq!(app.shown().naming.as_ref().unwrap().selects, "map".len());

    app.update(Message::NameTyped("coast.txt".to_owned()), &mut desk);
    app.update(Message::TakeTheName, &mut desk);
    pump_until(&mut app, &mut desk, is_read);

    assert_eq!(app.shown().folder, Path::new("trip"));
    assert_eq!(names(&app), ["notes", "coast.txt"]);
    assert_eq!(app.shown().chosen_paths(), [Path::new("trip/coast.txt")]);
}

#[test]
fn every_archive_has_a_tab_and_is_opened_only_once() {
    let scratch = Scratch::new("tabs");
    let first = packed(&scratch, Format::Zip, None);
    let second = packed(&scratch, Format::TarGzip, None);

    let (mut app, mut desk) = opened(&first, &scratch);

    app.update(Message::Open(second.clone()), &mut desk);

    assert_eq!(app.tabs.open().len(), 2);
    assert_eq!(app.shown().path, Some(second));

    app.update(Message::Open(first.clone()), &mut desk);

    assert_eq!(app.tabs.open().len(), 2);
    assert_eq!(app.shown().path, Some(first));

    let shown = app.tabs.focused().id;

    app.tab_asked(TabAsked::Close(shown), &mut desk);

    assert_eq!(app.tabs.open().len(), 1);
    assert!(desk.wishes().is_empty());
}

#[test]
fn a_tab_that_works_is_not_closed_without_asking() {
    let mut app = with(extracting());
    let mut desk = Desk::default();
    let stop = app.shown().working.as_ref().unwrap().stop.clone();

    app.asked_to_close(&mut desk);

    assert!(app.dialog.is_some());
    assert!(desk.wishes().is_empty());
    assert!(!stop.load(std::sync::atomic::Ordering::Relaxed));

    app.update(Message::StopAndClose, &mut desk);

    assert!(stop.load(std::sync::atomic::Ordering::Relaxed));
    assert!(matches!(desk.wishes(), [Wish::Close]));
}

#[test]
fn every_page_can_be_laid_out() {
    for archive in [
        lisbon(),
        photos(),
        taxes(),
        diary(),
        extracting(),
        super::damaged(),
        super::unfolded(),
        super::previewed(),
        super::extracted(),
        super::without_room(),
        super::found(),
    ] {
        let _ = with(archive).view();
    }

    let _ = super::nothing_open().view();

    let _ = super::new_archive().view();
}

#[test]
fn a_first_start_has_no_empty_strip_at_the_side() {
    let has_a_strip = |app: &ArchiveApp| format!("{:?}", app.view()).contains("archive pane");
    let mut app = super::nothing_open();

    assert!(has_a_strip(&app));

    app.recent.clear();
    app.has_nothing_recent = true;

    assert!(!has_a_strip(&app));
}

#[test]
fn what_is_chosen_lies_together_in_one_new_folder_where_one_is_wished() {
    let scratch = Scratch::new("gathered");
    let archive = packed(&scratch, Format::Zip, None);

    let (mut app, mut desk) = opened(&archive, &scratch);

    app.update(Message::Go(PathBuf::from("trip")), &mut desk);
    app.update(Message::Picked(Pick::All), &mut desk);

    assert_eq!(app.what_comes().names, [("trip".to_owned(), true)]);
    assert_eq!(app.what_comes().count, 2);

    app.update(Message::Extract(Where::There, false), &mut desk);
    pump_until(&mut app, &mut desk, is_read);

    assert!(scratch.at("out/trip/notes/plan.txt").exists());
    assert!(scratch.at("out/trip/map.txt").exists());
    assert_eq!(fs::read_dir(scratch.at("out")).unwrap().count(), 1);

    pump_until(&mut app, &mut desk, |app| {
        app.seen_there()
            .is_some_and(|there| there.find("trip").is_some())
    });

    assert_eq!(app.what_comes().names, [("trip (2)".to_owned(), true)]);
}

#[test]
fn an_archive_of_several_things_is_poured_out_or_kept_together_as_wished() {
    let scratch = Scratch::new("several");
    let archive = scratch.at("several.tar");
    let sources = ["one.txt", "two.txt"].map(|name| scratch.written(name, name));

    pack_with(
        &sources,
        &archive,
        &Packing {
            format: Format::Tar,
            watching: &Unwatched,
            ..Packing::default()
        },
    )
    .unwrap();

    let (mut app, mut desk) = opened(&archive, &scratch);

    for (new_folder, there) in [(true, "out/several/two.txt"), (false, "out/two.txt")] {
        app.prefs.new_folder = new_folder;
        app.update(Message::Extract(Where::There, false), &mut desk);
        pump_until(&mut app, &mut desk, is_read);

        assert!(scratch.at(there).exists(), "{there}");
    }
}

#[test]
fn a_folder_unfolds_where_it_stands_and_what_is_in_it_goes_with_it_only_once() {
    let mut app = with(lisbon());
    let mut desk = Desk::default();
    let photos = PathBuf::from("Photos");

    app.update(Message::Unfold(photos.clone()), &mut desk);

    assert_eq!(
        names(&app)[..4],
        ["Photos", "Belém", "Sintra", "Breakfast on the terrace.jpg"]
    );

    app.update(Message::Picked(Pick::Only(0)), &mut desk);

    let whole = app.shown().chosen_bytes;

    app.update(Message::Picked(Pick::All), &mut desk);

    assert!(!app.shown().chosen_paths().contains(&photos.join("Belém")));
    assert_eq!(
        app.shown().chosen_bytes,
        app.shown().tree.summary.unpacked_bytes
    );

    app.update(Message::Picked(Pick::Only(1)), &mut desk);

    assert!(app.shown().chosen_bytes < whole);
    assert_eq!(app.shown().chosen_paths(), [photos.join("Belém")]);

    app.update(Message::Unfold(photos), &mut desk);

    assert_eq!(names(&app)[1], "Recordings");
}

#[test]
fn a_row_tells_how_far_it_is_while_its_files_are_written() {
    let archive = extracting();
    let reach = archive.working.as_ref().unwrap().reach.clone().unwrap();

    let of = |name: &str| {
        let id = archive.tree.id_of(Path::new(name)).unwrap();

        reach
            .borrow()
            .of(&archive.tree.nodes, &archive.tree.nodes[id])
    };

    assert_eq!(of("Photos"), Some(Reached::Done));
    assert_eq!(of("Photos/Belém"), Some(Reached::Done));
    assert!(matches!(of("Videos"), Some(Reached::At(share)) if share > 0.3 && share < 0.5));
    assert_eq!(of("Budget.ods"), Some(Reached::Waits));
}

#[test]
fn only_what_was_asked_for_is_said_to_wait() {
    let archive = lisbon();
    let mut reach = Reach::of_the(Some(vec![PathBuf::from("Photos")]));
    let node = |name: &str| {
        let id = archive.tree.id_of(Path::new(name)).unwrap();

        &archive.tree.nodes[id]
    };

    assert_eq!(
        reach.of(&archive.tree.nodes, node("Photos/Belém")),
        Some(Reached::Waits)
    );
    assert_eq!(reach.of(&archive.tree.nodes, node("Budget.ods")), None);

    reach.hears(
        &archive.tree,
        &[
            (PathBuf::from("Photos/Viewpoints.png"), 1_900_000),
            (PathBuf::from("Photos/Graça at dusk.jpg"), 0),
        ],
    );

    assert_eq!(
        reach.of(&archive.tree.nodes, node("Photos/Viewpoints.png")),
        Some(Reached::Done)
    );
}

#[test]
fn nothing_is_extracted_where_it_has_no_room() {
    let mut app = with(lisbon());
    let mut desk = Desk::default();
    let (folder, there) = app.there.clone().unwrap();

    assert!(!app.has_no_room());

    app.there = Some((
        folder,
        std::sync::Arc::new(There {
            free: 91_000_000,
            ..(*there).clone()
        }),
    ));

    assert!(app.has_no_room());

    app.update(
        Message::GoesInto(PathBuf::from("/home/ines/Pictures")),
        &mut desk,
    );

    assert_eq!(app.destination(), Path::new("/home/ines/Pictures"));
}

#[test]
fn a_new_archive_is_made_in_its_own_tab_from_what_is_dropped_on_it() {
    let scratch = Scratch::new("new");
    let first = scratch.written("plan.txt", "beds");
    let second = scratch.written("seeds.txt", "peas");
    let mut app = with(Archive::default());
    let mut desk = Desk::default();

    app.update(Message::StartNewArchive, &mut desk);
    pump_until(&mut app, &mut desk, is_read);

    assert!(app.shown().making.is_some());
    assert!(!app.shown().is_empty());

    let tab = app.tabs.focused().id;

    app.update(Message::AddsToTheNew(tab, vec![first], true), &mut desk);
    app.update(Message::AddsToTheNew(tab, vec![second], true), &mut desk);
    pump_until(&mut app, &mut desk, |app| {
        is_read(app) && app.shown().tree.nodes.len() == 2
    });

    assert_eq!(names(&app), ["plan.txt", "seeds.txt"]);

    chooses(&mut app, &mut desk, "seeds.txt");
    app.update(Message::RemoveFromTheNew, &mut desk);
    pump_until(&mut app, &mut desk, |app| {
        is_read(app) && app.shown().tree.nodes.len() == 1
    });

    let said = Message::Compress(tab, vde_compress::Said::Named("garden".to_owned()));

    app.update(said, &mut desk);
    app.update(
        Message::Compress(tab, vde_compress::Said::Starts),
        &mut desk,
    );

    assert!(app.shown().working.is_some());

    pump_until(&mut app, &mut desk, |app| {
        is_read(app) && app.shown().path.is_some()
    });

    let made = app.shown().path.clone().unwrap();

    assert!(
        made.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("garden.")
    );
    assert_eq!(
        made.parent(),
        Some(scratch.at("plan.txt").parent().unwrap())
    );
    assert_eq!(names(&app), ["plan.txt"]);
    assert!(matches!(app.shown().ended, Some(Ended::Packed { .. })));
}

#[test]
fn a_narrow_window_has_the_button_at_its_foot_and_no_pane() {
    let told = |width| {
        let settings = Settings::default();
        let mut window = Offscreen::of(with(lisbon()), &settings, Measure::like(1.0, 8.0, 17.0));

        window.is_sized(width, 620);
        window
            .shapes()
            .into_iter()
            .filter_map(|shape| match shape {
                Shape::Text { text, .. } => Some(text.as_str().to_owned()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let (wide, narrow) = (told(980), told(520));

    assert!(wide.iter().any(|text| text == "New folder"));
    assert!(wide.iter().any(|text| text == "Extract all"));
    assert!(!narrow.iter().any(|text| text == "New folder"));
    assert!(narrow.iter().any(|text| text == "Extract all"));
}

#[test]
fn a_folder_of_photos_is_shown_by_day_with_its_folders_first_and_a_search_makes_it_a_list_again() {
    let mut app = with(lisbon());
    let mut desk = Desk::default();

    app.update(Message::Go("Photos".into()), &mut desk);

    let album = &app.shown().photos.as_ref().unwrap().album;
    let counts: Vec<usize> = album.days.iter().map(|day| day.count).collect();

    assert_eq!(album.days[0].name, words::folders());
    assert_eq!(counts, [2, 1, 2, 1, 3]);
    assert_eq!(album.shapes.len(), app.shown().tree.shown.len());

    app.update(Message::SearchTyped("metro".to_owned()), &mut desk);

    assert!(app.shown().photos.is_none());
    assert_eq!(names(&app), ["Tiles in the metro.jpg"]);

    app.update(Message::SearchTyped(String::new()), &mut desk);

    assert!(app.shown().photos.is_some());

    app.update(Message::GoUp, &mut desk);

    assert!(app.shown().photos.is_none());
}

#[test]
fn the_row_just_unfolded_is_known_only_until_it_has_come() {
    let mut archive = lisbon();

    archive.tree.turns("Photos".into());

    assert_eq!(archive.tree.just_unfolded(), Some("Photos".into()));

    std::thread::sleep(std::time::Duration::from_millis(420));

    assert_eq!(archive.tree.just_unfolded(), None);
}
