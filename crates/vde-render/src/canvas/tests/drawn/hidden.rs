use vde_color::{Described, Display, Stored};
use vde_core::{Rect, Rgb, Rgba, Seen, Size};
use vde_vk::Onto;
use vde_widgets::{Shape, Tint};

use crate::{Blurred, Image, Picture, Quad, Renderer, Round, Scene, Sketched};

const SHOWN: Size = Size {
    width: 96,
    height: 64,
};
const TEXELS: Size = Size {
    width: 8,
    height: 8,
};

#[derive(Clone, Copy)]
struct Dice(u32);

impl Dice {
    fn below(&mut self, most: u32) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) % most
    }

    fn share(&mut self) -> f32 {
        self.below(1000) as f32 / 1000.0
    }

    fn window(&mut self) -> Rect {
        const WINDOWS: [Rect; 3] = [
            Rect::new(6, 6, 60, 44),
            Rect::new(34, 18, 56, 40),
            Rect::new(2, 2, 92, 60),
        ];

        WINDOWS[self.below(WINDOWS.len() as u32) as usize]
    }

    fn in_a_corner_of(&mut self, window: Rect) -> Rect {
        let side = 1 + self.below(8) as i32;
        let (across, down) = (self.below(3) as i32, self.below(3) as i32);

        Rect::new(
            if self.below(2) == 0 {
                window.origin.x + across
            } else {
                window.right() - across - side
            },
            if self.below(2) == 0 {
                window.origin.y + down
            } else {
                window.bottom() - down - side
            },
            side,
            side,
        )
    }

    fn flush_with_an_edge_of(&mut self, window: Rect) -> Rect {
        let Rect { origin, size } = window;
        let (long, thick) = (8 + self.below(12) as i32, 1 + self.below(3) as i32);

        let across = origin.x + (size.width - long) / 2;
        let down = origin.y + (size.height - long) / 2;

        match self.below(4) {
            0 => Rect::new(across, origin.y, long, thick),
            1 => Rect::new(across, window.bottom() - thick, long, thick),
            2 => Rect::new(origin.x, down, thick, long),
            _ => Rect::new(window.right() - thick, down, thick, long),
        }
    }

    fn area(&mut self) -> Rect {
        match self.below(6) {
            0 => return self.window(),
            1 => return self.window().inset(self.below(5) as i32),

            2 => {
                let window = self.window();

                return self.in_a_corner_of(window);
            }

            _ => {}
        }

        let is_large = self.below(3) == 0;
        let (least, most) = if is_large { (40, 70) } else { (1, 30) };

        Rect::new(
            self.below(90) as i32 - 8,
            self.below(58) as i32 - 6,
            (least + self.below(most)) as i32,
            (least + self.below(most)) as i32,
        )
    }

    fn colour(&mut self) -> Rgba {
        Rgba {
            red: self.below(256) as u8,
            green: self.below(256) as u8,
            blue: self.below(256) as u8,
            alpha: if self.below(3) == 0 {
                self.below(256) as u8
            } else {
                u8::MAX
            },
        }
    }
}

struct Shown {
    picture: Picture,
    is_opaque: bool,
}

fn made_up(
    renderer: &Renderer,
    dice: &mut Dice,
    has_alpha: bool,
    is_seen_through: bool,
) -> Picture {
    let picture = renderer.picture(TEXELS, has_alpha).unwrap();

    picture
        .fill(TEXELS.width as u32 * 4, |bytes| {
            for pixel in bytes.as_chunks_mut::<4>().0 {
                let alpha = if is_seen_through {
                    dice.below(256) as u8
                } else {
                    u8::MAX
                };

                for channel in &mut pixel[..3] {
                    *channel = dice.below(u32::from(alpha) + 1) as u8;
                }

                pixel[3] = alpha;
            }

            Ok(())
        })
        .unwrap();
    picture
}

fn put_a_blur(scene: &mut Scene, dice: &mut Dice, sequence: Sequence) {
    let around = dice.area();
    let Rect { origin, size } = around;
    let blurred = Blurred {
        area: around,
        around,
        shape: scene.items().len(),
        spread: 1.0 + dice.below(5) as f32,
        grain: dice.below(2) as f32,
        opacity: if dice.below(3) == 0 {
            dice.share()
        } else {
            1.0
        },
    };

    let (wide, tall) = (size.width / 2, size.height / 3);

    let pieces = if dice.below(2) == 0 {
        vec![around]
    } else {
        vec![
            Rect::new(origin.x, origin.y, size.width, tall),
            Rect::new(origin.x, origin.y + tall, wide, size.height - tall),
        ]
    };

    if sequence != Sequence::InPartAndSharp {
        for area in pieces {
            scene.blurred(Blurred { area, ..blurred });
        }
    }
}

#[derive(Clone, Copy)]
struct Thing(Dice);

impl Thing {
    fn is_put_into(mut self, scene: &mut Scene, pictures: &[Shown], sequence: Sequence) {
        let dice = &mut self.0;

        match dice.below(16) {
            0 => scene.within(Some(dice.area())),
            1 => scene.within(None),

            2 => {
                let area = if dice.below(3) == 0 {
                    dice.area()
                } else {
                    dice.window()
                };
                let lifted = if dice.below(4) == 0 {
                    dice.share()
                } else {
                    0.0
                };
                let opacity = if dice.below(4) == 0 {
                    dice.share()
                } else {
                    1.0
                };

                scene.round(Some(Round {
                    window: vde_widgets::Rect::new(
                        area.origin.x as f32 + lifted,
                        area.origin.y as f32 + lifted,
                        area.size.width as f32,
                        area.size.height as f32,
                    ),
                    corner: dice.below(9) as f32,
                    opacity,
                }));
                scene.shadow(dice.below(8) as f32);
            }

            3 => scene.round(None),
            4 => put_a_blur(scene, dice, sequence),
            5..=7 => scene.quad(Quad {
                area: dice.area(),
                colour: dice.colour(),
                corner: if dice.below(4) == 0 {
                    dice.below(8) as u16
                } else {
                    0
                },
            }),

            12..=14 => {
                let window = dice.window();
                let below = if dice.below(2) == 0 {
                    dice.in_a_corner_of(window)
                } else {
                    dice.flush_with_an_edge_of(window)
                };
                let opacity = if dice.below(3) == 0 {
                    dice.share()
                } else {
                    1.0
                };

                scene.round(None);
                scene.quad(Quad {
                    area: below,
                    colour: dice.colour(),
                    corner: 0,
                });
                scene.round(Some(Round {
                    window: vde_widgets::Rect::new(
                        window.origin.x as f32,
                        window.origin.y as f32,
                        window.size.width as f32,
                        window.size.height as f32,
                    ),
                    corner: dice.below(11) as f32,
                    opacity,
                }));
                scene.quad(Quad {
                    area: window,
                    colour: Rgba {
                        alpha: u8::MAX,
                        ..dice.colour()
                    },
                    corner: 0,
                });
                scene.round(None);

                put_a_blur(scene, dice, sequence);
            }

            15 => {
                let bar = dice.area();
                let colour = dice.colour();

                scene.within(Some(bar));
                scene.sketched(Sketched {
                    shapes: vec![Shape::Fill {
                        rect: vde_widgets::Rect::new(
                            0.0,
                            0.0,
                            bar.size.width as f32,
                            bar.size.height as f32,
                        ),
                        tint: Tint::solid(Rgb::new(colour.red, colour.green, colour.blue)),
                        radius: 0.0,
                    }],
                    from: (bar.origin.x as f32, bar.origin.y as f32),
                    scale: 1.0,
                    stretched: (1.0, 1.0),
                });
            }

            _ => {
                let shown = &pictures[dice.below(pictures.len() as u32) as usize];

                scene.image(Image {
                    area: dice.area(),
                    seen: Seen::WHOLE,
                    picture: shown.picture.clone(),
                    opacity: if dice.below(6) == 0 {
                        dice.share()
                    } else {
                        1.0
                    },
                    colours: Described::SRGB,
                    stored: Stored::default(),
                    is_opaque: shown.is_opaque,
                });
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Sequence {
    AnewAndBlurred,
    InPartAndSharp,
    InPartAndBlurred,
}

fn draws_the_same_without_what_is_hidden(sequence: Sequence) -> usize {
    let renderer = Renderer::open_to_draw().unwrap();
    let mut dice = Dice(23);

    let pictures: Vec<Shown> = [(false, false), (true, false), (true, true), (false, false)]
        .map(|(has_alpha, is_seen_through)| Shown {
            picture: made_up(&renderer, &mut dice, has_alpha, is_seen_through),
            is_opaque: !is_seen_through,
        })
        .into();
    let canvas = || {
        renderer
            .canvas_to_read(Onto::plain(SHOWN), &Display::SRGB)
            .unwrap()
    };

    let mut kept = canvas();
    let mut things: Vec<Thing> = Vec::new();
    let mut left_out = 0;

    for round in 0..1200 {
        if round % 20 == 0 {
            things = (0..24)
                .map(|_| {
                    dice.below(2);
                    Thing(dice)
                })
                .collect();
        }

        dice.below(2);

        let at = dice.below(things.len() as u32) as usize;

        match dice.below(4) {
            0 => things.insert(at, Thing(dice)),

            1 if things.len() > 8 => {
                things.remove(at);
            }

            _ => things[at] = Thing(dice),
        }

        let mut whole = Scene::default();

        for thing in &things {
            thing.is_put_into(&mut whole, &pictures, sequence);
        }

        let mut culled = whole.clone();

        culled.leave_out_what_is_hidden(SHOWN);
        left_out += whole.items().len() - culled.items().len();

        let mut anew = canvas();

        if sequence == Sequence::AnewAndBlurred {
            kept = canvas();
        }

        kept.draw_to_read(&culled).unwrap();
        anew.draw_to_read(&whole).unwrap();

        let (found, wanted) = (
            kept.read().unwrap().unwrap().to_vec(),
            anew.read().unwrap().unwrap().to_vec(),
        );

        assert!(found == wanted, "round {round} is not the same: {whole:?}");
    }

    left_out
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn what_is_drawn_without_what_is_hidden_is_what_is_drawn_with_it() {
    let left_out = draws_the_same_without_what_is_hidden(Sequence::AnewAndBlurred);

    assert!(left_out > 400, "{left_out}");
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn what_is_drawn_in_part_without_what_is_hidden_is_what_is_drawn_with_it() {
    let left_out = draws_the_same_without_what_is_hidden(Sequence::InPartAndSharp);

    assert!(left_out > 400, "{left_out}");
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn what_is_blurred_and_drawn_in_part_is_what_is_drawn_whole() {
    let left_out = draws_the_same_without_what_is_hidden(Sequence::InPartAndBlurred);

    assert!(left_out > 400, "{left_out}");
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn a_covered_picture_that_changes_draws_nothing_anew() {
    let renderer = Renderer::open_to_draw().unwrap();
    let mut canvas = renderer
        .canvas_to_read(Onto::plain(SHOWN), &Display::SRGB)
        .unwrap();
    let mut dice = Dice(5);

    let below = made_up(&renderer, &mut dice, false, false);
    let above = made_up(&renderer, &mut dice, false, false);

    let mut shown = |is_left_out: bool| {
        let mut scene = Scene::default();

        for (picture, area) in [
            (&below, Rect::new(20, 20, 30, 20)),
            (&above, Rect::new(10, 10, 60, 40)),
        ] {
            scene.image(Image {
                area,
                seen: Seen::WHOLE,
                picture: picture.clone(),
                opacity: 1.0,
                colours: Described::SRGB,
                stored: Stored::default(),
                is_opaque: true,
            });
        }

        if is_left_out {
            scene.leave_out_what_is_hidden(SHOWN);
        }

        canvas.draw_to_read(&scene).unwrap();

        let changed = canvas.changed().to_vec();

        below
            .fill(TEXELS.width as u32 * 4, |bytes| {
                bytes.fill(u8::MAX);
                Ok(())
            })
            .unwrap();
        changed
    };

    shown(true);

    assert_eq!(shown(true), []);
    assert_ne!(shown(false), []);
    assert_ne!(shown(false), []);
}

#[test]
#[ignore = "draws on a graphics card"]
fn a_shadow_lies_beside_a_card_that_is_seen_through_and_never_under_it() {
    const SIZE: Size = Size {
        width: 60,
        height: 40,
    };

    let renderer = Renderer::open_to_draw().unwrap();
    let card = vde_widgets::Rect::new(10.0, 10.0, 40.0, 20.0);
    let fill = |rect, grey, opacity| vde_widgets::Shape::Fill {
        rect,
        tint: vde_widgets::Tint::solid(vde_core::Rgb::new(grey, grey, grey)).faded(opacity),
        radius: 0.0,
    };
    let shadow = vde_widgets::Shape::Shadow {
        rect: card.inset(4.0).moved(0.0, 3.0),
        reach: 9.0,
        tint: vde_widgets::Tint::solid(vde_core::Rgb::new(0, 0, 0)),
    };
    let drawn = |shapes: Vec<vde_widgets::Shape>| {
        let mut canvas = renderer
            .canvas_to_read(Onto::plain(SIZE), &Display::SRGB)
            .unwrap();
        let mut scene = Scene::default();

        scene.sketched(Sketched {
            shapes,
            from: (0.0, 0.0),
            scale: 1.0,
            stretched: (1.0, 1.0),
        });
        canvas.draw_to_read(&scene).unwrap();
        canvas.read().unwrap().unwrap().to_vec()
    };

    let ground = fill(vde_widgets::Rect::new(0.0, 0.0, 60.0, 40.0), 200, 1.0);
    let glass = fill(card, 60, 0.5);

    let bare = drawn(vec![ground.clone(), glass.clone()]);
    let shaded = drawn(vec![ground, shadow, glass]);

    let at = |pixels: &[u8], x: usize, y: usize| {
        <[u8; 4]>::try_from(&pixels[(y * SIZE.width as usize + x) * 4..][..4]).unwrap()
    };

    for (x, y) in [(11, 11), (30, 11), (30, 20), (48, 28)] {
        assert_eq!(at(&shaded, x, y), at(&bare, x, y), "{x} {y}");
    }

    assert_ne!(at(&shaded, 30, 32), at(&bare, 30, 32));
}
