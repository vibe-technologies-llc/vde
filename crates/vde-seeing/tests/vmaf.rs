use vde_seeing::{
    Depth, Error, Layout, Model, Picture, PlaneView, Planes, Score, Size, Subsampling, Vmaf,
    VmafPicture, VmafReport, vmaf,
};

const PRINTED: f64 = 0.000_001;

type Row = [f64; 11];

struct Clip {
    size: Size,
    depth: Depth,
    padding: usize,
    originals: Vec<Vec<u16>>,
    codeds: Vec<Vec<u16>>,
    bytes: [Vec<Vec<u8>>; 2],
    chroma_bytes: Vec<u8>,
    chroma_words: Vec<u16>,
}

fn original(x: usize, y: usize, t: usize, bits: u8) -> usize {
    let value = (x * 7 + y * 5 + t * 13) % 97
        + ((x + 3 * t) / 8 + y / 8) % 2 * 120
        + (x * x * 31 + y * y * 17 + x * y * 7 + t * 11) % 23;

    value.min(255) * (1 << (bits - 8)) + (x + y) % (1 << (bits - 8))
}

fn coded(x: usize, y: usize, t: usize, bits: u8) -> usize {
    let step = 12 << (bits - 8);
    let value = (original(x, y, t, bits) + original(x.saturating_sub(1), y, t, bits)) / 2;

    (value / step * step + step / 2).min((1 << bits) - 1)
}

fn plane(
    size: Size,
    padding: usize,
    t: usize,
    value: impl Fn(usize, usize, usize) -> usize,
) -> Vec<u16> {
    let mut out = Vec::new();

    for y in 0..size.height {
        out.extend((0..size.width).map(|x| value(x, y, t) as u16));
        out.extend(std::iter::repeat_n(u16::MAX, padding));
    }

    out
}

impl Clip {
    fn new(width: usize, height: usize, pictures: usize, bits: u8) -> Self {
        Self::made(
            width,
            height,
            pictures,
            bits,
            0,
            |x, y, t| original(x, y, t, bits),
            |x, y, t| coded(x, y, t, bits),
        )
    }

    fn made(
        width: usize,
        height: usize,
        pictures: usize,
        bits: u8,
        padding: usize,
        original: impl Fn(usize, usize, usize) -> usize,
        coded: impl Fn(usize, usize, usize) -> usize,
    ) -> Self {
        let size = Size { width, height };
        let originals: Vec<_> = (0..pictures)
            .map(|t| plane(size, padding, t, &original))
            .collect();
        let codeds: Vec<_> = (0..pictures)
            .map(|t| plane(size, padding, t, &coded))
            .collect();
        let narrow = |planes: &[Vec<u16>]| -> Vec<Vec<u8>> {
            planes
                .iter()
                .map(|plane| plane.iter().map(|&value| value as u8).collect())
                .collect()
        };

        let bytes = [narrow(&originals), narrow(&codeds)];

        Self {
            size,
            depth: Depth::from_bits(bits).unwrap(),
            padding,
            originals,
            codeds,
            bytes,
            chroma_bytes: vec![128; size.pixels()],
            chroma_words: vec![1 << (bits - 1); size.pixels()],
        }
    }

    fn layout(&self) -> Layout {
        Layout {
            size: self.size,
            subsampling: Subsampling::Yuv444,
            depth: self.depth,
        }
    }

    fn picture<'a>(&'a self, side: usize, at: usize) -> Picture<'a> {
        let width = self.size.width;
        let stride = width + self.padding;

        if self.depth == Depth::Eight {
            let planes = Planes {
                y: PlaneView::new(self.bytes[side][at].as_slice(), stride),
                u: PlaneView::new(self.chroma_bytes.as_slice(), width),
                v: PlaneView::new(self.chroma_bytes.as_slice(), width),
            };

            Picture::from_bytes(self.size, Subsampling::Yuv444, planes).unwrap()
        } else {
            let words = if side == 0 {
                &self.originals[at]
            } else {
                &self.codeds[at]
            };
            let planes = Planes {
                y: PlaneView::new(words.as_slice(), stride),
                u: PlaneView::new(self.chroma_words.as_slice(), width),
                v: PlaneView::new(self.chroma_words.as_slice(), width),
            };

            Picture::from_words(self.size, Subsampling::Yuv444, self.depth, planes).unwrap()
        }
    }

    fn pairs(&self) -> Vec<(Picture<'_>, Picture<'_>)> {
        (0..self.originals.len())
            .map(|at| (self.picture(0, at), self.picture(1, at)))
            .collect()
    }

    fn report(&self, model: Model) -> VmafReport {
        vmaf::measure(self.layout(), 2.0, model, &self.pairs()).unwrap()
    }
}

fn printed(picture: &VmafPicture) -> Row {
    let features = picture.features;

    [
        picture.score,
        features.adm,
        features.adm_scales[0],
        features.adm_scales[1],
        features.adm_scales[2],
        features.adm_scales[3],
        features.motion2,
        features.vif[0],
        features.vif[1],
        features.vif[2],
        features.vif[3],
    ]
}

fn assert_reference(report: &VmafReport, rows: &[Row], pooled: [f64; 3]) {
    assert_eq!(report.frames.len(), rows.len());

    for (at, (frame, row)) in report.frames.iter().zip(rows).enumerate() {
        for (column, (found, expected)) in printed(frame).iter().zip(row).enumerate() {
            assert!(
                (found - expected).abs() <= PRINTED,
                "picture {at}, column {column}: {found} for {expected}"
            );
        }
    }

    let found = [report.mean, report.harmonic_mean, report.lowest];

    for (found, expected) in found.iter().zip(pooled) {
        assert!(
            (found - expected).abs() <= PRINTED,
            "pooled {found} for {expected}"
        );
    }
}

const USUAL: [Row; 5] = [
    [
        45.757914, 0.865927, 0.775828, 0.761565, 0.830244, 1.071273, 0.000000, 0.257280, 0.519628,
        0.607345, 0.773876,
    ],
    [
        84.295495, 0.869394, 0.708673, 0.787441, 0.919250, 0.913080, 42.779067, 0.245710, 0.501158,
        0.593643, 0.897667,
    ],
    [
        84.639403, 0.870063, 0.774721, 0.760302, 0.885577, 0.942587, 42.620166, 0.247715, 0.495006,
        0.581126, 0.906663,
    ],
    [
        79.553204, 0.867246, 0.707885, 0.915471, 0.906486, 0.803091, 42.620166, 0.248736, 0.509492,
        0.603125, 0.811395,
    ],
    [
        79.477998, 0.833421, 0.772910, 0.758253, 0.833715, 0.908286, 43.172614, 0.247954, 0.499950,
        0.586107, 0.913039,
    ],
];

const WITHOUT_GAIN: [Row; 5] = [
    [
        36.369384, 0.827261, 0.774030, 0.760323, 0.824138, 0.921121, 0.000000, 0.257280, 0.519345,
        0.606639, 0.729635,
    ],
    [
        81.793155, 0.860321, 0.707961, 0.785230, 0.910364, 0.894864, 42.779067, 0.245710, 0.501041,
        0.592880, 0.877670,
    ],
    [
        80.183584, 0.861544, 0.772691, 0.759153, 0.880595, 0.923235, 42.620166, 0.247715, 0.494887,
        0.581126, 0.846973,
    ],
    [
        76.472427, 0.855236, 0.706940, 0.909139, 0.899850, 0.764804, 42.620166, 0.248736, 0.508913,
        0.602178, 0.787724,
    ],
    [
        77.684993, 0.831034, 0.771481, 0.757639, 0.830358, 0.905450, 43.172614, 0.247954, 0.499825,
        0.585444, 0.886038,
    ],
];

fn scored(rows: &[Row], scores: &[f64]) -> Vec<Row> {
    rows.iter()
        .zip(scores)
        .map(|(row, &score)| {
            let mut row = *row;

            row[0] = score;
            row
        })
        .collect()
}

#[test]
fn a_moving_clip_is_measured_as_the_reference_measures_it() {
    let report = Clip::new(96, 80, 5, 8).report(Model::usual().unwrap());

    assert_reference(&report, &USUAL, [74.744803, 70.810725, 45.757914]);
}

#[test]
fn the_other_models_agree_with_the_reference() {
    let clip = Clip::new(96, 80, 5, 8);

    let phone = clip.report(Model::telephone().unwrap());
    let uhd = clip.report(Model::uhd().unwrap());
    let without_gain = clip.report(Model::usual().unwrap().without_enhancement_gain());
    let uhd_without_gain = clip.report(Model::uhd().unwrap().without_enhancement_gain());

    assert_reference(
        &phone,
        &scored(
            &USUAL,
            &[65.937386, 97.120658, 97.304625, 94.413732, 94.368249],
        ),
        [89.82893, 87.857814, 65.937386],
    );
    assert_reference(
        &uhd,
        &scored(&USUAL, &[64.663566, 100.0, 100.0, 100.0, 100.0]),
        [92.932713, 90.185789, 64.663566],
    );
    assert_reference(
        &without_gain,
        &WITHOUT_GAIN,
        [70.500709, 64.12736, 36.369384],
    );
    assert_reference(
        &uhd_without_gain,
        &scored(&WITHOUT_GAIN, &[56.722050, 100.0, 100.0, 100.0, 100.0]),
        [91.34441, 86.829683, 56.72205],
    );
}

#[test]
fn ten_and_twelve_bits_agree_with_the_reference() {
    let ten = Clip::new(96, 80, 3, 10).report(Model::usual().unwrap());
    let twelve = Clip::new(96, 80, 3, 12).report(Model::usual().unwrap());

    assert_reference(
        &ten,
        &[
            [
                48.049089, 0.878398, 0.775712, 0.760889, 0.829919, 1.125180, 0.000000, 0.257565,
                0.519369, 0.607208, 0.774297,
            ],
            [
                84.096550, 0.869034, 0.708477, 0.788351, 0.917491, 0.914060, 42.779067, 0.245759,
                0.500671, 0.593204, 0.895065,
            ],
            [
                84.735431, 0.870447, 0.774201, 0.760561, 0.885281, 0.944241, 42.779067, 0.247514,
                0.494774, 0.580858, 0.906392,
            ],
        ],
        [72.29369, 67.488639, 48.049089],
    );
    assert_reference(
        &twelve,
        &[
            [
                45.408653, 0.864581, 0.776243, 0.759427, 0.830725, 1.067470, 0.000000, 0.257080,
                0.519499, 0.607473, 0.771934,
            ],
            [
                84.235217, 0.868966, 0.708423, 0.788090, 0.918717, 0.911669, 42.779067, 0.246093,
                0.500929, 0.593356, 0.897837,
            ],
            [
                84.777353, 0.870931, 0.775383, 0.761776, 0.885392, 0.944329, 42.779067, 0.247561,
                0.494872, 0.580929, 0.905724,
            ],
        ],
        [71.473741, 65.758594, 45.408653],
    );
}

#[test]
fn odd_and_smallest_sizes_agree_with_the_reference_without_its_widest_vectors() {
    let odd = Clip::new(65, 47, 3, 8).report(Model::usual().unwrap());
    let smallest = Clip::new(33, 33, 3, 10).report(Model::usual().unwrap());

    assert_reference(
        &odd,
        &[
            [
                37.390311, 0.845242, 0.777846, 0.768929, 0.833163, 0.961699, 0.000000, 0.255265,
                0.524356, 0.616139, 0.687835,
            ],
            [
                84.162330, 0.871801, 0.699725, 0.790908, 0.924326, 0.912582, 43.132397, 0.249914,
                0.499376, 0.591964, 0.885448,
            ],
            [
                85.606150, 0.874486, 0.775569, 0.750920, 0.883497, 0.961226, 43.948842, 0.252614,
                0.485461, 0.563480, 0.907882,
            ],
        ],
        [69.05293, 59.806237, 37.390311],
    );
    assert_reference(
        &smallest,
        &[
            [
                25.815870, 0.789503, 0.776661, 0.764116, 0.827529, 0.732967, 0.000000, 0.272172,
                0.522653, 0.611110, 0.653430,
            ],
            [
                85.556409, 0.886265, 0.702956, 0.796034, 0.939405, 0.915432, 44.711766, 0.262256,
                0.483588, 0.562051, 0.865423,
            ],
            [
                82.701045, 0.881853, 0.785377, 0.812746, 0.866850, 0.958551, 46.564563, 0.262125,
                0.463036, 0.514785, 0.821465,
            ],
        ],
        [64.691108, 48.348767, 25.81587],
    );
}

#[test]
fn a_picture_alone_has_no_motion() {
    let report = Clip::new(96, 80, 1, 8).report(Model::usual().unwrap());

    assert_reference(&report, &USUAL[..1], [45.757914, 45.757914, 45.757914]);

    assert_eq!(report.frames[0].features.motion, 0.0);
}

#[test]
fn a_picture_is_told_once_the_next_one_is_known() {
    let clip = Clip::new(96, 80, 5, 8);
    let pairs = clip.pairs();
    let whole = clip.report(Model::usual().unwrap());
    let mut streamed = Vmaf::new(clip.layout(), 2.0, Model::usual().unwrap()).unwrap();

    assert_eq!(streamed.push(pairs[0].0, pairs[0].1).unwrap(), None);
    assert_eq!(streamed.len(), 1);
    assert_eq!(
        streamed.push(pairs[1].0, pairs[1].1).unwrap(),
        Some(whole.frames[0])
    );
    assert_eq!(
        streamed.push_batch(&pairs[2..4]).unwrap(),
        whole.frames[1..3]
    );
    assert_eq!(
        streamed.push(pairs[4].0, pairs[4].1).unwrap(),
        Some(whole.frames[3])
    );
    assert_eq!(streamed.report().unwrap(), whole);
    assert_eq!(streamed.report().unwrap(), whole);
}

#[test]
fn a_report_in_between_does_not_disturb_what_follows() {
    for bits in [8, 10] {
        let clip = Clip::new(96, 80, 4, bits);
        let pairs = clip.pairs();
        let mut streamed = Vmaf::new(clip.layout(), 2.0, Model::usual().unwrap()).unwrap();

        for &(original, coded) in &pairs {
            streamed.push(original, coded).unwrap();
            streamed.report().unwrap();
        }

        assert_eq!(
            streamed.report().unwrap(),
            clip.report(Model::usual().unwrap())
        );
    }
}

#[test]
fn wider_strides_change_nothing() {
    for bits in [8, 10] {
        let tight = Clip::new(96, 80, 3, bits);
        let padded = Clip::made(
            96,
            80,
            3,
            bits,
            13,
            |x, y, t| original(x, y, t, bits),
            |x, y, t| coded(x, y, t, bits),
        );

        assert_eq!(
            tight.report(Model::usual().unwrap()),
            padded.report(Model::usual().unwrap())
        );
    }
}

#[test]
fn samples_beyond_the_depth_count_as_the_largest() {
    let beyond = Clip::made(64, 48, 2, 10, 0, |_, _, _| 60_000, |_, _, _| 60_000);
    let largest = Clip::made(64, 48, 2, 10, 0, |_, _, _| 1023, |_, _, _| 1023);

    assert_eq!(
        beyond.report(Model::usual().unwrap()),
        largest.report(Model::usual().unwrap())
    );
}

#[test]
fn equal_pictures_lose_nothing() {
    let clip = Clip::made(
        96,
        80,
        3,
        8,
        0,
        |x, y, t| original(x, y, t, 8),
        |x, y, t| original(x, y, t, 8),
    );

    let report = clip.report(Model::usual().unwrap());

    for frame in &report.frames {
        assert!((frame.features.adm - 1.0).abs() < 0.001);
        assert!(
            frame
                .features
                .vif
                .iter()
                .all(|vif| (vif - 1.0).abs() < 0.001)
        );
    }

    assert!(report.mean > 97.0);
}

#[test]
fn a_black_clip_stands_still_and_loses_nothing() {
    let clip = Clip::made(96, 80, 3, 8, 0, |_, _, _| 0, |_, _, _| 0);

    let report = clip.report(Model::usual().unwrap());

    for frame in &report.frames {
        assert_eq!(frame.features.adm, 1.0);
        assert_eq!(frame.features.vif, [1.0; 4]);
        assert_eq!(frame.features.motion2, 0.0);
        assert!((frame.score - 97.428043).abs() <= PRINTED);
    }
}

#[test]
fn the_lowest_seconds_are_the_worst_stretches() {
    let report = Clip::new(96, 80, 5, 8).report(Model::usual().unwrap());
    let scores: Vec<f64> = report.frames.iter().map(|frame| frame.score).collect();

    let first = report.lowest_scenes[0];

    assert_eq!((first.start, first.end), (0, 2));
    assert_eq!(first.score, Score::Value((scores[0] + scores[1]) / 2.0));
    assert_eq!(report.lowest_scenes.len(), 2);
}

#[test]
fn pictures_too_small_for_the_coarsest_scale_are_refused() {
    let size = Size {
        width: 640,
        height: 32,
    };
    let layout = Layout {
        size,
        subsampling: Subsampling::Yuv420,
        depth: Depth::Eight,
    };

    let refused = Vmaf::new(layout, 30.0, Model::usual().unwrap()).err();

    assert_eq!(refused, Some(Error::PictureTooSmall { size, minimum: 33 }));
}

#[test]
fn a_rate_a_mismatch_and_an_empty_report_are_refused() {
    let clip = Clip::new(96, 80, 1, 8);
    let other = Clip::new(64, 48, 1, 8);
    let mut measuring = Vmaf::new(clip.layout(), 30.0, Model::usual().unwrap()).unwrap();

    assert_eq!(
        Vmaf::new(clip.layout(), 0.0, Model::usual().unwrap()).err(),
        Some(Error::InvalidRate(0.0))
    );
    assert_eq!(measuring.report().err(), Some(Error::NoPictures));
    assert_eq!(
        measuring.push(clip.picture(0, 0), other.picture(1, 0)),
        Err(Error::SizeMismatch {
            expected: clip.size,
            found: other.size,
        })
    );
    assert_eq!(measuring.push_batch(&[]), Ok(Vec::new()));
    assert!(measuring.is_empty());
}

fn model(changes: &[(&str, &str)]) -> Result<Model, Error> {
    let mut text = String::from(concat!(
        r#"{"model_dict":{"model_type":"LIBSVMNUSVR","norm_type":"linear_rescale","#,
        r#""feature_names":["VMAF_integer_feature_adm2_score","#,
        r#""VMAF_integer_feature_motion2_score","#,
        r#""VMAF_integer_feature_vif_scale0_score","#,
        r#""VMAF_integer_feature_vif_scale1_score","#,
        r#""VMAF_integer_feature_vif_scale2_score","#,
        r#""VMAF_integer_feature_vif_scale3_score"],"#,
        r#""slopes":[1,1,1,1,1,1,1],"intercepts":[0,0,0,0,0,0,0],"#,
        r#""model":"svm_type nu_svr\nkernel_type rbf\ngamma 0.04\nnr_class 2\ntotal_sv 1\nrho 0\nSV\n4 1:1 6:1\n"}}"#,
    ));

    for (from, to) in changes {
        assert!(text.contains(from), "{from}");

        text = text.replacen(from, to, 1);
    }

    Model::from_json(text.as_bytes())
}

#[test]
fn a_model_of_ones_own_is_read() {
    assert!(model(&[]).is_ok());
}

#[test]
fn a_model_that_is_not_understood_is_refused_with_its_reason() {
    let refused = |changes: &[(&str, &str)]| model(changes).unwrap_err();

    assert_eq!(
        refused(&[("LIBSVMNUSVR", "BOOTSTRAP")]),
        Error::UnknownModelType("BOOTSTRAP".to_owned())
    );
    assert_eq!(
        refused(&[("linear_rescale", "clip_0to1")]),
        Error::UnknownNormalisation("clip_0to1".to_owned())
    );
    assert_eq!(
        refused(&[("VMAF_integer_feature_adm2_score", "float_adm")]),
        Error::UnknownFeature("float_adm".to_owned())
    );
    assert_eq!(
        refused(&[("vif_scale3", "vif_scale2")]),
        Error::FeatureNotOnce("VMAF_integer_feature_vif_scale2_score")
    );
    assert_eq!(
        refused(&[("[1,1,1,1,1,1,1]", "[1,1]")]),
        Error::ModelListLength {
            list: "slopes",
            expected: 7,
            found: 2,
        }
    );
    assert_eq!(
        refused(&[("[1,1,1,1,1,1,1]", "[0,1,1,1,1,1,1]")]),
        Error::ModelNumberOutOfRange
    );
    assert_eq!(
        refused(&[(
            r#""model":"#,
            r#""feature_opts_dicts":[{},{"adm_enhn_gain_limit":1.0},{},{},{},{}],"model":"#
        )]),
        Error::UnknownFeatureOption
    );
    assert_eq!(
        refused(&[("total_sv 1", "total_sv 2")]),
        Error::SupportVectorCount {
            declared: 2,
            found: 1,
        }
    );
    assert_eq!(
        refused(&[("4 1:1 6:1", "4 7:1")]),
        Error::SupportVectorMalformed { line: 8 }
    );
    assert_eq!(
        refused(&[("kernel_type rbf", "kernel_type linear")]),
        Error::UnknownSupportSetting("kernel_type".to_owned())
    );
    assert!(matches!(
        refused(&[(r#""model":"#, r#""chroma_from_luma":{},"model":"#)]),
        Error::ModelMalformed { .. }
    ));
    assert!(matches!(
        Model::from_json(b"{"),
        Err(Error::ModelMalformed { .. })
    ));
    assert_eq!(
        Model::from_json(&vec![b' '; (4 << 20) + 1]),
        Err(Error::ModelTooLarge {
            len: (4 << 20) + 1,
            limit: 4 << 20,
        })
    );
}
