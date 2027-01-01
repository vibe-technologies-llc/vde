pub(crate) mod exif;
mod of_gif;
mod of_jpeg;
pub(crate) mod of_png;
mod of_webp;
mod replacing;

use std::{
    fs::{self, File},
    path::Path,
};

pub use self::replacing::written_like;
use crate::{
    error::{Error, Result},
    outside,
    read::{Kind, MOST_BYTES, opened, whole},
    turn::Side,
};

pub fn turn_the_file(path: &Path, side: Side) -> Result<()> {
    let aim = fs::canonicalize(path).map_err(|source| Error::Read {
        path: path.to_path_buf(),
        source,
    })?;
    let (file, size) = opened(&aim)?;
    let held = file.try_clone().map_err(|source| Error::Read {
        path: path.to_path_buf(),
        source,
    })?;
    let before = held.metadata().map_err(|source| Error::Read {
        path: path.to_path_buf(),
        source,
    })?;

    let turned = outside::turned(path, file, size, side)?;

    replacing::replace(&aim, &held, &before, &turned)
}

pub(crate) fn turned_bytes(file: File, path: &Path, size: u64, side: Side) -> Result<Vec<u8>> {
    let bytes = whole(file, path, size, MOST_BYTES)?;

    let turned = match Kind::of(&bytes).ok_or(Error::Unknown)? {
        Kind::Jpeg => of_jpeg::turned(&bytes, side),
        Kind::Png => of_png::turned(&bytes, side)?,
        Kind::WebP => of_webp::turned(&bytes, side),
        Kind::Gif => of_gif::turned(&bytes, side)?,
        Kind::Svg => None,
    };

    turned.ok_or_else(|| Error::CannotBeTurned {
        path: path.to_path_buf(),
    })
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        io::Cursor,
        os::unix::fs::{MetadataExt, PermissionsExt, symlink},
        path::Path,
        time::Duration,
    };

    use gif::{DisposalMethod, Repeat};
    use vde_core::{Pixels, Rect, Size};

    use super::{of_gif, turn_the_file};
    use crate::{
        Error, Moving, decoded,
        made::{
            GifFrame, extended_header, gif_of, lossless_chunk, moving_webp, painted, png_header,
            png_of, scratch, segment, small_png, still_webp, webp_of, zlib,
        },
        parts,
        read::{Keeps, Kind, stored},
        shot::{Tiff, shot_in},
        turn::{Side, Turn},
    };

    const SIDES: [Side; 2] = [Side::Right, Side::Left];
    const COMMENT: &[u8] = b"!\xfe\x05words\0";

    type SaidOfAFrame = (u16, DisposalMethod, Option<u8>, Option<Vec<u8>>);

    #[derive(Clone, Copy)]
    struct Written {
        is_little: bool,
    }

    impl Written {
        fn short(self, value: u16) -> [u8; 2] {
            if self.is_little {
                value.to_le_bytes()
            } else {
                value.to_be_bytes()
            }
        }

        fn long(self, value: u32) -> [u8; 4] {
            if self.is_little {
                value.to_le_bytes()
            } else {
                value.to_be_bytes()
            }
        }

        fn tag(self, number: u16, kind: u16, count: u32, value: [u8; 4]) -> Vec<u8> {
            [
                &self.short(number)[..],
                &self.short(kind),
                &self.long(count),
                &value,
            ]
            .concat()
        }

        fn number(self, number: u16, value: u16) -> Vec<u8> {
            let [a, b] = self.short(value);

            self.tag(number, 3, 1, [a, b, 0, 0])
        }

        fn directory(self, tags: &[Vec<u8>], next: u32) -> Vec<u8> {
            [
                self.short(tags.len() as u16).to_vec(),
                tags.concat(),
                self.long(next).to_vec(),
            ]
            .concat()
        }

        fn start(self) -> Vec<u8> {
            let order: &[u8] = if self.is_little { b"II" } else { b"MM" };

            [order, &self.short(42), &self.long(8)].concat()
        }

        fn tiff(self, orientation: Option<u16>, thumbnail: &[u8]) -> Vec<u8> {
            let count = 2 + usize::from(orientation.is_some());
            let text_at = 8 + 2 + 12 * count as u32 + 4;
            let second_at = text_at + 6;
            let thumbnail_at = second_at + 2 + 2 * 12 + 4;

            let mut first = vec![self.tag(0x010f, 2, 6, self.long(text_at))];

            first.extend(orientation.map(|value| self.number(0x0112, value)));
            first.push(self.tag(0x8298, 2, 3, *b"me\0\0"));

            [
                self.start(),
                self.directory(&first, second_at),
                b"Canon\0".to_vec(),
                self.directory(
                    &[
                        self.tag(0x0201, 4, 1, self.long(thumbnail_at)),
                        self.tag(0x0202, 4, 1, self.long(thumbnail.len() as u32)),
                    ],
                    0,
                ),
                thumbnail.to_vec(),
            ]
            .concat()
        }
    }

    fn exif_segment(tiff: &[u8]) -> Vec<u8> {
        segment(0xe1, &[b"Exif\0\0", tiff].concat())
    }

    fn photo(before: &[Vec<u8>]) -> Vec<u8> {
        painted(24, 16, before, |x, y| (x * 5 + y * 3) as u8 + 40)
    }

    fn put(folder: &Path, name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let path = folder.join(name);

        fs::write(&path, bytes).unwrap();
        path
    }

    fn orientation_of(bytes: &[u8]) -> u16 {
        shot_in(&mut Cursor::new(bytes)).turn.orientation()
    }

    fn exif_of(bytes: &[u8]) -> Vec<u8> {
        let at = bytes
            .windows(6)
            .position(|window| window == b"Exif\0\0")
            .unwrap();
        let length = usize::from(u16::from_be_bytes([bytes[at - 2], bytes[at - 1]])) - 2;

        bytes[at + 6..at + length].to_vec()
    }

    fn picture_data_of(bytes: &[u8]) -> &[u8] {
        let at = bytes
            .windows(2)
            .rposition(|window| window == [0xff, 0xdb])
            .unwrap();

        &bytes[at..]
    }

    fn quarter(side: Side) -> Turn {
        Turn::default().then(side)
    }

    #[test]
    fn a_jpeg_is_turned_by_its_orientation_alone_in_either_order_of_bytes() {
        let folder = scratch("turn-jpeg");

        for is_little in [true, false] {
            for orientation in 1..=8 {
                for side in SIDES {
                    let tiff = Written { is_little }.tiff(Some(orientation), b"thumbnail");
                    let whole = photo(&[exif_segment(&tiff)]);
                    let path = put(&folder, "a.jpg", &whole);

                    let before = decoded(&whole, 0).unwrap();

                    turn_the_file(&path, side).unwrap();

                    let turned = fs::read(&path).unwrap();
                    let changed: Vec<usize> = (0..whole.len())
                        .filter(|place| whole[*place] != turned[*place])
                        .collect();

                    assert_eq!(turned.len(), whole.len());
                    assert!(changed.len() <= 2, "{changed:?}");
                    assert_eq!(
                        decoded(&turned, 0).unwrap(),
                        quarter(side).applied(before),
                        "{orientation} {side:?} {is_little}"
                    );
                    assert!(exif_of(&turned).ends_with(b"thumbnail"));
                }
            }
        }

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn four_turns_to_one_side_and_a_turn_back_end_where_they_began() {
        let folder = scratch("turn-round");
        let tiff = Written { is_little: false }.tiff(Some(5), b"");
        let whole = photo(&[exif_segment(&tiff)]);

        let path = put(&folder, "a.jpg", &whole);

        for _ in 0..4 {
            turn_the_file(&path, Side::Right).unwrap();
        }

        assert_eq!(fs::read(&path).unwrap(), whole);

        turn_the_file(&path, Side::Left).unwrap();
        turn_the_file(&path, Side::Right).unwrap();

        assert_eq!(fs::read(&path).unwrap(), whole);

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn an_orientation_is_put_into_exif_that_has_none_without_moving_what_is_there() {
        for is_little in [true, false] {
            let order = Written { is_little };
            let old = order.tiff(None, b"thumbnail");
            let whole = photo(&[exif_segment(&old)]);

            let new = turned_bytes(&whole, Side::Right);

            let exif = exif_of(&new);
            let (read, first) = Tiff::of(&exif).unwrap();

            let numbers: Vec<u16> = read.tags(first).iter().map(|tag| tag.number).collect();

            assert_eq!(orientation_of(&new), 6);
            assert_eq!(numbers, [0x010f, 0x0112, 0x8298]);
            assert_eq!(&exif[8..old.len()], &old[8..]);
            assert_eq!(
                shot_in(&mut Cursor::new(&new)).make.as_deref(),
                Some("Canon")
            );
            assert_eq!(
                read.after(first)
                    .and_then(|at| read.tags(at).first().map(|tag| tag.number)),
                Some(0x0201)
            );
            assert_eq!(picture_data_of(&new), picture_data_of(&whole));
        }
    }

    fn turned_bytes(bytes: &[u8], side: Side) -> Vec<u8> {
        let folder = scratch(&format!("turned-bytes-{}-{side:?}", bytes.len()));
        let path = put(&folder, "a", bytes);

        turn_the_file(&path, side).unwrap();

        let turned = fs::read(&path).unwrap();

        fs::remove_dir_all(folder).unwrap();
        turned
    }

    #[test]
    fn a_jpeg_without_exif_gets_a_small_one_after_its_first_part() {
        let jfif = segment(0xe0, b"JFIF\0\x01\x02\0\0\x01\0\x01\0\0");
        let whole = photo(std::slice::from_ref(&jfif));

        let new = turned_bytes(&whole, Side::Left);

        let begins = 2 + jfif.len();
        let added = new.len() - whole.len();

        assert_eq!(&new[..begins], &whole[..begins]);
        assert_eq!(&new[begins..begins + 2], [0xff, 0xe1]);
        assert_eq!(&new[begins + added..], &whole[begins..]);
        assert_eq!(orientation_of(&new), 8);
        assert_eq!(
            decoded(&new, 0).unwrap(),
            Turn::of(8).applied(decoded(&whole, 0).unwrap())
        );
    }

    fn mpf(order: Written, first_size: u32, second: [u32; 2]) -> Vec<u8> {
        let entry = |kind: u32, size: u32, offset: u32| {
            [
                order.long(kind),
                order.long(size),
                order.long(offset),
                [0; 4],
            ]
            .concat()
        };

        segment(
            0xe2,
            &[
                b"MPF\0".to_vec(),
                order.start(),
                order.directory(&[order.tag(0xb002, 7, 32, order.long(8 + 2 + 12 + 4))], 0),
                entry(0x2003_0000, first_size, 0),
                entry(0x0001_0002, second[0], second[1]),
            ]
            .concat(),
        )
    }

    fn with_a_second_picture(order: Written, exif_first: bool, exif: Option<Vec<u8>>) -> Vec<u8> {
        let second = photo(&[]);
        let exif: Vec<Vec<u8>> = exif.into_iter().collect();
        let before = |index: Vec<u8>| {
            if exif_first {
                [exif.clone(), vec![index]].concat()
            } else {
                [vec![index], exif.clone()].concat()
            }
        };
        let blank = photo(&before(mpf(order, 0, [0, 0])));
        let header_at = blank
            .windows(4)
            .position(|window| window == b"MPF\0")
            .unwrap()
            + 4;

        let index = mpf(
            order,
            blank.len() as u32,
            [second.len() as u32, (blank.len() - header_at) as u32],
        );

        [photo(&before(index)), second].concat()
    }

    fn pictures_of_the_index(bytes: &[u8]) -> (usize, usize, usize) {
        let header_at = bytes
            .windows(4)
            .position(|window| window == b"MPF\0")
            .unwrap()
            + 4;
        let (read, first) = Tiff::of(&bytes[header_at..]).unwrap();

        let start = read.value_at(&read.tags(first)[0]).unwrap();
        let number = |at: usize| read.long(start + at).unwrap() as usize;

        (number(4), number(16 + 4), header_at + number(16 + 8))
    }

    #[test]
    fn the_pictures_a_camera_stored_behind_the_large_one_are_still_found() {
        for is_little in [true, false] {
            let order = Written { is_little };

            for (exif_first, exif) in [
                (true, None),
                (true, Some(order.tiff(None, b"thumbnail"))),
                (false, None),
                (false, Some(order.tiff(None, b""))),
                (true, Some(order.tiff(Some(1), b""))),
            ] {
                let whole =
                    with_a_second_picture(order, exif_first, exif.map(|tiff| exif_segment(&tiff)));

                let new = turned_bytes(&whole, Side::Right);

                let second = photo(&[]);
                let (first_size, second_size, second_at) = pictures_of_the_index(&new);

                assert_eq!(first_size, new.len() - second.len(), "{exif_first}");
                assert_eq!(second_size, second.len());
                assert_eq!(&new[second_at..], second, "{exif_first} {is_little}");
                assert_eq!(orientation_of(&new), 6);
            }
        }
    }

    #[test]
    fn exif_that_cannot_hold_one_more_tag_or_cannot_be_read_leaves_the_file_as_it_is() {
        let folder = scratch("turn-full");
        let full = Written { is_little: true }.tiff(None, &vec![7; 65_480 - 62]);
        let broken = segment(0xe1, b"Exif\0\0nonsense");

        for whole in [photo(&[exif_segment(&full)]), photo(&[broken])] {
            let path = put(&folder, "a.jpg", &whole);

            assert!(matches!(
                turn_the_file(&path, Side::Right),
                Err(Error::CannotBeTurned { .. })
            ));
            assert_eq!(fs::read(&path).unwrap(), whole);
        }

        fs::remove_dir_all(folder).unwrap();
    }

    fn chunks_of(bytes: &[u8]) -> Vec<([u8; 4], Vec<u8>)> {
        parts::of_a_png(bytes)
            .map(|part| (part.kind, bytes[part.body].to_vec()))
            .collect()
    }

    fn samples_of(bytes: &[u8]) -> (png::ColorType, png::BitDepth, u32, Vec<Vec<u8>>) {
        let mut decoder = png::Decoder::new(Cursor::new(bytes));

        decoder.set_transformations(png::Transformations::IDENTITY);

        let mut reader = decoder.read_info().unwrap();

        let mut raw = vec![0; reader.output_buffer_size().unwrap()];

        let info = reader.next_frame(&mut raw).unwrap();
        let bits = info.color_type.samples() * info.bit_depth as usize;

        let pixels = raw
            .chunks(info.line_size)
            .flat_map(|row| {
                (0..info.width as usize).map(move |x| {
                    let from = x * bits;

                    if bits >= 8 {
                        row[from / 8..(from + bits) / 8].to_vec()
                    } else {
                        let shift = 8 - bits - from % 8;

                        vec![row[from / 8] >> shift & (u8::MAX >> (8 - bits))]
                    }
                })
            })
            .collect();

        (info.color_type, info.bit_depth, info.width, pixels)
    }

    fn png_of_kind(colour: u8, depth: u8, width: u32, height: u32) -> Vec<u8> {
        let samples = match colour {
            2 => 3,
            4 => 2,
            6 => 4,
            _ => 1,
        };
        let line = (width as usize * samples * usize::from(depth)).div_ceil(8);

        let padding = (line * 8 - width as usize * samples * usize::from(depth)) as u32;
        let rows: Vec<u8> = (0..height as usize)
            .flat_map(|row| {
                let mut bytes: Vec<u8> = (0..line)
                    .map(|place| (row * 37 + place * 71 + 11) as u8)
                    .collect();

                if let Some(last) = bytes.last_mut() {
                    *last &= u8::MAX << padding;
                }

                [vec![0], bytes].concat()
            })
            .collect();
        let palette = (colour == 3).then(|| {
            let entries: Vec<u8> = (0..3 << depth).map(|byte| byte as u8).collect();

            (*b"PLTE", entries)
        });

        let chunks = [
            vec![png_header(width, height, depth, colour)],
            palette.into_iter().collect(),
            vec![(*b"IDAT", zlib(&rows)), (*b"IEND", Vec::new())],
        ]
        .concat();

        png_of(&chunks)
    }

    #[test]
    fn a_png_of_any_depth_and_colour_type_keeps_both_and_its_samples_are_turned() {
        const KINDS: [(u8, &[u8]); 5] = [
            (0, &[1, 2, 4, 8, 16]),
            (2, &[8, 16]),
            (3, &[1, 2, 4, 8]),
            (4, &[8, 16]),
            (6, &[8, 16]),
        ];

        let (width, height) = (11, 7);

        for (colour, depth) in KINDS
            .iter()
            .flat_map(|(colour, depths)| depths.iter().map(move |depth| (*colour, *depth)))
        {
            for side in SIDES {
                let whole = png_of_kind(colour, depth, width, height);

                let new = turned(&whole, side);

                let (old_colour, old_depth, _, old) = samples_of(&whole);
                let (new_colour, new_depth, new_width, seen) = samples_of(&new);
                let (width, height) = (width as usize, height as usize);

                assert_eq!((new_colour, new_depth), (old_colour, old_depth));
                assert_eq!(new_width as usize, height);

                for (x, y) in (0..height).flat_map(|y| (0..width).map(move |x| (x, y))) {
                    let (turned_x, turned_y) = match side {
                        Side::Right => (height - 1 - y, x),
                        Side::Left => (y, width - 1 - x),
                    };

                    assert_eq!(
                        seen[turned_y * height + turned_x],
                        old[y * width + x],
                        "{colour} {depth} {side:?} {x} {y}"
                    );
                }
            }
        }
    }

    fn turned(bytes: &[u8], side: Side) -> Vec<u8> {
        match Kind::of(bytes).unwrap() {
            Kind::Png => super::of_png::turned(bytes, side).unwrap().unwrap(),
            _ => unreachable!(),
        }
    }

    #[test]
    fn what_else_a_png_holds_is_kept_and_its_measures_are_turned_with_it() {
        let numbers = |first: u32, second: u32| {
            [&first.to_be_bytes()[..], &second.to_be_bytes(), &[1]].concat()
        };
        let extra = [
            (*b"gAMA", 45_455_u32.to_be_bytes().to_vec()),
            (*b"sRGB", vec![0]),
            (*b"iCCP", [&b"x\0\0"[..], &zlib(b"profile")].concat()),
            (*b"pHYs", numbers(100, 200)),
            (*b"sCAL", b"\x011.5\x002.5".to_vec()),
            (*b"tEXt", b"Comment\0kept".to_vec()),
            (*b"prVt", b"copied".to_vec()),
            (*b"prVT", b"not copied".to_vec()),
        ];
        let mut whole = small_png(&extra, [1, 2, 3]);

        whole.extend(b"trailer");

        let new = turned(&whole, Side::Right);

        let held = chunks_of(&new[..new.len() - 7]);
        let kinds: Vec<&[u8; 4]> = held.iter().map(|(kind, _)| kind).collect();
        let body = |wanted: &[u8; 4]| {
            held.iter()
                .find(|(kind, _)| kind == wanted)
                .map(|(_, body)| body.clone())
                .unwrap()
        };

        assert_eq!(
            kinds,
            [
                b"IHDR", b"gAMA", b"sRGB", b"iCCP", b"pHYs", b"sCAL", b"tEXt", b"prVt", b"IDAT",
                b"IEND"
            ]
        );
        assert!(new.ends_with(b"trailer"));
        assert_eq!(body(b"pHYs"), numbers(200, 100));
        assert_eq!(body(b"sCAL"), b"\x012.5\x001.5");

        for kind in [b"gAMA", b"sRGB", b"iCCP", b"tEXt"] {
            let old = &extra.iter().find(|(known, _)| known == kind).unwrap().1;

            assert_eq!(&body(kind), old);
        }

        assert!(png::Decoder::new(Cursor::new(&new)).read_info().is_ok());
    }

    #[test]
    fn a_png_that_a_camera_had_turned_is_stood_up_and_says_so() {
        let tiff = Written { is_little: true }.tiff(Some(6), b"");
        let whole = small_png(&[(*b"eXIf", tiff)], [10, 20, 30]);

        let seen = decoded(&whole, 0).unwrap();
        let new = turned(&whole, Side::Left);

        assert_eq!(orientation_of(&new), 1);
        assert_eq!(decoded(&new, 0).unwrap(), Turn::of(8).applied(seen));
        assert_eq!(stored(&new, 0).unwrap(), decoded(&new, 0).unwrap());
    }

    #[test]
    fn exif_of_a_png_that_turns_it_but_cannot_be_set_upright_is_left_out() {
        let cut_short = Written { is_little: true }.tiff(Some(6), b"")[..34].to_vec();
        let whole = small_png(&[(*b"eXIf", cut_short)], [10, 20, 30]);

        let seen = decoded(&whole, 0).unwrap();
        let new = turned(&whole, Side::Left);

        assert_eq!(orientation_of(&whole), 6);
        assert!(chunks_of(&new).iter().all(|(kind, _)| kind != b"eXIf"));
        assert_eq!(decoded(&new, 0).unwrap(), Turn::of(8).applied(seen));
    }

    fn colours() -> Vec<u8> {
        (0..6_u8).flat_map(|at| [at * 40, 7, 9, 255]).collect()
    }

    fn webps() -> [Vec<u8>; 4] {
        let chunk = || lossless_chunk(3, 2, &colours())[8..].to_vec();
        let tiff = Written { is_little: false }.tiff(Some(3), b"");
        let extended = webp_of(&[
            extended_header(0x04, 3, 2),
            (*b"VP8L", chunk()),
            (*b"XMP ", b"<x/>x".to_vec()),
        ]);

        let with_exif = webp_of(&[
            extended_header(0x08, 3, 2),
            (*b"VP8L", chunk()),
            (*b"EXIF", [&b"Exif\0\0"[..], &tiff].concat()),
        ]);
        let lossy = webp_of(&[(*b"VP8 ", crate::made::blank_lossy_chunk(3, 2)[8..].to_vec())]);

        [still_webp(3, 2, &colours()), extended, with_exif, lossy]
    }

    #[test]
    fn a_webp_is_turned_by_its_exif_without_touching_the_picture() {
        let orientations = [6, 6, 8, 6];
        let folder = scratch("turn-webp");

        for (whole, orientation) in webps().into_iter().zip(orientations) {
            let path = put(&folder, "a.webp", &whole);

            turn_the_file(&path, Side::Right).unwrap();

            let new = fs::read(&path).unwrap();
            let data = |bytes: &[u8]| {
                parts::of_a_riff(bytes, 12)
                    .find(|part| part.kind.starts_with(b"VP8") && &part.kind != b"VP8X")
                    .map(|part| bytes[part.start..part.end].to_vec())
                    .unwrap()
            };
            let kinds: Vec<[u8; 4]> = parts::of_a_riff(&new, 12).map(|part| part.kind).collect();
            let exif_at = kinds.iter().position(|kind| kind == b"EXIF").unwrap();

            assert_eq!(kinds[0], *b"VP8X");
            assert!(kinds.iter().skip(exif_at + 1).all(|kind| kind == b"XMP "));
            assert_eq!(data(&new), data(&whole));
            assert_eq!(orientation_of(&new), orientation);
            assert_eq!(
                decoded(&new, 0).unwrap(),
                Turn::of(u32::from(orientation)).applied(stored(&whole, 0).unwrap())
            );
        }

        fs::remove_dir_all(folder).unwrap();
    }

    fn indexed(width: u16, height: u16, step: u16) -> Vec<u8> {
        (0..width * height)
            .map(|at| ((at / step + at % 3) % 4) as u8)
            .collect()
    }

    fn animated_gif() -> Vec<u8> {
        const SCREEN: (u16, u16) = (13, 11);
        const SEE_THROUGH: u8 = 3;

        let palette = [255, 0, 0, 0, 255, 0, 0, 0, 255, 9, 9, 9];
        let frames = [
            ((0, 0), SCREEN, DisposalMethod::Keep, false, 7, None),
            ((2, 1), (6, 9), DisposalMethod::Background, true, 11, None),
            (
                (5, 3),
                (7, 4),
                DisposalMethod::Previous,
                false,
                13,
                Some(vec![1, 2, 3, 40, 50, 60, 70, 80, 90, 0, 0, 0]),
            ),
            ((1, 2), (3, 8), DisposalMethod::Keep, true, 17, None),
        ];
        let mut bytes = Vec::new();

        let mut encoder = gif::Encoder::new(&mut bytes, SCREEN.0, SCREEN.1, &palette).unwrap();

        encoder.set_repeat(Repeat::Finite(2)).unwrap();

        for (number, (at, size, dispose, is_interlaced, delay, local)) in
            frames.into_iter().enumerate()
        {
            let mut buffer = indexed(size.0, size.1, number as u16 + 2);

            if is_interlaced {
                let rows: Vec<&[u8]> = buffer.chunks(usize::from(size.0)).collect();
                let passes = [(0, 8), (4, 8), (2, 4), (1, 2)];

                buffer = passes
                    .iter()
                    .flat_map(|&(from, step)| (from..rows.len()).step_by(step))
                    .flat_map(|row| rows[row].to_vec())
                    .collect();
            }

            encoder
                .write_frame(&gif::Frame {
                    left: at.0,
                    top: at.1,
                    width: size.0,
                    height: size.1,
                    buffer: buffer.into(),
                    delay,
                    dispose,
                    interlaced: is_interlaced,
                    transparent: Some(SEE_THROUGH),
                    palette: local,
                    ..gif::Frame::default()
                })
                .unwrap();
        }

        drop(encoder);
        bytes.pop();
        bytes.extend(COMMENT);
        bytes.push(b';');
        bytes
    }

    fn played(bytes: &[u8]) -> Vec<(Pixels, Duration)> {
        let mut moving = Moving::of(bytes.into(), Keeps::NothingOfItsOwn).unwrap();

        std::iter::from_fn(|| moving.next().unwrap())
            .map(|frame| (frame.pixels, frame.lasts))
            .collect()
    }

    fn said_of_the_frames(bytes: &[u8]) -> Vec<SaidOfAFrame> {
        let mut decoder = gif::DecodeOptions::new()
            .read_info(Cursor::new(bytes))
            .unwrap();

        std::iter::from_fn(|| {
            decoder.next_frame_info().unwrap().map(|frame| {
                (
                    frame.delay,
                    frame.dispose,
                    frame.transparent,
                    frame.palette.clone(),
                )
            })
        })
        .collect()
    }

    #[test]
    fn every_frame_of_a_gif_is_turned_and_everything_else_is_kept() {
        let folder = scratch("turn-gif");
        let gif = animated_gif();
        let before = played(&gif);

        assert_eq!(before.len(), 3 * 4);

        for side in SIDES {
            let path = put(&folder, "a.gif", &gif);

            turn_the_file(&path, side).unwrap();

            let turned = fs::read(&path).unwrap();
            let after = played(&turned);

            assert_eq!(after.len(), before.len(), "{side:?}");

            for (number, ((was, lasted), (is, lasts))) in before.iter().zip(&after).enumerate() {
                assert_eq!(*is, side.applied(was), "{side:?} frame {number}");
                assert_eq!(lasts, lasted);
            }

            assert_eq!(said_of_the_frames(&turned), said_of_the_frames(&gif));
            assert!(turned.ends_with(&[COMMENT, b";"].concat()));
            assert_eq!(turned[13..13 + 12], gif[13..13 + 12]);
        }

        let path = put(&folder, "a.gif", &gif);

        for _ in 0..4 {
            turn_the_file(&path, Side::Right).unwrap();
        }

        assert_eq!(played(&fs::read(&path).unwrap()), before);

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn frames_that_reach_past_the_screen_are_turned_as_they_are_seen() {
        let folder = scratch("turn-gif-past");
        let frame = |at, size: (u16, u16), indices| GifFrame {
            at,
            size,
            indices,
            delay: 5,
            dispose: DisposalMethod::Keep,
            is_interlaced: false,
        };
        let (first, second) = (indexed(6, 3, 2), indexed(5, 4, 3));

        let gif = gif_of(
            (4, 4),
            Repeat::Infinite,
            &[
                frame((0, 0), (6, 3), &first),
                frame((3, 2), (5, 4), &second),
            ],
        );
        let path = put(&folder, "a.gif", &gif);
        let before = Moving::of(gif.into(), Keeps::NothingOfItsOwn)
            .unwrap()
            .next()
            .unwrap()
            .unwrap();

        turn_the_file(&path, Side::Left).unwrap();

        let mut moving =
            Moving::of(fs::read(&path).unwrap().into(), Keeps::NothingOfItsOwn).unwrap();

        assert_eq!(
            moving.next().unwrap().unwrap().pixels,
            Side::Left.applied(&before.pixels)
        );
        assert_eq!(
            moving.size(),
            Size {
                width: 4,
                height: 6
            }
        );

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_broken_or_cut_off_gif_is_turned_whole_or_left_alone() {
        let folder = scratch("turn-gif-broken");
        let gif = animated_gif();

        for length in 6..gif.len() {
            let cut = &gif[..length];
            let path = put(&folder, "a.gif", cut);

            if turn_the_file(&path, Side::Right).is_err() {
                assert_eq!(fs::read(&path).unwrap(), cut, "{length}");
            }
        }

        for at in 6..gif.len() {
            for flipped in [0x01, 0x80, 0xff] {
                let mut broken = gif.clone();

                broken[at] ^= flipped;

                let _ = of_gif::turned(&broken, Side::Left);
            }
        }

        fs::remove_dir_all(folder).unwrap();
    }

    fn animated_png(
        colour: png::ColorType,
        depth: png::BitDepth,
        separate_default: bool,
    ) -> Vec<u8> {
        const WIDE: u32 = 5;
        const TALL: u32 = 3;

        let mut bytes = Vec::new();
        let samples = colour.samples() * depth as usize;
        let line = |width: u32| (width as usize * samples).div_ceil(8);
        let data = |width: u32, height: u32, from: u8| -> Vec<u8> {
            (0..line(width) * height as usize)
                .map(|at| {
                    let value = from.wrapping_add((at as u8).wrapping_mul(37));

                    if colour == png::ColorType::Indexed {
                        value % 4
                    } else {
                        value
                    }
                })
                .collect()
        };
        let mut encoder = png::Encoder::new(&mut bytes, WIDE, TALL);

        encoder.set_color(colour);
        encoder.set_depth(depth);
        encoder.set_animated(3, 0).unwrap();
        encoder.set_sep_def_img(separate_default).unwrap();

        if colour == png::ColorType::Indexed {
            encoder.set_palette(vec![255, 0, 0, 0, 255, 0, 0, 0, 255, 9, 9, 9]);
        }

        let mut writer = encoder.write_header().unwrap();

        if separate_default {
            writer.write_image_data(&data(WIDE, TALL, 3)).unwrap();
        }

        writer.set_frame_delay(1, 10).unwrap();
        writer.write_image_data(&data(WIDE, TALL, 11)).unwrap();

        for (width, height, x, y, from) in [(2, 1, 3, 1, 80), (3, 2, 1, 0, 140)] {
            writer.reset_frame_position().unwrap();
            writer.set_frame_dimension(width, height).unwrap();
            writer.set_frame_position(x, y).unwrap();
            writer.set_blend_op(png::BlendOp::Over).unwrap();
            writer.set_dispose_op(png::DisposeOp::Previous).unwrap();
            writer.write_image_data(&data(width, height, from)).unwrap();
        }

        writer.finish().unwrap();
        bytes
    }

    fn frames_of(bytes: &[u8]) -> Vec<(Pixels, Duration)> {
        let mut moving = Moving::of(bytes.into(), Keeps::NothingOfItsOwn).unwrap();

        std::iter::from_fn(|| moving.next().unwrap())
            .take(8)
            .map(|frame| (frame.pixels, frame.lasts))
            .collect()
    }

    #[test]
    fn every_frame_of_an_animated_png_is_turned_to_where_it_belongs() {
        use png::{BitDepth, ColorType};

        for (colour, depth) in [
            (ColorType::Rgba, BitDepth::Eight),
            (ColorType::Rgb, BitDepth::Sixteen),
            (ColorType::Indexed, BitDepth::Eight),
            (ColorType::Grayscale, BitDepth::One),
        ] {
            for separate_default in [false, true] {
                let whole = animated_png(colour, depth, separate_default);
                let before = frames_of(&whole);

                assert!(before.len() > 3, "{colour:?}");

                for side in SIDES {
                    let turned = turned_bytes(&whole, side);
                    let after = frames_of(&turned);
                    let expected: Vec<_> = before
                        .iter()
                        .map(|(pixels, lasts)| (side.applied(pixels), *lasts))
                        .collect();

                    assert_eq!(after, expected, "{colour:?} {depth:?} {separate_default}");
                    assert_eq!(frames_of(&turned_bytes(&turned, side_back(side))), before);
                }
            }
        }
    }

    #[test]
    fn a_frame_is_found_where_it_is_seen_in_every_way_a_camera_is_held() {
        let stored = Size {
            width: 7,
            height: 4,
        };
        let part = Rect::new(2, 1, 3, 2);
        let pixels = Pixels {
            size: stored,
            bytes: (0..28_u8)
                .flat_map(|at| [at, at, at, 255])
                .collect::<Vec<_>>(),
        };

        for orientation in 1..=8 {
            let turn = Turn::of(orientation);
            let seen = turn.seen(part, stored);

            assert_eq!(
                turn.applied(pixels.clone()).cut(seen),
                turn.applied(pixels.cut(part)),
                "{orientation}"
            );
        }
    }

    #[test]
    fn a_png_that_moves_and_is_cut_off_or_spoilt_anywhere_is_turned_or_refused_without_a_fault() {
        let whole = animated_png(png::ColorType::Rgb, png::BitDepth::Eight, false);
        let folder = scratch("turn-spoilt-apng");

        for length in 0..whole.len() {
            let path = put(&folder, "a", &whole[..length]);
            let _ = turn_the_file(&path, Side::Right);
        }

        for place in 0..whole.len() {
            for spoilt in [0x00, 0x7f, 0x80, 0xff] {
                let mut bytes = whole.clone();

                bytes[place] = spoilt;

                let path = put(&folder, "a", &bytes);
                let _ = turn_the_file(&path, Side::Right);
            }
        }

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_gif_with_a_block_of_written_text_is_turned_and_its_place_with_it() {
        let mut whole = gif_of(
            (6, 4),
            Repeat::Infinite,
            &[GifFrame {
                at: (0, 0),
                size: (1, 1),
                indices: &[0],
                delay: 1,
                dispose: DisposalMethod::Keep,
                is_interlaced: false,
            }],
        );
        let text = [
            &[0x21, 0x01, 12][..],
            &[1, 0, 2, 0, 3, 0, 1, 0],
            &[8, 8, 1, 0],
            &[2, b'h', b'i', 0],
        ]
        .concat();

        whole.pop();
        whole.extend(&text);
        whole.push(b';');

        let turned = turned_bytes(&whole, Side::Right);
        let at = turned
            .windows(3)
            .position(|window| window == [0x21, 0x01, 12])
            .unwrap();

        assert_eq!(
            turned[at..at + text.len()],
            [
                &[0x21, 0x01, 12][..],
                &[1, 0, 1, 0, 1, 0, 3, 0],
                &text[11..],
            ]
            .concat()
        );
        assert_eq!(turned_bytes(&turned, Side::Left), {
            let folder = scratch("turn-text-twice");
            let path = put(&folder, "a", &whole);

            turn_the_file(&path, Side::Right).unwrap();
            turn_the_file(&path, Side::Left).unwrap();

            let twice = fs::read(&path).unwrap();

            fs::remove_dir_all(folder).unwrap();
            twice
        });
    }

    fn side_back(side: Side) -> Side {
        match side {
            Side::Right => Side::Left,
            Side::Left => Side::Right,
        }
    }

    #[test]
    fn what_cannot_be_turned_is_told_and_left_alone() {
        let folder = scratch("turn-refused");
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"/>"#.to_vec();
        let frame_beyond = {
            let control = [0_u32, 2, 1, 1, 0]
                .iter()
                .flat_map(|number| number.to_be_bytes())
                .chain([0, 1, 0, 10, 0, 0])
                .collect();

            small_png(
                &[
                    (*b"acTL", [0, 0, 0, 1, 0, 0, 0, 0].to_vec()),
                    (*b"fcTL", control),
                ],
                [1, 2, 3],
            )
        };
        let unknown_critical = small_png(&[(*b"NEeD", Vec::new())], [1, 2, 3]);

        for whole in [svg, frame_beyond, unknown_critical] {
            let path = put(&folder, "a", &whole);

            assert!(matches!(
                turn_the_file(&path, Side::Right),
                Err(Error::CannotBeTurned { .. })
            ));
            assert_eq!(fs::read(&path).unwrap(), whole);
        }

        let text = put(&folder, "a", b"text");

        assert!(matches!(
            turn_the_file(&text, Side::Right),
            Err(Error::Unknown)
        ));
        assert!(matches!(
            turn_the_file(&folder.join("none"), Side::Right),
            Err(Error::Read { .. })
        ));
        assert!(matches!(
            turn_the_file(&folder, Side::Right),
            Err(Error::NotAFile { .. })
        ));
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_link_stays_one_rights_are_kept_and_nothing_is_left_beside_the_file() {
        let folder = scratch("turn-safely");
        let path = put(&folder, "a.jpg", &photo(&[]));
        let link = folder.join("link.jpg");

        fs::set_permissions(&path, fs::Permissions::from_mode(0o750)).unwrap();
        symlink("a.jpg", &link).unwrap();

        turn_the_file(&link, Side::Right).unwrap();

        assert!(link.is_symlink());
        assert_eq!(orientation_of(&fs::read(&path).unwrap()), 6);
        assert_eq!(fs::metadata(&path).unwrap().mode() & 0o7777, 0o750);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);

        let other = folder.join("other.jpg");

        fs::hard_link(&path, &other).unwrap();

        let file = fs::metadata(&path).unwrap().ino();

        turn_the_file(&path, Side::Right).unwrap();

        assert_eq!(fs::metadata(&path).unwrap().ino(), file);
        assert_eq!(orientation_of(&fs::read(&other).unwrap()), 3);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 3);

        fs::set_permissions(&path, fs::Permissions::from_mode(0o400)).unwrap();

        if fs::OpenOptions::new().write(true).open(&path).is_err() {
            assert!(matches!(
                turn_the_file(&path, Side::Right),
                Err(Error::Write { .. })
            ));
        }

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_file_cut_off_or_spoilt_anywhere_is_turned_or_refused_without_a_fault() {
        let order = Written { is_little: true };
        let jpeg = with_a_second_picture(order, false, Some(exif_segment(&order.tiff(None, b""))));
        let png = small_png(&[(*b"eXIf", order.tiff(Some(6), b""))], [1, 2, 3]);
        let [still, extended, with_exif, _] = webps();
        let moving = moving_webp((1, 1), 0, &[], &[]);
        let endless = [vec![0xff, 0xd8], vec![0xff; 4096]].concat();
        let pixels = |bytes: &[u8], side| {
            let turned = match Kind::of(bytes) {
                Some(Kind::Jpeg) => super::of_jpeg::turned(bytes, side),
                Some(Kind::Png) => super::of_png::turned(bytes, side).ok().flatten(),
                Some(Kind::WebP) => super::of_webp::turned(bytes, side),
                _ => None,
            };

            turned.map(|turned| decoded(&turned, 8).map(|pixels: Pixels| pixels.size))
        };

        assert!(pixels(&endless, Side::Right).is_none());

        for whole in [jpeg, png, still, extended, with_exif, moving] {
            for length in 0..whole.len() {
                pixels(&whole[..length], Side::Right);
            }

            for place in 0..whole.len() {
                for spoilt in [0x00, 0x7f, 0x80, 0xff] {
                    let mut bytes = whole.clone();

                    bytes[place] = spoilt;
                    pixels(&bytes, Side::Left);
                }
            }
        }

        let cut_png = small_png(&[], [1, 2, 3]);

        for length in 8..cut_png.len() {
            let refused = super::of_png::turned(&cut_png[..length], Side::Right);

            assert!(matches!(refused, Ok(None) | Err(_)), "{length}");
        }
    }
}
