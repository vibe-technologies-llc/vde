use std::{
    ffi::OsStr,
    fs,
    os::unix::{
        ffi::OsStrExt,
        fs::{PermissionsExt, symlink},
    },
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, atomic::Ordering, mpsc::channel},
    thread,
};

use vde_compress::Order;
use vde_core::Secret;
use vde_packing::{Format, Level, Listed, Packing, Reading, Unwatched, Watching, list, pack_with};
use vde_programs::Mimes;
use vde_toolkit::{App, Desk, Pick, Wish};
use vde_work::{Bin, How, Skips};

use super::{Scratch, entry, is_read, kinded, pump_until};
use crate::{
    app::{ActiveDialog, ArchiveApp, Ended, Launch, Message, Naming, Where},
    prefs::{AtTheStart, Prefs},
    tree::ArchiveTree,
    words,
    worker::{
        Session, WorkOutcome, clear_what_was_left_in, move_to_free, opened_as,
        private_folder_below, run_pack, without_the_right_to_run,
    },
};

fn packed(scratch: &Scratch) -> PathBuf {
    let folder = scratch.at("box");

    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("keep.txt"), "keep").unwrap();
    fs::write(folder.join("drop.txt"), "drop").unwrap();

    let archive = scratch.at("box.zip");

    pack_with(
        std::slice::from_ref(&folder),
        &archive,
        &Packing {
            format: Format::Zip,
            level: Level::Fast,
            password: None,
            owner: None,
            watching: &Unwatched,
            ..Packing::default()
        },
    )
    .unwrap();
    archive
}

fn looked_into(archive: &Path) -> (ArchiveApp, Desk<Message>) {
    let mut app = ArchiveApp::new(Launch::Open(archive.to_path_buf()));
    let mut desk = Desk::default();

    app.bin = Bin::at(archive.with_file_name("Trash"));
    app.begin(&mut desk);
    pump_until(&mut app, &mut desk, is_read);
    app.update(Message::Go(PathBuf::from("box")), &mut desk);
    (app, desk)
}

#[test]
fn an_archive_whose_settings_are_read_late_is_not_taken_for_none() {
    let scratch = Scratch::new("late");
    let archive = packed(&scratch);
    let mut app = ArchiveApp::new(Launch::Open(archive));
    let mut desk = Desk::default();
    let says_nothing_is_open =
        |app: &ArchiveApp| format!("{:?}", app.view()).contains(words::nothing_open_title());

    assert!(says_nothing_is_open(&ArchiveApp::new(Launch::Empty)));
    assert!(!says_nothing_is_open(&app));
    assert!(!is_read(&app));

    let read = AtTheStart {
        prefs: Prefs::default(),
        folder: scratch.at("Downloads"),
    };

    app.update(Message::ReadAtTheStart(read), &mut desk);
    pump_until(&mut app, &mut desk, is_read);

    assert!(!says_nothing_is_open(&app));
    assert_eq!(app.shown().tree.nodes.len(), 3);
}

fn names_in(archive: &Path) -> Vec<String> {
    let mut names: Vec<String> = list(archive, &Reading::default())
        .unwrap()
        .into_iter()
        .map(|entry| entry.name.to_string_lossy().into_owned())
        .collect();

    names.sort();
    names
}

fn removed_from(app: &mut ArchiveApp, desk: &mut Desk<Message>, name: &str) {
    let place = app.shown().tree.place_of(Path::new(name)).unwrap();

    app.update(Message::Picked(Pick::Only(place)), desk);
    app.update(Message::Delete, desk);
    pump_until(app, desk, is_read);
}

#[test]
fn undo_puts_the_archive_back_under_its_own_name() {
    let scratch = Scratch::new("undo");
    let archive = packed(&scratch);
    let before = fs::read(&archive).unwrap();
    let (mut app, mut desk) = looked_into(&archive);

    removed_from(&mut app, &mut desk, "box/drop.txt");

    assert_eq!(names_in(&archive), ["box", "box/keep.txt"]);

    app.update(Message::UndoLast, &mut desk);
    pump_until(&mut app, &mut desk, |app| app.shown().scanning);
    pump_until(&mut app, &mut desk, is_read);

    assert_eq!(fs::read(&archive).unwrap(), before);
    assert!(!scratch.at("box (2).zip").exists());
}

#[test]
fn an_archive_reached_through_a_link_is_changed_where_it_lies() {
    let scratch = Scratch::new("linked");
    let archive = packed(&scratch);
    let link = scratch.at("linked.zip");

    symlink(&archive, &link).unwrap();

    let (mut app, mut desk) = looked_into(&link);

    removed_from(&mut app, &mut desk, "box/drop.txt");

    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(names_in(&archive), ["box", "box/keep.txt"]);
}

#[test]
fn a_name_that_is_no_name_changes_nothing() {
    let scratch = Scratch::new("no-name");
    let archive = packed(&scratch);
    let (mut app, mut desk) = looked_into(&archive);

    for name in ["..", ".", "a\\b"] {
        app.shown_mut().naming = Some(Naming {
            path: PathBuf::from("box/keep.txt"),
            typed: name.to_owned(),
            selects: 0,
        });
        app.update(Message::TakeTheName, &mut desk);

        assert!(app.shown().working.is_none(), "{name}");

        app.dialog = Some(ActiveDialog::NewFolder(name.to_owned()));
        app.update(Message::ConfirmNewFolder, &mut desk);

        assert!(app.shown().working.is_none(), "{name}");
    }
}

#[test]
fn what_was_dragged_out_and_let_go_over_its_own_window_is_not_added_again() {
    let scratch = Scratch::new("own-drop");
    let archive = packed(&scratch);
    let (mut app, mut desk) = looked_into(&archive);

    app.update(Message::Picked(Pick::Only(0)), &mut desk);

    assert!(app.carry_deferred(&mut desk));

    let dragged = desk
        .wishes()
        .iter()
        .find_map(|wish| match wish {
            Wish::CarryLater(deferred) => Some((deferred.make)()),
            _ => None,
        })
        .unwrap();

    assert!(!dragged.is_empty());

    app.update(Message::Drop(dragged, PathBuf::new()), &mut desk);

    assert!(app.shown().working.is_none());
}

#[test]
fn a_name_that_is_no_text_is_asked_for_as_it_is_written() {
    let mut tree = ArchiveTree::default();
    let name = PathBuf::from(OsStr::from_bytes(b"in/caf\xe9"));

    tree.insert_batch(vec![kinded(Listed {
        name: name.clone(),
        ..entry("", 1)
    })]);

    assert!(tree.nodes.iter().any(|node| node.path == name));
}

#[test]
fn a_program_inside_an_archive_is_not_what_opening_starts() {
    let scratch = Scratch::new("programs");
    let mimes = Mimes::load();

    let opened = |name: &str, bytes: &[u8]| {
        let path = scratch.at(name);

        fs::write(&path, bytes).unwrap();
        opened_as(&path, &mimes)
    };

    for (name, bytes) in [
        ("setup.exe", &b"MZ\x90\0"[..]),
        ("tool.jar", b"PK\x03\x04"),
        ("Fancy.AppImage", b"\x7fELF\x02\x01\x01\0"),
        ("bare", b"\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0\x02\0\x3e\0"),
    ] {
        assert_eq!(opened(name, bytes), None, "{name}");
    }

    for name in ["run.sh", "run.py", "start.desktop"] {
        assert_eq!(
            opened(name, b"#!/bin/sh\necho hello\n").as_deref(),
            Some("text/plain"),
            "{name}"
        );
    }

    assert!(opened("notes.txt", b"hello").is_some());
}

#[test]
fn what_is_opened_from_inside_cannot_be_run() {
    let scratch = Scratch::new("no-right");
    let script = scratch.at("run.sh");

    fs::write(&script, "echo hello").unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();

    without_the_right_to_run(&script).unwrap();

    assert_eq!(
        fs::metadata(&script).unwrap().permissions().mode() & 0o777,
        0o644
    );
}

#[test]
fn the_private_folder_is_new_and_for_its_owner_alone() {
    let scratch = Scratch::new("private");
    let elsewhere = scratch.at("elsewhere");
    let taken = scratch.at(&format!("vde-archive-{}", std::process::id()));

    fs::create_dir(&elsewhere).unwrap();
    fs::set_permissions(&elsewhere, fs::Permissions::from_mode(0o755)).unwrap();
    symlink(&elsewhere, &taken).unwrap();

    let held = private_folder_below(&scratch.at(".")).unwrap();
    let folder = &held.path;
    let about = fs::symlink_metadata(folder).unwrap();

    assert_ne!(folder.file_name(), taken.file_name());
    assert!(about.is_dir());
    assert_eq!(about.permissions().mode() & 0o777, 0o700);
    assert_eq!(
        fs::metadata(&elsewhere).unwrap().permissions().mode() & 0o777,
        0o755
    );
}

#[test]
fn what_is_unpacked_or_packed_takes_the_place_of_nothing() {
    let scratch = Scratch::new("nothing-over");
    let from = scratch.at("from");
    let into = scratch.at("into");

    fs::write(&from, "new").unwrap();
    fs::create_dir(&into).unwrap();
    symlink("nowhere", into.join("map.txt")).unwrap();

    let to = move_to_free(&from, &into, OsStr::new("map.txt")).unwrap();

    assert_eq!(to, into.join("map (2).txt"));
    assert!(
        fs::symlink_metadata(into.join("map.txt"))
            .unwrap()
            .is_symlink()
    );
}

#[test]
fn a_preview_that_is_no_longer_wanted_is_stopped() {
    let scratch = Scratch::new("preview-stop");
    let archive = packed(&scratch);
    let (mut app, mut desk) = looked_into(&archive);
    let stop_of = |app: &ArchiveApp| app.shown().preview_stop.as_ref().map(|stop| stop.shared());

    app.update(Message::Picked(Pick::Only(0)), &mut desk);
    app.update(Message::ShowPreview, &mut desk);

    let first = stop_of(&app).unwrap();

    app.update(Message::Picked(Pick::Only(1)), &mut desk);

    let second = stop_of(&app).unwrap();

    assert!(first.load(Ordering::Relaxed));
    assert!(!second.load(Ordering::Relaxed));

    app.update(Message::ClosePreview, &mut desk);

    assert!(second.load(Ordering::Relaxed));
}

#[test]
fn the_page_is_drawn_from_the_listing_itself_and_no_copy_of_it() {
    let scratch = Scratch::new("no-copy");
    let archive = packed(&scratch);
    let (app, _desk) = looked_into(&archive);
    let _page = app.view();

    assert!(Arc::strong_count(&app.shown().tree.nodes) > 1);
    assert!(Rc::strong_count(&app.shown().tree.shown) > 1);
}

#[test]
fn what_was_left_out_of_an_unpacking_is_said() {
    let scratch = Scratch::new("left-out");
    let folder = scratch.at("box");

    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("keep.txt"), "keep").unwrap();
    symlink("../../outside", folder.join("away")).unwrap();

    let archive = scratch.at("box.tar.gz");

    pack_with(
        &[folder],
        &archive,
        &Packing {
            format: Format::TarGzip,
            ..Packing::default()
        },
    )
    .unwrap();

    let (mut app, mut desk) = looked_into(&archive);

    app.update(Message::Extract(Where::Here, false), &mut desk);
    pump_until(&mut app, &mut desk, is_read);

    assert!(matches!(
        app.shown().ended,
        Some(Ended::Extracted { left_out: 1, .. })
    ));
}

#[test]
fn a_locked_archive_that_was_changed_is_not_asked_for_its_password_again() {
    let scratch = Scratch::new("still-open");
    let file = scratch.written("a.txt", "a");
    let archive = scratch.at("a.7z");
    let secret = Secret::of("pass");

    pack_with(
        &[file],
        &archive,
        &Packing {
            format: Format::SevenZip,
            password: Some(&secret),
            ..Packing::default()
        },
    )
    .unwrap();

    let mut app = ArchiveApp::new(Launch::Open(archive));
    let mut desk = Desk::default();

    app.bin = Bin::at(scratch.at("Trash"));
    app.begin(&mut desk);
    pump_until(&mut app, &mut desk, is_read);
    app.update(Message::PasswordTyped(secret), &mut desk);
    app.update(Message::Unlock, &mut desk);
    pump_until(&mut app, &mut desk, is_read);
    app.dialog = Some(ActiveDialog::NewFolder("new".to_owned()));
    app.update(Message::ConfirmNewFolder, &mut desk);
    pump_until(&mut app, &mut desk, is_read);

    assert!(app.shown().locked.is_none());
    assert_eq!(app.shown().tree.nodes.len(), 2);
    assert!(app.shown().password.is_some());
}

#[test]
fn what_is_unpacked_for_now_is_gone_where_the_window_closes_meanwhile() {
    let scratch = Scratch::new("closes");
    let archive = packed(&scratch);
    let base = scratch.at("base");
    let entries = [PathBuf::from("box/keep.txt")];

    fs::create_dir(&base).unwrap();

    let session = Session::new();
    let unpacked = |begun: &dyn Fn(&Path)| {
        session.unpacked(&base, (&archive, entries.as_slice()), None, begun)
    };
    let first = unpacked(&|_| {}).unwrap();

    assert_eq!(fs::read_to_string(&first[0]).unwrap(), "keep");

    let (tells, told) = channel();

    thread::scope(|scope| {
        let unpacks = scope.spawn(|| {
            unpacked(&|_| {
                tells.send(()).unwrap();

                while !session.is_stopped() {
                    thread::yield_now();
                }
            })
        });

        told.recv().unwrap();
        session.ends();

        assert!(unpacks.join().unwrap().is_err());
    });

    assert!(unpacked(&|_| {}).is_err());
    assert_eq!(fs::read_dir(&base).unwrap().count(), 0);
}

#[test]
fn what_a_killed_program_unpacked_is_cleared_and_what_another_one_holds_is_not() {
    let scratch = Scratch::new("killed");
    let base = scratch.at("base");
    let elsewhere = scratch.at("elsewhere");
    let left = base.join("vde-archive-4194305-1");

    fs::create_dir_all(left.join("item-1")).unwrap();
    fs::create_dir_all(base.join("vde-archive-notes")).unwrap();
    fs::create_dir_all(&elsewhere).unwrap();
    fs::write(left.join("item-1/letter.txt"), "left").unwrap();
    fs::write(elsewhere.join("kept.txt"), "kept").unwrap();
    symlink(&elsewhere, base.join("vde-archive-7")).unwrap();

    let held = private_folder_below(&base).unwrap();

    clear_what_was_left_in(&base);

    assert!(!left.exists());
    assert!(held.path.exists());
    assert!(base.join("vde-archive-notes").exists());
    assert!(elsewhere.join("kept.txt").exists());

    let path = held.path.clone();

    drop(held);
    clear_what_was_left_in(&base);

    assert!(!path.exists());
}

#[test]
fn what_was_chosen_while_compressing_is_done_by_the_archive_app_too() {
    let scratch = Scratch::new("compressed");
    let folder = scratch.at("box");

    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("keep.txt"), "keep").unwrap();
    fs::write(folder.join("leave.tmp"), "leave").unwrap();

    let order = Order {
        paths: vec![folder.clone()],
        into: scratch.at(""),
        name: "box.zip".into(),
        how: How {
            skips: Skips {
                named: vec!["*.tmp".to_owned()],
                ..Skips::default()
            },
            ..How::of(Format::Zip)
        },
    };

    let outcome = run_pack(&order, &Bin::of_the_person(), &Unwatched);
    let WorkOutcome::Packed { archive, size, .. } = outcome else {
        panic!("{outcome:?}");
    };

    let names: Vec<PathBuf> = list(&archive, &Reading::default())
        .unwrap()
        .into_iter()
        .map(|listed| listed.name)
        .collect();

    assert_eq!(archive, scratch.at("box.zip"));
    assert!(size > 0);
    assert!(names.iter().any(|name| name.ends_with("keep.txt")));
    assert!(!names.iter().any(|name| name.ends_with("leave.tmp")));
}
