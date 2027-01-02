use std::sync::Arc;

use vde_color::Display;
use vde_core::{Columns, Rgb, Size};
use vde_text::Writing;
use vde_vk::Onto;
use vde_widgets::{Icon, Rect, RowFont, SetLine, Shape, Size as Written, Tint};

use crate::{Canvas, Renderer, Scene, Sketched};

const ROOM: Size = Size {
    width: 240,
    height: 160,
};
const TEXTS: [&str; 6] = [
    "Plain words, and more",
    "Ünïcode Å̊̊ stacked",
    "שלום and مرحبا",
    "😀 between 👩‍👩‍👧 words",
    "0123 fi ffl →",
    "",
];

#[derive(Clone, Copy)]
struct Looks {
    at: (f32, f32),
    size: Written,
    is_bold: bool,
    colour: Rgb,
    opacity: f32,
    behind: Rgb,
    scale: f32,
    stretched: (f32, f32),
    clip: Option<Rect>,
}

const USUAL: Looks = Looks {
    at: (4.0, 3.0),
    size: Written::Plain,
    is_bold: false,
    colour: Rgb::new(230, 220, 210),
    opacity: 1.0,
    behind: Rgb::new(20, 20, 30),
    scale: 1.0,
    stretched: (1.0, 1.0),
    clip: None,
};

fn scene(looks: Looks) -> Scene {
    let Looks {
        at: (x, y),
        size,
        is_bold,
        colour,
        opacity,
        behind,
        scale,
        stretched,
        clip,
    } = looks;

    let tint = Tint::solid(colour).faded(opacity);
    let ground = Shape::Fill {
        rect: Rect::new(0.0, 0.0, ROOM.width as f32, ROOM.height as f32),
        tint: Tint::solid(behind),
        radius: 0.0,
    };

    let texts = TEXTS.iter().enumerate().map(|(nth, text)| Shape::Text {
        x,
        y: y + 20.0 * nth as f32,
        text: (*text).to_owned(),
        size,
        tint,
        behind,
        is_bold,
    });
    let line = Shape::Line {
        rect: Rect::new(x, y + 122.0, 200.0, 20.0),
        line: SetLine {
            text: Arc::from("let\tset = 😀; // é"),
            font: RowFont::Cells(1.0),
            columns: Columns {
                width: 9.0,
                tab: 4,
                are_kept: true,
                is_leftward: false,
            },
            colour,
            inks: vec![(0..3, Rgb::new(200, 60, 90)), (8..9, colour)],
            is_bold,
        },
        behind,
        opacity,
    };
    let icon = Shape::Icon {
        rect: Rect::new(x + 200.0, y + 100.0, 16.0 * scale, 16.0 * scale),
        icon: Icon::Settings,
        tint,
        behind,
    };

    let shapes = [ground, Shape::ClipTo(clip)]
        .into_iter()
        .chain(texts)
        .chain([line, icon])
        .collect();
    let mut scene = Scene::default();

    scene.sketched(Sketched {
        shapes,
        from: (0.0, 0.0),
        scale,
        stretched,
    });
    scene
}

fn canvas(renderer: &Renderer) -> Canvas {
    renderer
        .canvas_to_read(Onto::plain(ROOM), &Display::SRGB)
        .unwrap()
}

fn drawn(canvas: &mut Canvas, scene: &Scene) -> Vec<u8> {
    canvas.draw_to_read(scene).unwrap();
    canvas.read().unwrap().unwrap().to_vec()
}

#[test]
#[ignore = "needs a GPU"]
fn a_text_that_was_kept_is_drawn_as_one_that_is_drawn_for_the_first_time() {
    let renderer = Renderer::open_to_draw().unwrap();
    let mut kept = canvas(&renderer);

    let looks = [
        USUAL,
        USUAL,
        Looks {
            at: (4.0, 11.0),
            ..USUAL
        },
        Looks {
            at: (4.0, -37.0),
            ..USUAL
        },
        Looks {
            at: (7.0, 3.0),
            ..USUAL
        },
        Looks {
            at: (-13.4, 3.6),
            ..USUAL
        },
        Looks {
            is_bold: true,
            ..USUAL
        },
        Looks {
            size: Written::Small,
            ..USUAL
        },
        Looks {
            size: Written::Fixed,
            ..USUAL
        },
        Looks {
            scale: 1.25,
            ..USUAL
        },
        Looks {
            colour: Rgb::new(90, 200, 90),
            ..USUAL
        },
        Looks {
            opacity: 0.4,
            ..USUAL
        },
        Looks {
            behind: Rgb::new(250, 250, 240),
            colour: Rgb::new(10, 10, 10),
            ..USUAL
        },
        Looks {
            clip: Some(Rect::new(10.0, 30.0, 90.0, 25.0)),
            ..USUAL
        },
        Looks {
            clip: Some(Rect::new(500.0, 30.0, 90.0, 25.0)),
            ..USUAL
        },
        Looks {
            stretched: (0.7, 0.9),
            ..USUAL
        },
        Looks {
            size: Written::Huge,
            scale: 4.0,
            ..USUAL
        },
        USUAL,
    ];

    for (nth, looks) in looks.into_iter().enumerate() {
        let scene = scene(looks);

        let first = drawn(&mut canvas(&Renderer::open_to_draw().unwrap()), &scene);

        assert!(
            drawn(&mut kept, &scene) == first,
            "the picture {nth} differs"
        );
    }
}

#[test]
#[ignore = "needs a GPU"]
fn nothing_kept_outlives_the_font_it_was_written_in() {
    let larger = Writing {
        share: 1.5,
        fixed_share: 1.5,
        ..Writing::default()
    };
    let renderer = Renderer::open_to_draw().unwrap();
    let mut kept = canvas(&renderer);
    let scene = scene(USUAL);

    let usual = drawn(&mut kept, &scene);

    renderer.letters().write_with(&larger);

    let anew = Renderer::open_to_draw().unwrap();

    anew.letters().write_with(&larger);

    let first = drawn(&mut canvas(&anew), &scene);

    assert!(first != usual);
    assert!(drawn(&mut kept, &scene) == first);

    renderer.letters().write_with(&Writing::default());

    assert!(drawn(&mut kept, &scene) == usual);
}

#[test]
#[ignore = "needs a GPU"]
fn a_text_that_only_moves_down_or_is_coloured_anew_is_not_set_again() {
    let renderer = Renderer::open_to_draw().unwrap();
    let mut canvas = canvas(&renderer);
    let set = || renderer.letters().lines.borrow().times_set();
    let plain = |looks| {
        let mut scene = Scene::default();

        scene.sketched(Sketched {
            shapes: vec![Shape::Text {
                x: 4.0,
                y: looks,
                text: TEXTS[0].to_owned(),
                size: Written::Plain,
                tint: Tint::solid(Rgb::new(looks as u8, 9, 9)),
                behind: Rgb::new(looks as u8, 0, 0),
                is_bold: false,
            }],
            from: (0.0, 0.0),
            scale: 1.0,
            stretched: (1.0, 1.0),
        });
        scene
    };

    drawn(&mut canvas, &plain(0.0));

    assert_eq!(set(), 1);

    for down in 1..100 {
        drawn(&mut canvas, &plain(down as f32));
    }

    assert_eq!(set(), 1);
}
