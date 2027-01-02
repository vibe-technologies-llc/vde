use std::{sync::Arc, time::Duration};

use parking_lot::Mutex;
use vde_config::Rest;
use vde_status::{Fprint, Touched, Watching, Wink};
use vde_toolkit::wayland::Idle;

type Screen = Box<dyn Fn(Touched) -> bool + Send>;

type Opens = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct Current {
    turn: u64,
    opens: Option<Opens>,
    is_covered: bool,
    is_wanted: bool,
    is_kept_away: bool,
    rests_after: Option<Duration>,
    watching: Option<Watching>,
    screens: Vec<Screen>,
    stands: Touched,
}

pub struct Finger {
    door: Option<Fprint>,
    idle: Option<Idle>,
    current: Arc<Mutex<Current>>,
}

impl Current {
    fn says(&mut self, touched: Touched) {
        self.stands = touched;
        self.screens.retain(|screen| screen(touched));
    }
}

impl Finger {
    pub fn new(door: Option<Fprint>) -> Self {
        Self {
            door,
            idle: None,
            current: Arc::default(),
        }
    }

    pub fn heeds_who_is_there(mut self) -> Self {
        let current = Arc::clone(&self.current);
        let idle = Idle::watched(move |is_idle| {
            if let Some(watching) = &current.lock().watching {
                watching.rests(is_idle);
            }

            true
        });

        self.idle = idle
            .inspect_err(|error| {
                eprintln!("vde-lock: the reader of fingers does not rest: {error}");
            })
            .ok();
        self
    }

    pub fn begins(&self, opens: impl Fn() + Send + Sync + 'static) -> u64 {
        let mut current = self.current.lock();

        self.forgets(&mut current);
        current.turn += 1;
        current.opens = Some(Arc::new(opens));
        current.turn
    }

    pub fn is_kept_away(&self, is_kept_away: bool) {
        let mut current = self.current.lock();

        current.is_kept_away = is_kept_away;
        self.follows(&mut current);
    }

    pub fn is_covered(&self) {
        let mut current = self.current.lock();

        current.is_covered = true;
        self.follows(&mut current);
    }

    pub fn is_wanted(&self, rest: &Rest, on_battery: bool) {
        const ONCE_LOCKED: Duration = Duration::from_secs(60);

        let rests_after = rest
            .darkens_on(on_battery)
            .map(|after| after.min(ONCE_LOCKED));
        let mut current = self.current.lock();

        let rests_otherwise = current.rests_after != rests_after;

        current.is_wanted = rest.finger_opens;
        current.rests_after = rests_after;
        self.follows(&mut current);

        if rests_otherwise && current.watching.is_some() {
            self.rests_once_idle(rests_after);
        }
    }

    #[cfg(test)]
    pub fn rests_after(&self) -> Option<Duration> {
        self.current.lock().rests_after
    }

    pub fn shows_on(&self, screen: impl Fn(Touched) -> bool + Send + 'static) {
        let mut current = self.current.lock();

        screen(current.stands);
        current.screens.push(Box::new(screen));
    }

    pub fn ends(&self, turn: u64) {
        let mut current = self.current.lock();

        if current.turn == turn {
            self.forgets(&mut current);
        }
    }

    fn forgets(&self, current: &mut Current) {
        current.opens = None;
        current.is_covered = false;
        current.screens.clear();
        current.stands = Touched::Silent;

        if current.watching.take().is_some() {
            self.rests_once_idle(None);
        }
    }

    fn follows(&self, current: &mut Current) {
        let is_wanted = current.is_wanted && !current.is_kept_away;

        if let Some(watching) = &current.watching {
            watching.is_wanted(is_wanted);
            return;
        }

        let (Some(door), Some(opens)) = (&self.door, &current.opens) else {
            return;
        };

        if !current.is_covered || !is_wanted {
            return;
        }

        let (opens, shared, idle) = (
            Arc::clone(opens),
            Arc::clone(&self.current),
            self.idle.clone(),
        );
        let turn = current.turn;

        current.watching = Some(door.watched(move |wink| match wink {
            Wink::Stands(touched) => {
                if touched == Touched::Matched {
                    opens();
                }

                let mut current = shared.lock();

                if current.turn == turn {
                    current.says(touched);
                }
            }

            Wink::Woke => {
                if let Some(idle) = &idle {
                    idle.after(shared.lock().rests_after);
                }
            }
        }));
        self.rests_once_idle(current.rests_after);
    }

    fn rests_once_idle(&self, after: Option<Duration>) {
        if let Some(idle) = &self.idle {
            idle.after(after);
        }
    }
}
