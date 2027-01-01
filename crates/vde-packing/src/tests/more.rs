use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::Command,
};

use aes::{
    Aes256,
    cipher::{BlockCipherEncrypt, KeyInit},
};
use hmac::{Hmac, Mac};
use sha1::Sha1;
use vde_core::Secret;
use zip::ZipArchive;

use super::{
    Heard, InZip, everything_below, file_in_tar, gzipped, tar_of, xzipped, zip_of, zstded,
};
use crate::{
    Change, Error, Format, Kind, Level, Packing, Reading, Unwatched, edit, list, list_each, pack,
    pack_with, read_entries, scratch::Scratch, test, unpack, unpack_chosen,
};

fn has_tool(name: &str) -> bool {
    Command::new(name).arg("--version").output().is_ok()
        || Command::new(name).arg("--help").output().is_ok()
}

fn make_sparse_file(path: &Path) -> Vec<(u64, &'static [u8])> {
    let chunks: Vec<(u64, &'static [u8])> = vec![
        (0, b"START-BLOCK"),
        (512 * 1024, b"SECOND-BLOCK"),
        (1024 * 1024, b"THIRD-BLOCK"),
        (2 * 1024 * 1024, b"FOURTH-BLOCK"),
        (3 * 1024 * 1024, b"FIFTH-BLOCK"),
        (4 * 1024 * 1024, b"SIXTH-BLOCK"),
    ];
    let mut file = File::create(path).unwrap();

    for (offset, bytes) in &chunks {
        file.seek(SeekFrom::Start(*offset)).unwrap();
        file.write_all(bytes).unwrap();
    }

    file.set_len(5 * 1024 * 1024).unwrap();
    chunks
}

fn assert_sparse_matches(path: &Path, chunks: &[(u64, &[u8])], real_size: u64) {
    let about = fs::metadata(path).unwrap();

    assert_eq!(about.len(), real_size);
    assert!(
        about.blocks() * 512 < real_size / 2,
        "holes were not kept: blocks={} size={}",
        about.blocks() * 512,
        real_size
    );

    let mut file = File::open(path).unwrap();

    for (offset, expected) in chunks {
        let mut buf = vec![0; expected.len()];

        file.seek(SeekFrom::Start(*offset)).unwrap();
        file.read_exact(&mut buf).unwrap();

        assert_eq!(buf.as_slice(), *expected, "at offset {offset}");
    }

    let mut hole = vec![0; 4096];

    file.seek(SeekFrom::Start(64 * 1024)).unwrap();
    file.read_exact(&mut hole).unwrap();

    assert!(hole.iter().all(|byte| *byte == 0));

    file.seek(SeekFrom::Start(real_size - 4096)).unwrap();
    file.read_exact(&mut hole).unwrap();

    assert!(hole.iter().all(|byte| *byte == 0));
}

fn tar_header_with_checksum(mut header: [u8; 512]) -> [u8; 512] {
    header[148..156].fill(b' ');

    let sum: u64 = header.iter().map(|byte| u64::from(*byte)).sum();
    let digits = format!("{sum:06o}");

    header[148..154].copy_from_slice(digits.as_bytes());
    header[154] = 0;
    header[155] = b' ';
    header
}

fn octal_field(dst: &mut [u8], value: u64) {
    let width = dst.len() - 1;
    let text = format!("{value:0width$o}");

    dst[..width].copy_from_slice(&text.as_bytes()[text.len() - width..]);
}

fn pax_record(key: &str, value: &str) -> Vec<u8> {
    let body = key.len() + value.len() + 3;
    let mut len = body + body.to_string().len();

    if body + len.to_string().len() != len {
        len = body + len.to_string().len();
    }

    format!("{len} {key}={value}\n").into_bytes()
}

fn build_pax_header_block(records: &[u8]) -> Vec<u8> {
    let mut header = [0_u8; 512];

    header[..9].copy_from_slice(b"PaxHeader");
    octal_field(&mut header[100..108], 0o644);
    octal_field(&mut header[124..136], records.len() as u64);
    header[156] = b'x';
    header[257..265].copy_from_slice(b"ustar\x0000");

    let mut out = tar_header_with_checksum(header).to_vec();

    out.extend_from_slice(records);

    let rem = records.len() % 512;

    if rem != 0 {
        out.extend(std::iter::repeat_n(0, 512 - rem));
    }

    out
}

fn pbkdf2_sha1(password: &[u8], salt: &[u8], out: &mut [u8]) {
    let base = Hmac::<Sha1>::new_from_slice(password).unwrap();

    for (index, chunk) in out.chunks_mut(20).enumerate() {
        let mut mac = base.clone();

        mac.update(salt);
        mac.update(&((index + 1) as u32).to_be_bytes());

        let mut u = mac.finalize().into_bytes();

        let mut acc = u;

        for _ in 1..1000 {
            let mut mac = base.clone();

            mac.update(&u);
            u = mac.finalize().into_bytes();

            for (d, s) in acc.iter_mut().zip(u.iter()) {
                *d ^= *s;
            }
        }

        chunk.copy_from_slice(&acc[..chunk.len()]);
    }
}

pub(super) fn zip_with_aes_method(
    name: &[u8],
    method: u16,
    compressed: &[u8],
    uncompressed_size: u32,
    crc: u32,
    password: &str,
    ae_version: u16,
) -> Vec<u8> {
    let salt = [0x42_u8; 16];
    let mut derived = [0_u8; 66];

    pbkdf2_sha1(password.as_bytes(), &salt, &mut derived);

    let enc_key = &derived[..32];
    let hmac_key = &derived[32..64];
    let verify = &derived[64..66];
    let cipher = Aes256::new_from_slice(enc_key).unwrap();
    let mut ciphertext = compressed.to_vec();

    for (counter, chunk) in (1_u128..).zip(ciphertext.chunks_mut(16)) {
        let mut block = aes::Block::from(counter.to_le_bytes());

        cipher.encrypt_block(&mut block);

        for (dst, key) in chunk.iter_mut().zip(block.iter()) {
            *dst ^= *key;
        }
    }

    let mut mac = Hmac::<Sha1>::new_from_slice(hmac_key).unwrap();

    mac.update(&ciphertext);

    let auth = mac.finalize().into_bytes();
    let mut payload = Vec::new();

    payload.extend_from_slice(&salt);
    payload.extend_from_slice(verify);
    payload.extend_from_slice(&ciphertext);
    payload.extend_from_slice(&auth[..10]);

    let mut extra = Vec::new();

    extra.extend_from_slice(&0x9901_u16.to_le_bytes());
    extra.extend_from_slice(&7_u16.to_le_bytes());
    extra.extend_from_slice(&ae_version.to_le_bytes());
    extra.extend_from_slice(b"AE");
    extra.push(3);
    extra.extend_from_slice(&method.to_le_bytes());

    let stored_crc = if ae_version == 2 { 0 } else { crc };
    let mut bytes = Vec::new();
    let mut directory = Vec::new();

    let common = |out: &mut Vec<u8>| {
        for value in [51_u16, 1, 99, 0, 0x0021] {
            out.extend_from_slice(&value.to_le_bytes());
        }

        out.extend_from_slice(&stored_crc.to_le_bytes());
        out.extend_from_slice(&u32::try_from(payload.len()).unwrap().to_le_bytes());
        out.extend_from_slice(&uncompressed_size.to_le_bytes());
        out.extend_from_slice(&u16::try_from(name.len()).unwrap().to_le_bytes());
        out.extend_from_slice(&u16::try_from(extra.len()).unwrap().to_le_bytes());
    };

    bytes.extend_from_slice(b"PK\x03\x04");
    common(&mut bytes);
    bytes.extend_from_slice(name);
    bytes.extend_from_slice(&extra);
    bytes.extend_from_slice(&payload);

    let dir_offset = u32::try_from(bytes.len()).unwrap();

    directory.extend_from_slice(b"PK\x01\x02");
    directory.extend_from_slice(&((3_u16 << 8) | 63).to_le_bytes());
    common(&mut directory);
    directory.extend_from_slice(&[0; 6]);
    directory.extend_from_slice(&(0o100_644_u32 << 16).to_le_bytes());
    directory.extend_from_slice(&0_u32.to_le_bytes());
    directory.extend_from_slice(name);
    directory.extend_from_slice(&extra);

    bytes.extend_from_slice(&directory);
    bytes.extend_from_slice(b"PK\x05\x06");

    for value in [0_u16, 0, 1, 1] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }

    bytes.extend_from_slice(&u32::try_from(directory.len()).unwrap().to_le_bytes());
    bytes.extend_from_slice(&dir_offset.to_le_bytes());
    bytes.extend_from_slice(&0_u16.to_le_bytes());
    bytes
}

fn zip_crypto_with_method(
    name: &[u8],
    method: u16,
    compressed: &[u8],
    uncompressed_size: u32,
    crc: u32,
    password: &str,
) -> InZip {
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
    let header = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, (crc >> 24) as u8];

    for byte in password.bytes() {
        take(&mut keys, byte);
    }

    let packed = header
        .iter()
        .chain(compressed)
        .map(|byte| {
            let mixed = (keys[2] | 2) & 0xffff;
            let secret = ((mixed * (mixed ^ 1)) >> 8) as u8;

            take(&mut keys, *byte);
            byte ^ secret
        })
        .collect();

    InZip {
        name: name.to_vec(),
        method,
        packed,
        size: uncompressed_size,
        crc,
        mode: 0o100_644,
        flags: 1,
    }
}

fn lzma_zip_payload(data: &[u8]) -> Vec<u8> {
    let options = lzma_rust2::LzmaOptions::with_preset(1);
    let mut into = lzma_rust2::LzmaWriter::new_no_header(Vec::new(), &options, true).unwrap();

    let properties = into.props();

    into.write_all(data).unwrap();

    let mut packed = vec![9, 20, 5, 0, properties];

    packed.extend(options.dict_size.to_le_bytes());
    packed.extend(into.finish().unwrap());
    packed
}

#[test]
fn gnu_and_pax_sparse_tars_from_tar_and_bsdtar_keep_their_holes() {
    let scratch = Scratch::new("sparse-tools");
    let source = scratch.at("holes.bin");
    let chunks = make_sparse_file(&source);
    let real_size = 5 * 1024 * 1024;
    let mut cases: Vec<(&str, PathBuf)> = Vec::new();

    if has_tool("tar") {
        for (label, args) in [
            ("gnu", &["-S", "--format=gnu", "-cf"][..]),
            (
                "pax00",
                &["-S", "--format=posix", "--sparse-version=0.0", "-cf"][..],
            ),
            (
                "pax01",
                &["-S", "--format=posix", "--sparse-version=0.1", "-cf"][..],
            ),
            (
                "pax10",
                &["-S", "--format=posix", "--sparse-version=1.0", "-cf"][..],
            ),
        ] {
            let archive = scratch.at(&format!("{label}.tar"));
            let status = Command::new("tar")
                .args(args)
                .arg(&archive)
                .arg("-C")
                .arg(scratch.at("."))
                .arg("holes.bin")
                .status()
                .unwrap();

            assert!(status.success(), "{label}");

            cases.push((label, archive));
        }
    }

    if has_tool("bsdtar") {
        let archive = scratch.at("bsdtar-pax.tar");
        let status = Command::new("bsdtar")
            .args(["--format=pax", "-cf"])
            .arg(&archive)
            .arg("-C")
            .arg(scratch.at("."))
            .arg("holes.bin")
            .status()
            .unwrap();

        assert!(status.success());

        cases.push(("bsdtar-pax", archive));
    }

    assert!(!cases.is_empty(), "neither tar nor bsdtar is installed");

    for (label, archive) in cases {
        let listed = list(&archive, &Reading::default()).unwrap();

        assert_eq!(listed.len(), 1, "{label}");
        assert_eq!(listed[0].name, PathBuf::from("holes.bin"), "{label}");
        assert_eq!(listed[0].size, real_size, "{label}");

        let out = scratch.at(&format!("out-{label}"));

        unpack(&archive, &out, &Reading::default()).unwrap();
        assert_sparse_matches(&out.join("holes.bin"), &chunks, real_size);

        let verified = test(&archive, &Reading::default()).unwrap();

        assert_eq!(verified, 1, "{label}");

        let preview = read_entries(
            &archive,
            &|name| name == Path::new("holes.bin"),
            &Reading::default(),
            32,
            32,
        )
        .unwrap();

        assert_eq!(preview.len(), 1, "{label}");
        assert!(preview[0].1.starts_with(b"START-BLOCK"), "{label}");
    }
}

#[test]
fn hostile_sparse_tars_are_refused_with_bounded_memory() {
    let scratch = Scratch::new("sparse-hostile");

    let mut overlapping = build_pax_header_block(
        &[
            pax_record("GNU.sparse.size", "8192"),
            pax_record("GNU.sparse.numblocks", "2"),
            pax_record("GNU.sparse.map", "0,512,256,512"),
        ]
        .concat(),
    );
    let mut file_header = [0_u8; 512];

    file_header[..4].copy_from_slice(b"evil");
    octal_field(&mut file_header[100..108], 0o644);
    octal_field(&mut file_header[124..136], 1024);
    file_header[156] = b'0';
    file_header[257..265].copy_from_slice(b"ustar\x0000");
    overlapping.extend_from_slice(&tar_header_with_checksum(file_header));
    overlapping.extend(std::iter::repeat_n(b'a', 1024));
    overlapping.extend(std::iter::repeat_n(0, 1024));

    let bad = scratch.written("overlap.tar", &overlapping);

    assert!(matches!(
        unpack(&bad, &scratch.at("out-overlap"), &Reading::default()),
        Err(Error::Damaged { .. })
    ));

    let mut unsupported = build_pax_header_block(
        &[
            pax_record("GNU.sparse.major", "2"),
            pax_record("GNU.sparse.minor", "0"),
            pax_record("GNU.sparse.realsize", "4096"),
            pax_record("GNU.sparse.name", "future.bin"),
        ]
        .concat(),
    );

    unsupported.extend_from_slice(&tar_header_with_checksum(file_header));
    unsupported.extend(std::iter::repeat_n(0, 2048));

    let future = scratch.written("future.tar", &unsupported);

    assert!(matches!(
        unpack(&future, &scratch.at("out-future"), &Reading::default()),
        Err(Error::Sparse { .. })
    ));

    let mut gnu_bomb = [0_u8; 512];

    gnu_bomb[..4].copy_from_slice(b"bomb");
    octal_field(&mut gnu_bomb[100..108], 0o644);
    octal_field(&mut gnu_bomb[124..136], 0);
    gnu_bomb[156] = b'S';
    gnu_bomb[257..265].copy_from_slice(b"ustar  \0");
    gnu_bomb[482] = 1;
    octal_field(&mut gnu_bomb[483..495], 4096);

    let mut bomb_bytes = tar_header_with_checksum(gnu_bomb).to_vec();
    let mut ext = [0_u8; 512];

    ext[504] = 1;

    for _ in 0..4100 {
        bomb_bytes.extend_from_slice(&ext);
    }

    let bomb_path = scratch.written("gnu-bomb.tar", &bomb_bytes);

    assert!(matches!(
        unpack(&bomb_path, &scratch.at("out-bomb"), &Reading::default()),
        Err(Error::Damaged { .. })
    ));
}

#[test]
fn locked_zip_entries_squeezed_by_lzma_xz_and_zstd_are_read_and_verified() {
    let scratch = Scratch::new("locked-methods");
    let data = b"secret repeated payload for zip compression methods ".repeat(30);
    let crc = crc32fast::hash(&data);
    let size = u32::try_from(data.len()).unwrap();
    let payloads = [
        ("lzma", 14_u16, lzma_zip_payload(&data)),
        ("zstd", 93_u16, zstded(&data)),
        ("xz", 95_u16, xzipped(&data)),
    ];

    for (label, method, compressed) in payloads {
        for version in [1_u16, 2_u16] {
            let bytes = zip_with_aes_method(
                b"secret.txt",
                method,
                &compressed,
                size,
                crc,
                "open-sesame",
                version,
            );
            let archive = scratch.written(&format!("{label}-ae{version}.zip"), &bytes);
            let out = scratch.at(&format!("out-{label}-ae{version}"));
            let right = Secret::of("open-sesame");
            let wrong = Secret::of("nope");

            assert!(matches!(
                unpack(&archive, &out, &Reading::default()),
                Err(Error::NeedsPassword { .. })
            ));
            assert!(matches!(
                unpack(
                    &archive,
                    &out,
                    &Reading {
                        password: Some(&wrong),
                        ..Reading::default()
                    }
                ),
                Err(Error::WrongPassword { .. })
            ));

            unpack(
                &archive,
                &out,
                &Reading {
                    password: Some(&right),
                    ..Reading::default()
                },
            )
            .unwrap();

            assert_eq!(
                fs::read(out.join("secret.txt")).unwrap(),
                data,
                "{label} AE-{version}"
            );

            let mut tampered = bytes.clone();
            let at = 30 + b"secret.txt".len() + 11 + 18 + 4;

            tampered[at] ^= 0xff;

            let bad = scratch.written(&format!("bad-{label}-ae{version}.zip"), &tampered);

            assert!(
                unpack(
                    &bad,
                    &scratch.at(&format!("out-bad-{label}-ae{version}")),
                    &Reading {
                        password: Some(&right),
                        ..Reading::default()
                    }
                )
                .is_err(),
                "{label} AE-{version} tamper"
            );
        }

        let crypto_entry =
            zip_crypto_with_method(b"secret.txt", method, &compressed, size, crc, "open-sesame");
        let archive = scratch.written(&format!("{label}-crypto.zip"), &zip_of(&[crypto_entry]));
        let out = scratch.at(&format!("out-{label}-crypto"));
        let right = Secret::of("open-sesame");
        let wrong = Secret::of("wrong");

        assert!(matches!(
            unpack(&archive, &out, &Reading::default()),
            Err(Error::NeedsPassword { .. })
        ));
        assert!(matches!(
            unpack(
                &archive,
                &out,
                &Reading {
                    password: Some(&wrong),
                    ..Reading::default()
                }
            ),
            Err(Error::WrongPassword { .. })
        ));

        unpack(
            &archive,
            &out,
            &Reading {
                password: Some(&right),
                ..Reading::default()
            },
        )
        .unwrap();

        assert_eq!(
            fs::read(out.join("secret.txt")).unwrap(),
            data,
            "{label} zipcrypto"
        );
    }

    if has_tool("7z") {
        let plain = scratch.written("plain.txt", &data);
        let zip_lzma = scratch.at("7z-lzma-aes.zip");

        let status = Command::new("7z")
            .args([
                "a",
                "-tzip",
                "-mm=LZMA",
                "-mem=AES256",
                "-pToolSecret",
                "-y",
            ])
            .arg(&zip_lzma)
            .arg(&plain)
            .status()
            .unwrap();

        if status.success() {
            let right = Secret::of("ToolSecret");
            let out = scratch.at("out-7z-lzma-aes");

            unpack(
                &zip_lzma,
                &out,
                &Reading {
                    password: Some(&right),
                    ..Reading::default()
                },
            )
            .unwrap();

            assert_eq!(fs::read(out.join("plain.txt")).unwrap(), data);
        }
    }
}

#[test]
fn password_protected_zip_uses_winzip_aes256_ae2_and_7z_hides_names() {
    let scratch = Scratch::new("pack-password");
    let source = scratch.written(
        "diary.txt",
        &b"a longer secret entry well past twenty bytes for AE-2 check ".repeat(10),
    );
    let password = Secret::of("correct-horse-battery");
    let wrong = Secret::of("wrong-password");

    let zip_path = scratch.at("locked.zip");

    pack_with(
        std::slice::from_ref(&source),
        &zip_path,
        &Packing {
            format: Format::Zip,
            level: Level::Small,
            password: Some(&password),
            owner: None,
            watching: &Unwatched,
        },
    )
    .unwrap();

    {
        let mut archive = ZipArchive::new(File::open(&zip_path).unwrap()).unwrap();

        let entry = archive.by_index_raw(0).unwrap();

        assert!(entry.encrypted());
        assert_eq!(entry.crc32(), 0, "AE-2 must set CRC32 to 0");

        let extra = entry.extra_data().unwrap();
        let mut found_ae2 = false;
        let mut slice = extra.as_slice();

        while slice.len() >= 4 {
            let id = u16::from_le_bytes([slice[0], slice[1]]);
            let len = usize::from(u16::from_le_bytes([slice[2], slice[3]]));
            let body = &slice[4..4 + len];

            if id == 0x9901 && len >= 7 && &body[2..4] == b"AE" {
                let version = u16::from_le_bytes([body[0], body[1]]);
                let strength = body[4];

                assert_eq!(version, 2, "must be WinZip AE-2");
                assert_eq!(strength, 3, "must be AES-256");

                found_ae2 = true;
            }

            slice = &slice[4 + len..];
        }

        assert!(found_ae2, "missing WinZip AES extra field");
    }

    assert!(matches!(
        unpack(&zip_path, &scratch.at("z-none"), &Reading::default()),
        Err(Error::NeedsPassword { .. })
    ));
    assert!(matches!(
        unpack(
            &zip_path,
            &scratch.at("z-wrong"),
            &Reading {
                password: Some(&wrong),
                ..Reading::default()
            }
        ),
        Err(Error::WrongPassword { .. })
    ));

    unpack(
        &zip_path,
        &scratch.at("z-ok"),
        &Reading {
            password: Some(&password),
            ..Reading::default()
        },
    )
    .unwrap();

    assert_eq!(
        fs::read(scratch.at("z-ok/diary.txt")).unwrap(),
        fs::read(&source).unwrap()
    );

    if has_tool("7z") {
        let status = Command::new("7z")
            .args(["t", "-pcorrect-horse-battery", "-y"])
            .arg(&zip_path)
            .status()
            .unwrap();

        assert!(status.success(), "7z failed to verify our AES-256 AE-2 zip");
    }

    let seven_path = scratch.at("locked.7z");

    pack_with(
        std::slice::from_ref(&source),
        &seven_path,
        &Packing {
            format: Format::SevenZip,
            level: Level::Normal,
            password: Some(&password),
            owner: None,
            watching: &Unwatched,
        },
    )
    .unwrap();

    assert!(matches!(
        list(&seven_path, &Reading::default()),
        Err(Error::NeedsPassword { .. })
    ));
    assert!(matches!(
        list(
            &seven_path,
            &Reading {
                password: Some(&wrong),
                ..Reading::default()
            }
        ),
        Err(Error::WrongPassword { .. })
    ));

    let listed = list(
        &seven_path,
        &Reading {
            password: Some(&password),
            ..Reading::default()
        },
    )
    .unwrap();

    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, PathBuf::from("diary.txt"));

    if has_tool("7z") {
        let status = Command::new("7z")
            .args(["t", "-pcorrect-horse-battery", "-y"])
            .arg(&seven_path)
            .status()
            .unwrap();

        assert!(status.success(), "7z failed to verify our locked 7z");
    }

    for format in [Format::TarGzip, Format::TarXz] {
        assert!(matches!(
            pack_with(
                std::slice::from_ref(&source),
                &scratch.at(&format!("no-pass{}", format.ending())),
                &Packing {
                    format,
                    level: Level::Normal,
                    password: Some(&password),
                    owner: None,
                    watching: &Unwatched,
                }
            ),
            Err(Error::PasswordNotSupported { .. })
        ));
    }
}

#[test]
fn streaming_list_selective_unpack_preview_test_and_edit_all_work() {
    let scratch = Scratch::new("archive-ops");
    let root = scratch.at("src");

    fs::create_dir_all(root.join("sub")).unwrap();
    fs::write(root.join("keep.txt"), "keep me").unwrap();
    fs::write(root.join("drop.txt"), "drop me").unwrap();
    fs::write(root.join("sub/photo.jpg"), "JPEGDATA1234567890").unwrap();

    let extra = scratch.written("added.txt", b"brand new file");

    for format in Format::ALL {
        let archive = scratch.at(&format!("box{}", format.ending()));

        pack(
            std::slice::from_ref(&root),
            &archive,
            format,
            None,
            &Heard::default(),
        )
        .unwrap();

        let mut stopped_after_two = Vec::new();

        list_each(&archive, &Reading::default(), &mut |entry| {
            stopped_after_two.push(entry.name);
            stopped_after_two.len() < 2
        })
        .unwrap();

        assert_eq!(stopped_after_two.len(), 2, "{format:?}");

        let only = scratch.at(&format!("only{}", format.ending()));

        unpack_chosen(
            &archive,
            &only,
            &Reading::default(),
            &[PathBuf::from("src/sub/photo.jpg")],
        )
        .unwrap();

        assert_eq!(
            fs::read_to_string(only.join("src/sub/photo.jpg")).unwrap(),
            "JPEGDATA1234567890"
        );
        assert!(!only.join("src/keep.txt").exists());

        let preview = read_entries(
            &archive,
            &|path| path == Path::new("src/sub/photo.jpg"),
            &Reading::default(),
            8,
            16,
        )
        .unwrap();

        assert_eq!(
            preview,
            [(PathBuf::from("src/sub/photo.jpg"), b"JPEGDATA".to_vec())]
        );

        assert_eq!(
            test(&archive, &Reading::default()).unwrap(),
            3,
            "{format:?}"
        );

        let edited = scratch.at(&format!("edited{}", format.ending()));

        edit(
            &archive,
            &edited,
            &[
                Change::Remove(vec![PathBuf::from("src/drop.txt")]),
                Change::Rename {
                    from: PathBuf::from("src/keep.txt"),
                    to: PathBuf::from("src/kept.txt"),
                },
                Change::NewFolder(PathBuf::from("src/empty")),
                Change::Add {
                    sources: vec![extra.clone()],
                    into: PathBuf::from("src/sub"),
                },
            ],
            &Reading::default(),
            Level::Fast,
        )
        .unwrap();

        let out = scratch.at(&format!("edited-out{}", format.ending()));

        unpack(&edited, &out, &Reading::default()).unwrap();

        let found = everything_below(&out);

        assert!(
            found.contains_key(&PathBuf::from("src/kept.txt")),
            "{format:?}"
        );
        assert!(
            !found.contains_key(&PathBuf::from("src/drop.txt")),
            "{format:?}"
        );
        assert!(
            found.contains_key(&PathBuf::from("src/empty")),
            "{format:?}"
        );
        assert_eq!(
            fs::read_to_string(out.join("src/sub/added.txt")).unwrap(),
            "brand new file"
        );
    }

    let alone = scratch.written("solo.txt.gz", &gzipped(b"hello"));

    assert!(!Kind::of(&alone).unwrap().unwrap().can_edit());
    assert!(matches!(
        edit(
            &alone,
            &scratch.at("solo-edited.gz"),
            &[],
            &Reading::default(),
            Level::Normal
        ),
        Err(Error::CannotEdit { .. })
    ));
}

#[test]
fn archives_made_by_zip_and_7z_and_tar_tools_are_unpacked() {
    let scratch = Scratch::new("cli-interop");
    let sample = scratch.written("hello.txt", b"greetings from external tools");

    if has_tool("zip") {
        let archive = scratch.at("from-zip.zip");
        let status = Command::new("zip")
            .args(["-j", "-q"])
            .arg(&archive)
            .arg(&sample)
            .status()
            .unwrap();

        assert!(status.success());

        let out = scratch.at("out-zip");

        unpack(&archive, &out, &Reading::default()).unwrap();

        assert_eq!(
            fs::read(out.join("hello.txt")).unwrap(),
            b"greetings from external tools"
        );
    }

    if has_tool("7z") {
        let archive = scratch.at("from-7z.7z");
        let status = Command::new("7z")
            .args(["a", "-mhe=on", "-pCliPass", "-y"])
            .arg(&archive)
            .arg(&sample)
            .status()
            .unwrap();

        assert!(status.success());

        let out = scratch.at("out-7z");
        let pass = Secret::of("CliPass");

        unpack(
            &archive,
            &out,
            &Reading {
                password: Some(&pass),
                ..Reading::default()
            },
        )
        .unwrap();

        assert_eq!(
            fs::read(out.join("hello.txt")).unwrap(),
            b"greetings from external tools"
        );
    }

    let tar = scratch.written("plain.tar", &tar_of(&[file_in_tar("a.txt", "ok")]));

    assert_eq!(test(&tar, &Reading::default()).unwrap(), 1);
}
