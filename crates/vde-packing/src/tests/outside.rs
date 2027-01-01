use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use vde_core::Secret;

use super::everything_below;
use crate::{
    Change, Error, Format, Level, Packing, Reading, Skips, edit, list, made_at, pack_with,
    scratch::Scratch, test, unpack,
};

const PASSWORD: &str = "open sesame";

type Held = BTreeMap<PathBuf, Vec<u8>>;

struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn bytes(&mut self, length: usize) -> Vec<u8> {
        (0..length).map(|_| (self.next() >> 24) as u8).collect()
    }
}

fn is_there(tool: &str) -> bool {
    Command::new(tool)
        .arg("--help")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

fn told_by(tool: &str, args: &[&str], path: &Path) -> Option<String> {
    if !is_there(tool) {
        return None;
    }

    let made = Command::new(tool)
        .args(args)
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let told = String::from_utf8_lossy(&made.stdout).into_owned();
    let complained = String::from_utf8_lossy(&made.stderr);

    assert!(
        made.status.success(),
        "{tool} {args:?} {}: {told}{complained}",
        path.display()
    );
    Some(told)
}

fn a_tree(scratch: &Scratch) -> PathBuf {
    let root = scratch.at("tree");
    let words = "All that is said twice is said shorter the second time. ".repeat(9000);

    fs::create_dir_all(root.join("deep/er")).unwrap();
    fs::write(root.join("words.txt"), &words).unwrap();
    fs::write(root.join("deep/noise.bin"), Dice(7).bytes(300_000)).unwrap();
    fs::write(root.join("deep/er/same.bin"), vec![b'='; 700_000]).unwrap();
    fs::write(root.join("deep/empty"), b"").unwrap();
    fs::write(root.join("deep/.hidden"), b"dot").unwrap();
    root
}

fn held_in(folder: &Path) -> Held {
    everything_below(folder)
        .into_keys()
        .filter(|name| folder.join(name).is_file())
        .map(|name| {
            let bytes = fs::read(folder.join(&name)).unwrap();

            (name, bytes)
        })
        .collect()
}

fn checked_by_others(archive: &Path, format: Format) {
    match format {
        Format::Zip => {
            told_by("unzip", &["-tqq"], archive);
            told_by("bsdtar", &["-tf"], archive);
        }

        Format::SevenZip => {
            told_by("7z", &["t"], archive);
            told_by("bsdtar", &["-tf"], archive);
        }

        Format::TarZstd => {
            told_by("zstd", &["-tq"], archive);
            told_by("tar", &["--zstd", "-tf"], archive);
            told_by("bsdtar", &["-tf"], archive);
        }

        Format::TarXz | Format::TarGzip | Format::Tar => {
            told_by("tar", &["-tf"], archive);
            told_by("7z", &["t"], archive);
        }
    }
}

#[test]
fn what_is_packed_at_every_level_is_read_back_by_us_and_by_other_tools() {
    let scratch = Scratch::new("outside");
    let root = a_tree(&scratch);
    let before = held_in(&root);

    for format in Format::ALL {
        for level in Level::ALL {
            let archive = scratch.at(&format!("{level:?}{}", format.ending()));
            let out = scratch.at(&format!("{format:?} {level:?}"));
            let packing = Packing {
                format,
                level,
                ..Packing::default()
            };

            pack_with(std::slice::from_ref(&root), &archive, &packing).unwrap();

            checked_by_others(&archive, format);
            test(&archive, &Reading::default()).unwrap();
            unpack(&archive, &out, &Reading::default()).unwrap();

            assert_eq!(held_in(&out.join("tree")), before, "{format:?} {level:?}");
        }
    }
}

#[test]
fn what_others_take_out_of_our_tar_zst_is_what_was_put_in() {
    let scratch = Scratch::new("outside-zst");
    let root = a_tree(&scratch);
    let archive = scratch.at("tree.tar.zst");
    let out = scratch.at("out");
    let packing = Packing {
        format: Format::TarZstd,
        ..Packing::default()
    };

    if !is_there("zstd") || !is_there("tar") {
        return;
    }

    fs::create_dir(&out).unwrap();
    pack_with(std::slice::from_ref(&root), &archive, &packing).unwrap();

    let made = Command::new("tar")
        .arg("--zstd")
        .arg("-xf")
        .arg(&archive)
        .arg("-C")
        .arg(&out)
        .status()
        .unwrap();

    assert!(made.success());
    assert_eq!(held_in(&out.join("tree")), held_in(&root));
}

#[test]
fn an_archive_in_parts_is_opened_from_its_first_part_and_joined_by_other_tools() {
    const PART: u64 = 100_000;

    let scratch = Scratch::new("outside-parts");
    let root = a_tree(&scratch);
    let before = held_in(&root);

    for format in Format::ALL {
        let archive = scratch.at(&format!("parted{}", format.ending()));
        let out = scratch.at(&format!("out {format:?}"));
        let packing = Packing {
            format,
            largest_part: Some(PART),
            ..Packing::default()
        };

        pack_with(std::slice::from_ref(&root), &archive, &packing).unwrap();

        let parts = made_at(&archive);

        assert!(parts.len() > 2, "{format:?}");
        assert!(
            parts
                .iter()
                .all(|part| fs::metadata(part).unwrap().len() <= PART)
        );

        unpack(&parts[0], &out, &Reading::default()).unwrap();

        assert_eq!(held_in(&out.join("tree")), before, "{format:?}");
        assert!(!list(&parts[0], &Reading::default()).unwrap().is_empty());

        told_by("7z", &["t"], &parts[0]);

        let joined: Vec<u8> = parts
            .iter()
            .flat_map(|part| fs::read(part).unwrap())
            .collect();
        let whole = scratch.written(&format!("joined{}", format.ending()), &joined);

        checked_by_others(&whole, format);

        assert!(matches!(
            edit(
                &parts[0],
                &scratch.at("edited"),
                &[],
                &Reading::default(),
                Level::Normal
            ),
            Err(Error::CannotEdit { .. })
        ));
    }
}

#[test]
fn a_part_that_is_missing_is_noticed() {
    let scratch = Scratch::new("outside-missing");
    let root = a_tree(&scratch);
    let archive = scratch.at("parted.7z");
    let packing = Packing {
        format: Format::SevenZip,
        largest_part: Some(100_000),
        ..Packing::default()
    };

    pack_with(&[root], &archive, &packing).unwrap();

    let parts = made_at(&archive);

    fs::remove_file(&parts[1]).unwrap();

    assert!(test(&parts[0], &Reading::default()).is_err());
}

#[test]
fn names_in_a_7z_are_hidden_or_shown_as_asked_and_stay_so_when_it_is_changed() {
    let scratch = Scratch::new("outside-names");
    let file = scratch.written("secret plan.txt", b"words");
    let other = scratch.written("another plan.txt", b"more words");
    let password = Secret::of(PASSWORD);
    let reading = Reading {
        password: Some(&password),
        ..Reading::default()
    };

    for hides_names in [true, false] {
        let archive = scratch.at(&format!("{hides_names}.7z"));
        let edited = scratch.at(&format!("edited {hides_names}.7z"));
        let packing = Packing {
            format: Format::SevenZip,
            password: Some(&password),
            hides_names,
            ..Packing::default()
        };
        let changes = [Change::Add {
            sources: vec![other.clone()],
            into: PathBuf::new(),
        }];

        pack_with(std::slice::from_ref(&file), &archive, &packing).unwrap();
        edit(&archive, &edited, &changes, &reading, Level::Normal).unwrap();

        for path in [&archive, &edited] {
            let is_listed = list(path, &Reading::default()).is_ok();

            assert_eq!(is_listed, !hides_names, "{}", path.display());
            assert!(test(path, &reading).is_ok());

            told_by("7z", &["t", &format!("-p{PASSWORD}")], path);
        }
    }
}

#[test]
fn a_tar_zst_is_added_to_renamed_in_and_removed_from() {
    let scratch = Scratch::new("outside-edit");
    let root = a_tree(&scratch);
    let added = scratch.written("added.txt", b"new");

    for format in [Format::TarZstd, Format::Tar] {
        let archive = scratch.at(&format!("tree{}", format.ending()));
        let edited = scratch.at(&format!("edited{}", format.ending()));
        let out = scratch.at(&format!("edited out {format:?}"));
        let packing = Packing {
            format,
            ..Packing::default()
        };
        let changes = [
            Change::Add {
                sources: vec![added.clone()],
                into: PathBuf::from("tree"),
            },
            Change::Rename {
                from: PathBuf::from("tree/words.txt"),
                to: PathBuf::from("tree/told.txt"),
            },
            Change::Remove(vec![PathBuf::from("tree/deep/noise.bin")]),
        ];

        pack_with(std::slice::from_ref(&root), &archive, &packing).unwrap();
        edit(
            &archive,
            &edited,
            &changes,
            &Reading::default(),
            Level::Normal,
        )
        .unwrap();

        checked_by_others(&edited, format);
        unpack(&edited, &out, &Reading::default()).unwrap();

        let held = held_in(&out.join("tree"));
        let names: Vec<&str> = held.keys().filter_map(|path| path.to_str()).collect();

        assert_eq!(
            names,
            [
                "added.txt",
                "deep/.hidden",
                "deep/empty",
                "deep/er/same.bin",
                "told.txt"
            ]
        );
    }
}

#[test]
fn hidden_files_and_named_ones_are_left_out() {
    let scratch = Scratch::new("outside-skips");
    let root = a_tree(&scratch);
    let archive = scratch.at("tree.tar.zst");
    let skips = Skips {
        hidden: true,
        named: vec!["*.BIN".to_owned()],
    };
    let packing = Packing {
        format: Format::TarZstd,
        skips: Some(&skips),
        ..Packing::default()
    };

    pack_with(&[root], &archive, &packing).unwrap();

    let out = scratch.at("out");

    unpack(&archive, &out, &Reading::default()).unwrap();

    let held = held_in(&out.join("tree"));
    let names: Vec<&str> = held.keys().filter_map(|path| path.to_str()).collect();

    assert_eq!(names, ["deep/empty", "words.txt"]);
}
