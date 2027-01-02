use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

use vde_status::Uevents;
use vde_work::{MouseDone, MouseErrand, MouseTrouble, mice_does};

const SETTLE_DELAY: Duration = Duration::from_millis(250);

type Ask = dyn Fn(&MouseErrand) -> Result<MouseDone, MouseTrouble> + Send + Sync;
type Watch = dyn Fn(Box<dyn Fn() -> bool + Send + 'static>) -> Option<Watching> + Send + Sync;

pub struct Watching {
    stopped: Arc<AtomicBool>,
}

impl Watching {
    pub fn flag() -> (Self, Arc<AtomicBool>) {
        let stopped = Arc::new(AtomicBool::new(false));

        (
            Self {
                stopped: Arc::clone(&stopped),
            },
            stopped,
        )
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
    }
}

#[derive(Clone)]
pub struct Door {
    ask: Arc<Ask>,
    watch: Arc<Watch>,
    order: Arc<AtomicU64>,
}

impl Door {
    pub fn of_this_computer() -> Self {
        Self::through(mice_does, watch_hidraw)
    }

    pub fn through(
        ask: impl Fn(&MouseErrand) -> Result<MouseDone, MouseTrouble> + Send + Sync + 'static,
        watch: impl Fn(Box<dyn Fn() -> bool + Send + 'static>) -> Option<Watching>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        Self {
            ask: Arc::new(ask),
            watch: Arc::new(watch),
            order: Arc::default(),
        }
    }

    pub fn next_number(&self) -> u64 {
        self.order.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub fn ask(&self, errand: &MouseErrand) -> Result<MouseDone, MouseTrouble> {
        (self.ask)(errand)
    }

    pub fn watch(&self, on_change: impl Fn() -> bool + Send + 'static) -> Option<Watching> {
        (self.watch)(Box::new(on_change))
    }
}

fn watch_hidraw(on_change: Box<dyn Fn() -> bool + Send + 'static>) -> Option<Watching> {
    let events = Uevents::heard_once_udev_is_done()
        .or_else(|_| Uevents::heard())
        .ok()?;
    let (watching, stopped) = Watching::flag();

    thread::spawn(move || {
        while !stopped.load(Ordering::Relaxed) {
            if events.wait_for("hidraw", None).is_err() {
                return;
            }

            if stopped.load(Ordering::Relaxed) {
                return;
            }

            thread::sleep(SETTLE_DELAY);

            let _ = events.has_heard_of("hidraw");

            if stopped.load(Ordering::Relaxed) || !on_change() {
                return;
            }
        }
    });

    Some(watching)
}
