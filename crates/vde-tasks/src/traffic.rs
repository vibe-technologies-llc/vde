use std::{
    thread,
    time::{Duration, Instant},
};

use vde_toolkit::{Awaited, Post};
use vde_work::{TrafficTrouble, allows_traffic};

use crate::{app::Message, words};

#[derive(Default)]
pub struct Traffic {
    pub is_allowed: bool,
    pub turning: Awaited,
    pub is_asked: bool,
    trouble: Option<TrafficTrouble>,
    looked_at: Option<Instant>,
    known_since: Option<Instant>,
}

impl Traffic {
    pub const fn is_shown(&self) -> bool {
        self.is_allowed && self.trouble.is_none()
    }

    pub const fn could_not_be_counted(&self) -> bool {
        self.is_allowed && self.trouble.is_some()
    }

    pub fn is_wanted(&mut self, is_looked_at: bool, is_put_away: bool) -> bool {
        const KEPT_FOR: Duration = Duration::from_secs(10);

        if is_put_away || !self.is_shown() {
            self.looked_at = None;
            return false;
        }

        if is_looked_at {
            self.looked_at = Some(Instant::now());
        }

        self.looked_at.is_some_and(|at| at.elapsed() < KEPT_FOR)
    }

    pub fn is_seen(&mut self, at: Instant, is_known: bool, trouble: Option<TrafficTrouble>) {
        self.known_since = is_known.then(|| self.known_since.unwrap_or(at));
        self.trouble = self.trouble.or(trouble);
    }

    pub fn known_for(&self, now: Instant) -> Option<Duration> {
        self.known_since
            .map(|since| now.saturating_duration_since(since))
    }

    pub fn is_turned(&mut self, is_allowed: bool) {
        self.turning.end();
        self.trouble = None;
        self.is_allowed = is_allowed;
    }
}

pub fn is_turned(is_allowed: bool, post: Post<Message>) {
    thread::spawn(move || {
        let done = if cfg!(test) {
            Err(TrafficTrouble::NoHelper)
        } else {
            allows_traffic(is_allowed)
        };

        post.send(Message::NetworkOfAppsTurned(is_allowed, done));
    });
}

pub const fn told_of(trouble: TrafficTrouble) -> Option<fn() -> &'static str> {
    match trouble {
        TrafficTrouble::Dismissed => None,
        TrafficTrouble::NotAllowed => Some(words::password_did_not_allow),
        TrafficTrouble::NoHelper | TrafficTrouble::NobodyAsks => Some(words::no_helper),

        TrafficTrouble::NotTurnedOn | TrafficTrouble::NotCounted | TrafficTrouble::NotKept => {
            Some(words::network_of_apps_not_measured)
        }
    }
}
