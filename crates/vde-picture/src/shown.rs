use std::{fs, path::Path};

use vde_core::{Pixels, Rect, Size, covering};

use crate::{
    colour::tests::p3_profile_that_says_what_it_is,
    cutting::{Coding, cut_out},
    decoded, look,
    made::{
        coloured, extended_header, lossless_chunk, profile_segments, scratch, segment, small_png,
        webp_of, zlib,
    },
    made_small, made_small_outside,
    outside::Cut,
    preview, preview_of, read, read_outside,
    shot::ExifColours,
    turn::Turn,
    written::{Format, write_a_png},
};

const SIDE: u32 = 64;
const STORED: [u8; 3] = [200, 100, 50];
const IN_SRGB: [u8; 4] = [30, 93, 215, 255];
const LINEAR_IN_SRGB: [u8; 4] = [122, 167, 228, 255];

fn iccp() -> ([u8; 4], Vec<u8>) {
    let packed = zlib(&p3_profile_that_says_what_it_is());

    (*b"iCCP", [&b"p3\0\0"[..], &packed].concat())
}

fn tiff(orientation: u16) -> Vec<u8> {
    [
        &b"II*\0\x08\0\0\0\x01\0"[..],
        &[0x12, 0x01, 3, 0, 1, 0, 0, 0],
        &orientation.to_le_bytes(),
        &[0; 6],
    ]
    .concat()
}

fn of_every_way_in(path: &Path) -> Vec<(&'static str, Pixels)> {
    let bytes = fs::read(path).unwrap();
    let outside = read_outside(path, SIDE, false).unwrap();

    vec![
        ("read", read(path, SIDE).unwrap()),
        ("read outside", outside.copied()),
        ("preview", preview(path, SIDE, false).unwrap()),
        ("preview far away", preview(path, SIDE, true).unwrap()),
        ("preview of bytes", preview_of(&bytes, path, SIDE).unwrap()),
        ("made small", made_small(&bytes, SIDE).unwrap().pixels),
        ("looked at", look(path, SIDE).unwrap().pixels),
    ]
}

fn square_of(pixels: &Pixels) -> Pixels {
    let side = SIDE.cast_signed();

    covering(
        pixels,
        Size {
            width: side,
            height: side,
        },
    )
}

fn pictures_of_a_colour() -> [(&'static str, Vec<u8>, [u8; 4]); 5] {
    let two = [[200, 100, 50, 255]; 2].concat();
    let code_points = (*b"cICP", vec![12, 13, 0, 1]);
    let linear = (*b"gAMA", 100_000_u32.to_be_bytes().to_vec());
    let webp = webp_of(&[
        extended_header(0x20, 2, 1),
        (*b"ICCP", p3_profile_that_says_what_it_is()),
        (*b"VP8L", lossless_chunk(2, 1, &two)[8..].to_vec()),
    ]);
    let jpeg = coloured(
        16,
        8,
        &profile_segments(&p3_profile_that_says_what_it_is(), 2),
        [124, 86, 182],
    );
    let jpeg_in_srgb = decoded(&jpeg, SIDE).unwrap().bytes[..4].try_into().unwrap();

    [
        ("a profile in a PNG", small_png(&[iccp()], STORED), IN_SRGB),
        ("code points", small_png(&[code_points], STORED), IN_SRGB),
        ("a gamma", small_png(&[linear], STORED), LINEAR_IN_SRGB),
        ("a profile in a WebP", webp, IN_SRGB),
        ("a profile in a JPEG", jpeg, jpeg_in_srgb),
    ]
}

#[test]
fn every_way_of_reading_a_picture_shows_it_in_srgb() {
    let folder = scratch("shown-in-srgb");
    let path = folder.join("picture");

    for (name, bytes, expected) in pictures_of_a_colour() {
        fs::write(&path, bytes).unwrap();

        for (way, pixels) in of_every_way_in(&path) {
            assert_eq!(pixels.bytes[..4], expected, "{name}: {way}");
        }

        let cut = made_small_outside(&path, SIDE, Cut::Square).unwrap();
        let in_a_circle = made_small_outside(&path, SIDE, Cut::Round).unwrap();
        let middle = (SIDE * SIDE / 2 + SIDE / 2) as usize * 4;

        for (way, pixels) in [("cut", cut), ("round", in_a_circle)] {
            assert_eq!(pixels.bytes[middle..][..4], expected, "{name}: {way}");
        }
    }

    let plain = coloured(16, 8, &[], [124, 86, 182]);
    let [_, _, _, _, (_, _, corrected)] = pictures_of_a_colour();

    assert_ne!(decoded(&plain, SIDE).unwrap().bytes[..4], corrected);

    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn every_way_of_reading_a_picture_stands_it_as_the_camera_was_held() {
    let folder = scratch("shown-upright");
    let path = folder.join("picture");
    let rgb = [
        [250, 0, 0],
        [0, 250, 0],
        [0, 0, 250],
        [90, 90, 90],
        [30, 30, 30],
        [200, 200, 200],
    ];
    let rgba: Vec<u8> = rgb
        .iter()
        .flat_map(|[red, green, blue]| [*red, *green, *blue, 255])
        .collect();
    let rows: Vec<u8> = rgb
        .chunks(3)
        .flat_map(|row| [vec![0], row.concat()].concat())
        .collect();
    let png = |orientation: u16| {
        crate::made::png_of(&[
            crate::made::png_header(3, 2, 8, 2),
            (*b"eXIf", tiff(orientation)),
            (*b"IDAT", zlib(&rows)),
            (*b"IEND", Vec::new()),
        ])
    };
    let webp = |orientation: u16| {
        webp_of(&[
            extended_header(0x08, 3, 2),
            (*b"VP8L", lossless_chunk(3, 2, &rgba)[8..].to_vec()),
            (*b"EXIF", tiff(orientation)),
        ])
    };
    let jpeg = |orientation: u16| {
        let exif = [&b"Exif\0\0"[..], &tiff(orientation)].concat();

        crate::made::painted(16, 8, &[segment(0xe1, &exif)], |x, _| {
            if x == 0 { 228 } else { 28 }
        })
    };

    for (name, of) in [
        ("PNG", &png as &dyn Fn(u16) -> Vec<u8>),
        ("WebP", &webp),
        ("JPEG", &jpeg),
    ] {
        let as_stored = decoded(&of(1), SIDE).unwrap();

        for orientation in 1..=8 {
            let upright = Turn::of(u32::from(orientation)).applied(as_stored.clone());

            fs::write(&path, of(orientation)).unwrap();

            for (way, pixels) in of_every_way_in(&path) {
                assert_eq!(pixels, upright, "{name} {orientation}: {way}");
            }

            let cut = made_small_outside(&path, SIDE, Cut::Square).unwrap();

            assert_eq!(cut, square_of(&upright), "{name} {orientation}: cut");
        }
    }

    fs::remove_dir_all(folder).unwrap();
}

fn exif_of_adobe_rgb() -> Vec<u8> {
    let entry = |number: u16, kind: u16, count: u32, value: [u8; 4]| {
        [
            &number.to_le_bytes()[..],
            &kind.to_le_bytes(),
            &count.to_le_bytes(),
            &value,
        ]
        .concat()
    };
    let one = |entry: Vec<u8>| [&1_u16.to_le_bytes()[..], &entry, &[0; 4]].concat();

    segment(
        0xe1,
        &[
            &b"Exif\0\0II*\0"[..],
            &8_u32.to_le_bytes(),
            &one(entry(0x8769, 4, 1, 26_u32.to_le_bytes())),
            &one(entry(0xa005, 4, 1, 44_u32.to_le_bytes())),
            &one(entry(0x0001, 2, 4, *b"R03\0")),
        ]
        .concat(),
    )
}

#[test]
fn a_camera_jpeg_that_says_adobe_rgb_by_exif_alone_keeps_saying_it_when_cut_without_loss() {
    let jpeg = coloured(32, 16, &[exif_of_adobe_rgb()], [124, 86, 182]);
    let plain = coloured(32, 16, &[], [124, 86, 182]);
    let folder = scratch("adobe-rgb-cut");
    let path = folder.join("a.jpg");

    fs::write(&path, &jpeg).unwrap();

    let shown = decoded(&jpeg, SIDE).unwrap();

    let whole = Rect::new(0, 0, 16, 16);
    let kept = cut_out(&path, whole, Coding::AsStored).unwrap();
    let anew = cut_out(&path, whole, Coding::Anew).unwrap();

    assert_ne!(shown.bytes[..4], decoded(&plain, SIDE).unwrap().bytes[..4]);
    assert_eq!(
        ExifColours::of(&exif_in_a_jpeg(&kept)),
        Some(ExifColours::AdobeRgb)
    );
    assert_eq!(decoded(&kept, SIDE).unwrap().bytes[..4], shown.bytes[..4]);
    assert_eq!(ExifColours::of(&exif_in_a_jpeg(&anew)), None);

    for (seen, wanted) in decoded(&anew, SIDE).unwrap().bytes[..4]
        .iter()
        .zip(&shown.bytes[..4])
    {
        assert!(seen.abs_diff(*wanted) <= 2);
    }

    fs::remove_dir_all(folder).unwrap();
}

fn exif_in_a_jpeg(jpeg: &[u8]) -> Vec<u8> {
    let at = jpeg
        .windows(6)
        .position(|window| window == b"Exif\0\0")
        .unwrap_or(jpeg.len());

    jpeg[at..].to_vec()
}

#[test]
fn what_is_written_anew_of_a_picture_is_not_corrected_a_second_time() {
    let once = decoded(&small_png(&[iccp()], STORED), SIDE).unwrap();

    let mut png = Vec::new();

    write_a_png(&once, &mut png).unwrap();

    assert_eq!(decoded(&png, SIDE).unwrap(), once);

    for format in [Format::Png, Format::Jpeg, Format::WebP] {
        let again = decoded(&format.encoded(&once).unwrap(), SIDE).unwrap();

        for (seen, wanted) in again.bytes.iter().zip(&once.bytes) {
            assert!(seen.abs_diff(*wanted) <= 2, "{format:?}: {:?}", again.bytes);
        }
    }
}
