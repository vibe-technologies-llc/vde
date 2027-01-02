use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use smol::channel::{Receiver, Sender, bounded};
use vde_vault::{Attributes, Bytes, Item, Place, Sealing};
use vde_work::{Asked, Doing, Given};
use zbus::{Connection, OwnedObjectPath, OwnedVariant, Variant};

use crate::{
    askers::{self, Askers},
    error::{NotAsked, Refused},
    paths::{self, PROMPTS, SESSIONS},
    safe::{Asker, Deed, Refusal, Safe},
};

pub struct Wants {
    pub program: String,
    pub doing: Doing,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reshaping {
    pub program: String,
    pub called: String,
    pub is_empty: bool,
    pub deed: Deed,
}

trait OfSomebody {
    fn is_of(&self, name: &str) -> bool;
}

pub trait Asks: Send + Sync {
    fn to_open(&self, program: &str, asked: &Asked) -> Result<(), NotAsked>;

    fn for_leave(&self, wants: &Wants, asked: &Asked) -> Result<Option<Given>, NotAsked>;

    fn to_reshape(&self, wants: &Reshaping, asked: &Asked) -> Result<bool, NotAsked>;
}

pub enum Wish {
    Unlocks(Vec<OwnedObjectPath>),
    Keeps {
        ring: String,
        item: Box<Item>,
        replaces: bool,
    },
    Forgets(Place),
    AddsARing {
        label: String,
        is_usual: bool,
    },
    RemovesTheRing(String),
}

struct Waits {
    asker: Asker,
    wish: Option<Wish>,
    asked: Asked,
    ends: Sender<()>,
    ended: Receiver<()>,
}

struct Session {
    of: String,
    line: Sealing,
}

struct PutOff {
    times: u32,
    until: Instant,
    last: Instant,
}

#[derive(Default)]
struct PutOffs {
    openings: u64,
    by_program: HashMap<String, PutOff>,
}

pub struct Host {
    safe: Arc<Mutex<Safe>>,
    questions: Arc<dyn Asks>,
    askers: Askers,
    sessions: Mutex<HashMap<u64, Session>>,
    prompts: Mutex<HashMap<u64, Waits>>,
    put_off: Mutex<PutOffs>,
    now: Arc<dyn Fn() -> Instant + Send + Sync>,
    last: AtomicU64,
    turn: smol::lock::Mutex<()>,
}

struct Asking(Arc<Mutex<Safe>>);

impl Asking {
    fn for_the(program: &str, safe: &Arc<Mutex<Safe>>) -> Self {
        safe.lock().is_asking_for(Some(program.to_owned()));
        Self(Arc::clone(safe))
    }
}

impl Drop for Asking {
    fn drop(&mut self) {
        self.0.lock().is_asking_for(None);
    }
}

impl Wish {
    pub fn comes_to_nothing_as(&self) -> Variant<'static> {
        match self {
            Self::Unlocks(_) => Variant::from(Vec::<OwnedObjectPath>::new()),

            Self::Keeps { .. }
            | Self::Forgets(_)
            | Self::AddsARing { .. }
            | Self::RemovesTheRing(_) => Variant::from(paths::nowhere()),
        }
    }
}

impl Host {
    pub fn new(safe: Arc<Mutex<Safe>>, questions: Arc<dyn Asks>) -> Self {
        Self::with_clock(safe, questions, Instant::now)
    }

    pub fn with_clock(
        safe: Arc<Mutex<Safe>>,
        questions: Arc<dyn Asks>,
        now: impl Fn() -> Instant + Send + Sync + 'static,
    ) -> Self {
        let openings = safe.lock().openings();

        Self {
            safe,
            questions,
            askers: Askers::default(),
            sessions: Mutex::default(),
            prompts: Mutex::default(),
            put_off: Mutex::new(PutOffs {
                openings,
                by_program: HashMap::new(),
            }),
            now: Arc::new(now),
            last: AtomicU64::new(0),
            turn: smol::lock::Mutex::new(()),
        }
    }

    pub fn looks<T>(&self, at: impl FnOnce(&Safe) -> T) -> T {
        at(&self.safe.lock())
    }

    pub fn looks_and_marks(
        &self,
        place: &Place,
        asker: &Asker,
    ) -> Result<(Bytes, String), Refusal> {
        self.safe.lock().reads(place, asker)
    }

    pub async fn does<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Safe) -> T + Send + 'static,
    ) -> T {
        let safe = Arc::clone(&self.safe);

        smol::unblock(move || work(&mut safe.lock())).await
    }

    pub async fn who(self: &Arc<Self>, name: Option<&str>, bus: &Connection) -> Asker {
        let (asker, is_new) = self.askers.who(name, bus).await;

        if is_new {
            let (host, name, bus) = (Arc::clone(self), asker.name.clone(), bus.clone());

            smol::spawn(async move {
                let _ = askers::is_gone(&name, &bus).await;

                host.is_gone(&name);
            })
            .detach();
        }

        asker
    }

    fn is_gone(&self, name: &str) {
        self.askers.is_gone(name);
        self.safe.lock().is_gone(name);
        self.sessions.lock().retain(|_, session| session.of != name);
        self.prompts.lock().retain(|_, waits| {
            let stays = waits.asker.name != name;

            if !stays {
                waits.stops();
            }

            stays
        });
    }

    pub fn begins_a_session(&self, of: &Asker, line: Sealing) -> OwnedObjectPath {
        const MOST: usize = 256;

        let number = self.numbered();
        let mut sessions = self.sessions.lock();

        makes_way(&mut sessions, &of.name, MOST);
        sessions.insert(
            number,
            Session {
                of: of.name.clone(),
                line,
            },
        );
        paths::numbered(SESSIONS, number)
    }

    pub fn line_of(&self, session: &str, asker: &Asker) -> Result<Sealing, Refused> {
        paths::number_at(session, SESSIONS)
            .and_then(|number| {
                self.sessions
                    .lock()
                    .get(&number)
                    .filter(|known| known.of == asker.name)
                    .map(|known| known.line.clone())
            })
            .ok_or_else(|| Refused::NoSession(format!("no session was begun at {session}")))
    }

    pub fn ends_the_session(&self, session: &str, asker: &Asker) {
        if let Some(number) = paths::number_at(session, SESSIONS) {
            self.sessions
                .lock()
                .retain(|known, session| *known != number || session.of != asker.name);
        }
    }

    pub fn puts_off(&self, asker: &Asker, wish: Wish) -> OwnedObjectPath {
        const MOST: usize = 64;

        let number = self.numbered();
        let (ends, ended) = bounded(1);
        let mut prompts = self.prompts.lock();

        if let Some(former) = makes_way(&mut prompts, &asker.name, MOST) {
            former.stops();
        }

        prompts.insert(
            number,
            Waits {
                asker: asker.clone(),
                wish: Some(wish),
                asked: Asked::default(),
                ends,
                ended,
            },
        );
        paths::numbered(PROMPTS, number)
    }

    pub fn dismisses(&self, prompt: &str, asker: &Asker) -> Result<Option<Wish>, Refused> {
        let number = self.number_of(prompt, asker)?;
        let mut prompts = self.prompts.lock();

        let not_begun = prompts.get_mut(&number).and_then(|waits| {
            waits.stops();
            waits.wish.take()
        });

        if not_begun.is_some() {
            prompts.remove(&number);
        }

        Ok(not_begun)
    }

    pub fn takes_up(&self, prompt: &str, asker: &Asker) -> Result<(u64, Wish), Refused> {
        let number = self.number_of(prompt, asker)?;
        let wish = self
            .prompts
            .lock()
            .get_mut(&number)
            .and_then(|waits| waits.wish.take())
            .ok_or_else(|| Refused::nothing_at(prompt))?;

        Ok((number, wish))
    }

    pub async fn fulfils(&self, number: u64, asker: &Asker, wish: Wish) -> Option<OwnedVariant> {
        let (asked, ended) = {
            let prompts = self.prompts.lock();
            let waits = prompts.get(&number)?;

            (waits.asked.clone(), waits.ended.clone())
        };

        let done = self.does_what_was_wished(asker, wish, &asked, &ended).await;

        self.prompts.lock().remove(&number);
        done
    }

    async fn does_what_was_wished(
        &self,
        asker: &Asker,
        wish: Wish,
        asked: &Asked,
        ended: &Receiver<()>,
    ) -> Option<OwnedVariant> {
        let told = |refusal: Refusal| eprintln!("vde-secrets: {refusal}");
        let path = |path: OwnedObjectPath| OwnedVariant::try_from(Variant::from(path)).ok();

        if self.needs_the_vault(&wish)
            && !self
                .is_opened(&asker.program, asker.is_ours, asked, ended)
                .await
        {
            return None;
        }

        match wish {
            Wish::Unlocks(paths) => {
                let places: Vec<Place> = paths
                    .iter()
                    .filter_map(|path| paths::place_at(path.as_str()))
                    .collect();
                let refused = self.are_allowed(asker, &places, Doing::Reads, asked).await;
                let unlocked: Vec<OwnedObjectPath> = paths
                    .into_iter()
                    .filter(|path| {
                        paths::place_at(path.as_str()).is_none_or(|place| !refused.contains(&place))
                    })
                    .collect();

                (!unlocked.is_empty())
                    .then(|| OwnedVariant::try_from(Variant::from(unlocked)).ok())?
            }

            Wish::Keeps {
                ring,
                item,
                replaces,
            } => {
                let same = self.looks(|safe| {
                    safe.would_replace(&ring, &item, asker)
                        .ok()
                        .flatten()
                        .filter(|place| safe.may_put(place, &item, asker).is_err())
                });
                let same: Vec<Place> = same.into_iter().filter(|_| replaces).collect();

                if !self
                    .are_allowed(asker, &same, Doing::Changes, asked)
                    .await
                    .is_empty()
                {
                    return None;
                }

                let asker = asker.clone();

                self.does(move |safe| safe.keeps(&ring, *item, replaces, &asker))
                    .await
                    .map_err(told)
                    .ok()
                    .and_then(|place| path(paths::of(&place)))
            }

            Wish::Forgets(place) => {
                if !self
                    .are_allowed(asker, std::slice::from_ref(&place), Doing::Deletes, asked)
                    .await
                    .is_empty()
                {
                    return None;
                }

                self.does(move |safe| safe.forgets(&place))
                    .await
                    .map_err(told)
                    .ok()
                    .and_then(|()| path(paths::nowhere()))
            }

            Wish::AddsARing { label, is_usual } => {
                let by = asker.program.clone();

                self.does(move |safe| {
                    let is_usual = is_usual && safe.usual().is_none();

                    safe.adds_a_ring(&label, is_usual, &by)
                })
                .await
                .map_err(told)
                .ok()
                .and_then(|ring| path(paths::of_a_ring(&ring)))
            }

            Wish::RemovesTheRing(ring) => {
                self.is_let_reshape(asker, &ring, Deed::Removes, asked)
                    .await
                    .map_err(told)
                    .ok()?;

                self.does(move |safe| safe.removes_the_ring(&ring))
                    .await
                    .map_err(told)
                    .ok()
                    .and_then(|()| path(paths::nowhere()))
            }
        }
    }

    fn needs_the_vault(&self, wish: &Wish) -> bool {
        self.looks(|safe| match wish {
            Wish::Keeps { ring, .. } | Wish::RemovesTheRing(ring) => safe.is_ring_closed(ring),
            Wish::Forgets(place) => safe.is_ring_closed(&place.ring),
            Wish::AddsARing { .. } => !safe.is_open(),

            Wish::Unlocks(paths) => paths.iter().any(|path| {
                let place = paths::place_at(path.as_str());
                let ring = place
                    .as_ref()
                    .map(|place| place.ring.as_str())
                    .or_else(|| paths::ring_at(path.as_str()));

                ring.is_none_or(|ring| safe.is_ring_closed(ring))
            }),
        })
    }

    async fn is_opened(
        &self,
        program: &str,
        is_ours: bool,
        asked: &Asked,
        ended: &Receiver<()>,
    ) -> bool {
        loop {
            let (is_shut_for_now, opens) = {
                let mut safe = self.safe.lock();

                if safe.is_open() {
                    return true;
                }

                if safe.is_unreadable()
                    || asked.is_stopped()
                    || (!is_ours && self.is_waiting(program, safe.openings()))
                {
                    return false;
                }

                (safe.is_shut_for_now(), safe.waits_for_a_change())
            };

            if is_shut_for_now {
                smol::future::race(
                    async {
                        let _ = opens.recv().await;
                    },
                    async {
                        let _ = ended.recv().await;
                    },
                )
                .await;
                continue;
            }

            let turn = self.turn.lock().await;

            {
                let safe = self.safe.lock();

                if safe.is_open() {
                    return true;
                }

                if asked.is_stopped() || (!is_ours && self.is_waiting(program, safe.openings())) {
                    return false;
                }
            }

            let (questions, question) = (Arc::clone(&self.questions), Asked::default());
            let (stops, asked_for) = (question.clone(), program.to_owned());

            let shown = smol::unblock(move || questions.to_open(&asked_for, &question));
            let outcome = smol::future::race(
                async {
                    match shown.await {
                        Ok(()) => Some(true),

                        Err(error) => {
                            eprintln!("vde-secrets: {error}");
                            Some(false)
                        }
                    }
                },
                async {
                    smol::future::race(
                        async {
                            let _ = opens.recv().await;
                        },
                        async {
                            let _ = ended.recv().await;
                        },
                    )
                    .await;
                    None
                },
            )
            .await;

            let was_stopped = asked.is_stopped() || stops.is_stopped();

            stops.stop();

            let safe = self.safe.lock();

            if let Some(was_put_away) = outcome
                && !safe.is_shut_for_now()
            {
                if safe.is_open() {
                    return true;
                }

                if was_put_away && !was_stopped && !is_ours {
                    self.was_put_away(program, safe.openings());
                }

                return false;
            }

            drop(turn);
        }
    }

    fn is_waiting(&self, program: &str, openings: u64) -> bool {
        self.put_off
            .lock()
            .is_waiting(program, openings, (self.now)())
    }

    fn was_put_away(&self, program: &str, openings: u64) {
        self.put_off
            .lock()
            .was_put_away(program, openings, (self.now)());
    }

    pub async fn is_let_do(
        &self,
        asker: &Asker,
        place: &Place,
        doing: Doing,
        asked: &Asked,
    ) -> Result<(), Refusal> {
        match self.looks(|safe| safe.may_do(place, doing, asker)) {
            Err(Refusal::MustAsk) => {}
            settled => return settled,
        }

        self.are_allowed(asker, std::slice::from_ref(place), doing, asked)
            .await
            .is_empty()
            .then_some(())
            .ok_or(Refusal::Never)
    }

    async fn are_allowed(
        &self,
        asker: &Asker,
        places: &[Place],
        doing: Doing,
        asked: &Asked,
    ) -> Vec<Place> {
        let (mut refused, mut open_ones) = (Vec::new(), Vec::new());
        let turn = self.turn.lock().await;

        self.looks(|safe| {
            for place in places {
                match safe.may_do(place, doing, asker) {
                    Ok(()) => {}

                    Err(Refusal::MustAsk) => {
                        if let Ok(item) = safe.item(place) {
                            open_ones.push((place.clone(), item.clone()));
                        }
                    }

                    Err(_) => refused.push(place.clone()),
                }
            }
        });

        if open_ones.is_empty() {
            return refused;
        }

        let (places, items): (Vec<Place>, Vec<Item>) = open_ones.into_iter().unzip();
        let takes_over = self.looks(|safe| {
            places
                .iter()
                .all(|place| safe.was_left_by_its_runtime(place, asker))
        });

        let wants = Wants {
            program: asker.program.clone(),
            doing: if takes_over { Doing::TakesOver } else { doing },
            items,
        };
        let (questions, question) = (Arc::clone(&self.questions), asked.clone());
        let asking = Asking::for_the(&asker.program, &self.safe);

        let leave = smol::unblock(move || questions.for_leave(&wants, &question)).await;

        drop((asking, turn));

        if asked.is_stopped() {
            refused.extend(places);
            return refused;
        }

        let leave = leave.unwrap_or_else(|error| {
            eprintln!("vde-secrets: {error}");
            None
        });
        let (who, about) = (asker.clone(), places.clone());

        let is_kept = self
            .does(move |safe| match leave {
                Some(_) if takes_over => safe.takes_over(&about, &who),

                Some(Given::Always) if doing == Doing::Reads => {
                    safe.is_always_read_by(&about, &who)
                }

                _ => {
                    safe.was_answered(&about, doing, &who, leave.is_some());
                    Ok(())
                }
            })
            .await;

        if let Err(error) = &is_kept {
            eprintln!("vde-secrets: {error}");
        }

        if leave.is_none() || is_kept.is_err() {
            refused.extend(places);
        }

        refused
    }

    pub async fn is_let_reshape(
        &self,
        asker: &Asker,
        ring: &str,
        deed: Deed,
        asked: &Asked,
    ) -> Result<(), Refusal> {
        let turn = self.turn.lock().await;

        match self.looks(|safe| safe.may_reshape(ring, asker, &deed)) {
            Err(Refusal::MustAsk) => {}
            settled => return settled,
        }

        let wants = self.looks(|safe| {
            safe.ring(ring).map(|known| Reshaping {
                program: asker.program.clone(),
                called: Some(known.label.clone())
                    .filter(|label| !label.is_empty())
                    .unwrap_or_else(|| ring.to_owned()),
                is_empty: known.items.is_empty(),
                deed,
            })
        })?;
        let (questions, question) = (Arc::clone(&self.questions), asked.clone());
        let asking = Asking::for_the(&asker.program, &self.safe);

        let answer = smol::unblock(move || questions.to_reshape(&wants, &question)).await;

        drop((asking, turn));

        if asked.is_stopped() {
            return Err(Refusal::Never);
        }

        let is_let = answer.unwrap_or_else(|error| {
            eprintln!("vde-secrets: {error}");
            false
        });

        if is_let {
            return Ok(());
        }

        let (ring, asker) = (ring.to_owned(), asker.clone());

        self.does(move |safe| safe.is_kept_as_it_is(&ring, &asker))
            .await;
        Err(Refusal::Never)
    }

    pub async fn waits_until_open(&self, program: &str) -> bool {
        let (_ends, ended) = bounded(1);

        self.is_opened(program, false, &Asked::default(), &ended)
            .await
    }

    pub fn searched(&self, wanted: &Attributes, asker: &Asker) -> [Vec<OwnedObjectPath>; 2] {
        self.looks(|safe| {
            let (open, locked): (Vec<Place>, Vec<Place>) = safe
                .with_all(wanted)
                .into_iter()
                .filter(|place| !safe.is_refused(place, asker))
                .partition(|place| safe.may(place, asker).is_ok());

            [open, locked].map(|places| places.iter().map(paths::of).collect())
        })
    }

    pub fn shown_to(&self, asker: &Asker, places: Vec<Place>) -> Vec<OwnedObjectPath> {
        self.looks(|safe| {
            let (open, locked): (Vec<Place>, Vec<Place>) = places
                .into_iter()
                .filter(|place| !safe.is_refused(place, asker))
                .partition(|place| safe.may(place, asker).is_ok());

            open.iter().chain(&locked).map(paths::of).collect()
        })
    }

    pub fn who_may_read(&self, place: &Place) -> Vec<Asker> {
        let all = self.askers.all();

        self.looks(|safe| {
            all.into_iter()
                .filter(|asker| safe.may(place, asker).is_ok())
                .collect()
        })
    }

    fn number_of(&self, prompt: &str, asker: &Asker) -> Result<u64, Refused> {
        paths::number_at(prompt, PROMPTS)
            .filter(|number| {
                self.prompts
                    .lock()
                    .get(number)
                    .is_some_and(|waits| waits.asker == *asker)
            })
            .ok_or_else(|| Refused::nothing_at(prompt))
    }

    fn numbered(&self) -> u64 {
        self.last.fetch_add(1, Ordering::Relaxed) + 1
    }
}

impl OfSomebody for Session {
    fn is_of(&self, name: &str) -> bool {
        self.of == name
    }
}

impl OfSomebody for Waits {
    fn is_of(&self, name: &str) -> bool {
        self.asker.name == name
    }
}

impl Waits {
    fn stops(&self) {
        self.asked.stop();

        let _ = self.ends.try_send(());
    }
}

impl PutOffs {
    const MOST: usize = 256;

    fn sync(&mut self, openings: u64) {
        if self.openings != openings {
            self.by_program.clear();
            self.openings = openings;
        }
    }

    fn is_waiting(&mut self, program: &str, openings: u64, now: Instant) -> bool {
        self.sync(openings);
        self.by_program
            .get(program)
            .is_some_and(|known| now < known.until)
    }

    fn was_put_away(&mut self, program: &str, openings: u64, now: Instant) {
        self.sync(openings);

        if !self.by_program.contains_key(program) && self.by_program.len() >= Self::MOST {
            let oldest = self
                .by_program
                .iter()
                .min_by_key(|(_, known)| known.last)
                .map(|(name, _)| name.clone());

            if let Some(oldest) = oldest {
                self.by_program.remove(&oldest);
            }
        }

        let entry = self.by_program.entry(program.to_owned()).or_insert(PutOff {
            times: 0,
            until: now,
            last: now,
        });

        entry.times = entry.times.saturating_add(1);
        entry.until = now + wait_for(entry.times);
        entry.last = now;
    }
}

const fn wait_for(times: u32) -> Duration {
    match times {
        0 | 1 => Duration::ZERO,
        2 => Duration::from_secs(60),
        3 => Duration::from_secs(5 * 60),
        _ => Duration::from_secs(30 * 60),
    }
}

fn makes_way<T: OfSomebody>(all: &mut HashMap<u64, T>, name: &str, most: usize) -> Option<T> {
    let of_theirs: Vec<u64> = all
        .iter()
        .filter(|(_, one)| one.is_of(name))
        .map(|(number, _)| *number)
        .collect();
    let first = of_theirs.iter().min().filter(|_| of_theirs.len() >= most)?;

    all.remove(first)
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        env, fs, process,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        time::{Duration, Instant},
    };

    use parking_lot::Mutex;
    use vde_core::Secret;
    use vde_kin::Process;
    use vde_vault::{Sealing, UNKNOWN_PROGRAM};
    use vde_work::{Asked, Given};
    use zbus::block_on;

    use super::{Asks, Host, PutOffs, Reshaping, Session, Wants, Wish, makes_way};
    use crate::{
        error::NotAsked,
        safe::{Asker, Safe},
    };

    struct Counted {
        shown: AtomicUsize,
        takes_back: bool,
    }

    impl Asks for Arc<Counted> {
        fn to_open(&self, _: &str, asked: &Asked) -> Result<(), NotAsked> {
            self.shown.fetch_add(1, Ordering::Relaxed);

            if self.takes_back {
                asked.stop();
            }

            Ok(())
        }

        fn for_leave(&self, _: &Wants, _: &Asked) -> Result<Option<Given>, NotAsked> {
            Ok(None)
        }

        fn to_reshape(&self, _: &Reshaping, _: &Asked) -> Result<bool, NotAsked> {
            Ok(false)
        }
    }

    struct Clocked {
        host: Arc<Host>,
        safe: Arc<Mutex<Safe>>,
        counted: Arc<Counted>,
        clock: Arc<Mutex<Instant>>,
        folder: std::path::PathBuf,
    }

    impl Clocked {
        fn new(name: &str, takes_back: bool) -> Self {
            let folder = env::temp_dir().join(format!("vde-secrets-host-{name}-{}", process::id()));
            let safe = Arc::new(Mutex::new(Safe::at(folder.join("secrets")).unwrap()));
            let counted = Arc::new(Counted {
                shown: AtomicUsize::new(0),
                takes_back,
            });
            let clock = Arc::new(Mutex::new(Instant::now()));
            let reads = Arc::clone(&clock);

            let host = Arc::new(Host::with_clock(
                Arc::clone(&safe),
                Arc::new(Arc::clone(&counted)),
                move || *reads.lock(),
            ));

            Self {
                host,
                safe,
                counted,
                clock,
                folder,
            }
        }
    }

    impl Drop for Clocked {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    fn asks_to_add(host: &Host, asker: &Asker) {
        let prompt = host.puts_off(
            asker,
            Wish::AddsARing {
                label: "Work".to_owned(),
                is_usual: false,
            },
        );
        let (number, wish) = host.takes_up(prompt.as_str(), asker).unwrap();

        assert!(block_on(host.fulfils(number, asker, wish)).is_none());
    }

    fn asker(name: &str, program: &str, is_ours: bool) -> Asker {
        Asker {
            name: name.to_owned(),
            process: None,
            program: program.to_owned(),
            runtime: None,
            is_ours,
        }
    }

    #[test]
    fn a_program_that_begins_session_after_session_loses_its_first_and_nobody_else_does() {
        let begun = |of: &str| Session {
            of: of.to_owned(),
            line: Sealing::Plain,
        };
        let mut sessions = HashMap::from([(1, begun("quiet")), (2, begun("loud"))]);

        for number in 3..20 {
            makes_way(&mut sessions, "loud", 4);
            sessions.insert(number, begun("loud"));
        }

        let mut left: Vec<u64> = sessions.keys().copied().collect();

        left.sort_unstable();

        assert_eq!(left, [1, 16, 17, 18, 19]);
    }

    #[test]
    fn a_program_that_keeps_asking_to_open_the_keyring_waits_longer_each_time() {
        let clocked = Clocked::new("backoff", false);
        let nagging = asker(":1.1", "/usr/bin/nagger", false);
        let advance = |secs| *clocked.clock.lock() += Duration::from_secs(secs);

        asks_to_add(&clocked.host, &nagging);

        assert_eq!(clocked.counted.shown.load(Ordering::Relaxed), 1);

        asks_to_add(&clocked.host, &nagging);

        assert_eq!(clocked.counted.shown.load(Ordering::Relaxed), 2);

        asks_to_add(&clocked.host, &nagging);

        assert_eq!(clocked.counted.shown.load(Ordering::Relaxed), 2);

        advance(59);
        asks_to_add(&clocked.host, &nagging);

        assert_eq!(clocked.counted.shown.load(Ordering::Relaxed), 2);

        advance(1);
        asks_to_add(&clocked.host, &nagging);

        assert_eq!(clocked.counted.shown.load(Ordering::Relaxed), 3);

        advance(4 * 60 + 59);
        asks_to_add(&clocked.host, &nagging);

        assert_eq!(clocked.counted.shown.load(Ordering::Relaxed), 3);

        advance(1);
        asks_to_add(&clocked.host, &nagging);

        assert_eq!(clocked.counted.shown.load(Ordering::Relaxed), 4);

        advance(29 * 60 + 59);
        asks_to_add(&clocked.host, &nagging);

        assert_eq!(clocked.counted.shown.load(Ordering::Relaxed), 4);

        advance(1);
        asks_to_add(&clocked.host, &nagging);

        assert_eq!(clocked.counted.shown.load(Ordering::Relaxed), 5);

        advance(29 * 60 + 59);
        asks_to_add(&clocked.host, &nagging);

        assert_eq!(clocked.counted.shown.load(Ordering::Relaxed), 5);

        {
            let mut safe = clocked.safe.lock();

            let recipe = safe.stands().recipe;
            let key = recipe.makes(&Secret::of("open")).unwrap();

            safe.opens(recipe, &key, true).unwrap();
            safe.closes().unwrap();
        }

        asks_to_add(&clocked.host, &nagging);
        asks_to_add(&clocked.host, &nagging);

        assert_eq!(clocked.counted.shown.load(Ordering::Relaxed), 7);
    }

    #[test]
    fn programs_wait_apart_from_each_other_new_processes_and_unknown_ones_still_wait_and_vde_is_let_through()
     {
        let clocked = Clocked::new("apart", false);
        let first = Asker {
            name: ":1.1".to_owned(),
            process: Process::of(process::id()),
            program: "/usr/bin/mail".to_owned(),
            runtime: None,
            is_ours: false,
        };
        let renewed = Asker {
            name: ":1.2".to_owned(),
            process: None,
            program: "/usr/bin/mail".to_owned(),
            runtime: None,
            is_ours: false,
        };
        let other = asker(":1.3", "/usr/bin/chat", false);
        let unknown_one = asker(":1.4", UNKNOWN_PROGRAM, false);
        let unknown_two = asker(":1.5", UNKNOWN_PROGRAM, false);
        let ours = asker(":1.6", "/usr/lib/vde/vde-files", true);

        asks_to_add(&clocked.host, &first);
        asks_to_add(&clocked.host, &first);
        asks_to_add(&clocked.host, &renewed);

        assert_eq!(clocked.counted.shown.load(Ordering::Relaxed), 2);

        asks_to_add(&clocked.host, &other);

        assert_eq!(clocked.counted.shown.load(Ordering::Relaxed), 3);

        asks_to_add(&clocked.host, &unknown_one);
        asks_to_add(&clocked.host, &unknown_two);
        asks_to_add(&clocked.host, &unknown_one);

        assert_eq!(clocked.counted.shown.load(Ordering::Relaxed), 5);

        for _ in 0..4 {
            asks_to_add(&clocked.host, &ours);
        }

        assert_eq!(clocked.counted.shown.load(Ordering::Relaxed), 9);
    }

    #[test]
    fn a_question_taken_back_does_not_make_the_program_wait() {
        let clocked = Clocked::new("taken-back", true);
        let program = asker(":1.1", "/usr/bin/mail", false);

        for time in 1..=4 {
            asks_to_add(&clocked.host, &program);

            assert_eq!(clocked.counted.shown.load(Ordering::Relaxed), time);
        }
    }

    #[test]
    fn the_number_of_waiting_programs_remembered_stays_bounded() {
        let mut put_offs = PutOffs::default();
        let mut now = Instant::now();

        for number in 0..(PutOffs::MOST + 20) {
            put_offs.was_put_away(&format!("/usr/bin/app-{number}"), 0, now);
            now += Duration::from_secs(1);
        }

        assert_eq!(put_offs.by_program.len(), PutOffs::MOST);
        assert!(!put_offs.by_program.contains_key("/usr/bin/app-0"));
    }
}
