use std::{
    fs::File,
    io::{Cursor, Read, Seek},
    ops::ControlFlow,
    path::Path,
};

use vde_core::{Pixels, Size};

use crate::{
    error::{Error, Result},
    raw::{Raw, raw_in},
    read::{Unsaid, jpeg_size, of_a_jpeg, stored, whole},
    shot::{
        EXIF, ExifColours, Shot, Tiff, exactly, frame_size, is_a_frame, shot_in, walk_a_jpeg,
        whole_part,
    },
    turn::Turn,
};

const MOST_STORED: u64 = 2 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Small {
    pub pixels: Pixels,
    pub whole: Size,
}

#[derive(Debug, Default)]
pub(crate) struct Head {
    pub(crate) size: Option<Size>,
    pub(crate) can_be_drawn: bool,
    pub(crate) turn: Turn,
    pub(crate) thumbnail: Option<Vec<u8>>,
    pub(crate) profile: Option<Vec<u8>>,
    pub(crate) colours: Option<ExifColours>,
    pub(crate) larger: Vec<Stored>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stored {
    pub(crate) at: u64,
    pub(crate) length: u64,
}

pub fn preview_in(
    mut file: File,
    size: u64,
    path: &Path,
    side: u32,
    is_far_away: bool,
) -> Result<Small> {
    const MOST_BYTES: u64 = 64 << 20;
    const MOST_BYTES_FAR_AWAY: u64 = 4 << 20;

    let mut most = MOST_BYTES;

    if let Some(raw) = raw_in(&mut file) {
        let most = if is_far_away {
            MOST_BYTES_FAR_AWAY
        } else {
            MOST_BYTES
        };

        return preview_of_a_raw(&raw, &mut file, path, side, most);
    }

    file.rewind().map_err(|source| Error::Read {
        path: path.to_path_buf(),
        source,
    })?;

    if is_far_away {
        if let Some(small) = embedded(&mut file, side, side) {
            return Ok(small);
        }

        file.rewind().map_err(|source| Error::Read {
            path: path.to_path_buf(),
            source,
        })?;
        most = MOST_BYTES_FAR_AWAY;
    }

    let bytes = whole(file, path, size, most)?;
    let turn = shot_in(&mut Cursor::new(&bytes)).turn;

    let stored = stored(&bytes, side)?;

    Ok(Small {
        whole: turn.size_of(stored.size),
        pixels: turn.applied(shrunk(stored, side)),
    })
}

pub(crate) fn first_in(mut file: File, path: &Path, side: u32) -> Result<Small> {
    let small = match raw_in(&mut file) {
        Some(raw) => raw.first(&mut file, side),
        None => embedded(&mut file, side, side).or_else(|| embedded(&mut file, 1, side)),
    };

    small.ok_or_else(|| Error::NoSmallPicture {
        path: path.to_path_buf(),
    })
}

fn preview_of_a_raw(
    raw: &Raw,
    file: &mut File,
    path: &Path,
    side: u32,
    most: u64,
) -> Result<Small> {
    raw.preview(file, side, most)
        .ok_or_else(|| Error::NoPictureCarried {
            path: path.to_path_buf(),
        })
}

fn embedded(from: &mut (impl Read + Seek), needed: u32, side: u32) -> Option<Small> {
    let mut head = head_of(from)?;

    let size = head.size?;

    head.larger.sort_by_key(|stored| stored.length);

    let unsaid = match (&head.profile, head.colours) {
        (Some(profile), _) => Unsaid::Profile(profile),
        (None, Some(ExifColours::AdobeRgb)) => Unsaid::AdobeRgb,
        (None, _) => Unsaid::Srgb,
    };

    let small = head
        .thumbnail
        .and_then(|bytes| fitting(&bytes, size, needed, unsaid))
        .or_else(|| {
            head.larger.iter().find_map(|stored| {
                let bytes = whole_part(from, stored.at, stored.length)?;

                fitting(&bytes, size, needed, unsaid)
            })
        })?;

    Some(Small {
        whole: head.turn.size_of(size),
        pixels: head.turn.applied(shrunk(small, side)),
    })
}

pub(crate) fn head_of(from: &mut (impl Read + Seek)) -> Option<Head> {
    const EXIF_HOLDER: u8 = 0xe1;
    const MPF_HOLDER: u8 = 0xe2;
    const MPF: [u8; 4] = *b"MPF\0";
    const PROFILE_HOLDER: u8 = 0xe2;
    const PROFILE: [u8; 12] = *b"ICC_PROFILE\0";
    const MOST_HEAD: u64 = 1 << 20;
    const DRAWN: [u8; 3] = [0xc0, 0xc1, 0xc2];

    (exactly::<3>(from, 0)? == [0xff, 0xd8, 0xff]).then_some(())?;

    let mut head = Head::default();
    let mut has_exif = false;
    let mut profile_parts = Vec::new();

    walk_a_jpeg(from, |from, kind, at, length| {
        if at > MOST_HEAD {
            return ControlFlow::Break(());
        }

        if is_a_frame(kind) {
            head.can_be_drawn = DRAWN.contains(&kind);
            head.size = frame_size(from, at)
                .filter(|(width, height)| *width > 0 && *height > 0)
                .map(|(width, height)| Size {
                    width: width.cast_signed(),
                    height: height.cast_signed(),
                });
            return ControlFlow::Break(());
        }

        if kind == EXIF_HOLDER
            && !has_exif
            && let Some(bytes) = whole_part(from, at, length)
            && let Some(exif) = bytes.strip_prefix(EXIF)
        {
            let mut shot = Shot::default();

            shot.read_exif(exif);
            has_exif = true;
            head.turn = shot.turn;
            head.colours = ExifColours::of(exif);
            head.thumbnail = thumbnail_in(exif);
        }

        if kind == PROFILE_HOLDER
            && exactly::<12>(from, at) == Some(PROFILE)
            && let Some(bytes) = whole_part(from, at, length)
            && let Some([part, _, held @ ..]) = bytes.get(PROFILE.len()..)
        {
            profile_parts.push((*part, held.to_vec()));
        }

        if kind == MPF_HOLDER
            && exactly::<4>(from, at) == Some(MPF)
            && let Some(bytes) = whole_part(from, at, length)
        {
            head.larger = larger_in(&bytes[MPF.len()..], at + MPF.len() as u64);
        }

        ControlFlow::Continue(())
    });

    profile_parts.sort_by_key(|(part, _)| *part);
    head.profile = (!profile_parts.is_empty()).then(|| {
        profile_parts
            .into_iter()
            .flat_map(|(_, held)| held)
            .collect()
    });

    Some(head)
}

fn thumbnail_in(exif: &[u8]) -> Option<Vec<u8>> {
    const BEGINS: u16 = 0x0201;
    const LENGTH: u16 = 0x0202;

    let (tiff, first) = Tiff::of(exif)?;

    let tags = tiff.tags(tiff.after(first)?);
    let number = |number| {
        let tag = tags.iter().find(|tag| tag.number == number)?;

        Some(tiff.whole(tag)? as usize)
    };
    let (at, length) = (number(BEGINS)?, number(LENGTH)?);

    Some(exif.get(at..at.checked_add(length)?)?.to_vec())
}

fn larger_in(mpf: &[u8], begins_at: u64) -> Vec<Stored> {
    const SHOWN_SMALL: [u32; 2] = [0x0001_0001, 0x0001_0002];

    mpf_entries(mpf, begins_at)
        .into_iter()
        .filter(|(kind, stored)| SHOWN_SMALL.contains(kind) && stored.length <= MOST_STORED)
        .map(|(_, stored)| stored)
        .collect()
}

pub(crate) fn mpf_entries(mpf: &[u8], begins_at: u64) -> Vec<(u32, Stored)> {
    const ENTRIES: u16 = 0xb002;
    const EACH: usize = 16;
    const MOST_ENTRIES: usize = 16;
    const KIND: u32 = 0x00ff_ffff;

    let Some((tiff, first)) = Tiff::of(mpf) else {
        return Vec::new();
    };

    let Some(tag) = tiff
        .tags(first)
        .into_iter()
        .find(|tag| tag.number == ENTRIES)
    else {
        return Vec::new();
    };
    let Some(start) = tiff.value_at(&tag) else {
        return Vec::new();
    };

    (0..(tag.count as usize / EACH).min(MOST_ENTRIES))
        .filter_map(|place| {
            let at = start.checked_add(place * EACH)?;
            let (kind, length, offset) = (
                tiff.long(at)? & KIND,
                u64::from(tiff.long(at.checked_add(4)?)?),
                u64::from(tiff.long(at.checked_add(8)?)?),
            );

            (offset > 0).then_some((
                kind,
                Stored {
                    at: begins_at + offset,
                    length,
                },
            ))
        })
        .collect()
}

pub(crate) fn fitting(bytes: &[u8], of: Size, side: u32, unsaid: Unsaid<'_>) -> Option<Pixels> {
    const MOST_ACROSS: i32 = 4096;

    let small = jpeg_size(bytes)?;
    let bars = bars_around(small, of);

    let within = Size {
        width: small.width - 2 * bars.width,
        height: small.height - 2 * bars.height,
    };

    let longest = |size: Size| size.width.max(size.height);
    let needed = longest(of).min(i32::try_from(side).unwrap_or(i32::MAX));

    let is_large_enough = longest(within) >= needed && longest(small) <= MOST_ACROSS;

    (is_large_enough && within.width > 0 && within.height > 0).then_some(())?;

    let pixels = of_a_jpeg(bytes, unsaid).ok()?;

    if bars == Size::default() {
        return Some(pixels);
    }

    are_black(&pixels, bars).then(|| vde_core::centred(&pixels, within))
}

fn bars_around(small: Size, of: Size) -> Size {
    let too_tall = i64::from(small.height) * i64::from(of.width)
        - i64::from(small.width) * i64::from(of.height);

    if too_tall.abs() <= i64::from(of.width.max(of.height)) {
        return Size::default();
    }

    let each_edge = |excess: i64, across: i32| {
        let twice = 2 * i64::from(across);

        i32::try_from((excess + twice - 1) / twice).unwrap_or(i32::MAX / 2)
    };

    if too_tall > 0 {
        Size {
            width: 0,
            height: each_edge(too_tall, of.width),
        }
    } else {
        Size {
            width: each_edge(-too_tall, of.height),
            height: 0,
        }
    }
}

fn are_black(pixels: &Pixels, bars: Size) -> bool {
    const BRIGHTEST_OF_BLACK: u8 = 32;

    let Size { width, height } = pixels.size;

    let without_the_blurred_edge = |bar: i32| if bar == 0 { 0 } else { (bar - 1).max(1) };
    let (across, down) = (
        without_the_blurred_edge(bars.width),
        without_the_blurred_edge(bars.height),
    );

    pixels
        .bytes
        .as_chunks::<4>()
        .0
        .iter()
        .zip(0..)
        .all(|([blue, green, red, _], place)| {
            let (x, y) = (place % width, place / width);

            let is_in_a_bar = x < across || x >= width - across || y < down || y >= height - down;

            !is_in_a_bar || *blue.max(green).max(red) <= BRIGHTEST_OF_BLACK
        })
}

pub(crate) fn shrunk(pixels: Pixels, side: u32) -> Pixels {
    let Size { width, height } = pixels.size;

    let longest = i64::from(width.max(height).max(1));
    let side = i64::from(side);

    if longest <= side {
        return pixels;
    }

    let fitting = |length: i32| ((i64::from(length) * side / longest) as i32).max(1);
    let to = Size {
        width: fitting(width),
        height: fitting(height),
    };

    vde_core::scaled(&pixels, to)
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        io::{self, Cursor, Read, Seek, SeekFrom},
        path::PathBuf,
        process,
    };

    use vde_core::Pixels;

    use super::embedded;
    use crate::{
        Error,
        colour::tests::p3_profile_that_says_what_it_is,
        first_preview,
        made::{coloured, painted, profile_segments, segment},
        preview,
        read::{Unsaid, of_a_jpeg},
    };

    const BRIGHT: u8 = 228;
    const GREY: u8 = 128;
    const NOT_TURNED: u16 = 1;
    const TURNED_RIGHT: u16 = 6;

    struct Furthest<R> {
        inner: R,
        read_to: u64,
    }

    impl<R: Read + Seek> Read for Furthest<R> {
        fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
            let read = self.inner.read(into)?;

            self.read_to = self.read_to.max(self.inner.stream_position()?);
            Ok(read)
        }
    }

    impl<R: Seek> Seek for Furthest<R> {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.inner.seek(to)
        }
    }

    fn jpeg(width: u16, height: u16, before: &[Vec<u8>]) -> Vec<u8> {
        painted(width, height, before, |x, y| {
            if (x, y) == (0, 0) { BRIGHT } else { GREY }
        })
    }

    fn barred_above_and_below(top: u8, bottom: u8) -> Vec<u8> {
        painted(160, 120, &[], |_, y| match y {
            0 => top,
            112 => bottom,
            _ => BRIGHT,
        })
    }

    fn barred_left_and_right(left: u8, right: u8) -> Vec<u8> {
        painted(160, 120, &[], |x, _| match x {
            0 => left,
            152 => right,
            _ => BRIGHT,
        })
    }

    fn tag(number: u16, kind: u16, count: u32, value: u32) -> Vec<u8> {
        [
            &number.to_le_bytes()[..],
            &kind.to_le_bytes(),
            &count.to_le_bytes(),
            &value.to_le_bytes(),
        ]
        .concat()
    }

    fn directory(tags: &[Vec<u8>], next: u32) -> Vec<u8> {
        [
            (tags.len() as u16).to_le_bytes().to_vec(),
            tags.concat(),
            next.to_le_bytes().to_vec(),
        ]
        .concat()
    }

    fn tiff_start() -> Vec<u8> {
        [&b"II"[..], &42_u16.to_le_bytes(), &8_u32.to_le_bytes()].concat()
    }

    fn exif(orientation: u16, thumbnail: &[u8]) -> Vec<u8> {
        let second_at = 8 + 2 + 12 + 4;
        let data_at = second_at + 2 + 2 * 12 + 4;

        segment(
            0xe1,
            &[
                b"Exif\0\0".to_vec(),
                tiff_start(),
                directory(&[tag(0x0112, 3, 1, u32::from(orientation))], second_at),
                directory(
                    &[
                        tag(0x0201, 4, 1, data_at),
                        tag(0x0202, 4, 1, thumbnail.len() as u32),
                    ],
                    0,
                ),
                thumbnail.to_vec(),
            ]
            .concat(),
        )
    }

    fn mpf(length: usize, offset: usize) -> Vec<u8> {
        let entry = |kind: u32, length: usize, offset: usize| {
            [
                kind.to_le_bytes(),
                (length as u32).to_le_bytes(),
                (offset as u32).to_le_bytes(),
                [0; 4],
            ]
            .concat()
        };

        segment(
            0xe2,
            &[
                b"MPF\0".to_vec(),
                tiff_start(),
                directory(&[tag(0xb002, 7, 32, 8 + 2 + 12 + 4)], 0),
                entry(0x2003_0000, 0, 0),
                entry(0x0001_0002, length, offset),
            ]
            .concat(),
        )
    }

    fn with_a_stored_preview(main: [u16; 2], thumbnail: [u16; 2], stored: &[u8]) -> Vec<u8> {
        let [width, height] = main;
        let thumbnail = exif(TURNED_RIGHT, &jpeg(thumbnail[0], thumbnail[1], &[]));

        let without = jpeg(width, height, &[thumbnail.clone(), mpf(0, 0)]);
        let index_begins_at = 2 + thumbnail.len() + 8;

        let index = mpf(stored.len(), without.len() - index_begins_at);

        [jpeg(width, height, &[thumbnail, index]), stored.to_vec()].concat()
    }

    fn size_of(pixels: &Pixels) -> (i32, i32) {
        (pixels.size.width, pixels.size.height)
    }

    fn brightness_at(pixels: &Pixels, x: i32, y: i32) -> u8 {
        pixels.bytes[(y * pixels.size.width + x) as usize * 4]
    }

    fn with_a_thumbnail(width: u16, height: u16, thumbnail: &[u8]) -> Vec<u8> {
        jpeg(width, height, &[exif(NOT_TURNED, thumbnail)])
    }

    fn small(bytes: &[u8], side: u32) -> Option<Pixels> {
        embedded(&mut Cursor::new(bytes), side, side).map(|small| small.pixels)
    }

    fn written(name: &str, bytes: &[u8]) -> PathBuf {
        let path = env::temp_dir().join(format!("vde-picture-{name}-{}", process::id()));

        fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn the_small_picture_a_camera_wrote_is_taken_and_stood_up_as_the_large_one_says() {
        let bytes = jpeg(640, 480, &[exif(TURNED_RIGHT, &jpeg(160, 120, &[]))]);

        let pixels = small(&bytes, 160).unwrap();

        assert_eq!(size_of(&pixels), (120, 160));
        assert_eq!(brightness_at(&pixels, 119, 0), BRIGHT);
        assert_eq!(brightness_at(&pixels, 0, 0), GREY);
        assert_eq!(size_of(&small(&bytes, 80).unwrap()), (60, 80));
    }

    #[test]
    fn a_small_picture_that_says_no_colours_is_in_those_of_the_large_one() {
        let orange = [124, 86, 182];
        let profile = profile_segments(&p3_profile_that_says_what_it_is(), 2);
        let thumbnail = coloured(160, 120, &[], orange);

        let with_its_own = coloured(160, 120, &profile, orange);
        let large = |thumbnail: &[u8]| {
            let before = [vec![exif(NOT_TURNED, thumbnail)], profile.clone()].concat();

            coloured(640, 480, &before, orange)
        };

        let in_srgb = of_a_jpeg(&with_its_own, Unsaid::Srgb).unwrap();
        let as_stored = of_a_jpeg(&thumbnail, Unsaid::Srgb).unwrap();
        let taken = small(&large(&thumbnail), 160).unwrap();
        let taken_with_its_own = small(&large(&with_its_own), 160).unwrap();

        assert_ne!(in_srgb, as_stored);
        assert_eq!(taken, in_srgb);
        assert_eq!(taken_with_its_own, in_srgb);
    }

    #[test]
    fn a_small_picture_of_another_shape_or_too_small_for_the_size_shown_is_left() {
        let stale = jpeg(160, 120, &[]);

        assert!(small(&with_a_thumbnail(600, 400, &stale), 128).is_none());
        assert!(small(&with_a_thumbnail(480, 640, &stale), 128).is_none());
        assert!(small(&with_a_thumbnail(600, 400, &jpeg(160, 107, &[])), 128).is_some());
        assert!(small(&with_a_thumbnail(640, 480, &stale), 192).is_none());
        assert!(small(&with_a_thumbnail(96, 72, &jpeg(96, 72, &[])), 192).is_some());
        assert!(small(&jpeg(640, 480, &[]), 128).is_none());
    }

    #[test]
    fn black_bars_above_and_below_are_cut_off() {
        let thumbnail = barred_above_and_below(0, 0);

        let exact = small(&with_a_thumbnail(800, 520, &thumbnail), 160).unwrap();
        let between_two_rows = small(&with_a_thumbnail(600, 400, &thumbnail), 160).unwrap();

        assert_eq!(size_of(&exact), (160, 104));
        assert!(exact.bytes.iter().step_by(4).all(|level| *level == BRIGHT));
        assert_eq!(size_of(&between_two_rows), (160, 106));
    }

    #[test]
    fn black_bars_left_and_right_are_cut_off_and_what_is_left_has_to_be_large_enough() {
        let bytes = with_a_thumbnail(720, 600, &barred_left_and_right(0, 0));

        let pixels = small(&bytes, 144).unwrap();

        assert_eq!(size_of(&pixels), (144, 120));
        assert!(pixels.bytes.iter().step_by(4).all(|level| *level == BRIGHT));
        assert!(small(&bytes, 150).is_none());
    }

    #[test]
    fn only_bars_that_are_nearly_black_on_both_edges_are_cut() {
        let cut = |thumbnail: Vec<u8>| small(&with_a_thumbnail(800, 520, &thumbnail), 128);

        assert!(cut(barred_above_and_below(24, 24)).is_some());
        assert!(cut(barred_above_and_below(48, 48)).is_none());
        assert!(cut(barred_above_and_below(0, BRIGHT)).is_none());
        assert!(cut(barred_above_and_below(BRIGHT, 0)).is_none());
        assert!(cut(barred_left_and_right(0, 0)).is_none());

        let at_the_sides = |thumbnail: Vec<u8>| small(&with_a_thumbnail(720, 600, &thumbnail), 128);

        assert!(at_the_sides(barred_left_and_right(0, BRIGHT)).is_none());
        assert!(at_the_sides(barred_left_and_right(BRIGHT, 0)).is_none());
        assert!(at_the_sides(barred_above_and_below(0, 0)).is_none());
    }

    #[test]
    fn a_larger_small_picture_behind_the_large_one_is_found_by_the_head() {
        let bytes = with_a_stored_preview([1200, 900], [160, 120], &jpeg(640, 480, &[]));

        let pixels = small(&bytes, 256).unwrap();

        assert_eq!(size_of(&pixels), (192, 256));
        assert_eq!(size_of(&small(&bytes, 128).unwrap()), (96, 128));
        assert!(small(&bytes, 700).is_none());
    }

    #[test]
    fn the_small_picture_a_camera_wrote_is_there_first_however_small_it_is() {
        let thumbnail = jpeg(160, 120, &[]);
        let small = written("first", &with_a_thumbnail(640, 480, &thumbnail));
        let stale = written("first-stale", &with_a_thumbnail(600, 400, &thumbnail));
        let plain = written("first-plain", &jpeg(640, 480, &[]));
        let larger = written(
            "first-larger",
            &with_a_stored_preview([1200, 900], [160, 120], &jpeg(640, 480, &[])),
        );

        let of_the_small = first_preview(&small, 512).unwrap();
        let of_the_stale = first_preview(&stale, 512);
        let of_the_plain = first_preview(&plain, 512);
        let of_the_larger = first_preview(&larger, 512).unwrap();

        for path in [small, stale, plain, larger] {
            fs::remove_file(path).unwrap();
        }

        assert_eq!(size_of(&of_the_small), (160, 120));
        assert!(matches!(of_the_stale, Err(Error::NoSmallPicture { .. })));
        assert!(matches!(of_the_plain, Err(Error::NoSmallPicture { .. })));
        assert_eq!(size_of(&of_the_larger), (384, 512));
    }

    #[test]
    fn no_more_than_the_head_of_a_file_is_read_for_its_small_picture() {
        let mut bytes = jpeg(640, 480, &[exif(NOT_TURNED, &jpeg(160, 120, &[]))]);

        let head = bytes.len() as u64;

        bytes.resize(8 << 20, 0);

        let mut from = Furthest {
            inner: Cursor::new(&bytes),
            read_to: 0,
        };

        assert!(embedded(&mut from, 128, 128).is_some());
        assert!(from.read_to < head, "{} of {head}", from.read_to);
    }

    #[test]
    fn a_large_picture_far_away_is_shown_by_its_small_one_and_near_by_by_itself() {
        let mut bytes = jpeg(640, 480, &[exif(TURNED_RIGHT, &jpeg(160, 120, &[]))]);

        bytes.resize(5 << 20, 0);

        let path = written("far", &bytes);
        let plain = written("plain", &jpeg(640, 480, &[exif(TURNED_RIGHT, b"")]));

        let far = preview(&path, 128, true).unwrap();
        let too_large = preview(&path, 192, true);
        let near = preview(&path, 192, false).unwrap();
        let read_whole = preview(&plain, 192, true).unwrap();

        fs::remove_file(&path).unwrap();
        fs::remove_file(&plain).unwrap();

        assert_eq!(size_of(&far), (96, 128));
        assert!(matches!(too_large, Err(Error::TooBig { .. })));

        for pixels in [near, read_whole] {
            assert_eq!(size_of(&pixels), (144, 192));
            assert_eq!(brightness_at(&pixels, 143, 0), BRIGHT);
            assert_eq!(brightness_at(&pixels, 0, 0), GREY);
        }
    }

    #[test]
    fn a_head_that_is_cut_off_or_spoilt_anywhere_is_read_without_a_fault() {
        let whole = with_a_stored_preview([64, 48], [32, 24], &jpeg(64, 48, &[]));

        assert!(small(&whole, 16).is_some());
        assert!(small(&whole, 64).is_some());

        for length in 0..whole.len() {
            small(&whole[..length], 16);
            small(&whole[..length], 64);
        }

        for place in 0..whole.len() {
            for spoilt in [0x00, 0x7f, 0x80, 0xff] {
                let mut bytes = whole.clone();

                bytes[place] = spoilt;
                small(&bytes, 16);
                small(&bytes, 64);
            }
        }
    }

    #[test]
    fn places_and_lengths_that_lead_out_of_the_file_are_passed_over() {
        let thumbnail = exif(NOT_TURNED, &jpeg(160, 120, &[]));

        for (length, offset) in [(1, u32::MAX), (u32::MAX, 8), (2 << 20, 1 << 30), (0, 8)] {
            let index = mpf(length as usize, offset as usize);
            let bytes = jpeg(1200, 900, &[thumbnail.clone(), index]);

            assert!(small(&bytes, 256).is_none());
            assert!(small(&bytes, 128).is_some());
        }

        let huge = jpeg(160, 120, &[])
            .windows(2)
            .position(|mark| mark == [0xff, 0xc0])
            .map(|at| {
                let mut bytes = jpeg(160, 120, &[]);

                bytes[at + 5..at + 9].copy_from_slice(&[0xff; 4]);
                bytes
            })
            .unwrap();

        assert!(small(&jpeg(640, 640, &[exif(NOT_TURNED, &huge)]), 128).is_none());
    }
}
