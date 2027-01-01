use vde_color::Display;
use vde_core::{Rect, Rgb, Rgba, Size};
use vde_vk::Onto;
use vde_widgets::{Shape, Tint};

use crate::{Blurred, Quad, Renderer, Scene, Sketched};

const SHOWN: Size = Size {
    width: 120,
    height: 80,
};
const CARD: Rect = Rect::new(20, 16, 80, 48);
const HIDES: f32 = 0.95;

fn words_under_a_card(
    renderer: &Renderer,
    (page, words, card): (u8, u8, u8),
    opacity: f32,
) -> Vec<u8> {
    let grey = |grey: u8| Rgba::opaque(grey, grey, grey);
    let mut canvas = renderer
        .canvas_to_read(Onto::plain(SHOWN), &Display::SRGB)
        .unwrap();
    let mut scene = Scene::default();

    scene.quad(Quad {
        area: Rect {
            size: SHOWN,
            ..Rect::default()
        },
        colour: grey(page),
        corner: 0,
    });

    for line in 0..8 {
        for letter in 0..14 {
            scene.quad(Quad {
                area: Rect::new(4 + letter * 8, 4 + line * 10, 4, 5),
                colour: grey(words),
                corner: 0,
            });
        }
    }

    scene.blurred(Blurred {
        area: CARD,
        around: CARD,
        shape: 0,
        spread: 6.0,
        grain: 0.0,
        opacity: Blurred::share_while_it_fades(opacity, HIDES),
    });
    scene.sketched(Sketched {
        shapes: vec![Shape::Fill {
            rect: vde_widgets::Rect::new(
                CARD.origin.x as f32,
                CARD.origin.y as f32,
                CARD.size.width as f32,
                CARD.size.height as f32,
            ),
            tint: Tint::solid(Rgb::new(card, card, card)).faded(HIDES * opacity),
            radius: 0.0,
        }],
        from: (0.0, 0.0),
        scale: 1.0,
        stretched: (1.0, 1.0),
    });
    canvas.draw_to_read(&scene).unwrap();

    let drawn = canvas.read().unwrap().unwrap();

    drawn
        .as_chunks::<4>()
        .0
        .iter()
        .map(|[blue, ..]| *blue)
        .collect()
}

fn contrast_of(drawn: &[u8]) -> u8 {
    let within = || {
        drawn.iter().enumerate().filter_map(|(at, grey)| {
            let (x, y) = (at as i32 % SHOWN.width, at as i32 / SHOWN.width);

            CARD.holds(vde_core::Point { x, y }).then_some(*grey)
        })
    };

    within().max().unwrap() - within().min().unwrap()
}

#[test]
#[ignore = "draws on a graphics card"]
fn a_card_of_glass_that_fades_is_never_brighter_darker_or_busier_than_both_ends() {
    const HARDLY: u8 = 2;

    let renderer = Renderer::open_to_draw().unwrap();

    for colours in [(28, 240, 15), (250, 30, 250), (30, 30, 250), (250, 120, 15)] {
        let drawn = |opacity| words_under_a_card(&renderer, colours, opacity);
        let (gone, there) = (drawn(0.0), drawn(1.0));

        let busiest = contrast_of(&gone).max(contrast_of(&there));

        for step in 1..20 {
            let opacity = step as f32 / 20.0;
            let fading = drawn(opacity);

            for (at, grey) in fading.iter().enumerate() {
                let (least, most) = (gone[at].min(there[at]), gone[at].max(there[at]));

                assert!(
                    (least.saturating_sub(HARDLY)..=most.saturating_add(HARDLY)).contains(grey),
                    "{colours:?} at {opacity}: {grey} is not within {least} and {most}"
                );
            }

            assert!(
                contrast_of(&fading) <= busiest + HARDLY,
                "{colours:?} at {opacity}"
            );
        }
    }
}
