use crate::{
    buds::{Buds, Charge, Mode, Part, Place},
    error::{Error, Result},
    packet::{
        ADAPTIVE_STRENGTH, ALLOWS_EVERY_MODE, ALLOWS_OFF, ASKS_FOR_NEWS, Battery, GREETING, IS_NO,
        MODE, Told, choosing,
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
    mode: Option<Mode>,
    wished: Option<(u32, Mode)>,
    wishes: u32,
    is_adaptive_offered: bool,
    is_off_refused: bool,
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
            Told::Other => {}
        }

        Ok(self.goes_on())
    }

    pub const fn hear_nothing(&mut self) -> &'static [&'static [u8]] {
        self.goes_on()
    }

    pub fn wish(&mut self, mode: Mode) -> Result<Wish> {
        if !self.modes().contains(&mode) {
            return Err(Error::NotOffered { mode });
        }

        self.wishes = self.wishes.wrapping_add(1);
        self.wished = Some((self.wishes, mode));

        Ok(Wish {
            number: self.wishes,
            packet: choosing(mode),
        })
    }

    pub fn give_up(&mut self, number: u32) {
        if self.wished.is_some_and(|(wished, _)| wished == number) {
            self.wished = None;
        }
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

        Buds {
            charges,
            mode: self.wished.map(|(_, mode)| mode).or(self.mode),
            modes: self.modes(),
        }
    }

    const fn goes_on(&mut self) -> &'static [&'static [u8]] {
        if std::mem::replace(&mut self.is_answered, true) {
            &[]
        } else {
            AFTER_THE_GREETING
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
        match which {
            MODE => {
                if let Some(mode) = Mode::of(value) {
                    self.mode = Some(mode);
                    self.wished = None;
                }
            }

            ADAPTIVE_STRENGTH => self.is_adaptive_offered = true,
            ALLOWS_OFF => self.is_off_refused = value == IS_NO,
            _ => {}
        }
    }

    fn place_of(&self, part: Part) -> Option<Place> {
        let leads = self.leads.filter(|_| part.is_a_bud())?;
        let [leading, other] = self.places;

        if part == leads { leading } else { other }
    }

    fn modes(&self) -> Vec<Mode> {
        if self.mode.is_none() {
            return Vec::new();
        }

        let wished = self.wished.map(|(_, mode)| mode);
        let is_shown = |mode| self.mode == Some(mode) || wished == Some(mode);

        Mode::ALL
            .into_iter()
            .filter(|mode| match mode {
                Mode::Off => !self.is_off_refused || is_shown(Mode::Off),
                Mode::Adaptive => self.is_adaptive_offered || is_shown(Mode::Adaptive),
                Mode::NoiseCancellation | Mode::Transparency => true,
            })
            .collect()
    }
}
