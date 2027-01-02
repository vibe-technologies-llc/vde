use crate::{
    buds::{Charge, Control, Controls, Mode, Part, Place},
    packet::{
        ASKS_FOR_NEWS, AWAY, BATTERY, CHARGING, EARS, GREETING, MESSAGE, MODE, OF_SPEAKING,
        SETTING, SPEAKING,
    },
};

#[derive(Clone, Debug)]
pub struct MadeUp {
    pub charges: Vec<Charge>,
    pub away: Vec<Part>,
    pub mode: Option<Mode>,
    pub controls: Controls,
    pub ignores_settings: bool,
    pub answers_with: Option<Mode>,
    pub is_greeted: bool,
}

impl MadeUp {
    pub fn in_both_ears() -> Self {
        let charge = |part, share, is_charging, place| Charge {
            part,
            share,
            is_charging,
            place,
        };

        Self {
            charges: vec![
                charge(Part::Right, 85, false, Some(Place::InEar)),
                charge(Part::Left, 90, false, Some(Place::InEar)),
                charge(Part::Case, 60, true, None),
            ],
            away: Vec::new(),
            mode: Some(Mode::NoiseCancellation),
            controls: Controls {
                adaptive_strength: Some(50),
                conversation_awareness: Some(false),
                one_bud_cancelling: Some(false),
                off_allowed: Some(true),
                long_press: Some(vec![Mode::NoiseCancellation, Mode::Transparency]),
                adapting_volume: Some(false),
            },
            ignores_settings: false,
            answers_with: None,
            is_greeted: false,
        }
    }

    pub fn hears(&mut self, packet: &[u8]) -> Vec<Vec<u8>> {
        const ANSWER: [u8; 8] = [1, 0, 4, 0, 0, 0, 1, 0];

        if packet == GREETING {
            self.is_greeted = true;
            return vec![ANSWER.to_vec()];
        }

        if !self.is_greeted {
            return Vec::new();
        }

        if packet == ASKS_FOR_NEWS {
            return self.tells_all();
        }

        match packet {
            [4, 0, 4, 0, 9, 0, MODE, mode, 0, 0, 0] => {
                self.mode = self.answers_with.or_else(|| Mode::of(*mode)).or(self.mode);
                self.tells_the_mode().into_iter().collect()
            }

            [4, 0, 4, 0, 9, 0, which, value, 0, 0, 0] if !self.ignores_settings => {
                match Control::read(*which, *value) {
                    Some(control) => {
                        self.controls.take(control);
                        vec![setting(*which, *value)]
                    }

                    None => Vec::new(),
                }
            }

            _ => Vec::new(),
        }
    }

    pub fn tells_all(&self) -> Vec<Vec<u8>> {
        let mut all = vec![self.tells_the_batteries(), self.tells_the_ears()];

        all.extend(self.tells_the_mode());
        all.extend(
            self.controls
                .all()
                .iter()
                .map(|control| setting(control.identifier(), control.value())),
        );

        all
    }

    pub fn tells_the_batteries(&self) -> Vec<u8> {
        const AT_REST: u8 = 2;

        let here = self.charges.iter().map(|charge| {
            let state = if charge.is_charging {
                CHARGING
            } else {
                AT_REST
            };

            [charge.part.byte(), 1, charge.share, state, 1]
        });
        let away = self.away.iter().map(|part| [part.byte(), 1, 0, AWAY, 1]);

        let all: Vec<u8> = here.chain(away).flatten().collect();
        let count = (self.charges.len() + self.away.len()) as u8;

        message(BATTERY, &[&[count], all.as_slice()].concat())
    }

    pub fn tells_the_ears(&self) -> Vec<u8> {
        let places: Vec<u8> = self
            .charges
            .iter()
            .filter(|charge| charge.part.is_a_bud())
            .map(|charge| charge.place.unwrap_or(Place::InCase).byte())
            .chain([Place::InCase.byte(); 2])
            .take(2)
            .collect();

        message(EARS, &places)
    }

    pub fn tells_of_speaking(&self, level: u8) -> Vec<u8> {
        message(SPEAKING, &[&OF_SPEAKING[..], &[level]].concat())
    }

    fn tells_the_mode(&self) -> Option<Vec<u8>> {
        self.mode.map(|mode| setting(MODE, mode.byte()))
    }
}

fn setting(which: u8, value: u8) -> Vec<u8> {
    message(SETTING, &[which, value, 0, 0, 0])
}

fn message(what: u16, said: &[u8]) -> Vec<u8> {
    [&MESSAGE[..], &what.to_le_bytes(), said].concat()
}
