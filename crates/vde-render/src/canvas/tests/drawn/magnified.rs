use vde_color::{
    Described, Display, Filter, Primaries, Sight, Signal, Stored, Transfer, turned_to_dark,
};
use vde_core::{Rect, Rgba, Seen, Size};
use vde_vk::{Depth, Glass, Onto, Rimmed};

use super::{unpack_eight, unpack_ten};
use crate::{Canvas, Image, Quad, Renderer, Scene};

const SIZE: Size = Size {
    width: 96,
    height: 72,
};
const LINE: [u8; 3] = [255, 255, 0];
const ENLARGED: Glass = Glass {
    enlarges: 2.0,
    from: [24.0, 18.0],
    within: None,
    turns_light_to_dark: false,
};

fn lens(area: [f32; 4], corner: f32) -> Glass {
    Glass {
        within: Some(Rimmed {
            area,
            corner,
            line: 2.0,
            colour: LINE.map(|part| f32::from(part) / 255.0),
        }),
        ..ENLARGED
    }
}

fn quad(area: Rect, colour: Rgba) -> Quad {
    Quad {
        area,
        colour,
        corner: 0,
    }
}

fn blocks() -> Scene {
    let mut scene = Scene::default();

    for row in 0..12 {
        for column in 0..16 {
            let colour = Rgba::opaque(
                (column * 16) as u8,
                (row * 20) as u8,
                ((row + column) * 9) as u8,
            );

            scene.quad(quad(Rect::new(column * 6, row * 6, 6, 6), colour));
        }
    }

    scene
}

fn drawn(canvas: &mut Canvas, scene: &Scene, glass: Option<Glass>) -> Vec<[u8; 3]> {
    canvas.is_seen_through(glass);
    canvas.draw_to_read(scene).unwrap();

    let pixels = canvas.read().unwrap().unwrap();
    let width = SIZE.width as usize;

    (0..SIZE.height as usize)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .map(|(x, y)| unpack_eight(pixels, width, x, y))
        .collect()
}

fn canvas_of(renderer: &Renderer) -> Canvas {
    renderer
        .canvas_to_read(Onto::plain(SIZE), &Display::SRGB)
        .unwrap()
}

fn at(pixels: &[[u8; 3]], x: i32, y: i32) -> [u8; 3] {
    pixels[(y * SIZE.width + x) as usize]
}

fn every_place() -> impl Iterator<Item = (i32, i32)> {
    (0..SIZE.height).flat_map(|y| (0..SIZE.width).map(move |x| (x, y)))
}

fn shown_as(light: [f64; 3]) -> [u8; 3] {
    light.map(|light| (Display::SRGB.transfer.encoded(light) * 255.0).round() as u8)
}

fn light_of(colour: [u8; 3]) -> [f64; 3] {
    colour.map(|part| Transfer::REFERENCE.decoded(f64::from(part) / 255.0))
}

fn is_near(found: [u8; 3], wanted: [u8; 3]) -> bool {
    found
        .into_iter()
        .zip(wanted)
        .all(|(found, wanted)| found.abs_diff(wanted) <= 1)
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn a_glass_over_the_whole_screen_enlarges_what_lies_around_its_place() {
    let renderer = Renderer::open_to_draw().unwrap();
    let mut canvas = canvas_of(&renderer);
    let scene = blocks();

    let usual = drawn(&mut canvas, &scene, None);
    let larger = drawn(&mut canvas, &scene, Some(ENLARGED));
    let again = drawn(&mut canvas, &scene, None);

    assert_eq!(usual, again);

    for (x, y) in every_place().filter(|(x, y)| x % 12 == 5 && y % 12 == 5) {
        assert_eq!(at(&larger, x, y), at(&usual, 24 + x / 2, 18 + y / 2));
    }
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn a_lens_has_a_line_around_it_and_changes_nothing_outside() {
    let renderer = Renderer::open_to_draw().unwrap();
    let mut canvas = canvas_of(&renderer);
    let scene = blocks();
    let line = shown_as(light_of(LINE));

    let usual = drawn(&mut canvas, &scene, None);
    let whole = drawn(&mut canvas, &scene, Some(ENLARGED));
    let found = drawn(
        &mut canvas,
        &scene,
        Some(lens([20.0, 12.0, 48.0, 36.0], 10.0)),
    );

    for (x, y) in every_place() {
        let is_outside = !(20..68).contains(&x) || !(12..48).contains(&y);
        let is_well_within = (23..65).contains(&x) && (23..37).contains(&y);

        if is_outside {
            assert_eq!(at(&found, x, y), at(&usual, x, y), "{x} {y}");
        }

        if is_well_within {
            assert_eq!(at(&found, x, y), at(&whole, x, y), "{x} {y}");
        }
    }

    for (x, y) in [(40, 12), (40, 47), (20, 30), (67, 30)] {
        assert!(is_near(at(&found, x, y), line), "{x} {y}: {found:?}");
    }

    for (x, y) in [(20, 12), (67, 12), (20, 47), (67, 47)] {
        assert_eq!(at(&found, x, y), at(&usual, x, y), "the corner {x} {y}");
    }

    let turned_off = drawn(&mut canvas, &scene, None);

    assert_eq!(turned_off, usual);
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn a_part_at_the_top_or_the_bottom_has_one_line_between_it_and_the_rest() {
    let renderer = Renderer::open_to_draw().unwrap();
    let mut canvas = canvas_of(&renderer);
    let scene = blocks();
    let line = shown_as(light_of(LINE));

    let usual = drawn(&mut canvas, &scene, None);
    let whole = drawn(&mut canvas, &scene, Some(ENLARGED));

    let above = drawn(
        &mut canvas,
        &scene,
        Some(lens([-2.0, -2.0, 100.0, 26.0], 0.0)),
    );
    let below = drawn(
        &mut canvas,
        &scene,
        Some(lens([-2.0, 48.0, 100.0, 26.0], 0.0)),
    );

    for (x, y) in every_place() {
        let wanted_above = match y {
            0..22 => at(&whole, x, y),
            22..24 => line,
            _ => at(&usual, x, y),
        };
        let wanted_below = match y {
            0..48 => at(&usual, x, y),
            48..50 => line,
            _ => at(&whole, x, y),
        };

        assert!(is_near(at(&above, x, y), wanted_above), "above {x} {y}");
        assert!(is_near(at(&below, x, y), wanted_below), "below {x} {y}");
    }
}

const PAPERS: [[u8; 3]; 6] = [
    [255, 255, 255],
    [0, 0, 0],
    [64, 64, 64],
    [255, 0, 0],
    [200, 40, 40],
    [40, 90, 220],
];

fn papers() -> Scene {
    let mut scene = Scene::default();

    for (place, [red, green, blue]) in PAPERS.into_iter().enumerate() {
        let place = place as i32;

        scene.quad(quad(
            Rect::new(place % 3 * 32, place / 3 * 36, 32, 36),
            Rgba::opaque(red, green, blue),
        ));
    }

    scene
}

fn middle_of_paper(place: usize) -> (i32, i32) {
    let place = place as i32;

    (place % 3 * 32 + 16, place / 3 * 36 + 18)
}

const DARKENED: Glass = Glass {
    enlarges: 1.000_001,
    from: [0.0, 0.0],
    within: None,
    turns_light_to_dark: true,
};

#[test]
#[ignore = "needs a Vulkan driver"]
fn light_turned_to_dark_is_what_vde_color_says_and_comes_before_the_filter_for_the_eyes() {
    let renderer = Renderer::open_to_draw().unwrap();
    let onto_working = Primaries::BT709.conversion_to(&Primaries::WORKING).unwrap();

    for sight in [Sight::Full, Sight::Grey, Sight::WeakInRed] {
        let filter = Filter {
            warmth: None,
            sight,
        };
        let mut canvas = canvas_of(&renderer);

        canvas.corrects_for(&Display::SRGB, filter).unwrap();

        let found = drawn(&mut canvas, &papers(), Some(DARKENED));
        let correction = Display::SRGB.correction_filtered(filter).unwrap();

        for (place, colour) in PAPERS.into_iter().enumerate() {
            let turned = turned_to_dark(light_of(colour));
            let wanted = shown_as(correction.applied_to(onto_working.applied_to(turned)));
            let (x, y) = middle_of_paper(place);

            assert!(
                is_near(at(&found, x, y), wanted),
                "{sight:?} {colour:?}: {:?} is not {wanted:?}",
                at(&found, x, y)
            );
        }

        if sight == Sight::Full {
            let [white, black, grey, red, ..] = [0, 1, 2, 3].map(|place| {
                let (x, y) = middle_of_paper(place);

                at(&found, x, y)
            });

            assert_eq!(white, [0; 3]);
            assert_eq!(black, [255; 3]);
            assert!(is_near(grey, [191; 3]), "{grey:?}");
            assert_eq!(red, [255, 0, 0]);
        }
    }
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn a_lens_turns_only_what_is_in_it_to_dark() {
    let renderer = Renderer::open_to_draw().unwrap();
    let mut canvas = canvas_of(&renderer);
    let mut scene = Scene::default();

    scene.quad(quad(
        Rect::new(0, 0, SIZE.width, SIZE.height),
        Rgba::opaque(255, 255, 255),
    ));

    let found = drawn(
        &mut canvas,
        &scene,
        Some(Glass {
            turns_light_to_dark: true,
            ..lens([20.0, 12.0, 48.0, 36.0], 10.0)
        }),
    );

    assert_eq!(at(&found, 44, 30), [0; 3]);
    assert_eq!(at(&found, 5, 5), [255; 3]);
    assert_eq!(at(&found, 90, 60), [255; 3]);
    assert!(is_near(at(&found, 44, 12), shown_as(light_of(LINE))));
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn an_hdr_picture_is_turned_to_dark_as_vde_color_says_and_ends_no_brighter_than_white() {
    const NITS_OF_A_WHITE: f64 = 203.0;
    const NITS: [[f64; 3]; 6] = [
        [1000.0, 1000.0, 1000.0],
        [203.0, 203.0, 203.0],
        [20.0, 20.0, 20.0],
        [0.0, 0.0, 0.0],
        [600.0, 0.0, 0.0],
        [800.0, 300.0, 50.0],
    ];

    let renderer = Renderer::open_to_draw().unwrap();
    let display = Display::pq(Primaries::BT2020, NITS_OF_A_WHITE, 1000.0);
    let transfer = Transfer::Pq {
        white_nits: NITS_OF_A_WHITE,
    };
    let onto = Onto {
        depth: Depth::Ten,
        ..Onto::plain(SIZE)
    };
    let mut scene = Scene::default();

    for (place, nits) in NITS.into_iter().enumerate() {
        let size = Size {
            width: 1,
            height: 1,
        };
        let picture = renderer.picture_in(size, Depth::Ten, false).unwrap();
        let [red, green, blue] =
            nits.map(|nits| (transfer.encoded(nits / NITS_OF_A_WHITE) * 1023.0).round() as u32);

        let word = (3_u32 << 30) | (red << 20) | (green << 10) | blue;

        picture
            .fill(4, |bytes| {
                bytes.copy_from_slice(&word.to_le_bytes());
                Ok(())
            })
            .unwrap();

        let place = place as i32;

        scene.image(Image {
            area: Rect::new(place % 3 * 32, place / 3 * 36, 32, 36),
            seen: Seen::WHOLE,
            picture,
            opacity: 1.0,
            colours: Described {
                primaries: Primaries::BT2020,
                signal: Signal::Pq,
                nits: Signal::Pq.usual_nits(),
                brightest: None,
                target: None,
            },
            stored: Stored::default(),
            is_opaque: true,
        });
    }

    let mut canvas = renderer.canvas_to_read(onto, &display).unwrap();

    canvas.is_seen_through(Some(DARKENED));
    canvas.draw_to_read(&scene).unwrap();

    let pixels = canvas.read().unwrap().unwrap();
    let white = (transfer.encoded(1.0) * 1023.0).round() as u32;

    for (place, nits) in NITS.into_iter().enumerate() {
        let (x, y) = middle_of_paper(place);

        let found = unpack_ten(pixels, SIZE.width as usize, x as usize, y as usize);
        let wanted = turned_to_dark(nits.map(|nits| nits / NITS_OF_A_WHITE))
            .map(|light| (transfer.encoded(light) * 1023.0).round() as u32);

        for (found, wanted) in found.into_iter().zip(wanted) {
            assert!(found.abs_diff(wanted) <= 3, "{nits:?}: {found} {wanted}");
            assert!(found <= white + 1, "{nits:?}: {found} is past white");
        }
    }
}
