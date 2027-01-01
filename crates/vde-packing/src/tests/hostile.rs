use std::{
    fs,
    os::unix::fs::{MetadataExt, symlink},
    path::Path,
    slice,
};

use vde_core::Secret;

use super::{
    Heard, InZip, everything_below, file_in_tar, folder_in_tar, gzipped, in_tar, link_in_tar,
    more::zip_with_aes_method, seven_of, tar_of, xzipped, zip_of,
};
use crate::{
    Error, LeftOut, Limits, Owner, Reading, Top, Why, list, read_entries, scratch::Scratch,
    tar::TarSort, unpack, unpack_chosen,
};

fn refused(scratch: &Scratch, bytes: &[u8], limits: Limits) -> Error {
    let archive = scratch.written("hostile.bin", bytes);
    let reading = Reading {
        limits,
        ..Reading::default()
    };

    let error = unpack(&archive, &scratch.at("out"), &reading).unwrap_err();

    let left: Vec<_> = everything_below(&scratch.at(".")).into_keys().collect();

    assert_eq!(left, [std::path::PathBuf::from("hostile.bin")], "{error}");
    error
}

#[test]
fn names_that_lead_outside_are_refused_in_every_kind_and_nothing_is_written() {
    let scratch = Scratch::new("names");
    let long = "a".repeat(256);

    for name in ["../evil", "a/../../evil", "/tmp/evil", "..", long.as_str()] {
        let archives = [
            tar_of(&[file_in_tar("fine", "1"), file_in_tar(name, "2")]),
            zip_of(&[
                InZip::stored(b"fine", b"1"),
                InZip::stored(name.as_bytes(), b"2"),
            ]),
            seven_of(&[("fine", b"1"), (name, b"2")]),
        ];

        for bytes in archives {
            let error = refused(&scratch, &bytes, Limits::default());

            assert!(
                matches!(error, Error::UnsafeName { .. }),
                "{name}: {error:?}"
            );
        }
    }

    for name in ["..\\evil", "\\evil", "C:\\evil", "c:/evil"] {
        for bytes in [
            zip_of(&[InZip::stored(name.as_bytes(), b"2")]),
            seven_of(&[(name, b"2")]),
        ] {
            let error = refused(&scratch, &bytes, Limits::default());

            assert!(
                matches!(error, Error::UnsafeName { .. }),
                "{name}: {error:?}"
            );
        }
    }

    for bytes in [
        zip_of(&[InZip::stored(b"a\0b", b"2")]),
        zip_of(&[InZip::stored(b"", b"2")]),
        tar_of(&[file_in_tar("fine", "1"), file_in_tar("", "2")]),
    ] {
        let error = refused(&scratch, &bytes, Limits::default());

        assert!(
            matches!(
                error,
                Error::UnsafeName { .. } | Error::Damaged { .. } | Error::DamagedZip { .. }
            ),
            "{error:?}"
        );
    }
}

#[test]
fn the_same_name_twice_keeps_the_later_file_and_refuses_a_file_that_is_also_a_folder() {
    let scratch = Scratch::new("twice");
    let tar = scratch.written(
        "a.tar",
        &tar_of(&[file_in_tar("a", "first"), file_in_tar("a", "second")]),
    );
    let out = scratch.at("out");

    unpack(&tar, &out, &Reading::default()).unwrap();

    assert_eq!(fs::read_to_string(out.join("a")).unwrap(), "second");

    let other = Scratch::new("twice-folder");

    for entries in [
        [file_in_tar("a", "1"), file_in_tar("a/b", "2")],
        [folder_in_tar("a"), file_in_tar("a", "2")],
    ] {
        let error = refused(&other, &tar_of(&entries), Limits::default());

        assert!(matches!(error, Error::Twice { .. }), "{error:?}");
    }
}

#[test]
fn a_file_is_never_written_through_a_link_and_a_folder_is_never_replaced_by_one() {
    let scratch = Scratch::new("through");
    let outside = scratch.at("outside");

    fs::create_dir(&outside).unwrap();

    let aim = outside.to_str().unwrap();
    let archive = scratch.written(
        "a.tar",
        &tar_of(&[
            link_in_tar("d", aim),
            file_in_tar("d/evil", "1"),
            folder_in_tar("e"),
            link_in_tar("e", aim),
            link_in_tar("f", "d/evil"),
            link_in_tar("f/g", "evil"),
        ]),
    );
    let out = scratch.at("out");

    let unpacked = unpack(&archive, &out, &Reading::default()).unwrap();

    assert!(fs::read_dir(&outside).unwrap().next().is_none());
    assert!(out.join("d").symlink_metadata().unwrap().is_dir());
    assert!(out.join("e").symlink_metadata().unwrap().is_dir());
    assert_eq!(
        fs::read_link(out.join("f")).unwrap().to_str(),
        Some("d/evil")
    );
    assert_eq!(
        unpacked.left_out,
        [
            LeftOut {
                name: "d".into(),
                why: Why::Taken
            },
            LeftOut {
                name: "e".into(),
                why: Why::Taken
            },
            LeftOut {
                name: "f/g".into(),
                why: Why::Taken
            },
        ]
    );
}

#[test]
fn links_are_made_only_where_they_stay_inside_what_was_unpacked() {
    let scratch = Scratch::new("links");
    let archive = scratch.written(
        "a.tar",
        &tar_of(&[
            file_in_tar("real", "1"),
            link_in_tar("here", "."),
            link_in_tar("up", "here/.."),
            link_in_tar("absolute", "/etc/passwd"),
            link_in_tar("above", "../real"),
            link_in_tar("deep/back", "../real"),
            link_in_tar("dangling", "nothing/yet"),
            link_in_tar("loop", "loop"),
        ]),
    );
    let out = scratch.at("out");

    let unpacked = unpack(&archive, &out, &Reading::default()).unwrap();

    let mut left_out: Vec<_> = unpacked
        .left_out
        .iter()
        .map(|left| (left.name.to_str().unwrap(), left.why))
        .collect();

    left_out.sort_by_key(|(name, _)| name.to_string());

    assert_eq!(
        left_out,
        [
            ("above", Why::LinkOutside),
            ("absolute", Why::LinkOutside),
            ("loop", Why::LinkOutside),
            ("up", Why::LinkOutside),
        ]
    );
    assert_eq!(fs::read_to_string(out.join("deep/back")).unwrap(), "1");
    assert!(
        out.join("dangling")
            .symlink_metadata()
            .unwrap()
            .is_symlink()
    );
    assert!(out.join("here").symlink_metadata().unwrap().is_symlink());
}

#[test]
fn a_link_in_the_only_folder_may_not_reach_beside_it_since_that_folder_is_moved() {
    let scratch = Scratch::new("only");
    let archive = scratch.written(
        "a.tar",
        &tar_of(&[
            file_in_tar("pkg/a", "1"),
            link_in_tar("pkg/up", ".."),
            link_in_tar("pkg/around", "../pkg/a"),
            link_in_tar("pkg/near", "a"),
        ]),
    );
    let out = scratch.at("out");

    let unpacked = unpack(&archive, &out, &Reading::default()).unwrap();

    assert_eq!(unpacked.top, Top::One("pkg".into()));
    assert_eq!(unpacked.left_out.len(), 2);
    assert!(out.join("pkg/near").exists());

    let alone = scratch.written("b.tar", &tar_of(&[link_in_tar("only", "sibling")]));
    let lone = scratch.at("lone");

    assert_eq!(
        unpack(&alone, &lone, &Reading::default()).unwrap().top,
        Top::Several
    );
}

#[test]
fn hard_links_reach_only_files_that_were_unpacked() {
    let scratch = Scratch::new("hard");

    scratch.written("outside", b"secret");

    let hard = |name: &str, target: &str| {
        in_tar(name.as_bytes(), TarSort::HardLink, target.as_bytes(), b"")
    };
    let archive = scratch.written(
        "a.tar",
        &tar_of(&[
            file_in_tar("real", "1"),
            hard("twin", "real"),
            hard("out", "../outside"),
            hard("root", "/etc/passwd"),
            link_in_tar("soft", "real"),
            hard("through", "soft"),
            hard("early", "later"),
            file_in_tar("later", "2"),
        ]),
    );
    let out = scratch.at("out");

    let unpacked = unpack(&archive, &out, &Reading::default()).unwrap();

    let same = |name: &str| fs::metadata(out.join(name)).unwrap().ino();

    assert_eq!(same("real"), same("twin"));
    assert_eq!(unpacked.left_out.len(), 4);
    assert!(
        unpacked
            .left_out
            .iter()
            .all(|left| left.why == Why::HardLinkOutside)
    );
    assert_eq!(fs::metadata(scratch.at("outside")).unwrap().nlink(), 1);
}

#[test]
fn a_hard_link_that_takes_a_name_again_is_listed_with_the_size_of_what_is_unpacked() {
    let scratch = Scratch::new("hard-again");
    let hard = |name: &str, target: &str| {
        in_tar(name.as_bytes(), TarSort::HardLink, target.as_bytes(), b"")
    };

    let archive = scratch.written(
        "a.tar",
        &tar_of(&[
            file_in_tar("real", "seven b"),
            file_in_tar("taken", "one"),
            file_in_tar("itself", "four"),
            file_in_tar("lost", "fiver"),
            hard("./taken", "real"),
            hard("itself", "itself"),
            hard("lost", "nowhere"),
            hard("twin", "real"),
        ]),
    );
    let out = scratch.at("out");

    unpack(&archive, &out, &Reading::default()).unwrap();

    let listed = list(&archive, &Reading::default()).unwrap();
    let size = |name: &str| {
        listed
            .iter()
            .rfind(|entry| entry.name == Path::new(name))
            .unwrap()
            .size
    };

    for (name, wanted) in [("taken", 7), ("itself", 4), ("lost", 5)] {
        assert_eq!(size(name), wanted, "{name}");
        assert_eq!(
            fs::metadata(out.join(name)).unwrap().len(),
            wanted,
            "{name}"
        );
    }

    assert_eq!(size("twin"), 0);
}

#[test]
fn devices_are_left_out_and_setuid_bits_and_owners_are_not_taken() {
    let scratch = Scratch::new("devices");
    let (mut sharp, data) = file_in_tar("sharp", "1");

    sharp.mode = 0o6755;

    let archive = scratch.written(
        "a.tar",
        &tar_of(&[in_tar(b"null", TarSort::Device, b"", b""), (sharp, data)]),
    );
    let device_in_zip = InZip {
        mode: 0o020_666,
        ..InZip::stored(b"tty", b"")
    };
    let sharp_in_zip = InZip {
        mode: 0o106_755,
        ..InZip::stored(b"sharp", b"1")
    };

    let zip = scratch.written("a.zip", &zip_of(&[device_in_zip, sharp_in_zip]));

    for (at, archive) in [archive, zip].into_iter().enumerate() {
        let out = scratch.at(&format!("out{at}"));

        let unpacked = unpack(&archive, &out, &Reading::default()).unwrap();

        assert_eq!(unpacked.left_out.len(), 1);
        assert_eq!(unpacked.left_out[0].why, Why::Device);

        let about = fs::metadata(out.join("sharp")).unwrap();

        assert_eq!(about.mode() & 0o7000, 0);
        assert_ne!(about.mode() & 0o100, 0);
        assert_eq!(about.uid(), fs::metadata(&archive).unwrap().uid());
    }
}

#[test]
fn absurdly_many_entries_stop_it_in_every_kind() {
    let scratch = Scratch::new("many");
    let few = Limits {
        most_entries: 3,
        ..Limits::default()
    };
    let names = ["a", "b", "c", "d"];

    for bytes in [
        tar_of(&names.map(|name| file_in_tar(name, "1"))),
        tar_of(&[file_in_tar("a/b/c/d/e", "1")]),
        tar_of(&names.map(|name| in_tar(name.as_bytes(), TarSort::Device, b"", b""))),
        zip_of(&names.map(|name| InZip::stored(name.as_bytes(), b"1"))),
        seven_of(&names.map(|name| (name, &b"1"[..]))),
    ] {
        let error = refused(&scratch, &bytes, few);

        assert!(matches!(error, Error::TooMany { most: 3, .. }), "{error:?}");
    }

    let mut claims_many = zip_of(&[InZip::stored(b"a", b"1")]);

    let end = claims_many.len() - 22;

    claims_many[end + 8..end + 12].copy_from_slice(&[0xff, 0xfe, 0xff, 0xfe]);

    let error = refused(&scratch, &claims_many, few);

    assert!(matches!(error, Error::TooMany { .. }), "{error:?}");
}

#[test]
fn a_zip_that_counts_one_entry_here_and_more_elsewhere_is_stopped_too() {
    let scratch = Scratch::new("elsewhere");
    let few = Limits {
        most_entries: 3,
        ..Limits::default()
    };

    let mut bytes = zip_of(&["a", "b", "c", "d"].map(|name| InZip::stored(name.as_bytes(), b"1")));

    let mut end = bytes.split_off(bytes.len() - 22);

    let size = u64::from(u32::from_le_bytes(end[12..16].try_into().unwrap()));
    let begins = u64::from(u32::from_le_bytes(end[16..20].try_into().unwrap()));
    let elsewhere = bytes.len() as u64;

    bytes.extend(b"PK\x06\x06");
    bytes.extend(44_u64.to_le_bytes());
    bytes.extend([45, 0, 45, 0]);
    bytes.extend([0; 8]);

    for number in [4, 4, size, begins] {
        bytes.extend(number.to_le_bytes());
    }

    bytes.extend(b"PK\x06\x07\0\0\0\0");
    bytes.extend(elsewhere.to_le_bytes());
    bytes.extend(1_u32.to_le_bytes());

    end[8..12].copy_from_slice(&[1, 0, 1, 0]);
    end[16..20].fill(0xff);
    bytes.extend(end);

    let error = refused(&scratch, &bytes, few);

    assert!(matches!(error, Error::TooMany { most: 3, .. }), "{error:?}");
}

#[test]
fn a_zip_whose_last_end_is_made_up_is_stopped_by_the_entries_of_the_end_before_it() {
    let scratch = Scratch::new("made-up-end");
    let few = Reading {
        limits: Limits {
            most_entries: 3,
            ..Limits::default()
        },
        ..Reading::default()
    };
    let with_a_made_up_end = |names: &[&str]| {
        let entries: Vec<_> = names
            .iter()
            .map(|name| InZip::stored(name.as_bytes(), b"1"))
            .collect();
        let mut bytes = zip_of(&entries);

        let mut end = bytes[bytes.len() - 22..].to_vec();

        end[8..12].copy_from_slice(&[1, 0, 1, 0]);
        end[16..20].copy_from_slice(&[0xff, 0xff, 0xff, 0x7f]);
        bytes.extend(end);
        bytes
    };

    for names in [["a", "b", "c", "d"], ["a", "a", "a", "a"]] {
        let archive = scratch.written("many.zip", &with_a_made_up_end(&names));
        let listed = list(&archive, &few);

        assert!(
            matches!(listed, Err(Error::TooMany { most: 3, .. })),
            "{listed:?}"
        );
    }

    let archive = scratch.written("few.zip", &with_a_made_up_end(&["a", "b", "c"]));

    assert_eq!(list(&archive, &few).unwrap().len(), 3);
}

#[test]
fn a_single_file_that_grows_beyond_measure_is_not_measured_to_its_end() {
    const WHOLE: usize = 4_000_000;

    let scratch = Scratch::new("measured");
    let archive = scratch.written("a.gz", &gzipped(&vec![0; WHOLE]));
    let packed = fs::metadata(&archive).unwrap().len();
    let measured = |most_measured| {
        let limits = Limits {
            most_measured,
            ..Limits::default()
        };

        list(
            &archive,
            &Reading {
                limits,
                ..Reading::default()
            },
        )
        .unwrap()[0]
            .size
    };

    assert_eq!(measured(0), packed * 32);
    assert_eq!(measured(1_000_000), 1_000_000);
    assert_eq!(measured(u64::MAX), WHOLE as u64);
}

#[test]
fn unpacking_stops_before_the_drive_runs_full() {
    let scratch = Scratch::new("full");
    let keeps_it_all = Limits {
        keeps_free: u64::MAX,
        free_share: 1,
        ..Limits::default()
    };

    for bytes in [
        tar_of(&[file_in_tar("a", "1")]),
        zip_of(&[InZip::stored(b"a", b"1")]),
        seven_of(&[("a", b"1")]),
        gzipped(b"1"),
    ] {
        let error = refused(&scratch, &bytes, keeps_it_all);

        assert!(matches!(error, Error::NoRoom { .. }), "{error:?}");
    }
}

#[test]
fn a_size_that_lies_is_bounded_by_what_is_really_there() {
    let scratch = Scratch::new("lies");
    let lying = InZip {
        size: 3,
        ..InZip::stored(b"a", &vec![b'x'; 100_000])
    };

    let archive = scratch.written("a.zip", &zip_of(&[lying]));
    let out = scratch.at("out");

    let unpacked = unpack(&archive, &out, &Reading::default());

    assert!(unpacked.is_err() || fs::metadata(out.join("a")).unwrap().len() <= 100_000);

    let (mut huge, data) = file_in_tar("a", "short");

    huge.size = 1 << 40;

    let mut bytes = tar_of(&[(huge, data)]);

    bytes.truncate(bytes.len() - 1024);

    let other = Scratch::new("lies-tar");
    let error = refused(&other, &bytes, Limits::default());

    assert!(matches!(error, Error::Damaged { .. }), "{error:?}");
}

#[test]
fn a_dictionary_too_large_to_hold_is_refused() {
    let scratch = Scratch::new("memory");
    let mut bytes = xzipped(b"words");

    assert_eq!(&bytes[12..16], [2, 0, 0x21, 1]);

    bytes[16] = 40;

    let crc = crc32fast::hash(&bytes[12..20]);

    bytes[20..24].copy_from_slice(&crc.to_le_bytes());

    let error = refused(&scratch, &bytes, Limits::default());

    assert!(matches!(error, Error::TooMuchMemory { .. }), "{error:?}");
}

#[test]
fn a_stop_leaves_nothing_behind_in_any_kind() {
    let scratch = Scratch::new("stop");
    let data = "x".repeat(1_000_000);

    for bytes in [
        tar_of(&[file_in_tar("a", &data)]),
        gzipped(&tar_of(&[file_in_tar("a", &data)])),
        zip_of(&[InZip::stored(b"a", data.as_bytes())]),
        seven_of(&[("a", data.as_bytes())]),
        xzipped(data.as_bytes()),
    ] {
        let archive = scratch.written("a.bin", &bytes);
        let stops = Heard::stopping_after(1);
        let reading = Reading {
            watching: &stops,
            ..Reading::default()
        };

        let unpacked = unpack(&archive, &scratch.at("out"), &reading);

        assert!(matches!(unpacked, Err(Error::Stopped)), "{unpacked:?}");
        assert!(!scratch.at("out").exists());
        assert!(matches!(list(&archive, &reading), Err(Error::Stopped)));
    }
}

#[test]
fn names_that_fill_the_memory_and_sizes_past_all_counting_are_refused() {
    let scratch = Scratch::new("long-names");
    let deep = "a/".repeat(100);
    let limits = Limits {
        longest_names: 8000,
        ..Limits::default()
    };

    let error = refused(&scratch, &tar_of(&[file_in_tar(&deep, "")]), limits);

    assert!(matches!(error, Error::TooMany { .. }), "{error:?}");

    let mut endless = file_in_tar("a", "");

    endless.0.size = u64::MAX;
    endless.0.sort = TarSort::Device;

    let error = refused(&scratch, &tar_of(&[endless]), Limits::default());

    assert!(matches!(error, Error::Damaged { .. }), "{error:?}");
}

#[test]
fn what_an_administrator_unpacks_is_given_away_and_goes_past_no_link() {
    let scratch = Scratch::new("given");
    let archive = scratch.written(
        "a.tar",
        &tar_of(&[
            folder_in_tar("a"),
            file_in_tar("a/b", "1"),
            link_in_tar("a/c", "b"),
        ]),
    );
    let ours = fs::metadata(&archive).unwrap();
    let reading = Reading {
        owner: Some(Owner {
            person: ours.uid(),
            group: ours.gid(),
        }),
        ..Reading::default()
    };

    unpack(&archive, &scratch.at("out"), &reading).unwrap();

    assert_eq!(
        fs::read_to_string(scratch.at("out").join("a/c")).unwrap(),
        "1"
    );

    fs::create_dir(scratch.at("elsewhere")).unwrap();
    symlink(scratch.at("elsewhere"), scratch.at("here")).unwrap();

    let error = unpack(&archive, &scratch.at("here/out"), &reading).unwrap_err();

    assert!(matches!(error, Error::Written { .. }), "{error:?}");
    assert_eq!(fs::read_dir(scratch.at("elsewhere")).unwrap().count(), 0);
}

#[test]
fn what_is_listed_is_named_as_selective_unpacking_asks_for_it() {
    let scratch = Scratch::new("listed-names");
    let archives = [
        scratch.written("a.zip", &zip_of(&[InZip::stored(b"in\\a", b"a")])),
        scratch.written(
            "a.tar",
            &tar_of(&[folder_in_tar("./"), file_in_tar("./in//a", "a")]),
        ),
        scratch.written("a.7z", &seven_of(&[("in\\a", b"a")])),
    ];

    for (at, archive) in archives.iter().enumerate() {
        let listed = list(archive, &Reading::default()).unwrap();

        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(listed[0].name.as_os_str(), "in/a");

        let out = scratch.at(&format!("out-{at}"));

        unpack_chosen(
            archive,
            &out,
            &Reading::default(),
            slice::from_ref(&listed[0].name),
        )
        .unwrap();

        assert_eq!(fs::read_to_string(out.join("in/a")).unwrap(), "a");
    }
}

#[test]
fn a_listing_is_refused_for_names_that_lead_outside_go_too_deep_or_fill_the_memory() {
    let scratch = Scratch::new("listed-hostile");
    let deep = "a/".repeat(100_000);
    let few = Limits {
        longest_names: 64,
        ..Limits::default()
    };
    let long = "n".repeat(100);

    for name in ["../up", "/top", deep.as_str()] {
        let archive = scratch.written("a.tar", &tar_of(&[file_in_tar(name, "a")]));
        let listed = list(&archive, &Reading::default());

        assert!(matches!(listed, Err(Error::UnsafeName { .. })));
    }

    let archive = scratch.written("a.tar", &tar_of(&[file_in_tar(&long, "a")]));
    let listed = list(
        &archive,
        &Reading {
            limits: few,
            ..Reading::default()
        },
    );

    assert!(matches!(listed, Err(Error::TooMany { .. })), "{listed:?}");
}

#[test]
fn a_locked_entry_that_was_tampered_with_is_neither_shown_nor_kept() {
    const AT_THE_DATA: usize = 30 + 5 + 11 + 16 + 2;

    let scratch = Scratch::new("tampered");
    let words = b"pay the ferry man ten coins";
    let mut deflated = vec![1, u8::try_from(words.len()).unwrap(), 0];

    deflated.extend([!u8::try_from(words.len()).unwrap(), 0xff]);
    deflated.extend(words);

    let secret = Secret::of("pass");
    let reading = Reading {
        password: Some(&secret),
        ..Reading::default()
    };

    for (method, packed, skips) in [(0, words.to_vec(), 0), (8, deflated, 5)] {
        let mut bytes = zip_with_aes_method(
            b"a.txt",
            method,
            &packed,
            u32::try_from(words.len()).unwrap(),
            0,
            "pass",
            2,
        );

        bytes[AT_THE_DATA + skips] ^= 1;

        let archive = scratch.written("a.zip", &bytes);
        let shown = read_entries(&archive, &|_| true, &reading, 8, 8);

        assert!(shown.is_err(), "method {method} showed {shown:?}");

        let out = scratch.at("out");

        assert!(unpack(&archive, &out, &reading).is_err(), "method {method}");
        assert!(!out.exists());
    }
}
