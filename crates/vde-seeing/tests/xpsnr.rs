use vde_seeing::{
    Depth, Error, Layout, Picture, Plane, PlaneView, Planes, Samples, Score, Size, Subsampling,
    Xpsnr, xpsnr,
};

struct ByteFrame {
    y: Vec<u8>,
    u: Vec<u8>,
    v: Vec<u8>,
}

struct WordFrame {
    y: Vec<u16>,
    u: Vec<u16>,
    v: Vec<u16>,
}

fn make_byte_sequence(
    width: usize,
    height: usize,
    subsampling: Subsampling,
    frames: usize,
) -> (Vec<ByteFrame>, Vec<ByteFrame>) {
    let chroma = subsampling.chroma_size(Size { width, height });
    let mut orig = Vec::with_capacity(frames);
    let mut coded = Vec::with_capacity(frames);

    for f in 0..frames {
        let mut oy = Vec::with_capacity(width * height);
        let mut cy = Vec::with_capacity(width * height);

        for y in 0..height {
            for x in 0..width {
                let base = ((x * 5 + y * 3 + f * 17 + ((x ^ y) & 15) * 4) % 220 + 16) as i32;
                let err = ((x + y + f) % 5) as i32 - 2;

                oy.push(base as u8);
                cy.push((base + err).clamp(0, 255) as u8);
            }
        }

        let mut ou = Vec::with_capacity(chroma.pixels());
        let mut cu = Vec::with_capacity(chroma.pixels());
        let mut ov = Vec::with_capacity(chroma.pixels());
        let mut cv = Vec::with_capacity(chroma.pixels());

        for y in 0..chroma.height {
            for x in 0..chroma.width {
                let bu = ((x * 7 + y * 11 + f * 13 + 29) % 180 + 32) as i32;
                let eu = ((x * 3 + y + f + 1) % 7) as i32 - 3;
                let bv = ((x * 7 + y * 11 + f * 13 + 58) % 180 + 32) as i32;
                let ev = ((x * 3 + y + f + 2) % 7) as i32 - 3;

                ou.push(bu as u8);
                cu.push((bu + eu).clamp(0, 255) as u8);
                ov.push(bv as u8);
                cv.push((bv + ev).clamp(0, 255) as u8);
            }
        }

        orig.push(ByteFrame {
            y: oy,
            u: ou,
            v: ov,
        });
        coded.push(ByteFrame {
            y: cy,
            u: cu,
            v: cv,
        });
    }

    (orig, coded)
}

fn make_word_sequence(
    width: usize,
    height: usize,
    subsampling: Subsampling,
    depth: Depth,
    frames: usize,
) -> (Vec<WordFrame>, Vec<WordFrame>) {
    let chroma = subsampling.chroma_size(Size { width, height });
    let shift = i32::from(depth.bits() - 8);
    let max_sample = i32::from(depth.max_sample());
    let mut orig = Vec::with_capacity(frames);
    let mut coded = Vec::with_capacity(frames);

    for f in 0..frames {
        let mut oy = Vec::with_capacity(width * height);
        let mut cy = Vec::with_capacity(width * height);

        for y in 0..height {
            for x in 0..width {
                let base =
                    (((x * 5 + y * 3 + f * 17 + ((x ^ y) & 15) * 4) % 220 + 16) as i32) << shift;
                let err = (((x + y + f) % 5) as i32 - 2) << shift;

                oy.push(base as u16);
                cy.push((base + err).clamp(0, max_sample) as u16);
            }
        }

        let mut ou = Vec::with_capacity(chroma.pixels());
        let mut cu = Vec::with_capacity(chroma.pixels());
        let mut ov = Vec::with_capacity(chroma.pixels());
        let mut cv = Vec::with_capacity(chroma.pixels());

        for y in 0..chroma.height {
            for x in 0..chroma.width {
                let bu = (((x * 7 + y * 11 + f * 13 + 29) % 180 + 32) as i32) << shift;
                let eu = (((x * 3 + y + f + 1) % 7) as i32 - 3) << shift;
                let bv = (((x * 7 + y * 11 + f * 13 + 58) % 180 + 32) as i32) << shift;
                let ev = (((x * 3 + y + f + 2) % 7) as i32 - 3) << shift;

                ou.push(bu as u16);
                cu.push((bu + eu).clamp(0, max_sample) as u16);
                ov.push(bv as u16);
                cv.push((bv + ev).clamp(0, max_sample) as u16);
            }
        }

        orig.push(WordFrame {
            y: oy,
            u: ou,
            v: ov,
        });
        coded.push(WordFrame {
            y: cy,
            u: cu,
            v: cv,
        });
    }

    (orig, coded)
}

fn byte_picture<'a>(frame: &'a ByteFrame, size: Size, subsampling: Subsampling) -> Picture<'a> {
    let chroma = subsampling.chroma_size(size);

    Picture::from_bytes(
        size,
        subsampling,
        Planes {
            y: PlaneView::new(&frame.y, size.width),
            u: PlaneView::new(&frame.u, chroma.width),
            v: PlaneView::new(&frame.v, chroma.width),
        },
    )
    .expect("valid byte picture")
}

fn word_picture<'a>(
    frame: &'a WordFrame,
    size: Size,
    subsampling: Subsampling,
    depth: Depth,
) -> Picture<'a> {
    let chroma = subsampling.chroma_size(size);

    Picture::from_words(
        size,
        subsampling,
        depth,
        Planes {
            y: PlaneView::new(&frame.y, size.width),
            u: PlaneView::new(&frame.u, chroma.width),
            v: PlaneView::new(&frame.v, chroma.width),
        },
    )
    .expect("valid word picture")
}

fn assert_close(actual: Score, expected: f64) {
    let value = actual.value().expect("finite decibels");

    assert!(
        (value - expected).abs() <= 0.01,
        "expected {expected:.4} dB, got {value:.4} dB"
    );
}

#[test]
fn eight_bit_420_at_24_fps_matches_reference_numbers() {
    let size = Size::new(64, 64).unwrap();
    let layout = Layout::new(64, 64, Subsampling::Yuv420, 8).unwrap();
    let (orig, coded) = make_byte_sequence(64, 64, Subsampling::Yuv420, 4);

    let pairs: Vec<_> = orig
        .iter()
        .zip(&coded)
        .map(|(o, c)| {
            (
                byte_picture(o, size, Subsampling::Yuv420),
                byte_picture(c, size, Subsampling::Yuv420),
            )
        })
        .collect();

    let batch = xpsnr::measure(layout, 24.0, &pairs).unwrap();

    let mut streaming = Xpsnr::new(layout, 24.0).unwrap();

    for &(o, c) in &pairs {
        streaming.push(o, c).unwrap();
    }

    let seq = streaming.report().unwrap();

    assert_eq!(batch, seq);

    let expected_frames = [
        (46.1716, 43.1472, 43.1243),
        (42.6632, 39.6412, 39.6442),
        (42.7379, 39.7255, 39.7402),
        (42.6043, 39.5911, 39.6167),
    ];

    for (frame, (ey, eu, ev)) in batch.frames.iter().zip(expected_frames) {
        assert_close(frame.planes.y, ey);
        assert_close(frame.planes.u, eu);
        assert_close(frame.planes.v, ev);
    }

    assert_close(batch.overall.y, 43.4207);
    assert_close(batch.overall.u, 40.4033);
    assert_close(batch.overall.v, 40.4109);

    assert!(batch.combined.value().unwrap() > 41.0);
    assert!(batch.combined.value().unwrap() < 43.5);
}

#[test]
fn eight_bit_420_at_60_fps_uses_second_order_temporal_filter() {
    let size = Size::new(64, 64).unwrap();
    let layout = Layout::new(64, 64, Subsampling::Yuv420, 8).unwrap();
    let (orig, coded) = make_byte_sequence(64, 64, Subsampling::Yuv420, 4);

    let pairs: Vec<_> = orig
        .iter()
        .zip(&coded)
        .map(|(o, c)| {
            (
                byte_picture(o, size, Subsampling::Yuv420),
                byte_picture(c, size, Subsampling::Yuv420),
            )
        })
        .collect();

    let report = xpsnr::measure(layout, 60.0, &pairs).unwrap();

    let expected_frames = [
        (46.1716, 43.1472, 43.1243),
        (45.6206, 42.5494, 42.5565),
        (41.8243, 38.8301, 38.8446),
        (41.7524, 38.7708, 38.7905),
    ];

    for (frame, (ey, eu, ev)) in report.frames.iter().zip(expected_frames) {
        assert_close(frame.planes.y, ey);
        assert_close(frame.planes.u, eu);
        assert_close(frame.planes.v, ev);
    }

    assert_close(report.overall.y, 43.5999);
    assert_close(report.overall.u, 40.5887);
    assert_close(report.overall.v, 40.5963);
}

#[test]
fn ten_bit_422_at_50_fps_matches_reference_numbers() {
    let size = Size::new(64, 64).unwrap();
    let layout = Layout::new(64, 64, Subsampling::Yuv422, 10).unwrap();
    let (orig, coded) = make_word_sequence(64, 64, Subsampling::Yuv422, Depth::Ten, 4);

    let pairs: Vec<_> = orig
        .iter()
        .zip(&coded)
        .map(|(o, c)| {
            (
                word_picture(o, size, Subsampling::Yuv422, Depth::Ten),
                word_picture(c, size, Subsampling::Yuv422, Depth::Ten),
            )
        })
        .collect();

    let report = xpsnr::measure(layout, 50.0, &pairs).unwrap();

    let expected_frames = [
        (46.1968, 43.1815, 43.1872),
        (45.6459, 42.6232, 42.6264),
        (41.8499, 38.8447, 38.8362),
        (41.7778, 38.7782, 38.7756),
    ];

    for (frame, (ey, eu, ev)) in report.frames.iter().zip(expected_frames) {
        assert_close(frame.planes.y, ey);
        assert_close(frame.planes.u, eu);
        assert_close(frame.planes.v, ev);
    }

    assert_close(report.overall.y, 43.6253);
    assert_close(report.overall.u, 40.6165);
    assert_close(report.overall.v, 40.6148);
}

#[test]
fn twelve_bit_444_at_24_fps_matches_reference_numbers() {
    let size = Size::new(64, 64).unwrap();
    let layout = Layout::new(64, 64, Subsampling::Yuv444, 12).unwrap();
    let (orig, coded) = make_word_sequence(64, 64, Subsampling::Yuv444, Depth::Twelve, 4);

    let pairs: Vec<_> = orig
        .iter()
        .zip(&coded)
        .map(|(o, c)| {
            (
                word_picture(o, size, Subsampling::Yuv444, Depth::Twelve),
                word_picture(c, size, Subsampling::Yuv444, Depth::Twelve),
            )
        })
        .collect();

    let report = xpsnr::measure(layout, 24.0, &pairs).unwrap();

    let expected_frames = [
        (46.2032, 43.1880, 43.1877),
        (42.6950, 39.6750, 39.6771),
        (42.7698, 39.7597, 39.7663),
        (42.6363, 39.6279, 39.6294),
    ];

    for (frame, (ey, eu, ev)) in report.frames.iter().zip(expected_frames) {
        assert_close(frame.planes.y, ey);
        assert_close(frame.planes.u, eu);
        assert_close(frame.planes.v, ev);
    }

    assert_close(report.overall.y, 43.4525);
    assert_close(report.overall.u, 40.4393);
    assert_close(report.overall.v, 40.4420);
}

#[test]
fn equal_pictures_are_reported_as_equal_and_not_infinity() {
    let size = Size::new(64, 64).unwrap();
    let layout = Layout::new(64, 64, Subsampling::Yuv420, 8).unwrap();
    let y = vec![128_u8; 64 * 64];
    let u = vec![128_u8; 32 * 32];
    let v = vec![128_u8; 32 * 32];

    let pic = Picture::from_bytes(
        size,
        Subsampling::Yuv420,
        Planes {
            y: PlaneView::new(&y, 64),
            u: PlaneView::new(&u, 32),
            v: PlaneView::new(&v, 32),
        },
    )
    .unwrap();

    let report = xpsnr::measure(layout, 24.0, &[(pic, pic), (pic, pic)]).unwrap();

    for frame in &report.frames {
        assert!(frame.planes.y.is_equal());
        assert!(frame.planes.u.is_equal());
        assert!(frame.planes.v.is_equal());
        assert!(frame.combined.is_equal());
        assert_eq!(frame.planes.y.value(), None);
        assert_eq!(frame.planes.y.to_string(), "equal");
    }

    assert!(report.overall.y.is_equal());
    assert!(report.overall.u.is_equal());
    assert!(report.overall.v.is_equal());
    assert!(report.combined.is_equal());
    assert_eq!(report.lowest_scenes.len(), 1);
    assert!(report.lowest_scenes[0].score.is_equal());
}

#[test]
fn all_black_pictures_work_both_equal_and_with_distortion() {
    let size = Size::new(64, 64).unwrap();
    let layout = Layout::new(64, 64, Subsampling::Yuv420, 8).unwrap();
    let black_y = vec![0_u8; 64 * 64];
    let black_uv = vec![0_u8; 32 * 32];
    let near_black_y = vec![1_u8; 64 * 64];

    let black = Picture::from_bytes(
        size,
        Subsampling::Yuv420,
        Planes {
            y: PlaneView::new(&black_y, 64),
            u: PlaneView::new(&black_uv, 32),
            v: PlaneView::new(&black_uv, 32),
        },
    )
    .unwrap();
    let coded = Picture::from_bytes(
        size,
        Subsampling::Yuv420,
        Planes {
            y: PlaneView::new(&near_black_y, 64),
            u: PlaneView::new(&black_uv, 32),
            v: PlaneView::new(&black_uv, 32),
        },
    )
    .unwrap();

    let equal_report = xpsnr::measure(layout, 24.0, &[(black, black)]).unwrap();

    assert!(equal_report.overall.y.is_equal());
    assert!(equal_report.combined.is_equal());

    let diff_report = xpsnr::measure(layout, 24.0, &[(black, coded)]).unwrap();
    let y_val = diff_report.overall.y.value().unwrap();

    assert!(y_val.is_finite());
    assert!(diff_report.overall.u.is_equal());
    assert!(diff_report.overall.v.is_equal());
    assert!(diff_report.combined.value().unwrap().is_finite());
}

#[test]
fn one_picture_only_produces_a_single_frame_and_single_scene() {
    let size = Size::new(64, 64).unwrap();
    let layout = Layout::new(64, 64, Subsampling::Yuv420, 8).unwrap();
    let (orig, coded) = make_byte_sequence(64, 64, Subsampling::Yuv420, 1);

    let o = byte_picture(&orig[0], size, Subsampling::Yuv420);
    let c = byte_picture(&coded[0], size, Subsampling::Yuv420);

    let report = xpsnr::measure(layout, 24.0, &[(o, c)]).unwrap();

    assert_eq!(report.frames.len(), 1);
    assert_eq!(report.overall, report.frames[0].planes);
    assert_eq!(report.combined, report.frames[0].combined);
    assert_eq!(report.lowest_scenes.len(), 1);
    assert_eq!(report.lowest_scenes[0].start, 0);
    assert_eq!(report.lowest_scenes[0].end, 1);

    assert_close(report.overall.y, 46.1716);
}

#[test]
fn pictures_smaller_than_a_block_fall_back_to_unweighted_psnr() {
    for (w, h) in [(1, 1), (3, 3), (16, 16), (32, 32)] {
        let size = Size::new(w, h).unwrap();
        let layout = Layout::new(w, h, Subsampling::Yuv444, 8).unwrap();
        let orig_y = vec![100_u8; w * h];
        let coded_y = vec![101_u8; w * h];
        let uv = vec![128_u8; w * h];

        let o = Picture::from_bytes(
            size,
            Subsampling::Yuv444,
            Planes {
                y: PlaneView::new(&orig_y, w),
                u: PlaneView::new(&uv, w),
                v: PlaneView::new(&uv, w),
            },
        )
        .unwrap();
        let c = Picture::from_bytes(
            size,
            Subsampling::Yuv444,
            Planes {
                y: PlaneView::new(&coded_y, w),
                u: PlaneView::new(&uv, w),
                v: PlaneView::new(&uv, w),
            },
        )
        .unwrap();

        let report = xpsnr::measure(layout, 24.0, &[(o, c)]).unwrap();
        let expected_psnr = 10.0 * (255.0_f64 * 255.0).log10();

        assert_eq!(xpsnr::block_size_for(w, h), 0);

        assert_close(report.overall.y, expected_psnr);

        assert!(report.overall.u.is_equal());
        assert!(report.overall.v.is_equal());
    }
}

#[test]
fn odd_sizes_work_for_all_subsamplings() {
    for subsampling in [
        Subsampling::Yuv420,
        Subsampling::Yuv422,
        Subsampling::Yuv444,
    ] {
        let size = Size::new(65, 53).unwrap();
        let layout = Layout::new(65, 53, subsampling, 8).unwrap();
        let (orig, coded) = make_byte_sequence(65, 53, subsampling, 3);

        let pairs: Vec<_> = orig
            .iter()
            .zip(&coded)
            .map(|(o, c)| {
                (
                    byte_picture(o, size, subsampling),
                    byte_picture(c, size, subsampling),
                )
            })
            .collect();

        let report = xpsnr::measure(layout, 60.0, &pairs).unwrap();

        assert_eq!(report.frames.len(), 3);
        assert!(report.overall.y.value().unwrap().is_finite());
        assert!(report.overall.u.value().unwrap().is_finite());
        assert!(report.overall.v.value().unwrap().is_finite());
    }
}

#[test]
fn strides_wider_than_the_picture_ignore_padding_bytes() {
    let size = Size::new(64, 64).unwrap();
    let layout = Layout::new(64, 64, Subsampling::Yuv420, 8).unwrap();
    let (orig, coded) = make_byte_sequence(64, 64, Subsampling::Yuv420, 3);

    let pad_plane = |src: &[u8], width: usize, height: usize, stride: usize, fill: u8| {
        let mut out = vec![fill; stride * height];

        for row in 0..height {
            out[row * stride..row * stride + width]
                .copy_from_slice(&src[row * width..(row + 1) * width]);
        }

        out
    };

    let stride_y = 83;
    let stride_uv = 47;

    let padded_orig: Vec<_> = orig
        .iter()
        .map(|f| {
            (
                pad_plane(&f.y, 64, 64, stride_y, 0xaa),
                pad_plane(&f.u, 32, 32, stride_uv, 0x55),
                pad_plane(&f.v, 32, 32, stride_uv, 0xff),
            )
        })
        .collect();
    let padded_coded: Vec<_> = coded
        .iter()
        .map(|f| {
            (
                pad_plane(&f.y, 64, 64, stride_y, 0x11),
                pad_plane(&f.u, 32, 32, stride_uv, 0x22),
                pad_plane(&f.v, 32, 32, stride_uv, 0x33),
            )
        })
        .collect();

    let tight_pairs: Vec<_> = orig
        .iter()
        .zip(&coded)
        .map(|(o, c)| {
            (
                byte_picture(o, size, Subsampling::Yuv420),
                byte_picture(c, size, Subsampling::Yuv420),
            )
        })
        .collect();
    let padded_pairs: Vec<_> = padded_orig
        .iter()
        .zip(&padded_coded)
        .map(|((oy, ou, ov), (cy, cu, cv))| {
            (
                Picture::from_bytes(
                    size,
                    Subsampling::Yuv420,
                    Planes {
                        y: PlaneView::new(oy, stride_y),
                        u: PlaneView::new(ou, stride_uv),
                        v: PlaneView::new(ov, stride_uv),
                    },
                )
                .unwrap(),
                Picture::from_bytes(
                    size,
                    Subsampling::Yuv420,
                    Planes {
                        y: PlaneView::new(cy, stride_y),
                        u: PlaneView::new(cu, stride_uv),
                        v: PlaneView::new(cv, stride_uv),
                    },
                )
                .unwrap(),
            )
        })
        .collect();

    let tight = xpsnr::measure(layout, 24.0, &tight_pairs).unwrap();
    let padded = xpsnr::measure(layout, 24.0, &padded_pairs).unwrap();

    assert_eq!(tight, padded);
}

#[test]
fn lowest_scenes_finds_the_worst_sliding_second() {
    let size = Size::new(64, 64).unwrap();
    let layout = Layout::new(64, 64, Subsampling::Yuv420, 8).unwrap();
    let fps = 4.0;
    let orig_y = vec![128_u8; 64 * 64];
    let uv = vec![128_u8; 32 * 32];
    let mild_y = vec![129_u8; 64 * 64];
    let bad_y = vec![148_u8; 64 * 64];

    let orig = Picture::from_bytes(
        size,
        Subsampling::Yuv420,
        Planes {
            y: PlaneView::new(&orig_y, 64),
            u: PlaneView::new(&uv, 32),
            v: PlaneView::new(&uv, 32),
        },
    )
    .unwrap();
    let mild = Picture::from_bytes(
        size,
        Subsampling::Yuv420,
        Planes {
            y: PlaneView::new(&mild_y, 64),
            u: PlaneView::new(&uv, 32),
            v: PlaneView::new(&uv, 32),
        },
    )
    .unwrap();
    let bad = Picture::from_bytes(
        size,
        Subsampling::Yuv420,
        Planes {
            y: PlaneView::new(&bad_y, 64),
            u: PlaneView::new(&uv, 32),
            v: PlaneView::new(&uv, 32),
        },
    )
    .unwrap();

    let mut pairs = Vec::new();

    for i in 0..12 {
        let coded = if (5..9).contains(&i) { bad } else { mild };

        pairs.push((orig, coded));
    }

    let report = xpsnr::measure(layout, fps, &pairs).unwrap();

    assert!(report.lowest_scenes.len() >= 2);
    assert_eq!(report.lowest_scenes[0].start, 5);
    assert_eq!(report.lowest_scenes[0].end, 9);
    assert!(
        report.lowest_scenes[0].score.value().unwrap()
            < report.lowest_scenes[1].score.value().unwrap()
    );
    assert!(
        report.lowest_scenes[0].end <= report.lowest_scenes[1].start
            || report.lowest_scenes[1].end <= report.lowest_scenes[0].start
    );
}

#[test]
fn every_error_variant_is_reported_with_its_typed_cause() {
    assert!(size_of::<Error>() <= 128, "{}", size_of::<Error>());

    assert_eq!(
        Size::new(0, 16),
        Err(Error::EmptyPicture {
            width: 0,
            height: 16
        })
    );
    assert_eq!(
        Size::new(16, 0),
        Err(Error::EmptyPicture {
            width: 16,
            height: 0
        })
    );
    assert_eq!(Depth::from_bits(9), Err(Error::UnknownDepth(9)));
    assert_eq!(Depth::from_bits(16), Err(Error::UnknownDepth(16)));

    let layout = Layout::new(64, 64, Subsampling::Yuv420, 8).unwrap();

    assert!(matches!(
        Xpsnr::new(layout, 0.0),
        Err(Error::InvalidRate(_))
    ));
    assert!(matches!(
        Xpsnr::new(layout, -24.0),
        Err(Error::InvalidRate(_))
    ));
    assert!(matches!(
        Xpsnr::new(layout, f64::NAN),
        Err(Error::InvalidRate(_))
    ));
    assert!(matches!(
        Xpsnr::new(layout, f64::INFINITY),
        Err(Error::InvalidRate(_))
    ));

    let empty_meter = Xpsnr::new(layout, 24.0).unwrap();

    assert_eq!(empty_meter.report(), Err(Error::NoPictures));

    let y = vec![0_u8; 64 * 64];
    let uv = vec![0_u8; 32 * 32];
    let short_y = vec![0_u8; 64 * 63];

    assert_eq!(
        Picture::from_bytes(
            layout.size,
            Subsampling::Yuv420,
            Planes {
                y: PlaneView::new(&y, 60),
                u: PlaneView::new(&uv, 32),
                v: PlaneView::new(&uv, 32),
            },
        )
        .unwrap_err(),
        Error::StrideTooShort {
            plane: Plane::Y,
            stride: 60,
            width: 64,
        }
    );

    assert_eq!(
        Picture::from_bytes(
            layout.size,
            Subsampling::Yuv420,
            Planes {
                y: PlaneView::new(&short_y, 64),
                u: PlaneView::new(&uv, 32),
                v: PlaneView::new(&uv, 32),
            },
        )
        .unwrap_err(),
        Error::PlaneTooShort {
            plane: Plane::Y,
            len: 64 * 63,
            needed: 64 * 64,
        }
    );

    let words_y = vec![0_u16; 64 * 64];
    let words_uv = vec![0_u16; 32 * 32];

    assert_eq!(
        Picture::new(
            layout,
            Samples::Words(Planes {
                y: PlaneView::new(&words_y, 64),
                u: PlaneView::new(&words_uv, 32),
                v: PlaneView::new(&words_uv, 32),
            }),
        )
        .unwrap_err(),
        Error::SampleWidthMismatch {
            depth: Depth::Eight,
        }
    );

    let valid = Picture::from_bytes(
        layout.size,
        Subsampling::Yuv420,
        Planes {
            y: PlaneView::new(&y, 64),
            u: PlaneView::new(&uv, 32),
            v: PlaneView::new(&uv, 32),
        },
    )
    .unwrap();
    let other_size_y = vec![0_u8; 32 * 32];
    let other_size_uv = vec![0_u8; 16 * 16];

    let wrong_size = Picture::from_bytes(
        Size::new(32, 32).unwrap(),
        Subsampling::Yuv420,
        Planes {
            y: PlaneView::new(&other_size_y, 32),
            u: PlaneView::new(&other_size_uv, 16),
            v: PlaneView::new(&other_size_uv, 16),
        },
    )
    .unwrap();
    let wrong_sub = Picture::from_bytes(
        layout.size,
        Subsampling::Yuv444,
        Planes {
            y: PlaneView::new(&y, 64),
            u: PlaneView::new(&y, 64),
            v: PlaneView::new(&y, 64),
        },
    )
    .unwrap();
    let wrong_depth = Picture::from_words(
        layout.size,
        Subsampling::Yuv420,
        Depth::Ten,
        Planes {
            y: PlaneView::new(&words_y, 64),
            u: PlaneView::new(&words_uv, 32),
            v: PlaneView::new(&words_uv, 32),
        },
    )
    .unwrap();

    let mut meter = Xpsnr::new(layout, 24.0).unwrap();

    assert_eq!(
        meter.push(valid, wrong_size),
        Err(Error::SizeMismatch {
            expected: Size {
                width: 64,
                height: 64
            },
            found: Size {
                width: 32,
                height: 32
            },
        })
    );
    assert_eq!(
        meter.push(valid, wrong_sub),
        Err(Error::SubsamplingMismatch {
            expected: Subsampling::Yuv420,
            found: Subsampling::Yuv444,
        })
    );
    assert_eq!(
        meter.push(valid, wrong_depth),
        Err(Error::DepthMismatch {
            expected: Depth::Eight,
            found: Depth::Ten,
        })
    );
}
