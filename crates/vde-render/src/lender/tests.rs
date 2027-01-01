mod drawn {
    use std::rc::Rc;

    use vde_color::{Coefficients, Range, Yuv};
    use vde_core::{DmaBuf, Size};
    use vde_vk::{Depth, Device, Error, Instance, Parted, Parting, Sheet};

    type Rgb = [u32; 3];

    #[derive(Clone, Copy, Debug)]
    pub(super) struct Film {
        pub(super) format: u32,
        pub(super) depth: Depth,
        pub(super) bits: u32,
        pub(super) coefficients: Coefficients,
    }

    pub(super) const FILMS: [Film; 2] = [
        Film {
            format: DmaBuf::NV12,
            depth: Depth::Eight,
            bits: 8,
            coefficients: Coefficients::Bt709,
        },
        Film {
            format: DmaBuf::P010,
            depth: Depth::Ten,
            bits: 10,
            coefficients: Coefficients::Bt2020,
        },
    ];

    impl Film {
        const fn most(self) -> u32 {
            (1 << self.bits) - 1
        }

        fn packed(self, [red, green, blue]: Rgb) -> [u8; 4] {
            (red << (2 * self.bits) | green << self.bits | blue).to_le_bytes()
        }

        pub(super) fn codes(self, rgb: [f64; 3]) -> [f64; 3] {
            let yuv = Yuv {
                coefficients: self.coefficients,
                ..Yuv::default()
            };
            let whole = if self.bits > 8 { 65535.0 / 64.0 } else { 255.0 };

            yuv.from_rgb(Range::Limited, self.bits)
                .applied_to(rgb)
                .map(|sample| sample * whole)
        }

        fn read(self, plane: &[u8]) -> Vec<f64> {
            if self.bits == 8 {
                return plane.iter().copied().map(f64::from).collect();
            }

            plane
                .as_chunks()
                .0
                .iter()
                .map(|sample| {
                    let sample = u16::from_le_bytes(*sample);

                    assert_eq!(sample % 64, 0, "bits below the ten are not empty");
                    f64::from(sample / 64)
                })
                .collect()
        }
    }

    fn device() -> Device {
        let instance = Instance::open().unwrap();
        let adapters = instance.adapters().unwrap();
        let able = adapters.iter().find(|adapter| adapter.can_draw()).unwrap();

        instance.device_to_draw(able).unwrap()
    }

    fn sheet_of(
        device: &Device,
        film: Film,
        size: Size,
        at: &impl Fn(i32, i32) -> Rgb,
    ) -> Rc<Sheet> {
        let bytes: Vec<u8> = (0..size.height)
            .flat_map(|y| (0..size.width).flat_map(move |x| film.packed(at(x, y))))
            .collect();

        Sheet::in_memory(device, size, film.depth, &bytes).unwrap()
    }

    fn parted(film: Film, size: Size, at: &impl Fn(i32, i32) -> Rgb) -> [Vec<f64>; 2] {
        let device = device();
        let sheet = sheet_of(&device, film, size, at);
        let onto = Parted::in_memory(&device, size.even(), film.format).unwrap();
        let mut parting = Parting::new(&device, size, film.format).unwrap();

        let _ = parting.parts(&sheet, &onto).unwrap();

        parting.wait().unwrap();
        onto.read(&device).unwrap().map(|plane| film.read(&plane))
    }

    pub(super) fn planes_vde_color_says(
        film: Film,
        size: Size,
        at: &impl Fn(i32, i32) -> Rgb,
    ) -> [Vec<f64>; 2] {
        let Size { width, height } = size.even();

        let seen = |x: i32, y: i32| {
            at(x.clamp(0, width - 1), y.clamp(0, height - 1))
                .map(|channel| f64::from(channel) / f64::from(film.most()))
        };

        let light = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| film.codes(seen(x, y))[0])
            .collect();
        let colour = (0..height / 2)
            .flat_map(|y| (0..width / 2).map(move |x| (x, y)))
            .flat_map(|(x, y)| {
                let around = [(-1, 0.125), (0, 0.25), (1, 0.125)]
                    .into_iter()
                    .flat_map(|(across, share)| [(across, 0, share), (across, 1, share)])
                    .fold([0.0; 3], |sum: [f64; 3], (across, down, share)| {
                        let colour = seen(2 * x + across, 2 * y + down);

                        [0, 1, 2].map(|channel| colour[channel].mul_add(share, sum[channel]))
                    });
                let [_, blue, red] = film.codes(around);

                [blue, red]
            })
            .collect();

        [light, colour]
    }

    fn assert_is_as_vde_color_says(film: Film, size: Size, at: &impl Fn(i32, i32) -> Rgb) {
        const A_STEP: f64 = 1.0;

        let found = parted(film, size, at);
        let wanted = planes_vde_color_says(film, size, at);

        for ((found, wanted), plane) in found.iter().zip(&wanted).zip(["light", "colour"]) {
            assert_eq!(found.len(), wanted.len());

            for (at, (found, wanted)) in found.iter().zip(wanted).enumerate() {
                assert!(
                    (found - wanted).abs() <= A_STEP,
                    "{film:?} {size:?} {plane} sample {at}: {found} is not {wanted}"
                );
            }
        }
    }

    #[test]
    #[ignore = "needs a Vulkan driver"]
    fn known_patches_are_parted_into_the_codes_the_standards_print() {
        const SIZE: Size = Size {
            width: 32,
            height: 4,
        };
        const BARS: [Rgb; 8] = [
            [1, 1, 1],
            [1, 1, 0],
            [0, 1, 1],
            [0, 1, 0],
            [1, 0, 1],
            [1, 0, 0],
            [0, 0, 1],
            [0, 0, 0],
        ];
        const BT709: [[u32; 3]; 8] = [
            [235, 128, 128],
            [219, 16, 138],
            [188, 154, 16],
            [173, 42, 26],
            [78, 214, 230],
            [63, 102, 240],
            [32, 240, 118],
            [16, 128, 128],
        ];
        const BT2020: [[u32; 3]; 8] = [
            [940, 512, 512],
            [888, 64, 548],
            [710, 637, 64],
            [658, 189, 100],
            [346, 835, 924],
            [294, 387, 960],
            [116, 960, 476],
            [64, 512, 512],
        ];

        for (film, printed) in FILMS.into_iter().zip([BT709, BT2020]) {
            let bar = |x: i32, _| BARS[(x / 4) as usize].map(|channel| channel * film.most());
            let [light, colour] = parted(film, SIZE, &bar);

            for (at, [luma, blue, red]) in printed.into_iter().enumerate() {
                let middle = 4 * at + 2;
                let found = [light[middle], colour[middle], colour[middle + 1]];

                for (found, wanted) in found.into_iter().zip([luma, blue, red]) {
                    assert!(
                        (found - f64::from(wanted)).abs() <= 1.0,
                        "{film:?} bar {at}: {found} is not {wanted}"
                    );
                }
            }
        }
    }

    #[test]
    #[ignore = "needs a Vulkan driver"]
    fn every_point_is_parted_as_vde_color_says_to_the_edges_of_odd_and_even_pictures() {
        for film in FILMS {
            let at = |x: i32, y: i32| {
                [(37, 91, 5), (113, 29, 71), (59, 7, 143)].map(|(across, down, from)| {
                    (x * across + y * down + from).unsigned_abs() * 13 % (film.most() + 1)
                })
            };

            for (width, height) in [
                (16, 8),
                (17, 8),
                (16, 9),
                (33, 21),
                (2, 2),
                (3, 3),
                (50, 34),
            ] {
                assert_is_as_vde_color_says(film, Size { width, height }, &at);
            }
        }
    }

    #[test]
    #[ignore = "needs a Vulkan driver"]
    fn the_second_picture_onto_the_same_planes_leaves_nothing_of_the_first() {
        const SIZE: Size = Size {
            width: 16,
            height: 8,
        };

        let device = device();

        for film in FILMS {
            let onto = Parted::in_memory(&device, SIZE, film.format).unwrap();
            let mut parting = Parting::new(&device, SIZE, film.format).unwrap();

            for (level, luma) in [(film.most(), 235), (0, 16)] {
                let sheet = sheet_of(&device, film, SIZE, &|_, _| [level; 3]);
                let _ = parting.parts(&sheet, &onto).unwrap();

                parting.wait().unwrap();

                let [light, colour] = onto.read(&device).unwrap().map(|plane| film.read(&plane));
                let steps = f64::from(1_u32 << (film.bits - 8));

                assert!(light.iter().all(|found| *found == f64::from(luma) * steps));
                assert!(colour.iter().all(|found| *found == 128.0 * steps));
            }
        }
    }

    #[test]
    #[ignore = "needs a Vulkan driver"]
    fn what_is_parted_is_held_until_the_gpu_is_done_with_it() {
        const SIZE: Size = Size {
            width: 16,
            height: 8,
        };

        let device = device();

        let mut parting = Parting::new(&device, SIZE, DmaBuf::NV12).unwrap();
        let sheet = sheet_of(&device, FILMS[0], SIZE, &|_, _| [0; 3]);
        let onto = Parted::in_memory(&device, SIZE, DmaBuf::NV12).unwrap();

        let _ = parting.parts(&sheet, &onto).unwrap();

        assert_eq!((Rc::strong_count(&sheet), Rc::strong_count(&onto)), (2, 2));

        parting.wait().unwrap();

        assert_eq!((Rc::strong_count(&sheet), Rc::strong_count(&onto)), (1, 1));
    }

    #[test]
    #[ignore = "needs a Vulkan driver"]
    fn planes_of_another_size_or_format_are_refused() {
        let device = device();
        let size = |width, height| Size { width, height };

        let mut parting = Parting::new(&device, size(17, 9), DmaBuf::NV12).unwrap();
        let sheet = sheet_of(&device, FILMS[0], size(17, 9), &|_, _| [0; 3]);
        let onto = |size, format| Parted::in_memory(&device, size, format).unwrap();

        assert!(matches!(
            parting.parts(&sheet, &onto(size(18, 8), DmaBuf::NV12)),
            Err(Error::OtherSize)
        ));
        assert!(matches!(
            parting.parts(&sheet, &onto(size(16, 8), DmaBuf::P010)),
            Err(Error::OtherFormat)
        ));
        assert!(
            parting
                .parts(&sheet, &onto(size(16, 8), DmaBuf::NV12))
                .is_ok()
        );
        assert!(matches!(
            Parting::new(&device, size(1, 9), DmaBuf::NV12),
            Err(Error::NoSuchSize { width: 0, .. })
        ));
        assert!(matches!(
            Parting::new(&device, size(16, 8), DmaBuf::XRGB8888),
            Err(Error::Format { .. })
        ));
    }
}

mod lent {
    mod across;
    mod decoder;
    mod encoder;
    mod gstreamer;
    mod validated;

    use std::rc::Rc;

    use vde_core::{DmaBuf, Seen, Size, Turn};
    use vde_vk::{
        Correction, Curve, Cut, Depth, Instance, Kind, LightKept, Onto, Painter, Paper, Parted,
        Pipelines, Priority, Quad, Stored, Stroke, Texture, Yuv,
    };

    use super::drawn::{FILMS, Film, planes_vde_color_says};
    use crate::{lender::Lender, renderer::preferred};

    const SIZE: Size = Size {
        width: 512,
        height: 288,
    };
    const PATCH: (i32, i32) = (14, 10);

    #[derive(Clone, Copy, Debug)]
    struct Kept {
        format: u32,
        depth: Depth,
        most: u32,
        is_see_through: bool,
    }

    const KEPT: [Kept; 3] = [
        Kept {
            format: DmaBuf::XRGB2101010,
            depth: Depth::Ten,
            most: 1023,
            is_see_through: false,
        },
        Kept {
            format: DmaBuf::XBGR16161616F,
            depth: Depth::Half,
            most: 1023,
            is_see_through: false,
        },
        Kept {
            format: DmaBuf::ARGB8888,
            depth: Depth::Eight,
            most: 255,
            is_see_through: true,
        },
    ];

    struct Card {
        lender: Lender,
        pipelines: Rc<Pipelines>,
    }

    impl Card {
        fn found() -> Option<Self> {
            let instance = Instance::open().unwrap();
            let adapter = preferred(instance.adapters().unwrap(), None)?;

            if adapter.kind == Kind::Software {
                return None;
            }

            let device = instance.device(&adapter, Priority::Ordinary).unwrap();
            let pipelines = Pipelines::new(&device).unwrap();

            Some(Self {
                lender: Lender { device },
                pipelines,
            })
        }

        fn lent(&self, kept: Kept, modifier: u64) -> DmaBuf {
            let lent = self.lender.lend_in(SIZE, kept.depth, &[modifier]).unwrap();

            assert_eq!(lent.modifier, modifier);
            DmaBuf {
                format: kept.format,
                ..lent
            }
        }

        fn draws_onto(&self, lent: &DmaBuf, kept: Kept, strokes: &[Stroke<'_>]) {
            let paper = Paper::over(&self.pipelines, lent).unwrap();
            let onto = Onto {
                depth: kept.depth,
                ..Onto::plain(SIZE)
            };
            let mut painter = Painter::onto_papers(&self.pipelines, onto).unwrap();

            painter
                .paint_onto(
                    strokes,
                    &kept_by(Curve::Gamma(1.0)),
                    &cut(kept.is_see_through),
                    &paper,
                )
                .unwrap();
        }

        fn read(
            &self,
            size: Size,
            depth: Depth,
            curve: Curve,
            is_see_through: bool,
            strokes: &[Stroke<'_>],
        ) -> Vec<f64> {
            let onto = Onto {
                size,
                depth,
                turn: Turn::Upright,
            };
            let mut painter = Painter::to_read(&self.pipelines, onto).unwrap();

            painter
                .paint_to_read(strokes, &kept_by(curve), &cut(is_see_through))
                .unwrap();
            channels(depth, painter.read().unwrap().unwrap())
        }
    }

    fn kept_by(curve: Curve) -> Correction {
        Correction {
            light: LightKept::InThePlainCorners,
            rows: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            curve,
            glass: None,
        }
    }

    fn cut(is_see_through: bool) -> Cut {
        Cut {
            window: [0.0; 4],
            corner: 0.0,
            is_see_through,
        }
    }

    fn channels(depth: Depth, bytes: &[u8]) -> Vec<f64> {
        const STEPS_OF_A_HALF_NEAR_ONE: f64 = 2048.0;

        match depth {
            Depth::Eight => bytes.iter().copied().map(f64::from).collect(),

            Depth::Ten => bytes
                .as_chunks()
                .0
                .iter()
                .flat_map(|pixel| {
                    let pixel = u32::from_le_bytes(*pixel);

                    [0, 10, 20].map(|from| f64::from(pixel >> from & 1023))
                })
                .collect(),

            Depth::Half => bytes
                .as_chunks()
                .0
                .iter()
                .map(|half| f64::from(of_a_half(u16::from_le_bytes(*half))))
                .map(|value| value * STEPS_OF_A_HALF_NEAR_ONE)
                .collect(),
        }
    }

    fn of_a_half(half: u16) -> f32 {
        let exponent = i32::from(half >> 10 & 31);
        let fraction = f32::from(half & 1023);
        let sign = if half >> 15 == 0 { 1.0 } else { -1.0 };

        sign * if exponent == 0 {
            fraction * 2.0_f32.powi(-24)
        } else {
            (1.0 + fraction / 1024.0) * 2.0_f32.powi(exponent - 15)
        }
    }

    fn level_of_a_patch(x: i32, y: i32, channel: u32, most: u32) -> u32 {
        let patch = (x / PATCH.0 + 31 * (y / PATCH.1)).unsigned_abs();

        (patch * 7919 + channel * 3571 + 13).wrapping_mul(2_654_435_761) >> 8 & most.min(1023)
    }

    fn alpha_of_a_patch(x: i32, y: i32) -> f32 {
        [1.0, 0.0, 64.0 / 255.0, 128.0 / 255.0][((x / PATCH.0 + y / PATCH.1) % 4) as usize]
    }

    fn patches(most: u32, is_see_through: bool) -> Vec<Stroke<'static>> {
        (0..SIZE.height)
            .step_by(PATCH.1 as usize)
            .flat_map(|y| {
                (0..SIZE.width)
                    .step_by(PATCH.0 as usize)
                    .map(move |x| (x, y))
            })
            .map(|(x, y)| {
                let [red, green, blue] =
                    [0, 1, 2].map(|at| level_of_a_patch(x, y, at, most) as f32 / most as f32);
                let alpha = if is_see_through {
                    alpha_of_a_patch(x, y)
                } else {
                    1.0
                };

                Stroke::Quad(Quad {
                    area: [x as f32, y as f32, PATCH.0 as f32, PATCH.1 as f32],
                    colour: [red, green, blue, alpha],
                    ..Quad::default()
                })
            })
            .collect()
    }

    fn whole_of(texture: &Rc<Texture>) -> Stroke<'_> {
        Stroke::Picture {
            area: [0.0, 0.0, SIZE.width as f32, SIZE.height as f32],
            seen: Seen::WHOLE,
            opacity: 1.0,
            stored: Stored::AS_USUAL,
            colours: None,
            texture,
            content: None,
        }
    }

    fn samples_of(texture: &Rc<Texture>, size: Size) -> Stroke<'_> {
        Stroke::Yuv {
            area: [0.0, 0.0, size.width as f32, size.height as f32],
            seen: Seen::WHOLE,
            opacity: 1.0,
            written: Yuv {
                rows: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                lifted: [0.0; 3],
                colour_moved: [0.0; 2],
            },
            colours: None,
            texture,
            content: None,
        }
    }

    fn assert_the_patches_are_in(seen: &[f64], kept: Kept) {
        const A_STEP: f64 = 1.0;

        let channels = if kept.depth == Depth::Ten { 3 } else { 4 };
        let middles = (PATCH.1 / 2..SIZE.height)
            .step_by(PATCH.1 as usize)
            .flat_map(|y| {
                (PATCH.0 / 2..SIZE.width)
                    .step_by(PATCH.0 as usize)
                    .map(move |x| (x, y))
            });

        for (x, y) in middles {
            let [red, green, blue] =
                [0, 1, 2].map(|at| f64::from(level_of_a_patch(x, y, at, kept.most)));

            let (wanted, a_unit) = match kept.depth {
                Depth::Eight => ([blue, green, red], f64::from(alpha_of_a_patch(x, y))),
                Depth::Ten => ([blue, green, red], 1.0),
                Depth::Half => ([red, green, blue], 2048.0 / f64::from(kept.most)),
            };
            let at = channels * (y * SIZE.width + x) as usize;

            assert_near(
                &seen[at..at + 3],
                &wanted.map(|level| level * a_unit),
                A_STEP,
                &format!("the patches of {kept:?} at {x} {y}"),
            );

            if kept.is_see_through {
                assert_near(
                    &seen[at + 3..at + 4],
                    &[255.0 * f64::from(alpha_of_a_patch(x, y))],
                    A_STEP,
                    &format!("the alpha at {x} {y}"),
                );
            }
        }
    }

    fn assert_near(found: &[f64], wanted: &[f64], a_step: f64, what: &str) {
        assert_eq!(found.len(), wanted.len(), "{what}");

        let furthest = found
            .iter()
            .zip(wanted)
            .enumerate()
            .max_by(|(_, (one, of)), (_, (other, to))| {
                (*one - *of).abs().total_cmp(&(*other - *to).abs())
            })
            .unwrap();
        let (at, (is, should)) = furthest;

        assert!(
            (is - should).abs() <= a_step,
            "{what}: sample {at} is {is} and not {should}"
        );
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn what_is_drawn_into_a_lent_picture_of_any_layout_is_what_is_seen_when_it_is_taken_back() {
        let Some(card) = Card::found() else {
            return;
        };

        for kept in KEPT {
            let strokes = patches(kept.most, kept.is_see_through);
            let wanted = card.read(
                SIZE,
                kept.depth,
                Curve::Gamma(1.0),
                kept.is_see_through,
                &strokes,
            );
            let modifiers = card.lender.device.modifiers(SIZE, kept.depth).unwrap();

            assert_the_patches_are_in(&wanted, kept);

            assert!(!modifiers.is_empty(), "{kept:?}");

            eprintln!(
                "{:?}{} is lent in {} layouts: {modifiers:x?}",
                kept.depth,
                if kept.is_see_through {
                    " with alpha"
                } else {
                    ""
                },
                modifiers.len()
            );

            for modifier in modifiers {
                let lent = card.lent(kept, modifier);

                card.draws_onto(&lent, kept, &strokes);

                let taken = Rc::new(Texture::over(&card.pipelines, &lent).unwrap());
                let found = card.read(
                    SIZE,
                    kept.depth,
                    Curve::Gamma(2.2),
                    kept.is_see_through,
                    &[whole_of(&taken)],
                );

                assert_near(&found, &wanted, 1.0, &format!("{kept:?} {modifier:#x}"));
            }
        }
    }

    fn as_bytes(film: Film, plane: &[f64]) -> Vec<u8> {
        plane
            .iter()
            .flat_map(|code| {
                let code = code.round() as u16;

                if film.bits == 8 {
                    vec![code as u8]
                } else {
                    (code << 6).to_le_bytes().to_vec()
                }
            })
            .collect()
    }

    fn drawn_for_parting(card: &Card, film: Film, modifier: u64) -> DmaBuf {
        let source = Kept {
            format: film.depth.code(),
            depth: film.depth,
            most: (1 << film.bits) - 1,
            is_see_through: false,
        };
        let lent = card.lent(source, modifier);

        card.draws_onto(&lent, source, &patches(source.most, false));
        lent
    }

    fn parted_into(card: &Card, film: Film, lent: &DmaBuf, layout: u64) -> Rc<Parted> {
        let onto = card
            .lender
            .lend_in_yuv(SIZE, film.format, &[layout])
            .unwrap();
        let mut parting = card.lender.parting(SIZE, film.format).unwrap();

        let sheet = parting.sheet(lent).unwrap();

        let _ = parting.parts(&sheet, &onto).unwrap();

        parting.wait().unwrap();
        onto
    }

    fn planes_of_the_patches(film: Film) -> [Vec<u8>; 2] {
        let most = (1 << film.bits) - 1;
        let at = |x: i32, y: i32| [0, 1, 2].map(|channel| level_of_a_patch(x, y, channel, most));

        planes_vde_color_says(film, SIZE, &at).map(|plane| as_bytes(film, &plane))
    }

    #[test]
    #[ignore = "needs a GPU"]
    fn what_is_parted_into_lent_planes_of_any_layout_is_in_both_planes_when_they_are_taken_back() {
        let Some(card) = Card::found() else {
            return;
        };

        for film in FILMS {
            let [light, colour] = planes_of_the_patches(film);

            let said = Rc::new(
                Texture::in_yuv(&card.pipelines, SIZE, film.format, [&light, &colour]).unwrap(),
            );
            let wanted = card.read(
                SIZE,
                film.depth,
                Curve::Gamma(2.2),
                false,
                &[samples_of(&said, SIZE)],
            );
            let written = card
                .lender
                .device
                .modifiers_to_part(SIZE, film.depth)
                .unwrap();
            let layouts = card.lender.modifiers_in_yuv(SIZE, film.format).unwrap();

            assert!(!written.is_empty() && !layouts.is_empty(), "{film:?}");

            eprintln!(
                "{:?} is parted from {} layouts {written:x?} into {} layouts {layouts:x?}",
                film.depth,
                written.len(),
                layouts.len()
            );

            for from in &written {
                let lent = drawn_for_parting(&card, film, *from);

                for into in &layouts {
                    let lent_planes = parted_into(&card, film, &lent, *into).exported().unwrap();
                    let taken = Rc::new(Texture::over(&card.pipelines, &lent_planes).unwrap());
                    let found = card.read(
                        SIZE,
                        film.depth,
                        Curve::Gamma(2.2),
                        false,
                        &[samples_of(&taken, SIZE)],
                    );

                    assert_eq!(lent_planes.modifier, *into);

                    assert_near(
                        &found,
                        &wanted,
                        1.0,
                        &format!("{film:?} from {from:#x} into {into:#x}"),
                    );
                }
            }
        }
    }
}
