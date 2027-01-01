use std::{
    fs::{self, File},
    io::{Seek, SeekFrom, Write},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};

use vde_core::Secret;
use zip::ZipArchive;

use super::{InZip, everything_below, file_in_tar, gzipped, in_tar, link_in_tar, tar_of, zip_of};
use crate::{
    Change, Error, Format, Level, Packing, Reading, Unwatched, edit, list, pack_with,
    scratch::Scratch,
    tar::{Kept, Special, TarReader, TarSort},
    unpack,
};

fn packed(scratch: &Scratch, name: &str, format: Format, password: Option<&Secret>) -> PathBuf {
    let source = scratch.written("first.txt", b"first");
    let archive = scratch.at(name);

    pack_with(
        &[source],
        &archive,
        &Packing {
            format,
            level: Level::Fast,
            password,
            owner: None,
            watching: &Unwatched,
        },
    )
    .unwrap();
    archive
}

fn changed(
    scratch: &Scratch,
    archive: &Path,
    changes: &[Change],
    password: Option<&Secret>,
) -> Result<PathBuf, Error> {
    let to = scratch.at("changed");
    let reading = Reading {
        password,
        ..Reading::default()
    };

    let _ = fs::remove_file(&to);

    edit(archive, &to, changes, &reading, Level::Fast)?;
    Ok(to)
}

fn unpacked(scratch: &Scratch, archive: &Path) -> PathBuf {
    let out = scratch.at("unpacked");

    let _ = fs::remove_dir_all(&out);

    unpack(archive, &out, &Reading::default()).unwrap();
    out
}

fn adding(path: PathBuf) -> [Change; 1] {
    [Change::Add {
        sources: vec![path],
        into: PathBuf::new(),
    }]
}

#[test]
fn a_file_added_to_a_locked_zip_is_locked_with_the_password_it_already_has() {
    let scratch = Scratch::new("add-locked");
    let secret = Secret::of("right");

    let archive = packed(&scratch, "a.zip", Format::Zip, Some(&secret));
    let more = scratch.written("more.txt", b"more");

    let without = changed(&scratch, &archive, &adding(more.clone()), None);

    assert!(
        matches!(without, Err(Error::NeedsPassword { .. })),
        "{without:?}"
    );
    assert!(!scratch.at("changed").exists());

    let wrong = changed(
        &scratch,
        &archive,
        &adding(more.clone()),
        Some(&Secret::of("wrong")),
    );

    assert!(
        matches!(wrong, Err(Error::WrongPassword { .. })),
        "{wrong:?}"
    );
    assert!(!scratch.at("changed").exists());

    let right = changed(&scratch, &archive, &adding(more), Some(&secret)).unwrap();

    assert!(
        list(&right, &Reading::default())
            .unwrap()
            .iter()
            .all(|entry| entry.is_locked)
    );
}

#[test]
fn a_zip_that_was_not_locked_stays_so_when_a_password_is_still_at_hand() {
    let scratch = Scratch::new("add-unlocked");
    let archive = packed(&scratch, "a.zip", Format::Zip, None);
    let more = scratch.written("more.txt", b"more");

    let to = changed(&scratch, &archive, &adding(more), Some(&Secret::of("old"))).unwrap();

    assert!(
        list(&to, &Reading::default())
            .unwrap()
            .iter()
            .all(|entry| !entry.is_locked)
    );
}

#[test]
fn a_new_name_that_would_leave_the_folder_is_never_written_into_an_archive() {
    let scratch = Scratch::new("edit-unsafe");

    for format in Format::ALL {
        let archive = packed(&scratch, &format!("a{}", format.ending()), format, None);

        for change in [
            Change::NewFolder(PathBuf::from("..")),
            Change::NewFolder(PathBuf::from("a/../..")),
            Change::Rename {
                from: PathBuf::from("first.txt"),
                to: PathBuf::from("/etc/passwd"),
            },
            Change::Rename {
                from: PathBuf::from("first.txt"),
                to: PathBuf::from("."),
            },
        ] {
            let result = changed(&scratch, &archive, std::slice::from_ref(&change), None);

            assert!(
                matches!(result, Err(Error::UnsafeName { .. })),
                "{format:?} {change:?} {result:?}"
            );
            assert!(!scratch.at("changed").exists());
        }
    }
}

#[test]
fn a_name_that_is_taken_is_not_given_to_something_else() {
    let scratch = Scratch::new("edit-taken");

    for format in Format::ALL {
        let archive = packed(&scratch, &format!("a{}", format.ending()), format, None);
        let second = scratch.written("second.txt", b"second");
        let both = scratch.at(&format!("both{}", format.ending()));

        edit(
            &archive,
            &both,
            &adding(second),
            &Reading::default(),
            Level::Fast,
        )
        .unwrap();

        for change in [
            Change::Rename {
                from: PathBuf::from("second.txt"),
                to: PathBuf::from("first.txt"),
            },
            Change::NewFolder(PathBuf::from("first.txt")),
        ] {
            let result = changed(&scratch, &both, std::slice::from_ref(&change), None);

            assert!(
                matches!(result, Err(Error::NameTaken { .. })),
                "{format:?} {change:?} {result:?}"
            );
            assert!(!scratch.at("changed").exists());
        }
    }
}

#[test]
fn a_file_added_where_a_folder_is_only_implied_by_its_files_gets_another_name() {
    let scratch = Scratch::new("edit-implied");
    let tar = scratch.written("a.tar", &tar_of(&[file_in_tar("inner/a", "a")]));
    let zip = scratch.written("a.zip", &zip_of(&[InZip::stored(b"inner/a", b"a")]));
    let file = scratch.written("inner", b"a file of that name");

    for archive in [tar, zip] {
        let to = changed(&scratch, &archive, &adding(file.clone()), None).unwrap();
        let out = unpacked(&scratch, &to);

        assert_eq!(
            fs::read_to_string(out.join("inner (2)")).unwrap(),
            "a file of that name"
        );
    }
}

#[test]
fn what_is_no_file_but_carries_data_does_not_break_the_tar_it_is_written_into() {
    let scratch = Scratch::new("edit-data");
    let archive = scratch.written(
        "a.tar",
        &tar_of(&[
            in_tar(b"dumped/", TarSort::Folder, b"", &[b'Y'; 700]),
            file_in_tar("after", "still here"),
        ]),
    );

    let to = changed(&scratch, &archive, &[], None).unwrap();
    let out = unpacked(&scratch, &to);

    assert_eq!(fs::read_to_string(out.join("after")).unwrap(), "still here");
}

#[test]
fn a_hard_link_keeps_its_file_when_that_is_renamed_or_removed() {
    let scratch = Scratch::new("edit-hard");
    let archive = scratch.written(
        "a.tar",
        &tar_of(&[
            file_in_tar("real", "shared words"),
            in_tar(b"also", TarSort::HardLink, b"real", b""),
            in_tar(b"third", TarSort::HardLink, b"real", b""),
        ]),
    );
    let renamed = [Change::Rename {
        from: PathBuf::from("real"),
        to: PathBuf::from("moved"),
    }];
    let removed = [Change::Remove(vec![PathBuf::from("real")])];

    for (changes, names) in [
        (&renamed[..], &["moved", "also", "third"][..]),
        (&removed[..], &["also", "third"][..]),
    ] {
        let to = changed(&scratch, &archive, changes, None).unwrap();
        let out = unpacked(&scratch, &to);
        let found = everything_below(&out);

        assert_eq!(found.len(), names.len(), "{found:?}");

        for name in names {
            assert_eq!(
                fs::read_to_string(out.join(name)).unwrap(),
                "shared words",
                "{changes:?}"
            );
        }
    }
}

#[test]
fn a_file_with_holes_keeps_them_when_its_tar_is_changed() {
    const REAL: u64 = 64 << 20;

    let scratch = Scratch::new("edit-sparse");
    let source = scratch.at("holes.bin");
    let mut file = File::create(&source).unwrap();

    file.write_all(b"start").unwrap();
    file.seek(SeekFrom::Start(REAL / 2)).unwrap();
    file.write_all(b"middle").unwrap();
    file.set_len(REAL).unwrap();
    drop(file);

    for format in ["--format=posix", "--format=gnu"] {
        holes_live_through_a_change(&scratch, &source, format, REAL);
    }
}

fn holes_live_through_a_change(scratch: &Scratch, source: &Path, format: &str, real: u64) {
    let archive = scratch.at("a.tar");
    let made = std::process::Command::new("tar")
        .args(["--sparse", format, "-cf"])
        .arg(&archive)
        .arg("-C")
        .arg(scratch.at("."))
        .arg("holes.bin")
        .status()
        .unwrap();

    assert!(made.success());

    let more = scratch.written("more.txt", b"more");
    let to = changed(scratch, &archive, &adding(more), None).unwrap();

    assert!(
        fs::metadata(&to).unwrap().len() < 1 << 20,
        "the holes were written out: {}",
        fs::metadata(&to).unwrap().len()
    );

    let out = unpacked(scratch, &to);
    let about = fs::metadata(out.join("holes.bin")).unwrap();

    assert_eq!(about.len(), real);
    assert!(about.blocks() * 512 < real / 2);
    assert_eq!(
        fs::read(out.join("holes.bin")).unwrap(),
        fs::read(source).unwrap()
    );
    assert_eq!(fs::read_to_string(out.join("more.txt")).unwrap(), "more");

    let listed = std::process::Command::new("tar")
        .arg("-tf")
        .arg(&to)
        .output()
        .unwrap();

    assert_eq!(
        String::from_utf8_lossy(&listed.stdout),
        "holes.bin\nmore.txt\n"
    );
}

#[test]
fn a_changed_archive_has_the_rights_of_the_one_it_takes_the_place_of() {
    let scratch = Scratch::new("edit-rights");

    for format in Format::ALL {
        let archive = packed(&scratch, &format!("a{}", format.ending()), format, None);

        for mode in [0o600, 0o664] {
            fs::set_permissions(&archive, fs::Permissions::from_mode(mode)).unwrap();

            let to = changed(&scratch, &archive, &[], None).unwrap();

            assert_eq!(
                fs::metadata(&to).unwrap().permissions().mode() & 0o7777,
                mode,
                "{format:?}"
            );
        }
    }
}

#[test]
fn the_note_on_a_zip_is_kept_when_it_is_changed() {
    let scratch = Scratch::new("edit-comment");
    let mut bytes = zip_of(&[InZip::stored(b"a", b"a")]);
    let note = b"from the club";

    bytes.truncate(bytes.len() - 2);
    bytes.extend(u16::try_from(note.len()).unwrap().to_le_bytes());
    bytes.extend(note);

    let archive = scratch.written("a.zip", &bytes);
    let to = changed(&scratch, &archive, &[], None).unwrap();
    let zip = ZipArchive::new(File::open(to).unwrap()).unwrap();

    assert_eq!(zip.comment(), note);
}

#[test]
fn links_and_old_locks_live_through_a_change() {
    let scratch = Scratch::new("edit-live");
    let tar = scratch.written(
        "a.tar.gz",
        &gzipped(&tar_of(&[file_in_tar("a", "a"), link_in_tar("to-a", "a")])),
    );
    let folder = scratch.at("src");

    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("a"), "a").unwrap();
    std::os::unix::fs::symlink("a", folder.join("to-a")).unwrap();

    for format in [Format::Zip, Format::SevenZip] {
        let locked = scratch.at(&format!("locked{}", format.ending()));
        let secret = Secret::of("pass");

        pack_with(
            std::slice::from_ref(&folder),
            &locked,
            &Packing {
                format,
                password: Some(&secret),
                ..Packing::default()
            },
        )
        .unwrap();

        let to = changed(&scratch, &locked, &[], Some(&secret)).unwrap();
        let out = scratch.at("locked-out");

        let _ = fs::remove_dir_all(&out);

        unpack(
            &to,
            &out,
            &Reading {
                password: Some(&secret),
                ..Reading::default()
            },
        )
        .unwrap();

        assert_eq!(
            fs::read_link(out.join("src/to-a")).unwrap(),
            Path::new("a"),
            "{format:?}"
        );
    }

    let to = changed(&scratch, &tar, &[], None).unwrap();

    assert_eq!(
        fs::read_link(unpacked(&scratch, &to).join("to-a")).unwrap(),
        Path::new("a")
    );
}

#[test]
fn entries_locked_the_old_way_still_open_after_their_zip_is_changed() {
    let scratch = Scratch::new("edit-old-lock");

    scratch.written("old.txt", &b"locked the old way ".repeat(40));

    let archive = scratch.at("a.zip");
    let made = std::process::Command::new("zip")
        .current_dir(scratch.at("."))
        .args(["-q", "-P", "pass", "a.zip", "old.txt"])
        .status()
        .unwrap();

    assert!(made.success());

    let secret = Secret::of("pass");
    let more = scratch.written("more.txt", b"more");

    let to = changed(&scratch, &archive, &adding(more), Some(&secret)).unwrap();
    let out = scratch.at("out");

    unpack(
        &to,
        &out,
        &Reading {
            password: Some(&secret),
            ..Reading::default()
        },
    )
    .unwrap();

    assert_eq!(
        fs::read(out.join("old.txt")).unwrap(),
        fs::read(scratch.at("old.txt")).unwrap()
    );
    assert_eq!(fs::read_to_string(out.join("more.txt")).unwrap(), "more");
}

#[test]
fn an_edited_tar_keeps_whose_its_files_are_their_attributes_and_its_devices_and_pipes() {
    let scratch = Scratch::new("edit-tar-kept");
    let kept = |special| Kept {
        owner: 1234,
        group: 3_000_000,
        owner_name: b"somebody".to_vec(),
        group_name: b"a group whose name is longer than a header has room for".to_vec(),
        special,
        records: vec![
            (
                b"SCHILY.xattr.user.note".to_vec(),
                b"two\nlines = and \0 bytes".to_vec(),
            ),
            (b"SCHILY.fflags".to_vec(), b"nodump".to_vec()),
        ],
    };
    let device = |sort| {
        Some(Special {
            sort,
            major: 8,
            minor: 300,
        })
    };

    let entries = [
        ("file", TarSort::File, None),
        ("folder/", TarSort::Folder, None),
        ("link", TarSort::Link, None),
        ("character", TarSort::Device, device(b'3')),
        ("block", TarSort::Device, device(b'4')),
        ("pipe", TarSort::Device, device(b'6')),
    ]
    .map(|(name, sort, special)| {
        let data: &[u8] = if sort == TarSort::File { b"data" } else { b"" };
        let (mut entry, data) = in_tar(name.as_bytes(), sort, b"file", data);

        if sort != TarSort::Link {
            entry.link.clear();
        }

        entry.kept = kept(special);
        (entry, data)
    });
    let archive = scratch.written("whole.tar", &tar_of(&entries));
    let rename = Change::Rename {
        from: "file".into(),
        to: "renamed".into(),
    };

    let to = changed(&scratch, &archive, &[rename], None).unwrap();

    let mut tar = TarReader::new(File::open(&to).unwrap());
    let mut found = Vec::new();

    while let Some(entry) = tar.next_entry().unwrap() {
        found.push((entry.name, entry.sort, entry.kept));
    }

    let wanted: Vec<_> = entries
        .into_iter()
        .map(|(entry, _)| {
            let name = if entry.name == b"file" {
                b"renamed".to_vec()
            } else {
                entry.name
            };

            (name, entry.sort, entry.kept)
        })
        .collect();

    assert_eq!(found, wanted);

    let listed = std::process::Command::new("tar")
        .args(["--numeric-owner", "-tvf"])
        .arg(&to)
        .output()
        .unwrap();
    let listed = String::from_utf8_lossy(&listed.stdout);
    let told: Vec<_> = listed
        .lines()
        .map(|line| {
            let mut words = line.split_whitespace();

            let sort = words.next().and_then(|rights| rights.chars().next());

            (sort.unwrap(), words.next().unwrap(), words.next().unwrap())
        })
        .collect();

    assert_eq!(
        told[3..],
        [
            ('c', "1234/3000000", "8,300"),
            ('b', "1234/3000000", "8,300"),
            ('p', "1234/3000000", "0")
        ],
        "{listed}"
    );
}
