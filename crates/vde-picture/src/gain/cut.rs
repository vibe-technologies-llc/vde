use std::{array, io::Cursor};

use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use vde_color::Primaries;
use vde_core::{Rect, Size};

use crate::{
    cutting::{Coding, cut_a_bare_jpeg},
    gain::{
        Base, Between, GainMap, Head, LEVELS, POWER_OF_APPLES_MAP, Rule, Samples, Segments, Stops,
        VERSION_OF_ULTRA_HDR, primaries_of, told,
    },
    shot::shot_in,
    turn::Turn,
};

type Levels = [u8; LEVELS];

#[derive(Clone, Copy)]
struct Span {
    from: u64,
    to: u64,
    whole: u64,
    samples: u64,
}

#[derive(Clone, Copy)]
struct Frame {
    across: Span,
    down: Span,
}

struct Meaning {
    stops: Stops,
    profile: Option<Vec<u8>>,
}

pub(crate) fn with_the_map_of(
    original: &[u8],
    cut: Vec<u8>,
    seen: Rect,
    coding: Coding,
) -> Vec<u8> {
    GainMap::of(original)
        .and_then(|map| map.cut_beside(&cut, original, seen, coding))
        .unwrap_or(cut)
}

impl GainMap<'_> {
    fn cut_beside(
        &self,
        cut: &[u8],
        original: &[u8],
        seen: Rect,
        coding: Coding,
    ) -> Option<Vec<u8>> {
        let base = Base::of(original)?;
        let turn = shot_in(&mut Cursor::new(original)).turn;

        let all = Rect {
            size: turn.size_of(base.size),
            ..Rect::default()
        };

        let part = turn.stored(seen.shared_with(&all)?, base.size);
        let head = Head::of_a_map(self.jpeg, base.size)?;

        let frame = Frame::of(part, base.size, head.size)?;
        let (stops, levels) = self.rule.in_stops();

        let is_the_same_for_all = head.channels == 1 && stops.are_the_same();
        let without_loss = match (self.rule, coding) {
            (Rule::InStops(_), Coding::AsStored) => frame
                .on_samples()
                .and_then(|part| cut_a_bare_jpeg(self.jpeg, part)),
            _ => None,
        };

        let (jpeg, stops) = if let Some(jpeg) = without_loss {
            (jpeg, stops)
        } else {
            let mut samples = Samples::decoded(head)?;

            let profile = samples.profile.take();
            let cut = samples.cut(frame, &levels);

            let (upright, meaning) = match coding {
                Coding::AsStored => (cut, Meaning { stops, profile }),
                Coding::Anew => (
                    cut.turned(turn),
                    Meaning::in_srgb(stops, profile.as_deref(), &base, is_the_same_for_all),
                ),
            };

            let profile = meaning
                .profile
                .filter(|_| meaning.stops.is_in_other_colours);

            (upright.encoded(profile.as_deref())?, meaning.stops)
        };

        let said_ultra_hdr = Segments::of(self.jpeg)
            .xmp
            .is_some_and(|xmp| xmp.contains(VERSION_OF_ULTRA_HDR));
        let can_be_said_in_it = !stops.is_in_other_colours || is_the_same_for_all;

        told::together(cut, &jpeg, &stops, said_ultra_hdr || can_be_said_in_it)
    }
}

impl Meaning {
    fn in_srgb(
        stops: Stops,
        profile: Option<&[u8]>,
        base: &Base,
        is_the_same_for_all: bool,
    ) -> Self {
        let said_by_the_map =
            profile.filter(|profile| stops.is_in_other_colours && primaries_of(profile).is_some());
        let said_by_the_base = base.profile.as_deref().filter(|_| {
            !is_the_same_for_all && !base.colours.primaries.are_near(&Primaries::BT709)
        });

        let profile = said_by_the_map.or(said_by_the_base);

        Self {
            stops: Stops {
                is_in_other_colours: profile.is_some(),
                ..stops
            },
            profile: profile.map(<[u8]>::to_vec),
        }
    }
}

impl Stops {
    pub(super) fn are_the_same(&self) -> bool {
        [
            self.least,
            self.most,
            self.gamma,
            self.offset_of_the_base,
            self.offset_of_the_bright,
        ]
        .iter()
        .all(|[red, green, blue]| red == green && green == blue)
    }
}

impl Rule {
    fn in_stops(&self) -> (Stops, Box<Levels>) {
        let levels = |meant: &dyn Fn(f64) -> f64| -> Box<Levels> {
            Box::new(array::from_fn(|level| {
                (meant(level as f64 / (LEVELS - 1) as f64) * 255.0).round() as u8
            }))
        };

        match *self {
            Self::InStops(stops) => (stops, levels(&|value| value)),

            Self::Apple { headroom } => {
                let most = headroom.log2();
                let stops = Stops {
                    least: [0.0; 3],
                    most: [most; 3],
                    gamma: [1.0; 3],
                    offset_of_the_base: [0.0; 3],
                    offset_of_the_bright: [0.0; 3],
                    from: 0.0,
                    to: most,
                    is_in_other_colours: false,
                };

                (
                    stops,
                    levels(&|value| {
                        (1.0 + (headroom - 1.0) * value.powf(POWER_OF_APPLES_MAP)).log2() / most
                    }),
                )
            }
        }
    }
}

impl Span {
    fn of(from: i32, to: i32, whole: i32, samples: i32) -> Option<Self> {
        let length = |number: i32| u64::try_from(number).ok();
        let span = Self {
            from: length(from)?,
            to: length(to)?,
            whole: length(whole)?,
            samples: length(samples)?,
        };

        (span.from < span.to && span.to <= span.whole && span.samples > 0).then_some(span)
    }

    fn count(self) -> u64 {
        ((self.to - self.from) * self.samples).div_ceil(self.whole)
    }

    fn on_samples(self) -> Option<(i32, i32)> {
        let on = |place: u64| {
            let place = place * self.samples;

            place
                .is_multiple_of(self.whole)
                .then_some((place / self.whole) as i32)
        };

        Some((on(self.from)?, on(self.to)?))
    }

    fn places(self) -> Vec<Between> {
        const PARTS_OF_HALF_A_SAMPLE: u64 = 128;

        let Self {
            from,
            to,
            whole,
            samples,
        } = self;
        let count = self.count();

        let least = (from * samples / whole) as usize;
        let most = (to * samples).div_ceil(whole) as usize - 1;

        (0..count)
            .map(|place| {
                let halves = 2 * count * from + (2 * place + 1) * (to - from);
                let at = halves * samples * PARTS_OF_HALF_A_SAMPLE / (count * whole);

                Between::at(at.saturating_sub(PARTS_OF_HALF_A_SAMPLE), least, most)
            })
            .collect()
    }
}

impl Frame {
    fn of(part: Rect, whole: Size, samples: Size) -> Option<Self> {
        Some(Self {
            across: Span::of(part.origin.x, part.right(), whole.width, samples.width)?,
            down: Span::of(part.origin.y, part.bottom(), whole.height, samples.height)?,
        })
    }

    fn on_samples(self) -> Option<Rect> {
        let (left, right) = self.across.on_samples()?;
        let (top, bottom) = self.down.on_samples()?;

        Some(Rect::new(left, top, right - left, bottom - top))
    }
}

impl Samples {
    fn cut(self, frame: Frame, levels: &Levels) -> Self {
        let channels = self.channels;
        let (across, down) = (frame.across.places(), frame.down.places());

        let mut mixed = vec![0; self.size.width as usize * channels];
        let mut bytes = Vec::with_capacity(across.len() * down.len() * channels);

        for row in &down {
            self.mix_the_rows(*row, &mut mixed);

            for between in &across {
                let first = &mixed[between.first * channels..][..channels];
                let second = &mixed[between.second * channels..][..channels];

                bytes.extend(first.iter().zip(second).map(|(first, second)| {
                    let level = first * (256 - between.along) + second * between.along;

                    levels[((level + (1 << 11)) >> 12) as usize]
                }));
            }
        }

        Self {
            size: Size {
                width: across.len() as i32,
                height: down.len() as i32,
            },
            channels,
            bytes,
            profile: None,
        }
    }

    fn turned(self, turn: Turn) -> Self {
        if turn == Turn::default() {
            return self;
        }

        let wide = self.size.width as usize;
        let mut bytes = vec![0; self.bytes.len()];

        if self.channels == 1 {
            turn.lay(self.bytes.as_chunks::<1>().0, wide, bytes.as_chunks_mut().0);
        } else {
            turn.lay(self.bytes.as_chunks::<3>().0, wide, bytes.as_chunks_mut().0);
        }

        Self {
            size: turn.size_of(self.size),
            bytes,
            ..self
        }
    }

    fn encoded(&self, profile: Option<&[u8]>) -> Option<Vec<u8>> {
        const QUALITY: u8 = 98;

        let mut jpeg = Vec::new();

        let mut encoder = Encoder::new(&mut jpeg, QUALITY);
        let colours = if self.channels == 1 {
            ColorType::Luma
        } else {
            ColorType::Rgb
        };

        encoder.set_sampling_factor(SamplingFactor::R_4_4_4);
        encoder.set_optimized_huffman_tables(true);

        if let Some(profile) = profile {
            encoder.add_icc_profile(profile).ok()?;
        }

        encoder
            .encode(
                &self.bytes,
                u16::try_from(self.size.width).ok()?,
                u16::try_from(self.size.height).ok()?,
                colours,
            )
            .ok()?;
        Some(jpeg)
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, io::Cursor, path::PathBuf};

    use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
    use vde_color::Primaries;
    use vde_core::{Deep, Pixels, Rect, Size};

    use crate::{
        Coding, cut_out, decoded,
        gain::{
            Base, GainMap, Headroom, Rule, Samples, Segments, of_iso_21496, of_ultra_hdr,
            tests::{apples_exif, fractions, iso_segment},
        },
        made::{profile_segments, scratch, segment, with_a_map, xmp_segment},
        shot::shot_in,
        turn::Turn,
    };

    const SCREEN: f64 = 8.0;
    const WHOLE: Size = Size {
        width: 256,
        height: 192,
    };
    const ULTRA_HDR: &str = "hdrgm:Version=\"1.0\" hdrgm:GainMapMin=\"-0.25\" \
                             hdrgm:GainMapMax=\"2.321928\" hdrgm:Gamma=\"1.3\" \
                             hdrgm:HDRCapacityMax=\"2.321928\"/>";
    const ULTRA_HDR_OF_EACH: &str = "hdrgm:Version=\"1.0\" hdrgm:HDRCapacityMax=\"2.5\">\
                                     <hdrgm:GainMapMax><rdf:Seq><rdf:li>1.5</rdf:li>\
                                     <rdf:li>2</rdf:li><rdf:li>2.5</rdf:li></rdf:Seq>\
                                     </hdrgm:GainMapMax></rdf:Description>";
    const APPLES: &str = "apdi:AuxiliaryImageType=\"urn:com:apple:photo:2020:aux:hdrgainmap\" \
                          HDRGainMap:HDRGainMapVersion=\"65536\"/>";

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Saying {
        Iso,
        UltraHdr,
        Apple,
    }

    struct Apart {
        most: u16,
        average: f64,
    }

    struct File {
        folder: PathBuf,
        path: PathBuf,
    }

    impl File {
        fn new(name: &str) -> Self {
            let folder = scratch(name);

            Self {
                path: folder.join("a.jpg"),
                folder,
            }
        }

        fn cut(&self, bytes: &[u8], part: Rect, coding: Coding) -> Vec<u8> {
            fs::write(&self.path, bytes).unwrap();
            cut_out(&self.path, part, coding).unwrap()
        }
    }

    impl Drop for File {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    impl Saying {
        const ALL: [Self; 3] = [Self::Iso, Self::UltraHdr, Self::Apple];

        fn segment(self, is_grey: bool) -> Vec<u8> {
            let channel = |most: i32| [(-1, 4), (most, 4), (13, 10), (1, 64), (1, 64)];

            match (self, is_grey) {
                (Self::Iso, true) => iso_segment(
                    0x40,
                    &[fractions(&[(0, 1), (9, 4)]), fractions(&channel(9))].concat(),
                ),

                (Self::Iso, false) => iso_segment(
                    0xc0,
                    &[
                        fractions(&[(0, 1), (9, 4)]),
                        fractions(&channel(7)),
                        fractions(&channel(8)),
                        fractions(&channel(9)),
                    ]
                    .concat(),
                ),

                (Self::UltraHdr, true) => xmp_segment(ULTRA_HDR),
                (Self::UltraHdr, false) => xmp_segment(ULTRA_HDR_OF_EACH),
                (Self::Apple, _) => xmp_segment(APPLES),
            }
        }
    }

    fn encoded(
        (width, height): (i32, i32),
        before: &[Vec<u8>],
        quality: u8,
        is_grey: bool,
        colour: impl Fn(i32, i32) -> [u8; 3],
    ) -> Vec<u8> {
        let samples: Vec<u8> = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .flat_map(|(x, y)| {
                colour(x, y)
                    .into_iter()
                    .take(if is_grey { 1 } else { 3 })
                    .collect::<Vec<_>>()
            })
            .collect();
        let mut bytes = Vec::new();

        let mut encoder = Encoder::new(&mut bytes, quality);

        encoder.set_sampling_factor(SamplingFactor::R_4_4_4);
        encoder
            .encode(
                &samples,
                width as u16,
                height as u16,
                if is_grey {
                    ColorType::Luma
                } else {
                    ColorType::Rgb
                },
            )
            .unwrap();

        [&bytes[..2], &before.concat(), &bytes[2..]].concat()
    }

    fn wave(along: i32, whole: i32, turns: f64) -> f64 {
        let along = f64::from(along) / f64::from(whole);

        (along * turns * std::f64::consts::TAU)
            .sin()
            .mul_add(0.5, 0.5)
    }

    fn photo(saying: Saying, smaller: i32, is_grey: bool, orientation: u16) -> Vec<u8> {
        let base = encoded((WHOLE.width, WHOLE.height), &[], 98, false, |x, y| {
            let level =
                120.0 + 60.0 * wave(x, WHOLE.width, 1.3) + 50.0 * wave(y, WHOLE.height, 1.0);

            [level as u8, (level * 0.95) as u8, (level * 0.9) as u8]
        });
        let (width, height) = (WHOLE.width / smaller, WHOLE.height / smaller);

        let map = encoded(
            (width, height),
            &[saying.segment(is_grey)],
            100,
            is_grey,
            |x, y| {
                let level = 30.0 + 130.0 * wave(x, width, 1.0) + 80.0 * wave(y, height, 0.7);

                [level as u8, (level * 0.9) as u8, (level * 0.8) as u8]
            },
        );

        with_a_map(&base, &[apples_exif((6, 5), (1, 200), orientation)], &map)
    }

    fn lit(bytes: &[u8]) -> (Pixels, Primaries) {
        let raised = GainMap::of(bytes)
            .expect("no map was found")
            .raised(bytes, Headroom::of(SCREEN))
            .expect("the map was not taken");
        let size = raised.size();
        let mut pixels = vec![0; (size.width * size.height * 4) as usize];

        let deep = raised.lay_into(&mut pixels).unwrap();
        let upright = shot_in(&mut Cursor::new(bytes)).turn.applied(Pixels {
            size,
            bytes: pixels,
        });

        (upright, deep.colours.primaries)
    }

    fn codes_apart(before: &Pixels, after: &Pixels) -> Apart {
        assert_eq!(before.size, after.size);

        let apart: Vec<u16> = before
            .bytes
            .as_chunks()
            .0
            .iter()
            .zip(after.bytes.as_chunks().0)
            .flat_map(|(before, after)| {
                let (before, after) = (Deep::codes_of(*before), Deep::codes_of(*after));

                [0, 1, 2].map(|channel| before[channel].abs_diff(after[channel]))
            })
            .collect();

        Apart {
            most: apart.iter().copied().max().unwrap(),
            average: apart.iter().map(|apart| f64::from(*apart)).sum::<f64>() / apart.len() as f64,
        }
    }

    fn part_for(coding: Coding, original: &[u8]) -> Rect {
        let whole = shot_in(&mut Cursor::new(original)).turn.size_of(WHOLE);
        let part = Rect::new(43, 37, 101, 87);

        match coding {
            Coding::Anew => part,
            Coding::AsStored => crate::cutting::grid_of_a_jpeg(original)
                .unwrap()
                .grown(part, whole),
        }
    }

    #[test]
    fn the_light_of_a_part_is_that_of_the_same_part_of_the_whole() {
        const MOST_APART: u16 = 9;
        const MOST_APART_AT_THE_EDGES: u16 = 12;
        const MOST_APART_ON_AVERAGE: f64 = 1.0;

        let file = File::new("light-of-a-part");

        for saying in Saying::ALL {
            for (smaller, is_grey) in [(2, true), (2, false), (8, true), (8, false)] {
                for orientation in 1..=8 {
                    let original = photo(saying, smaller, is_grey, orientation);
                    let (whole, _) = lit(&original);

                    for coding in [Coding::AsStored, Coding::Anew] {
                        let part = part_for(coding, &original);
                        let cut = file.cut(&original, part, coding);

                        let (wanted, (light, _)) = (whole.cut(part), lit(&cut));
                        let inside = Rect::new(
                            smaller,
                            smaller,
                            part.size.width - 2 * smaller,
                            part.size.height - 2 * smaller,
                        );

                        let at_the_edges = codes_apart(&wanted, &light);
                        let within = codes_apart(&wanted.cut(inside), &light.cut(inside));
                        let told =
                            format!("{saying:?} {smaller} grey {is_grey} {orientation} {coding:?}");

                        assert!(at_the_edges.most <= MOST_APART_AT_THE_EDGES, "{told}");
                        assert!(within.most <= MOST_APART, "{told}");
                        assert!(at_the_edges.average < MOST_APART_ON_AVERAGE, "{told}");
                    }
                }
            }
        }
    }

    #[test]
    fn what_says_how_the_map_is_read_stays_the_very_same_and_is_said_in_every_way() {
        let file = File::new("said-of-a-part");

        for saying in Saying::ALL {
            for is_grey in [true, false] {
                let original = photo(saying, 2, is_grey, 6);

                for coding in [Coding::AsStored, Coding::Anew] {
                    let cut = file.cut(&original, part_for(coding, &original), coding);
                    let (was, is) = (GainMap::of(&original).unwrap(), GainMap::of(&cut).unwrap());

                    if let Rule::InStops(stops) = is.rule {
                        let (wanted, _) = was.rule.in_stops();

                        assert!((stops.to - wanted.to).abs() < 1e-12);

                        if saying != Saying::Apple {
                            assert_eq!(stops, wanted);
                        }
                    } else {
                        panic!("{saying:?} is said as Apple says it");
                    }

                    let (base, map) = (Segments::of(&cut), Segments::of(is.jpeg));
                    let length = format!("Item:Length=\"{}\"", is.jpeg.len());

                    let by_xmp = of_ultra_hdr(map.xmp.unwrap()).unwrap();
                    let by_iso = of_iso_21496(map.iso.unwrap()).unwrap();

                    assert!((by_xmp.to - by_iso.to).abs() < 1e-12);
                    assert!((by_xmp.most[2] - by_iso.most[2]).abs() < 1e-12);
                    assert!(base.xmp.unwrap().contains(&length));
                    assert!(base.xmp.unwrap().contains("hdrgm:Version=\"1.0\""));
                    assert_eq!(base.iso, Some(&[0; 4][..]));
                    assert!(cut.ends_with(is.jpeg));
                    assert!(cut[..cut.len() - is.jpeg.len()].ends_with(b"\xff\xd9"));
                    assert!(!cut.windows(9).any(|words| words == b"Apple iOS"));
                }
            }
        }
    }

    fn shown_to_the_edge_of_its_blocks(jpeg: &[u8]) -> Samples {
        let frame_at = jpeg
            .windows(2)
            .position(|mark| mark == [0xff, 0xc0])
            .unwrap();
        let mut revealed = jpeg.to_vec();

        for at in [frame_at + 5, frame_at + 7] {
            let length = u16::from_be_bytes([jpeg[at], jpeg[at + 1]]).next_multiple_of(8);

            revealed[at..at + 2].copy_from_slice(&length.to_be_bytes());
        }

        Samples::of_a_map(&revealed, WHOLE).unwrap()
    }

    #[test]
    fn nothing_of_the_light_that_was_cut_away_is_left_in_the_file() {
        const STAYS: u8 = 60;
        const GOES: u8 = 250;
        const MOST_APART: u8 = 6;

        let file = File::new("light-cut-away");
        let part = Rect::new(64, 48, 74, 58);

        for smaller in [1, 2, 8] {
            for is_grey in [true, false] {
                let size = (WHOLE.width / smaller, WHOLE.height / smaller);

                let map = encoded(
                    size,
                    &[Saying::Iso.segment(is_grey)],
                    100,
                    is_grey,
                    |x, y| {
                        let touches = |at: i32, from: i32, to: i32| {
                            at * smaller < to && (at + 1) * smaller > from
                        };
                        let stays = touches(x, part.origin.x, part.right())
                            && touches(y, part.origin.y, part.bottom());

                        [if stays { STAYS } else { GOES }; 3]
                    },
                );
                let base = encoded((WHOLE.width, WHOLE.height), &[], 90, false, |_, _| [90; 3]);

                let original = with_a_map(&base, &[], &map);

                for coding in [Coding::AsStored, Coding::Anew] {
                    let cut = file.cut(&original, part, coding);
                    let kept = shown_to_the_edge_of_its_blocks(GainMap::of(&cut).unwrap().jpeg);

                    for sample in kept.bytes {
                        assert!(
                            sample.abs_diff(STAYS) <= MOST_APART,
                            "{smaller} grey {is_grey} {coding:?}: {sample}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_map_whose_blocks_lie_on_the_frame_keeps_its_very_samples() {
        let file = File::new("map-on-its-blocks");
        let original = photo(Saying::Iso, 2, true, 1);
        let part = Rect::new(64, 48, 64, 80);

        let cut = file.cut(&original, part, Coding::AsStored);
        let samples =
            |bytes: &[u8]| Samples::of_a_map(GainMap::of(bytes).unwrap().jpeg, WHOLE).unwrap();

        let (was, is) = (samples(&original), samples(&cut));
        let wanted: Vec<u8> = was
            .bytes
            .chunks(128)
            .skip(24)
            .take(40)
            .flat_map(|row| row[32..64].to_vec())
            .collect();

        assert_eq!((is.size.width, is.size.height), (32, 40));
        assert_eq!(is.bytes, wanted);
    }

    #[test]
    fn a_map_for_each_channel_is_still_applied_in_the_colours_it_was_made_for() {
        const MOST_CODES_APART: u16 = 8;

        let file = File::new("map-in-its-colours");
        let profile = crate::colour::tests::p3_profile_that_says_what_it_is();

        for saying in [Saying::Iso, Saying::UltraHdr] {
            let plain = photo(saying, 2, false, 1);
            let map = GainMap::of(&plain).unwrap().jpeg;
            let base = encoded(
                (WHOLE.width, WHOLE.height),
                &profile_segments(&profile, 1),
                98,
                false,
                |x, _| [150 + (x / 8) as u8, 140, 130],
            );

            let original = with_a_map(&base, &[], map);
            let (whole, colours) = lit(&original);

            assert!(colours.are_near(&Primaries::DISPLAY_P3));

            for coding in [Coding::AsStored, Coding::Anew] {
                let part = part_for(coding, &original);
                let cut = file.cut(&original, part, coding);
                let (light, colours) = lit(&cut);

                let apart = codes_apart(&whole.cut(part), &light).most;

                assert!(colours.are_near(&Primaries::DISPLAY_P3));
                assert!(apart <= MOST_CODES_APART, "{saying:?} {coding:?}: {apart}");
            }

            let anew = file.cut(&original, part_for(Coding::Anew, &original), Coding::Anew);

            assert!(
                Base::of(&anew)
                    .unwrap()
                    .colours
                    .primaries
                    .are_near(&Primaries::BT709)
            );
            assert_eq!(
                Segments::of(GainMap::of(&anew).unwrap().jpeg).xmp.is_some(),
                saying == Saying::UltraHdr
                    || !GainMap::of(&anew).unwrap().rule.is_in_other_colours()
            );
        }
    }

    fn small_photo(saying: Saying) -> (usize, Vec<u8>) {
        let exif = apples_exif((6, 5), (1, 200), 6);
        let base = encoded((32, 24), &[], 80, false, |x, y| [(x * 4 + y * 3) as u8; 3]);
        let map = encoded((16, 12), &[saying.segment(true)], 80, true, |x, y| {
            [(x * 9 + y * 5) as u8; 3]
        });

        let original = with_a_map(&base, &[exif], &map);

        (original.len() - map.len(), original)
    }

    #[test]
    fn a_map_that_is_broken_or_cut_off_never_fails_the_crop() {
        let file = File::new("broken-map");
        let part = Rect::new(3, 8, 17, 15);

        for saying in Saying::ALL {
            let (map_at, original) = small_photo(saying);

            for coding in [Coding::AsStored, Coding::Anew] {
                let bare = file.cut(&original[..map_at], part, coding);
                let whole = file.cut(&original, part, coding);

                assert!(GainMap::of(&bare).is_none());
                assert!(GainMap::of(&whole).is_some());

                let size = decoded(&bare, 0).unwrap().size;
                let is_sound = |bytes: &[u8]| {
                    let cut = file.cut(bytes, part, coding);

                    assert_eq!(decoded(&cut, 0).unwrap().size, size);

                    if GainMap::of(bytes).is_none() {
                        assert_eq!(cut, bare);
                    }
                };

                for length in map_at..original.len() {
                    is_sound(&original[..length]);
                }

                for place in map_at..original.len() {
                    for spoilt in [0x00, 0x7f, 0xff] {
                        let mut bytes = original.clone();

                        bytes[place] = spoilt;
                        is_sound(&bytes);
                    }
                }
            }
        }
    }

    #[test]
    fn a_photo_spoilt_before_its_map_is_cut_or_refused_without_a_fault() {
        let file = File::new("broken-photo");
        let part = Rect::new(3, 8, 17, 15);
        let (map_at, original) = small_photo(Saying::Apple);

        for coding in [Coding::AsStored, Coding::Anew] {
            for place in 0..map_at {
                for spoilt in [0x00, 0x7f, 0xff] {
                    let mut bytes = original.clone();

                    bytes[place] = spoilt;
                    fs::write(&file.path, bytes).unwrap();

                    let _ = cut_out(&file.path, part, coding);
                }
            }
        }
    }

    #[test]
    fn a_jpeg_without_a_map_is_cropped_as_if_there_were_none() {
        let file = File::new("no-map");
        let base = encoded((64, 48), &[], 90, false, |x, y| [(x * 3 + y) as u8; 3]);
        let part = Rect::new(8, 8, 21, 17);

        let seen = decoded(&base, 0).unwrap().cut(part);
        let more = [&base[..2], &segment(0xe2, b"MPF\0MM\0*"), &base[2..]].concat();

        for bytes in [&base, &more] {
            assert_eq!(
                file.cut(bytes, part, Coding::Anew),
                crate::written::a_jpeg(&seen, None).unwrap()
            );

            let kept = file.cut(bytes, part, Coding::AsStored);

            assert_eq!(Some(kept), crate::cutting::cut_a_bare_jpeg(&base, part));
        }
    }

    #[test]
    fn a_map_is_turned_along_with_its_picture() {
        let samples = Samples {
            size: Size {
                width: 3,
                height: 2,
            },
            channels: 3,
            bytes: (1..=6).flat_map(|number| [number, 0, number]).collect(),
            profile: None,
        };
        let turned = samples.turned(Turn::of(6));
        let firsts: Vec<u8> = turned.bytes.iter().step_by(3).copied().collect();

        assert_eq!((turned.size.width, turned.size.height), (2, 3));
        assert_eq!(firsts, [4, 1, 5, 2, 6, 3]);
    }
}
