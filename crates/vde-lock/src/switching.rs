use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_status::{Awaiting, SigningIn};

use crate::{finger::Finger, security_key::SecurityKeyWay};

type Screen = Box<dyn Fn(Stands) -> bool + Send>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stands {
    pub is_offered: bool,
    pub is_asking: bool,
    pub has_failed: bool,
}

#[derive(Default)]
struct Current {
    turn: u64,
    stands: Stands,
    is_covered: bool,
    is_opened: bool,
    wished_at: Option<Instant>,
    has_left: bool,
    is_behind: bool,
    screens: Vec<Screen>,
    awaiting: Option<Awaiting>,
}

#[derive(Clone)]
struct Readers {
    finger: Arc<Finger>,
    security_key: Arc<SecurityKeyWay>,
}

pub struct Switching {
    door: SigningIn,
    readers: Readers,
    current: Arc<Mutex<Current>>,
}

impl Current {
    fn tells(&mut self) {
        let stands = self.stands;

        self.screens.retain(|screen| screen(stands));
    }

    const fn keeps_the_readers_away(&self) -> bool {
        self.stands.is_asking || self.has_left || self.is_behind
    }
}

impl Readers {
    fn are_kept_away(&self, are_away: bool) {
        self.finger.is_kept_away(are_away);
        self.security_key.is_kept_away(are_away);
    }
}

impl Switching {
    pub fn new(door: SigningIn, finger: Arc<Finger>, security_key: Arc<SecurityKeyWay>) -> Self {
        Self {
            door,
            readers: Readers {
                finger,
                security_key,
            },
            current: Arc::default(),
        }
    }

    pub fn begins(&self, opens: impl Fn() + Send + 'static) -> u64 {
        let turn = {
            let mut current = self.current.lock();

            current.turn += 1;
            current.stands = Stands::default();
            current.is_covered = false;
            current.is_opened = false;
            current.wished_at = None;
            current.screens.clear();
            current.awaiting = Some(self.door.awaits_the_opening(opens));
            current.turn
        };
        let (door, current) = (self.door.clone(), Arc::clone(&self.current));

        thread::spawn(move || {
            let is_offered = door.offers_another();
            let mut current = current.lock();

            if current.turn == turn {
                current.stands.is_offered = is_offered;
                current.tells();
            }
        });

        turn
    }

    pub fn is_covered(&self, now: Instant) {
        const ASKED_FOR_WITHIN: Duration = Duration::from_secs(5);

        let is_wished = {
            let mut current = self.current.lock();

            current.is_covered = true;
            current
                .wished_at
                .take()
                .is_some_and(|at| now.duration_since(at) < ASKED_FOR_WITHIN)
        };

        if is_wished {
            self.asks();
        }
    }

    pub fn another_is_wanted(&self, now: Instant) {
        let is_covered = {
            let mut current = self.current.lock();

            if !current.is_covered {
                current.wished_at = Some(now);
            }

            current.is_covered
        };

        if is_covered {
            self.asks();
        }
    }

    pub fn opens(&self) -> bool {
        let mut current = self.current.lock();

        if current.stands.is_asking {
            return false;
        }

        current.is_opened = true;
        current.wished_at = None;
        current.has_left = false;
        true
    }

    pub fn is_signed_in_anew(&self) {
        self.current.lock().stands.is_asking = false;
    }

    pub fn ends(&self, turn: u64) {
        let awaiting = {
            let mut current = self.current.lock();

            if current.turn != turn {
                return;
            }

            current.is_covered = false;
            current.wished_at = None;
            current.screens.clear();
            current.awaiting.take()
        };

        drop(awaiting);
    }

    pub fn shows_on(&self, screen: impl Fn(Stands) -> bool + Send + 'static) {
        let mut current = self.current.lock();

        screen(current.stands);
        current.screens.push(Box::new(screen));
    }

    pub fn is_asking(&self) -> bool {
        self.current.lock().stands.is_asking
    }

    pub fn keeps_the_readers_away(&self) -> bool {
        self.current.lock().keeps_the_readers_away()
    }

    pub fn is_in_front(&self, is_in_front: bool) {
        let mut current = self.current.lock();

        current.is_behind = !is_in_front;

        if is_in_front {
            current.has_left = false;
            current.stands.has_failed = false;
            current.tells();
        }

        self.readers.are_kept_away(current.keeps_the_readers_away());
    }

    pub fn someone_is_here(&self) {
        let mut current = self.current.lock();

        if current.has_left || current.is_behind {
            current.has_left = false;
            current.is_behind = false;
            self.readers.are_kept_away(current.keeps_the_readers_away());
        }
    }

    fn asks(&self) {
        let turn = {
            let mut current = self.current.lock();

            if current.stands.is_asking || current.is_opened {
                return;
            }

            current.stands.is_asking = true;
            current.stands.has_failed = false;
            current.tells();
            self.readers.are_kept_away(true);
            current.turn
        };
        let (door, current) = (self.door.clone(), Arc::clone(&self.current));
        let readers = self.readers.clone();

        thread::spawn(move || {
            let shown = door.brings_the_login_screen();
            let mut current = current.lock();

            current.stands.is_asking = false;

            if let Err(error) = &shown {
                eprintln!("vde-lock: nobody else can sign in: {error}");
            }

            if current.turn == turn {
                current.stands.has_failed = shown.is_err();
                current.has_left = shown.is_ok();
                current.tells();
            }

            readers.are_kept_away(current.keeps_the_readers_away());
        });
    }
}

#[cfg(test)]
pub mod tests;
