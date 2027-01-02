mod common;

use std::{
    ffi::OsString,
    fs::{self, File},
    os::unix::{
        ffi::OsStringExt,
        fs::{FileExt, MetadataExt, PermissionsExt, symlink},
        net::UnixListener,
    },
    path::Path,
    sync::Arc,
};

use common::{Scratch, all, in_memory, is_whole, made, noise, sets_times};
use rustix::{
    fs::{CWD, FileType, Mode, XattrFlags, fgetxattr, fsetxattr, lgetxattr, mknodat},
    io::Errno,
};
use vde_core::Secret;
use vde_keeping::{
    DiskStep, Error, Lack, LocalStore, OverwritePolicy, RecoveryKey, Repository, RestoreOptions,
    RestoreSkipReason, SkipReason, Store,
};

fn access_list() -> Vec<u8> {
    const ENTRIES: [(u16, u16, u32); 5] = [
        (0x01, 6, u32::MAX),
        (0x02, 4, 12345),
        (0x04, 4, u32::MAX),
        (0x10, 4, u32::MAX),
        (0x20, 0, u32::MAX),
    ];

    let mut bytes = 2_u32.to_le_bytes().to_vec();

    for (tag, permissions, id) in ENTRIES {
        bytes.extend(tag.to_le_bytes());
        bytes.extend(permissions.to_le_bytes());
        bytes.extend(id.to_le_bytes());
    }

    bytes
}

fn overwriting(overwrite: OverwritePolicy) -> RestoreOptions {
    RestoreOptions {
        overwrite,
        ..RestoreOptions::default()
    }
}

#[test]
fn odd_trees_come_back_identical_to_the_last_byte_attribute_and_nanosecond() {
    let scratch = Scratch::new("odd_trees");
    let (src, dst) = (scratch.src(), scratch.at("dst"));
    let odd_name = OsString::from_vec(b"non\xffutf8\xfe.dat".to_vec());
    let odd_target = OsString::from_vec(b"../non\xfftarget".to_vec());

    fs::create_dir(src.join("sub")).unwrap();
    fs::create_dir(src.join("closed")).unwrap();
    fs::write(src.join("empty"), b"").unwrap();
    fs::write(src.join("hello"), b"hello backup world!\n".repeat(400)).unwrap();
    fs::write(src.join(&odd_name), b"raw").unwrap();
    fs::write(src.join("hard"), b"shared inode payload").unwrap();
    fs::hard_link(src.join("hard"), src.join("closed/hard")).unwrap();
    symlink(&odd_target, src.join("sub/dangling")).unwrap();
    fs::write(src.join("large"), noise(1, 5_000_137)).unwrap();
    fs::set_permissions(src.join("hello"), fs::Permissions::from_mode(0o640)).unwrap();
    fs::set_permissions(src.join("closed"), fs::Permissions::from_mode(0o500)).unwrap();
    mknodat(
        CWD,
        src.join("pipe"),
        FileType::Fifo,
        Mode::from_raw_mode(0o620),
        0,
    )
    .unwrap();

    let _listener = UnixListener::bind(src.join("socket")).unwrap();
    let hello = File::open(src.join("hello")).unwrap();

    fsetxattr(
        &hello,
        "user.vde_test",
        b"value-\x00\xff",
        XattrFlags::empty(),
    )
    .unwrap();

    let has_access_lists = fsetxattr(
        &hello,
        "system.posix_acl_access",
        &access_list(),
        XattrFlags::empty(),
    )
    .is_ok();
    let sparse = File::create(src.join("sparse")).unwrap();

    sparse.set_len(4 << 20).unwrap();
    sparse.write_all_at(b"HEAD", 0).unwrap();
    sparse.write_all_at(&[0xab; 8192], 2 << 20).unwrap();
    drop(sparse);

    for (name, nanoseconds) in [
        ("empty", 987_654_321),
        ("hello", 444_555_666),
        ("sub/dangling", 888_999_111),
        ("pipe", 1),
        ("sub", 404_505_606),
    ] {
        sets_times(
            &src.join(name),
            (1_700_000_000, 123_456_789),
            (-5, nanoseconds),
        );
    }

    let (repository, recovery) = made(LocalStore::create(scratch.at("store")).unwrap());
    let kept = repository.backup(&src, &all()).unwrap();

    assert_eq!(kept.skipped.len(), 1);
    assert_eq!(kept.skipped[0].reason, SkipReason::Socket);

    is_whole(&repository);

    let recovery = RecoveryKey::parse(&recovery.printable()).unwrap();
    let opened = Repository::open_with_recovery_key(
        LocalStore::open(scratch.at("store")).unwrap(),
        &recovery,
    )
    .unwrap();
    let report = opened
        .restore_tree(kept.snapshot_id, &dst, &RestoreOptions::default())
        .unwrap();

    assert!(report.is_whole());
    assert!(report.lacking.is_empty(), "{:?}", report.lacking);
    assert_eq!(
        (
            report.hardlinks_restored,
            report.symlinks_restored,
            report.special_restored
        ),
        (1, 1, 1)
    );

    for name in [
        Path::new("empty"),
        Path::new("hello"),
        Path::new("large"),
        Path::new("hard"),
        Path::new("sparse"),
        Path::new(&odd_name),
    ] {
        assert_eq!(
            fs::read(src.join(name)).unwrap(),
            fs::read(dst.join(name)).unwrap()
        );
    }

    for name in [
        "",
        "empty",
        "hello",
        "large",
        "hard",
        "closed",
        "closed/hard",
        "sub",
        "sub/dangling",
        "pipe",
        "sparse",
    ] {
        let about = |root: &Path| {
            let about = fs::symlink_metadata(root.join(name)).unwrap();
            let nlink = (!about.is_dir()).then_some(about.nlink());

            (
                about.mode(),
                about.mtime(),
                about.mtime_nsec(),
                about.uid(),
                about.gid(),
                nlink,
            )
        };

        assert_eq!(about(&src), about(&dst), "{name}");
    }

    let inode = |name: &str| fs::symlink_metadata(dst.join(name)).unwrap().ino();

    assert_eq!(inode("hard"), inode("closed/hard"));
    assert_eq!(
        fs::read_link(dst.join("sub/dangling")).unwrap(),
        odd_target.as_os_str()
    );
    assert!(!dst.join("socket").exists());
    assert!(fs::metadata(dst.join("sparse")).unwrap().blocks() * 512 < 1 << 20);

    let back = File::open(dst.join("hello")).unwrap();
    let attribute = |name: &str| {
        let mut value = vec![0; 256];

        let length = fgetxattr(&back, name, &mut value).unwrap();

        value.truncate(length);
        value
    };

    assert_eq!(attribute("user.vde_test"), b"value-\x00\xff");

    if has_access_lists {
        assert_eq!(attribute("system.posix_acl_access"), access_list());
    }

    let across_a_hole =
        opened.read_file_range(kept.snapshot_id, Path::new("sparse"), (2 << 20) - 16, 40);

    assert_eq!(
        across_a_hole.unwrap(),
        [&[0; 16][..], &[0xab; 24][..]].concat()
    );
}

#[test]
fn one_file_comes_back_as_the_person_says_what_is_there_may_be() {
    let scratch = Scratch::new("one_file");
    let (repository, _) = in_memory();
    let there = scratch.at("there/file");

    fs::write(scratch.at("src/a"), noise(1, 400_000)).unwrap();

    let kept = repository.backup(&scratch.src(), &all()).unwrap();
    let restores = |overwrite| {
        repository.restore_file(
            kept.snapshot_id,
            Path::new("a"),
            &there,
            &overwriting(overwrite),
        )
    };

    restores(OverwritePolicy::Refuse).unwrap();

    assert_eq!(fs::read(&there).unwrap(), noise(1, 400_000));
    assert!(matches!(
        restores(OverwritePolicy::Refuse),
        Err(Error::TargetExists { .. })
    ));

    fs::write(&there, b"mine").unwrap();

    let skipped = restores(OverwritePolicy::SkipExisting).unwrap().skipped;

    assert_eq!(skipped[0].reason, RestoreSkipReason::AlreadyExists);
    assert_eq!(fs::read(&there).unwrap(), b"mine");

    restores(OverwritePolicy::Overwrite).unwrap();

    assert_eq!(fs::read(&there).unwrap(), noise(1, 400_000));
    assert_eq!(fs::read_dir(scratch.at("there")).unwrap().count(), 1);
}

#[test]
fn a_restore_that_may_write_nothing_over_writes_nothing_at_all() {
    let scratch = Scratch::new("refused");
    let (repository, _) = in_memory();

    fs::write(scratch.at("src/a"), b"a").unwrap();
    fs::write(scratch.at("src/z"), b"z").unwrap();

    let kept = repository.backup(&scratch.src(), &all()).unwrap();

    fs::create_dir(scratch.at("back")).unwrap();
    symlink("nowhere", scratch.at("back/z")).unwrap();

    let refused = repository.restore_tree(
        kept.snapshot_id,
        &scratch.at("back"),
        &RestoreOptions::default(),
    );

    assert!(matches!(refused, Err(Error::TargetExists { .. })));
    assert!(!scratch.at("back/a").exists());
}

#[test]
fn a_restore_gone_on_with_fills_folders_that_are_there() {
    let scratch = Scratch::new("gone_on_with");
    let (repository, _) = in_memory();

    fs::create_dir(scratch.at("src/d")).unwrap();
    fs::write(scratch.at("src/d/a"), b"a").unwrap();
    fs::write(scratch.at("src/d/b"), b"b").unwrap();

    let kept = repository.backup(&scratch.src(), &all()).unwrap();

    fs::create_dir_all(scratch.at("back/d")).unwrap();
    fs::set_permissions(scratch.at("back/d"), fs::Permissions::from_mode(0o711)).unwrap();
    fs::write(scratch.at("back/d/a"), b"mine").unwrap();
    repository
        .restore_tree(
            kept.snapshot_id,
            &scratch.at("back"),
            &overwriting(OverwritePolicy::SkipExisting),
        )
        .unwrap();

    assert_eq!(fs::read(scratch.at("back/d/a")).unwrap(), b"mine");
    assert_eq!(fs::read(scratch.at("back/d/b")).unwrap(), b"b");
    assert_eq!(
        fs::metadata(scratch.at("back/d")).unwrap().mode() & 0o777,
        0o711
    );
}

#[test]
fn the_folder_itself_comes_back_as_closed_as_it_was() {
    let scratch = Scratch::new("closed");
    let (repository, _) = in_memory();

    fs::set_permissions(scratch.src(), fs::Permissions::from_mode(0o700)).unwrap();

    let kept = repository.backup(&scratch.src(), &all()).unwrap();

    repository
        .restore_tree(
            kept.snapshot_id,
            &scratch.at("back"),
            &RestoreOptions::default(),
        )
        .unwrap();

    assert_eq!(
        fs::metadata(scratch.at("back")).unwrap().mode() & 0o7777,
        0o700
    );
}

#[test]
fn a_link_standing_where_a_folder_goes_is_never_followed() {
    let scratch = Scratch::new("followed");
    let (repository, _) = in_memory();

    fs::create_dir(scratch.at("src/d")).unwrap();
    fs::write(scratch.at("src/d/a"), b"a").unwrap();
    fs::write(scratch.at("src/f"), b"from the backup").unwrap();

    let kept = repository.backup(&scratch.src(), &all()).unwrap();

    for overwrite in [OverwritePolicy::SkipExisting, OverwritePolicy::Overwrite] {
        let (outside, back) = (scratch.at("outside"), scratch.at("back"));
        let _ = fs::remove_dir_all(&outside);
        let _ = fs::remove_dir_all(&back);

        fs::create_dir(&outside).unwrap();
        fs::create_dir(&back).unwrap();
        fs::write(outside.join("f"), b"somebody else's").unwrap();
        symlink(&outside, back.join("d")).unwrap();
        symlink(outside.join("f"), back.join("f")).unwrap();

        repository
            .restore_tree(kept.snapshot_id, &back, &overwriting(overwrite))
            .unwrap();

        assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);
        assert_eq!(fs::read(outside.join("f")).unwrap(), b"somebody else's");
        assert_eq!(
            fs::read(back.join("f")).unwrap() == b"from the backup",
            overwrite == OverwritePolicy::Overwrite
        );
        assert_eq!(
            fs::symlink_metadata(back.join("d")).unwrap().is_dir(),
            overwrite == OverwritePolicy::Overwrite
        );
    }
}

#[test]
fn what_lets_a_program_act_as_another_person_comes_back_only_when_asked_for() {
    let scratch = Scratch::new("privileges");
    let (repository, _) = in_memory();

    fs::write(scratch.at("src/tool"), b"#!").unwrap();
    fs::set_permissions(scratch.at("src/tool"), fs::Permissions::from_mode(0o4755)).unwrap();

    let kept = repository.backup(&scratch.src(), &all()).unwrap();

    for (restore_privileges, mode) in [(false, 0o755), (true, 0o4755)] {
        let back = scratch.at(&format!("back-{restore_privileges}"));
        let report = repository
            .restore_tree(
                kept.snapshot_id,
                &back,
                &RestoreOptions {
                    restore_privileges,
                    ..RestoreOptions::default()
                },
            )
            .unwrap();

        assert_eq!(
            fs::metadata(back.join("tool")).unwrap().mode() & 0o7777,
            mode
        );
        assert_eq!(
            report
                .lacking
                .iter()
                .any(|lacking| lacking.lack == Lack::Privileges),
            !restore_privileges
        );
    }
}

#[test]
fn access_lists_of_the_folder_restored_into_do_not_stick_to_what_comes_back() {
    let scratch = Scratch::new("access_lists");
    let (repository, _) = in_memory();

    fs::write(scratch.at("src/a"), b"private").unwrap();
    fs::set_permissions(scratch.at("src/a"), fs::Permissions::from_mode(0o600)).unwrap();

    let kept = repository.backup(&scratch.src(), &all()).unwrap();

    fs::create_dir(scratch.at("back")).unwrap();

    let inherited = fsetxattr(
        File::open(scratch.at("back")).unwrap(),
        "system.posix_acl_default",
        &access_list(),
        XattrFlags::empty(),
    );

    if inherited == Err(Errno::NOTSUP) {
        return;
    }

    repository
        .restore_tree(
            kept.snapshot_id,
            &scratch.at("back"),
            &RestoreOptions::default(),
        )
        .unwrap();

    assert_eq!(
        lgetxattr(
            scratch.at("back/a"),
            "system.posix_acl_access",
            &mut [0; 256]
        ),
        Err(Errno::NODATA)
    );
    assert_eq!(
        fs::metadata(scratch.at("back/a")).unwrap().mode() & 0o777,
        0o600
    );
}

#[test]
fn part_of_a_backup_comes_back_by_itself() {
    let scratch = Scratch::new("part");
    let (repository, _) = in_memory();

    fs::create_dir_all(scratch.at("src/d/e")).unwrap();
    fs::write(scratch.at("src/d/e/a"), b"a").unwrap();
    fs::write(scratch.at("src/other"), b"o").unwrap();

    let kept = repository.backup(&scratch.src(), &all()).unwrap();
    let restores = |path: &str| {
        repository.restore_tree(
            kept.snapshot_id,
            &scratch.at("back"),
            &RestoreOptions {
                subpath: Some(path.into()),
                ..RestoreOptions::default()
            },
        )
    };

    assert!(matches!(restores("../d"), Err(Error::PathEscape)));
    assert!(matches!(
        restores("other"),
        Err(Error::NotADirectory { .. })
    ));
    assert!(matches!(restores("none"), Err(Error::EntryNotFound { .. })));
    assert!(!scratch.at("back").exists());

    restores("d").unwrap();

    assert_eq!(fs::read(scratch.at("back/e/a")).unwrap(), b"a");
    assert!(!scratch.at("back/other").exists());
}

#[test]
fn a_store_that_goes_away_in_the_middle_stops_the_restore_and_leaves_no_half_file() {
    let scratch = Scratch::new("goes_away");
    let (repository, _) = made(LocalStore::create(scratch.at("store")).unwrap());

    fs::write(scratch.at("src/a"), noise(1, 20_000_000)).unwrap();

    let kept = repository.backup(&scratch.src(), &all()).unwrap();
    let packs = repository.store().list("packs/").unwrap();

    assert!(packs.len() > 1);

    for (turn, pack) in packs.iter().enumerate() {
        let pack = scratch.at("store").join(pack.path.as_str());
        let back = scratch.at(&format!("back-{turn}"));
        let opens = |mode| fs::set_permissions(&pack, fs::Permissions::from_mode(mode)).unwrap();

        opens(0o000);

        let failed = repository.restore_tree(kept.snapshot_id, &back, &RestoreOptions::default());

        opens(0o600);

        let left = fs::read_dir(&back).into_iter().flatten().next();

        assert!(matches!(failed, Err(Error::StoreIo { .. })));
        assert!(left.is_none(), "{left:?}");
    }
}

#[test]
fn steps_of_the_disk_are_only_heard_by_who_asks() {
    let scratch = Scratch::new("heard");
    let store = LocalStore::create(scratch.at("store"))
        .unwrap()
        .with_hook(Arc::new(|step, _| {
            if step == DiskStep::Unlink {
                Err(Errno::PERM.into())
            } else {
                Ok(())
            }
        }));
    let path = vde_keeping::ObjectPath::parse("packs/ab/one").unwrap();

    store.put(&path, b"x").unwrap();

    assert!(store.delete(&path).is_err());
    assert!(store.holds(&path).unwrap());
}

#[test]
fn a_store_made_by_the_first_version_still_opens_and_comes_back() {
    let scratch = Scratch::new("first_version");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let recovery = fs::read_to_string(fixtures.join("v1_recovery_key.txt")).unwrap();

    copies(&fixtures.join("v1_store"), &scratch.at("v1_store"));

    let store = || LocalStore::open(scratch.at("v1_store")).unwrap();
    let by_password =
        Repository::open_with_password(store(), &Secret::of("vde-keeping-v1-fixture")).unwrap();
    let by_recovery_key =
        Repository::open_with_recovery_key(store(), &RecoveryKey::parse(&recovery).unwrap())
            .unwrap();
    let snapshots = by_recovery_key.list_snapshots().unwrap();
    let [(id, snapshot)] = snapshots.as_slice() else {
        panic!("one backup was kept");
    };

    is_whole(&by_password);

    assert_eq!(snapshot.hostname, b"fixture-host");
    assert_eq!(snapshot.root, b"/fixture");

    let report = by_password
        .restore_tree(*id, &scratch.at("back"), &RestoreOptions::default())
        .unwrap();

    assert!(report.is_whole());
    assert_eq!(
        fs::read(scratch.at("back/readme.txt")).unwrap(),
        b"VDE keeping v1 format compatibility fixture.\n"
    );
    assert_eq!(
        fs::read(scratch.at("back/nested/data.bin")).unwrap(),
        [0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0xff]
    );
    assert_eq!(
        fs::read_link(scratch.at("back/link.txt")).unwrap(),
        Path::new("readme.txt")
    );
}

fn copies(from: &Path, to: &Path) {
    fs::create_dir(to).unwrap();

    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let to = to.join(entry.file_name());

        if entry.file_type().unwrap().is_dir() {
            copies(&entry.path(), &to);
        } else {
            fs::copy(entry.path(), to).unwrap();
        }
    }
}
