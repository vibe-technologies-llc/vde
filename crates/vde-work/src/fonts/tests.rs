use std::{
    fs, io,
    os::unix::fs::{PermissionsExt, symlink},
    sync::Arc,
};

use rustix::fs::OFlags;

use super::{
    FontClash, FontFileOutcome, FontFileTrouble, FontToInstall, FontToRemove, FontsErrand,
    FontsTrouble, MAX_FONT_BYTES, MAX_FONT_FILES, MAX_FONT_NAME_BYTES, MAX_WIRE_BYTES, serves_at,
    write_beside_and_place,
};
use crate::{
    held::{Spot, opened},
    helper::{hear, say},
    scratch::Scratch,
};

type Done = std::result::Result<Vec<FontFileOutcome>, FontsTrouble>;

fn ttf_bytes(tag: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0x00, 0x01, 0x00, 0x00, 0, 1, 0, 0, 0, 0, 0, 0];

    bytes.extend_from_slice(tag);
    bytes
}

fn otf_bytes(tag: &[u8]) -> Vec<u8> {
    let mut bytes = b"OTTO\0\x01\0\0\0\0\0\0".to_vec();

    bytes.extend_from_slice(tag);
    bytes
}

fn ttc_bytes(tag: &[u8]) -> Vec<u8> {
    let mut bytes = b"ttcf\0\x01\0\0\0\0\0\x01".to_vec();

    bytes.extend_from_slice(tag);
    bytes
}

fn served(root: &std::path::Path, errand: &FontsErrand) -> Done {
    let (from, mut asks) = io::pipe().unwrap();
    let (mut answers, into) = io::pipe().unwrap();

    say(&mut asks, errand).unwrap();
    drop(asks);
    serves_at(root, from, into).unwrap();
    hear(&mut answers).unwrap()
}

fn install_item(family: &str, file_name: &str, bytes: Vec<u8>, clash: FontClash) -> FontToInstall {
    FontToInstall {
        family: family.to_owned(),
        file_name: file_name.to_owned(),
        bytes,
        clash,
    }
}

#[test]
fn invalid_family_and_file_names_are_refused() {
    let scratch = Scratch::new("fonts-names");
    let root = fs::canonicalize(scratch.at(".")).unwrap();
    let long_family = "A".repeat(MAX_FONT_NAME_BYTES + 1);
    let long_file = format!("{}.ttf", "a".repeat(MAX_FONT_NAME_BYTES));

    for bad_family in [
        "",
        ".",
        "..",
        "../etc",
        "a/b",
        "a\\b",
        ".hidden",
        "   ",
        "a\0b",
        "a\nb",
        "a\u{7}b",
        long_family.as_str(),
    ] {
        let errand = FontsErrand::Install(vec![install_item(
            bad_family,
            "Harbor.ttf",
            ttf_bytes(b"v1"),
            FontClash::Refuse,
        )]);

        assert_eq!(
            served(&root, &errand),
            Ok(vec![FontFileOutcome::Failed {
                file_name: "Harbor.ttf".to_owned(),
                trouble: FontFileTrouble::InvalidFamily,
            }]),
            "family {bad_family:?} should be refused"
        );
    }

    for bad_file in [
        "",
        ".",
        "..",
        "../Harbor.ttf",
        "sub/Harbor.ttf",
        "sub\\Harbor.ttf",
        ".ttf",
        ".hidden.ttf",
        "Harbor",
        "Harbor.txt",
        "Harbor.woff2",
        "Harbor.sh",
        "Harbor\n.ttf",
        "Harbor\0.ttf",
        long_file.as_str(),
    ] {
        let errand = FontsErrand::Install(vec![install_item(
            "Harbor Sans",
            bad_file,
            ttf_bytes(b"v1"),
            FontClash::Refuse,
        )]);

        assert_eq!(
            served(&root, &errand),
            Ok(vec![FontFileOutcome::Failed {
                file_name: bad_file.to_owned(),
                trouble: FontFileTrouble::InvalidFileName,
            }]),
            "file {bad_file:?} should be refused"
        );
    }

    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
}

#[test]
fn non_font_bytes_and_oversized_counts_or_payloads_are_refused() {
    let scratch = Scratch::new("fonts-bounds");
    let root = fs::canonicalize(scratch.at(".")).unwrap();

    for bad_bytes in [
        Vec::new(),
        vec![0x00, 0x01, 0x00, 0x00],
        b"#!/bin/sh\necho hi\n".to_vec(),
        b"wOF2\0\x01\0\0\0\0\0\0extra".to_vec(),
        b"wOFF\0\x01\0\0\0\0\0\0extra".to_vec(),
    ] {
        let errand = FontsErrand::Install(vec![install_item(
            "Harbor Sans",
            "Harbor.ttf",
            bad_bytes,
            FontClash::Refuse,
        )]);

        assert_eq!(
            served(&root, &errand),
            Ok(vec![FontFileOutcome::Failed {
                file_name: "Harbor.ttf".to_owned(),
                trouble: FontFileTrouble::NotAFont,
            }])
        );
    }

    let too_many: Vec<FontToInstall> = (0..=MAX_FONT_FILES)
        .map(|index| {
            install_item(
                "Harbor Sans",
                &format!("Harbor-{index}.ttf"),
                ttf_bytes(b"v1"),
                FontClash::Refuse,
            )
        })
        .collect();

    assert_eq!(
        FontsErrand::Install(too_many).done_under(&root),
        Err(FontsTrouble::TooManyFiles)
    );

    let too_many_removes: Vec<FontToRemove> = (0..=MAX_FONT_FILES)
        .map(|index| FontToRemove {
            family: "Harbor Sans".to_owned(),
            file_name: format!("Harbor-{index}.ttf"),
        })
        .collect();

    assert_eq!(
        FontsErrand::Remove(too_many_removes).done_under(&root),
        Err(FontsTrouble::TooManyFiles)
    );

    let mut oversized_one = vec![0_u8; MAX_FONT_BYTES as usize + 1];

    oversized_one[..4].copy_from_slice(b"OTTO");

    assert_eq!(
        FontsErrand::Install(vec![install_item(
            "Harbor Sans",
            "Huge.otf",
            oversized_one,
            FontClash::Refuse,
        )])
        .done_under(&root),
        Ok(vec![FontFileOutcome::Failed {
            file_name: "Huge.otf".to_owned(),
            trouble: FontFileTrouble::FileTooLarge,
        }])
    );

    let half_plus = vec![0_u8; 50 << 20];
    let total_too_large = FontsErrand::Install(vec![
        install_item("Harbor", "A.ttf", half_plus.clone(), FontClash::Refuse),
        install_item("Harbor", "B.ttf", half_plus.clone(), FontClash::Refuse),
        install_item("Harbor", "C.ttf", half_plus, FontClash::Refuse),
    ]);

    assert_eq!(
        total_too_large.done_under(&root),
        Err(FontsTrouble::TotalTooLarge)
    );

    let framed_too_large = (MAX_WIRE_BYTES + 1).to_le_bytes();
    let mut answered = Vec::new();

    assert!(serves_at(&root, framed_too_large.as_slice(), &mut answered).is_err());
    assert!(answered.is_empty());
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
}

#[test]
fn links_in_place_of_family_folder_or_file_are_never_followed() {
    let scratch = Scratch::new("fonts-links");
    let base = fs::canonicalize(scratch.at(".")).unwrap();
    let root = base.join("fonts");
    let outside = base.join("outside");

    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("secret.ttf"), ttf_bytes(b"secret")).unwrap();

    symlink(&outside, root.join("LinkedFamily")).unwrap();

    assert_eq!(
        served(
            &root,
            &FontsErrand::Install(vec![install_item(
                "LinkedFamily",
                "Harbor.ttf",
                ttf_bytes(b"new"),
                FontClash::Replace,
            )])
        ),
        Ok(vec![FontFileOutcome::Failed {
            file_name: "Harbor.ttf".to_owned(),
            trouble: FontFileTrouble::LinkInTheWay,
        }])
    );
    assert!(!outside.join("Harbor.ttf").exists());

    assert_eq!(
        served(
            &root,
            &FontsErrand::Remove(vec![FontToRemove {
                family: "LinkedFamily".to_owned(),
                file_name: "secret.ttf".to_owned(),
            }])
        ),
        Ok(vec![FontFileOutcome::Failed {
            file_name: "secret.ttf".to_owned(),
            trouble: FontFileTrouble::LinkInTheWay,
        }])
    );
    assert!(outside.join("secret.ttf").exists());

    let real_family = root.join("RealFamily");

    fs::create_dir(&real_family).unwrap();
    symlink(outside.join("secret.ttf"), real_family.join("Harbor.ttf")).unwrap();

    for clash in [FontClash::Refuse, FontClash::Replace, FontClash::KeepBoth] {
        assert_eq!(
            served(
                &root,
                &FontsErrand::Install(vec![install_item(
                    "RealFamily",
                    "Harbor.ttf",
                    ttf_bytes(b"overwrite"),
                    clash,
                )])
            ),
            Ok(vec![FontFileOutcome::Failed {
                file_name: "Harbor.ttf".to_owned(),
                trouble: FontFileTrouble::LinkInTheWay,
            }]),
            "clash {clash:?} must refuse symlink in file place"
        );
    }

    assert_eq!(
        served(
            &root,
            &FontsErrand::Remove(vec![FontToRemove {
                family: "RealFamily".to_owned(),
                file_name: "Harbor.ttf".to_owned(),
            }])
        ),
        Ok(vec![FontFileOutcome::Failed {
            file_name: "Harbor.ttf".to_owned(),
            trouble: FontFileTrouble::LinkInTheWay,
        }])
    );
    assert_eq!(
        fs::read(outside.join("secret.ttf")).unwrap(),
        ttf_bytes(b"secret")
    );
}

#[test]
fn install_replace_keep_both_and_remove_work_with_expected_modes() {
    let scratch = Scratch::new("fonts-lifecycle");
    let root = fs::canonicalize(scratch.at(".")).unwrap();
    let v1 = ttf_bytes(b"version-1");
    let v2 = otf_bytes(b"version-2");
    let v3 = ttc_bytes(b"version-3");

    let first = served(
        &root,
        &FontsErrand::Install(vec![install_item(
            "Harbor Sans",
            "Harbor.ttf",
            v1.clone(),
            FontClash::Refuse,
        )]),
    );

    assert_eq!(
        first,
        Ok(vec![FontFileOutcome::Installed {
            file_name: "Harbor.ttf".to_owned(),
            placed_name: "Harbor.ttf".to_owned(),
        }])
    );

    let family_dir = root.join("Harbor Sans");
    let installed_file = family_dir.join("Harbor.ttf");

    assert_eq!(
        fs::metadata(&family_dir).unwrap().permissions().mode() & 0o777,
        0o755
    );
    assert_eq!(
        fs::metadata(&installed_file).unwrap().permissions().mode() & 0o777,
        0o644
    );
    assert_eq!(fs::read(&installed_file).unwrap(), v1);

    assert_eq!(
        served(
            &root,
            &FontsErrand::Install(vec![install_item(
                "Harbor Sans",
                "Harbor.ttf",
                v2.clone(),
                FontClash::Refuse,
            )])
        ),
        Ok(vec![FontFileOutcome::Failed {
            file_name: "Harbor.ttf".to_owned(),
            trouble: FontFileTrouble::AlreadyExists,
        }])
    );
    assert_eq!(fs::read(&installed_file).unwrap(), v1);

    assert_eq!(
        served(
            &root,
            &FontsErrand::Install(vec![install_item(
                "Harbor Sans",
                "Harbor.ttf",
                v2.clone(),
                FontClash::KeepBoth,
            )])
        ),
        Ok(vec![FontFileOutcome::Installed {
            file_name: "Harbor.ttf".to_owned(),
            placed_name: "Harbor 2.ttf".to_owned(),
        }])
    );
    assert_eq!(fs::read(&installed_file).unwrap(), v1);
    assert_eq!(fs::read(family_dir.join("Harbor 2.ttf")).unwrap(), v2);

    assert_eq!(
        served(
            &root,
            &FontsErrand::Install(vec![install_item(
                "Harbor Sans",
                "Harbor.ttf",
                v3.clone(),
                FontClash::Replace,
            )])
        ),
        Ok(vec![FontFileOutcome::Installed {
            file_name: "Harbor.ttf".to_owned(),
            placed_name: "Harbor.ttf".to_owned(),
        }])
    );
    assert_eq!(fs::read(&installed_file).unwrap(), v3);
    assert_eq!(
        fs::metadata(&installed_file).unwrap().permissions().mode() & 0o777,
        0o644
    );

    assert_eq!(
        served(
            &root,
            &FontsErrand::Remove(vec![FontToRemove {
                family: "Harbor Sans".to_owned(),
                file_name: "Harbor.ttf".to_owned(),
            }])
        ),
        Ok(vec![FontFileOutcome::Removed {
            file_name: "Harbor.ttf".to_owned(),
        }])
    );
    assert!(!installed_file.exists());
    assert!(family_dir.join("Harbor 2.ttf").exists());

    assert_eq!(
        served(
            &root,
            &FontsErrand::Remove(vec![FontToRemove {
                family: "Harbor Sans".to_owned(),
                file_name: "Harbor 2.ttf".to_owned(),
            }])
        ),
        Ok(vec![FontFileOutcome::Removed {
            file_name: "Harbor 2.ttf".to_owned(),
        }])
    );
    assert!(!family_dir.exists());

    assert_eq!(
        served(
            &root,
            &FontsErrand::Remove(vec![FontToRemove {
                family: "Harbor Sans".to_owned(),
                file_name: "Harbor 2.ttf".to_owned(),
            }])
        ),
        Ok(vec![FontFileOutcome::Failed {
            file_name: "Harbor 2.ttf".to_owned(),
            trouble: FontFileTrouble::NotFound,
        }])
    );
}

#[test]
fn interrupted_stream_or_write_leaves_nothing_half_there() {
    let scratch = Scratch::new("fonts-interrupted");
    let root = fs::canonicalize(scratch.at(".")).unwrap();

    let errand = FontsErrand::Install(vec![install_item(
        "Harbor Sans",
        "Harbor.ttf",
        ttf_bytes(b"complete-payload"),
        FontClash::Refuse,
    )]);
    let encoded = postcard::to_stdvec(&errand).unwrap();
    let mut truncated = (encoded.len() as u64).to_le_bytes().to_vec();

    truncated.extend_from_slice(&encoded[..encoded.len() / 2]);

    let mut answered = Vec::new();

    assert!(serves_at(&root, truncated.as_slice(), &mut answered).is_err());
    assert!(answered.is_empty());
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);

    let family_path = root.join("Harbor Sans");

    fs::create_dir(&family_path).unwrap();

    let existing = family_path.join("Harbor.ttf");
    let original = ttf_bytes(b"keep-original");

    fs::write(&existing, &original).unwrap();

    let family_fd = Arc::new(opened(&family_path, OFlags::RDONLY | OFlags::DIRECTORY).unwrap());
    let target_spot = Spot::within(&family_fd, existing.clone());

    let replace_err = write_beside_and_place(
        &family_fd,
        &family_path,
        &target_spot,
        &ttf_bytes(b"partial"),
        true,
        |file, bytes| {
            use std::io::Write;

            file.write_all(&bytes[..4])?;
            Err(io::Error::new(io::ErrorKind::Interrupted, "cut off"))
        },
    );

    assert_eq!(replace_err, Err(FontFileTrouble::IoFailed));
    assert_eq!(fs::read(&existing).unwrap(), original);

    let new_spot = Spot::within(&family_fd, family_path.join("Fresh.ttf"));
    let new_err = write_beside_and_place(
        &family_fd,
        &family_path,
        &new_spot,
        &ttf_bytes(b"partial"),
        false,
        |file, bytes| {
            use std::io::Write;

            file.write_all(&bytes[..4])?;
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "cut off"))
        },
    );

    assert_eq!(new_err, Err(FontFileTrouble::IoFailed));
    assert!(!family_path.join("Fresh.ttf").exists());

    let leftover: Vec<_> = fs::read_dir(&family_path)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();

    assert_eq!(leftover, ["Harbor.ttf"]);
}
