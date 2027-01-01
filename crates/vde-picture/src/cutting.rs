mod facts;
mod grid;
mod huffman;
mod of_jpeg;
mod of_png;
mod remade;
mod scans;

use std::{fs::File, io::Cursor, ops::ControlFlow, path::Path};

use vde_core::{Pixels, Rect};

pub use crate::cutting::grid::Grid;
pub(crate) use crate::cutting::of_jpeg::{cut_bare as cut_a_bare_jpeg, grid_of as grid_of_a_jpeg};
use crate::{
    error::{Error, Result},
    gain, moving, outside,
    parts::{self, PNG_SIGNATURE, append_to_a_png},
    read::{Kind, MOST_BYTES, decoded, whole},
    shot::{EXIF, walk_a_jpeg, whole_part},
    written::{a_jpeg, a_webp, write_a_png},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coding {
    AsStored,
    Anew,
}

pub fn cut_out(path: &Path, part: Rect, coding: Coding) -> Result<Vec<u8>> {
    outside::cut(path, part, coding)
}

pub(crate) fn cut_bytes(
    file: File,
    path: &Path,
    size: u64,
    part: Rect,
    coding: Coding,
) -> Result<Vec<u8>> {
    let bytes = whole(file, path, size, MOST_BYTES)?;
    let kind = Kind::of(&bytes).ok_or(Error::Unknown)?;
    let cannot = || Error::CannotBeCut {
        path: path.to_path_buf(),
    };

    if moving::moves(&bytes) || matches!(kind, Kind::Gif | Kind::Svg) {
        return Err(cannot());
    }

    let untouched = match kind {
        Kind::Png => of_png::cut_with_its_samples(&bytes, part)?,
        Kind::Jpeg if coding == Coding::AsStored => of_jpeg::cut(&bytes, part)
            .map(|cut| gain::with_the_map_of(&bytes, cut, part, Coding::AsStored)),
        _ => None,
    };

    if let Some(cut) = untouched {
        return Ok(cut);
    }

    let cut = {
        let pixels = decoded(&bytes, 0)?;
        let all = Rect {
            size: pixels.size,
            ..Rect::default()
        };

        pixels.cut(part.shared_with(&all).ok_or_else(cannot)?)
    };
    let facts =
        exif_in(&bytes, kind).and_then(|exif| facts::kept(&exif, facts::Samples::Converted));

    match kind {
        Kind::Jpeg => {
            let jpeg = a_jpeg(&cut, facts.as_deref())?;

            drop(cut);
            Ok(gain::with_the_map_of(&bytes, jpeg, part, Coding::Anew))
        }

        Kind::WebP => a_webp(&cut, facts),
        _ => a_png(&cut, facts.as_deref()),
    }
}

fn exif_in(bytes: &[u8], kind: Kind) -> Option<Vec<u8>> {
    let within = |mut parts: Box<dyn Iterator<Item = parts::Part> + '_>, wanted: &[u8; 4]| {
        parts
            .find(|part| part.kind == *wanted)
            .and_then(|part| Some(bytes.get(part.body)?.to_vec()))
    };
    let exif = match kind {
        Kind::Jpeg => exif_in_a_jpeg(bytes),
        Kind::WebP => within(Box::new(parts::of_a_riff(bytes, 12)), b"EXIF"),
        Kind::Png => within(Box::new(parts::of_a_png(bytes)), b"eXIf"),
        Kind::Gif | Kind::Svg => None,
    }?;

    Some(
        exif.strip_prefix(EXIF)
            .map_or_else(|| exif.clone(), <[u8]>::to_vec),
    )
}

fn exif_in_a_jpeg(bytes: &[u8]) -> Option<Vec<u8>> {
    const EXIF_HOLDER: u8 = 0xe1;

    let mut exif = None;

    walk_a_jpeg(&mut Cursor::new(bytes), |from, kind, at, length| {
        exif = (kind == EXIF_HOLDER)
            .then(|| whole_part(from, at, length))
            .flatten()
            .filter(|bytes| bytes.starts_with(EXIF));

        if exif.is_some() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    });

    exif
}

fn a_png(pixels: &Pixels, facts: Option<&[u8]>) -> Result<Vec<u8>> {
    const HEADER: usize = 25;

    let mut png = Vec::new();

    write_a_png(pixels, &mut png).map_err(|source| Error::NotEncoded { source })?;

    let Some(facts) = facts else {
        return Ok(png);
    };
    let (header, rest) = png.split_at(PNG_SIGNATURE.len() + HEADER);
    let mut told = header.to_vec();

    append_to_a_png(&mut told, *b"eXIf", facts);
    told.extend(rest);
    Ok(told)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use png::{BitDepth, ColorType, Transformations};
    use vde_core::{Pixels, Rect, Size};

    use super::{Coding, cut_out, grid_of_a_jpeg};
    use crate::{
        Error, decoded,
        made::{painted, png_header, png_of, scratch, seen, segment, small_png, webp_of, zlib},
        parts::{self, PNG_SIGNATURE, append_to_a_png},
        shot::EXIF,
        shot_in,
        turn::Turn,
        written::write_a_png,
    };

    const PREVIEW: &[u8] = b"a preview of what was cut away";

    fn exif_with_a_preview() -> Vec<u8> {
        let maker = b"Maker\0";
        let mut tiff = b"II*\0\x08\0\0\0".to_vec();
        let entry = |number: u16, kind: u16, count: u32, value: u32| {
            [
                &number.to_le_bytes()[..],
                &kind.to_le_bytes(),
                &count.to_le_bytes(),
                &value.to_le_bytes(),
            ]
            .concat()
        };
        let main_ends = 8 + 2 + 4 * 12 + 4;

        let more_at = main_ends + maker.len();
        let more_ends = more_at + 2 + 2 * 12 + 4;
        let next_at = more_ends + 8 + PREVIEW.len();

        tiff.extend(4_u16.to_le_bytes());
        tiff.extend(entry(0x010f, 2, maker.len() as u32, main_ends as u32));
        tiff.extend(entry(0x0112, 3, 1, 6));
        tiff.extend(entry(0x8769, 4, 1, more_at as u32));
        tiff.extend(entry(0xc4a5, 7, PREVIEW.len() as u32, more_ends as u32 + 8));
        tiff.extend((next_at as u32).to_le_bytes());
        tiff.extend(maker);

        tiff.extend(2_u16.to_le_bytes());
        tiff.extend(entry(0x829a, 5, 1, more_ends as u32));
        tiff.extend(entry(0x927c, 7, PREVIEW.len() as u32, more_ends as u32 + 8));
        tiff.extend([0; 4]);
        tiff.extend([1_u32.to_le_bytes(), 250_u32.to_le_bytes()].concat());
        tiff.extend(PREVIEW);

        tiff.extend(2_u16.to_le_bytes());
        tiff.extend(entry(0x0201, 4, 1, more_ends as u32 + 8));
        tiff.extend(entry(0x0202, 4, 1, PREVIEW.len() as u32));
        tiff.extend([0; 4]);
        tiff
    }

    fn holds_the_preview(bytes: &[u8]) -> bool {
        bytes.windows(PREVIEW.len()).any(|part| part == PREVIEW)
    }

    #[test]
    fn a_cut_jpeg_stands_upright_keeps_its_facts_and_holds_nothing_of_what_was_cut_away() {
        let folder = scratch("cut-jpeg");
        let path = folder.join("a.jpg");
        let exif = [EXIF, &exif_with_a_preview()].concat();
        let jpeg = painted(32, 16, &[segment(0xe1, &exif)], |x, _| {
            if x == 0 { 228 } else { 28 }
        });

        fs::write(&path, &jpeg).unwrap();

        assert!(holds_the_preview(&jpeg));

        let cut = cut_out(&path, Rect::new(2, 10, 9, 20), Coding::AsStored).unwrap();
        let shot = shot_in(&mut std::io::Cursor::new(&cut));

        assert_eq!(shot.size, Some((9, 20)));
        assert_eq!(shot.make.as_deref(), Some("Maker"));
        assert_eq!(shot.exposure, Some((1, 250)));
        assert!(!holds_the_preview(&cut));

        let whole = decoded(&jpeg, 0).unwrap().cut(Rect::new(2, 10, 9, 20));
        let again = decoded(&cut, 0).unwrap();

        for (before, after) in seen(&whole).iter().zip(seen(&again)) {
            assert!(before[0].abs_diff(after[0]) < 12, "{before:?} {after:?}");
        }

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_cut_png_or_webp_has_the_very_pixels_it_had() {
        let folder = scratch("cut-lossless");
        let size = Size {
            width: 30,
            height: 20,
        };
        let pixels = Pixels {
            size,
            bytes: (0..600_u32)
                .flat_map(|at| [at as u8, (at / 30) as u8, 7, 255])
                .collect(),
        };
        let part = Rect::new(3, 4, 10, 5);
        let mut png = Vec::new();

        write_a_png(&pixels, &mut png).unwrap();

        let rgba: Vec<u8> = seen(&pixels)
            .into_iter()
            .flat_map(|[blue, green, red, alpha]| [red, green, blue, alpha])
            .collect();
        let webp = webp_of(&[
            crate::made::extended_header(0x08, 30, 20),
            (
                *b"VP8L",
                crate::made::lossless_chunk(30, 20, &rgba)[8..].to_vec(),
            ),
            (*b"EXIF", exif_with_a_preview()),
        ]);

        let upright = pixels.cut(part);

        for (name, bytes) in [("a.png", png), ("a.webp", webp)] {
            let path = folder.join(name);
            let is_turned = name.ends_with("webp");

            fs::write(&path, bytes).unwrap();

            let cut = cut_out(&path, part, Coding::AsStored).unwrap();
            let again = decoded(&cut, 0).unwrap();

            assert!(!holds_the_preview(&cut));
            assert_eq!(again.size, part.size);

            if !is_turned {
                assert_eq!(again, upright);
            }
        }

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_jpeg_cut_as_it_is_stored_keeps_its_turn_and_shows_the_very_pixels() {
        let folder = scratch("cut-stored");
        let path = folder.join("a.jpg");

        for orientation in 1..=8_u16 {
            let mut facts = exif_with_a_preview();

            facts[30..32].copy_from_slice(&orientation.to_le_bytes());

            let exif = [EXIF, &facts].concat();
            let jpeg = painted(48, 32, &[segment(0xe1, &exif)], |x, y| {
                (x * 3 + y * 5) as u8
            });
            let turn = Turn::of(u32::from(orientation));

            fs::write(&path, &jpeg).unwrap();

            let whole = decoded(&jpeg, 0).unwrap();
            let grid = grid_of_a_jpeg(&jpeg).unwrap();

            let part = grid.grown(Rect::new(11, 9, 13, 14), whole.size);
            let cut = cut_out(&path, part, Coding::AsStored).unwrap();
            let shot = shot_in(&mut std::io::Cursor::new(&cut));

            assert_eq!(decoded(&cut, 0).unwrap(), whole.cut(part), "{orientation}");
            assert_eq!(shot.turn, turn);
            assert_eq!(shot.make.as_deref(), Some("Maker"));
            assert_eq!(shot.exposure, Some((1, 250)));
            assert!(!holds_the_preview(&cut));

            let anew = cut_out(&path, part, Coding::Anew).unwrap();

            assert_eq!(
                shot_in(&mut std::io::Cursor::new(&anew)).turn,
                Turn::default()
            );
        }

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_png_of_sixteen_bits_is_cut_with_its_very_samples_and_what_says_its_colours() {
        let folder = scratch("cut-sixteen");
        let path = folder.join("a.png");
        let part = Rect::new(2, 1, 4, 3);

        for (colour, channels) in [
            (ColorType::Grayscale, 1),
            (ColorType::GrayscaleAlpha, 2),
            (ColorType::Rgb, 3),
            (ColorType::Rgba, 4),
        ] {
            let raw: Vec<u8> = (0..9 * 6 * channels)
                .flat_map(|at: u32| ((at * 1009 + 7) as u16).to_be_bytes())
                .collect();
            let mut png = Vec::new();

            let mut encoder = png::Encoder::new(&mut png, 9, 6);

            encoder.set_color(colour);
            encoder.set_depth(BitDepth::Sixteen);

            let mut writer = encoder.write_header().unwrap();

            writer.write_image_data(&raw).unwrap();
            writer.finish().unwrap();

            let kept: [(&[u8; 4], &[u8]); 4] = [
                (b"cICP", &[9, 16, 0, 1]),
                (b"gAMA", &45455_u32.to_be_bytes()),
                (b"iCCP", b"a profile\0\0\x78\x01\x01\0\0\xff\xff\0\0\0\x01"),
                (b"pHYs", &[0, 0, 0, 1, 0, 0, 0, 2, 0]),
            ];
            let mut extra = Vec::new();

            for (kind, body) in kept {
                append_to_a_png(&mut extra, *kind, body);
            }

            append_to_a_png(&mut extra, *b"tEXt", b"Comment\0what was cut away");

            let header = PNG_SIGNATURE.len() + 25;

            png.splice(header..header, extra);
            fs::write(&path, &png).unwrap();

            let cut = cut_out(&path, part, Coding::AsStored).unwrap();
            let (info_colour, depth, samples) = raw_of(&cut);
            let pixel = channels as usize * 2;
            let wanted: Vec<u8> = raw
                .chunks(9 * pixel)
                .skip(1)
                .take(3)
                .flat_map(|row| row[2 * pixel..6 * pixel].to_vec())
                .collect();

            assert_eq!((info_colour, depth), (colour, BitDepth::Sixteen));
            assert_eq!(samples, wanted);

            for (kind, body) in kept {
                let held = parts::of_a_png(&cut)
                    .find(|part| part.kind == *kind)
                    .unwrap();

                assert_eq!(&cut[held.body], body);
            }

            assert!(!cut.windows(8).any(|words| words == b"cut away"));
        }

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_png_of_eight_bits_in_pq_or_hlg_is_cut_with_its_samples_and_stays_what_it_was() {
        let folder = scratch("cut-bright");
        let path = folder.join("a.png");

        for transfer in [16, 18] {
            let code_points = (*b"cICP", vec![9, transfer, 0, 1]);
            let bytes = small_png(std::slice::from_ref(&code_points), [40, 90, 200]);

            fs::write(&path, &bytes).unwrap();

            for coding in [Coding::AsStored, Coding::Anew] {
                let cut = cut_out(&path, Rect::new(1, 0, 1, 1), coding).unwrap();

                assert_eq!(raw_of(&cut).2, [40, 90, 200], "{transfer}");
                assert!(
                    parts::of_a_png(&cut)
                        .any(|part| part.kind == code_points.0 && cut[part.body] == code_points.1)
                );
            }
        }

        let plain = small_png(&[(*b"cICP", vec![12, 13, 0, 1])], [40, 90, 200]);

        fs::write(&path, plain).unwrap();

        let cut = cut_out(&path, Rect::new(1, 0, 1, 1), Coding::AsStored).unwrap();

        assert!(parts::of_a_png(&cut).all(|part| part.kind != *b"cICP"));

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_png_in_pq_of_fewer_than_eight_bits_is_cut_with_its_very_samples() {
        const PALETTE: [u8; 12] = [1, 2, 3, 40, 50, 60, 70, 80, 90, 200, 210, 220];

        let folder = scratch("cut-bright-few-bits");
        let path = folder.join("a.png");
        let in_pq = (*b"cICP", vec![9, 16, 0, 1]);

        for (colour, depth, row, wanted) in [
            (
                0,
                BitDepth::One,
                vec![0b1011_0010, 0b1100_0000],
                0b1001_0000,
            ),
            (
                0,
                BitDepth::Two,
                vec![0b0001_1011, 0b1100_0110, 0b0100_0000],
                0b1111_0001,
            ),
            (
                3,
                BitDepth::Two,
                vec![0b0001_1011, 0b1100_0110, 0b0100_0000],
                0b1111_0001,
            ),
        ] {
            let other = vec![0; row.len()];
            let rows = [&[0][..], &other, &[0], &row, &[0], &other].concat();
            let mut told = vec![png_header(9, 3, depth as u8, colour), in_pq.clone()];

            if colour == 3 {
                told.push((*b"PLTE", PALETTE.to_vec()));
            }

            told.extend([(*b"IDAT", zlib(&rows)), (*b"IEND", Vec::new())]);
            fs::write(&path, png_of(&told)).unwrap();

            let cut = cut_out(&path, Rect::new(3, 1, 4, 1), Coding::AsStored).unwrap();
            let (_, info_depth, samples) = raw_of(&cut);

            assert_eq!(info_depth, depth);
            assert_eq!(samples, [wanted], "{depth:?} {colour}");
            assert!(parts::of_a_png(&cut).any(|part| part.kind == in_pq.0));
        }

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_turned_png_of_sixteen_bits_is_cut_as_it_is_seen_and_a_broken_one_not_at_all() {
        let folder = scratch("cut-sixteen-turned");
        let path = folder.join("a.png");
        let samples: Vec<u8> = (1..=6_u16)
            .flat_map(|at| (at * 257 + 3).to_be_bytes())
            .collect();
        let tiff = [
            &b"II*\0\x08\0\0\0\x01\0"[..],
            &[0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0],
            &[0; 4],
        ]
        .concat();
        let rows: Vec<u8> = samples
            .chunks(6)
            .flat_map(|row| [&[0][..], row].concat())
            .collect();

        let png = png_of(&[
            png_header(3, 2, 16, 0),
            (*b"eXIf", tiff),
            (*b"IDAT", zlib(&rows)),
            (*b"IEND", Vec::new()),
        ]);

        fs::write(&path, &png).unwrap();

        let cut = cut_out(&path, Rect::new(0, 1, 2, 2), Coding::AsStored).unwrap();
        let (_, _, is) = raw_of(&cut);
        let numbers: Vec<u16> = is
            .as_chunks()
            .0
            .iter()
            .map(|pair| (u16::from_be_bytes(*pair) - 3) / 257)
            .collect();

        assert_eq!(numbers, [5, 2, 6, 3]);
        assert_eq!(
            shot_in(&mut std::io::Cursor::new(&cut)).turn,
            Turn::default()
        );

        for length in 0..png.len() - 12 {
            fs::write(&path, &png[..length]).unwrap();

            assert!(
                cut_out(&path, Rect::new(0, 0, 1, 1), Coding::AsStored).is_err(),
                "{length}"
            );
        }

        fs::remove_dir_all(folder).unwrap();
    }

    fn raw_of(png: &[u8]) -> (ColorType, BitDepth, Vec<u8>) {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(png));

        decoder.set_transformations(Transformations::IDENTITY);

        let mut reader = decoder.read_info().unwrap();

        let mut raw = vec![0; reader.output_buffer_size().unwrap()];

        let info = reader.next_frame(&mut raw).unwrap();

        (info.color_type, info.bit_depth, raw)
    }

    #[test]
    fn what_lies_outside_the_picture_or_moves_is_not_cut() {
        let folder = scratch("cut-refused");
        let path = folder.join("a.jpg");

        fs::write(&path, painted(16, 8, &[], |_, _| 9)).unwrap();

        assert!(matches!(
            cut_out(&path, Rect::new(16, 0, 5, 5), Coding::AsStored),
            Err(Error::CannotBeCut { .. })
        ));

        let cut = cut_out(&path, Rect::new(10, 4, 50, 50), Coding::AsStored).unwrap();

        assert_eq!(
            decoded(&cut, 0).unwrap().size,
            Size {
                width: 6,
                height: 4
            }
        );

        fs::remove_dir_all(folder).unwrap();
    }
}
