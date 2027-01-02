mod painted;
mod picture;
mod words;

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use vde_core::Rgb;
use vde_toolkit::{
    config::{Painted, Wall},
    widgets::{Entrance, Rect, Sketch, mixed, named},
};

use crate::picture::{Hung, Seen, Source};

const COVERS_WITHIN: Duration = Duration::from_millis(900);

#[derive(Clone, Default)]
pub struct Scenery {
    wall: Wall,
    hung: Option<Hung>,
    keeps_colours: bool,
    changed: u64,
    former: Option<Former>,
}

#[derive(Clone)]
struct Former {
    scenery: Box<Scenery>,
    is_covered: Arc<AtomicBool>,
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

            let is_covered = Arc::new(AtomicBool::default());
            let covers = {
                let is_covered = Arc::clone(&is_covered);

                move || {
                    let goes_on = is_ready();

                    thread::sleep(COVERS_WITHIN);
                    is_covered.store(true, Ordering::Relaxed);
                    goes_on && is_ready()
                }
            };

            self.former = self.what_is_covered(is_covered);
            self.wall = wall.clone();
            self.changed += 1;

            if let Some(source) = source {
                let hung = Hung::from(source, covers);

                self.hung = Some(if self.keeps_colours {
                    hung.keeping_colours()
                } else {
                    hung
                });
            } else {
                self.hung = None;
                thread::spawn(covers);
            }
        }
    }

    fn what_is_covered(&mut self, is_covered: Arc<AtomicBool>) -> Option<Former> {
        let former = self.former.take();

        if self.changed == 0 {
            return None;
        }

        let scenery = match former {
            Some(former) if !self.is_there() => former.scenery,
            _ => Box::new(self.clone()),
        };

        Some(Former {
            scenery,
            is_covered,
        })
    }

    fn is_there(&self) -> bool {
        self.hung.as_ref().is_none_or(Hung::is_there)
    }

    pub const fn is_of_the_theme(&self) -> bool {
        self.hung.is_none()
    }

    pub fn accent(&self) -> Option<Rgb> {
        self.hung.as_ref()?.accent()
    }

    pub fn draw_covering(&self, within: Rect, (width, height): (f32, f32), on: &mut Sketch<'_>) {
        let grows = (within.width / width).max(within.height / height);
        let (wide, tall) = (width * grows, height * grows);

        let at = Rect::new(
            within.x + (within.width - wide) / 2.0,
            within.y + (within.height - tall) / 2.0,
            wide,
            tall,
        );
        let outer = on.clip_within(within);

        self.draw_as_if_on(Rect::new(0.0, 0.0, width, height), at, on);
        on.clip_to(outer);
    }

    pub fn draw(&self, screen: Rect, on: &mut Sketch<'_>) {
        self.draw_as_if_on(screen, screen, on);
    }

    fn draw_as_if_on(&self, asked: Rect, screen: Rect, on: &mut Sketch<'_>) {
        let former = self
            .former
            .as_ref()
            .filter(|former| !former.is_covered.load(Ordering::Relaxed));

        if let Some(former) = former {
            former.scenery.draw_as_if_on(asked, screen, on);
        }

        let picture = match self.hung.as_ref().map(|hung| hung.seen(asked)) {
            Some(Seen::NotYet) => return,
            Some(Seen::Whole(picture)) => Some(picture),
            Some(Seen::Broken) | None => None,
        };

        on.enter(Entrance::Of(named(("scenery", self.changed))), (0.0, 0.0));
        on.fill(screen, on.wear.floor, 0.0);

        match picture {
            Some(picture) => on.picture(screen, &picture),
            None => draw_the_hills(screen, on),
        }

        on.entered();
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

#[cfg(test)]
mod tests {
    use std::{sync::mpsc::channel, time::Duration};

    use vde_toolkit::{
        config::{Painted, Wall},
        theme::{Appearance, Theme, Wear},
        widgets::{Measure, Moving, Rect, Shape, Sketch},
    };

    use super::Scenery;

    const PATIENCE: Duration = Duration::from_secs(10);
    const SCREEN: Rect = Rect::new(0.0, 0.0, 30.0, 20.0);

    fn layers(scenery: &Scenery) -> usize {
        let (wear, measure) = (
            Wear::of(Theme::of(Appearance::Dark)),
            Measure::like(1.0, 8.0, 17.0),
        );

        let mut on = Sketch::new(&wear, &measure);

        scenery.draw(SCREEN, &mut on);
        on.shapes
            .iter()
            .filter(|shape| matches!(shape, Shape::Moving(Moving::Enter(_))))
            .count()
    }

    #[test]
    fn the_former_wallpaper_stays_until_the_next_one_is_there_and_covers_it() {
        let (sender, told) = channel();
        let mut scenery = Scenery::default();
        let shows = |scenery: &mut Scenery, painted| {
            let sender = sender.clone();
            let wall = Wall {
                painted,
                ..Wall::default()
            };

            scenery.show(&wall, move || sender.send(()).is_ok());
        };

        shows(&mut scenery, Painted::Ember);

        assert_eq!(layers(&scenery), 0);

        for _ in 0..2 {
            told.recv_timeout(PATIENCE).unwrap();
        }

        assert_eq!(layers(&scenery), 1);

        shows(&mut scenery, Painted::Dusk);

        assert_eq!(layers(&scenery), 1);

        told.recv_timeout(PATIENCE).unwrap();

        assert_eq!(layers(&scenery), 2);

        told.recv_timeout(PATIENCE).unwrap();

        assert_eq!(layers(&scenery), 1);
    }
}
