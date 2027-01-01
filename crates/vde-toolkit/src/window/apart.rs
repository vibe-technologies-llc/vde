use std::time::{Duration, Instant};

use vde_wayland::{Configured, Event, PointerShape, States};
use vde_widgets::Spring;

use super::Window;
use crate::{
    app::{App, own_name},
    error::Result,
    extent::Extent,
    mirror::{self, Mirror},
    stage::Stage,
    touch::Touch,
};

pub(super) struct Behind {
    pub wire: vde_wayland::Window,
    pub stage: Stage,
    mirror: Mirror,
    real_states: States,
    last_at: Option<(f64, f64)>,
    floating: (u32, u32),
    most: Option<(u32, u32)>,
    title: String,
    is_in_front: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Growth {
    spring: Option<Spring>,
    last: Option<Instant>,
}

impl Behind {
    pub fn moves_at(&self, now: Instant) -> Option<Instant> {
        self.stage
            .moves_at
            .filter(|until| *until > now || self.stage.can_draw())
    }
}

impl Growth {
    pub fn goes(&mut self, from: u32, to: u32, pace: f32, now: Instant) -> u32 {
        const QUICKNESS: f32 = 28.0;
        const NEAR: f32 = 0.5;
        const FIRST: Duration = Duration::from_millis(8);
        const LONGEST: Duration = Duration::from_millis(50);

        let step = self
            .last
            .map_or(FIRST, |last| now.saturating_duration_since(last))
            .min(LONGEST);
        let spring = self.spring.get_or_insert(Spring::resting(from as f32));

        self.last = Some(now);

        if spring.go(to as f32, step.as_secs_f32(), QUICKNESS * pace, NEAR) {
            (spring.at.round() as u32).max(1)
        } else {
            *self = Self::default();
            to
        }
    }
}

impl<A: App> Window<A> {
    pub(super) fn is_the_dialog(&self) -> bool {
        self.behind
            .as_ref()
            .is_some_and(|behind| !behind.is_in_front)
    }

    pub(super) fn wire_of_the_window(&self) -> &vde_wayland::Window {
        match &self.behind {
            Some(behind) if !behind.is_in_front => &behind.wire,
            _ => &self.wire,
        }
    }

    pub(super) fn turned_around(&mut self, done: impl FnOnce(&mut Self)) {
        if self.behind.is_some() {
            self.turn_around();
            done(self);
            self.turn_around();
        }
    }

    fn turn_around(&mut self) {
        let Some(behind) = &mut self.behind else {
            return;
        };

        std::mem::swap(&mut self.wire, &mut behind.wire);
        std::mem::swap(&mut self.stage, &mut behind.stage);
        std::mem::swap(&mut self.mirror, &mut behind.mirror);
        std::mem::swap(&mut self.real_states, &mut behind.real_states);
        std::mem::swap(&mut self.last_at, &mut behind.last_at);
        std::mem::swap(&mut self.floating, &mut behind.floating);
        std::mem::swap(&mut self.most, &mut behind.most);
        behind.is_in_front = !behind.is_in_front;
        self.face.turn_around();
    }

    pub(super) fn heed_the_dialog(&mut self) -> Result<()> {
        match (
            self.face.wants_a_window_for_its_dialog(),
            self.behind.is_some(),
        ) {
            (true, false) => self.open_the_dialog(),

            (false, true) => {
                self.close_the_dialog();
                Ok(())
            }

            (true, true) => {
                self.name_the_dialog();
                Ok(())
            }

            (false, false) => Ok(()),
        }
    }

    fn open_the_dialog(&mut self) -> Result<()> {
        self.raised = None;

        let title = self.face.title_in_front();
        let wire = self.wire.dialog(&own_name(), &title)?;
        let stage = Stage::on(wire.canvas(), self.format);

        self.face.dialog_stands_apart();

        let extent = self.face.extent;

        self.behind = Some(Behind {
            wire: std::mem::replace(&mut self.wire, wire),
            stage: std::mem::replace(&mut self.stage, stage),
            mirror: std::mem::replace(
                &mut self.mirror,
                Mirror::for_window(mirror::is_leftward_now(), extent.window().width),
            ),
            real_states: std::mem::take(&mut self.real_states),
            last_at: self.last_at.take(),
            floating: std::mem::replace(&mut self.floating, (extent.width, extent.height)),
            most: self.most.take(),
            title,
            is_in_front: false,
        });
        self.growth = Growth::default();
        self.touch = Touch::default();
        Ok(())
    }

    pub(super) fn close_the_dialog(&mut self) {
        let Some(behind) = self.behind.take() else {
            return;
        };

        self.raised = None;
        self.wire = behind.wire;
        self.stage = behind.stage;
        self.mirror = behind.mirror;
        self.real_states = behind.real_states;
        self.last_at = None;
        self.floating = behind.floating;
        self.most = behind.most;
        self.touch = Touch::default();
        self.face.dialog_is_gone();
    }

    fn name_the_dialog(&mut self) {
        let title = self.face.title_in_front();

        if let Some(behind) = self.behind.as_mut().filter(|behind| behind.title != title) {
            self.wire.set_title(&title);
            behind.title = title;
        }
    }

    pub(super) fn fit_the_dialog(&mut self, configured: &Configured) {
        let Configured {
            serial,
            width,
            height,
            at_most,
            states,
            can,
        } = *configured;
        let is_given_its_size = states.is_maximized
            || states.is_full_screen
            || states.tiled != vde_wayland::Sides::default();
        let extent = self.face.extent;

        let (width, height) = width
            .zip(height)
            .filter(|_| is_given_its_size)
            .unwrap_or((extent.width, extent.height));

        if let Some((_, tallest)) = at_most {
            self.face.is_no_taller_than(Some(tallest));
        }

        self.real_states = states;
        self.stage.serial = Some(serial);
        self.face.fits(
            Extent {
                width,
                height,
                states: if self.mirror.is_leftward {
                    mirror::states(states)
                } else {
                    states
                },
                can,
                ..extent
            },
            None,
        );
    }

    fn size_to_grow_to(&self) -> Option<(u32, u32)> {
        let extent = self.face.extent;

        self.face
            .size_the_dialog_wants()
            .filter(|wanted| extent.is_floating() && *wanted != (extent.width, extent.height))
    }

    pub(super) fn is_to_grow(&self) -> bool {
        self.size_to_grow_to().is_some()
    }

    pub(super) fn grow_the_dialog(&mut self, now: Instant) {
        let Some((width, wanted)) = self.size_to_grow_to() else {
            self.growth = Growth::default();
            return;
        };
        let height = self.face.extent.height;

        if self.stage.is_unseen_yet() || self.face.is_still || self.face.only_fades {
            self.growth = Growth::default();
            self.face.dialog_is_sized((width, wanted), now);
        } else if self.stage.can_draw() {
            let height = self.growth.goes(height, wanted, self.face.pace, now);

            self.face.dialog_is_sized((width, height), now);
        }
    }

    pub(super) fn draw_what_is_behind(&mut self, now: Instant) -> Result<()> {
        if self.behind.is_none() {
            return Ok(());
        }

        self.face.settle(now);
        self.turn_around();

        let drawn = self.draw_the_window(now);

        self.stage.show();
        self.turn_around();
        drawn
    }

    pub(super) fn hear_behind(&mut self, event: Event, now: Instant) {
        match event {
            Event::Key(_)
            | Event::Held(_)
            | Event::Composing { .. }
            | Event::Committed { .. }
            | Event::Focused(_) => self.hear(event, now),

            Event::Pointer(_) => {
                if let Some(behind) = &mut self.behind {
                    behind.wire.point_with(PointerShape::Arrow);
                }
            }

            Event::Offered { at: Some(_) } => {
                if let Some(behind) = &mut self.behind {
                    behind.wire.take_what_hangs(false);
                }
            }

            Event::Dragged(_) => {
                if let Some(behind) = &mut self.behind {
                    behind.wire.accept_the_drag(false);
                }
            }

            Event::Touch(_) => {}
            _ => self.turned_around(|window| window.hear(event, now)),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::Growth;

    #[test]
    fn a_dialog_grows_to_its_new_height_soon_and_never_past_it() {
        let mut growth = Growth::default();
        let mut height = 300;
        let mut now = Instant::now();
        let mut frames = 0;

        while height != 460 {
            let next = growth.goes(height, 460, 1.0, now);

            assert!(next >= height && next <= 460);

            height = next;
            now += Duration::from_millis(16);
            frames += 1;
        }

        assert!((8..40).contains(&frames), "{frames}");
    }
}
