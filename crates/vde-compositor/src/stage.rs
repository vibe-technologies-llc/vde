use vde_core::{Point, Rect, Rgba, Scale, Size};
use vde_render::{Glass, Quad, Rimmed, Scene};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stage {
    pub of: String,
    pub scale: Scale,
    pub area: Rect,
}

impl Stage {
    pub fn own(screen: &str, size: Size, scale: Scale) -> Self {
        Self {
            of: screen.to_owned(),
            scale,
            area: Rect {
                size,
                ..Rect::default()
            },
        }
    }

    pub fn repeated(&self, onto: Size) -> Option<Self> {
        let of = self.area.size;
        let fits = |parts: u32, room: i32, length: i32| {
            let fitting = i64::from(parts) * i64::from(room) / i64::from(length.max(1));

            u32::try_from(fitting).unwrap_or(0)
        };
        let parts = self.scale.parts();

        let scale = Scale::from_parts(fits(parts, onto.width, of.width).min(fits(
            parts,
            onto.height,
            of.height,
        )))?;

        let as_large = |length: i32, room: i32| {
            let share = f64::from(scale.parts()) / f64::from(parts);

            ((f64::from(length) * share).round() as i32).min(room)
        };
        let size = Size {
            width: as_large(of.width, onto.width),
            height: as_large(of.height, onto.height),
        };
        let origin = Point {
            x: (onto.width - size.width) / 2,
            y: (onto.height - size.height) / 2,
        };

        Some(Self {
            of: self.of.clone(),
            scale,
            area: Rect { origin, size },
        })
    }

    pub fn placed(&self, area: Rect) -> Rect {
        let Point { x, y } = self.area.origin;

        Rect {
            origin: Point {
                x: area.origin.x.saturating_add(x),
                y: area.origin.y.saturating_add(y),
            },
            ..area
        }
    }

    pub fn seen_through(&self, glass: Glass) -> Glass {
        let Point { x, y } = self.area.origin;
        let share = 1.0 - glass.enlarges.recip();
        let [across, down] = glass.from;

        let within = glass.within.map(|rimmed| {
            let [left, top, width, height] = rimmed.area;

            Rimmed {
                area: [left + x as f32, top + y as f32, width, height],
                ..rimmed
            }
        });

        Glass {
            from: [
                (x as f32).mul_add(share, across),
                (y as f32).mul_add(share, down),
            ],
            within,
            ..glass
        }
    }

    pub fn darken_around(&self, whole: Size, seen_from: Point, scene: &mut Scene) {
        const NOTHING: Rgba = Rgba::opaque(0, 0, 0);

        let Rect { origin, size } = self.area;

        let (right, bottom) = (origin.x + size.width, origin.y + size.height);

        let around = [
            Rect::new(0, 0, origin.x, whole.height),
            Rect::new(right, 0, whole.width - right, whole.height),
            Rect::new(0, 0, whole.width, origin.y),
            Rect::new(0, bottom, whole.width, whole.height - bottom),
        ];

        for area in around.into_iter().filter(|area| !area.is_empty()) {
            scene.quad(Quad {
                area: Rect {
                    origin: Point {
                        x: area.origin.x.saturating_sub(seen_from.x),
                        y: area.origin.y.saturating_sub(seen_from.y),
                    },
                    ..area
                },
                colour: NOTHING,
                corner: 0,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use vde_core::{Rect, Scale, Size};
    use vde_render::{Glass, Rimmed};

    use super::Stage;

    const fn size(width: i32, height: i32) -> Size {
        Size { width, height }
    }

    fn repeated(of: (i32, i32), factor: f64, onto: (i32, i32)) -> Stage {
        Stage::own("eDP-1", size(of.0, of.1), Scale::nearest(factor).unwrap())
            .repeated(size(onto.0, onto.1))
            .unwrap()
    }

    #[test]
    fn a_screen_repeated_on_one_as_large_is_the_same_to_the_pixel() {
        for factor in [1.0, 1.25, 1.5, 1.75] {
            let stage = repeated((1366, 768), factor, (1366, 768));

            assert_eq!(stage.scale, Scale::nearest(factor).unwrap());
            assert_eq!(stage.area, Rect::new(0, 0, 1366, 768));
        }
    }

    #[test]
    fn a_screen_is_repeated_as_large_as_it_fits_and_in_the_middle() {
        for (of, factor, onto, scale, area) in [
            (
                (1920, 1080),
                1.0,
                (3840, 2160),
                2.0,
                Rect::new(0, 0, 3840, 2160),
            ),
            (
                (2880, 1800),
                2.0,
                (1920, 1080),
                1.2,
                Rect::new(96, 0, 1728, 1080),
            ),
            (
                (2560, 1440),
                1.0,
                (1024, 768),
                0.4,
                Rect::new(0, 96, 1024, 576),
            ),
            (
                (1080, 1920),
                1.0,
                (1920, 1080),
                67.0 / 120.0,
                Rect::new(658, 4, 603, 1072),
            ),
        ] {
            let stage = repeated(of, factor, onto);

            assert!((stage.scale.factor() - scale).abs() < 1e-9, "{stage:?}");
            assert_eq!(stage.area, area);
            assert_eq!(stage.of, "eDP-1");
        }
    }

    #[test]
    fn what_lies_under_the_pointer_stays_there_when_a_repeated_screen_is_enlarged() {
        let stage = repeated((2880, 1800), 2.0, (1920, 1080));
        let glass = Glass {
            enlarges: 2.0,
            from: [200.0, 100.0],
            within: Some(Rimmed {
                area: [10.0, 20.0, 30.0, 40.0],
                corner: 0.0,
                line: 1.0,
                colour: [0.0; 3],
            }),
            turns_light_to_dark: false,
        };

        let shifted = stage.seen_through(glass);
        let seen = |glass: Glass, at: f32| glass.from[0] + at / glass.enlarges;

        assert!((seen(shifted, 96.0 + 400.0) - (96.0 + seen(glass, 400.0))).abs() < 1e-3);
        assert!((shifted.from[1] - 100.0).abs() < 1e-3);
        assert_eq!(
            shifted.within.map(|rimmed| rimmed.area),
            Some([106.0, 20.0, 30.0, 40.0])
        );
    }
}
