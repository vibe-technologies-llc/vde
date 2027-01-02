use std::{
    collections::HashMap,
    sync::LazyLock,
    time::{Duration, Instant},
};

use vde_aloud::{Aloud, Program, Urgency, Voice};
use vde_wayland::Waker;

use crate::{
    app::{App, own_name},
    face::Face,
    heard::Does,
};

const BETWEEN_TWO_SCREENS: Duration = Duration::from_millis(60);

pub(crate) struct Listening {
    voice: Option<Voice>,
    does: HashMap<u64, Does>,
    had_the_keys: bool,
    told_at: Option<Instant>,
}

impl Listening {
    pub fn woken_by(waker: Waker) -> Self {
        static ALOUD: LazyLock<Option<Aloud>> = LazyLock::new(|| {
            let program = Program {
                name: own_name(),
                toolkit: env!("CARGO_PKG_NAME").to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                locale: vde_words::spoken().code().to_owned(),
            };

            Aloud::on_the_session_bus(program)
                .inspect_err(|error| eprintln!("{}: {error}", own_name()))
                .ok()
        });

        Self::with(
            ALOUD
                .as_ref()
                .map(|aloud| aloud.window(move || waker.wake())),
        )
    }

    pub fn with(voice: Option<Voice>) -> Self {
        Self {
            voice,
            does: HashMap::new(),
            had_the_keys: false,
            told_at: None,
        }
    }

    pub fn hears<A: App>(&mut self, face: &mut Face<A>, now: Instant) {
        let Some(voice) = &self.voice else {
            return;
        };
        let is_heard = voice.is_heard();

        face.is_told_of_the_screen_reader(is_heard);

        if !is_heard {
            self.does.clear();
        }

        for asked in voice.asked() {
            if let Some(does) = self.does.get(&asked.node) {
                face.does(*does, asked.act, now);
            }
        }
    }

    pub fn says(&self, words: String) {
        if let Some(voice) = &self.voice {
            voice.says(words, Urgency::Polite);
        }
    }

    pub fn tells_again_at<A: App>(&self, face: &Face<A>) -> Option<Instant> {
        self.told_at
            .filter(|_| face.is_heard && face.is_untold && face.shows_cells())
            .map(|told_at| told_at + BETWEEN_TWO_SCREENS)
    }

    pub fn tells<A: App>(&mut self, face: &mut Face<A>, has_the_keys: bool, now: Instant) {
        let Some(voice) = self.voice.as_ref().filter(|_| face.is_heard) else {
            return;
        };

        if !face.is_untold && has_the_keys == self.had_the_keys {
            return;
        }

        let comes_too_soon = self
            .tells_again_at(face)
            .is_some_and(|tells_again_at| now < tells_again_at);

        if comes_too_soon && has_the_keys == self.had_the_keys {
            return;
        }

        face.is_untold = false;
        self.told_at = Some(now);
        self.had_the_keys = has_the_keys;

        let heard = face.heard(has_the_keys);

        self.does = heard.does;
        voice.shows(heard.window);
    }
}
