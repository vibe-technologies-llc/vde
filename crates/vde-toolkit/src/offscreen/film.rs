use std::time::{Duration, Instant};

use vde_config::Motion;
use vde_core::{Pixels, Size};
use vde_render::Renderer;
use vde_widgets::{Moment, Mover, Shape, Stand, Tiles};

use super::{Offscreen, painted};
use crate::{app::App, error::Result};

const A_FRAME: Duration = Duration::from_millis(8);
const AT_REST: Duration = Duration::from_secs(1);

pub struct Film {
    mover: Mover,
    motion: Motion,
    began: Instant,
    at: Duration,
}

impl Film {
    pub fn of(motion: &Motion) -> Self {
        Self {
            mover: Mover::default(),
            motion: *motion,
            began: Instant::now(),
            at: Duration::ZERO,
        }
    }

    fn sees(&mut self, shapes: &[Shape], stand: Stand, is_still: bool) -> bool {
        let moment = Moment {
            now: self.began + self.at,
            is_still,
            stand,
        };

        self.mover.goes_at(self.motion.pace_inside() as f32);
        self.mover.only_fades(self.motion.only_fades());
        self.mover.begin(&Tiles::NONE, moment);
        self.mover.place(shapes.iter(), moment).is_some()
    }
}

impl<A: App> Offscreen<A> {
    pub fn rests(&self, film: &mut Film) {
        self.goes_on(film, AT_REST);
    }

    pub fn goes_on(&self, film: &mut Film, by: Duration) -> (Vec<Shape>, bool) {
        let shapes = self.shapes();
        let window = self.face.extent.window();
        let stand = Stand {
            size: (window.width as u32, window.height as u32),
            scale: self.face.extent.factor(),
        };
        let is_still = !film.motion.is_on;
        let until = film.at + by;

        let mut is_moving = film.sees(&shapes, stand, is_still);

        while film.at < until {
            film.at = (film.at + A_FRAME).min(until);
            is_moving = film.sees(&shapes, stand, is_still);
        }

        (film.mover.placed().to_vec(), is_moving)
    }

    pub fn filmed(
        &self,
        renderer: &Renderer,
        film: &mut Film,
        moments: &[Duration],
        across: usize,
    ) -> Result<Pixels> {
        let window = self.face.extent.window();
        let size = Size {
            width: window.width as i32,
            height: window.height as i32,
        };
        let mut before = Duration::ZERO;
        let mut pictures = Vec::with_capacity(moments.len());

        for at in moments {
            let (shapes, _) = self.goes_on(film, *at - before);

            before = *at;
            pictures.push(painted(
                renderer,
                (shapes, &self.face.cells),
                (0.0, 0.0),
                size,
                self.face.extent.factor(),
            )?);
        }

        Ok(beside_one_another(&pictures, across))
    }
}

fn beside_one_another(pictures: &[Pixels], across: usize) -> Pixels {
    const BETWEEN: usize = 12;
    const GROUND: [u8; 4] = [0x80, 0x40, 0x80, 0xff];

    let (wide, tall) = pictures.first().map_or((0, 0), |picture| {
        (picture.size.width as usize, picture.size.height as usize)
    });
    let rows = pictures.len().div_ceil(across);

    let (width, height) = (
        across * (wide + BETWEEN) + BETWEEN,
        rows * (tall + BETWEEN) + BETWEEN,
    );

    let mut bytes = GROUND.repeat(width * height);

    for (at, picture) in pictures.iter().enumerate() {
        let left = BETWEEN + at % across * (wide + BETWEEN);
        let top = BETWEEN + at / across * (tall + BETWEEN);
        let line = wide * Pixels::BYTES_OF_ONE;

        for (row, pixels) in picture.bytes.chunks_exact(line).enumerate() {
            let from = ((top + row) * width + left) * Pixels::BYTES_OF_ONE;

            bytes[from..from + line].copy_from_slice(pixels);
        }
    }

    Pixels {
        size: Size {
            width: width as i32,
            height: height as i32,
        },
        bytes,
    }
}

#[cfg(test)]
mod tests;
