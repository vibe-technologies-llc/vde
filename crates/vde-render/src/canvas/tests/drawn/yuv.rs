use std::rc::Rc;

use vde_color::{
    Alpha, Chroma, Coefficients, Described, Display, IntoRgb, Primaries, Range, Signal, Stored,
    Transfer, Yuv,
};
use vde_core::{DmaBuf, Rect, Rgba, Seen, Size, Turn, Turned};
use vde_vk::{Content, Depth, Onto, Spoiled};

use super::{unpack_eight, unpack_half};
use crate::{Blurred, Error, Image, Picture, Quad, Renderer, Scene};

const FILM: Size = Size {
    width: 8,
    height: 6,
};
const SHOWN: Size = Size {
    width: 21,
    height: 17,
};
const THREE_TIMES: Size = Size {
    width: 3 * FILM.width,
    height: 3 * FILM.height,
};
const COEFFICIENTS: [Coefficients; 3] = [
    Coefficients::Bt601,
    Coefficients::Bt709,
    Coefficients::Bt2020,
];
const CHROMAS: [Chroma; 6] = [
    Chroma::Left,
    Chroma::Middle,
    Chroma::TopLeft,
    Chroma::Top,
    Chroma::BottomLeft,
    Chroma::Bottom,
];
const PQ: Described = Described {
    primaries: Primaries::BT2020,
    signal: Signal::Pq,
    nits: Signal::Pq.usual_nits(),
    brightest: None,
    target: None,
};

struct Film {
    size: Size,
    bits: u32,
    luma: fn(usize, usize) -> u32,
    colour: fn(usize, usize) -> [u32; 2],
}

impl Film {
    const fn plain(bits: u32) -> Self {
        Self {
            size: FILM,
            bits,
            luma: |x, y| 100 + 6 * x as u32 + 3 * y as u32,
            colour: |x, y| {
                [
                    96 + 12 * x as u32 + 12 * y as u32,
                    160 - 12 * x as u32 - 12 * (y as u32 % 2),
                ]
            },
        }
    }

    const fn format(&self) -> u32 {
        match self.bits {
            8 => DmaBuf::NV12,
            _ => DmaBuf::P010,
        }
    }

    const fn sides(&self) -> [usize; 2] {
        [self.size.width as usize, self.size.height as usize]
    }

    const fn code(&self, in_eight_bits: u32) -> u32 {
        in_eight_bits << (self.bits - 8)
    }

    fn sampled(&self, in_eight_bits: u32) -> f64 {
        let code = self.code(in_eight_bits);

        match self.bits {
            8 => f64::from(code) / 255.0,
            bits => f64::from(code << (16 - bits)) / 65535.0,
        }
    }

    fn written(&self, in_eight_bits: u32) -> Vec<u8> {
        let code = self.code(in_eight_bits);

        match self.bits {
            8 => vec![code as u8],
            bits => ((code << (16 - bits)) as u16).to_le_bytes().to_vec(),
        }
    }

    fn planes(&self) -> [Vec<u8>; 2] {
        let [width, height] = self.sides();

        let luma = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .flat_map(|(x, y)| self.written((self.luma)(x, y)))
            .collect();
        let colour = (0..height / 2)
            .flat_map(|y| (0..width / 2).map(move |x| (x, y)))
            .flat_map(|(x, y)| (self.colour)(x, y))
            .flat_map(|code| self.written(code))
            .collect();

        [luma, colour]
    }

    fn picture(&self, renderer: &Renderer) -> Picture {
        let [luma, colour] = self.planes();

        renderer
            .picture_in_yuv(self.size, self.format(), [&luma, &colour])
            .unwrap()
    }

    fn signal_at(&self, at: [f64; 2], part: Rect, stored: Stored) -> [f64; 3] {
        let yuv = stored.yuv.unwrap();
        let [across, down] = yuv.chroma.offset();
        let ends = |from: i32, length: i32| (from as usize, (from + length - 1) as usize);
        let (left, right) = ends(part.origin.x, part.size.width);
        let (top, bottom) = ends(part.origin.y, part.size.height);

        let luma_middle = |sample: usize| sample as f64 + 0.5;
        let colour_middle = |offset: f64| move |sample: usize| 2.0 * sample as f64 + 0.5 + offset;
        let at = [
            at[0].clamp(luma_middle(left), luma_middle(right)),
            at[1].clamp(luma_middle(top), luma_middle(bottom)),
        ];

        let luma = mixed(
            [
                near(at[0], (left, right), luma_middle),
                near(at[1], (top, bottom), luma_middle),
            ],
            |x, y| self.sampled((self.luma)(x, y)),
        );
        let places = [
            near(at[0], (left / 2, right / 2), colour_middle(across)),
            near(at[1], (top / 2, bottom / 2), colour_middle(down)),
        ];
        let [blue, red] =
            [0, 1].map(|which| mixed(places, |x, y| self.sampled((self.colour)(x, y)[which])));

        let into_rgb: IntoRgb = yuv.into_rgb(stored.range, self.bits);

        into_rgb.applied_to([luma, blue, red])
    }
}

type Near = [(usize, f64); 2];

fn near(at: f64, (first, last): (usize, usize), middle: impl Fn(usize) -> f64) -> Near {
    let after = (first..=last).find(|sample| middle(*sample) > at);

    match after {
        None => [(last, 1.0), (last, 0.0)],
        Some(after) if after == first => [(first, 1.0), (first, 0.0)],

        Some(after) => {
            let before = after - 1;
            let share = (at - middle(before)) / (middle(after) - middle(before));

            [(before, 1.0 - share), (after, share)]
        }
    }
}

fn mixed([across, down]: [Near; 2], value: impl Fn(usize, usize) -> f64) -> f64 {
    down.iter()
        .flat_map(|(y, tall)| across.iter().map(move |(x, wide)| (*x, *y, wide * tall)))
        .map(|(x, y, share)| share * value(x, y))
        .sum()
}

fn said(coefficients: Coefficients, range: Range, chroma: Chroma) -> Stored {
    Stored {
        alpha: Alpha::Electrical,
        range,
        yuv: Some(Yuv {
            coefficients,
            chroma,
        }),
    }
}

fn image(picture: Picture, seen: Seen, colours: Described, stored: Stored) -> Image {
    Image {
        area: whole(SHOWN),
        seen,
        picture,
        opacity: 1.0,
        colours,
        stored,
        is_opaque: false,
    }
}

fn signals_of(renderer: &Renderer, image: Image) -> Vec<[f64; 3]> {
    let (display, encoding) = if image.colours.signal == Signal::Pq {
        (
            Display::linear(Primaries::BT2020),
            Transfer::Pq { white_nits: 203.0 },
        )
    } else {
        (Display::linear(Primaries::BT709), Transfer::REFERENCE)
    };
    let onto = Onto {
        depth: Depth::Half,
        ..Onto::plain(image.area.size)
    };

    let mut canvas = renderer.canvas_to_read(onto, &display).unwrap();
    let mut scene = Scene::default();
    let [width, height] = [onto.size.width as usize, onto.size.height as usize];

    scene.image(image);
    canvas.draw_to_read(&scene).unwrap();

    let bytes = canvas.read().unwrap().unwrap();

    (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .map(|(x, y)| unpack_half(bytes, width, x, y).map(|light| encoding.encoded(light)))
        .collect()
}

fn wanted_of(film: &Film, part: Rect, shown: Size, stored: Stored) -> Vec<[f64; 3]> {
    let place = |pixel: i32, of: i32, from: i32, length: i32| {
        f64::from(from) + (f64::from(pixel) + 0.5) * f64::from(length) / f64::from(of)
    };

    (0..shown.height)
        .flat_map(|y| (0..shown.width).map(move |x| (x, y)))
        .map(|(x, y)| {
            let at = [
                place(x, shown.width, part.origin.x, part.size.width),
                place(y, shown.height, part.origin.y, part.size.height),
            ];

            film.signal_at(at, part, stored)
        })
        .collect()
}

fn farthest(found: &[[f64; 3]], wanted: &[[f64; 3]]) -> f64 {
    assert_eq!(found.len(), wanted.len());

    found
        .as_flattened()
        .iter()
        .zip(wanted.as_flattened())
        .map(|(found, wanted)| (found - wanted).abs())
        .fold(0.0, f64::max)
}

const fn whole(size: Size) -> Rect {
    Rect::new(0, 0, size.width, size.height)
}

fn step_of(film: &Film) -> f64 {
    1.0 / f64::from((1_u32 << film.bits) - 1)
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn the_shader_turns_yuv_into_the_rgb_that_vde_color_says_to_its_edges() {
    let renderer = Renderer::open_to_draw().unwrap();

    for (film, shown) in [(Film::plain(8), THREE_TIMES), (Film::plain(10), SHOWN)] {
        let picture = film.picture(&renderer);

        for (coefficients, range, chroma) in COEFFICIENTS.into_iter().flat_map(|coefficients| {
            [Range::Full, Range::Limited]
                .into_iter()
                .flat_map(move |range| CHROMAS.map(|chroma| (coefficients, range, chroma)))
        }) {
            let stored = said(coefficients, range, chroma);

            let found = signals_of(
                &renderer,
                Image {
                    area: whole(shown),
                    ..image(picture.clone(), Seen::WHOLE, Described::SRGB, stored)
                },
            );
            let away = farthest(&found, &wanted_of(&film, whole(FILM), shown, stored));

            assert!(
                away <= step_of(&film),
                "{} bits, {stored:?}: {away}",
                film.bits
            );
        }
    }
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn each_way_to_write_yuv_is_seen_to_be_another() {
    let renderer = Renderer::open_to_draw().unwrap();
    let film = Film::plain(10);

    let picture = film.picture(&renderer);
    let ways: Vec<Stored> = COEFFICIENTS
        .map(|coefficients| said(coefficients, Range::Limited, Chroma::Left))
        .into_iter()
        .chain(
            CHROMAS[1..]
                .iter()
                .map(|chroma| said(Coefficients::Bt709, Range::Limited, *chroma)),
        )
        .chain([said(Coefficients::Bt709, Range::Full, Chroma::Left)])
        .collect();

    for stored in &ways {
        let found = signals_of(
            &renderer,
            image(picture.clone(), Seen::WHOLE, Described::SRGB, *stored),
        );

        for other in ways.iter().filter(|other| *other != stored) {
            let away = farthest(&found, &wanted_of(&film, whole(FILM), SHOWN, *other));

            assert!(away > 2.0 * step_of(&film), "{stored:?} {other:?}: {away}");
        }
    }
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn a_film_in_pq_goes_on_from_the_signal_its_yuv_gives() {
    let renderer = Renderer::open_to_draw().unwrap();
    let film = Film::plain(10);

    for (range, chroma) in [
        (Range::Limited, Chroma::Left),
        (Range::Limited, Chroma::TopLeft),
        (Range::Full, Chroma::Middle),
    ] {
        let stored = said(Coefficients::Bt2020, range, chroma);
        let found = signals_of(
            &renderer,
            image(film.picture(&renderer), Seen::WHOLE, PQ, stored),
        );

        let away = farthest(&found, &wanted_of(&film, whole(FILM), SHOWN, stored));

        assert!(away <= step_of(&film), "{stored:?}: {away}");
    }
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn what_is_cut_away_from_a_film_lends_its_edge_no_colour() {
    let renderer = Renderer::open_to_draw().unwrap();
    let film = Film {
        luma: |x, y| if x < 4 && y < 4 { 120 } else { 235 },
        colour: |x, y| {
            if x < 2 && y < 2 {
                [128, 128]
            } else {
                [240, 16]
            }
        },
        ..Film::plain(8)
    };

    let picture = film.picture(&renderer);

    let kept = Rect::new(0, 0, 4, 4);
    let share = |length: i32, of: i32| length as f32 / of as f32;

    let seen = Seen::WHOLE.cut(
        [0.0, share(kept.size.width, FILM.width)],
        [0.0, share(kept.size.height, FILM.height)],
    );

    for chroma in CHROMAS {
        let stored = said(Coefficients::Bt709, Range::Limited, chroma);
        let found = signals_of(
            &renderer,
            image(picture.clone(), seen, Described::SRGB, stored),
        );
        let grey = (120.0 - 16.0) / 219.0;

        for signal in found.as_flattened() {
            assert!((signal - grey).abs() <= step_of(&film), "{chroma:?}");
        }
    }
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn a_part_of_a_film_with_odd_edges_keeps_the_colour_they_share() {
    let renderer = Renderer::open_to_draw().unwrap();
    let film = Film::plain(10);
    let part = Rect::new(1, 1, 5, 3);
    let seen = Seen::part(
        Turned::default(),
        [
            f64::from(part.origin.x) / f64::from(FILM.width),
            f64::from(part.origin.y) / f64::from(FILM.height),
            f64::from(part.size.width) / f64::from(FILM.width),
            f64::from(part.size.height) / f64::from(FILM.height),
        ],
    );

    for chroma in CHROMAS {
        let stored = said(Coefficients::Bt709, Range::Limited, chroma);
        let found = signals_of(
            &renderer,
            image(film.picture(&renderer), seen, Described::SRGB, stored),
        );

        let away = farthest(&found, &wanted_of(&film, part, SHOWN, stored));

        assert!(away <= step_of(&film), "{chroma:?}: {away}");
    }
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn a_film_that_is_turned_is_the_same_film_turned() {
    let renderer = Renderer::open_to_draw().unwrap();
    let film = Film::plain(10);
    let stored = said(Coefficients::Bt709, Range::Limited, Chroma::TopLeft);

    let upright = wanted_of(&film, whole(FILM), SHOWN, stored);
    let on_its_head = Turned {
        turn: Turn::Half,
        ..Turned::default()
    };

    let mut found = signals_of(
        &renderer,
        image(
            film.picture(&renderer),
            Seen::part(on_its_head, [0.0, 0.0, 1.0, 1.0]),
            Described::SRGB,
            stored,
        ),
    );

    found.reverse();

    let away = farthest(&found, &upright);

    assert!(away <= step_of(&film), "{away}");
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn a_film_shrunk_far_is_the_mean_of_the_light_of_all_it_covers() {
    let renderer = Renderer::open_to_draw().unwrap();
    let film = Film {
        size: Size {
            width: 64,
            height: 48,
        },
        luma: |x, _| if x % 8 < 4 { 60 } else { 180 },
        colour: |x, _| if x % 4 < 2 { [108, 148] } else { [148, 108] },
        ..Film::plain(8)
    };
    let mut canvas = renderer
        .canvas_to_read(Onto::plain(SHOWN), &Display::SRGB)
        .unwrap();
    let mut scene = Scene::default();

    let stored = said(Coefficients::Bt709, Range::Limited, Chroma::Middle);

    scene.image(Image {
        area: Rect::new(0, 0, 8, 6),
        is_opaque: false,
        ..image(
            film.picture(&renderer),
            Seen::WHOLE,
            Described::SRGB,
            stored,
        )
    });
    canvas.draw_to_read(&scene).unwrap();

    let bytes = canvas.read().unwrap().unwrap();

    for (x, y) in [(1, 1), (4, 3), (6, 4)] {
        let found = unpack_eight(bytes, SHOWN.width as usize, x, y);
        let wanted = mean_light_of(&film, Rect::new(8 * x as i32, 8 * y as i32, 8, 8), stored)
            .map(|light| (Transfer::REFERENCE.encoded(light) * 255.0).round() as u8);

        assert!(
            found
                .iter()
                .zip(wanted)
                .all(|(found, wanted)| found.abs_diff(wanted) <= 2),
            "{found:?} is not {wanted:?}"
        );
    }
}

fn mean_light_of(film: &Film, covered: Rect, stored: Stored) -> [f64; 3] {
    let lights: Vec<[f64; 3]> = (covered.origin.y..covered.bottom())
        .step_by(2)
        .flat_map(|y| {
            (covered.origin.x..covered.right())
                .step_by(2)
                .map(move |x| (x, y))
        })
        .map(|(x, y)| {
            let middle = [f64::from(x) + 1.0, f64::from(y) + 1.0];

            film.signal_at(middle, whole(film.size), stored)
                .map(|signal| Transfer::REFERENCE.decoded(signal.clamp(0.0, 1.0)))
        })
        .collect();

    [0, 1, 2]
        .map(|channel| lights.iter().map(|light| light[channel]).sum::<f64>() / lights.len() as f64)
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn a_picture_is_read_by_the_planes_it_has_whatever_is_said_of_it() {
    let renderer = Renderer::open_to_draw().unwrap();
    let film = Film::plain(10);

    let unsaid = signals_of(
        &renderer,
        image(
            film.picture(&renderer),
            Seen::WHOLE,
            Described::SRGB,
            Stored::AS_USUAL,
        ),
    );
    let usual = wanted_of(
        &film,
        whole(FILM),
        SHOWN,
        Stored::usual_for_yuv(FILM.height),
    );

    assert!(farthest(&unsaid, &usual) <= step_of(&film));

    let plain = renderer
        .picture(
            Size {
                width: 1,
                height: 1,
            },
            false,
        )
        .unwrap();

    plain
        .fill(4, |bytes| {
            bytes.copy_from_slice(&[40, 80, 120, 255]);
            Ok(())
        })
        .unwrap();

    let shown = signals_of(
        &renderer,
        image(
            plain,
            Seen::WHOLE,
            Described::SRGB,
            Stored::usual_for_yuv(1080),
        ),
    );

    for (found, wanted) in shown[0].into_iter().zip([120.0, 80.0, 40.0]) {
        assert!((found - wanted / 255.0).abs() <= 1.0 / 255.0);
    }
}

const LONG: Size = Size {
    width: 21,
    height: 97,
};

fn a_film_among_others(film: Image) -> Scene {
    let mut scene = Scene::default();

    scene.quad(Quad {
        area: whole(LONG),
        colour: Rgba::opaque(200, 40, 90),
        corner: 0,
    });
    scene.image(film);
    scene.quad(Quad {
        area: Rect::new(2, 2, 5, 5),
        colour: Rgba::opaque(10, 200, 90),
        corner: 2,
    });
    scene
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn a_film_of_which_some_rows_changed_is_drawn_in_part_as_it_is_as_a_whole() {
    let renderer = Renderer::open_to_draw().unwrap();
    let before = Film {
        size: Size {
            width: 8,
            height: 30,
        },
        ..Film::plain(8)
    };
    let after = Film {
        luma: |x, y| {
            if y == 12 || y == 13 {
                200
            } else {
                (Film::plain(8).luma)(x, y)
            }
        },
        colour: |x, y| {
            if y == 6 {
                [220, 40]
            } else {
                (Film::plain(8).colour)(x, y)
            }
        },
        ..before
    };
    let first = Content {
        source: 1,
        version: 1,
        spoiled: Vec::new(),
    };
    let second = first.followed_by(
        2,
        Spoiled {
            rows: 12..14,
            columns: 0..u32::MAX,
        },
    );

    for chroma in CHROMAS {
        let shown = |film: &Film, content: &Content| {
            a_film_among_others(Image {
                area: Rect::new(3, 0, 12, LONG.height),
                ..image(
                    film.picture(&renderer).holding(Rc::new(content.clone())),
                    Seen::WHOLE,
                    Described::SRGB,
                    said(Coefficients::Bt709, Range::Limited, chroma),
                )
            })
        };
        let canvas = || {
            renderer
                .canvas_to_read(Onto::plain(LONG), &Display::SRGB)
                .unwrap()
        };
        let (mut in_part, mut at_once) = (canvas(), canvas());

        in_part.draw_to_read(&shown(&before, &first)).unwrap();
        in_part.draw_to_read(&shown(&after, &second)).unwrap();
        at_once.draw_to_read(&shown(&after, &second)).unwrap();

        let height = |canvas: &crate::Canvas| canvas.changed()[0].size.height;

        assert!(height(&in_part) < height(&at_once));
        assert_eq!(
            in_part.read().unwrap().unwrap(),
            at_once.read().unwrap().unwrap(),
            "{chroma:?}"
        );
    }
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn what_is_said_anew_of_a_film_that_stays_is_drawn_anew() {
    let renderer = Renderer::open_to_draw().unwrap();
    let picture = Film::plain(8).picture(&renderer);
    let mut canvas = renderer
        .canvas_to_read(Onto::plain(LONG), &Display::SRGB)
        .unwrap();

    let mut drawn = |coefficients| {
        canvas
            .draw_to_read(&a_film_among_others(image(
                picture.clone(),
                Seen::WHOLE,
                Described::SRGB,
                said(coefficients, Range::Limited, Chroma::Left),
            )))
            .unwrap();
        canvas.read().unwrap().unwrap().to_vec()
    };

    let first = drawn(Coefficients::Bt601);
    let second = drawn(Coefficients::Bt2020);

    assert_ne!(first, second);
    assert_eq!(drawn(Coefficients::Bt601), first);
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn a_film_is_blurred_behind_a_window_as_the_same_picture_in_rgb_is() {
    let renderer = Renderer::open_to_draw().unwrap();
    let film = Film {
        luma: |_, _| 63,
        colour: |_, _| [102, 240],
        ..Film::plain(8)
    };
    let red = renderer.picture(FILM, false).unwrap();

    red.fill(FILM.width as u32 * 4, |bytes| {
        for pixel in bytes.as_chunks_mut::<4>().0 {
            *pixel = [0, 0, 255, 255];
        }

        Ok(())
    })
    .unwrap();

    let blurred = |picture, stored| {
        let mut canvas = renderer
            .canvas_to_read(Onto::plain(SHOWN), &Display::SRGB)
            .unwrap();
        let mut scene = Scene::default();

        scene.image(Image {
            area: Rect::new(0, 0, 10, SHOWN.height),
            ..image(picture, Seen::WHOLE, Described::SRGB, stored)
        });
        scene.blurred(Blurred {
            area: Rect::new(4, 0, 17, SHOWN.height),
            around: Rect::new(4, 0, 17, SHOWN.height),
            shape: 0,
            spread: 6.0,
            grain: 0.0,
            opacity: 1.0,
        });
        canvas.draw_to_read(&scene).unwrap();
        canvas.read().unwrap().unwrap().to_vec()
    };

    let of_the_film = blurred(
        film.picture(&renderer),
        said(Coefficients::Bt709, Range::Limited, Chroma::Left),
    );
    let of_the_picture = blurred(red, Stored::AS_USUAL);
    let beside = unpack_eight(&of_the_film, SHOWN.width as usize, 13, 8);

    assert!((20..235).contains(&beside[0]), "{beside:?}");

    for (found, wanted) in of_the_film.into_iter().zip(of_the_picture) {
        assert!(found.abs_diff(wanted) <= 2, "{found} is not {wanted}");
    }
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn a_film_with_an_odd_side_has_no_plane_of_colour() {
    let renderer = Renderer::open_to_draw().unwrap();

    for (width, height) in [(7, 6), (8, 5)] {
        let made = renderer.picture_in_yuv(
            Size { width, height },
            DmaBuf::NV12,
            [&vec![0; (width * height) as usize], &[]],
        );

        assert!(matches!(
            made,
            Err(Error::Vulkan(vde_vk::Error::OddSize { .. }))
        ));
    }
}
