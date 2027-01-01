use std::os::fd::{AsFd, OwnedFd};

use vde_color::Display;
use vde_core::{DmaBuf, Rect, Size};
use vde_render::{Canvas, Depth, Half, Onto, Renderer, Scene, is_drawn_once};
use vde_wayland::{Brightness, Buffer, LINEAR_LIGHT, Window};

use crate::error::{Error, Result};

const HEEDS_NO_FENCE_OF_A_MEMORY: &str = "NVIDIA";

struct Sheet {
    half: Half,
    is_free: bool,
    memory: OwnedFd,
    buffer: Buffer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    Plain,
    InLight(Brightness),
}

pub struct Sheets {
    pub size: Size,
    pub asked: Asked,
    sheets: [Sheet; 2],
    canvas: Canvas,
    is_handed_over_undrawn: bool,
}

impl Sheets {
    pub fn format_for(wire: &Window) -> Result<u32> {
        [DmaBuf::ARGB8888, DmaBuf::XRGB8888]
            .into_iter()
            .find(|format| !wire.layouts(*format).is_empty())
            .ok_or(Error::NoPictures)
    }

    pub fn new(
        renderer: &Renderer,
        wire: &mut Window,
        size: Size,
        format: u32,
        asked: Asked,
    ) -> Result<Self> {
        let in_half_floats = match asked {
            Asked::Plain => None,
            Asked::InLight(_) => in_half_floats(format)
                .and_then(|format| Self::made(renderer, wire, size, format, asked).ok()),
        };
        let made = match in_half_floats {
            Some(made) => made,
            None => Self::made(renderer, wire, size, format, Asked::Plain)?,
        };

        Ok(Self { asked, ..made })
    }

    fn made(
        renderer: &Renderer,
        wire: &mut Window,
        size: Size,
        format: u32,
        asked: Asked,
    ) -> Result<Self> {
        let depth = asked.depth();
        let taken = wire.layouts(format);
        let mut common = renderer.modifiers_in(size, depth)?;

        common.retain(|modifier| taken.contains(modifier));

        if common.is_empty() {
            return Err(Error::NoCommonLayout);
        }

        let onto = Onto {
            depth,
            ..Onto::plain(size)
        };
        let canvas = renderer.canvas_onto(onto, &common, &asked.display())?;
        let mut sheet = |half| {
            let drawn = DmaBuf {
                format,
                ..canvas.exported(half)?
            };
            let buffer = wire.buffer(&drawn).ok_or(Error::NoPictures)?;

            Ok::<_, Error>(Sheet {
                half,
                is_free: true,
                memory: drawn.memory,
                buffer: match asked {
                    Asked::InLight(light) => buffer.in_linear_light(light),
                    Asked::Plain => buffer,
                },
            })
        };

        Ok(Self {
            size,
            asked,
            sheets: [sheet(Half::First)?, sheet(Half::Second)?],
            canvas,
            is_handed_over_undrawn: renderer.adapter().driver != HEEDS_NO_FENCE_OF_A_MEMORY,
        })
    }

    pub fn has_a_free_one(&self) -> bool {
        self.sheets.iter().any(|sheet| sheet.is_free)
    }

    pub fn are_all_free(&self) -> bool {
        self.sheets.iter().all(|sheet| sheet.is_free)
    }

    pub fn draw(&mut self, scene: &Scene) -> Result<Option<(usize, Option<OwnedFd>)>> {
        let Some(at) = self.sheets.iter().position(|sheet| sheet.is_free) else {
            return Ok(None);
        };
        let done = self.canvas.draw(scene, self.sheets[at].half)?;

        let sheet = &mut self.sheets[at];

        sheet.is_free = false;

        let left = done.filter(|done| {
            !self.is_handed_over_undrawn || !is_drawn_once(sheet.memory.as_fd(), done)
        });

        Ok(Some((at, left)))
    }

    pub fn changed(&self) -> &[Rect] {
        self.canvas.changed()
    }

    pub fn buffer(&self, at: usize) -> &Buffer {
        &self.sheets[at].buffer
    }

    pub fn was_freed(&mut self, number: u64) {
        for sheet in &mut self.sheets {
            sheet.is_free |= sheet.buffer.number == number;
        }
    }
}

impl Asked {
    const fn depth(self) -> Depth {
        match self {
            Self::Plain => Depth::Eight,
            Self::InLight(_) => Depth::Half,
        }
    }

    fn display(self) -> Display {
        match self {
            Self::Plain => Display::SRGB,
            Self::InLight(light) => Display::linear_up_to(LINEAR_LIGHT, light.times_white()),
        }
    }
}

const fn in_half_floats(format: u32) -> Option<u32> {
    match format {
        DmaBuf::ARGB8888 => Some(DmaBuf::ABGR16161616F),
        DmaBuf::XRGB8888 => Some(DmaBuf::XBGR16161616F),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{DmaBuf, in_half_floats};

    #[test]
    fn half_floats_are_see_through_or_not_as_the_window_was() {
        assert_eq!(
            in_half_floats(DmaBuf::ARGB8888),
            Some(DmaBuf::ABGR16161616F)
        );
        assert_eq!(
            in_half_floats(DmaBuf::XRGB8888),
            Some(DmaBuf::XBGR16161616F)
        );
        assert_eq!(in_half_floats(DmaBuf::ABGR16161616F), None);
    }

    mod drawn {
        use std::collections::HashSet;

        use vde_color::{Colours, Primaries, RollOff, Signal, Transfer};
        use vde_core::{Bytes, Deep, Lit, Picture, Pixels, Rgb, Size};
        use vde_render::{Framed, Onto, Renderer, Scene, Sketched};
        use vde_wayland::Brightness;
        use vde_widgets::{Rect, Shape, Size as Written, Tint};

        use super::super::Asked;

        const WINDOW: Size = Size {
            width: 128,
            height: 96,
        };
        const SIDE: i32 = 16;
        const WIDE_AT: (i32, i32) = (24, 24);
        const P3_RED: [u8; 4] = [0, 0, 255, 255];
        const P3_ORANGE: [u8; 4] = [50, 100, 200, 255];
        const ORANGE_CLIPPED: [u8; 4] = [36, 93, 214, 255];

        fn picture_of(halves: [[u8; 4]; 2], colours: Option<Colours>) -> Picture {
            let bytes: Vec<u8> = (0..SIDE * SIDE)
                .flat_map(|at| halves[usize::from(at % SIDE >= SIDE / 2)])
                .collect();
            let size = Size {
                width: SIDE,
                height: SIDE,
            };

            let pixels = Pixels {
                size,
                bytes: Bytes::from(bytes),
            };

            Picture::written_in(pixels, colours)
        }

        fn scene() -> Scene {
            let side = SIDE as f32;
            let in_display_p3 = Colours {
                primaries: Primaries::DISPLAY_P3,
                signal: Signal::Srgb,
            };
            let fill = |rect, colour, radius| Shape::Fill {
                rect,
                tint: Tint::solid(colour),
                radius,
            };
            let shown = |x: f32, y: f32, picture| Shape::Picture {
                rect: Rect::new(x, y, side, side),
                picture,
                opacity: 1.0,
            };

            let mut scene = Scene::default();

            scene.framed = Some(Framed {
                window: Rect::new(8.0, 8.0, 112.0, 80.0),
                corner: 10.0,
                shadow: 8.0,
            });
            scene.sketched(Sketched {
                shapes: vec![
                    fill(
                        Rect::new(8.0, 8.0, 112.0, 80.0),
                        Rgb::new(0x16, 0x18, 0x1d),
                        0.0,
                    ),
                    fill(
                        Rect::new(56.0, 16.0, 56.0, 24.0),
                        Rgb::new(0x7a, 0xa2, 0xf7),
                        8.0,
                    ),
                    Shape::Text {
                        x: 56.0,
                        y: 48.0,
                        text: "Photographs".to_owned(),
                        size: Written::Large,
                        tint: Tint::solid(Rgb::new(0xff, 0xff, 0xff)),
                        behind: Rgb::new(0x16, 0x18, 0x1d),
                        is_bold: false,
                    },
                    shown(
                        24.0,
                        56.0,
                        picture_of([[0, 255, 0, 255], [30, 60, 90, 255]], None),
                    ),
                    shown(
                        WIDE_AT.0 as f32,
                        WIDE_AT.1 as f32,
                        picture_of([P3_RED, P3_ORANGE], Some(in_display_p3)),
                    ),
                ],
                from: (0.0, 0.0),
                scale: 1.0,
                stretched: (1.0, 1.0),
            });
            scene
        }

        fn read_back(renderer: &Renderer, asked: Asked) -> Vec<u8> {
            read_back_the(&scene(), renderer, asked)
        }

        fn read_back_the(scene: &Scene, renderer: &Renderer, asked: Asked) -> Vec<u8> {
            let onto = Onto {
                depth: asked.depth(),
                ..Onto::plain(WINDOW)
            };
            let mut canvas = renderer.canvas_to_read(onto, &asked.display()).unwrap();

            canvas.draw_to_read(scene).unwrap();
            canvas.read().unwrap().unwrap().to_vec()
        }

        fn from_half(bits: u16) -> f64 {
            let sign = if bits >> 15 == 0 { 1.0 } else { -1.0 };
            let exponent = i32::from(bits >> 10 & 0x1f);
            let fraction = f64::from(bits & 0x3ff) / 1024.0;

            match exponent {
                0 => sign * fraction * 2.0_f64.powi(-14),
                _ => sign * (1.0 + fraction) * 2.0_f64.powi(exponent - 15),
            }
        }

        fn light_at(half: &[u8], x: i32, y: i32) -> [f64; 4] {
            let at = ((y * WINDOW.width + x) * 8) as usize;

            [0, 2, 4, 6]
                .map(|part| from_half(u16::from_le_bytes([half[at + part], half[at + part + 1]])))
        }

        fn eight_at(eight: &[u8], x: i32, y: i32) -> [u8; 4] {
            let at = ((y * WINDOW.width + x) * 4) as usize;

            eight[at..at + 4].try_into().unwrap()
        }

        fn is_hardly_other(found: f64, wanted: f64) -> bool {
            const LEFT_BY_HALF_FLOATS: f64 = 2e-4;

            let light = |level: f64| Transfer::REFERENCE.decoded(level / 255.0);

            (found - wanted).abs() <= 1.0
                || (light(found) - light(wanted)).abs() <= LEFT_BY_HALF_FLOATS
        }

        fn as_srgb_shows([red, green, blue, alpha]: [f64; 4]) -> [f64; 4] {
            if alpha <= 0.0 {
                return [0.0; 4];
            }

            let into_srgb = Primaries::BT2020.conversion_to(&Primaries::BT709).unwrap();
            let [red, green, blue] = into_srgb
                .applied_to([red / alpha, green / alpha, blue / alpha])
                .map(|light| Transfer::REFERENCE.encoded(light.clamp(0.0, 1.0)) * alpha * 255.0);

            [blue, green, red, alpha * 255.0]
        }

        fn deep_scene(
            picture: Size,
            shown: Rect,
            deep: Deep,
            codes_at: impl Fn(i32, i32) -> [u16; 3],
        ) -> Scene {
            let bytes: Vec<u8> = (0..picture.height)
                .flat_map(|y| (0..picture.width).map(move |x| (x, y)))
                .flat_map(|(x, y)| Deep::pixel_of(codes_at(x, y)))
                .collect();
            let pixels = Pixels {
                size: picture,
                bytes: Bytes::from(bytes),
            };

            let mut scene = Scene::default();

            scene.sketched(Sketched {
                shapes: vec![Shape::Picture {
                    rect: shown,
                    picture: Picture::written_in(pixels, vde_core::Written::InTenBits(deep)),
                    opacity: 1.0,
                }],
                from: (0.0, 0.0),
                scale: 1.0,
                stretched: (1.0, 1.0),
            });
            scene
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn patches_in_pq_are_light_with_white_at_one_and_rolled_off_to_what_a_screen_shows() {
            const PATCHES: [f64; 3] = [100.0, 203.0, 1000.0];
            const MOST: f64 = 1000.0 / 203.0;
            const A_SMALL_STEP: f64 = 0.01;

            let renderer = Renderer::open_to_draw().unwrap();
            let pq = Transfer::Pq { white_nits: 203.0 };
            let side = 32;
            let deep = Deep {
                colours: Colours {
                    primaries: Primaries::BT2020,
                    signal: Signal::Pq,
                },
                most_light: MOST,
            };
            let whole = Rect::new(0.0, 0.0, 96.0, 32.0);
            let as_large = Size {
                width: 3 * side,
                height: side,
            };
            let twice_as_large = Size {
                width: 6 * side,
                height: 2 * side,
            };

            for size in [as_large, twice_as_large] {
                let scene = deep_scene(size, whole, deep, |x, _| {
                    let nits = PATCHES[(3 * x / size.width) as usize];

                    [(pq.encoded(nits / 203.0) * 1023.0).round() as u16; 3]
                });
                let eight = read_back_the(&scene, &renderer, Asked::Plain);

                for screen in [
                    Brightness::of_a_screen(1200, 203),
                    Brightness::of_a_screen(600, 203),
                    Brightness::UP_TO_WHITE,
                ] {
                    let half = read_back_the(&scene, &renderer, Asked::InLight(screen));
                    let rolls = RollOff::between(MOST, screen.times_white());

                    for (patch, nits) in (0..).zip(PATCHES) {
                        let light = nits / 203.0;
                        let wanted = rolls.map_or(light, |rolls| rolls.rolled(light));

                        let found = light_at(&half, patch * side + side / 2, side / 2);

                        for channel in &found[..3] {
                            assert!(
                                (channel / wanted - 1.0).abs() < A_SMALL_STEP,
                                "{nits} nits on {screen:?}: {channel} is not {wanted}"
                            );
                        }

                        assert!((found[3] - 1.0).abs() < 1e-9);
                    }
                }

                let rolls = RollOff::between(MOST, 1.0).unwrap();

                for (patch, nits) in (0..).zip(PATCHES) {
                    let shade = Transfer::REFERENCE.encoded(rolls.rolled(nits / 203.0)) * 255.0;

                    let found = eight_at(&eight, patch * side + side / 2, side / 2);

                    for channel in &found[..3] {
                        assert!(
                            (f64::from(*channel) - shade).abs() <= 1.5,
                            "{nits}: {found:?}"
                        );
                    }
                }
            }
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn a_gradient_of_ten_bits_keeps_more_than_the_levels_of_eight_into_the_sheet() {
            let renderer = Renderer::open_to_draw().unwrap();
            let deep = Deep {
                colours: Colours {
                    primaries: Primaries::BT709,
                    signal: Signal::REFERENCE,
                },
                most_light: 1.0,
            };
            let rows = 8;
            let size = Size {
                width: WINDOW.width,
                height: rows,
            };
            let whole = Rect::new(0.0, 0.0, size.width as f32, size.height as f32);

            let scene = deep_scene(size, whole, deep, |x, y| [(y * size.width + x) as u16; 3]);

            let half = read_back_the(&scene, &renderer, Asked::InLight(Brightness::UP_TO_WHITE));
            let levels: HashSet<u64> = (0..rows)
                .flat_map(|y| (0..size.width).map(move |x| (x, y)))
                .map(|(x, y)| light_at(&half, x, y)[1].to_bits())
                .collect();

            assert!(levels.len() > 1000, "{}", levels.len());
        }

        const SQUARE: i32 = 8;
        const GROUNDS: [u8; 2] = [40, 170];

        fn ground_at(x: i32, y: i32) -> u8 {
            GROUNDS[usize::from((x / SQUARE + y / SQUARE) % 2 == 1)]
        }

        fn over_squares(lit: Lit, light_at: impl Fn(i32, i32) -> [f32; 4]) -> Scene {
            let whole = Rect::new(0.0, 0.0, WINDOW.width as f32, WINDOW.height as f32);
            let places = || (0..WINDOW.height).flat_map(|y| (0..WINDOW.width).map(move |x| (x, y)));
            let shown = |bytes: Vec<u8>, written| Shape::Picture {
                rect: whole,
                picture: Picture::written_in(
                    Pixels {
                        size: WINDOW,
                        bytes: Bytes::from(bytes),
                    },
                    written,
                ),
                opacity: 1.0,
            };

            let squares = places()
                .flat_map(|(x, y)| {
                    let shade = ground_at(x, y);

                    [shade, shade, shade, 255]
                })
                .collect();
            let above = places()
                .flat_map(|(x, y)| Lit::pixel_of(light_at(x, y)))
                .collect();
            let mut scene = Scene::default();

            scene.sketched(Sketched {
                shapes: vec![
                    shown(squares, vde_core::Written::default()),
                    shown(above, vde_core::Written::InHalfFloats(lit)),
                ],
                from: (0.0, 0.0),
                scale: 1.0,
                stretched: (1.0, 1.0),
            });
            scene
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn a_see_through_gradient_in_half_floats_keeps_its_levels_and_is_mixed_with_the_squares_below()
         {
            const ALPHA: f32 = 0.5;

            let renderer = Renderer::open_to_draw().unwrap();
            let count = WINDOW.width * WINDOW.height;
            let light_of = |x: i32, y: i32| (y * WINDOW.width + x) as f32 / count as f32;
            let scene = over_squares(
                Lit {
                    primaries: Primaries::BT709,
                    most_light: 1.0,
                },
                |x, y| {
                    let light = light_of(x, y) * ALPHA;

                    [light, light, light, ALPHA]
                },
            );

            let half = read_back_the(&scene, &renderer, Asked::InLight(Brightness::UP_TO_WHITE));
            let eight = read_back_the(&scene, &renderer, Asked::Plain);

            let mut levels = [HashSet::new(), HashSet::new()];

            for (x, y) in (0..WINDOW.height).flat_map(|y| (0..WINDOW.width).map(move |x| (x, y))) {
                let ground = ground_at(x, y);
                let below = Transfer::REFERENCE.decoded(f64::from(ground) / 255.0);
                let wanted = f64::from(light_of(x, y) * ALPHA) + below * f64::from(1.0 - ALPHA);
                let [red, green, blue, alpha] = light_at(&half, x, y);

                let shade = Transfer::REFERENCE.encoded(wanted) * 255.0;
                let drawn = eight_at(&eight, x, y);

                assert!((alpha - 1.0).abs() < 1e-3);

                for channel in [red, green, blue] {
                    assert!(
                        (channel - wanted).abs() <= wanted * 3e-3,
                        "at {x} {y}: {channel} is not {wanted}"
                    );
                }

                for channel in &drawn[..3] {
                    assert!(
                        (f64::from(*channel) - shade).abs() <= 1.5,
                        "at {x} {y}: {drawn:?} is not {shade}"
                    );
                }

                levels[usize::from(ground == GROUNDS[1])].insert(green.to_bits());
            }

            for levels in levels {
                assert!(levels.len() > 800, "{}", levels.len());
            }
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn a_see_through_light_past_white_is_rolled_off_alone_and_then_mixed_with_what_is_below() {
            const ALPHA: f64 = 0.25;
            const LIGHT: f64 = 4.0;

            let renderer = Renderer::open_to_draw().unwrap();
            let scene = over_squares(
                Lit {
                    primaries: Primaries::BT2020,
                    most_light: LIGHT,
                },
                |_, _| {
                    let light = (LIGHT * ALPHA) as f32;

                    [light, light, light, ALPHA as f32]
                },
            );

            for screen in [
                Brightness::of_a_screen(1200, 203),
                Brightness::of_a_screen(600, 203),
                Brightness::UP_TO_WHITE,
            ] {
                let half = read_back_the(&scene, &renderer, Asked::InLight(screen));
                let rolled = RollOff::between(LIGHT, screen.times_white())
                    .map_or(LIGHT, |rolls| rolls.rolled(LIGHT));

                for (x, y) in [(3, 3), (11, 3), (60, 41), (68, 41)] {
                    let below = Transfer::REFERENCE.decoded(f64::from(ground_at(x, y)) / 255.0);
                    let wanted = rolled * ALPHA + below * (1.0 - ALPHA);

                    for channel in &light_at(&half, x, y)[..3] {
                        assert!(
                            (channel / wanted - 1.0).abs() < 0.01,
                            "on {screen:?} at {x} {y}: {channel} is not {wanted}"
                        );
                    }
                }
            }
        }

        #[test]
        #[ignore = "needs a Vulkan driver"]
        fn in_half_floats_a_wide_colour_is_itself_and_the_rest_of_the_window_as_in_eight_bits() {
            let renderer = Renderer::open_to_draw().unwrap();

            let half = read_back(&renderer, Asked::InLight(Brightness::UP_TO_WHITE));
            let eight = read_back(&renderer, Asked::Plain);

            let (left, top) = WIDE_AT;
            let into_p3 = Primaries::BT2020
                .conversion_to(&Primaries::DISPLAY_P3)
                .unwrap();

            let [red, green, blue, alpha] = light_at(&half, left + 4, top + 8);

            let in_p3 = into_p3.applied_to([red, green, blue]);

            assert!((alpha - 1.0).abs() < 0.005);
            assert!(
                (in_p3[0] - 1.0).abs() < 0.005 && in_p3[1].abs() < 0.005 && in_p3[2].abs() < 0.005,
                "{in_p3:?}"
            );
            assert_eq!(eight_at(&eight, left + 4, top + 8), P3_RED);
            assert!(
                eight_at(&eight, left + 12, top + 8)
                    .into_iter()
                    .zip(ORANGE_CLIPPED)
                    .all(|(drawn, clipped)| drawn.abs_diff(clipped) <= 1),
                "{:?}",
                eight_at(&eight, left + 12, top + 8)
            );

            let mut see_through = 0;

            for y in 0..WINDOW.height {
                for x in 0..WINDOW.width {
                    let is_wide =
                        (left..left + SIDE).contains(&x) && (top..top + SIDE).contains(&y);

                    if is_wide {
                        continue;
                    }

                    let wanted = eight_at(&eight, x, y);
                    let found = as_srgb_shows(light_at(&half, x, y));

                    see_through += u32::from(wanted[3] > 0 && wanted[3] < 255);

                    assert!(
                        found
                            .into_iter()
                            .zip(wanted)
                            .all(|(found, wanted)| is_hardly_other(found, f64::from(wanted))),
                        "at {x} {y}: {found:?} for {wanted:?}"
                    );
                }
            }

            assert!(see_through > 100, "{see_through}");
        }
    }
}
