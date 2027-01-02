use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use parking_lot::{Condvar, Mutex};
use serde::{Deserialize, Serialize};
use vde_asking::{
    Address, Asker, Attached, Found, Request, Said, Stop, Trouble, Value, Values, is_nearby,
};
use vde_core::Secret;
use vde_fetching::{Id, Source};
use vde_programs::written_whole;
use vde_services::{Keys, Shelf};

use super::{
    Provider, Taken,
    described::{Files, Way},
    errand::{Errand, Exact, Given, Offered, Stage, exact_of, name_of_a_file, now, values_of},
};
use crate::words;

const MOST_FILES: usize = 10_000;
const LARGEST_TORRENT: u64 = 16 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Takes {
    pub link: String,
    pub name: String,
    pub provider: String,
    pub folder: PathBuf,
    pub begins_paused: bool,
    pub unwanted: Vec<(String, u64)>,
}

#[derive(Clone, Copy, Debug)]
pub struct Pace {
    pub second: Duration,
    pub old_after: Duration,
    pub new_again_after: Duration,
}

pub struct RealFile {
    pub address: Address,
    pub folder: PathBuf,
    pub name: Option<String>,
    pub size: Option<u64>,
    pub is_paused: bool,
}

pub trait Hands: Send + Sync {
    fn adds(&self, file: RealFile) -> Option<Id>;
    fn leads_to(&self, id: Id, address: Address);
    fn stays_failed(&self, id: Id);
    fn has_changed(&self);
}

pub struct Workings {
    pub file: PathBuf,
    pub shelf: Shelf,
    pub keys: Keys,
    pub asker: Asker,
    pub pace: Pace,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Kept {
    last: u64,
    errands: Vec<Errand>,
    given: Vec<Given>,
}

#[derive(Default)]
struct State {
    kept: Kept,
    due: HashMap<u64, Instant>,
    busy: HashMap<u64, Stop>,
    renewing: HashMap<Id, Stop>,
    secrets: HashMap<(String, String), Secret>,
    has_ended: bool,
}

pub struct Errands {
    workings: Workings,
    hands: Arc<dyn Hands>,
    state: Mutex<State>,
    wakes: Condvar,
    writes: Mutex<()>,
}

enum Wrong {
    Trouble { trouble: Trouble, provider: String },
    ProviderGone,
    ProviderBroken,
    NotTaken { provider: String },
    KeyMissing { label: String },
    KeyringClosed,
    TorrentNotRead,
    LinkNotSafe { provider: String },
    SaysFailed { provider: String, word: String },
    TookTooLong { provider: String },
    NothingInIt { provider: String },
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            second: Duration::from_secs(1),
            old_after: Duration::from_secs(30 * 60),
            new_again_after: Duration::from_secs(60),
        }
    }
}

impl Errands {
    pub fn begun(workings: Workings, hands: Arc<dyn Hands>) -> Arc<Self> {
        let kept: Kept = fs::read(&workings.file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let begins = Instant::now();

        let due = kept
            .errands
            .iter()
            .map(|errand| (errand.id, begins))
            .collect();

        let errands = Arc::new(Self {
            workings,
            hands,
            state: Mutex::new(State {
                kept,
                due,
                ..State::default()
            }),
            wakes: Condvar::new(),
            writes: Mutex::new(()),
        });
        let asks = Arc::clone(&errands);

        thread::spawn(move || keeps_asking(&asks));
        errands
    }

    pub fn all(&self) -> Vec<Errand> {
        self.state.lock().kept.errands.clone()
    }

    pub fn given(&self, id: Id) -> Option<Given> {
        self.state
            .lock()
            .kept
            .given
            .iter()
            .find(|given| given.id == id)
            .cloned()
    }

    pub fn is_renewed(&self, id: Id) -> bool {
        self.state.lock().renewing.contains_key(&id)
    }

    pub fn adds(&self, takes: Takes) {
        let provider = self.provider(&takes.provider);
        let way = provider
            .as_ref()
            .ok()
            .and_then(|provider| Some(provider.way_for(Taken::of(&takes.link)?)?.name.clone()));

        let trouble = match (&provider, &way) {
            (Err(wrong), _) => Some(wrong.told()),
            (Ok(provider), None) => Some(
                Wrong::NotTaken {
                    provider: provider.name.clone(),
                }
                .told(),
            ),
            (Ok(_), Some(_)) => None,
        };

        self.changes(|state| {
            state.kept.last += 1;

            let id = state.kept.last;

            state.due.insert(id, Instant::now());
            state.kept.errands.push(Errand {
                id,
                link: takes.link,
                provider_name: provider
                    .map_or_else(|_| takes.provider.clone(), |provider| provider.name),
                provider: takes.provider,
                way: way.unwrap_or_default(),
                name: takes.name,
                folder: takes.folder,
                begins_paused: takes.begins_paused,
                unwanted: takes.unwanted,
                stage: Stage::Sends,
                found: Exact::new(),
                is_chosen: false,
                began: now(),
                looks: 0,
                troubles: 0,
                size: None,
                percent: None,
                word: String::new(),
                files: Vec::new(),
                are_several: false,
                is_paused: false,
                trouble,
            });
        });
    }

    pub fn pauses(&self, ids: &[u64]) {
        self.changes(|state| {
            for errand in &mut state.kept.errands {
                if !ids.contains(&errand.id) {
                    continue;
                }

                errand.is_paused = true;

                if errand.stage != Stage::Sends
                    && let Some(stop) = state.busy.get(&errand.id)
                {
                    stop.stop();
                }
            }
        });
    }

    pub fn goes_on(&self, ids: &[u64]) {
        let moved: Vec<(u64, String)> = self
            .all()
            .into_iter()
            .filter(|errand| ids.contains(&errand.id) && errand.way.is_empty())
            .filter_map(|errand| {
                let provider = self.provider(&errand.provider).ok()?;
                let way = provider.way_for(Taken::of(&errand.link)?)?;

                Some((errand.id, way.name.clone()))
            })
            .collect();

        self.changes(|state| {
            state.secrets.clear();

            for errand in &mut state.kept.errands {
                if !ids.contains(&errand.id) {
                    continue;
                }

                if errand.trouble.take().is_some() || errand.is_paused {
                    errand.began = now();
                    errand.looks = 0;
                }

                errand.is_paused = false;
                errand.troubles = 0;
                state.due.insert(errand.id, Instant::now());

                if let Some((_, way)) = moved.iter().find(|(id, _)| *id == errand.id) {
                    errand.way.clone_from(way);
                }
            }
        });
    }

    pub fn removes(self: &Arc<Self>, ids: &[u64]) {
        let mut gone = Vec::new();

        self.changes(|state| {
            let (removed, left) = std::mem::take(&mut state.kept.errands)
                .into_iter()
                .partition(|errand| ids.contains(&errand.id));

            state.kept.errands = left;
            gone = removed;

            for errand in &gone {
                if errand.stage != Stage::Sends
                    && let Some(stop) = state.busy.get(&errand.id)
                {
                    stop.stop();
                }

                state.due.remove(&errand.id);
            }
        });

        for errand in gone {
            self.asks_to_remove(errand);
        }
    }

    pub fn forgets(&self, ids: &[Id]) {
        let knows = self
            .state
            .lock()
            .kept
            .given
            .iter()
            .any(|given| ids.contains(&given.id));

        if knows {
            self.changes(|state| state.kept.given.retain(|given| !ids.contains(&given.id)));
        }
    }

    pub fn forgets_all_but(&self, left: &HashSet<Id>) {
        self.changes(|state| state.kept.given.retain(|given| left.contains(&given.id)));
    }

    pub fn renews(self: &Arc<Self>, id: Id, is_asked_for: bool) -> bool {
        let Some(given) = self.given(id) else {
            return false;
        };
        let lasted = Duration::from_secs(now().saturating_sub(given.since));
        let least = if is_asked_for {
            Duration::ZERO
        } else {
            self.workings.pace.new_again_after
        };

        if lasted < least {
            return false;
        }

        let stop = Stop::new();

        if self
            .state
            .lock()
            .renewing
            .insert(id, stop.clone())
            .is_some()
        {
            return true;
        }

        let errands = Arc::clone(self);

        thread::spawn(move || {
            let renewed = errands.real_link(
                (&given.provider, &given.way),
                &values_of(&given.values),
                &stop,
            );

            errands.changes(|state| {
                state.renewing.remove(&id);

                if renewed.is_ok()
                    && let Some(given) = state.kept.given.iter_mut().find(|given| given.id == id)
                {
                    given.since = now();
                }
            });

            match renewed {
                Ok((address, ..)) => errands.hands.leads_to(id, address),
                Err(_) => errands.hands.stays_failed(id),
            }

            errands.hands.has_changed();
        });
        true
    }

    pub fn is_old(&self, id: Id) -> bool {
        self.given(id).is_some_and(|given| {
            Duration::from_secs(now().saturating_sub(given.since)) >= self.workings.pace.old_after
        })
    }

    pub fn ends(&self) {
        let mut state = self.state.lock();

        state.has_ended = true;

        for stop in state.busy.values().chain(state.renewing.values()) {
            stop.stop();
        }

        drop(state);
        self.wakes.notify_all();
    }

    fn changes(&self, change: impl FnOnce(&mut State)) {
        let _alone = self.writes.lock();
        let text = {
            let mut state = self.state.lock();

            change(&mut state);
            serde_json::to_string(&state.kept)
        };

        let written = text
            .map_err(std::io::Error::other)
            .and_then(|text| written_whole(&self.workings.file, &text));

        if let Err(error) = written {
            eprintln!("vde-fetch: what the providers still have was not written down: {error}");
        }

        self.wakes.notify_all();
        self.hands.has_changed();
    }

    fn next_due(&self, state: &State) -> Option<Instant> {
        state
            .kept
            .errands
            .iter()
            .filter(|errand| errand.is_asked_about() && !state.busy.contains_key(&errand.id))
            .filter_map(|errand| state.due.get(&errand.id))
            .min()
            .copied()
    }

    fn steps(self: &Arc<Self>, errand: Errand, stop: &Stop) {
        const MOST_TROUBLES: u32 = 12;

        let id = errand.id;
        let before = errand.stage;
        let mut after = errand.clone();

        let how = self.step(&mut after, stop);

        let waits = match &how {
            Ok(waits) => *waits,
            Err(_) => self.workings.pace.second * 10 * (1 << after.troubles.min(6)),
        };

        match how {
            Ok(_) => after.troubles = 0,

            Err(Wrong::Trouble {
                trouble: Trouble::Stopped,
                ..
            }) => after = errand,

            Err(Wrong::Trouble { trouble, .. })
                if trouble.may_pass_by_itself()
                    && before != Stage::Sends
                    && after.troubles < MOST_TROUBLES =>
            {
                after.troubles += 1;
            }

            Err(wrong) => after.trouble = Some(wrong.told()),
        }

        let mut is_gone = false;
        let is_over =
            after.trouble.is_none() && after.stage == Stage::GetsItsLinks && after.files.is_empty();

        self.changes(|state| {
            state.busy.remove(&id);
            state.due.insert(id, Instant::now() + waits);

            let Some(place) = state.kept.errands.iter().position(|one| one.id == id) else {
                is_gone = true;
                return;
            };

            if is_over {
                state.kept.errands.remove(place);
                state.due.remove(&id);
            } else {
                let errand = &mut state.kept.errands[place];

                after.is_paused = errand.is_paused;
                errand.clone_from(&after);
            }

            if state.kept.errands.is_empty() {
                state.secrets.clear();
            }
        });

        if is_gone && before == Stage::Sends && !is_over {
            self.asks_to_remove(after);
        }
    }

    fn step(&self, errand: &mut Errand, stop: &Stop) -> Result<Duration, Wrong> {
        let second = self.workings.pace.second;
        let provider = self.provider(&errand.provider)?;
        let way = provider.way(&errand.way).ok_or_else(|| Wrong::NotTaken {
            provider: provider.name.clone(),
        })?;

        errand.provider_name.clone_from(&provider.name);

        match errand.stage {
            Stage::Sends => {
                self.sends(errand, (&provider, way), stop)?;

                Ok(Duration::ZERO)
            }

            Stage::Waits => {
                let is_ready = self.looks(errand, (&provider, way), stop)?;

                if is_ready {
                    return Ok(Duration::ZERO);
                }

                if errand.lasts() >= second * way.state.at_most.as_secs() as u32 {
                    return Err(Wrong::TookTooLong {
                        provider: provider.name,
                    });
                }

                let slower = match errand.looks {
                    ..30 => 1,
                    30..120 => 2,
                    _ => 4,
                };

                Ok(second * (way.state.every.as_secs() as u32).min(3600) * slower)
            }

            Stage::GetsItsLinks => {
                self.gets_a_link(errand, stop)?;
                Ok(Duration::ZERO)
            }
        }
    }

    fn sends(
        &self,
        errand: &mut Errand,
        (provider, way): (&Provider, &Way),
        stop: &Stop,
    ) -> Result<(), Wrong> {
        let secrets = self.secrets_of(&errand.provider, provider)?;
        let values = given_by_the_person(errand)?.joined(&secrets);

        let is_a_file = Taken::of(&errand.link) == Some(Taken::TorrentFile);
        let request = if is_a_file {
            way.send_file.as_ref().or(way.send.as_ref())
        } else {
            way.send.as_ref()
        };

        if let Some(request) = request {
            let found = self.asks(provider, request, &values, stop)?;
            let found = request
                .values_in(&found)
                .map_err(|trouble| wrong(provider, trouble))?;

            errand.found = exact_of(&found);
        }

        if let Some(choose) = way.choose.as_ref().filter(|_| way.choose_when.is_none()) {
            let values = values.joined(&values_of(&errand.found));

            self.asks(provider, choose, &values, stop)?;
            errand.is_chosen = true;
        }

        if way.look.is_some() {
            errand.stage = Stage::Waits;
        } else {
            errand.stage = Stage::GetsItsLinks;
            errand.files = vec![Offered::default()];
        }

        Ok(())
    }

    fn looks(
        &self,
        errand: &mut Errand,
        (provider, way): (&Provider, &Way),
        stop: &Stop,
    ) -> Result<bool, Wrong> {
        const LONGEST_WORD: usize = 40;

        let Some(look) = &way.look else {
            return Ok(false);
        };
        let secrets = self.secrets_of(&errand.provider, provider)?;
        let values = given_by_the_person(errand)?
            .joined(&values_of(&errand.found))
            .joined(&secrets);

        let answer = self.asks(provider, look, &values, stop)?;
        let state = &way.state;
        let text = |finder: &Option<vde_asking::Finder>| {
            finder
                .as_ref()
                .and_then(|finder| finder.finds(&answer))
                .and_then(|found| found.written())
                .and_then(|said| Said::by_the_service(&said))
                .map(|said| said.words().to_owned())
        };
        let json = answer
            .json()
            .ok_or_else(|| wrong(provider, Trouble::NotReadable))?;

        errand.looks += 1;
        errand.word = text(&state.word)
            .map(|word| word.chars().take(LONGEST_WORD).collect::<String>())
            .map(|word| word.replace('_', " "))
            .unwrap_or_default();
        errand.size = text(&state.size)
            .and_then(|size| bytes_in(&size))
            .or(errand.size);
        errand.percent = text(&state.share)
            .and_then(|share| share.parse::<f64>().ok())
            .filter(|share| share.is_finite())
            .map(|share| (share / state.share_whole * 100.0).clamp(0.0, 100.0) as u8);

        if let Some(name) = text(&state.name).and_then(|name| vde_fetching::safe_name(&name)) {
            errand.name = name;
        }

        if state
            .failed
            .as_ref()
            .is_some_and(|failed| failed.holds(json))
        {
            return Err(Wrong::SaysFailed {
                provider: provider.name.clone(),
                word: errand.word.clone(),
            });
        }

        if let (Some(choose), Some(when)) = (&way.choose, &way.choose_when)
            && !errand.is_chosen
            && when.holds(json)
        {
            self.asks(provider, choose, &values, stop)?;
            errand.is_chosen = true;
            return Ok(false);
        }

        if !state.ready.as_ref().is_some_and(|ready| ready.holds(json)) {
            return Ok(false);
        }

        let all = match &way.files {
            Some(files) => offered_in(files, &answer),
            None => vec![Offered::default()],
        };

        errand.are_several = all.len() > 1;
        errand.files = all
            .into_iter()
            .filter(|file| errand.is_wanted(file))
            .collect();

        if errand.files.is_empty() {
            return Err(Wrong::NothingInIt {
                provider: provider.name.clone(),
            });
        }

        errand.stage = Stage::GetsItsLinks;
        errand.percent = None;
        Ok(true)
    }

    fn gets_a_link(&self, errand: &mut Errand, stop: &Stop) -> Result<(), Wrong> {
        let Some(file) = errand.files.first().cloned() else {
            return Ok(());
        };

        let mut values = errand.found.clone();

        values.extend(file.values.clone());
        values.extend(exact_of(&person_gave(errand)));

        let (address, name, size) =
            self.real_link((&errand.provider, &errand.way), &values_of(&values), stop)?;

        let name = file.name.or(name).filter(|name| !name.trim().is_empty());
        let (folder, name) = name.map_or_else(
            || (errand.place_of("").0, None),
            |name| errand.place_of(&name),
        );

        let id = self.hands.adds(RealFile {
            address,
            folder,
            name,
            size: file.size.or(size),
            is_paused: errand.begins_paused,
        });

        errand.files.remove(0);

        if let Some(id) = id {
            let given = Given {
                id,
                link: errand.link.clone(),
                provider: errand.provider.clone(),
                provider_name: errand.provider_name.clone(),
                way: errand.way.clone(),
                values,
                since: now(),
            };

            self.state.lock().kept.given.push(given);
        }

        Ok(())
    }

    fn real_link(
        &self,
        (id, way): (&str, &str),
        values: &Values,
        stop: &Stop,
    ) -> Result<(Address, Option<String>, Option<u64>), Wrong> {
        let provider = self.provider(id)?;
        let way = provider.way(way).ok_or_else(|| Wrong::NotTaken {
            provider: provider.name.clone(),
        })?;
        let secrets = self.secrets_of(id, &provider)?;

        let found = match &way.link {
            None => Values::default().with(
                "link",
                values
                    .get("file_link")
                    .cloned()
                    .unwrap_or_else(|| Value::text("")),
            ),

            Some(request) => {
                let values = values.clone().joined(&secrets);
                let found = self.asks(&provider, request, &values, stop)?;

                request
                    .values_in(&found)
                    .map_err(|trouble| wrong(&provider, trouble))?
            }
        };

        let link = found.written("link").unwrap_or_default();
        let is_told = secrets
            .secrets()
            .any(|secret| link.contains(secret.reveal()));
        let hosts = provider.hosts();

        let address = Address::read(&link)
            .ok()
            .filter(|address| address.scheme().is_http() && !is_told)
            .filter(|address| {
                !is_nearby(address)
                    || hosts.iter().any(|host| {
                        Address::read(&format!("http://{host}/"))
                            .is_ok_and(|known| is_nearby(&known))
                    })
            })
            .ok_or_else(|| Wrong::LinkNotSafe {
                provider: provider.name.clone(),
            })?;

        Ok((
            address,
            found.written("name"),
            found.written("size").and_then(|size| bytes_in(&size)),
        ))
    }

    fn asks_to_remove(self: &Arc<Self>, errand: Errand) {
        if errand.found.is_empty() || errand.stage == Stage::GetsItsLinks {
            return;
        }

        let errands = Arc::clone(self);

        thread::spawn(move || {
            let Ok(provider) = errands.provider(&errand.provider) else {
                return;
            };
            let Some(remove) = provider
                .way(&errand.way)
                .and_then(|way| way.remove.as_ref())
            else {
                return;
            };

            if let Ok(secrets) = errands.secrets_of(&errand.provider, &provider) {
                let values = values_of(&errand.found)
                    .joined(&person_gave(&errand))
                    .joined(&secrets);

                if errands
                    .asks(&provider, remove, &values, &Stop::new())
                    .is_err()
                {
                    eprintln!("vde-fetch: a provider still keeps what was removed here");
                }
            }
        });
    }

    fn asks(
        &self,
        provider: &Provider,
        request: &Request,
        values: &Values,
        stop: &Stop,
    ) -> Result<Found, Wrong> {
        self.workings
            .asker
            .asks(request, values, stop)
            .map_err(|trouble| {
                if matches!(trouble, Trouble::KeyRefused { .. }) {
                    self.state.lock().secrets.clear();
                }

                wrong(provider, trouble)
            })
    }

    fn provider(&self, id: &str) -> Result<Provider, Wrong> {
        let kept = self.workings.shelf.one(id).ok_or(Wrong::ProviderGone)?;

        Provider::read(&kept.text).map_err(|_| Wrong::ProviderBroken)
    }

    fn secrets_of(&self, id: &str, provider: &Provider) -> Result<Values, Wrong> {
        let hosts = provider.hosts();
        let mut all = Values::default();

        for (name, label) in &provider.secrets {
            let place = (format!("{id} {}", hosts.join(" ")), name.clone());
            let known = self.state.lock().secrets.get(&place).cloned();

            let secret = match known {
                Some(secret) => secret,

                None => {
                    let secret = self
                        .workings
                        .keys
                        .value(id, name, &hosts)
                        .map_err(|_| Wrong::KeyringClosed)?
                        .ok_or_else(|| Wrong::KeyMissing {
                            label: label.clone(),
                        })?;

                    self.state.lock().secrets.insert(place, secret.clone());
                    secret
                }
            };

            all.sets(name, Value::Secret(secret));
        }

        Ok(all)
    }
}

impl Wrong {
    fn told(&self) -> (String, String) {
        let (short, about) = match self {
            Self::Trouble { trouble, provider } => {
                let short = match trouble {
                    Trouble::KeyRefused { .. } => words::why_key_refused(),
                    Trouble::TooOften { .. } => words::why_busy(),
                    Trouble::NotReached { .. } => words::why_unreachable(),
                    Trouble::TooSlow { .. } => words::why_silent(),
                    _ => words::why_provider(),
                };

                (short, trouble.told_by(provider))
            }

            Self::ProviderGone => (
                words::why_provider_gone(),
                words::why_provider_gone_about().to_owned(),
            ),

            Self::ProviderBroken => (
                words::why_provider_broken(),
                words::why_provider_broken_about().to_owned(),
            ),

            Self::NotTaken { provider } => {
                (words::why_not_taken(), words::why_not_taken_about(provider))
            }

            Self::KeyMissing { label } => (
                words::why_key_missing(),
                words::why_key_missing_about(label),
            ),

            Self::KeyringClosed => (
                words::why_keyring_closed(),
                words::why_keyring_closed_about().to_owned(),
            ),

            Self::TorrentNotRead => (
                words::why_torrent_damaged(),
                words::why_torrent_damaged_about().to_owned(),
            ),

            Self::LinkNotSafe { provider } => (
                words::why_provider(),
                words::why_link_not_safe_about(provider),
            ),

            Self::SaysFailed { provider, word } if word.is_empty() => (
                words::why_provider(),
                words::why_provider_failed_about(provider),
            ),

            Self::SaysFailed { provider, word } => (
                words::why_provider(),
                words::why_provider_failed_with_word_about(provider, word),
            ),

            Self::TookTooLong { provider } => {
                (words::why_too_long(), words::why_too_long_about(provider))
            }

            Self::NothingInIt { provider } => (
                words::why_provider(),
                words::why_nothing_in_it_about(provider),
            ),
        };

        (short.to_owned(), about)
    }
}

fn wrong(provider: &Provider, trouble: Trouble) -> Wrong {
    Wrong::Trouble {
        trouble,
        provider: provider.name.clone(),
    }
}

fn keeps_asking(errands: &Arc<Errands>) {
    const MOST_AT_ONCE: usize = 4;

    loop {
        let mut state = errands.state.lock();

        if state.has_ended {
            return;
        }

        let next = errands
            .next_due(&state)
            .filter(|_| state.busy.len() < MOST_AT_ONCE);

        match next {
            None => errands.wakes.wait(&mut state),

            Some(next) if next > Instant::now() => {
                errands.wakes.wait_until(&mut state, next);
            }

            Some(_) => {
                let now = Instant::now();
                let due = state
                    .kept
                    .errands
                    .iter()
                    .find(|errand| {
                        errand.is_asked_about()
                            && !state.busy.contains_key(&errand.id)
                            && state.due.get(&errand.id).is_some_and(|due| *due <= now)
                    })
                    .cloned();

                if let Some(errand) = due {
                    let stop = Stop::new();
                    let asks = Arc::clone(errands);

                    state.busy.insert(errand.id, stop.clone());
                    thread::spawn(move || asks.steps(errand, &stop));
                }
            }
        }
    }
}

fn person_gave(errand: &Errand) -> Values {
    let magnet = match Taken::of(&errand.link) {
        Some(Taken::TorrentFile) => fs::read(&errand.link)
            .ok()
            .and_then(|bytes| Source::torrent(&bytes).ok())
            .map(|source| source.to_string()),

        _ => Some(errand.link.clone()),
    };
    let values = Values::default().with("name", Value::text(&errand.name));

    match magnet {
        Some(link) => values
            .with("link", Value::text(&link))
            .with("magnet", Value::text(link)),
        None => values,
    }
}

fn given_by_the_person(errand: &Errand) -> Result<Values, Wrong> {
    let values = person_gave(errand);

    if errand.stage != Stage::Sends || Taken::of(&errand.link) != Some(Taken::TorrentFile) {
        return Ok(values);
    }

    let path = Path::new(&errand.link);
    let is_small = fs::metadata(path).is_ok_and(|known| known.len() <= LARGEST_TORRENT);

    let bytes = is_small
        .then(|| fs::read(path).ok())
        .flatten()
        .ok_or(Wrong::TorrentNotRead)?;
    let name = name_of_a_file(&errand.link).unwrap_or_default();

    Ok(values.with(
        "torrent",
        Value::File(Attached {
            name: format!("{name}.torrent"),
            kind: "application/x-bittorrent".to_owned(),
            bytes: bytes.into(),
        }),
    ))
}

fn offered_in(files: &Files, answer: &Found) -> Vec<Offered> {
    files
        .list
        .finds_all(answer)
        .into_iter()
        .flat_map(|found| match found {
            serde_json::Value::Array(all) => all.iter().collect::<Vec<_>>(),
            other => vec![other],
        })
        .take(MOST_FILES)
        .map(|item| {
            let find = |finder: &Option<vde_asking::Finder>| {
                finder
                    .as_ref()
                    .and_then(|finder| finder.finds_in(answer, item))
            };
            let named = [
                ("file_id", find(&files.id)),
                ("file_name", find(&files.name)),
                ("file_link", find(&files.link)),
            ];
            let values: Values = named
                .iter()
                .filter_map(|(name, value)| Some(((*name).to_owned(), value.clone()?)))
                .collect();

            Offered {
                name: values.written("file_name"),
                size: find(&files.size)
                    .and_then(|size| size.written())
                    .and_then(|size| bytes_in(&size)),
                values: exact_of(&values),
            }
        })
        .collect()
}

fn bytes_in(size: &str) -> Option<u64> {
    size.parse().ok().or_else(|| {
        size.parse::<f64>()
            .ok()
            .filter(|size| size.is_finite() && *size >= 0.0)
            .map(|size| size as u64)
    })
}
