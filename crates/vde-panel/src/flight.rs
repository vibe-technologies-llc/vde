use vde_toolkit::{Awaited, config::Aeroplane};

use crate::words;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Antenna {
    Wifi,
    Bluetooth,
    Broadband,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Antennas {
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub broadband: Option<bool>,
}

#[derive(Debug, Default)]
pub struct Flight {
    before: Option<Aeroplane>,
    left: Option<Aeroplane>,
    is_taking_off: bool,
    awaited: Awaited,
}

impl Antennas {
    pub fn are_any(&self) -> bool {
        self.each().iter().any(|(_, is_on)| is_on.is_some())
    }

    fn are_all_off(&self) -> bool {
        self.each().iter().all(|(_, is_on)| *is_on != Some(true))
    }

    const fn each(&self) -> [(Antenna, Option<bool>); 3] {
        [
            (Antenna::Wifi, self.wifi),
            (Antenna::Bluetooth, self.bluetooth),
            (Antenna::Broadband, self.broadband),
        ]
    }

    const fn of(&self, antenna: Antenna) -> Option<bool> {
        match antenna {
            Antenna::Wifi => self.wifi,
            Antenna::Bluetooth => self.bluetooth,
            Antenna::Broadband => self.broadband,
        }
    }
}

impl Flight {
    pub fn remembered(&mut self, before: Option<Aeroplane>) {
        if !self.is_taking_off {
            self.before = before;
        }
    }

    pub const fn to_be_kept(&self) -> Option<Aeroplane> {
        self.before
    }

    pub const fn awaited(&self) -> &Awaited {
        &self.awaited
    }

    pub fn is_on(&self, now: Antennas) -> bool {
        self.before
            .is_some_and(|before| self.is_taking_off || !has_landed(before, now))
    }

    pub fn turn(
        &mut self,
        is_on: bool,
        now: Antennas,
        gives_up: impl FnOnce(u64) + Send + 'static,
    ) -> Vec<(Antenna, bool)> {
        let turned = self.turned(is_on, now);

        if turned.is_empty() {
            self.awaited.end();
        } else {
            self.awaited
                .begin_and_wait((is_on, !is_on), Awaited::PATIENCE, gives_up);
        }

        turned
    }

    pub fn gives_up(&mut self, attempt: u64, now: Antennas) -> bool {
        let has_failed = self
            .awaited
            .fail(attempt, words::aeroplane_not_responding());

        has_failed && self.goes_back(now)
    }

    pub fn is_refused(&mut self, why: String, now: Antennas) -> bool {
        self.awaited.fail_now(why) && self.goes_back(now)
    }

    fn goes_back(&mut self, now: Antennas) -> bool {
        self.is_taking_off = false;

        let before = self.left.take().or(self.before);

        self.before = before.filter(|_| now.are_all_off());

        true
    }

    fn turned(&mut self, is_on: bool, now: Antennas) -> Vec<(Antenna, bool)> {
        self.left = None;

        if is_on {
            self.before = Some(Aeroplane {
                wifi: now.wifi == Some(true),
                bluetooth: now.bluetooth == Some(true),
                broadband: now.broadband == Some(true),
            });
            self.is_taking_off = !now.are_all_off();

            return now
                .each()
                .into_iter()
                .filter(|(_, is_on)| *is_on == Some(true))
                .map(|(antenna, _)| (antenna, false))
                .collect();
        }

        self.is_taking_off = false;

        let Some(before) = self.before.take() else {
            return Vec::new();
        };

        self.left = Some(before);

        were_on(before)
            .into_iter()
            .filter(|antenna| now.of(*antenna) == Some(false))
            .map(|antenna| (antenna, true))
            .collect()
    }

    pub fn hear(&mut self, now: Antennas) -> bool {
        if self.is_taking_off {
            self.is_taking_off = !now.are_all_off();

            if !self.is_taking_off {
                self.awaited.hear(true);
            }

            return false;
        }

        if self.left.is_some_and(|before| has_landed(before, now)) {
            self.left = None;
            self.awaited.hear(false);
        }

        let has_ended = self.before.is_some_and(|before| has_landed(before, now));

        if has_ended {
            self.before = None;
        }

        has_ended
    }
}

fn were_on(before: Aeroplane) -> Vec<Antenna> {
    [
        (Antenna::Wifi, before.wifi),
        (Antenna::Bluetooth, before.bluetooth),
        (Antenna::Broadband, before.broadband),
    ]
    .into_iter()
    .filter(|(_, was_on)| *was_on)
    .map(|(antenna, _)| antenna)
    .collect()
}

fn has_landed(before: Aeroplane, now: Antennas) -> bool {
    let were_on = were_on(before);

    if were_on.is_empty() {
        return !now.are_all_off();
    }

    were_on
        .into_iter()
        .all(|antenna| now.of(antenna) == Some(true))
}

#[cfg(test)]
mod tests {
    use vde_toolkit::config::Aeroplane;

    use super::{Antenna, Antennas, Flight};

    fn antennas(wifi: bool, bluetooth: bool) -> Antennas {
        Antennas {
            wifi: Some(wifi),
            bluetooth: Some(bluetooth),
            broadband: None,
        }
    }

    #[test]
    fn aeroplane_mode_turns_off_what_is_on_and_turns_it_on_again() {
        let mut flight = Flight::default();

        assert_eq!(
            flight.turn(true, antennas(true, false), drop),
            [(Antenna::Wifi, false)]
        );
        assert!(flight.is_on(antennas(true, false)));
        assert!(!flight.hear(antennas(true, false)));
        assert!(!flight.hear(antennas(false, false)));
        assert!(flight.is_on(antennas(false, false)));
        assert_eq!(
            flight.turn(false, antennas(false, false), drop),
            [(Antenna::Wifi, true)]
        );
        assert!(!flight.is_on(antennas(false, false)));
        assert_eq!(flight.to_be_kept(), None);
    }

    #[test]
    fn what_was_on_before_is_kept_while_one_of_them_is_turned_on_by_hand() {
        let mut flight = Flight::default();

        flight.turn(true, antennas(true, true), drop);
        flight.hear(antennas(false, false));

        assert!(!flight.hear(antennas(true, false)));
        assert!(flight.is_on(antennas(true, false)));
        assert_eq!(
            flight.turn(false, antennas(true, false), drop),
            [(Antenna::Bluetooth, true)]
        );
    }

    #[test]
    fn aeroplane_mode_is_over_once_everything_it_turned_off_is_on_again() {
        let mut flight = Flight::default();

        flight.turn(true, antennas(true, true), drop);
        flight.hear(antennas(false, false));

        assert!(flight.hear(antennas(true, true)));
        assert!(!flight.is_on(antennas(true, true)));
        assert_eq!(flight.to_be_kept(), None);
    }

    #[test]
    fn aeroplane_mode_with_every_radio_off_already_lasts_until_one_is_turned_on() {
        let mut flight = Flight::default();

        assert!(flight.turn(true, antennas(false, false), drop).is_empty());
        assert!(flight.is_on(antennas(false, false)));
        assert!(flight.hear(antennas(false, true)));
    }

    #[test]
    fn what_was_remembered_from_before_a_restart_is_restored() {
        let mut flight = Flight::default();

        flight.remembered(Some(Aeroplane {
            wifi: true,
            bluetooth: true,
            broadband: true,
        }));

        assert!(flight.is_on(antennas(false, false)));
        assert_eq!(
            flight.turn(false, antennas(false, false), drop),
            [(Antenna::Wifi, true), (Antenna::Bluetooth, true)]
        );
    }

    #[test]
    fn a_computer_without_radios_has_none() {
        assert!(!Antennas::default().are_any());
        assert!(antennas(false, false).are_any());
    }

    #[test]
    fn it_works_until_every_antenna_did_what_was_asked() {
        let mut flight = Flight::default();

        flight.turn(true, antennas(true, true), drop);

        assert!(flight.awaited().is_working());

        flight.hear(antennas(false, true));

        assert!(flight.awaited().is_working());

        flight.hear(antennas(false, false));

        assert!(!flight.awaited().is_working());

        flight.turn(false, antennas(false, false), drop);
        flight.hear(antennas(true, false));

        assert!(flight.awaited().is_working());

        flight.hear(antennas(true, true));

        assert!(!flight.awaited().is_working());
    }

    #[test]
    fn it_goes_back_and_says_why_once_nothing_came() {
        let on = antennas(true, true);
        let off = antennas(false, false);
        let mut flight = Flight::default();

        flight.turn(true, on, drop);

        assert!(flight.gives_up(1, on));
        assert!(!flight.is_on(on) && flight.awaited().failed().is_some());

        flight.turn(true, on, drop);
        flight.hear(off);
        flight.turn(false, off, drop);

        assert!(!flight.is_on(off));
        assert!(flight.gives_up(3, off));
        assert!(flight.is_on(off));
    }

    #[test]
    fn a_refusal_is_said_at_once_and_only_while_something_is_waited_for() {
        let on = antennas(true, true);
        let mut flight = Flight::default();

        assert!(!flight.is_refused("Not allowed".to_owned(), on));

        flight.turn(true, on, drop);

        assert!(flight.is_refused("Not allowed".to_owned(), on));
        assert_eq!(flight.awaited().failed(), Some("Not allowed"));
        assert!(!flight.is_on(on));
    }
}
