use std::{fs, path::PathBuf, sync::Arc, time::Duration};

use parking_lot::Mutex;
use vde_config::{Rest, replaced};
use vde_core::Secret;
use vde_password::{Person, SecurityKey, SecurityKeys, hex, unhex};
use vde_status::{KeyStands, KeyWink, Keyholes, KeysWatching};
use vde_toolkit::wayland::Idle;

type Screen = Box<dyn Fn(KeyStands) -> bool + Send>;

type Opens = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone)]
pub struct Door {
    pub keyholes: Keyholes,
    pub keys: SecurityKeys,
    pub person: Person,
    pub counts: Option<PathBuf>,
}

#[derive(Default)]
struct Current {
    turn: u64,
    opens: Option<Opens>,
    is_covered: bool,
    is_asleep: bool,
    is_kept_away: bool,
    rests_after: Option<Duration>,
    watching: Option<KeysWatching>,
    idle: Option<Idle>,
    screens: Vec<Screen>,
    stands: KeyStands,
}

pub struct SecurityKeyWay {
    door: Option<Door>,
    heeds_who_is_there: bool,
    current: Arc<Mutex<Current>>,
}

impl Door {
    fn kept(&self) -> Vec<SecurityKey> {
        let seen = self.counts.as_ref().map_or_else(Vec::new, counts_in);

        let mut kept = self
            .keys
            .of(&self.person)
            .inspect_err(|error| eprintln!("vde-lock: {error}"))
            .unwrap_or_default();

        for key in &mut kept {
            key.count = seen
                .iter()
                .filter(|(credential, _)| *credential == key.credential)
                .fold(key.count, |most, (_, count)| most.max(*count));
        }

        kept
    }

    fn remembers(&self, credential: &[u8], count: u32) {
        let Some(counts) = &self.counts else {
            return;
        };

        if count == 0 {
            return;
        }

        let mut seen = counts_in(counts);

        seen.retain(|(known, _)| known != credential);
        seen.push((credential.to_vec(), count));

        let said: String = seen
            .iter()
            .map(|(credential, count)| format!("{} {count}\n", hex(credential)))
            .collect();

        if let Err(error) = replaced(counts, &said) {
            eprintln!("vde-lock: how far a security key counted is not kept: {error}");
        }
    }
}

impl Current {
    fn says(&mut self, stands: KeyStands) {
        self.stands = stands;
        self.screens.retain(|screen| screen(stands));
    }

    const fn lets_go(&self) -> bool {
        self.is_asleep || self.is_kept_away
    }

    fn rests_once_idle(&self, after: Option<Duration>) {
        if let Some(idle) = &self.idle {
            idle.after(after);
        }
    }
}

impl SecurityKeyWay {
    pub fn new(door: Option<Door>) -> Self {
        Self {
            door,
            heeds_who_is_there: false,
            current: Arc::default(),
        }
    }

    pub const fn heeds_who_is_there(mut self) -> Self {
        self.heeds_who_is_there = true;
        self
    }

    pub fn begins(&self, opens: impl Fn() + Send + Sync + 'static) -> u64 {
        let mut current = self.current.lock();

        forgets(&mut current);
        current.turn += 1;
        current.opens = Some(Arc::new(opens));
        current.turn
    }

    pub fn is_covered(&self) {
        let mut current = self.current.lock();

        current.is_covered = true;
        self.follows(&mut current);
    }

    pub fn is_rested_by(&self, rest: &Rest, on_battery: bool) {
        const ONCE_LOCKED: Duration = Duration::from_secs(60);

        let rests_after = rest
            .darkens_on(on_battery)
            .map(|after| after.min(ONCE_LOCKED));
        let mut current = self.current.lock();

        if std::mem::replace(&mut current.rests_after, rests_after) != rests_after
            && current.watching.is_some()
        {
            current.rests_once_idle(rests_after);
        }
    }

    #[cfg(test)]
    pub fn rests_after(&self) -> Option<Duration> {
        self.current.lock().rests_after
    }

    pub fn sleeps(&self, is_asleep: bool) {
        self.changes(|current| current.is_asleep = is_asleep);
    }

    pub fn is_kept_away(&self, is_kept_away: bool) {
        self.changes(|current| current.is_kept_away = is_kept_away);
    }

    fn changes(&self, change: impl FnOnce(&mut Current)) {
        let mut current = self.current.lock();

        let let_go = current.lets_go();

        change(&mut current);

        let lets_go = current.lets_go();

        if let Some(watching) = current.watching.as_ref().filter(|_| lets_go != let_go) {
            watching.sleeps(lets_go);

            if !lets_go {
                current.rests_once_idle(current.rests_after);
            }
        }
    }

    pub fn shows_on(&self, screen: impl Fn(KeyStands) -> bool + Send + 'static) {
        let mut current = self.current.lock();

        screen(current.stands);
        current.screens.push(Box::new(screen));
    }

    pub fn tries_pin(&self, pin: Secret) {
        if let Some(watching) = &self.current.lock().watching {
            watching.tries_pin(pin);
        }
    }

    pub fn ends(&self, turn: u64) {
        let mut current = self.current.lock();

        if current.turn == turn {
            forgets(&mut current);
        }
    }

    fn follows(&self, current: &mut Current) {
        let (Some(door), Some(opens)) = (&self.door, &current.opens) else {
            return;
        };

        if !current.is_covered || current.watching.is_some() {
            return;
        }

        let (opens, shared, turn) = (Arc::clone(opens), Arc::clone(&self.current), current.turn);
        let (reads, writes) = (door.clone(), door.clone());
        let heeded = self.heeds_who_is_there.then(|| Arc::clone(&self.current));

        current.watching = door.keyholes.watched(
            move || {
                let kept = reads.kept();

                if let Some(heeded) = heeded.filter(|_| !kept.is_empty()) {
                    rests_with_the_screens(&heeded);
                }

                kept
            },
            move |wink| match wink {
                KeyWink::Stands(stands) => {
                    let mut current = shared.lock();

                    if current.turn == turn {
                        current.says(stands);
                    }
                }

                KeyWink::Opens {
                    credential, count, ..
                } => {
                    opens();
                    writes.remembers(&credential, count);
                }
            },
        );

        if let Some(watching) = &current.watching
            && current.lets_go()
        {
            watching.sleeps(true);
        }

        current.rests_once_idle(current.rests_after);
    }
}

fn forgets(current: &mut Current) {
    current.opens = None;
    current.is_covered = false;
    current.screens.clear();
    current.stands = KeyStands::Silent;

    if current.watching.take().is_some() {
        current.rests_once_idle(None);
    }
}

fn rests_with_the_screens(shared: &Arc<Mutex<Current>>) {
    let mut current = shared.lock();

    if current.idle.is_none() {
        let heard = Arc::clone(shared);
        let idle = Idle::watched(move |is_idle| {
            if let Some(watching) = &heard.lock().watching {
                watching.rests(is_idle);
            }

            true
        });

        current.idle = idle
            .inspect_err(|error| eprintln!("vde-lock: security keys do not rest: {error}"))
            .ok();
    }

    current.rests_once_idle(current.rests_after);
}

fn counts_in(path: &PathBuf) -> Vec<(Vec<u8>, u32)> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let (credential, count) = line.split_once(' ')?;

            Some((unhex(credential)?, count.parse().ok()?))
        })
        .collect()
}
