use std::{net::Shutdown, os::unix::net::UnixStream, sync::Arc};

use parking_lot::Mutex;
use vde_core::Secret;
use vde_password::Person;

use crate::desktops::Found;

#[derive(Clone, Debug)]
pub enum Proof {
    Password {
        typed: Secret,
        former: Option<Secret>,
    },
    WithoutAPassword,
    NotAskedFor,
}

#[derive(Debug)]
pub struct Chosen {
    pub person: Person,
    pub found: Found,
    pub proof: Proof,
}

#[derive(Clone, Debug, Default)]
pub struct Threshold(Arc<Mutex<Awaited>>);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turn(u64);

#[derive(Debug, Default)]
struct Awaited {
    turn: Turn,
    asks: Option<UnixStream>,
    is_crossed: bool,
    chosen: Option<Chosen>,
}

impl Threshold {
    pub fn awaits_one(&self) {
        let mut awaited = self.0.lock();

        let turn = Turn(awaited.turn.0 + 1);

        if let Some(asks) = awaited.asks.take() {
            let _ = asks.shutdown(Shutdown::Both);
        }

        *awaited = Awaited {
            turn,
            ..Awaited::default()
        };
    }

    pub fn asked_by(&self, asks: Option<UnixStream>) -> Turn {
        let mut awaited = self.0.lock();

        awaited.asks = asks;
        awaited.turn
    }

    pub fn crossed(&self, turn: Turn, chosen: Chosen) -> bool {
        let mut awaited = self.0.lock();

        let may_cross = awaited.turn == turn && !awaited.is_crossed;

        if may_cross {
            awaited.is_crossed = true;
            awaited.chosen = Some(chosen);
        }

        may_cross
    }

    pub fn who_crossed(&self) -> Option<Chosen> {
        let mut awaited = self.0.lock();

        awaited.is_crossed = true;
        awaited.chosen.take()
    }
}

#[cfg(test)]
mod tests {
    use std::{io::Read, os::unix::net::UnixStream};

    use vde_core::Secret;
    use vde_greet::Desktop;
    use vde_password::People;

    use super::{Chosen, Proof, Threshold};
    use crate::desktops::Found;

    fn chosen(name: &str) -> Chosen {
        Chosen {
            person: People::read(&format!("{name}:x:1000:1000::/home/{name}:/bin/sh"))
                .named(name)
                .unwrap()
                .clone(),
            found: Found {
                desktop: Desktop {
                    id: "vde".to_owned(),
                    name: "VDE".to_owned(),
                    speaks_x11: false,
                },
                begins_with: "/usr/bin/vde-session".to_owned(),
                names: "VDE".to_owned(),
            },
            proof: Proof::Password {
                typed: Secret::of("right"),
                former: None,
            },
        }
    }

    #[test]
    fn one_login_screen_lets_one_person_in_and_what_it_granted_goes_with_it() {
        let threshold = Threshold::default();

        threshold.awaits_one();

        let turn = threshold.asked_by(None);

        assert!(threshold.crossed(turn, chosen("ada")));
        assert!(!threshold.crossed(turn, chosen("ada")));
        assert_eq!(threshold.who_crossed().unwrap().person.name, "ada");
        assert!(threshold.who_crossed().is_none());
        assert!(!threshold.crossed(turn, chosen("ada")));

        threshold.awaits_one();

        assert!(!threshold.crossed(turn, chosen("ada")));
        assert!(threshold.who_crossed().is_none());
    }

    #[test]
    fn who_still_asks_from_an_earlier_login_screen_is_cut_off() {
        let threshold = Threshold::default();
        let (ours, mut theirs) = UnixStream::pair().unwrap();

        threshold.awaits_one();
        threshold.asked_by(Some(ours.try_clone().unwrap()));
        threshold.awaits_one();

        assert_eq!(theirs.read(&mut [0; 1]).unwrap(), 0);
    }
}
