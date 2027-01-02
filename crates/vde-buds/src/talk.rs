use std::collections::BTreeMap;

use crate::{
    buds::{Buds, Charge, Control, Controls, Mode, Part, Place},
    error::{Error, Result},
    packet::{
        ADAPTIVE_STRENGTH, ALLOWS_EVERY_MODE, ALLOWS_OFF, ASKS_FOR_NEWS, Battery,
        CONVERSATION_AWARENESS, GREETING, IS_NO, MODE, Told, setting,
    },
};

const AFTER_THE_GREETING: &[&[u8]] = &[&ALLOWS_EVERY_MODE, &ASKS_FOR_NEWS];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wish {
    pub number: u32,
    pub packet: [u8; 11],
}

#[derive(Debug, Default)]
pub struct Talk {
    is_answered: bool,
    batteries: Vec<Battery>,
    leads: Option<Part>,
    places: [Option<Place>; 2],
    known: BTreeMap<u8, Control>,
    wished: BTreeMap<u8, (u32, Control)>,
    wishes: u32,
    is_adaptive_offered: bool,
    is_speaking: bool,
}

impl Talk {
    pub const GREETING: &[u8] = &GREETING;

    pub const fn is_answered(&self) -> bool {
        self.is_answered
    }

    pub fn hear(&mut self, packet: &[u8]) -> Result<&'static [&'static [u8]]> {
        match Told::read(packet)? {
            Told::Batteries(told) => self.hear_of_the_batteries(told),
            Told::Ears(places) => self.places = places,
            Told::Setting { which, value } => self.hear_of_a_setting(which, value),
            Told::Speaking { level } => self.hear_of_speaking(level),
            Told::Other => {}
        }

        Ok(self.goes_on())
    }

    pub const fn hear_nothing(&mut self) -> &'static [&'static [u8]] {
        self.goes_on()
    }

    pub fn wish(&mut self, control: Control) -> Result<Wish> {
        self.may_be_wished(&control)?;

        let identifier = control.identifier();
        let packet = setting(identifier, control.value());

        self.wishes = self.wishes.wrapping_add(1);
        self.wished.insert(identifier, (self.wishes, control));

        Ok(Wish {
            number: self.wishes,
            packet,
        })
    }

    pub fn give_up(&mut self, number: u32) {
        let unanswered = self
            .wished
            .extract_if(.., |_, (wished, _)| *wished == number)
            .filter(|(identifier, _)| *identifier != MODE)
            .map(|(identifier, (_, control))| (identifier, control));

        self.known.extend(unanswered);
    }

    pub fn buds(&self) -> Buds {
        let mut charges: Vec<Charge> = self
            .batteries
            .iter()
            .filter_map(|battery| {
                Some(Charge {
                    part: battery.part,
                    share: battery.share?,
                    is_charging: battery.is_charging,
                    place: self.place_of(battery.part),
                })
            })
            .collect();

        charges.sort_by_key(|charge| charge.part);

        let mut controls = Controls::default();

        for identifier in self.known.keys() {
            if let Some(control) = self.shown(*identifier) {
                controls.take(control.clone());
            }
        }

        Buds {
            charges,
            mode: self.mode_shown(),
            modes: self.modes(),
            controls,
            is_speaking: self.is_speaking,
        }
    }

    const fn goes_on(&mut self) -> &'static [&'static [u8]] {
        if std::mem::replace(&mut self.is_answered, true) {
            &[]
        } else {
            AFTER_THE_GREETING
        }
    }

    fn may_be_wished(&self, control: &Control) -> Result<()> {
        let modes = self.modes();
        let offered = |mode: &Mode| {
            modes
                .contains(mode)
                .then_some(())
                .ok_or(Error::NotOffered { mode: *mode })
        };

        if let Control::Mode(mode) = control {
            return offered(mode);
        }

        if !self.known.contains_key(&control.identifier()) {
            return Err(Error::NotTold {
                control: control.clone(),
            });
        }

        match control {
            Control::AdaptiveStrength(strength)
                if Control::read(ADAPTIVE_STRENGTH, *strength).is_none() =>
            {
                Err(Error::TooStrong {
                    strength: *strength,
                })
            }

            Control::LongPress(chosen) => {
                let count = Mode::ALL
                    .into_iter()
                    .filter(|mode| chosen.contains(mode))
                    .count();

                if count < 2 {
                    return Err(Error::TooFewModes { count });
                }

                chosen.iter().try_for_each(offered)
            }

            _ => Ok(()),
        }
    }

    fn hear_of_the_batteries(&mut self, told: Vec<Battery>) {
        if let Some(first) = told.iter().find(|battery| battery.part.is_a_bud()) {
            self.leads = Some(first.part);
        }

        for battery in told {
            self.batteries.retain(|known| known.part != battery.part);
            self.batteries.push(battery);
        }
    }

    fn hear_of_a_setting(&mut self, which: u8, value: u8) {
        self.is_adaptive_offered |= which == ADAPTIVE_STRENGTH;

        let Some(control) = Control::read(which, value) else {
            return;
        };

        if which == CONVERSATION_AWARENESS && value == IS_NO {
            self.is_speaking = false;
        }

        self.wished.remove(&which);
        self.known.insert(which, control);
    }

    const fn hear_of_speaking(&mut self, level: u8) {
        match level {
            1 | 2 => self.is_speaking = true,
            3 | 6 | 8 | 9 => self.is_speaking = false,
            _ => {}
        }
    }

    fn shown(&self, identifier: u8) -> Option<&Control> {
        self.wished
            .get(&identifier)
            .map(|(_, wished)| wished)
            .or_else(|| self.known.get(&identifier))
    }

    fn mode_shown(&self) -> Option<Mode> {
        match self.shown(MODE) {
            Some(Control::Mode(mode)) => Some(*mode),
            _ => None,
        }
    }

    fn place_of(&self, part: Part) -> Option<Place> {
        let leads = self.leads.filter(|_| part.is_a_bud())?;
        let [leading, other] = self.places;

        if part == leads { leading } else { other }
    }

    fn modes(&self) -> Vec<Mode> {
        let Some(Control::Mode(taken)) = self.known.get(&MODE) else {
            return Vec::new();
        };

        let shown = self.mode_shown();
        let is_shown = |mode| *taken == mode || shown == Some(mode);
        let is_off_refused = matches!(self.shown(ALLOWS_OFF), Some(Control::OffAllowed(false)));

        Mode::ALL
            .into_iter()
            .filter(|mode| match mode {
                Mode::Off => !is_off_refused || is_shown(Mode::Off),
                Mode::Adaptive => self.is_adaptive_offered || is_shown(Mode::Adaptive),
                Mode::NoiseCancellation | Mode::Transparency => true,
            })
            .collect()
    }
}
