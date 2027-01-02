use std::{
    fs::{self, File, FileTimes, Permissions},
    io::{Cursor, Write},
    os::unix::{
        fs::{MetadataExt, PermissionsExt, symlink},
        net::UnixListener,
    },
    path::{Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};

use sevenz_rust2::{
    ArchiveEntry, ArchiveWriter, Password,
    encoder_options::{AesEncoderOptions, Lzma2Options},
};
use vde_core::Secret;
use zip::{AesMode, CompressionMethod, ZipWriter, write::SimpleFileOptions};

use super::{
    Heard, InZip, bzipped, everything_below, file_in_tar, gzipped, seven_of, tar_of, xzipped,
    zip_of, zstded,
};
use crate::{
    Error, Format, Kind, Reading, Sort, Top, Why, list, pack,
    scratch::Scratch,
    tar::{Sparse, SparseExtent, TarWriter},
    unpack, unpack_chosen,
};

const CHANGED: u64 = 1_500_000_000;

fn a_tree(scratch: &Scratch) -> PathBuf {
    let tree = scratch.at("tree");
    let dated = |path: &Path| {
        let times = FileTimes::new().set_modified(UNIX_EPOCH + Duration::from_secs(CHANGED));

        File::open(path).unwrap().set_times(times).unwrap();
    };

    fs::create_dir_all(tree.join("sub/empty")).unwrap();
    fs::write(tree.join("a.txt"), "plain").unwrap();
    fs::write(tree.join("nothing"), "").unwrap();
    fs::write(tree.join("sub/zażółć.txt"), "gęślą").unwrap();
    fs::write(tree.join("sub/big"), vec![b'x'; 700_000]).unwrap();
    fs::write(tree.join("sub/run.sh"), "echo").unwrap();
    fs::set_permissions(tree.join("sub/run.sh"), Permissions::from_mode(0o755)).unwrap();
    symlink("../a.txt", tree.join("sub/link")).unwrap();

    for name in [
        "a.txt",
        "nothing",
        "sub/zażółć.txt",
        "sub/big",
        "sub/run.sh",
        "sub",
    ] {
        dated(&tree.join(name));
    }

    tree
}

#[test]
fn what_is_packed_in_every_format_comes_back_with_its_times_links_and_bits() {
    let scratch = Scratch::new("round");
    let tree = a_tree(&scratch);

    for format in Format::ALL {
        let archive = scratch.at(&format!("made{}", format.ending()));
        let out = scratch.at(&format!("out{}", format.ending()));
        let packs = Heard::default();
        let unpacks = Heard::default();
        let reading = Reading {
            watching: &unpacks,
            ..Reading::default()
        };

        let left_out = pack(std::slice::from_ref(&tree), &archive, format, None, &packs).unwrap();
        let unpacked = unpack(&archive, &out, &reading).unwrap();

        assert!(left_out.is_empty(), "{format:?}");
        assert!(unpacked.left_out.is_empty(), "{format:?} {unpacked:?}");
        assert_eq!(unpacked.top, Top::One("tree".into()), "{format:?}");
        assert_eq!(
            everything_below(&tree),
            everything_below(&out.join("tree")),
            "{format:?}"
        );

        for name in ["a.txt", "sub/big", "sub/run.sh", "sub"] {
            let about = fs::metadata(out.join("tree").join(name)).unwrap();

            assert_eq!(about.mtime(), CHANGED as i64, "{format:?} {name}");
        }

        let listed = list(&archive, &Reading::default()).unwrap();
        let of = |name: &str| {
            listed
                .iter()
                .find(|listed| listed.name.to_string_lossy().trim_end_matches('/') == name)
                .unwrap_or_else(|| panic!("{format:?} has no {name}: {listed:?}"))
        };

        assert_eq!(of("tree/sub/big").size, 700_000);
        assert_eq!(of("tree/sub/big").changed, Some(CHANGED as i64));
        assert_eq!(of("tree/sub/empty").sort, Sort::Folder);
        assert_eq!(of("tree/sub/link").sort, Sort::Link);
        assert!(!of("tree/a.txt").is_locked);

        let written = unpacks.written.borrow().clone();

        for (name, size) in [
            ("tree/a.txt", 5),
            ("tree/nothing", 0),
            ("tree/sub/big", 700_000),
        ] {
            assert_eq!(
                written.get(Path::new(name)),
                Some(&size),
                "{format:?} {name}"
            );
        }

        for heard in [packs, unpacks] {
            let expected = heard.expected.into_inner();

            assert!(expected > 0, "{format:?}");
            assert!(heard.done.into_inner() >= expected, "{format:?}");
        }
    }
}

#[test]
fn every_kind_is_told_by_what_is_in_it_and_not_by_its_name() {
    let scratch = Scratch::new("kinds");
    let tar = tar_of(&[file_in_tar("a", "1")]);

    for (bytes, kind) in [
        (zip_of(&[InZip::stored(b"a", b"1")]), Kind::Zip),
        (seven_of(&[("a", b"1")]), Kind::SevenZip),
        (tar.clone(), Kind::Tar),
        (gzipped(&tar), Kind::TarGzip),
        (xzipped(&tar), Kind::TarXz),
        (zstded(&tar), Kind::TarZstd),
        (bzipped(&tar), Kind::TarBzip2),
        (gzipped(b"text"), Kind::Gzip),
        (xzipped(b"text"), Kind::Xz),
        (zstded(b"text"), Kind::Zstd),
        (bzipped(b"text"), Kind::Bzip2),
        (b"Rar!\x1a\x07\x01\x00more".to_vec(), Kind::Rar),
    ] {
        let path = scratch.written("something.bin", &bytes);

        assert_eq!(Kind::of(&path).unwrap(), Some(kind));
    }

    let plain = scratch.written("plain.zip", b"just words");

    assert_eq!(Kind::of(&plain).unwrap(), None);
    assert!(matches!(
        unpack(&plain, &scratch.at("out"), &Reading::default()),
        Err(Error::NotAnArchive { .. })
    ));
}

#[test]
fn a_rar_is_told_of_as_one_that_cannot_be_read() {
    let scratch = Scratch::new("rar");
    let rar = scratch.written("a.rar", b"Rar!\x1a\x07\x01\x00more");
    let out = scratch.at("out");

    assert!(matches!(
        unpack(&rar, &out, &Reading::default()),
        Err(Error::Rar { .. })
    ));
    assert!(matches!(
        list(&rar, &Reading::default()),
        Err(Error::Rar { .. })
    ));
    assert!(!out.exists());
}

#[test]
fn tars_squeezed_in_every_way_are_unpacked() {
    let scratch = Scratch::new("tars");
    let tar = tar_of(&[file_in_tar("dir/a", "first"), file_in_tar("b", "second")]);

    for (at, bytes) in [
        tar.clone(),
        gzipped(&tar),
        xzipped(&tar),
        zstded(&tar),
        bzipped(&tar),
        [zstded(&tar[..700]), zstded(&tar[700..])].concat(),
        [gzipped(&tar[..700]), gzipped(&tar[700..])].concat(),
    ]
    .into_iter()
    .enumerate()
    {
        let archive = scratch.written(&format!("{at}.tar"), &bytes);
        let out = scratch.at(&format!("out{at}"));

        let unpacked = unpack(&archive, &out, &Reading::default()).unwrap();

        assert_eq!(unpacked.top, Top::Several, "{at}");
        assert_eq!(fs::read_to_string(out.join("dir/a")).unwrap(), "first");
        assert_eq!(fs::read_to_string(out.join("b")).unwrap(), "second");
    }
}

#[test]
fn large_files_of_a_plain_tar_come_out_whole_and_all_of_it_is_counted() {
    let scratch = Scratch::new("plain-tar");
    let text = |from: u32, length: usize| -> String {
        (from..)
            .flat_map(|number| number.to_string().into_bytes())
            .map(char::from)
            .take(length)
            .collect()
    };
    let files = [
        ("first", text(1, 3_000_001)),
        ("small", text(7, 700)),
        ("folder/second", text(1000, 40_000)),
        ("empty", String::new()),
        ("folder/third", text(5, 1 << 20)),
    ];
    let whole = tar_of(&files.each_ref().map(|(name, text)| file_in_tar(name, text)));

    let archive = scratch.written("whole.tar", &whole);
    let heard = Heard::default();
    let reading = Reading {
        watching: &heard,
        ..Reading::default()
    };
    let out = scratch.at("out");

    unpack(&archive, &out, &reading).unwrap();

    for (name, text) in &files {
        assert!(
            fs::read_to_string(out.join(name)).unwrap() == *text,
            "{name}"
        );
    }

    assert_eq!(heard.expected.into_inner(), whole.len() as u64);
    assert_eq!(heard.done.into_inner(), whole.len() as u64);

    let chosen = scratch.at("chosen");

    unpack_chosen(
        &archive,
        &chosen,
        &Reading::default(),
        &["folder/third".into()],
    )
    .unwrap();

    let found: Vec<_> = everything_below(&chosen).into_keys().collect();

    assert_eq!(found, ["folder", "folder/third"].map(PathBuf::from));

    let cut = scratch.written("cut.tar", &whole[..2_000_000]);
    let error = unpack(&cut, &scratch.at("nothing"), &Reading::default()).unwrap_err();

    assert!(matches!(error, Error::Damaged { .. }), "{error:?}");
    assert!(!scratch.at("nothing").exists());
}

#[test]
fn large_files_with_holes_come_out_of_a_plain_tar_with_their_holes() {
    const PART: usize = 700_000;

    let scratch = Scratch::new("plain-holes");
    let (entry, _) = file_in_tar("holes", "");
    let extents = [(0, PART as u64), (40 << 20, PART as u64)]
        .map(|(offset, length)| SparseExtent { offset, length })
        .to_vec();
    let sparse = Sparse {
        real_size: 64 << 20,
        extents,
    };
    let mut tar = TarWriter::new(Vec::new());

    tar.begin_sparse(&entry, &sparse).unwrap();
    tar.write_all(&[b'a'; PART]).unwrap();
    tar.write_all(&[b'b'; PART]).unwrap();
    tar.pad(2 * PART as u64).unwrap();

    let archive = scratch.written("holes.tar", &tar.finish().unwrap());
    let out = scratch.at("out");

    unpack(&archive, &out, &Reading::default()).unwrap();

    let found = fs::read(out.join("holes")).unwrap();
    let about = fs::metadata(out.join("holes")).unwrap();

    assert_eq!(found.len(), 64 << 20);
    assert!(about.blocks() * 512 < 16 << 20);
    assert!(found[..PART].iter().all(|byte| *byte == b'a'));
    assert!(found[PART..40 << 20].iter().all(|byte| *byte == 0));
    assert!(found[40 << 20..][..PART].iter().all(|byte| *byte == b'b'));
}

#[test]
fn a_single_squeezed_file_is_named_after_its_archive() {
    let scratch = Scratch::new("alone");

    for (name, bytes) in [
        ("notes.txt.gz", gzipped(b"words")),
        ("notes.txt.xz", xzipped(b"words")),
        ("notes.txt.zst", zstded(b"words")),
        ("notes.txt.bz2", bzipped(b"words")),
    ] {
        let archive = scratch.written(name, &bytes);
        let out = scratch.at(&format!("out-{name}"));

        let unpacked = unpack(&archive, &out, &Reading::default()).unwrap();

        assert_eq!(unpacked.top, Top::One("notes.txt".into()), "{name}");
        assert_eq!(fs::read_to_string(out.join("notes.txt")).unwrap(), "words");
        assert_eq!(list(&archive, &Reading::default()).unwrap()[0].size, 5);
    }
}

#[test]
fn zip_entries_squeezed_in_other_ways_are_read_and_checked() {
    let scratch = Scratch::new("methods");
    let data = b"squeeze me, squeeze me, squeeze me".repeat(20);
    let squeezed = |method: u16, packed: Vec<u8>| InZip {
        method,
        packed,
        ..InZip::stored(b"a", &data)
    };
    let lzma = {
        let options = lzma_rust2::LzmaOptions::with_preset(1);
        let mut into = lzma_rust2::LzmaWriter::new_no_header(Vec::new(), &options, true).unwrap();

        let properties = into.props();

        into.write_all(&data).unwrap();

        let mut packed = vec![9, 20, 5, 0, properties];

        packed.extend(options.dict_size.to_le_bytes());
        packed.extend(into.finish().unwrap());
        packed
    };

    for (at, entry) in [
        squeezed(14, lzma),
        squeezed(93, zstded(&data)),
        squeezed(95, xzipped(&data)),
    ]
    .into_iter()
    .enumerate()
    {
        let good = scratch.written(&format!("{at}.zip"), &zip_of(std::slice::from_ref(&entry)));
        let lying = InZip {
            crc: entry.crc ^ 1,
            ..entry
        };
        let bad = scratch.written(&format!("bad{at}.zip"), &zip_of(&[lying]));
        let out = scratch.at(&format!("out{at}"));

        unpack(&good, &out, &Reading::default()).unwrap();

        assert_eq!(fs::read(out.join("a")).unwrap(), data, "{at}");
        assert!(matches!(
            unpack(&bad, &scratch.at("bad"), &Reading::default()),
            Err(Error::Damaged { .. })
        ));
        assert!(!scratch.at("bad").exists());
    }
}

#[test]
fn old_dos_names_in_a_zip_are_read_and_backslashes_part_folders() {
    let scratch = Scratch::new("dos");
    let archive = scratch.written(
        "a.zip",
        &zip_of(&[InZip::stored(b"Gr\x81sse\\a.txt", b"1")]),
    );
    let out = scratch.at("out");

    let unpacked = unpack(&archive, &out, &Reading::default()).unwrap();

    assert_eq!(unpacked.top, Top::One("Grüsse".into()));
    assert_eq!(fs::read_to_string(out.join("Grüsse/a.txt")).unwrap(), "1");
}

fn zip_crypto(data: &[u8], password: &str) -> InZip {
    fn crc_step(crc: u32, byte: u8) -> u32 {
        (0..8).fold(crc ^ u32::from(byte), |crc, _| {
            (crc >> 1) ^ (0xedb8_8320 * (crc & 1))
        })
    }

    fn take(keys: &mut [u32; 3], byte: u8) {
        keys[0] = crc_step(keys[0], byte);
        keys[1] = keys[1]
            .wrapping_add(keys[0] & 0xff)
            .wrapping_mul(134_775_813)
            .wrapping_add(1);
        keys[2] = crc_step(keys[2], (keys[1] >> 24) as u8);
    }

    let mut keys = [0x1234_5678, 0x2345_6789, 0x3456_7890];
    let crc = crc32fast::hash(data);
    let header = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, (crc >> 24) as u8];

    for byte in password.bytes() {
        take(&mut keys, byte);
    }

    let packed = header
        .iter()
        .chain(data)
        .map(|byte| {
            let mixed = (keys[2] | 2) & 0xffff;
            let secret = ((mixed * (mixed ^ 1)) >> 8) as u8;

            take(&mut keys, *byte);
            byte ^ secret
        })
        .collect();

    InZip {
        packed,
        flags: 1,
        ..InZip::stored(b"secret.txt", data)
    }
}

fn zip_aes(data: &[u8], password: &str) -> Vec<u8> {
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .with_aes_encryption(AesMode::Aes256, password);
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));

    zip.start_file("secret.txt", options).unwrap();
    zip.write_all(data).unwrap();
    zip.finish().unwrap().into_inner()
}

fn seven_aes(data: &[u8], password: &str, hides_names: bool) -> Vec<u8> {
    let mut seven = ArchiveWriter::new(Cursor::new(Vec::new())).unwrap();

    seven.set_content_methods(vec![
        AesEncoderOptions::new(Password::new(password)).into(),
        Lzma2Options::from_level(1).into(),
    ]);
    seven.set_encrypt_header(hides_names);
    seven
        .push_archive_entry(ArchiveEntry::new_file("secret.txt"), Some(data))
        .unwrap();
    seven.finish().unwrap().into_inner()
}

#[test]
fn a_locked_archive_asks_for_its_password_and_says_when_it_is_wrong() {
    let scratch = Scratch::new("locked");
    let data = b"the quick brown fox jumps over the lazy dog";

    for (at, bytes) in [
        zip_of(&[zip_crypto(data, "right")]),
        zip_aes(data, "right"),
        seven_aes(data, "right", false),
        seven_aes(data, "right", true),
    ]
    .into_iter()
    .enumerate()
    {
        let archive = scratch.written(&format!("{at}.bin"), &bytes);
        let out = scratch.at(&format!("out{at}"));

        let with = |password: Option<&str>| {
            let password = password.map(Secret::of);
            let reading = Reading {
                password: password.as_ref(),
                ..Reading::default()
            };

            unpack(&archive, &out, &reading)
        };

        assert!(
            matches!(with(None), Err(Error::NeedsPassword { .. })),
            "{at}: {:?}",
            with(None)
        );
        assert!(!out.exists(), "{at}");

        let wrong = with(Some("wrong"));

        assert!(
            matches!(wrong, Err(Error::WrongPassword { .. })),
            "{at}: {wrong:?}"
        );
        assert!(!out.exists(), "{at}");

        with(Some("right")).unwrap();

        assert_eq!(fs::read(out.join("secret.txt")).unwrap(), data, "{at}");

        if at < 3 {
            assert!(list(&archive, &Reading::default()).unwrap()[0].is_locked);
        }
    }
}

#[test]
fn packing_leaves_out_what_is_no_file_and_never_takes_itself_in() {
    let scratch = Scratch::new("special");
    let tree = scratch.at("tree");

    fs::create_dir(&tree).unwrap();
    fs::write(tree.join("a"), "1").unwrap();

    let _listening = UnixListener::bind(tree.join("socket")).unwrap();
    let archive = tree.join("made.zip");

    let left_out = pack(
        std::slice::from_ref(&tree),
        &archive,
        Format::Zip,
        None,
        &Heard::default(),
    )
    .unwrap();

    assert_eq!(left_out.len(), 1);
    assert_eq!(left_out[0].why, Why::Device);

    let names: Vec<_> = list(&archive, &Reading::default())
        .unwrap()
        .into_iter()
        .map(|listed| listed.name)
        .collect();

    assert_eq!(names, [PathBuf::from("tree/"), PathBuf::from("tree/a")]);
}

#[test]
fn two_things_of_one_name_from_different_folders_are_both_packed() {
    let scratch = Scratch::new("twins");

    for folder in ["one", "two"] {
        fs::create_dir(scratch.at(folder)).unwrap();
        fs::write(scratch.at(folder).join("a.txt"), folder).unwrap();
    }

    for format in Format::ALL {
        let archive = scratch.at(&format!("made{}", format.ending()));
        let out = scratch.at(&format!("out{}", format.ending()));
        let sources = [scratch.at("one/a.txt"), scratch.at("two/a.txt")];

        pack(&sources, &archive, format, None, &Heard::default()).unwrap();
        unpack(&archive, &out, &Reading::default()).unwrap();

        assert_eq!(fs::read_to_string(out.join("a.txt")).unwrap(), "one");
        assert_eq!(fs::read_to_string(out.join("a (2).txt")).unwrap(), "two");
    }
}

#[test]
fn packing_that_is_stopped_or_cannot_be_done_leaves_no_archive() {
    let scratch = Scratch::new("unpacked");
    let tree = a_tree(&scratch);

    for format in Format::ALL {
        let archive = scratch.at(&format!("made{}", format.ending()));
        let stopped = Heard::stopping_after(1);

        let packed = pack(
            std::slice::from_ref(&tree),
            &archive,
            format,
            None,
            &stopped,
        );

        assert!(
            matches!(packed, Err(Error::Stopped)),
            "{format:?} {packed:?}"
        );
        assert!(!archive.exists());

        let missing = [scratch.at("nowhere")];

        assert!(matches!(
            pack(&missing, &archive, format, None, &Heard::default()),
            Err(Error::Read { .. })
        ));
        assert!(!archive.exists());
    }

    let taken = scratch.written("taken.zip", b"kept");

    assert!(matches!(
        pack(&[tree], &taken, Format::Zip, None, &Heard::default()),
        Err(Error::Written { .. })
    ));
    assert_eq!(fs::read(taken).unwrap(), b"kept");
}
