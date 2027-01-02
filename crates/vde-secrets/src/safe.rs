use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use smol::channel::{Receiver, Sender, bounded, unbounded};
use vde_kin::Process;
use vde_vault::{
    Attributes, By, Bytes, Closed, Content, Error as VaultError, Id, Index, Item, Key, Listed, May,
    Outcome, PASSING, Place, Recipe, Ring, Rule, Stands, Trouble, UNKNOWN_PROGRAM, Vault,
};
use vde_work::Doing;

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct Asker {
    pub name: String,
    pub process: Option<Process>,
    pub program: String,
    pub runtime: Option<String>,
    pub is_ours: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    Came(Place),
    Changed(Place),
    Went(Place),
    RingCame(String),
    RingChanged(String),
    RingWent(String),
    Opened,
    Closed,
    Else,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opened {
    Open,
    WrongKey,
}

#[derive(Debug, thiserror::Error)]
pub enum Refusal {
    #[error("the keyring is locked")]
    Closed,

    #[error("the person has to be asked first")]
    MustAsk,

    #[error("the person does not want this program to read it")]
    Never,

    #[error("nothing is kept there")]
    NotThere,

    #[error("the keyring cannot be read, and is left as it is")]
    Unreadable,

    #[error("an entry of {length} bytes is more than the {most} the keyring takes")]
    TooLong { length: usize, most: usize },

    #[error("the keyring is full")]
    Full,

    #[error("the keyring can be read, and a copy is brought back into it")]
    CanBeRead,

    #[error("the file that cannot be read could not be put aside")]
    NotPutAside { source: io::Error },

    #[error("nobody can be told by the name {name}")]
    NobodyByThatName { name: String },

    #[error(transparent)]
    Vault(VaultError),
}

enum State {
    New,
    Closed(Closed),
    Open(Vault),
    Unreadable(Trouble),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Deed {
    Renames(String),
    Removes,
    BecomesTheUsual,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
enum Refused {
    Process(Process),
    Connection(String),
}

#[derive(Default)]
struct Refusals {
    entries: HashSet<(Place, Doing)>,
    rings: HashSet<String>,
}

pub struct Safe {
    path: PathBuf,
    state: State,
    index: Index,
    fresh: Recipe,
    newer: Option<(Recipe, Key)>,
    passing: Content,
    allowed_once: HashMap<String, HashSet<(Place, Doing)>>,
    refusals: HashMap<Refused, Refusals>,
    waiting: Vec<Sender<()>>,
    listeners: Vec<Sender<News>>,
    is_shut_for_now: bool,
    is_unsaved: bool,
    has_a_new_password: bool,
    openings: u64,
    used: Instant,
    pub asks: bool,
    pub rests_for: Option<Duration>,
}

impl From<VaultError> for Refusal {
    fn from(error: VaultError) -> Self {
        match error {
            VaultError::NotKept { .. } | VaultError::NoRing { .. } => Self::NotThere,
            other => Self::Vault(other),
        }
    }
}

impl Safe {
    pub fn at(path: PathBuf) -> Result<Self, VaultError> {
        let state = match Closed::read(&path) {
            Ok(closed) => State::Closed(closed),
            Err(error) if !path.exists() => Closed::former(&path).map_or_else(
                |_| {
                    let _ = error;

                    State::New
                },
                State::Closed,
            ),

            Err(error) => {
                eprintln!("vde-secrets: {error}");

                match error {
                    VaultError::NoVault | VaultError::HeadNotUnderstood { .. } => Closed::former(
                        &path,
                    )
                    .map_or(State::Unreadable(Trouble::IsDamaged), |former| {
                        if let Err(error) = put_aside(&path, "damaged") {
                            eprintln!("vde-secrets: {error}");
                        }

                        State::Closed(former)
                    }),

                    VaultError::Newer { .. } => State::Unreadable(Trouble::IsOfANewerVersion),
                    _ => State::Unreadable(Trouble::IsNotReached),
                }
            }
        };
        let index = match &state {
            State::Closed(closed) => closed.index().clone(),
            _ => Index::of(&Content::default())?,
        };

        Ok(Self {
            path,
            state,
            index,
            fresh: Recipe::fresh()?,
            newer: None,
            passing: Content::with_one_ring(PASSING),
            allowed_once: HashMap::new(),
            refusals: HashMap::new(),
            waiting: Vec::new(),
            listeners: Vec::new(),
            is_shut_for_now: false,
            is_unsaved: false,
            has_a_new_password: false,
            openings: 0,
            used: Instant::now(),
            asks: true,
            rests_for: None,
        })
    }

    pub fn stands(&self) -> Stands {
        Stands {
            recipe: self.recipe(),
            is_new: matches!(self.state, State::New),
            is_open: self.is_open(),
            wants_the_former_password: self.newer.is_some() && !self.is_open(),
            trouble: match self.state {
                State::Unreadable(trouble) => Some(trouble),
                State::New | State::Closed(_) | State::Open(_) => None,
            },
        }
    }

    pub const fn is_open(&self) -> bool {
        matches!(self.state, State::Open(_))
    }

    pub const fn is_unreadable(&self) -> bool {
        matches!(self.state, State::Unreadable(_))
    }

    pub const fn is_shut_for_now(&self) -> bool {
        self.is_shut_for_now
    }

    pub const fn openings(&self) -> u64 {
        self.openings
    }

    pub fn shuts_for_now(&mut self, is_shut: bool) {
        self.is_shut_for_now = is_shut;
        self.wakes_who_waits();
    }

    pub fn waits_for_a_change(&mut self) -> Receiver<()> {
        let (sender, receiver) = bounded(1);

        self.waiting.retain(|waiting| !waiting.is_closed());
        self.waiting.push(sender);
        receiver
    }

    pub fn listens(&mut self) -> Receiver<News> {
        let (sender, receiver) = unbounded();

        self.listeners.push(sender);
        receiver
    }

    pub fn opens(
        &mut self,
        recipe: Recipe,
        key: &Key,
        is_checked: bool,
    ) -> Result<Opened, Refusal> {
        let opened = match &mut self.state {
            State::Unreadable(_) => return Err(Refusal::Unreadable),
            State::New => Vault::new(By::Login, recipe, key)?,

            State::Open(vault) => {
                if is_checked && !vault.is_opened_by(By::Login, key)? {
                    vault.is_locked_by(By::Login, recipe, key)?;
                    self.is_unsaved = true;
                    self.has_a_new_password = true;
                    self.saves()?;
                }

                return Ok(Opened::Open);
            }

            State::Closed(closed) => match closed.opened(By::Login, key) {
                Ok(vault) => vault,

                Err(VaultError::WrongKey) => {
                    if is_checked {
                        self.newer = Some((recipe, key.clone()));
                    }

                    return Ok(Opened::WrongKey);
                }

                Err(error @ (VaultError::Damaged | VaultError::NotUnderstood { .. })) => {
                    let former =
                        Closed::former(&self.path).and_then(|former| former.opened(By::Login, key));

                    let Ok(former) = former else {
                        self.state = State::Unreadable(Trouble::IsDamaged);
                        self.newer = None;
                        self.wakes_who_waits();
                        self.tells(News::Else);
                        return Err(error.into());
                    };

                    if let Err(error) = put_aside(&self.path, "damaged") {
                        eprintln!("vde-secrets: {error}");
                    }

                    former
                }

                Err(error) => return Err(error.into()),
            },
        };
        let is_new = matches!(self.state, State::New);

        self.state = State::Open(opened);

        if is_new {
            for ring in &mut self.vault_mut()?.rings {
                ring.made = now();
            }
        }

        self.used = Instant::now();

        if let (State::Open(vault), Some((recipe, key))) = (&mut self.state, self.newer.take()) {
            vault.is_locked_by(By::Login, recipe, &key)?;
            self.is_unsaved = true;
            self.has_a_new_password = true;
        }

        self.is_unsaved |= is_new;

        let saved = self.saves();

        self.is_shut_for_now = false;
        self.openings += 1;
        self.wakes_who_waits();
        self.tells(News::Opened);
        saved.map(|()| Opened::Open)
    }

    pub fn begins_anew(&mut self) -> Result<Opened, Refusal> {
        let Some((recipe, key)) = self.newer.take() else {
            return Err(Refusal::Closed);
        };

        if let Err(error) = put_aside(&self.path, "forgotten") {
            eprintln!("vde-secrets: {error}");
        }

        self.allowed_once.clear();
        self.refusals.clear();
        self.state = State::New;
        self.opens(recipe, &key, true)
    }

    pub fn closes(&mut self) -> Result<(), Refusal> {
        let saved = self.saves();

        let State::Open(vault) = &self.state else {
            return saved;
        };
        let (bytes, index) = vault.closed()?;

        self.state = State::Closed(Closed::understood(&bytes)?);
        self.index = index;
        self.allowed_once.clear();
        self.tells(News::Closed);
        saved
    }

    pub fn has_rested_for(&self) -> Duration {
        self.used.elapsed()
    }

    pub fn rings(&self) -> Vec<String> {
        let kept: Vec<String> = match &self.state {
            State::Open(vault) => vault
                .content
                .rings
                .iter()
                .map(|ring| ring.id.clone())
                .collect(),

            _ => self.index.rings.clone(),
        };

        kept.into_iter().chain([PASSING.to_owned()]).collect()
    }

    pub fn has_the_ring(&self, ring: &str) -> bool {
        self.rings().iter().any(|known| known == ring)
    }

    pub fn usual(&self) -> Option<&str> {
        let usual = match &self.state {
            State::Open(vault) => &vault.content.usual,
            _ => &self.index.usual,
        };

        Some(usual.as_str()).filter(|usual| !usual.is_empty())
    }

    pub fn ring(&self, ring: &str) -> Result<&Ring, Refusal> {
        Ok(self.content_with(ring)?.ring(ring)?)
    }

    pub fn is_ring_closed(&self, ring: &str) -> bool {
        ring != PASSING && !self.is_open()
    }

    pub fn within(&self, ring: &str) -> Vec<Place> {
        match self.ring(ring) {
            Ok(known) => known
                .items
                .iter()
                .map(|item| placed(ring, item.id))
                .collect(),

            Err(_) => self
                .index
                .known
                .iter()
                .filter(|known| known.ring == ring)
                .map(|known| placed(ring, known.id))
                .collect(),
        }
    }

    pub fn knows(&self, place: &Place) -> bool {
        self.within(&place.ring).contains(place)
    }

    pub fn item(&self, place: &Place) -> Result<&Item, Refusal> {
        self.ring(&place.ring)?
            .items
            .iter()
            .find(|item| item.id == place.item)
            .ok_or(Refusal::NotThere)
    }

    pub fn with_all(&self, wanted: &Attributes) -> Vec<Place> {
        let kept: Vec<Place> = match &self.state {
            State::Open(vault) => vault
                .content
                .with_all(wanted)
                .map(|(ring, item)| placed(&ring.id, item.id))
                .collect(),

            _ => self
                .index
                .with_all(wanted)
                .map(|known| placed(&known.ring, known.id))
                .collect(),
        };

        kept.into_iter()
            .chain(
                self.passing
                    .with_all(wanted)
                    .map(|(ring, item)| placed(&ring.id, item.id)),
            )
            .collect()
    }

    pub fn may(&self, place: &Place, asker: &Asker) -> Result<(), Refusal> {
        self.may_do(place, Doing::Reads, asker)
    }

    pub fn may_put(&self, place: &Place, item: &Item, asker: &Asker) -> Result<(), Refusal> {
        let kept = self.item(place)?;
        let changes_nothing =
            (&kept.value, &kept.label, &kept.content) == (&item.value, &item.label, &item.content);

        if changes_nothing && self.may(place, asker).is_ok() {
            return Ok(());
        }

        self.may_do(place, Doing::Changes, asker)
    }

    pub fn may_do(&self, place: &Place, doing: Doing, asker: &Asker) -> Result<(), Refusal> {
        let item = self.item(place)?;

        if self.rule_of(&asker.program) == Rule::Never {
            return Err(Refusal::Never);
        }

        let content = self.content_with(&place.ring)?;
        let may = match doing {
            Doing::Reads => content.may(&asker.program, item),
            Doing::Changes | Doing::Deletes => content.may_change(&asker.program, item),
        };

        let sought = (place.clone(), doing);
        let is_allowed_once = self
            .allowed_once
            .get(&asker.name)
            .is_some_and(|allowed| allowed.contains(&sought));
        let is_refused = self
            .refusals
            .get(&refused(asker))
            .is_some_and(|refusals| refusals.entries.contains(&sought));

        match may {
            May::Never => Err(Refusal::Never),
            May::Read => Ok(()),
            May::Ask if !self.asks || is_allowed_once => Ok(()),
            May::Ask if is_refused => Err(Refusal::Never),
            May::Ask => Err(Refusal::MustAsk),
        }
    }

    pub fn is_refused(&self, place: &Place, asker: &Asker) -> bool {
        matches!(self.may(place, asker), Err(Refusal::Never))
    }

    pub fn reads(&mut self, place: &Place, asker: &Asker) -> Result<(Bytes, String), Refusal> {
        let may = self.may(place, asker);

        self.used = Instant::now();

        let came_of_it = match may {
            Ok(()) => Some(Outcome::Read),
            Err(Refusal::Never) => Some(self.why_never(place, asker)?),
            Err(_) => None,
        };

        if let Some(came_of_it) = came_of_it {
            self.content_mut(&place.ring)?.was_asked_for(
                place.item,
                &asker.program,
                came_of_it,
                now(),
            )?;
            self.is_unsaved |= place.ring != PASSING;
            self.tells(News::Else);
        }

        may?;

        let item = self.item(place)?;

        Ok((item.value.clone(), item.content.clone()))
    }

    fn why_never(&self, place: &Place, asker: &Asker) -> Result<Outcome, Refusal> {
        let content = self.content_with(&place.ring)?;

        Ok(match content.may(&asker.program, self.item(place)?) {
            _ if self.rule_of(&asker.program) == Rule::Never => Outcome::IsSetToNever,
            May::Never => Outcome::IsSetToNever,
            May::Read | May::Ask => Outcome::PersonSaidNo,
        })
    }

    fn rule_of(&self, program: &str) -> Rule {
        match &self.state {
            State::Open(vault) => vault
                .content
                .rules
                .get(program)
                .copied()
                .unwrap_or_default(),
            _ => Rule::Ask,
        }
    }

    pub fn keeps(
        &mut self,
        ring: &str,
        item: Item,
        replaces: bool,
        asker: &Asker,
    ) -> Result<Place, Refusal> {
        is_short_enough(&item)?;

        let replaced = self
            .ring(ring)?
            .the_same_as(&item)
            .filter(|_| replaces)
            .cloned();
        let known = replaced.as_ref().map(|known| placed(ring, known.id));

        if let Some(known) = &known {
            self.may_put(known, &item, asker)?;
        }

        self.has_room_for(ring, &item, replaced.as_ref())?;

        let id = self.content_mut(ring)?.keeps(ring, item, replaces, now())?;
        let place = placed(ring, id);

        self.has_changed(ring)?;

        if asker.program == UNKNOWN_PROGRAM {
            for doing in [Doing::Reads, Doing::Changes, Doing::Deletes] {
                self.was_answered(std::slice::from_ref(&place), doing, asker, true);
            }
        }

        self.tells(if known.is_some() {
            News::Changed(place.clone())
        } else {
            News::Came(place.clone())
        });
        Ok(place)
    }

    pub fn changes(
        &mut self,
        place: &Place,
        change: impl FnOnce(&mut Item),
    ) -> Result<(), Refusal> {
        let before = self.item(place)?.clone();
        let mut changed = before.clone();

        change(&mut changed);
        is_short_enough(&changed)?;
        self.has_room_for(&place.ring, &changed, Some(&before))?;
        changed.changed = now();
        *self.content_mut(&place.ring)?.item_mut(place.item)? = changed;
        self.has_changed(&place.ring)?;
        self.tells(News::Changed(place.clone()));
        Ok(())
    }

    pub fn moves(&mut self, place: &Place, to: &str) -> Result<(), Refusal> {
        self.item(place)?;

        if (place.ring == PASSING) != (to == PASSING) {
            return Err(Refusal::NotThere);
        }

        self.content_mut(to)?.moves(place.item, to, now())?;
        self.has_changed(to)?;
        self.tells(News::Went(place.clone()));
        self.tells(News::Came(placed(to, place.item)));
        Ok(())
    }

    pub fn forgets(&mut self, place: &Place) -> Result<(), Refusal> {
        self.item(place)?;
        self.content_mut(&place.ring)?.forgets(place.item, now())?;
        self.has_changed(&place.ring)?;
        self.tells(News::Went(place.clone()));
        Ok(())
    }

    pub fn adds_a_ring(
        &mut self,
        label: &str,
        is_usual: bool,
        by: &str,
    ) -> Result<String, Refusal> {
        const MOST: usize = 200;
        const MOST_OF_A_PROGRAM: usize = 20;

        is_a_short_name(label)?;

        let content = self.vault_mut()?;
        let of_the_program = content.rings.iter().filter(|ring| ring.by == by).count();

        if content.rings.len() >= MOST || !by.is_empty() && of_the_program >= MOST_OF_A_PROGRAM {
            return Err(Refusal::Full);
        }

        let id = content
            .adds_a_ring(label.to_owned(), by.to_owned(), now())
            .id
            .clone();

        if is_usual {
            content.usual.clone_from(&id);
        }

        self.has_changed(&id)?;
        self.tells(News::RingCame(id.clone()));
        Ok(id)
    }

    pub fn names_the_ring(&mut self, ring: &str, label: &str) -> Result<(), Refusal> {
        is_a_short_name(label)?;
        label.clone_into(&mut self.content_mut(ring)?.ring_mut(ring)?.label);
        self.has_changed(ring)?;
        self.tells(News::RingChanged(ring.to_owned()));
        Ok(())
    }

    pub fn makes_usual(&mut self, ring: &str) -> Result<(), Refusal> {
        let content = self.vault_mut()?;

        content.ring(ring)?;
        ring.clone_into(&mut content.usual);
        self.has_changed(ring)?;
        self.tells(News::RingChanged(ring.to_owned()));
        Ok(())
    }

    pub fn removes_the_ring(&mut self, ring: &str) -> Result<(), Refusal> {
        self.vault_mut()?.removes_the_ring(ring)?;
        self.has_changed(ring)?;
        self.tells(News::RingWent(ring.to_owned()));
        Ok(())
    }

    pub fn may_reshape(&self, ring: &str, asker: &Asker, deed: &Deed) -> Result<(), Refusal> {
        let known = self.ring(ring)?;
        let rule = self.rule_of(&asker.program);
        let within = self.within(ring);

        if rule == Rule::Never || within.iter().any(|place| self.is_refused(place, asker)) {
            return Err(Refusal::Never);
        }

        if !self.asks || rule == Rule::Always && asker.program != UNKNOWN_PROGRAM {
            return Ok(());
        }

        let is_their_own = known.by == asker.program && asker.program != UNKNOWN_PROGRAM;
        let may_delete_all_of_it = || {
            within
                .iter()
                .all(|place| self.may_do(place, Doing::Deletes, asker).is_ok())
        };

        let is_theirs_to_do = match deed {
            Deed::Renames(_) => is_their_own,
            Deed::Removes => is_their_own && may_delete_all_of_it(),
            Deed::BecomesTheUsual => false,
        };

        if is_theirs_to_do {
            return Ok(());
        }

        let has_said_no = self
            .refusals
            .get(&refused(asker))
            .is_some_and(|refusals| refusals.rings.contains(ring));

        Err(if has_said_no {
            Refusal::Never
        } else {
            Refusal::MustAsk
        })
    }

    pub fn is_kept_as_it_is(&mut self, ring: &str, asker: &Asker) {
        self.refusals
            .entry(refused(asker))
            .or_default()
            .rings
            .insert(ring.to_owned());
    }

    pub fn was_answered(
        &mut self,
        places: &[Place],
        doing: Doing,
        asker: &Asker,
        is_allowed: bool,
    ) {
        let answered = places.iter().map(|place| (place.clone(), doing));

        if is_allowed {
            self.allowed_once
                .entry(asker.name.clone())
                .or_default()
                .extend(answered);
            return;
        }

        self.refusals
            .entry(refused(asker))
            .or_default()
            .entries
            .extend(answered);

        for place in places {
            let noted = self.content_mut(&place.ring).and_then(|content| {
                Ok(content.was_asked_for(
                    place.item,
                    &asker.program,
                    Outcome::PersonSaidNo,
                    now(),
                )?)
            });

            self.is_unsaved |= noted.is_ok() && place.ring != PASSING;
        }

        self.tells(News::Else);
    }

    pub fn is_always_read_by(&mut self, places: &[Place], asker: &Asker) -> Result<(), Refusal> {
        if asker.program == UNKNOWN_PROGRAM {
            self.was_answered(places, Doing::Reads, asker, true);
            return Ok(());
        }

        let mut taken_over = Vec::new();

        for place in places {
            let item = self.content_mut(&place.ring)?.item_mut(place.item)?;

            if asker.runtime.as_ref() == Some(&item.by) {
                item.readers.remove(&item.by);
                item.by.clone_from(&asker.program);
                taken_over.push(place.clone());
            } else {
                item.readers.insert(asker.program.clone(), now());
            }
        }

        self.is_unsaved = true;
        self.saves()?;

        for place in taken_over {
            self.tells(News::Changed(place));
        }

        self.tells(News::Else);
        Ok(())
    }

    pub fn is_gone(&mut self, name: &str) {
        self.allowed_once.remove(name);
        self.refusals.retain(|refused, _| match refused {
            Refused::Process(process) => process.is_there(),
            Refused::Connection(known) => known != name,
        });
    }

    pub fn own_of(&mut self, program: &str) -> Result<Bytes, Refusal> {
        const LONG: usize = 64;

        if let Some(own) = self.vault_mut()?.own.get(program) {
            return Ok(own.clone());
        }

        let mut own = vec![0; LONG];

        vde_vault::fill(&mut own)?;

        let own = Bytes::owned(own);

        self.vault_mut()?
            .own
            .insert(program.to_owned(), own.clone());
        self.is_unsaved = true;
        self.saves()?;
        self.tells(News::Else);
        Ok(own)
    }

    pub fn rules(&mut self, change: impl FnOnce(&mut Content)) -> Result<(), Refusal> {
        change(self.vault_mut()?);
        self.is_unsaved = true;
        self.saves()?;
        self.tells(News::Else);
        Ok(())
    }

    pub fn listed(&self) -> Result<Listed, Refusal> {
        let State::Open(Vault { content, .. }) = &self.state else {
            return Err(Refusal::Closed);
        };
        let without_values = |ring: &Ring| Ring {
            items: ring
                .items
                .iter()
                .map(|item| Item {
                    value: Bytes::default(),
                    ..item.clone()
                })
                .collect(),
            ..ring.clone()
        };

        Ok(Listed {
            rings: content
                .rings
                .iter()
                .chain(&self.passing.rings)
                .map(without_values)
                .collect(),
            usual: content.usual.clone(),
            rules: content.rules.clone(),
            lately: content.lately.iter().cloned().collect(),
            own: content.own.keys().cloned().collect(),
        })
    }

    pub fn copied(&self, recipe: Recipe, key: &Key) -> Result<Bytes, Refusal> {
        let State::Open(vault) = &self.state else {
            return Err(Refusal::Closed);
        };

        Ok(Bytes::owned(vault.copied(By::Password, recipe, key)?))
    }

    pub fn begins_with_a_copy(
        &mut self,
        copy: &Bytes,
        key: &Key,
        (recipe, login): (Recipe, &Key),
    ) -> Result<usize, Refusal> {
        if !self.is_unreadable() {
            return Err(Refusal::CanBeRead);
        }

        let copy = opened_copy(copy, key)?;
        let mut vault = Vault::new(By::Login, recipe, login)?;

        for ring in &mut vault.content.rings {
            ring.made = now();
        }

        let many = vault.content.takes_in(copy.content, now());

        put_aside(&self.path, "damaged")?;
        self.newer = None;
        self.allowed_once.clear();
        self.refusals.clear();
        self.state = State::Open(vault);
        self.is_unsaved = true;
        self.used = Instant::now();
        self.is_shut_for_now = false;

        let saved = self.saves();

        self.openings += 1;
        self.wakes_who_waits();
        self.tells(News::Opened);
        saved.map(|()| many)
    }

    pub fn has_moved(&mut self, program: &str, to: &str) -> Result<(), Refusal> {
        if let Some(name) = [program, to]
            .into_iter()
            .find(|name| name.is_empty() || *name == UNKNOWN_PROGRAM)
        {
            return Err(Refusal::NobodyByThatName {
                name: name.to_owned(),
            });
        }

        is_a_short_name(to)?;
        self.vault_mut()?.has_moved(program, to);
        self.passing.has_moved(program, to);
        self.is_unsaved = true;
        self.saves()?;

        for ring in self.rings() {
            for place in self.within(&ring) {
                if self.item(&place).is_ok_and(|item| item.by == to) {
                    self.tells(News::Changed(place));
                }
            }
        }

        self.tells(News::Else);
        Ok(())
    }

    pub fn brings_back(&mut self, copy: &Bytes, key: &Key) -> Result<usize, Refusal> {
        let copy = opened_copy(copy, key)?;
        let before = self.rings();
        let many = self.vault_mut()?.takes_in(copy.content, now());

        self.is_unsaved = true;
        self.saves()?;

        for ring in self.rings() {
            self.tells(if before.contains(&ring) {
                News::RingChanged(ring)
            } else {
                News::RingCame(ring)
            });
        }

        Ok(many)
    }

    pub fn saves(&mut self) -> Result<(), Refusal> {
        if let State::Open(vault) = &self.state
            && self.is_unsaved
        {
            self.index = vault.is_kept_at(&self.path)?;
            self.is_unsaved = false;

            if self.has_a_new_password {
                match Closed::forgets_the_former(&self.path) {
                    Ok(()) => self.has_a_new_password = false,
                    Err(error) => eprintln!("vde-secrets: {error}"),
                }
            }
        }

        Ok(())
    }

    pub fn tells(&mut self, news: News) {
        self.listeners
            .retain(|listener| listener.try_send(news.clone()).is_ok());
    }

    fn recipe(&self) -> Recipe {
        match &self.state {
            State::Closed(closed) => closed.recipe(By::Login),
            State::Open(vault) => vault.recipe(By::Login),
            State::New | State::Unreadable(_) => None,
        }
        .unwrap_or(self.fresh)
    }

    fn content_with(&self, ring: &str) -> Result<&Content, Refusal> {
        match &self.state {
            _ if ring == PASSING => Ok(&self.passing),
            State::Open(vault) => Ok(&vault.content),
            State::Unreadable(_) => Err(Refusal::Unreadable),
            State::New | State::Closed(_) => Err(Refusal::Closed),
        }
    }

    fn content_mut(&mut self, ring: &str) -> Result<&mut Content, Refusal> {
        if ring == PASSING {
            Ok(&mut self.passing)
        } else {
            self.vault_mut()
        }
    }

    fn vault_mut(&mut self) -> Result<&mut Content, Refusal> {
        self.used = Instant::now();

        match &mut self.state {
            State::Open(vault) => Ok(&mut vault.content),
            State::Unreadable(_) => Err(Refusal::Unreadable),
            State::New | State::Closed(_) => Err(Refusal::Closed),
        }
    }

    fn has_room_for(
        &self,
        ring: &str,
        item: &Item,
        replaced: Option<&Item>,
    ) -> Result<(), Refusal> {
        const MOST_ENTRIES: usize = 10_000;
        const MOST_BYTES: usize = 16 << 20;

        if replaced.is_some_and(|replaced| item.length() <= replaced.length()) {
            return Ok(());
        }

        let (entries, bytes) = self
            .content_with(ring)?
            .rings
            .iter()
            .flat_map(|ring| &ring.items)
            .filter(|known| replaced.is_none_or(|replaced| known.id != replaced.id))
            .fold((1, item.length()), |(entries, bytes), item| {
                (entries + 1, bytes + item.length())
            });

        if entries > MOST_ENTRIES || bytes > MOST_BYTES {
            return Err(Refusal::Full);
        }

        Ok(())
    }

    fn has_changed(&mut self, ring: &str) -> Result<(), Refusal> {
        self.is_unsaved |= ring != PASSING;
        self.saves()
    }

    fn wakes_who_waits(&mut self) {
        for waiting in self.waiting.drain(..) {
            let _ = waiting.try_send(());
        }
    }
}

fn put_aside(path: &Path, named: &str) -> Result<(), Refusal> {
    let aside = path.with_added_extension(format!("{named}-{}", now()));

    fs::rename(path, &aside).map_err(|source| Refusal::NotPutAside { source })
}

fn refused(asker: &Asker) -> Refused {
    asker
        .process
        .map_or_else(|| Refused::Connection(asker.name.clone()), Refused::Process)
}

fn opened_copy(copy: &Bytes, key: &Key) -> Result<Vault, Refusal> {
    let copy = Closed::understood(copy.reveal())?;
    let by = [By::Password, By::Login]
        .into_iter()
        .find(|by| copy.recipe(*by).is_some())
        .unwrap_or(By::Password);

    Ok(copy.opened(by, key)?)
}

fn is_short_enough(item: &Item) -> Result<(), Refusal> {
    const MOST: usize = 1 << 20;

    is_no_longer_than(MOST, item.length())
}

fn is_a_short_name(name: &str) -> Result<(), Refusal> {
    const MOST: usize = 1024;

    is_no_longer_than(MOST, name.len())
}

const fn is_no_longer_than(most: usize, length: usize) -> Result<(), Refusal> {
    if length > most {
        return Err(Refusal::TooLong { length, most });
    }

    Ok(())
}

fn placed(ring: &str, item: Id) -> Place {
    Place {
        ring: ring.to_owned(),
        item,
    }
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::PathBuf, process, time::UNIX_EPOCH};

    use vde_core::Secret;
    use vde_kin::Process;
    use vde_vault::{
        Attributes, Bytes, Closed, Item, Key, Outcome, PASSING, Place, Recipe, Rule, Trouble,
        UNKNOWN_PROGRAM, USUAL,
    };
    use vde_work::Doing;

    use super::{Asker, Deed, News, Opened, Refusal, Safe};

    fn at(name: &str) -> PathBuf {
        let folder = env::temp_dir().join(format!("vde-safe-{name}-{}", process::id()));

        let _ = fs::remove_dir_all(&folder);

        fs::create_dir_all(&folder).unwrap();
        folder.join("secrets")
    }

    fn key(recipe: &Recipe, password: &str) -> Key {
        recipe.makes(&Secret::of(password)).unwrap()
    }

    fn opens(safe: &mut Safe, password: &str, is_checked: bool) -> Result<Opened, Refusal> {
        let recipe = safe.stands().recipe;

        safe.opens(recipe, &key(&recipe, password), is_checked)
    }

    fn asker(program: &str) -> Asker {
        Asker {
            name: format!(":1.{}", program.len()),
            process: None,
            program: program.to_owned(),
            runtime: None,
            is_ours: false,
        }
    }

    fn wanted(user: &str) -> Attributes {
        [("user".to_owned(), user.to_owned())].into()
    }

    fn item(user: &str, by: &str) -> Item {
        Item {
            label: user.to_owned(),
            attributes: wanted(user),
            value: Bytes::of(b"hunter2"),
            by: by.to_owned(),
            ..Item::default()
        }
    }

    #[test]
    fn what_is_kept_is_found_while_locked_and_read_only_once_it_is_open() {
        let path = at("locked");
        let mut safe = Safe::at(path.clone()).unwrap();
        let git = asker("git");

        assert!(safe.stands().is_new);
        assert!(matches!(
            safe.keeps(USUAL, item("ada", "git"), true, &git),
            Err(Refusal::Closed)
        ));
        assert_eq!(opens(&mut safe, "open", true).unwrap(), Opened::Open);

        let place = safe.keeps(USUAL, item("ada", "git"), true, &git).unwrap();

        safe.closes().unwrap();

        let mut safe = Safe::at(path.clone()).unwrap();

        assert!(!safe.is_open());
        assert_eq!(safe.with_all(&wanted("ada")), std::slice::from_ref(&place));
        assert!(safe.with_all(&wanted("ben")).is_empty());
        assert!(matches!(safe.reads(&place, &git), Err(Refusal::Closed)));
        assert_eq!(opens(&mut safe, "shut", false).unwrap(), Opened::WrongKey);
        assert_eq!(opens(&mut safe, "open", true).unwrap(), Opened::Open);
        assert_eq!(safe.reads(&place, &git).unwrap().0.reveal(), b"hunter2");

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn nobody_fills_the_keyring_with_more_than_it_takes() {
        let path = at("full");
        let mut safe = Safe::at(path.clone()).unwrap();
        let git = asker("git");
        let heavy = |length: usize| Item {
            value: Bytes::owned(vec![7; length]),
            ..item("ada", "git")
        };

        opens(&mut safe, "open", true).unwrap();

        assert!(matches!(
            safe.keeps(PASSING, heavy(2 << 20), false, &git),
            Err(Refusal::TooLong { .. })
        ));

        let place = safe.keeps(PASSING, item("ada", "git"), true, &git).unwrap();
        let grown = safe.changes(&place, |item| item.label = "a".repeat(2 << 20));

        assert!(matches!(grown, Err(Refusal::TooLong { .. })));
        assert_eq!(safe.item(&place).unwrap().label, "ada");

        let many = (0..40)
            .take_while(|_| safe.keeps(PASSING, heavy(1 << 19), false, &git).is_ok())
            .count();

        assert_eq!(many, 31);
        assert!(matches!(
            safe.keeps(PASSING, heavy(1 << 19), false, &git),
            Err(Refusal::Full)
        ));
        assert!(matches!(
            safe.changes(&place, |item| item.value = Bytes::owned(vec![7; 1 << 19])),
            Err(Refusal::Full)
        ));
        assert!(matches!(
            safe.keeps(PASSING, heavy(1 << 19), true, &git),
            Err(Refusal::Full)
        ));

        safe.keeps(PASSING, item("ada", "git"), true, &git).unwrap();

        assert!(matches!(
            safe.adds_a_ring(&"a".repeat(5000), false, "git"),
            Err(Refusal::TooLong { .. })
        ));

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn another_program_is_told_nothing_until_the_person_was_asked() {
        let path = at("asks");
        let mut safe = Safe::at(path.clone()).unwrap();
        let (git, other) = (asker("git"), asker("other"));

        opens(&mut safe, "open", true).unwrap();

        let place = safe.keeps(USUAL, item("ada", "git"), true, &git).unwrap();
        let places = [place.clone()];

        assert!(matches!(safe.reads(&place, &other), Err(Refusal::MustAsk)));
        assert!(matches!(
            safe.keeps(USUAL, item("ada", "other"), true, &other),
            Err(Refusal::MustAsk)
        ));

        safe.was_answered(&places, Doing::Reads, &other, true);

        assert!(safe.reads(&place, &other).is_ok());

        safe.is_gone(&other.name);

        assert!(matches!(safe.reads(&place, &other), Err(Refusal::MustAsk)));

        safe.was_answered(&places, Doing::Reads, &other, false);

        assert!(matches!(safe.reads(&place, &other), Err(Refusal::Never)));

        safe.is_gone(&other.name);
        safe.is_always_read_by(&places, &other).unwrap();

        assert!(safe.reads(&place, &other).is_ok());

        safe.rules(|content| {
            content.rules.insert(other.program.clone(), Rule::Never);
        })
        .unwrap();

        assert!(matches!(safe.reads(&place, &other), Err(Refusal::Never)));
        assert!(
            safe.listed()
                .unwrap()
                .lately
                .iter()
                .any(|read| read.came_of_it == Outcome::IsSetToNever)
        );

        safe.rules(|content| content.rules.clear()).unwrap();
        safe.asks = false;

        assert!(safe.reads(&place, &asker("third")).is_ok());

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn who_may_read_an_entry_changes_or_deletes_it_only_once_that_was_allowed() {
        let path = at("doing");
        let mut safe = Safe::at(path.clone()).unwrap();
        let (git, other) = (asker("git"), asker("other"));

        opens(&mut safe, "open", true).unwrap();

        let place = safe.keeps(USUAL, item("ada", "git"), true, &git).unwrap();
        let places = [place.clone()];
        let newer = Item {
            value: Bytes::of(b"newer"),
            ..item("ada", "other")
        };

        safe.is_always_read_by(&places, &other).unwrap();

        assert!(safe.may(&place, &other).is_ok());
        assert!(
            safe.keeps(USUAL, item("ada", "other"), true, &other)
                .is_ok()
        );
        assert!(matches!(
            safe.keeps(USUAL, newer.clone(), true, &other),
            Err(Refusal::MustAsk)
        ));

        safe.was_answered(&places, Doing::Changes, &other, true);

        assert!(safe.keeps(USUAL, newer, true, &other).is_ok());
        assert!(matches!(
            safe.may_do(&place, Doing::Deletes, &other),
            Err(Refusal::MustAsk)
        ));

        safe.was_answered(&places, Doing::Deletes, &other, false);

        assert!(matches!(
            safe.may_do(&place, Doing::Deletes, &other),
            Err(Refusal::Never)
        ));
        assert!(safe.may(&place, &other).is_ok());
        assert!(safe.may_do(&place, Doing::Deletes, &git).is_ok());

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_refusal_lasts_until_the_program_ends_however_often_it_connects() {
        let path = at("refused-for-good");
        let mut safe = Safe::at(path.clone()).unwrap();
        let git = asker("git");
        let mut program = process::Command::new("sleep").arg("30").spawn().unwrap();

        let running = Process::of(program.id());
        let comes = |name: &str, process| Asker {
            name: name.to_owned(),
            process,
            program: "other".to_owned(),
            runtime: None,
            is_ours: false,
        };

        let (first, again) = (comes(":1.1", running), comes(":1.2", running));

        opens(&mut safe, "open", true).unwrap();

        let place = safe.keeps(USUAL, item("ada", "git"), true, &git).unwrap();
        let ring = safe.adds_a_ring("Work", false, "git").unwrap();

        safe.was_answered(std::slice::from_ref(&place), Doing::Reads, &first, false);
        safe.is_kept_as_it_is(&ring, &first);
        safe.is_gone(&first.name);
        safe.closes().unwrap();
        opens(&mut safe, "open", true).unwrap();

        assert!(matches!(safe.may(&place, &again), Err(Refusal::Never)));
        assert!(matches!(
            safe.may_reshape(&ring, &again, &Deed::Removes),
            Err(Refusal::Never)
        ));

        program.kill().unwrap();
        program.wait().unwrap();
        safe.is_gone(&again.name);

        assert!(safe.refusals.is_empty());
        assert!(matches!(
            safe.may(&place, &comes(":1.3", None)),
            Err(Refusal::MustAsk)
        ));

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn once_the_password_changed_no_file_opens_with_the_former_one() {
        for is_open_meanwhile in [true, false] {
            let path = at(if is_open_meanwhile {
                "changed-open"
            } else {
                "changed-shut"
            });
            let former = path.with_added_extension("before");
            let mut safe = Safe::at(path.clone()).unwrap();
            let git = asker("git");

            opens(&mut safe, "first", true).unwrap();
            safe.keeps(USUAL, item("ada", "git"), true, &git).unwrap();

            assert!(former.exists());

            if !is_open_meanwhile {
                safe.closes().unwrap();

                assert_eq!(opens(&mut safe, "second", true).unwrap(), Opened::WrongKey);
                assert_eq!(opens(&mut safe, "first", false).unwrap(), Opened::Open);
            } else {
                assert_eq!(opens(&mut safe, "second", true).unwrap(), Opened::Open);
            }

            assert!(!former.exists());

            let mut again = Safe::at(path.clone()).unwrap();

            assert_eq!(opens(&mut again, "first", false).unwrap(), Opened::WrongKey);
            assert_eq!(opens(&mut again, "second", true).unwrap(), Opened::Open);
            assert_eq!(again.with_all(&wanted("ada")).len(), 1);

            again.keeps(USUAL, item("ben", "git"), true, &git).unwrap();

            assert!(former.exists());

            fs::remove_dir_all(path.parent().unwrap()).unwrap();
        }
    }

    #[test]
    fn a_program_that_cannot_be_told_is_asked_about_each_time_it_comes() {
        let path = at("nobody");
        let mut safe = Safe::at(path.clone()).unwrap();
        let comes = |name: &str| Asker {
            name: name.to_owned(),
            process: None,
            program: UNKNOWN_PROGRAM.to_owned(),
            runtime: None,
            is_ours: false,
        };
        let (first, second) = (comes(":1.1"), comes(":1.2"));

        opens(&mut safe, "open", true).unwrap();

        let place = safe.keeps(USUAL, item("ada", "?"), true, &first).unwrap();
        let places = [place.clone()];

        assert!(safe.reads(&place, &first).is_ok());
        assert!(matches!(safe.reads(&place, &second), Err(Refusal::MustAsk)));
        assert!(matches!(
            safe.keeps(USUAL, item("ada", "?"), true, &second),
            Err(Refusal::MustAsk)
        ));

        safe.is_always_read_by(&places, &second).unwrap();

        assert!(safe.reads(&place, &second).is_ok());
        assert!(safe.item(&place).unwrap().readers.is_empty());

        safe.is_gone(&second.name);

        assert!(matches!(safe.reads(&place, &second), Err(Refusal::MustAsk)));

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_program_that_is_set_to_never_reads_nothing_that_lasts_for_the_session_either() {
        let path = at("never-passing");
        let mut safe = Safe::at(path.clone()).unwrap();
        let (git, other) = (asker("git"), asker("other"));

        opens(&mut safe, "open", true).unwrap();

        let place = safe.keeps(PASSING, item("ada", "git"), true, &git).unwrap();

        safe.rules(|content| {
            content.rules.insert(other.program.clone(), Rule::Never);
        })
        .unwrap();

        assert!(safe.is_refused(&place, &other));
        assert!(safe.reads(&place, &git).is_ok());

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn one_program_makes_no_more_than_its_share_of_keyrings() {
        let path = at("rings");
        let mut safe = Safe::at(path.clone()).unwrap();

        opens(&mut safe, "open", true).unwrap();

        let made = (0..30)
            .take_while(|_| safe.adds_a_ring("Mine", false, "loud").is_ok())
            .count();

        assert_eq!(made, 20);
        assert!(matches!(
            safe.adds_a_ring("Mine", false, "loud"),
            Err(Refusal::Full)
        ));
        assert!(safe.adds_a_ring("Work", false, "quiet").is_ok());
        assert!(safe.adds_a_ring("Home", false, "").is_ok());

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_keyring_is_changed_unasked_only_by_who_made_it_or_may_read_everything() {
        let path = at("reshape");
        let mut safe = Safe::at(path.clone()).unwrap();
        let (git, other) = (asker("git"), asker("other"));
        let renames = Deed::Renames("Stuff".to_owned());

        opens(&mut safe, "open", true).unwrap();

        let ring = safe.adds_a_ring("Work", false, &git.program).unwrap();

        for deed in [&renames, &Deed::Removes] {
            assert!(safe.may_reshape(&ring, &git, deed).is_ok());
            assert!(matches!(
                safe.may_reshape(&ring, &other, deed),
                Err(Refusal::MustAsk)
            ));
            assert!(matches!(
                safe.may_reshape(USUAL, &git, deed),
                Err(Refusal::MustAsk)
            ));
        }

        assert!(matches!(
            safe.may_reshape(&ring, &git, &Deed::BecomesTheUsual),
            Err(Refusal::MustAsk)
        ));

        safe.keeps(&ring, item("ada", "other"), true, &other)
            .unwrap();

        assert!(safe.may_reshape(&ring, &git, &renames).is_ok());
        assert!(matches!(
            safe.may_reshape(&ring, &git, &Deed::Removes),
            Err(Refusal::MustAsk)
        ));

        safe.is_kept_as_it_is(&ring, &other);

        assert!(matches!(
            safe.may_reshape(&ring, &other, &renames),
            Err(Refusal::Never)
        ));

        safe.is_gone(&other.name);
        safe.rules(|content| content.is_ruled(other.program.clone(), Rule::Always))
            .unwrap();

        assert!(safe.may_reshape(USUAL, &other, &Deed::Removes).is_ok());

        safe.rules(|content| content.is_ruled(other.program.clone(), Rule::Never))
            .unwrap();

        assert!(matches!(
            safe.may_reshape(USUAL, &other, &renames),
            Err(Refusal::Never)
        ));

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_new_password_of_the_login_opens_it_once_the_former_was_said() {
        let path = at("former");
        let mut safe = Safe::at(path.clone()).unwrap();

        opens(&mut safe, "old", true).unwrap();
        safe.closes().unwrap();

        assert_eq!(opens(&mut safe, "new", true).unwrap(), Opened::WrongKey);
        assert!(safe.stands().wants_the_former_password);
        assert_eq!(opens(&mut safe, "guess", false).unwrap(), Opened::WrongKey);
        assert_eq!(opens(&mut safe, "old", false).unwrap(), Opened::Open);
        assert!(!safe.stands().wants_the_former_password);

        safe.closes().unwrap();

        assert_eq!(opens(&mut safe, "old", false).unwrap(), Opened::WrongKey);
        assert_eq!(opens(&mut safe, "new", true).unwrap(), Opened::Open);
        assert_eq!(opens(&mut safe, "newer", true).unwrap(), Opened::Open);

        safe.closes().unwrap();

        assert_eq!(opens(&mut safe, "newer", true).unwrap(), Opened::Open);

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn who_forgot_the_former_password_begins_anew_and_the_old_file_stays() {
        let path = at("anew");
        let mut safe = Safe::at(path.clone()).unwrap();
        let git = asker("git");

        assert!(safe.begins_anew().is_err());

        opens(&mut safe, "old", true).unwrap();
        safe.keeps(USUAL, item("ada", "git"), true, &git).unwrap();
        safe.closes().unwrap();
        opens(&mut safe, "new", true).unwrap();

        assert_eq!(safe.begins_anew().unwrap(), Opened::Open);
        assert!(safe.with_all(&wanted("ada")).is_empty());
        assert!(
            fs::read_dir(path.parent().unwrap())
                .unwrap()
                .flatten()
                .any(|file| file.file_name().to_string_lossy().contains("forgotten"))
        );

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_file_that_is_no_vault_is_never_written_over() {
        let path = at("odd");

        fs::write(&path, b"VDEVAULT\x07 of a newer VDE").unwrap();

        let mut safe = Safe::at(path.clone()).unwrap();

        assert!(safe.is_unreadable());
        assert!(matches!(
            opens(&mut safe, "open", true),
            Err(Refusal::Unreadable)
        ));
        assert_eq!(fs::read(&path).unwrap(), b"VDEVAULT\x07 of a newer VDE");

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_copy_is_brought_back_over_a_file_that_cannot_be_read_and_that_file_is_put_aside() {
        const ODD: &[u8] = b"VDEVAULT\x07 of a newer VDE";

        let (from, path) = (at("copied-from"), at("brought-over"));
        let mut before = Safe::at(from.clone()).unwrap();

        opens(&mut before, "open", true).unwrap();
        before
            .keeps(
                USUAL,
                item("ada", "/usr/bin/git"),
                true,
                &asker("/usr/bin/git"),
            )
            .unwrap();

        let of_the_copy = Recipe::fresh().unwrap();
        let copy = before
            .copied(of_the_copy, &key(&of_the_copy, "copy"))
            .unwrap();

        fs::write(&path, ODD).unwrap();

        let mut safe = Safe::at(path.clone()).unwrap();

        let recipe = safe.stands().recipe;
        let login = key(&recipe, "login");

        assert_eq!(safe.stands().trouble, Some(Trouble::IsOfANewerVersion));
        assert!(matches!(
            safe.begins_with_a_copy(&copy, &key(&of_the_copy, "wrong"), (recipe, &login)),
            Err(Refusal::Vault(vde_vault::Error::WrongKey))
        ));
        assert_eq!(fs::read(&path).unwrap(), ODD);

        let many = safe
            .begins_with_a_copy(&copy, &key(&of_the_copy, "copy"), (recipe, &login))
            .unwrap();

        assert_eq!(many, 1);
        assert_eq!(safe.stands().trouble, None);
        assert!(safe.is_open());
        assert!(matches!(
            safe.begins_with_a_copy(&copy, &key(&of_the_copy, "copy"), (recipe, &login)),
            Err(Refusal::CanBeRead)
        ));

        let is_put_aside = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .flatten()
            .any(|file| fs::read(file.path()).unwrap() == ODD);

        assert!(is_put_aside);

        let mut again = Safe::at(path.clone()).unwrap();

        opens(&mut again, "login", true).unwrap();

        assert_eq!(again.with_all(&wanted("ada")).len(), 1);

        fs::remove_dir_all(from.parent().unwrap()).unwrap();
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_keyring_that_proves_damaged_as_it_is_opened_says_so_before_the_next_password() {
        let path = at("damaged");
        let mut safe = Safe::at(path.clone()).unwrap();

        opens(&mut safe, "open", true).unwrap();
        safe.closes().unwrap();

        let mut bytes = fs::read(&path).unwrap();

        *bytes.last_mut().unwrap() ^= 1;
        fs::write(&path, &bytes).unwrap();

        let mut safe = Safe::at(path.clone()).unwrap();

        assert_eq!(safe.stands().trouble, None);
        assert!(opens(&mut safe, "open", true).is_err());
        assert_eq!(safe.stands().trouble, Some(Trouble::IsDamaged));
        assert_eq!(fs::read(&path).unwrap(), bytes);

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_keyring_with_a_damaged_front_is_put_aside_and_the_one_of_the_day_before_is_kept() {
        const DAMAGED: &[u8] = b"zeroes where a vault was";

        let path = at("damaged-front");
        let former = path.with_added_extension("before");
        let mut safe = Safe::at(path.clone()).unwrap();
        let git = asker("git");

        opens(&mut safe, "open", true).unwrap();
        safe.keeps(USUAL, item("ada", "git"), true, &git).unwrap();
        safe.closes().unwrap();
        fs::rename(&path, &former).unwrap();
        fs::File::open(&former)
            .unwrap()
            .set_modified(UNIX_EPOCH)
            .unwrap();
        fs::write(&path, DAMAGED).unwrap();

        let mut safe = Safe::at(path.clone()).unwrap();

        opens(&mut safe, "open", true).unwrap();
        safe.keeps(USUAL, item("ben", "git"), true, &git).unwrap();

        let is_put_aside = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .flatten()
            .any(|file| {
                file.file_name().to_string_lossy().contains("damaged-")
                    && fs::read(file.path()).unwrap() == DAMAGED
            });

        assert!(is_put_aside);
        assert!(Closed::former(&path).is_ok());

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_keyring_that_cannot_be_written_locks_all_the_same_and_is_written_once_it_can_be() {
        let path = at("disk-is-full");
        let in_the_way = path.with_added_extension("new");
        let mut safe = Safe::at(path.clone()).unwrap();
        let git = asker("git");

        opens(&mut safe, "open", true).unwrap();
        fs::create_dir(&in_the_way).unwrap();

        assert!(safe.keeps(USUAL, item("ada", "git"), true, &git).is_err());
        assert!(safe.closes().is_err());
        assert!(!safe.is_open());

        fs::remove_dir(&in_the_way).unwrap();
        opens(&mut safe, "open", true).unwrap();

        assert_eq!(
            Safe::at(path.clone())
                .unwrap()
                .with_all(&wanted("ada"))
                .len(),
            1
        );

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    const ELECTRON: &str = "/usr/lib/electron43/electron";
    const MAIL: &str = "script:/usr/lib/mail/app.asar";
    const CHAT: &str = "script:/usr/lib/chat/app.asar";

    fn on_electron(program: &str) -> Asker {
        Asker {
            name: format!(":2.{program}"),
            runtime: Some(ELECTRON.to_owned()),
            ..asker(program)
        }
    }

    #[test]
    fn two_apps_on_one_runtime_do_not_read_what_the_other_kept() {
        let path = at("runtime-apart");
        let mut safe = Safe::at(path.clone()).unwrap();
        let (mail, chat) = (on_electron(MAIL), on_electron(CHAT));

        opens(&mut safe, "open", true).unwrap();

        let of_mail = safe.keeps(USUAL, item("ada", MAIL), true, &mail).unwrap();
        let of_chat = safe.keeps(USUAL, item("ben", CHAT), true, &chat).unwrap();

        assert!(safe.reads(&of_mail, &mail).is_ok());
        assert!(safe.reads(&of_chat, &chat).is_ok());
        assert!(matches!(safe.reads(&of_mail, &chat), Err(Refusal::MustAsk)));
        assert!(matches!(safe.reads(&of_chat, &mail), Err(Refusal::MustAsk)));

        safe.is_always_read_by(std::slice::from_ref(&of_mail), &chat)
            .unwrap();

        assert_eq!(safe.item(&of_mail).unwrap().by, MAIL);
        assert!(safe.reads(&of_mail, &chat).is_ok());
        assert!(safe.reads(&of_mail, &mail).is_ok());

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn what_a_runtime_kept_becomes_the_askers_only_once_it_may_always_read_it() {
        let path = at("runtime-kept");
        let mut safe = Safe::at(path.clone()).unwrap();
        let runtime = asker(ELECTRON);
        let (mail, chat) = (on_electron(MAIL), on_electron(CHAT));

        opens(&mut safe, "open", true).unwrap();

        let mut kept = item("ada", ELECTRON);

        kept.readers.insert(ELECTRON.to_owned(), 1);

        let place = safe.keeps(USUAL, kept, true, &runtime).unwrap();
        let places = std::slice::from_ref(&place);

        safe.rules(|content| {
            content.rules.insert(ELECTRON.to_owned(), Rule::Always);
        })
        .unwrap();

        assert!(matches!(safe.reads(&place, &mail), Err(Refusal::MustAsk)));

        safe.was_answered(places, Doing::Reads, &mail, true);

        assert!(safe.reads(&place, &mail).is_ok());
        assert_eq!(safe.item(&place).unwrap().by, ELECTRON);

        safe.is_gone(&mail.name);

        assert!(matches!(safe.reads(&place, &mail), Err(Refusal::MustAsk)));

        safe.was_answered(places, Doing::Reads, &mail, false);

        assert!(matches!(safe.reads(&place, &mail), Err(Refusal::Never)));
        assert_eq!(safe.item(&place).unwrap().by, ELECTRON);

        safe.is_gone(&mail.name);

        safe.is_always_read_by(places, &mail).unwrap();

        let item = safe.item(&place).unwrap();

        assert_eq!(item.by, MAIL);
        assert!(!item.readers.contains_key(ELECTRON));
        assert!(!item.readers.contains_key(MAIL));
        assert!(safe.reads(&place, &mail).is_ok());
        assert!(safe.may_do(&place, Doing::Changes, &mail).is_ok());
        assert!(safe.may_do(&place, Doing::Deletes, &mail).is_ok());
        assert!(matches!(safe.reads(&place, &chat), Err(Refusal::MustAsk)));

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn only_what_was_kept_by_the_runtime_the_asker_runs_on_goes_over() {
        let path = at("runtime-other");
        let mut safe = Safe::at(path.clone()).unwrap();
        let (mail, git) = (on_electron(MAIL), asker("/usr/bin/git"));

        opens(&mut safe, "open", true).unwrap();

        let of_git = safe
            .keeps(USUAL, item("ada", &git.program), true, &git)
            .unwrap();
        let of_another_electron = safe
            .keeps(
                USUAL,
                item("ben", "/usr/lib/electron42/electron"),
                true,
                &git,
            )
            .unwrap();

        safe.is_always_read_by(&[of_git.clone(), of_another_electron.clone()], &mail)
            .unwrap();

        assert_eq!(safe.item(&of_git).unwrap().by, git.program);
        assert_eq!(
            safe.item(&of_another_electron).unwrap().by,
            "/usr/lib/electron42/electron"
        );
        assert!(safe.item(&of_git).unwrap().readers.contains_key(MAIL));

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_keyring_of_before_opens_with_all_it_held_under_the_runtimes_name() {
        let path = at("runtime-before");
        let mut safe = Safe::at(path.clone()).unwrap();
        let runtime = asker(ELECTRON);

        opens(&mut safe, "open", true).unwrap();

        for user in ["ada", "ben"] {
            safe.keeps(USUAL, item(user, ELECTRON), true, &runtime)
                .unwrap();
        }

        safe.rules(|content| {
            content.rules.insert(ELECTRON.to_owned(), Rule::Never);
        })
        .unwrap();
        safe.closes().unwrap();

        drop(safe);

        let mut safe = Safe::at(path.clone()).unwrap();

        opens(&mut safe, "open", true).unwrap();

        let listed = safe.listed().unwrap();

        assert_eq!(listed.rules.get(ELECTRON), Some(&Rule::Never));
        assert_eq!(
            listed
                .rings
                .iter()
                .flat_map(|ring| &ring.items)
                .filter(|item| item.by == ELECTRON)
                .count(),
            2
        );

        for place in safe.with_all(&wanted("ada")) {
            assert!(matches!(
                safe.reads(&place, &on_electron(MAIL)),
                Err(Refusal::MustAsk)
            ));
            assert!(matches!(safe.reads(&place, &runtime), Err(Refusal::Never)));
        }

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_program_that_moved_is_not_asked_about_and_nobody_moves_to_what_cannot_be_told() {
        let path = at("moved");
        let mut safe = Safe::at(path.clone()).unwrap();
        let (old, new) = (asker("/usr/bin/git"), asker("/opt/git/bin/git"));

        opens(&mut safe, "open", true).unwrap();

        let place = safe
            .keeps(USUAL, item("ada", &old.program), true, &old)
            .unwrap();

        assert!(matches!(safe.may(&place, &new), Err(Refusal::MustAsk)));

        for nobody in ["", UNKNOWN_PROGRAM] {
            assert!(matches!(
                safe.has_moved(&old.program, nobody),
                Err(Refusal::NobodyByThatName { .. })
            ));
        }

        safe.has_moved(&old.program, &new.program).unwrap();

        assert!(safe.may(&place, &new).is_ok());
        assert!(matches!(safe.may(&place, &old), Err(Refusal::MustAsk)));

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn what_lasts_for_the_session_needs_no_password_and_reaches_no_disk() {
        let path = at("passing");
        let mut safe = Safe::at(path.clone()).unwrap();
        let git = asker("git");

        let place = safe.keeps(PASSING, item("ada", "git"), true, &git).unwrap();

        assert!(safe.reads(&place, &git).is_ok());
        assert!(!path.exists());

        opens(&mut safe, "open", true).unwrap();
        safe.closes().unwrap();

        assert!(safe.reads(&place, &git).is_ok());
        assert!(safe.moves(&place, USUAL).is_err());

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn who_listens_hears_what_came_and_went_and_who_waits_is_woken_by_opening() {
        let path = at("news");
        let mut safe = Safe::at(path.clone()).unwrap();

        let (news, opened) = (safe.listens(), safe.waits_for_a_change());
        let git = asker("git");

        assert!(opened.try_recv().is_err());

        opens(&mut safe, "open", true).unwrap();

        assert!(opened.try_recv().is_ok());

        let place: Place = safe.keeps(USUAL, item("ada", "git"), true, &git).unwrap();

        safe.keeps(USUAL, item("ada", "git"), true, &git).unwrap();
        safe.forgets(&place).unwrap();

        let heard: Vec<News> = std::iter::from_fn(|| news.try_recv().ok()).collect();

        assert_eq!(
            heard,
            [
                News::Opened,
                News::Came(place.clone()),
                News::Changed(place.clone()),
                News::Went(place)
            ]
        );

        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
