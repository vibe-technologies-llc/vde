use std::{collections::HashMap, env, fs, time::Duration};

use vde_color::{Described, Stored};
use vde_core::{Point, Rect, Scale, Seen, Size};
use vde_protocol::names_of_a_pointer;
use vde_render::{Picture, Renderer};
use xcursor::{
    CursorTheme,
    parser::{Image, parse_xcursor},
};

use crate::{
    arrow,
    error::Result,
    ring::{Pixels, ringed},
    shell::{Shaken, Shape},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pointers {
    pub name: String,
    pub size: u32,
}

#[derive(Clone)]
pub struct Shaped {
    pub number: u64,
    pub picture: Picture,
    pub tip: Point,
    pub size: Size,
    pub seen: Seen,
    pub colours: Described,
    pub stored: Stored,
}

struct Step {
    image: Image,
    drawn: Option<Shaped>,
}

enum Kept {
    Still(Box<Shaped>),
    Moving(Vec<Step>),
}

pub struct Shapes {
    theme: Pointers,
    found: CursorTheme,
    scale: Scale,
    kept: HashMap<Shape, Kept>,
    enlarged: HashMap<Shape, Kept>,
    ringed: HashMap<(Shape, u32), Shaped>,
    last_number: u64,
    changes_at: Option<Duration>,
}

impl Pointers {
    pub fn wished_for(name: String, size: Option<u32>) -> Self {
        const USUAL_SIZE: u32 = 24;
        const LARGEST: u32 = 256;

        Self {
            name,
            size: size
                .or_else(|| env::var("XCURSOR_SIZE").ok()?.parse().ok())
                .unwrap_or(USUAL_SIZE)
                .clamp(8, LARGEST),
        }
    }
}

impl Shaped {
    #[must_use]
    pub fn larger_by(self, times: f64) -> Self {
        let grown = |length: i32| (f64::from(length) * times).round() as i32;

        Self {
            tip: Point {
                x: grown(self.tip.x),
                y: grown(self.tip.y),
            },
            size: Size {
                width: grown(self.size.width).max(1),
                height: grown(self.size.height).max(1),
            },
            ..self
        }
    }
}

impl Shapes {
    pub fn of(theme: &Pointers, scale: Scale) -> Self {
        Self {
            found: CursorTheme::load(&theme.name),
            theme: theme.clone(),
            scale,
            kept: HashMap::new(),
            enlarged: HashMap::new(),
            ringed: HashMap::new(),
            last_number: u64::MAX,
            changes_at: None,
        }
    }

    pub fn heed(&mut self, theme: &Pointers, scale: Scale) {
        if self.theme != *theme || self.scale != scale {
            *self = Self {
                last_number: self.last_number,
                ..Self::of(theme, scale)
            };
        }
    }

    pub fn are_scaled(&mut self, scale: Scale) {
        let theme = self.theme.clone();

        self.heed(&theme, scale);
    }

    pub fn forget_what_is_drawn(&mut self) {
        self.kept.clear();
        self.enlarged.clear();
        self.ringed.clear();
    }

    pub const fn changes_at(&self) -> Option<Duration> {
        self.changes_at
    }

    pub fn has_changed(&mut self, now: Duration) -> bool {
        self.changes_at.take_if(|at| *at <= now).is_some()
    }

    pub fn rests(&mut self) {
        self.changes_at = None;
    }

    pub fn shaped(
        &mut self,
        shape: Shape,
        larger_by: f64,
        now: Duration,
        renderer: &Renderer,
    ) -> Result<Shaped> {
        let usual = self.scale.to_physical(self.theme.size as i32).max(1);

        self.ringed.clear();

        if larger_by <= 1.0 {
            self.enlarged.clear();
            return self.shaped_at(shape, (usual, false), now, renderer);
        }

        let largest = (f64::from(usual) * Shaken::LARGEST).round() as i32;
        let shaped = self.shaped_at(shape, (largest, true), now, renderer)?;

        Ok(shaped.larger_by(larger_by / Shaken::LARGEST))
    }

    pub fn ringed(&mut self, shape: Shape, share: f32, renderer: &Renderer) -> Result<Shaped> {
        const STEPS: f32 = 36.0;

        let step = (share.clamp(0.0, 1.0) * STEPS).round();
        let key = (shape, step as u32);

        if let Some(known) = self.ringed.get(&key) {
            return Ok(known.clone());
        }

        let usual = self.scale.to_physical(self.theme.size as i32).max(1);
        let pointer = self
            .images(shape, usual)
            .into_iter()
            .next()
            .map(|image| Pixels {
                size: Size {
                    width: image.width as i32,
                    height: image.height as i32,
                },
                tip: Point {
                    x: image.xhot as i32,
                    y: image.yhot as i32,
                },
                bytes: image.pixels_rgba,
            })
            .unwrap_or_else(|| Pixels::of_our_arrow(self.scale));
        let Pixels { size, tip, bytes } = ringed(&pointer, step / STEPS, self.scale.factor());
        let picture = renderer.picture(size, true)?;

        picture.fill(size.width as u32 * 4, |pixels| {
            pixels.copy_from_slice(&bytes);
            Ok(())
        })?;
        self.last_number -= 1;

        let shaped = Shaped {
            number: self.last_number,
            picture,
            tip,
            size,
            seen: Seen::WHOLE,
            colours: Described::SRGB,
            stored: Stored::default(),
        };

        self.ringed.insert(key, shaped.clone());
        Ok(shaped)
    }

    fn shaped_at(
        &mut self,
        shape: Shape,
        (wanted, is_enlarged): (i32, bool),
        now: Duration,
        renderer: &Renderer,
    ) -> Result<Shaped> {
        self.changes_at = None;

        let is_known = if is_enlarged {
            self.enlarged.contains_key(&shape)
        } else {
            self.kept.contains_key(&shape)
        };

        if !is_known {
            let found = self.found_for(shape, wanted, renderer)?;

            if is_enlarged {
                self.enlarged.insert(shape, found);
            } else {
                self.kept.insert(shape, found);
            }
        }

        let kept = if is_enlarged {
            &mut self.enlarged
        } else {
            &mut self.kept
        };

        match kept.get_mut(&shape) {
            Some(Kept::Still(shaped)) => Ok(Shaped::clone(shaped)),

            Some(Kept::Moving(steps)) => {
                let delays: Vec<Duration> = steps.iter().map(Step::lasts).collect();
                let (at, left) = step_at(&delays, now);
                let step = &mut steps[at];

                self.changes_at = Some(now + left);

                if let Some(drawn) = &step.drawn {
                    return Ok(drawn.clone());
                }

                self.last_number -= 1;

                let drawn = themed(&step.image, wanted, self.last_number, renderer)?;

                Ok(step.drawn.insert(drawn).clone())
            }

            None => self.our_own(renderer),
        }
    }

    fn found_for(&mut self, shape: Shape, wanted: i32, renderer: &Renderer) -> Result<Kept> {
        let mut images = self.images(shape, wanted);

        if images.len() > 1 {
            let steps = images.into_iter().map(|image| Step { image, drawn: None });

            return Ok(Kept::Moving(steps.collect()));
        }

        let Some(image) = images.pop() else {
            return self.our_own(renderer).map(Kept::still);
        };

        self.last_number -= 1;
        themed(&image, wanted, self.last_number, renderer).map(Kept::still)
    }

    fn our_own(&mut self, renderer: &Renderer) -> Result<Shaped> {
        self.last_number -= 1;
        ours(self.scale, self.last_number, renderer)
    }

    fn images(&self, shape: Shape, wanted: i32) -> Vec<Image> {
        names_of_a_pointer(shape as u32)
            .iter()
            .filter_map(|name| self.found.load_icon(name))
            .filter_map(|path| parse_xcursor(&fs::read(path).ok()?))
            .map(|images| nearest(images, wanted))
            .find(|images| !images.is_empty())
            .unwrap_or_default()
    }
}

impl Kept {
    fn still(shaped: Shaped) -> Self {
        Self::Still(Box::new(shaped))
    }
}

impl Step {
    fn lasts(&self) -> Duration {
        const SHORTEST: u32 = 5;
        const LONGEST: u32 = 10_000;

        Duration::from_millis(self.image.delay.clamp(SHORTEST, LONGEST).into())
    }
}

fn step_at(delays: &[Duration], now: Duration) -> (usize, Duration) {
    let whole: Duration = delays.iter().sum();
    let mut left = Duration::from_nanos((now.as_nanos() % whole.as_nanos().max(1)) as u64);

    for (at, lasts) in delays.iter().enumerate() {
        if left < *lasts {
            return (at, *lasts - left);
        }

        left -= *lasts;
    }

    (0, whole)
}

fn nearest(mut images: Vec<Image>, wanted: i32) -> Vec<Image> {
    const MOST_STEPS: usize = 240;

    images.retain(|image| {
        let bytes = u64::from(image.width) * u64::from(image.height) * 4;

        image.size > 0 && bytes > 0 && image.pixels_rgba.len() as u64 == bytes
    });

    let size = images.iter().map(|image| image.size).min_by_key(|size| {
        let size = *size as i32;

        (size.abs_diff(wanted), size < wanted)
    });

    images.retain(|image| Some(image.size) == size);
    images.truncate(MOST_STEPS);
    images
}

fn themed(image: &Image, wanted: i32, number: u64, renderer: &Renderer) -> Result<Shaped> {
    let picture = renderer.picture(
        Size {
            width: image.width as i32,
            height: image.height as i32,
        },
        true,
    )?;
    let is_as_wished = image.size as i32 == wanted;
    let grown = |length: u32| {
        if is_as_wished {
            length as i32
        } else {
            (i64::from(length) * i64::from(wanted) / i64::from(image.size)) as i32
        }
    };

    picture.fill(image.width * 4, |pixels| {
        pixels.copy_from_slice(&image.pixels_rgba);
        Ok(())
    })?;

    Ok(Shaped {
        number,
        picture,
        tip: Point {
            x: grown(image.xhot),
            y: grown(image.yhot),
        },
        size: Size {
            width: grown(image.width).max(1),
            height: grown(image.height).max(1),
        },
        colours: Described::SRGB,
        stored: Stored::default(),
        seen: Seen::WHOLE,
    })
}

fn ours(scale: Scale, number: u64, renderer: &Renderer) -> Result<Shaped> {
    let size = scale
        .area(Rect {
            size: arrow::SIZE,
            ..Rect::default()
        })
        .size;
    let picture = renderer.picture(size, true)?;

    picture.fill(size.width as u32 * 4, |pixels| {
        arrow::drawn(pixels, scale);
        Ok(())
    })?;

    Ok(Shaped {
        number,
        picture,
        tip: Point {
            x: scale.to_physical(arrow::TIP.x),
            y: scale.to_physical(arrow::TIP.y),
        },
        size,
        seen: Seen::WHOLE,
        colours: Described::SRGB,
        stored: Stored::default(),
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use xcursor::parser::Image;

    use super::{nearest, step_at};

    fn image(size: u32) -> Image {
        Image {
            size,
            width: size,
            height: size,
            xhot: 0,
            yhot: 0,
            delay: 0,
            pixels_rgba: vec![0; (size * size * 4) as usize],
            pixels_argb: Vec::new(),
        }
    }

    #[test]
    fn the_picture_nearest_to_what_is_wished_for_is_taken_and_the_larger_of_two() {
        let of = |wanted| {
            nearest(vec![image(24), image(32), image(48)], wanted)
                .iter()
                .map(|image| image.size)
                .collect::<Vec<_>>()
        };

        assert_eq!(of(24), [24]);
        assert_eq!(of(28), [32]);
        assert_eq!(of(200), [48]);
        assert!(nearest(Vec::new(), 24).is_empty());
    }

    #[test]
    fn a_pointer_that_moves_keeps_all_its_steps_and_shows_each_for_as_long_as_it_says() {
        let steps = nearest(vec![image(24), image(48), image(24), image(24)], 24);
        let ms = Duration::from_millis;
        let delays = [ms(10), ms(30), ms(20)];

        assert_eq!(steps.len(), 3);
        assert_eq!(step_at(&delays, ms(0)), (0, ms(10)));
        assert_eq!(step_at(&delays, ms(10)), (1, ms(30)));
        assert_eq!(step_at(&delays, ms(59)), (2, ms(1)));
        assert_eq!(step_at(&delays, ms(60_000)), (0, ms(10)));
    }
}
