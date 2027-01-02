use std::{f32::consts::PI, time::Duration};

use vde_config::Flash;
use vde_core::{Point, Rect};
use vde_wm::WindowId;

use super::Shell;

pub const COOLDOWN: Duration = Duration::from_secs(1);
pub const LASTS: Duration = Duration::from_millis(400);
pub const PEAK: f32 = 0.4;
pub const STILL_OPACITY: f32 = 0.5;
const CORNER_OF_A_WINDOW: i32 = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Window(WindowId),
    Screen,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flashed {
    pub area: Rect,
    pub opacity: f32,
    pub corner: i32,
    pub is_still: bool,
}

#[derive(Clone, Copy, Debug)]
struct Active {
    target: Target,
    began: Duration,
    is_still: bool,
}

#[derive(Debug, Default)]
pub struct Flashing {
    mode: Flash,
    active: Option<Active>,
    last_began: Option<Duration>,
}

impl Shell {
    pub fn flashes_as(&mut self, mode: Flash) {
        self.flashing.mode = mode;

        if mode == Flash::Off && self.flashing.active.is_some() {
            self.flashing.active = None;
            self.is_stale = true;
        }
    }

    pub(super) fn flash_window(&mut self, window: Option<WindowId>) {
        if self.flashing.mode == Flash::Off || self.is_locked() {
            return;
        }

        if self
            .flashing
            .last_began
            .is_some_and(|began| self.now.saturating_sub(began) < COOLDOWN)
        {
            return;
        }

        let target = match (self.flashing.mode, window) {
            (Flash::Window, Some(id))
                if self.desktop.lowest_first().any(|shown| shown.id == id) =>
            {
                Target::Window(id)
            }

            _ => Target::Screen,
        };

        self.flashing.active = Some(Active {
            target,
            began: self.now,
            is_still: self.moving.is_still(),
        });
        self.flashing.last_began = Some(self.now);
        self.is_stale = true;
    }

    pub(super) fn flash_program(&mut self, program: &str) {
        let window = (!program.is_empty())
            .then(|| {
                self.desktop
                    .lowest_first()
                    .rev()
                    .find(|window| {
                        self.toplevels
                            .get(&window.id)
                            .is_some_and(|toplevel| toplevel.app_id.eq_ignore_ascii_case(program))
                    })
                    .map(|window| window.id)
            })
            .flatten();

        self.flash_window(window);
    }

    pub fn flash_on(&self, screen: &str) -> Option<Flashed> {
        if self.is_locked() {
            return None;
        }

        let active = self.flashing.active?;
        let elapsed = self.seen_at().saturating_sub(active.began);

        if elapsed >= LASTS {
            return None;
        }

        let screen = self
            .screens
            .iter()
            .find(|known| known.shown.name == screen)?;
        let (area, corner) = match active.target {
            Target::Screen => (
                screen.shown.scale.area(Rect {
                    origin: Point::default(),
                    size: screen.area.size,
                }),
                0,
            ),

            Target::Window(id) => {
                let window = self.desktop.lowest_first().find(|shown| shown.id == id)?;
                let window_area = self.area_of_window(window);
                let clipped = window_area.shared_with(&screen.area)?;
                let area = screen.shown.scale.area(Rect {
                    origin: Point {
                        x: clipped.origin.x.saturating_sub(screen.area.origin.x),
                        y: clipped.origin.y.saturating_sub(screen.area.origin.y),
                    },
                    ..clipped
                });
                let corner = if window_area == screen.area {
                    0
                } else {
                    screen.shown.scale.to_physical(CORNER_OF_A_WINDOW)
                };

                (area, corner)
            }
        };

        let opacity = if active.is_still {
            STILL_OPACITY
        } else {
            let share = elapsed.as_secs_f32() / LASTS.as_secs_f32();
            let wave = (share * PI).sin();

            PEAK * wave * wave
        };

        Some(Flashed {
            area,
            opacity,
            corner,
            is_still: active.is_still,
        })
    }

    pub(super) fn is_flashing(&self) -> bool {
        !self.is_locked()
            && self
                .flashing
                .active
                .is_some_and(|active| self.now.saturating_sub(active.began) < LASTS)
    }

    pub(super) fn forget_the_flash_once_over(&mut self) {
        if self
            .flashing
            .active
            .is_some_and(|active| self.now.saturating_sub(active.began) >= LASTS)
        {
            self.flashing.active = None;
            self.is_stale = true;
        }
    }
}
