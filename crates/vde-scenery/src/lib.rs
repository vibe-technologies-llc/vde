mod painted;
mod picture;
mod words;

use vde_core::Rgb;
use vde_toolkit::{
    config::{Painted, Wall},
    widgets::{Rect, Sketch, mixed},
};

use crate::picture::{Hung, Seen, Source};

#[derive(Clone, Default)]
pub struct Scenery {
    wall: Wall,
    hung: Option<Hung>,
    keeps_colours: bool,
}

impl Scenery {
    pub fn in_its_own_colours() -> Self {
        Self {
            keeps_colours: true,
            ..Self::default()
        }
    }

    pub fn show(&mut self, wall: &Wall, is_ready: impl Fn() -> bool + Send + Sync + 'static) {
        if *wall != self.wall {
            let source = match (&wall.picture, wall.painted) {
                (Some(path), _) => Some(Source::File(path.clone(), wall.fitting)),
                (None, Painted::Hills) => None,
                (None, painted) => Some(Source::Painted(painted)),
            };

            self.wall = wall.clone();
            self.hung = source.map(|source| {
                let hung = Hung::from(source, is_ready);

                if self.keeps_colours {
                    hung.keeping_colours()
                } else {
                    hung
                }
            });
        }
    }

    pub const fn is_of_the_theme(&self) -> bool {
        self.hung.is_none()
    }

    pub fn accent(&self) -> Option<Rgb> {
        self.hung.as_ref()?.accent()
    }

    pub fn draw(&self, screen: Rect, on: &mut Sketch<'_>) {
        match self.hung.as_ref().map(|hung| hung.seen(screen)) {
            Some(Seen::Whole(picture)) => {
                on.fill(screen, on.wear.floor, 0.0);
                on.picture(screen, &picture);
            }

            Some(Seen::NotYet) => {}
            Some(Seen::Broken) | None => draw_the_hills(screen, on),
        }
    }
}

fn draw_the_hills(screen: Rect, on: &mut Sketch<'_>) {
    const HILLS: [(f32, f32, f32, f32); 4] = [
        (0.80, 0.46, 1.10, 0.06),
        (0.14, 0.62, 0.95, 0.11),
        (0.98, 0.72, 0.90, 0.17),
        (0.46, 0.84, 1.30, 0.24),
    ];

    let wear = *on.wear;

    for (middle, top, wide, share) in HILLS {
        let side = screen.width * wide;
        let hill = Rect::new(
            screen.x + screen.width * middle - side / 2.0,
            screen.y + screen.height * top,
            side,
            side,
        );

        on.fill(hill, mixed(wear.floor, wear.accent, share), side / 2.0);
    }
}
