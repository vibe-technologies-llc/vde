use std::{
    sync::{Arc, mpsc::Sender},
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_greet::{Ending, NotShown, ToASession};
use vde_password::Person;

use crate::{
    error::{Error, Result},
    handing::Held,
    run::CONSOLES,
    signed_in::SignedIn,
    threshold::{Chosen, Proof},
};

const TEXT_CONSOLE: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Elsewhere {
    pub number: u32,
    pub console: u32,
    pub is_graphical: bool,
}

#[derive(Debug)]
pub enum Event {
    Asks {
        console: u32,
        answers: Sender<ToASession>,
    },
    ScreenEnded {
        chosen: Option<Chosen>,
    },
    SessionEnded {
        console: u32,
        ending: Ending,
    },
}

#[derive(Clone, Copy, Debug)]
struct Screen {
    console: u32,
    began: Instant,
    is_renewed: bool,
}

#[derive(Debug)]
pub struct Seating<M> {
    machine: M,
    signed_in: SignedIn,
    last: Arc<Mutex<Option<Ending>>>,
    screen: Option<Screen>,
    ended_at_once: u32,
    asked_at: Option<Instant>,
    locked_itself: Option<u32>,
}

pub trait Machine {
    fn front_console(&self) -> Option<u32>;

    fn shows(&mut self, console: u32) -> bool;

    fn blanks(&mut self, console: u32);

    fn elsewhere(&self) -> Vec<Elsewhere>;

    fn begins_the_screen(&mut self, console: u32);

    fn ends_the_screen(&mut self);

    fn begins_a_session(&mut self, console: u32, chosen: Chosen);

    fn hands_over(&mut self, console: u32, person: &Person, held: Held);

    fn forgets_the_key(&mut self, number: u32);

    fn waits_before_another_try(&mut self);
}

impl<M: Machine> Seating<M> {
    pub fn new(machine: M, signed_in: SignedIn, last: Arc<Mutex<Option<Ending>>>) -> Self {
        Self {
            machine,
            signed_in,
            last,
            screen: None,
            ended_at_once: 0,
            asked_at: None,
            locked_itself: None,
        }
    }

    pub fn starts(&mut self, chosen: Option<Chosen>, now: Instant) -> Result<()> {
        if self.signed_in.is_empty() {
            match chosen {
                Some(chosen) => self.enters(chosen, None, now),
                None => self.brings_the_screen_or_goes_back(now),
            }

            return Ok(());
        }

        let is_left_blank = self
            .machine
            .front_console()
            .is_some_and(|front| CONSOLES.contains(&front) && !self.signed_in.holds(front));

        if is_left_blank {
            self.brings_the_screen_or_goes_back(now);
        }

        Ok(())
    }

    pub fn hears(&mut self, event: Event, now: Instant) -> Result<()> {
        match event {
            Event::Asks { console, answers } => {
                let _ = answers.send(self.asked_by(console, now));
            }

            Event::ScreenEnded { chosen } => return self.screen_ended(chosen, now),
            Event::SessionEnded { console, ending } => self.session_ended(console, ending, now),
        }

        Ok(())
    }

    fn asked_by(&mut self, console: u32, now: Instant) -> ToASession {
        const AT_MOST_EVERY: Duration = Duration::from_secs(2);

        let refused = |why| ToASession::NotShown(why);

        if self.machine.front_console() != Some(console) || !self.signed_in.holds(console) {
            return refused(NotShown::NotInFront);
        }

        if self
            .asked_at
            .is_some_and(|at| now.duration_since(at) < AT_MOST_EVERY)
        {
            return refused(NotShown::TooSoon);
        }

        self.asked_at = Some(now);
        self.locked_itself = Some(console);

        if self.screen.is_none() && self.free_console().is_none() {
            return refused(NotShown::NoFreeConsole);
        }

        if self.brings_the_screen(now) {
            return ToASession::Shown;
        }

        self.machine.shows(console);
        refused(NotShown::DidNotCome)
    }

    fn brings_the_screen(&mut self, now: Instant) -> bool {
        if let Some(screen) = self.screen {
            return self.machine.shows(screen.console);
        }

        let is_anybody_in = !self.signed_in.is_empty();
        let free = self
            .free_console()
            .or_else(|| (!is_anybody_in).then_some(*CONSOLES.start()));
        let Some(console) = free else {
            return false;
        };

        self.machine.blanks(console);

        if !self.machine.shows(console) && is_anybody_in {
            return false;
        }

        self.screen = Some(Screen {
            console,
            began: now,
            is_renewed: false,
        });
        self.machine.begins_the_screen(console);
        true
    }

    fn brings_the_screen_or_goes_back(&mut self, now: Instant) {
        if !self.brings_the_screen(now) {
            self.goes_back();
        }
    }

    fn goes_back(&mut self) {
        let console = self.locked_itself.unwrap_or(TEXT_CONSOLE);

        tracing::warn!(
            console,
            "there is no login screen, so this console is shown"
        );
        self.machine.shows(console);
    }

    fn free_console(&self) -> Option<u32> {
        let elsewhere = self.machine.elsewhere();

        CONSOLES.into_iter().find(|console| {
            !self.signed_in.holds(*console)
                && elsewhere.iter().all(|other| other.console != *console)
        })
    }

    fn screen_ended(&mut self, chosen: Option<Chosen>, now: Instant) -> Result<()> {
        const TOO_OFTEN: u32 = 5;
        const AT_ONCE: Duration = Duration::from_secs(20);

        let Some(screen) = self.screen.take() else {
            return Ok(());
        };

        if let Some(chosen) = chosen {
            self.ended_at_once = 0;
            self.enters(chosen, Some(screen.console), now);
            return Ok(());
        }

        if screen.is_renewed {
            self.brings_the_screen_or_goes_back(now);
            return Ok(());
        }

        let was_left = self.machine.front_console() != Some(screen.console);

        if was_left && !self.signed_in.is_empty() {
            return Ok(());
        }

        tracing::warn!("the login screen ended and is begun again");

        self.ended_at_once = if now.duration_since(screen.began) < AT_ONCE {
            self.ended_at_once + 1
        } else {
            0
        };

        if self.ended_at_once < TOO_OFTEN {
            self.machine.waits_before_another_try();
            self.brings_the_screen_or_goes_back(now);
            return Ok(());
        }

        self.ended_at_once = 0;

        if self.signed_in.is_empty() {
            self.machine.shows(TEXT_CONSOLE);
            return Err(Error::ScreenGaveUp);
        }

        self.goes_back();
        Ok(())
    }

    fn enters(&mut self, chosen: Chosen, freed: Option<u32>, now: Instant) {
        let number = chosen.person.number;

        if let Some(console) = self.signed_in.console_of(number) {
            self.comes_back(console, chosen, now);
            return;
        }

        let elsewhere = self
            .machine
            .elsewhere()
            .into_iter()
            .find(|other| other.number == number && other.is_graphical);

        if let Some(there) = elsewhere {
            if !self.machine.shows(there.console) {
                self.brings_the_screen_or_goes_back(now);
            }

            return;
        }

        let console = freed
            .filter(|console| !self.signed_in.holds(*console))
            .or_else(|| self.free_console())
            .unwrap_or(*CONSOLES.start());

        self.machine.blanks(console);
        self.machine.shows(console);
        self.signed_in.enters(console, &chosen.person.name, number);
        self.machine.begins_a_session(console, chosen);
    }

    fn comes_back(&mut self, console: u32, chosen: Chosen, now: Instant) {
        let is_in_front =
            self.machine.shows(console) && self.machine.front_console() == Some(console);

        if !is_in_front {
            self.brings_the_screen_or_goes_back(now);
            return;
        }

        self.locked_itself.take_if(|locked| *locked == console);

        match chosen.proof {
            Proof::Password { typed, former } => {
                let held = Held {
                    password: typed,
                    former,
                };

                self.machine.hands_over(console, &chosen.person, held);
                self.signed_in.opens(console);
            }

            Proof::WithoutAPassword => self.signed_in.opens(console),
            Proof::NotAskedFor => {}
        }
    }

    fn session_ended(&mut self, console: u32, ending: Ending, now: Instant) {
        let Some(number) = self.signed_in.leaves(console) else {
            return;
        };

        self.machine.forgets_the_key(number);
        self.locked_itself.take_if(|locked| *locked == console);

        let was_in_front = self.machine.front_console() == Some(console);

        if !was_in_front && !self.signed_in.is_empty() {
            return;
        }

        *self.last.lock() = Some(ending);

        match &mut self.screen {
            Some(screen) if was_in_front => {
                screen.is_renewed = true;
                self.machine.ends_the_screen();
            }

            Some(_) => {}
            None => self.brings_the_screen_or_goes_back(now),
        }
    }
}

#[cfg(test)]
mod tests;
