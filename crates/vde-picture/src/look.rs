use std::{
    fs::File,
    io::{Cursor, Read, Seek, SeekFrom},
    ops::DerefMut,
    path::Path,
    sync::Arc,
};

use vde_core::{Pixels, Written};

use crate::{
    cutting::{Grid, grid_of_a_jpeg},
    error::{Error, Result},
    gain::{GainMap, Headroom, Raised},
    moving::{self, Moving},
    raw::{MOST_CARRIED, Place, raw_in},
    read::{
        Extent, Keeps, MOST_BYTES, Unsaid, copied_into, decoded_into, length_of, of_a_jpeg_into,
        opened, owned, turned_into, whole,
    },
    shot::{ExifColours, shot_in},
    turn::Turn,
};

#[derive(Debug)]
pub struct Looked {
    pub pixels: Pixels,
    pub is_moving: bool,
    pub grid: Option<Grid>,
    pub is_only_looked_at: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Found {
    pub(crate) written: Written,
    pub(crate) is_moving: bool,
    pub(crate) grid: Option<Grid>,
    pub(crate) is_only_looked_at: bool,
    pub(crate) follows_the_light: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Sight {
    pub(crate) side: u32,
    pub(crate) with_colours: bool,
    pub(crate) headroom: Headroom,
}

pub fn look(path: &Path, side: u32) -> Result<Looked> {
    let (mut file, length) = opened(path)?;

    let sight = Sight {
        side,
        with_colours: false,
        headroom: Headroom::NONE,
    };

    let (pixels, found) = looked_into(&mut file, path, length, sight, |extent, _| owned(extent))?;

    Ok(Looked {
        pixels,
        is_moving: found.is_moving,
        grid: found.grid,
        is_only_looked_at: found.is_only_looked_at,
    })
}

pub(crate) fn looked_into<Held: DerefMut<Target = [u8]>>(
    file: &mut File,
    path: &Path,
    length: u64,
    sight: Sight,
    room: impl FnOnce(Extent, bool) -> Result<Held>,
) -> Result<(Pixels<Held>, Found)> {
    let failed = |source| Error::Read {
        path: path.to_path_buf(),
        source,
    };

    if let Some(place) = raw_in(file).and_then(|raw| raw.largest()) {
        return looked_at_the_carried(file, path, length, place, sight.with_colours, |extent| {
            room(extent, false)
        });
    }

    file.seek(SeekFrom::Start(0)).map_err(failed)?;

    let bytes = whole(file, path, length, MOST_BYTES)?;

    looked_at_into(&bytes, sight, room)
}

fn looked_at_the_carried<Held: DerefMut<Target = [u8]>>(
    file: &mut File,
    path: &Path,
    length: u64,
    place: Place,
    with_colours: bool,
    room: impl FnOnce(Extent) -> Result<Held>,
) -> Result<(Pixels<Held>, Found)> {
    let failed = |source| Error::Read {
        path: path.to_path_buf(),
        source,
    };
    let nowhere = || Error::NoPictureCarried {
        path: path.to_path_buf(),
    };
    let lies_within = place
        .at
        .checked_add(place.length)
        .is_some_and(|ends| ends <= length);

    if !lies_within || place.length > MOST_CARRIED {
        return Err(nowhere());
    }

    let mut bytes = vec![0; usize::try_from(place.length).map_err(|_| nowhere())?];

    file.seek(SeekFrom::Start(place.at)).map_err(failed)?;
    file.read_exact(&mut bytes).map_err(failed)?;

    let unsaid = match place.colours {
        Some(ExifColours::AdobeRgb) => Unsaid::AdobeRgb,
        Some(ExifColours::Srgb) | None => Unsaid::Srgb,
    };
    let keeps = Keeps::colours(with_colours);

    let (pixels, written) = if place.turn == Turn::default() {
        of_a_jpeg_into(&bytes, unsaid, keeps, room)?
    } else {
        let (stored, written) = of_a_jpeg_into(&bytes, unsaid, keeps, owned)?;

        (turned_into(place.turn, &stored, &written, room)?, written)
    };
    let found = Found {
        written,
        is_only_looked_at: true,
        ..Found::default()
    };

    Ok((pixels, found))
}

fn looked_at_into<Held: DerefMut<Target = [u8]>>(
    bytes: &[u8],
    sight: Sight,
    room: impl FnOnce(Extent, bool) -> Result<Held>,
) -> Result<(Pixels<Held>, Found)> {
    let Sight {
        side,
        with_colours,
        headroom,
    } = sight;

    if !moving::moves(bytes) {
        let keeps = Keeps::colours_and_depth(with_colours);
        let map = with_colours.then(|| GainMap::of(bytes)).flatten();
        let raised = map.and_then(|map| map.raised(bytes, headroom));

        let (pixels, written) = match raised {
            Some(raised) => {
                let turn = shot_in(&mut Cursor::new(bytes)).turn;

                stood_up(&raised, turn, |extent| room(extent, false))?
            }

            None => decoded_into(bytes, side, keeps, |extent| room(extent, false))?,
        };
        let found = Found {
            written,
            grid: grid_of_a_jpeg(bytes),
            follows_the_light: map.is_some(),
            ..Found::default()
        };

        return Ok((pixels, found));
    }

    let mut moving = Moving::of(Arc::from(bytes), Keeps::colours_and_depth(with_colours))?;

    let first = moving.next()?.ok_or(Error::NoFrame)?;

    let written = moving.written();
    let pixels = copied_into(&first.pixels, &written, |extent| room(extent, true))?;
    let found = Found {
        written,
        is_moving: true,
        ..Found::default()
    };

    Ok((pixels, found))
}

fn stood_up<Held: DerefMut<Target = [u8]>>(
    raised: &Raised<'_>,
    turn: Turn,
    room: impl FnOnce(Extent) -> Result<Held>,
) -> Result<(Pixels<Held>, Written)> {
    let size = raised.size();

    if turn == Turn::default() {
        let mut bytes = room(Extent::usual(size))?;

        let deep = raised.lay_into(&mut bytes[..length_of(size)])?;

        Ok((Pixels { size, bytes }, Written::InTenBits(deep)))
    } else {
        let mut stored = Pixels {
            size,
            bytes: owned(Extent::usual(size))?,
        };

        let written = Written::InTenBits(raised.lay_into(&mut stored.bytes)?);

        Ok((turned_into(turn, &stored, &written, room)?, written))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use vde_core::Size;

    use super::{Looked, Sight, look, looked_at_into};
    use crate::{
        colour::tests::{
            DISPLAY_P3_UNDER_D50, SRGB_COLORANTS, gamma_curve, grey_profile, matrix_profile,
            srgb_curve,
        },
        gain::Headroom,
        made::{
            WebPFrame, coloured, extended_header, lossless_chunk, moving_webp, painted, png_of,
            profile_segments, scratch, seen, segment, small_png, still_webp, webp_of, zlib,
        },
        read,
        read::owned,
        turn::{Side, Turn},
        turning::turn_the_file,
    };

    const COLOUR: [u8; 3] = [200, 100, 50];
    const IN_SRGB: [u8; 4] = [30, 93, 215, 255];
    const AS_STORED: [u8; 4] = [50, 100, 200, 255];

    fn looked_at(bytes: &[u8], side: u32) -> crate::Result<Looked> {
        let sight = Sight {
            side,
            with_colours: false,
            headroom: Headroom::NONE,
        };

        let (pixels, found) = looked_at_into(bytes, sight, |extent, _| owned(extent))?;

        Ok(Looked {
            pixels,
            is_moving: found.is_moving,
            grid: found.grid,
            is_only_looked_at: found.is_only_looked_at,
        })
    }

    fn p3() -> Vec<u8> {
        matrix_profile(DISPLAY_P3_UNDER_D50, srgb_curve())
    }

    fn iccp(profile: &[u8]) -> ([u8; 4], Vec<u8>) {
        (*b"iCCP", [&b"p3\0\0"[..], &zlib(profile)].concat())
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

    fn first_pixel(bytes: &[u8]) -> [u8; 4] {
        seen(&looked_at(bytes, 16).unwrap().pixels)[0]
    }

    fn two_pixels() -> Vec<u8> {
        [[255, 0, 0, 255], [0, 255, 0, 255]].concat()
    }

    fn with_exif(orientation: u16) -> [Vec<u8>; 3] {
        let exif = [&b"Exif\0\0"[..], &tiff(orientation)].concat();
        let jpeg = painted(16, 8, &[segment(0xe1, &exif)], |x, _| {
            if x == 0 { 228 } else { 28 }
        });
        let png = small_png(&[(*b"eXIf", tiff(orientation))], COLOUR);
        let webp = webp_of(&[
            extended_header(0x08, 2, 1),
            (*b"VP8L", lossless_chunk(2, 1, &two_pixels())[8..].to_vec()),
            (*b"EXIF", tiff(orientation)),
        ]);

        [jpeg, png, webp]
    }

    #[test]
    fn the_turn_of_the_camera_is_heeded_by_look_and_by_read() {
        let folder = scratch("look-turned");
        let sizes = [(16, 8), (2, 1), (2, 1)];

        for (place, (bytes, (width, height))) in with_exif(6).iter().zip(sizes).enumerate() {
            let path = folder.join(place.to_string());

            fs::write(&path, bytes).unwrap();

            let looked = look(&path, 16).unwrap();

            assert_eq!(
                looked.pixels.size,
                Size {
                    width: height,
                    height: width
                },
                "{place}"
            );
            assert_eq!(read(&path, 16).unwrap(), looked.pixels);
        }

        let [jpeg, _, webp] = with_exif(6);

        assert_eq!(first_pixel(&jpeg), [228, 228, 228, 255]);
        assert_eq!(
            seen(&looked_at(&webp, 0).unwrap().pixels)[1],
            [0, 255, 0, 255]
        );

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_moving_webp_that_was_turned_is_shown_turned_in_every_frame() {
        let frame = |rgba: Vec<u8>| WebPFrame {
            at: (0, 0),
            size: (2, 1),
            rgba,
            lasts: 40,
            flags: 2,
        };
        let bytes = moving_webp((2, 1), 1, &[], &[frame(two_pixels()), frame(two_pixels())]);
        let folder = scratch("look-moving-turned");
        let path = folder.join("a.webp");

        fs::write(&path, bytes).unwrap();
        turn_the_file(&path, Side::Right).unwrap();

        let mut moving = crate::Moving::open(&path).unwrap().unwrap();

        let tall = Size {
            width: 1,
            height: 2,
        };

        assert_eq!(moving.size(), tall);

        for _ in 0..2 {
            let frame = moving.next().unwrap().unwrap();

            assert_eq!(frame.pixels.size, tall);
            assert_eq!(seen(&frame.pixels), [[0, 0, 255, 255], [0, 255, 0, 255]]);
        }

        assert!(look(&path, 16).unwrap().is_moving);

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_profile_is_honoured_in_a_png_a_webp_and_a_moving_webp() {
        let png = small_png(&[iccp(&p3())], COLOUR);
        let rgba = [200, 100, 50, 255, 200, 100, 50, 255];
        let webp = webp_of(&[
            extended_header(0x20, 2, 1),
            (*b"ICCP", p3()),
            (*b"VP8L", lossless_chunk(2, 1, &rgba)[8..].to_vec()),
        ]);
        let frame = || WebPFrame {
            at: (0, 0),
            size: (2, 1),
            rgba: rgba.to_vec(),
            lasts: 40,
            flags: 2,
        };
        let moving = moving_webp((2, 1), 1, &[(*b"ICCP", p3())], &[frame(), frame()]);

        for bytes in [&png, &webp, &moving] {
            assert_eq!(first_pixel(bytes), IN_SRGB);
        }

        assert_eq!(first_pixel(&still_webp(2, 1, &rgba)), AS_STORED);
        assert_eq!(first_pixel(&small_png(&[], COLOUR)), AS_STORED);
    }

    #[test]
    fn a_png_says_its_colours_by_code_points_first_then_by_profile_then_by_srgb() {
        let code_points = |primaries| (*b"cICP", vec![primaries, 13, 0, 1]);
        let srgb = (*b"sRGB", vec![0]);
        let linear = (*b"gAMA", 100_000_u32.to_be_bytes().to_vec());
        let usual = (*b"gAMA", 45_455_u32.to_be_bytes().to_vec());
        let wide: Vec<u8> = [
            31_270_u32, 32_900, 68_000, 32_000, 26_500, 69_000, 15_000, 6_000,
        ]
        .iter()
        .flat_map(|number| number.to_be_bytes())
        .collect();
        let pixel = |chunks: &[([u8; 4], Vec<u8>)]| first_pixel(&small_png(chunks, COLOUR));

        assert_eq!(pixel(&[code_points(12)]), IN_SRGB);
        assert_eq!(pixel(&[code_points(1), iccp(&p3())]), AS_STORED);
        assert_eq!(pixel(&[iccp(&p3()), linear.clone()]), IN_SRGB);
        assert_eq!(pixel(&[srgb, linear.clone()]), AS_STORED);
        assert_eq!(pixel(std::slice::from_ref(&usual)), AS_STORED);
        assert_eq!(pixel(&[(*b"cHRM", wide.clone()), usual]), IN_SRGB);
        assert_eq!(pixel(&[linear]), [122, 167, 228, 255]);
    }

    #[test]
    fn a_grey_png_heeds_its_gamma_and_no_coloured_profile() {
        let grey = |extra: ([u8; 4], Vec<u8>)| {
            first_pixel(&png_of(&[
                crate::made::png_header(1, 1, 8, 0),
                extra,
                (*b"IDAT", zlib(&[0, 128])),
                (*b"IEND", Vec::new()),
            ]))
        };

        let linear = grey((*b"gAMA", 100_000_u32.to_be_bytes().to_vec()));
        let coloured = grey(iccp(&p3()));

        assert_eq!(linear, [186, 186, 186, 255]);
        assert_eq!(coloured, [128, 128, 128, 255]);
    }

    #[test]
    fn a_jpeg_of_an_odd_size_is_read_whole_and_a_cut_off_one_stays_opaque() {
        let whole = coloured(29, 19, &[], [120, 90, 180]);
        let pixel = first_pixel(&whole);

        let looked = looked_at(&whole, 0).unwrap();

        assert_eq!(seen(&looked.pixels), vec![pixel; 29 * 19]);

        for length in 0..whole.len() {
            if let Ok(looked) = looked_at(&whole[..length], 0) {
                let is_opaque = seen(&looked.pixels).iter().all(|pixel| pixel[3] == 255);

                assert!(is_opaque, "{length}");
            }
        }
    }

    #[test]
    fn a_profile_in_one_part_or_several_is_honoured_in_a_jpeg() {
        let painted_with = |before: &[Vec<u8>]| coloured(16, 8, before, [120, 90, 180]);
        let plain = first_pixel(&painted_with(&[]));

        let in_one = first_pixel(&painted_with(&profile_segments(&p3(), 1)));
        let in_three = first_pixel(&painted_with(&profile_segments(&p3(), 3)));
        let in_srgb = first_pixel(&painted_with(&profile_segments(
            &matrix_profile(SRGB_COLORANTS, srgb_curve()),
            2,
        )));
        let of_grey = first_pixel(&painted_with(&profile_segments(
            &grey_profile(gamma_curve(1.0)),
            1,
        )));
        let correction = crate::colour::Correction::of_a_profile(&p3()).unwrap();
        let [blue, green, red, _] = plain;

        let [red, green, blue] = correction.corrected([red, green, blue]);

        assert_ne!(plain, in_one);
        assert_eq!(in_one, [blue, green, red, 255]);
        assert_eq!(in_three, in_one);
        assert_eq!(in_srgb, plain);
        assert_eq!(of_grey, plain);
    }

    #[test]
    fn a_grey_jpeg_heeds_a_grey_profile_and_no_coloured_one() {
        let grey = |before: &[Vec<u8>]| first_pixel(&painted(16, 8, before, |_, _| 128));

        let linear = grey(&profile_segments(&grey_profile(gamma_curve(1.0)), 1));
        let coloured = grey(&profile_segments(&p3(), 1));

        assert_eq!(linear, [186, 186, 186, 255]);
        assert_eq!(coloured, [128, 128, 128, 255]);
    }

    #[test]
    fn a_picture_cut_off_anywhere_is_looked_at_without_a_fault() {
        let [jpeg, png, webp] = with_exif(6);
        let profiled = coloured(16, 8, &profile_segments(&p3(), 3), [120, 90, 180]);
        let profiled_png = png_of(&[
            crate::made::png_header(2, 1, 8, 2),
            iccp(&p3()),
            (*b"IDAT", zlib(&[0, 1, 2, 3, 4, 5, 6])),
            (*b"IEND", Vec::new()),
        ]);

        for whole in [jpeg, png, webp, profiled, profiled_png] {
            for length in 0..whole.len() {
                if let Ok(looked) = looked_at(&whole[..length], 16) {
                    let pixels = seen(&looked.pixels);

                    assert!(!pixels.is_empty(), "{length}");
                }
            }

            for place in 0..whole.len() {
                for spoilt in [0x00, 0x7f, 0x80, 0xff] {
                    let mut bytes = whole.clone();

                    bytes[place] = spoilt;

                    let _ = looked_at(&bytes, 16);
                }
            }
        }
    }

    #[test]
    fn an_svg_is_looked_at_as_large_as_asked() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="4"/>"#;

        let looked = looked_at(svg, 64).unwrap();

        assert!(!looked.is_moving);
        assert_eq!(
            looked.pixels.size,
            Size {
                width: 64,
                height: 32
            }
        );
        assert_eq!(
            Turn::default()
                .then(Side::Right)
                .size_of(looked.pixels.size)
                .width,
            32
        );
    }
}
