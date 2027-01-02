use std::{any::Any, rc::Rc};

use vde_status::{Measured, Meter};
use vde_toolkit::{Drawn, Element, Post, Tone, widgets::Loudness};

use crate::{taker::Message, words};

const SILENT_PEAKS: u32 = 60;

pub type Measures = fn(Post<Message>) -> Box<dyn Any>;

#[derive(Default)]
pub struct Hearing {
    measures: Option<Measures>,
    meter: Option<Box<dyn Any>>,
    loudness: Loudness,
    silent: u32,
}

impl Hearing {
    pub fn with(measures: Measures) -> Self {
        Self {
            measures: Some(measures),
            ..Self::default()
        }
    }

    pub const fn is_listening(&self) -> bool {
        self.meter.is_some()
    }

    pub fn listens(&mut self, is_wanted: bool, post: impl FnOnce() -> Post<Message>) {
        if is_wanted == self.is_listening() {
            return;
        }

        self.meter = self
            .measures
            .filter(|_| is_wanted)
            .map(|measures| measures(post()));
        self.loudness.falls_silent();
        self.silent = 0;
    }

    pub fn hears(&mut self, peak: f32) {
        const SILENCE: f32 = 0.001;

        self.loudness.hears(peak);
        self.silent = if peak < SILENCE {
            self.silent.saturating_add(1)
        } else {
            0
        };
    }

    pub fn shown<M: Clone + 'static>(&self) -> Element<M> {
        const WIDE: f32 = 42.0;
        const TALL: f32 = 18.0;

        if self.silent >= SILENT_PEAKS {
            return Element::toned(words::no_sound(), Tone::Faint);
        }

        let loudness = self.loudness;

        Element::Drawn(Drawn {
            wide: Some(WIDE),
            tall: TALL,
            draw: Rc::new(move |within, on| {
                let colour = on.wear.accent;

                loudness.draw(within, colour, on);
            }),
        })
    }
}

pub fn of_the_microphone(post: Post<Message>) -> Box<dyn Any> {
    Box::new(Meter::watching(Measured::the_microphone(), move |peak| {
        post.send(Message::Heard(peak))
    }))
}

#[cfg(test)]
mod tests {
    use vde_toolkit::Element;

    use super::Hearing;

    #[test]
    fn three_silent_seconds_are_told_and_a_sound_takes_that_back() {
        let mut hearing = Hearing::default();
        let tells_it = |hearing: &Hearing| !matches!(hearing.shown::<()>(), Element::Drawn(_));

        for _ in 0..59 {
            hearing.hears(0.0);
        }

        assert!(!tells_it(&hearing));

        hearing.hears(0.0);

        assert!(tells_it(&hearing));

        hearing.hears(0.2);

        assert!(!tells_it(&hearing));
    }
}
