use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};

use parking_lot::Mutex;
use sha1::{Digest, Sha1};
use vde_asking::{Address, Asker, Proxies, Trust};
use vde_core::without_percents;
use vde_fetching::{
    ChecksumState, ConnectionState, DownloadLimits, Fetcher, Id, Inquiry, Leftover, NotASource,
    Priority, Setup, Source, State, Via, Waiting,
};
use vde_toolkit::config::state_file;

use crate::{
    cookies,
    error::{Error, Result},
    fetches::{
        Checksum, DAYS, Details, Download, Event, Fetches, Filling, Found, HOURS, Held, Hour,
        Limits, NotFound, Number, Order, Pace, Peer, Server, SignIn, Speeds, Stand, Tells, Told,
        Why, Wish, is_a_list_of_files,
    },
    prefs::Prefs,
    providers::{
        AGENT, Errand, Errands, Hands, Pace as AskingPace, Places, RealFile, Stage, Takes, Workings,
    },
    remembered,
    rpc::{Inside, Link, Part, Row, Served, Wanted},
    words,
};

const MEGABYTE: u64 = 1_000_000;

type Seen = vde_fetching::Download;

struct Asked {
    link: String,
    source: Source,
    sign_in: Option<vde_fetching::SignIn>,
    was_asked: bool,
}

#[derive(Default)]
struct Book {
    numbers: HashMap<Id, Number>,
    ids: HashMap<Number, Id>,
    last: Number,
    rows: HashMap<Id, (Arc<Seen>, Arc<Download>)>,
    with_files: HashMap<Id, bool>,
    to_ask: VecDeque<Asked>,
    asked: HashMap<Inquiry, Asked>,
    sources: HashMap<String, Source>,
    asked_the_keyring: HashSet<Id>,
    watched: Option<Watched>,
}

#[derive(Clone, Copy, Debug)]
enum Watched {
    Download(Id),
    WithAProvider(Number),
}

struct Engine {
    fetcher: Fetcher,
    book: Mutex<Book>,
    tells: Tells,
    errands: OnceLock<Arc<Errands>>,
    wakes: Sender<vde_fetching::Event>,
}

pub struct Provided {
    pub places: Places,
    pub asker: Asker,
    pub pace: AskingPace,
}

struct Running {
    engine: Arc<Engine>,
    hands: Sender<Wish>,
}

impl Book {
    fn number_of(&mut self, id: Id) -> Number {
        if let Some(number) = self.numbers.get(&id) {
            return *number;
        }

        self.last += 1;
        self.numbers.insert(id, self.last);
        self.ids.insert(self.last, id);
        self.last
    }

    fn ids_of(&self, numbers: &[Number]) -> Vec<Id> {
        numbers
            .iter()
            .filter_map(|number| self.ids.get(number).copied())
            .collect()
    }

    fn forgets_all_but(&mut self, left: &HashSet<Id>) {
        self.rows.retain(|id, _| left.contains(id));
        self.with_files.retain(|id, _| left.contains(id));
        self.asked_the_keyring.retain(|id| left.contains(id));
        self.ids.retain(|_, id| left.contains(id));
        self.numbers.retain(|id, _| left.contains(id));
    }
}

impl Engine {
    fn works(self: &Arc<Self>, heard: &Receiver<vde_fetching::Event>) {
        const BETWEEN: Duration = Duration::from_millis(200);

        let mut told_at = Instant::now();
        let mut is_due = true;
        let mut after_the_list = Vec::new();

        loop {
            let waits = if is_due {
                BETWEEN.saturating_sub(told_at.elapsed())
            } else {
                Duration::MAX
            };
            let event = if waits == Duration::MAX {
                heard.recv().map_err(|_| RecvTimeoutError::Disconnected)
            } else {
                heard.recv_timeout(waits)
            };

            match event {
                Ok(vde_fetching::Event::Changed) => is_due = true,

                Ok(
                    event @ (vde_fetching::Event::Finished { .. }
                    | vde_fetching::Event::Failed { .. }),
                ) => {
                    after_the_list.push(event);
                    is_due = true;
                }

                Ok(event) => self.hears(event),

                Err(RecvTimeoutError::Timeout) => {
                    self.tells_the_list();
                    told_at = Instant::now();
                    is_due = false;

                    for event in after_the_list.drain(..) {
                        self.hears(event);
                    }
                }

                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn tells_the_list(&self) {
        let told = self.told();

        (self.tells)(Event::Told(told));
        self.tells_details();
    }

    fn told(&self) -> Told {
        const MOST_LOOKED_INTO: usize = 20;
        const LATELY: Duration = Duration::from_secs(44);
        const LATELY_IN: usize = 22;

        let snapshot = self.fetcher.snapshot();
        let mut looked_into = 0;

        let mut downloads = snapshot
            .downloads
            .iter()
            .map(|seen| {
                if self.has_a_new_link_on_its_way(seen.id) {
                    return Arc::new(Download {
                        stand: Stand::Starting,
                        ..self.row_of(seen)
                    });
                }

                let known = self.book.lock().rows.get(&seen.id).cloned();

                if let Some((before, row)) = &known
                    && Arc::ptr_eq(before, seen)
                {
                    return Arc::clone(row);
                }

                let is_to_be_looked_into = seen.is_torrent
                    && looked_into < MOST_LOOKED_INTO
                    && !self.book.lock().with_files.contains_key(&seen.id);

                if is_to_be_looked_into {
                    looked_into += 1;
                    self.learns_of_its_files(seen.id);
                }

                let row = Arc::new(self.row_of(seen));

                self.book
                    .lock()
                    .rows
                    .insert(seen.id, (Arc::clone(seen), Arc::clone(&row)));
                row
            })
            .collect::<Vec<_>>();

        let mut book = self.book.lock();

        if book.rows.len() > downloads.len() {
            let left = snapshot.downloads.iter().map(|seen| seen.id).collect();

            book.forgets_all_but(&left);
        }

        drop(book);
        downloads.extend(
            self.errands()
                .map(|errands| errands.all())
                .unwrap_or_default()
                .iter()
                .map(|errand| Arc::new(row_with_a_provider(errand))),
        );

        Told {
            downloads: Arc::new(downloads),
            speed: snapshot.down,
            up: snapshot.up,
            lately: paces_of(&self.fetcher.paces(LATELY, LATELY_IN)).into(),
        }
    }

    fn errands(&self) -> Option<&Arc<Errands>> {
        self.errands.get()
    }

    fn has_a_new_link_on_its_way(&self, id: Id) -> bool {
        self.errands().is_some_and(|errands| errands.is_renewed(id))
    }

    fn learns_of_its_files(&self, id: Id) {
        let count = self
            .fetcher
            .details(id)
            .map_or(0, |details| details.files.len());

        if count > 0 {
            self.book.lock().with_files.insert(id, count > 1);
        }
    }

    fn row_of(&self, seen: &Seen) -> Download {
        let mut book = self.book.lock();

        let has_files = book
            .with_files
            .get(&seen.id)
            .copied()
            .unwrap_or_else(|| seen.is_torrent && Path::new(&seen.name).extension().is_none());

        Download {
            number: book.number_of(seen.id),
            name: seen.name.clone(),
            folder: Arc::clone(&seen.folder),
            stand: stand_of(&seen.state),
            size: seen.size,
            done: seen.done,
            speed: seen.down,
            up: seen.up,
            time_left: seen.time_left,
            is_torrent: seen.is_torrent,
            has_files,
            limits: speeds_of(seen.limits),
        }
    }

    fn tells_details(&self) {
        let Some(watched) = self.book.lock().watched else {
            return;
        };

        let id = match watched {
            Watched::Download(id) => id,

            Watched::WithAProvider(number) => {
                if let Some(errand) = self.errand(number) {
                    (self.tells)(Event::Details(details_with_a_provider(number, &errand)));
                }

                return;
            }
        };

        if let Some(details) = self.fetcher.details(id) {
            let number = self.book.lock().number_of(id);
            let details = details_of(number, &details);

            let details = match self.errands().and_then(|errands| errands.given(id)) {
                Some(given) => Details {
                    host: given.provider_name,
                    ..details
                },
                None => details,
            };

            (self.tells)(Event::Details(details));
        }
    }

    fn errand(&self, number: Number) -> Option<Errand> {
        let id = number.checked_sub(Download::FIRST_WITH_A_PROVIDER)?;

        self.errands()?
            .all()
            .into_iter()
            .find(|errand| errand.id == id)
    }

    fn forgets_what_the_link_told(&self, id: Id) {
        let is_given = self
            .errands()
            .is_some_and(|errands| errands.given(id).is_some());

        if is_given
            && let Some(details) = self.fetcher.details(id)
            && let Source::Link(link) = details.source
            && let Some((plain, _)) = link.address.to_string().split_once('?')
            && let Ok(address) = Address::read(plain)
        {
            self.fetcher.lead_to(id, address);
        }
    }

    fn hears(self: &Arc<Self>, event: vde_fetching::Event) {
        use vde_fetching::Event as Heard;

        match event {
            Heard::Changed | Heard::NameTaken { .. } => {}

            Heard::Finished { id, .. } => {
                self.forgets_what_the_link_told(id);

                if let Some(row) = self.row(id) {
                    (self.tells)(Event::Finished(row));
                }
            }

            Heard::Failed { id, reason }
                if may_be_an_old_link(&reason)
                    && self
                        .errands()
                        .is_some_and(|errands| errands.renews(id, false)) => {}

            Heard::Failed { id, .. } => {
                if let Some(row) = self.row(id) {
                    (self.tells)(Event::Failed(row));
                }
            }

            Heard::NeedsSignIn {
                id, host, refused, ..
            } => {
                let engine = Arc::clone(self);

                thread::spawn(move || engine.answers_from_the_keyring(id, &host, refused));
            }

            Heard::Inspected { inquiry, found } => {
                let Some(asked) = self.is_answered(inquiry) else {
                    return;
                };

                let found = found
                    .map(|found| {
                        let told = found_of(&found);

                        self.book
                            .lock()
                            .sources
                            .insert(asked.link.clone(), found.source);
                        told
                    })
                    .map_err(|reason| NotFound::Failed(why_of(&reason)));

                (self.tells)(Event::Found(asked.link, found));
            }

            Heard::InspectionNeedsSignIn {
                inquiry,
                host,
                refused,
                ..
            } => {
                if let Some(asked) = self.is_answered(inquiry) {
                    let engine = Arc::clone(self);

                    thread::spawn(move || engine.asks_the_keyring(asked, host, refused));
                }
            }
        }
    }

    fn asks_the_keyring(&self, asked: Asked, host: String, was_refused: bool) {
        if was_refused {
            remembered::forgets(&host);
        }

        let kept = (!was_refused && !asked.was_asked)
            .then(|| remembered::sign_in_of(&host))
            .flatten();

        match kept {
            Some(sign_in) => self.inspects(Asked {
                sign_in: Some(sign_in),
                was_asked: true,
                ..asked
            }),

            None => {
                (self.tells)(Event::Found(
                    asked.link,
                    Err(NotFound::NeedsSignIn { host }),
                ));
            }
        }
    }

    fn is_answered(&self, inquiry: Inquiry) -> Option<Asked> {
        let asked = self.book.lock().asked.remove(&inquiry);

        self.asks_on();
        asked
    }

    fn answers_from_the_keyring(&self, id: Id, host: &str, was_refused: bool) {
        if was_refused {
            remembered::forgets(host);
            return;
        }

        if self.book.lock().asked_the_keyring.insert(id)
            && let Some(sign_in) = remembered::sign_in_of(host)
        {
            self.fetcher.sign_in(id, sign_in);
        }
    }

    fn row(&self, id: Id) -> Option<Arc<Download>> {
        self.book
            .lock()
            .rows
            .get(&id)
            .map(|(_, row)| Arc::clone(row))
    }

    fn inspects(&self, asked: Asked) {
        self.book.lock().to_ask.push_back(asked);
        self.asks_on();
    }

    fn asks_on(&self) {
        const MOST_AT_ONCE: usize = 24;

        let mut book = self.book.lock();

        while book.asked.len() < MOST_AT_ONCE
            && let Some(asked) = book.to_ask.pop_front()
        {
            let inquiry = self
                .fetcher
                .inspect(asked.source.clone(), asked.sign_in.clone());

            book.asked.insert(inquiry, asked);
        }
    }

    fn forgets_what_was_asked(&self) {
        let asked = {
            let mut book = self.book.lock();

            book.to_ask.clear();
            book.sources.clear();
            std::mem::take(&mut book.asked)
        };

        for inquiry in asked.into_keys() {
            self.fetcher.forget(inquiry);
        }
    }

    fn looks_into(&self, link: String, sign_in: Option<&SignIn>) {
        let known = self.book.lock().sources.get(&link).cloned();
        let sources = match known {
            Some(source) => Ok((vec![source], None)),
            None => sources_of(&link),
        };

        match sources {
            Ok((sources, embedded)) if sources.len() == 1 => {
                for source in sources {
                    let host = host_of(&source);

                    if let Some(SignIn::Password {
                        user,
                        password,
                        is_remembered: true,
                    }) = sign_in
                    {
                        remembered::keeps(&host, user, password);
                    }

                    let sign_in = sign_in
                        .and_then(|sign_in| answer_of(sign_in, &host))
                        .or_else(|| embedded.clone());
                    let was_asked = sign_in.is_some();

                    self.inspects(Asked {
                        link: link.clone(),
                        source,
                        sign_in,
                        was_asked,
                    });
                }
            }

            Ok((sources, _)) => {
                let links = sources.iter().map(ToString::to_string).collect::<Vec<_>>();

                self.book
                    .lock()
                    .sources
                    .extend(links.iter().cloned().zip(sources));
                (self.tells)(Event::AreSeveral(link, links));
            }

            Err(why) => (self.tells)(Event::Found(link, Err(NotFound::Failed(why)))),
        }
    }

    fn adds(&self, order: Order) {
        if let (Some(through), Some(errands)) = (&order.through, self.errands()) {
            self.book.lock().sources.remove(&order.link);
            errands.adds(Takes {
                link: order.link,
                name: through.name.clone(),
                provider: through.provider.clone(),
                folder: self.made_or_instead(order.folder, order.instead),
                begins_paused: order.is_paused,
                unwanted: through.unwanted.clone(),
            });
            return;
        }

        let known = self.book.lock().sources.remove(&order.link);
        let (source, embedded) = match known {
            Some(source) => (source, None),

            None => {
                let Ok((mut sources, embedded)) = sources_of(&order.link) else {
                    return;
                };
                let Some(source) = sources.drain(..).next() else {
                    return;
                };

                (source, embedded)
            }
        };
        let host = host_of(&source);
        let folder = self.made_or_instead(order.folder, order.instead);
        let shown = source.to_string();

        let mut wanted = vde_fetching::Order::new(source, folder);

        wanted.sign_in = order
            .sign_in
            .as_ref()
            .and_then(|sign_in| answer_of(sign_in, &host))
            .or(embedded);
        wanted.files = order.wanted.map(|all| priorities(&all)).unwrap_or_default();

        if order.is_paused {
            wanted.start = vde_fetching::Start::Paused;
        }

        if let Err(error) = self.fetcher.add(wanted) {
            eprintln!("vde-fetch: {shown} was not added: {error}");
        }
    }

    fn made_or_instead(&self, folder: PathBuf, instead: Option<PathBuf>) -> PathBuf {
        match instead {
            Some(instead) if fs::create_dir_all(&folder).is_err() => {
                (self.tells)(Event::FolderNotMade {
                    folder,
                    instead: instead.clone(),
                });
                instead
            }

            _ => folder,
        }
    }

    fn limits_each(&self, all: &[(Number, Speeds)]) {
        for (number, speeds) in all {
            let id = self.book.lock().ids.get(number).copied();

            if let Some(id) = id {
                self.fetcher.limit(
                    id,
                    vde_fetching::DownloadLimits {
                        down: bytes_of(speeds.down),
                        up: bytes_of(speeds.up),
                    },
                );
            }
        }
    }

    fn signs_in(&self, number: Number, sign_in: &SignIn) {
        let Some(id) = self.book.lock().ids.get(&number).copied() else {
            return;
        };
        let snapshot = self.fetcher.snapshot();

        let host = match snapshot.get(id).map(|seen| &seen.state) {
            Some(State::NeedsSignIn { host, .. }) => host.clone(),
            _ => return,
        };

        if let SignIn::Password {
            user,
            password,
            is_remembered: true,
        } = sign_in
        {
            remembered::keeps(&host, user, password);
        }

        if let Some(answer) = answer_of(sign_in, &host) {
            self.fetcher.sign_in(id, answer);
        }
    }

    fn moves(&self, number: Number, to: usize) {
        let Some(id) = self.book.lock().ids.get(&number).copied() else {
            return;
        };
        let snapshot = self.fetcher.snapshot();

        let before = snapshot
            .downloads
            .iter()
            .map(|seen| seen.id)
            .filter(|other| *other != id)
            .nth(to);

        self.fetcher.move_before(&[id], before);
    }

    fn does(&self, wish: Wish) {
        match wish {
            Wish::Add(orders) => {
                for order in orders {
                    self.adds(order);
                }
            }

            Wish::LookInto(link, sign_in) => self.looks_into(link, sign_in.as_ref()),
            Wish::ForgetTheLinks => self.forgets_what_was_asked(),

            Wish::Watch(number) => {
                let watched = {
                    let mut book = self.book.lock();

                    book.watched = number.and_then(|number| {
                        if number >= Download::FIRST_WITH_A_PROVIDER {
                            return Some(Watched::WithAProvider(number));
                        }

                        book.ids.get(&number).copied().map(Watched::Download)
                    });
                    book.watched
                };

                if watched.is_some() {
                    self.tells_details();
                }
            }

            Wish::Pause(numbers) => {
                self.fetcher.pause(&self.ids_of(&numbers));
                self.with_providers(&numbers, |errands, ids| errands.pauses(ids));
            }

            Wish::GoOn(numbers) => {
                self.goes_on(&self.ids_of(&numbers));
                self.with_providers(&numbers, |errands, ids| errands.goes_on(ids));
            }

            Wish::Remove {
                numbers,
                with_what_is_there,
            } => {
                let leftover = if with_what_is_there {
                    Leftover::Delete
                } else {
                    Leftover::Keep
                };

                let ids = self.ids_of(&numbers);

                self.fetcher.remove(&ids, leftover);

                if let Some(errands) = self.errands() {
                    errands.forgets(&ids);
                }

                self.with_providers(&numbers, |errands, ids| errands.removes(ids));
            }

            Wish::Move(number, to) => self.moves(number, to),
            Wish::SignIn(number, sign_in) => self.signs_in(number, &sign_in),

            Wish::AllowWithoutEncryption(number) => {
                for id in self.ids_of(&[number]) {
                    self.fetcher.allow_without_encryption(id);
                }
            }

            Wish::Choose(number, wanted) => {
                for id in self.ids_of(&[number]) {
                    self.fetcher.choose_files(id, priorities(&wanted));
                }
            }

            Wish::Limit(limits) => self.fetcher.set_limits(limits_of(&limits)),
            Wish::LimitEach(all) => self.limits_each(&all),
        }
    }

    fn goes_on(&self, ids: &[Id]) {
        let snapshot = self.fetcher.snapshot();

        for id in ids {
            if matches!(
                snapshot.get(*id).map(|seen| &seen.state),
                Some(State::NameTaken { .. })
            ) {
                let _ = self
                    .fetcher
                    .answer_clash(*id, vde_fetching::ClashAnswer::AddNumber);
            }
        }

        let (renewed, ready): (Vec<Id>, Vec<Id>) = ids.iter().partition(|id| {
            let has_failed = matches!(
                snapshot.get(**id).map(|seen| &seen.state),
                Some(State::Failed(_))
            );

            self.errands().is_some_and(|errands| {
                (has_failed || errands.is_old(**id)) && errands.renews(**id, true)
            })
        });

        if !renewed.is_empty() {
            let _ = self.wakes.send(vde_fetching::Event::Changed);
        }

        self.fetcher.resume(&ready);
    }

    fn with_providers(&self, numbers: &[Number], does: impl FnOnce(&Arc<Errands>, &[u64])) {
        let ids: Vec<u64> = numbers
            .iter()
            .filter_map(|number| number.checked_sub(Download::FIRST_WITH_A_PROVIDER))
            .collect();

        if let Some(errands) = self.errands().filter(|_| !ids.is_empty()) {
            does(errands, &ids);
        }
    }

    fn ids_of(&self, numbers: &[Number]) -> Vec<Id> {
        self.book.lock().ids_of(numbers)
    }
}

impl Hands for Engine {
    fn adds(&self, file: RealFile) -> Option<Id> {
        let Ok(Source::Link(mut link)) = Source::read(&file.address.to_string()) else {
            return None;
        };

        link.size = file.size;

        let mut order = vde_fetching::Order::new(Source::Link(link), file.folder);

        order.name = file.name;

        if file.is_paused {
            order.start = vde_fetching::Start::Paused;
        }

        self.fetcher
            .add(order)
            .inspect_err(|error| {
                eprintln!("vde-fetch: a file of a provider was not added: {error}")
            })
            .ok()
    }

    fn leads_to(&self, id: Id, address: Address) {
        self.fetcher.lead_to(id, address);
        self.fetcher.resume(&[id]);
    }

    fn stays_failed(&self, id: Id) {
        if let Some(row) = self.row(id) {
            (self.tells)(Event::Failed(row));
        }
    }

    fn has_changed(&self) {
        let _ = self.wakes.send(vde_fetching::Event::Changed);
    }
}

impl Served for Running {
    fn rows(&self) -> Vec<Row> {
        let snapshot = self.engine.fetcher.snapshot();
        let mut book = self.engine.book.lock();

        snapshot
            .downloads
            .iter()
            .map(|seen| served_row(book.number_of(seen.id), seen))
            .collect()
    }

    fn inside(&self, number: Number) -> Option<Inside> {
        let id = self.engine.book.lock().ids.get(&number).copied()?;

        let mut inside = inside_of(&self.engine.fetcher.details(id)?);

        if let Some(given) = self.engine.errands().and_then(|errands| errands.given(id)) {
            inside.uris = vec![given.link];
        }

        Some(inside)
    }

    fn adds(&self, wanted: Wanted) -> Option<Number> {
        const APPEARS_WITHIN: Duration = Duration::from_secs(2);
        const BETWEEN: Duration = Duration::from_millis(5);

        let folder = self.engine.made_or_instead(wanted.folder, wanted.instead);
        let mut order = vde_fetching::Order::new(wanted.source, folder);

        order.name = wanted.name;
        order.checksum = wanted.checksum;
        order.sign_in = wanted.sign_in;
        order.referrer = wanted.referrer;
        order.limits = wanted.limits;
        order.files = wanted.files;

        if wanted.is_paused {
            order.start = vde_fetching::Start::Paused;
        }

        let id = match self.engine.fetcher.add(order) {
            Ok(id) => id,

            Err(error) => {
                eprintln!("vde-fetch: what another program asked for was not added: {error}");
                return None;
            }
        };
        let number = self.engine.book.lock().number_of(id);
        let until = Instant::now() + APPEARS_WITHIN;

        while self.engine.fetcher.snapshot().get(id).is_none() && Instant::now() < until {
            thread::sleep(BETWEEN);
        }

        Some(number)
    }

    fn limits(&self, number: Number, limits: DownloadLimits) {
        if let Some(id) = self.engine.book.lock().ids.get(&number).copied() {
            self.engine.fetcher.limit(id, limits);
        }
    }
}

impl Fetches for Running {
    fn wishes(&self, wish: Wish) {
        match wish {
            Wish::LookInto(_, Some(_)) | Wish::SignIn(..) => {
                let engine = Arc::clone(&self.engine);

                thread::spawn(move || engine.does(wish));
            }

            Wish::Add(_)
            | Wish::LookInto(..)
            | Wish::ForgetTheLinks
            | Wish::Pause(_)
            | Wish::GoOn(_)
            | Wish::Remove { .. } => {
                let _ = self.hands.send(wish);
            }

            _ => self.engine.does(wish),
        }
    }

    fn link_of(&self, number: Number) -> Option<String> {
        if let Some(errand) = self.engine.errand(number) {
            return Some(errand.link);
        }

        let id = self.engine.book.lock().ids.get(&number).copied()?;

        match self.engine.errands().and_then(|errands| errands.given(id)) {
            Some(given) => Some(given.link),
            None => Some(self.engine.fetcher.details(id)?.source.to_string()),
        }
    }

    fn paces(&self, long: Duration, count: usize) -> Vec<Pace> {
        paces_of(&self.engine.fetcher.paces(long, count))
    }

    fn browsers(&self) -> Vec<String> {
        cookies::browsers()
    }

    fn ends(&self) {
        if let Some(errands) = self.engine.errands() {
            errands.ends();
        }

        self.engine.fetcher.clone().stop();
    }
}

pub fn begun(prefs: &Prefs, places: Option<Places>, tells: Tells) -> Result<Arc<dyn Fetches>> {
    const STATE: &str = "vde/downloads";

    let folder = state_file(STATE).ok_or(Error::NoStateFolder)?;
    let provided = places.map(|places| Provided {
        places,
        asker: Asker::new(AGENT, Proxies::FromEnvironment, Trust::System),
        pace: AskingPace::default(),
    });

    begun_with(Setup::new(folder, |_| {}), provided, prefs, tells)
}

pub fn begun_with(
    mut setup: Setup,
    provided: Option<Provided>,
    prefs: &Prefs,
    tells: Tells,
) -> Result<Arc<dyn Fetches>> {
    const WITH_PROVIDERS: &str = "with-providers.json";

    let (says, heard): (Sender<vde_fetching::Event>, _) = channel();
    let (hands, wished) = channel();
    let (wakes, file) = (says.clone(), setup.state_folder.join(WITH_PROVIDERS));

    setup.limits = limits_of(&prefs.limits);
    setup.tell = Arc::new(move |event| {
        let _ = says.send(event);
    });

    let engine = Arc::new(Engine {
        fetcher: Fetcher::start(setup)?,
        book: Mutex::default(),
        tells,
        errands: OnceLock::new(),
        wakes,
    });

    if let Some(Provided {
        places,
        asker,
        pace,
    }) = provided
    {
        let errands = Errands::begun(
            Workings {
                file,
                shelf: places.shelf,
                keys: places.keys,
                asker,
                pace,
            },
            Arc::clone(&engine) as Arc<dyn Hands>,
        );
        let there = engine.fetcher.snapshot();

        errands.forgets_all_but(&there.downloads.iter().map(|seen| seen.id).collect());

        let _ = engine.errands.set(errands);
    }

    let (works, takes) = (Arc::clone(&engine), Arc::clone(&engine));

    thread::spawn(move || works.works(&heard));
    thread::spawn(move || {
        for wish in wished {
            takes.does(wish);
        }
    });
    Ok(Arc::new(Running { engine, hands }))
}

const fn may_be_an_old_link(reason: &vde_fetching::Reason) -> bool {
    use vde_fetching::Reason;

    matches!(
        reason,
        Reason::NotThere { .. }
            | Reason::NotAllowed { .. }
            | Reason::UnexpectedStatus { .. }
            | Reason::HostNotFound { .. }
            | Reason::KeepsChanging
            | Reason::LengthDiffers { .. }
    )
}

fn row_with_a_provider(errand: &Errand) -> Download {
    let word = if errand.stage == Stage::GetsItsLinks {
        words::provider_getting_links().to_owned()
    } else if errand.stage == Stage::Sends {
        words::provider_sending().to_owned()
    } else if errand.word.is_empty() {
        words::provider_waiting().to_owned()
    } else {
        errand.word.clone()
    };

    let stand = match errand.why() {
        Some(why) => Stand::Failed(why),
        None if errand.is_paused => Stand::Paused,
        None if errand.troubles > 0 => Stand::TriesAgain,

        None => Stand::WithProvider {
            name: errand.provider_name.clone(),
            word,
            percent: errand.percent,
        },
    };

    Download {
        number: Download::FIRST_WITH_A_PROVIDER + errand.id,
        name: errand.name.clone(),
        folder: Arc::from(errand.folder.as_path()),
        stand,
        size: errand.size,
        done: 0,
        speed: 0,
        up: 0,
        time_left: None,
        is_torrent: false,
        has_files: errand.are_several,
        limits: Speeds::default(),
    }
}

fn details_with_a_provider(number: Number, errand: &Errand) -> Details {
    Details {
        number,
        host: errand.provider_name.clone(),
        last_minute: Arc::from([]),
        there: Arc::from([]),
        filling: Arc::from([]),
        servers: Arc::from([]),
        peers: Arc::from([]),
        known_people: 0,
        sent: 0,
        files: Arc::from([]),
        checksum: Checksum::NotGiven,
    }
}

fn sources_of(link: &str) -> std::result::Result<(Vec<Source>, Option<vde_fetching::SignIn>), Why> {
    let path = Path::new(link);

    if !is_a_list_of_files(path) || !path.is_absolute() {
        return Source::read_with_sign_in(link)
            .map(|(source, sign_in)| (vec![source], sign_in))
            .map_err(|refused| why_not(&refused));
    }

    let bytes = fs::read(path).map_err(|_| why_not(&NotASource::Unknown))?;
    let is_a_torrent = path
        .extension()
        .is_some_and(|ending| ending.eq_ignore_ascii_case("torrent"));

    if is_a_torrent {
        Source::torrent(&bytes).map(|source| (vec![source], None))
    } else {
        Source::metalink(&bytes).map(|sources| (sources, None))
    }
    .map_err(|refused| why_not(&refused))
}

fn why_not(refused: &NotASource) -> Why {
    match refused {
        NotASource::Torrent | NotASource::TorrentSumsDiffer => why_damaged(),
        NotASource::TorrentHalvesDiffer => why_contradictory(),
        NotASource::TorrentTooNew { .. } => why_too_new(),

        NotASource::Unknown
        | NotASource::Address(_)
        | NotASource::Magnet
        | NotASource::Metalink => why(
            words::why_not_a_link(),
            words::why_not_a_link_about().to_owned(),
        ),
    }
}

fn why_damaged() -> Why {
    why(
        words::why_torrent_damaged(),
        words::why_torrent_damaged_about().to_owned(),
    )
}

fn why_contradictory() -> Why {
    why(
        words::why_torrent_damaged(),
        words::why_torrent_contradicts_itself_about().to_owned(),
    )
}

fn why_too_new() -> Why {
    why(
        words::why_torrent_too_new(),
        words::why_torrent_too_new_about().to_owned(),
    )
}

fn host_of(source: &Source) -> String {
    match source {
        Source::Link(link) => link.address.host().to_owned(),
        Source::Magnet(_) | Source::Torrent(_) => String::new(),
    }
}

fn answer_of(sign_in: &SignIn, host: &str) -> Option<vde_fetching::SignIn> {
    match sign_in {
        SignIn::Password { user, password, .. } => Some(vde_fetching::SignIn::Password {
            user: user.clone(),
            password: vde_fetching::Secret::new(password.reveal()),
        }),

        SignIn::CookiesOf(_) => match cookies::of_the_host(host) {
            Ok(cookies) => Some(vde_fetching::SignIn::Cookies(cookies)),

            Err(error) => {
                eprintln!("vde-fetch: no cookies for the sign-in: {error}");
                None
            }
        },
    }
}

fn priorities(wanted: &[bool]) -> Vec<Priority> {
    wanted
        .iter()
        .map(|is_wanted| {
            if *is_wanted {
                Priority::Usual
            } else {
                Priority::Skip
            }
        })
        .collect()
}

fn bytes_of(megabytes: u32) -> Option<u64> {
    (megabytes > 0).then(|| u64::from(megabytes) * MEGABYTE)
}

fn speeds_of(limits: vde_fetching::DownloadLimits) -> Speeds {
    let megabytes = |bytes: Option<u64>| {
        bytes.map_or(0, |bytes| {
            u32::try_from(bytes.div_ceil(MEGABYTE)).unwrap_or(u32::MAX)
        })
    };

    Speeds {
        down: megabytes(limits.down),
        up: megabytes(limits.up),
    }
}

fn limits_of(limits: &Limits) -> vde_fetching::Limits {
    let schedule = limits.has_schedule.then(|| {
        let mut week = vde_fetching::Week::default();

        for (day, hour) in (0..DAYS).flat_map(|day| (0..HOURS).map(move |hour| (day, hour))) {
            week.set(
                day,
                hour,
                match limits.week.hour(day, hour) {
                    Hour::Unlimited => vde_fetching::Hour::Unlimited,
                    Hour::Limited => vde_fetching::Hour::Limited,
                    Hour::Paused => vde_fetching::Hour::Paused,
                },
            );
        }

        week
    });

    vde_fetching::Limits {
        down: bytes_of(limits.down),
        up: bytes_of(limits.up),
        downloads_at_once: limits.at_once.max(1),
        connections_by_server: limits.by_server.max(1),
        schedule,
        ..vde_fetching::Limits::default()
    }
}

fn served_row(number: Number, seen: &Seen) -> Row {
    Row {
        number,
        key: key_of(seen),
        name: seen.name.clone(),
        folder: Arc::clone(&seen.folder),
        stand: stand_of(&seen.state),
        size: seen.size,
        done: seen.done,
        down: seen.down,
        up: seen.up,
        is_torrent: seen.is_torrent,
        limits: seen.limits,
        error_code: match &seen.state {
            State::Failed(reason) => code_of(reason),
            State::NeedsSignIn { .. } => 24,
            State::NameTaken { .. } => 13,
            _ => 0,
        },
    }
}

fn key_of(seen: &Seen) -> u64 {
    let added = seen
        .added
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let mut hasher = Sha1::new();

    hasher.update(serde_json::to_vec(&seen.id).unwrap_or_default());
    hasher.update(added.to_le_bytes());

    let mut key = [0; 8];

    key.copy_from_slice(&hasher.finalize()[..8]);
    u64::from_be_bytes(key)
}

fn code_of(reason: &vde_fetching::Reason) -> u8 {
    use vde_fetching::Reason;

    match reason {
        Reason::Silent { .. } => 2,
        Reason::NotThere { .. } => 3,
        Reason::HostUnreachable { .. }
        | Reason::ConnectionRefused { .. }
        | Reason::ConnectionLost { .. }
        | Reason::NotTrusted { .. }
        | Reason::ProxyRefused { .. }
        | Reason::ProxyUnreadable { .. } => 6,
        Reason::DiskFull { .. } => 9,
        Reason::NotWritable { .. } | Reason::DiskTrouble { .. } => 17,
        Reason::FolderMissing { .. } => 18,
        Reason::HostNotFound { .. } => 19,

        Reason::UnexpectedStatus { .. } | Reason::ServerTrouble { .. } | Reason::Garbled { .. } => {
            22
        }

        Reason::TooManyRedirects { .. } | Reason::RedirectUnreadable => 23,
        Reason::NotAllowed { .. } => 24,
        Reason::ChecksumDiffers { .. } | Reason::PieceChecksumDiffers { .. } => 32,
        Reason::ServerBusy { .. } => 29,
        _ => 1,
    }
}

fn said_in(magnet: &str, key: &str) -> Vec<String> {
    magnet
        .split(['?', '&'])
        .filter_map(|pair| pair.strip_prefix(key))
        .map(|value| String::from_utf8_lossy(&without_percents(value)).into_owned())
        .collect()
}

fn info_hash_in(magnet: &str) -> Option<String> {
    const SHORTENED_NAME: usize = 40;

    said_in(magnet, "xt=urn:btih:").pop().or_else(|| {
        let second = said_in(magnet, "xt=urn:btmh:1220").pop()?;

        second.get(..SHORTENED_NAME).map(str::to_owned)
    })
}

fn inside_of(details: &vde_fetching::Details) -> Inside {
    let (uris, info_hash, trackers) = match &details.source {
        Source::Link(link) => (
            std::iter::once(&link.address)
                .chain(&link.mirrors)
                .map(ToString::to_string)
                .collect(),
            None,
            Vec::new(),
        ),

        source @ (Source::Magnet(_) | Source::Torrent(_)) => {
            let magnet = source.to_string();

            (Vec::new(), info_hash_in(&magnet), said_in(&magnet, "tr="))
        }
    };

    Inside {
        uris,
        info_hash,
        trackers,
        files: details
            .files
            .iter()
            .map(|file| Part {
                path: file.path.clone(),
                size: file.size,
                done: file.done,
                is_wanted: file.priority != Priority::Skip,
            })
            .collect(),
        links: details
            .connections
            .iter()
            .filter(|connection| connection.state != ConnectionState::Connecting)
            .map(|connection| Link {
                host: connection.host.clone(),
                address: connection.address,
                is_peer: connection.via == Via::Torrent,
                down: connection.down,
                up: connection.up,
            })
            .collect(),
        finished: details.finished_parts.clone(),
        sent: details.swarm.as_ref().map_or(0, |swarm| swarm.sent),
        seeders: details
            .swarm
            .as_ref()
            .map_or(0, |swarm| swarm.people_with_everything),
    }
}

fn stand_of(state: &State) -> Stand {
    match state {
        State::Waiting(Waiting::ForItsTurn) => Stand::Waiting,
        State::Waiting(Waiting::ForTheSchedule) => Stand::WaitsForTheHour,
        State::Waiting(Waiting::ToTryAgain { .. }) => Stand::TriesAgain,
        State::Starting => Stand::Starting,
        State::Downloading => Stand::Downloading,
        State::Checking { .. } => Stand::Checking,
        State::Sharing => Stand::Sharing,
        State::Paused => Stand::Paused,
        State::NeedsSignIn { host, .. } => Stand::NeedsSignIn { host: host.clone() },

        State::Failed(vde_fetching::Reason::PlainTextSignIn { host }) => {
            Stand::NeedsPlainText { host: host.clone() }
        }

        State::NameTaken { .. } => Stand::NameTaken,
        State::Finished { at } => Stand::Finished { at: *at },
        State::Failed(reason) => Stand::Failed(why_of(reason)),
    }
}

fn details_of(number: Number, details: &vde_fetching::Details) -> Details {
    let mut servers: Vec<Server> = Vec::new();

    for connection in &details.connections {
        if connection.state == ConnectionState::Connecting {
            continue;
        }

        match servers
            .iter_mut()
            .find(|server| server.host == connection.host)
        {
            Some(server) => {
                server.connections += 1;
                server.speed += connection.down;
            }

            None => servers.push(Server {
                host: connection.host.clone(),
                connections: 1,
                speed: connection.down,
            }),
        }
    }

    servers.sort_by_key(|server| Reverse(server.speed));

    let server_of = |connection: usize| {
        let host = &details.connections.get(connection)?.host;

        servers.iter().position(|server| server.host == *host)
    };
    let filling = details
        .worked_parts
        .iter()
        .map(|part| Filling {
            at: part.at,
            until: part.until,
            server: part.by.and_then(server_of),
        })
        .collect();
    let swarm = details.swarm.as_ref();

    Details {
        number,
        host: host_of(&details.source),
        last_minute: paces_of(&details.last_minute).into(),
        there: details.finished_parts.as_slice().into(),
        filling,
        peers: swarm.map_or_else(|| Arc::from([]), |swarm| peers_of(&swarm.peers)),
        known_people: swarm.map_or(0, |swarm| swarm.known_people),
        sent: swarm.map_or(0, |swarm| swarm.sent),
        servers: servers.into(),
        files: details
            .files
            .iter()
            .map(|file| Held {
                path: file.path.clone(),
                size: file.size,
                done: file.done,
                is_wanted: file.priority != Priority::Skip,
                is_padding: false,
            })
            .collect(),
        checksum: match details.checksum {
            ChecksumState::NotGiven => Checksum::NotGiven,
            ChecksumState::CheckedWhenFinished(_) => Checksum::CheckedWhenFinished,
            ChecksumState::Matches(_) => Checksum::Matches,
            ChecksumState::Differs(_) => Checksum::Differs,
        },
    }
}

fn paces_of(paces: &[vde_fetching::Pace]) -> Vec<Pace> {
    paces
        .iter()
        .map(|pace| Pace {
            down: pace.down,
            up: pace.up,
        })
        .collect()
}

fn peers_of(peers: &[vde_fetching::Peer]) -> Arc<[Peer]> {
    let mut all: Vec<Peer> = peers
        .iter()
        .map(|peer| Peer {
            address: peer.address.ip().to_string(),
            program: peer.program.clone(),
            percent_held: (peer.part_held * 100.0) as u8,
            down: peer.down,
            up: peer.up,
        })
        .collect();

    all.sort_by(|one, other| {
        (Reverse(one.down), Reverse(one.up), &one.address).cmp(&(
            Reverse(other.down),
            Reverse(other.up),
            &other.address,
        ))
    });
    all.into()
}

fn found_of(found: &vde_fetching::Found) -> Found {
    Found {
        name: found.name.clone(),
        size: found.size,
        files: found
            .files
            .iter()
            .enumerate()
            .map(|(place, file)| Held {
                path: file.path.clone(),
                size: file.size,
                done: 0,
                is_wanted: !file.is_padding
                    && found.priorities.get(place).copied().unwrap_or_default() != Priority::Skip,
                is_padding: file.is_padding,
            })
            .collect(),
        people: found.people,
        is_torrent: found.source.is_torrent(),
    }
}

fn why(short: &str, about: String) -> Why {
    Why {
        short: short.to_owned(),
        about,
    }
}

fn why_of(reason: &vde_fetching::Reason) -> Why {
    use vde_fetching::Reason;

    let fixed = |short: &str, about: &str| why(short, about.to_owned());
    let at = |folder: &PathBuf| folder.display().to_string();

    match reason {
        Reason::HostNotFound { host } => why(
            words::why_host_not_found(),
            words::why_host_not_found_about(host),
        ),

        Reason::HostUnreachable { host } => {
            why(words::why_unreachable(), words::why_unreachable_about(host))
        }

        Reason::ConnectionRefused { host } => {
            why(words::why_refused(), words::why_refused_about(host))
        }

        Reason::ConnectionLost { host } => why(words::why_lost(), words::why_lost_about(host)),
        Reason::Silent { host, .. } => why(words::why_silent(), words::why_silent_about(host)),

        Reason::NotTrusted { host, .. } => {
            why(words::why_not_trusted(), words::why_not_trusted_about(host))
        }

        Reason::ProcessorTooOld => fixed(words::why_processor(), words::why_processor_about()),

        Reason::ProxyRefused { .. } | Reason::ProxyUnreadable { .. } => {
            fixed(words::why_proxy(), words::why_proxy_about())
        }

        Reason::NotThere { .. } => fixed(words::why_not_there(), words::why_not_there_about()),

        Reason::NotAllowed { .. } => {
            fixed(words::why_not_allowed(), words::why_not_allowed_about())
        }

        Reason::ServerBusy { .. } => fixed(words::why_busy(), words::why_busy_about()),

        Reason::ServerTrouble { .. } | Reason::UnexpectedStatus { .. } => {
            fixed(words::why_server(), words::why_server_about())
        }

        Reason::LeavesSecureConnection { .. } => {
            fixed(words::why_not_encrypted(), words::why_not_encrypted_about())
        }

        Reason::TooManyRedirects { .. } | Reason::RedirectUnreadable => {
            fixed(words::why_redirects(), words::why_redirects_about())
        }

        Reason::Garbled { .. } => fixed(words::why_garbled(), words::why_garbled_about()),
        Reason::KeepsChanging => fixed(words::why_changing(), words::why_changing_about()),
        Reason::LengthDiffers { .. } => fixed(words::why_length(), words::why_length_about()),
        Reason::ChecksumDiffers { .. } => fixed(words::why_checksum(), words::why_checksum_about()),

        Reason::PieceChecksumDiffers { .. } => {
            fixed(words::why_checksum(), words::why_piece_checksum_about())
        }

        Reason::DiskFull { .. } => fixed(words::why_disk_full(), words::why_disk_full_about()),

        Reason::FolderMissing { folder } => {
            why(words::why_folder(), words::why_folder_about(at(folder)))
        }

        Reason::NotWritable { path } => why(
            words::why_not_writable(),
            words::why_not_writable_about(at(path)),
        ),
        Reason::DiskTrouble { path, .. } => why(words::why_disk(), words::why_disk_about(at(path))),
        Reason::NobodyHasTheList => fixed(words::why_nobody(), words::why_nobody_about()),
        Reason::TorrentHalvesDiffer => why_contradictory(),
        Reason::TorrentTooNew { .. } => why_too_new(),
        Reason::TorrentUnreadable => why_damaged(),

        Reason::ProxyNotSupported { scheme } => why(
            words::why_proxy_unsupported(),
            words::why_proxy_unsupported_about(scheme),
        ),

        Reason::PlainTextSignIn { host } => {
            why(words::why_plain_text(), words::why_plain_text_about(host))
        }

        Reason::TlsFailed { host } => {
            why(words::why_tls_failed(), words::why_tls_failed_about(host))
        }

        Reason::IsAFolder => fixed(words::why_is_a_folder(), words::why_is_a_folder_about()),
        Reason::SshNotInstalled => fixed(words::why_no_ssh(), words::why_no_ssh_about()),

        Reason::HostKeyChanged { host } => why(
            words::why_host_key_changed(),
            words::why_host_key_changed_about(host),
        ),

        Reason::HostKeyNotTrusted { host } => why(
            words::why_host_key_not_trusted(),
            words::why_host_key_not_trusted_about(host),
        ),

        Reason::NoSftp { host } => why(words::why_no_sftp(), words::why_no_sftp_about(host)),
    }
}

#[cfg(test)]
mod tests {
    use vde_fetching::{NotASource, Reason};

    use super::{why_not, why_of};

    #[test]
    fn a_torrent_of_version_two_alone_is_told_by_its_shortened_name() {
        let first = "0123456789abcdef0123456789abcdef01234567";
        let second = "caf1e1c30e81cb361b9ee167c4aa64228a7fa4fa9f6105232b28ad099f3a302e";

        assert_eq!(
            super::info_hash_in(&format!("magnet:?xt=urn:btmh:1220{second}&dn=Atlas")).as_deref(),
            Some(&second[..40])
        );
        assert_eq!(
            super::info_hash_in(&format!(
                "magnet:?xt=urn:btih:{first}&xt=urn:btmh:1220{second}"
            ))
            .as_deref(),
            Some(first)
        );
        assert_eq!(super::info_hash_in("magnet:?dn=Atlas"), None);
    }

    #[test]
    fn a_broken_torrent_is_told_apart_from_what_is_no_torrent() {
        let about = |refused: NotASource| why_not(&refused).about;

        assert_eq!(
            about(NotASource::Unknown),
            "This is neither a link nor a torrent."
        );
        assert_eq!(
            about(NotASource::TorrentSumsDiffer),
            "The torrent is damaged and cannot be read."
        );
        assert_eq!(
            about(NotASource::TorrentHalvesDiffer),
            why_of(&Reason::TorrentHalvesDiffer).about
        );
        assert_eq!(
            about(NotASource::TorrentTooNew { version: 3 }),
            "This torrent is of a newer kind that cannot be opened yet."
        );
    }
}
