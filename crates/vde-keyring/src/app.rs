use std::{
    io,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

use jiff::ZonedDateTime;
use vde_core::{Chord, Key, Keypad, Modifiers, Picture, Secret, Stroke};
use vde_dates::Dates;
use vde_programs::Dress;
use vde_toolkit::{
    About, Alone, App, AskedAgain, Command, Desk, Dialog, Element, Heeded, Input, Keys, Post,
    Resting, Stepping, TitleButton, Tone, Visited,
    config::{self, Settings},
    own_name,
    theme::Appearance,
    widgets::{Entry, Icon, Measure, Rect},
};
use vde_vault::{
    Bytes, Change, Listed, PASSING, Place, Recipe, Request, RingChange, Rule, Stands, Trouble,
    USUAL,
};
use vde_wallets::{Desktop, Wallet};
use vde_work::{Asked, Choosing, Wanted};

use crate::{
    error::{NotBroughtBack, NotBroughtOver, Refusal},
    keeper::{Answer, Courier, Door, Errand, Hands, InTheWallet, Purpose},
    looking::{Face, Faces, Looker, place_of, program_at},
    model::{self, NOBODY},
    times::Times,
    words,
};

pub const CLIPBOARD_KEEPS: Duration = Duration::from_secs(30);
pub const UNDO_LASTS: Duration = Duration::from_secs(8);
pub const RESTS: [u32; 5] = [0, 5, 15, 30, 60];
pub const SEARCH: &str = "search";
pub const PASSWORD: &str = "password";
pub const NEW_SECRET: &str = "new-secret";
pub const NEW_NAME: &str = "new-name";
pub const RING_NAME: &str = "ring-name";
pub const NEW_RING: &str = "new-ring";
pub const COPY_PASSWORD: &str = "copy-password";
pub const COPY_PASSWORD_AGAIN: &str = "copy-password-again";
pub const LOGIN_PASSWORD: &str = "login-password";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Reaching,
    Unreachable,
    NotVerified,
    Locked {
        has_a_former_password: bool,
    },
    WillNotOpen(Trouble),
    Open,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Unlocking {
    #[default]
    Awaited,
    Checked,
    NotThePassword,
    NotTheFormer,
    CannotCheck,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    Program(String),
    Ring(String),
    Lately,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Editing {
    Name {
        place: Place,
        name: String,
    },
    Value {
        place: Place,
        typed: Secret,
        is_hidden: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BroughtOver {
    Asked,
    Refused(NotBroughtOver),
    Opens,
    Opened(InTheWallet),
    ComesOver,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asks {
    NewKeyring {
        name: String,
    },
    RemoveKeyring {
        ring: String,
    },
    SaveACopy {
        first: Secret,
        second: Secret,
        do_differ: bool,
    },
    BringBack {
        from: PathBuf,
        password: Secret,
        login: Option<Secret>,
        problem: Option<NotBroughtBack>,
        is_working: bool,
    },
    ForgetTheOwn {
        program: String,
    },
    MoveTheProgram {
        program: String,
        to: String,
    },
    BringOver {
        wallet: Wallet,
        password: Secret,
        stage: BroughtOver,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removal {
    pub places: Vec<Place>,
    pub name: String,
    pub until: Instant,
}

#[derive(Clone, Debug)]
pub enum Message {
    AskedAgain(AskedAgain),
    Answered(Answer),
    Looked(Vec<(String, Face)>),
    OwnIcons(Option<Picture>, Option<Picture>),
    Tick(Instant),
    Goes(Page),
    Steps(Stepping),
    Searched(String),
    Pressed(Place),
    Unfolds(Place),
    Folds,
    Shows(Place),
    Copies(Place),
    ClearsTheClipboard,
    Renames(Place),
    Renamed(String),
    KeepsTheName,
    Changes(Place),
    Typed(Secret),
    ShowsWhatIsTyped,
    Saves,
    Leaves,
    TakesBack(Place, String),
    Removes(Vec<Place>),
    Undoes,
    Moves(Vec<Place>, String),
    OffersToMove(Vec<Place>),
    Rules(String, Rule),
    Filters(bool),
    LocksNow,
    LocksWithTheScreen(bool),
    OffersRestTimes,
    LocksAfter(u32),
    AsksBeforeReading(bool),
    TakesTheHeed,
    AsksForARing,
    NamedTheNewRing(String),
    MakesTheRing,
    RenamesTheRing(String),
    RingNamed(String),
    NamesTheRing(String),
    MakesUsual(String),
    AsksToRemoveTheRing(String),
    RemovesTheRing,
    AsksToSaveACopy,
    TypedTheFirst(Secret),
    TypedTheSecond(Secret),
    SavesTheCopy,
    AsksToBringBack,
    TypedTheCopyPassword(Secret),
    TypedTheLoginPassword(Secret),
    BringsTheCopyBack,
    AsksToForgetTheOwn(String),
    ForgetsTheOwn,
    OffersNewPlaces(String),
    ChoosesAProgram(String),
    AsksToMoveTheProgram { program: String, to: String },
    MovesTheProgram,
    AsksToBringOver(Desktop),
    ChoosesTheWallet(Wallet),
    TypedTheWalletPassword(Secret),
    OpensTheWallet,
    TakesTheWalletIn,
    ClosesTheDialog,
    PasswordTyped(Secret),
    Unlocks,
    BeginsAnew,
    TriesAgain,
    FindsChosen,
    CopiesChosen,
    ShowsChosen,
    RenamesChosen,
    RemovesChosen,
    Nothing,
}

#[derive(Debug, Default)]
pub struct Keyring {
    pub stage: Stage,
    pub unlocking: Unlocking,
    pub password: Secret,
    pub recipe: Option<Recipe>,
    pub listed: Listed,
    pub page: Option<Page>,
    visited: Visited<Page>,
    pub query: String,
    pub open: Option<Place>,
    pub cursor: Option<Place>,
    pub chosen: Vec<Place>,
    pub shown: Option<(Place, Bytes)>,
    pub awaited: Option<(Place, Purpose)>,
    pub editing: Option<Editing>,
    pub asking: Option<Asks>,
    pub wallets: Vec<Wallet>,
    pub clipboard_until: Option<Instant>,
    pub removal: Option<Removal>,
    pub gone: Vec<Place>,
    pub shows_only_the_refused: bool,
    pub shows_what_is_typed: bool,
    pub settings: config::Keyring,
    pub faces: Faces,
    pub small_icon: Option<Picture>,
    pub large_icon: Option<Picture>,
    pub times: Times,
    pub width: f32,
    pub text_share: f32,
    pub errands: Vec<Errand>,
    held: Modifiers,
    dress: Dress,
    asked_for_faces: Vec<String>,
    to_be_served: Option<Option<Alone>>,
    courier: Option<Courier>,
    looker: Option<Looker>,
    post: Option<Post<Message>>,
    writes: Option<Resting<SettingsChange>>,
}

#[derive(Clone, Copy, Debug)]
pub enum SettingsChange {
    LocksWithTheScreen(bool),
    LocksAfter(u32),
}

impl SettingsChange {
    pub const fn makes(self, keyring: &mut config::Keyring) {
        match self {
            Self::LocksWithTheScreen(locks) => keyring.locks_with_the_screen = locks,
            Self::LocksAfter(minutes) => keyring.locks_after = minutes,
        }
    }
}

impl Keyring {
    pub fn to_be_served(alone: Option<Alone>) -> Self {
        let mut keyring = Self::default();

        keyring.to_be_served = Some(alone);
        keyring
    }

    fn is_served(&mut self, alone: Option<Alone>, post: &Post<Message>) {
        match Courier::started(Hands::over(Door(post.clone())), post.clone()) {
            Ok(courier) => {
                courier.sends(Errand::FindsWallets);
                self.courier = Some(courier);
            }

            Err(error) => {
                eprintln!("vde-keyring: the keeper cannot be asked: {error}");
                self.stage = Stage::Unreachable;
            }
        }

        match Looker::started(post.clone()) {
            Ok(looker) => self.looker = Some(looker),
            Err(error) => eprintln!("vde-keyring: programs are not looked up: {error}"),
        }

        if let Some(alone) = alone {
            let heard = post.clone();

            alone.hears(move |again| heard.send(Message::AskedAgain(again)));
        }

        self.post = Some(post.clone());
    }

    pub fn page(&self) -> Page {
        self.page
            .clone()
            .or_else(|| {
                model::programs(&self.listed, &self.gone)
                    .into_iter()
                    .next()
                    .map(|program| Page::Program(program.id))
            })
            .unwrap_or_else(|| Page::Ring(self.usual_ring()))
    }

    pub fn is_searching(&self) -> bool {
        !self.query.is_empty()
    }

    pub fn is_empty(&self) -> bool {
        model::everything(&self.listed, &self.gone).next().is_none()
            && self.listed.lately.is_empty()
            && self.listed.rules.is_empty()
            && self.listed.own.is_empty()
            && self.removal.is_none()
            && self
                .listed
                .rings
                .iter()
                .all(|ring| ring.id == USUAL || ring.id == PASSING)
    }

    pub fn usual_ring(&self) -> String {
        if self.listed.usual.is_empty() {
            USUAL.to_owned()
        } else {
            self.listed.usual.clone()
        }
    }

    pub fn called_ring(&self, id: &str) -> String {
        let label = self
            .listed
            .rings
            .iter()
            .find(|ring| ring.id == id)
            .map(|ring| ring.label.as_str())
            .unwrap_or_default();

        match id {
            PASSING => words::until_you_log_out().to_owned(),
            _ if !label.is_empty() => label.to_owned(),
            USUAL => words::login().to_owned(),
            other => other.to_owned(),
        }
    }

    pub fn found(&self) -> Vec<model::Held<'_>> {
        model::found(&self.listed, &self.gone, &self.query, |program| {
            self.faces.called(program)
        })
    }

    pub fn rows(&self) -> Vec<Place> {
        let held = if self.is_searching() {
            self.found()
        } else {
            match self.page() {
                Page::Program(program) => {
                    let mut all = model::kept_by(&self.listed, &self.gone, &program);

                    all.extend(model::allowed_to(&self.listed, &self.gone, &program));
                    all
                }

                Page::Ring(_) | Page::Lately => Vec::new(),
            }
        };

        held.into_iter().map(model::Held::place).collect()
    }

    pub fn entry_in_hand(&self) -> Option<Place> {
        let rows = self.rows();

        [&self.cursor, &self.open]
            .into_iter()
            .flatten()
            .find(|place| rows.contains(place))
            .cloned()
    }

    pub fn rings_to_move_to(&self, places: &[Place]) -> Vec<String> {
        let is_passing = |ring: &str| ring == PASSING;

        self.listed
            .rings
            .iter()
            .map(|ring| ring.id.clone())
            .filter(|ring| {
                places
                    .iter()
                    .all(|place| is_passing(&place.ring) == is_passing(ring))
                    && places.iter().any(|place| place.ring != *ring)
            })
            .collect()
    }

    fn sends(&mut self, errand: Errand) {
        self.errands.push(errand);
    }

    fn changes(&mut self, place: Place, change: Change) {
        self.sends(Errand::Tells(vec![Request::Changes { place, change }]));
    }

    fn changes_the_ring(&mut self, ring: String, change: RingChange) {
        self.sends(Errand::Tells(vec![Request::ChangesTheRing {
            ring,
            change,
        }]));
    }

    fn runs_the_errands(&mut self) {
        let Some(courier) = &self.courier else {
            return;
        };

        for errand in std::mem::take(&mut self.errands) {
            match errand {
                Errand::ChoosesWhereToSave(_)
                | Errand::ChoosesACopy
                | Errand::ChoosesAProgram(_) => self.chooses(errand),

                errand => courier.sends(errand),
            }
        }
    }

    fn chooses(&self, errand: Errand) {
        let Some(post) = self.post.clone() else {
            return;
        };

        thread::spawn(move || {
            let parent = post.name_of_the_window();
            let (title, wanted) = match &errand {
                Errand::ChoosesWhereToSave(_) => (
                    words::choose_where_to_save(),
                    Wanted::ANewFile {
                        name: words::copy_file_name().to_owned(),
                    },
                ),

                Errand::ChoosesAProgram(_) => (words::choose_the_app(), Choosing::default().wanted),
                _ => (words::choose_the_copy(), Choosing::default().wanted),
            };

            let choosing = Choosing {
                title: title.to_owned(),
                wanted,
                parent,
                ..Choosing::default()
            };
            let answer = match chosen(&choosing) {
                Ok(Some(path)) => match errand {
                    Errand::ChoosesWhereToSave(password) => Answer::ChoseWhere(path, password),

                    Errand::ChoosesAProgram(program) => Answer::ChoseAProgram {
                        to: program_at(&path),
                        program,
                    },

                    _ => Answer::ChoseACopy(path),
                },
                Ok(None) => return,
                Err(error) => Answer::NoChooser {
                    why: error.to_string(),
                },
            };

            post.send(Message::Answered(answer));
        });
    }

    fn follows_the_clock(&mut self, until: Instant) {
        let Some(post) = self.post.clone() else {
            return;
        };

        thread::spawn(move || {
            loop {
                let left = until.saturating_duration_since(Instant::now());
                let to_the_next_second = match left.subsec_nanos() {
                    0 => Duration::from_secs(1),
                    nanos => Duration::from_nanos(u64::from(nanos)),
                };

                thread::sleep(to_the_next_second.min(left));

                let now = Instant::now();

                if !post.send(Message::Tick(now)) || now >= until {
                    return;
                }
            }
        });
    }

    fn looks_up_the_programs(&mut self) {
        let programs: Vec<String> = model::programs(&self.listed, &self.gone)
            .into_iter()
            .map(|program| program.id)
            .chain(self.listed.own.iter().cloned())
            .filter(|program| {
                !NOBODY.contains(&program.as_str())
                    && !self.faces.knows(program)
                    && !self.asked_for_faces.contains(program)
            })
            .collect();

        if programs.is_empty() {
            return;
        }

        if let Some(looker) = &self.looker {
            looker.looks_up(programs.clone(), self.dress.clone());
            self.asked_for_faces.extend(programs);
        }
    }

    pub fn forgets_what_is_shown(&mut self) {
        self.shown = None;

        if matches!(self.awaited, Some((_, Purpose::Show))) {
            self.awaited = None;
        }

        if let Some(Editing::Value { is_hidden, .. }) = &mut self.editing {
            *is_hidden = true;
        }
    }

    fn takes_up(&mut self, place: Option<Place>) {
        if self.cursor != place {
            self.forgets_what_is_shown();
        }

        if self
            .editing
            .as_ref()
            .is_some_and(|editing| Some(editing.place()) != place.as_ref())
        {
            self.editing = None;
        }

        self.cursor = place;
    }

    fn goes(&mut self, page: Page) {
        let before = self.page();

        if before != page {
            self.visited.leaves(before);
        }

        self.turns_to(page);
    }

    fn steps_by_the_mouse(&mut self, stepping: Stepping) {
        let programs = model::programs(&self.listed, &self.gone);
        let is_there = |page: &Page| match page {
            Page::Ring(ring) => self.listed.rings.iter().any(|known| known.id == *ring),
            Page::Program(program) => programs.iter().any(|known| known.id == *program),
            Page::Lately => true,
        };

        if let Some(page) = self.visited.steps(stepping, self.page(), is_there) {
            self.turns_to(page);
        }
    }

    fn turns_to(&mut self, page: Page) {
        self.page = Some(page);
        self.query.clear();
        self.open = None;
        self.chosen.clear();
        self.takes_up(None);
        self.editing = None;
    }

    fn folds(&mut self) {
        self.open = None;
        self.editing = None;
        self.forgets_what_is_shown();
    }

    fn unfolds(&mut self, place: Place) {
        if self.is_searching() {
            let program = model::held(&self.listed, &place).map(|held| held.item.by.clone());

            if let Some(program) = program {
                self.goes(Page::Program(program));
            }
        } else if !self.rows().contains(&place) {
            let program = model::held(&self.listed, &place).map(|held| held.item.by.clone());

            if let Some(program) = program {
                self.goes(Page::Program(program));
            }
        } else if self.page.is_none() {
            self.page = Some(self.page());
        }

        self.takes_up(Some(place.clone()));
        self.open = Some(place);
    }

    fn picks(&mut self, place: Place, desk: &mut Desk<Message>) {
        let rows = self.rows();

        if self.held.has(Modifiers::CONTROL) {
            if let Some(at) = self.chosen.iter().position(|chosen| *chosen == place) {
                self.chosen.remove(at);
            } else {
                if self.chosen.is_empty()
                    && let Some(before) = self.entry_in_hand().filter(|before| *before != place)
                {
                    self.chosen.push(before);
                }

                self.chosen.push(place.clone());
            }

            self.open = None;
            self.takes_up(Some(place));
        } else if self.held.has(Modifiers::SHIFT) {
            let from = self.entry_in_hand().unwrap_or_else(|| place.clone());
            let at = |place: &Place| rows.iter().position(|row| row == place).unwrap_or(0);

            let (one, other) = (at(&from), at(&place));

            self.chosen = rows
                .get(one.min(other)..=one.max(other))
                .unwrap_or_default()
                .to_vec();
            self.open = None;
            self.forgets_what_is_shown();
        } else if !self.chosen.is_empty() {
            self.chosen.clear();
            self.takes_up(Some(place));
        } else if self.open.as_ref() == Some(&place) {
            self.folds();
        } else {
            desk.give_the_keys_to_an_area(row_key(&place));
            self.unfolds(place);
        }
    }

    fn reveals(&mut self, place: Place, purpose: Purpose) {
        self.awaited = Some((place.clone(), purpose));
        self.sends(Errand::Reveals(place, purpose));
    }

    fn shows(&mut self, place: Place) {
        if self
            .shown
            .as_ref()
            .is_some_and(|(shown, _)| *shown == place)
        {
            self.forgets_what_is_shown();
            return;
        }

        if self.open.as_ref() != Some(&place) {
            self.unfolds(place.clone());
        }

        self.reveals(place, Purpose::Show);
    }

    fn revealed(&mut self, place: Place, purpose: Purpose, value: Bytes, desk: &mut Desk<Message>) {
        if self.awaited != Some((place.clone(), purpose)) {
            return;
        }

        self.awaited = None;

        match purpose {
            Purpose::Show => self.shown = Some((place, value)),

            Purpose::Copy => {
                let Some(text) = value.as_text() else {
                    desk.say(words::not_text());
                    return;
                };
                let until = Instant::now() + CLIPBOARD_KEEPS;

                desk.copy_a_secret(Secret::of(text));
                self.clipboard_until = Some(until);
                self.follows_the_clock(until);
            }
        }
    }

    fn takes_back_the_clipboard(&mut self, desk: &mut Desk<Message>) {
        if self.clipboard_until.take().is_some() {
            desk.take_back_the_secret();
        }
    }

    fn removes(&mut self, places: Vec<Place>) {
        let Some(first) = places.first() else {
            return;
        };
        let name = model::held(&self.listed, first)
            .map(|held| held.item.label.clone())
            .unwrap_or_default();
        let until = Instant::now() + UNDO_LASTS;

        self.carries_out_the_removal();

        for place in &places {
            if self.open.as_ref() == Some(place) {
                self.folds();
            }

            if self.cursor.as_ref() == Some(place) {
                self.takes_up(None);
            }
        }

        self.chosen.clear();
        self.gone.extend(places.iter().cloned());
        self.removal = Some(Removal {
            places,
            name,
            until,
        });
        self.follows_the_clock(until);
    }

    pub fn carries_out_the_removal(&mut self) {
        let Some(removal) = self.removal.take() else {
            return;
        };
        let requests = removal
            .places
            .into_iter()
            .map(|place| Request::Changes {
                place,
                change: Change::IsForgotten,
            })
            .collect();

        self.sends(Errand::Tells(requests));
    }

    fn undoes(&mut self) {
        if let Some(removal) = self.removal.take() {
            self.gone.retain(|place| !removal.places.contains(place));
        }
    }

    fn locks(&mut self, desk: &mut Desk<Message>) {
        if self.stage != Stage::Open {
            return;
        }

        self.carries_out_the_removal();
        self.forgets_the_contents(desk);
        self.sends(Errand::Closes);
    }

    fn forgets_the_contents(&mut self, desk: &mut Desk<Message>) {
        self.takes_back_the_clipboard(desk);
        self.forgets_what_is_shown();
        self.listed = Listed::default();
        self.query.clear();
        self.open = None;
        self.cursor = None;
        self.chosen.clear();
        self.awaited = None;
        self.editing = None;
        self.asking = None;
    }

    fn stands(&mut self, stands: Stands, desk: &mut Desk<Message>) {
        self.recipe = Some(stands.recipe);

        if stands.is_open {
            if !matches!(self.stage, Stage::Open) {
                self.password.clear();
                self.unlocking = Unlocking::Awaited;
            }

            return;
        }

        if self.stage == Stage::Open {
            self.forgets_the_contents(desk);
            self.password.clear();
            self.unlocking = Unlocking::Awaited;
        }

        if let Some(trouble) = stands.trouble {
            self.password.clear();
            self.unlocking = Unlocking::Awaited;
            self.stage = Stage::WillNotOpen(trouble);
        } else if !matches!(self.stage, Stage::WillNotOpen(_)) {
            self.stage = Stage::Locked {
                has_a_former_password: stands.wants_the_former_password,
            };
        }
    }

    fn lists(&mut self, listed: Listed) {
        let is_waiting_for = |place: &Place| {
            self.removal
                .as_ref()
                .is_some_and(|removal| removal.places.contains(place))
        };

        self.gone = self
            .gone
            .iter()
            .filter(|place| is_waiting_for(place))
            .cloned()
            .collect();
        self.listed = listed;
        self.stage = Stage::Open;

        if self
            .removal
            .as_ref()
            .is_some_and(|removal| removal.until <= Instant::now())
        {
            self.carries_out_the_removal();
        }

        let is_there = |listed: &Listed, place: &Place| model::held(listed, place).is_some();

        self.chosen.retain(|place| is_there(&self.listed, place));

        if self
            .open
            .as_ref()
            .is_some_and(|open| !is_there(&self.listed, open))
        {
            self.folds();
        }

        if self
            .cursor
            .as_ref()
            .is_some_and(|cursor| !is_there(&self.listed, cursor))
        {
            self.takes_up(None);
        }

        if self
            .editing
            .as_ref()
            .is_some_and(|editing| !is_there(&self.listed, editing.place()))
        {
            self.editing = None;
        }

        match &self.page {
            Some(Page::Ring(ring)) if !self.listed.rings.iter().any(|known| known.id == *ring) => {
                self.page = None;
            }

            Some(Page::Program(program))
                if !model::programs(&self.listed, &[])
                    .iter()
                    .any(|known| known.id == *program) =>
            {
                self.page = None;
            }

            _ => {}
        }

        self.looks_up_the_programs();
    }

    fn answered(&mut self, answer: Answer, desk: &mut Desk<Message>) {
        match answer {
            Answer::Stands(stands) => self.stands(stands, desk),
            Answer::Listed(listed) => self.lists(listed),
            Answer::Changed => self.sends(Errand::Looks),

            Answer::Opened => {
                self.password.clear();
                self.unlocking = Unlocking::Awaited;
                self.stage = Stage::Reaching;
            }

            Answer::NotThePassword => self.unlocking = Unlocking::NotThePassword,

            Answer::WrongKey => {
                self.unlocking = if matches!(
                    self.stage,
                    Stage::Locked {
                        has_a_former_password: true
                    }
                ) {
                    Unlocking::NotTheFormer
                } else {
                    self.password.clear();
                    Unlocking::Awaited
                };
            }

            Answer::CannotCheck => self.unlocking = Unlocking::CannotCheck,

            Answer::WillNotOpen => {
                self.password.clear();
                self.unlocking = Unlocking::Awaited;
                self.stage = Stage::WillNotOpen(Trouble::IsDamaged);
            }

            Answer::Revealed(place, purpose, value) => {
                self.revealed(place, purpose, value, desk);
            }

            Answer::Refused(refusal) => {
                self.awaited = None;

                if self.unlocking == Unlocking::Checked {
                    self.unlocking = Unlocking::Awaited;
                }

                if refusal != Refusal::Locked {
                    desk.say(words::not_done(refusal));
                }
            }

            Answer::CopySaved(Ok(())) => desk.say(words::copy_saved()),
            Answer::CopySaved(Err(why)) => desk.say(words::copy_not_saved(why)),

            Answer::BroughtBack(brought) => self.brought_back(brought, desk),

            Answer::FoundWallets(wallets) => self.wallets = wallets,

            Answer::WalletOpened(opened) => {
                if let Some(Asks::BringOver { stage, .. }) = &mut self.asking {
                    *stage = opened.map_or_else(BroughtOver::Refused, BroughtOver::Opened);
                } else {
                    self.sends(Errand::LeavesTheWallet);
                }
            }

            Answer::CameOver(came) => {
                self.asking = None;
                desk.say(match came {
                    Ok(many) => words::came_over(many as u64),
                    Err(why) => words::not_come_over(why),
                });
            }

            Answer::ChoseWhere(to, password) => {
                self.sends(Errand::SavesACopy { to, password });
            }

            Answer::ChoseACopy(from) => {
                self.asking = Some(Asks::BringBack {
                    from,
                    password: Secret::default(),
                    login: matches!(self.stage, Stage::WillNotOpen(_)).then(Secret::default),
                    problem: None,
                    is_working: false,
                });
            }

            Answer::ChoseAProgram { program, to } => match to {
                Some(to) => self.asks_to_move(program, to),
                None => desk.say(words::not_an_app()),
            },

            Answer::NoChooser { why } => desk.say(words::no_file_chooser(why)),

            Answer::Lost => self.loses_the_keeper(Stage::Unreachable, desk),
            Answer::NotVerified => self.loses_the_keeper(Stage::NotVerified, desk),
        }
    }

    fn loses_the_keeper(&mut self, stage: Stage, desk: &mut Desk<Message>) {
        self.forgets_the_contents(desk);
        self.password.clear();
        self.unlocking = Unlocking::Awaited;
        self.stage = stage;
    }

    fn brought_back(&mut self, brought: Result<usize, NotBroughtBack>, desk: &mut Desk<Message>) {
        match brought {
            Ok(many) => {
                self.asking = None;

                if matches!(self.stage, Stage::WillNotOpen(_)) {
                    self.stage = Stage::Reaching;
                }

                desk.say(words::brought_back(many as u64));
            }

            Err(why) => match &mut self.asking {
                Some(Asks::BringBack {
                    problem,
                    is_working,
                    ..
                }) => {
                    *problem = Some(why);
                    *is_working = false;
                }

                _ => desk.say(words::not_brought_back(why)),
            },
        }
    }

    fn asks_to_move(&mut self, program: String, to: String) {
        if self.stage == Stage::Open && program != to {
            self.asking = Some(Asks::MoveTheProgram { program, to });
        }
    }

    fn ticks(&mut self, now: Instant, desk: &mut Desk<Message>) {
        if self.clipboard_until.is_some_and(|until| until <= now) {
            self.takes_back_the_clipboard(desk);
        }

        if self.stage == Stage::Open
            && self
                .removal
                .as_ref()
                .is_some_and(|removal| removal.until <= now)
        {
            self.carries_out_the_removal();
        }
    }

    fn unlocks(&mut self) {
        let Stage::Locked {
            has_a_former_password,
        } = self.stage
        else {
            return;
        };
        let Some(recipe) = self.recipe else {
            return;
        };

        if self.password.is_empty() || self.unlocking == Unlocking::Checked {
            return;
        }

        self.unlocking = Unlocking::Checked;
        self.sends(Errand::Opens {
            recipe,
            password: self.password.clone(),
            is_former: has_a_former_password,
        });
    }

    fn goes_back_a_step(&mut self, desk: &mut Desk<Message>) {
        if self.asking.is_some() {
            self.asking = None;
        } else if let Some(editing) = self.editing.take() {
            desk.give_the_keys_to_an_area(row_key(editing.place()));
        } else if self.is_searching() {
            self.query.clear();
            self.chosen.clear();
            desk.give_the_keys_to_an_area("");
        } else if !self.chosen.is_empty() {
            self.chosen.clear();
        } else if self.open.is_some() {
            self.folds();
        } else {
            self.asked_to_close(desk);
        }
    }

    fn walks(&mut self, by: isize, extends: bool, desk: &mut Desk<Message>) -> bool {
        let rows = self.rows();
        let Some(last) = rows.len().checked_sub(1) else {
            return false;
        };
        let at = self
            .entry_in_hand()
            .and_then(|place| rows.iter().position(|row| *row == place));
        let next = match at {
            Some(at) => at.saturating_add_signed(by).min(last),
            None if by < 0 => last,
            None => 0,
        };

        let place = rows[next].clone();

        if extends {
            if self.chosen.is_empty()
                && let Some(at) = at
            {
                self.chosen.push(rows[at].clone());
            }

            if !self.chosen.contains(&place) {
                self.chosen.push(place.clone());
            }

            self.open = None;
        } else {
            self.chosen.clear();
        }

        desk.give_the_keys_to_an_area(row_key(&place));
        self.takes_up(Some(place));
        true
    }

    fn hears_a_key(&mut self, event: &vde_core::KeyEvent, desk: &mut Desk<Message>) -> Heeded {
        const A_PAGE: isize = 10;

        if event.stroke == Stroke::Release {
            return Heeded::Not;
        }

        let held = event.modifiers.without_locks();
        let extends = !(held & (Modifiers::SHIFT | Modifiers::CONTROL)).is_empty();
        let is_plain = (held & !(Modifiers::SHIFT | Modifiers::CONTROL)).is_empty();
        let keys = desk.who_has_the_keys().clone();
        let is_typing = matches!(keys, Keys::Field(_));
        let is_in_the_search = matches!(&keys, Keys::Field(key) if key == SEARCH);
        let can_walk = self.stage == Stage::Open && self.asking.is_none() && self.editing.is_none();

        let by = match event.key {
            Key::Up | Key::Keypad(Keypad::Up) => Some(-1),
            Key::Down | Key::Keypad(Keypad::Down) => Some(1),
            Key::PageUp | Key::Keypad(Keypad::PageUp) => Some(-A_PAGE),
            Key::PageDown | Key::Keypad(Keypad::PageDown) => Some(A_PAGE),
            Key::Home | Key::Keypad(Keypad::Home) => Some(isize::MIN),
            Key::End | Key::Keypad(Keypad::End) => Some(isize::MAX),
            _ => None,
        };

        if let Some(by) = by {
            let is_for_the_list = !is_typing || is_in_the_search && matches!(by, -1 | 1);
            let walked = can_walk && is_plain && is_for_the_list && self.walks(by, extends, desk);

            return if walked { Heeded::Anew } else { Heeded::Not };
        }

        match event.key {
            Key::Escape if held.is_empty() => {
                self.goes_back_a_step(desk);
                Heeded::Anew
            }

            Key::Left | Key::Right | Key::Keypad(Keypad::Left | Keypad::Right)
                if can_walk && held.is_empty() =>
            {
                let is_on_a_row = match &keys {
                    Keys::Area(key) => key.starts_with(ROW),
                    Keys::Nowhere => true,
                    Keys::Field(_) | Keys::Elsewhere => false,
                };
                let Some(place) = self.entry_in_hand().filter(|_| is_on_a_row) else {
                    return Heeded::Not;
                };

                if matches!(event.key, Key::Right | Key::Keypad(Keypad::Right)) {
                    desk.give_the_keys_to_an_area(row_key(&place));
                    self.unfolds(place);
                } else if self.open.is_some() {
                    desk.give_the_keys_to_an_area(row_key(&place));
                    self.folds();
                }

                Heeded::Anew
            }

            Key::Enter | Key::Keypad(Keypad::Enter) if can_walk && held.is_empty() => {
                match (&keys, &self.open) {
                    (Keys::Area(key), Some(open)) if *key == row_key(open) => {
                        desk.give_the_keys_to_an_area(first_button_key(open));
                        Heeded::Anew
                    }

                    _ => Heeded::Not,
                }
            }

            Key::Letter(letter)
                if can_walk
                    && !is_typing
                    && (held & !Modifiers::SHIFT).is_empty()
                    && letter != ' ' =>
            {
                let typed: String = event
                    .text
                    .chars()
                    .filter(|letter| !letter.is_control())
                    .collect();

                if typed.is_empty() {
                    self.query.push(letter);
                } else {
                    self.query.push_str(&typed);
                }

                self.searched();
                desk.give_the_keys_to_a_field(SEARCH);
                Heeded::Anew
            }

            _ => Heeded::Not,
        }
    }

    fn searched(&mut self) {
        self.chosen.clear();
        self.open = None;
        self.editing = None;
        self.takes_up(None);
    }

    fn settings_change(&mut self, change: SettingsChange) {
        change.makes(&mut self.settings);

        if let Some(writes) = &self.writes {
            writes.keep(change);
        }
    }

    pub fn rest_times_menu(&self) -> Vec<Vec<Entry<Message>>> {
        vec![
            RESTS
                .iter()
                .map(|&minutes| {
                    ticked(
                        rest_time(minutes),
                        minutes == self.settings.locks_after,
                        Message::LocksAfter(minutes),
                    )
                })
                .collect(),
        ]
    }

    pub fn move_menu(&self, places: &[Place]) -> Vec<Vec<Entry<Message>>> {
        vec![
            self.rings_to_move_to(places)
                .into_iter()
                .map(|ring| {
                    entry(
                        Icon::Key,
                        self.called_ring(&ring),
                        Message::Moves(places.to_vec(), ring),
                    )
                })
                .collect(),
        ]
    }

    pub fn places_menu(&self, program: &str) -> Vec<Vec<Entry<Message>>> {
        let others = model::programs(&self.listed, &self.gone)
            .into_iter()
            .filter(|other| other.id != program && !NOBODY.contains(&other.id.as_str()))
            .map(|other| Entry {
                about: place_of(&other.id),
                ..entry(
                    Icon::Window,
                    self.faces.called(&other.id),
                    Message::AsksToMoveTheProgram {
                        program: program.to_owned(),
                        to: other.id,
                    },
                )
            })
            .collect();

        vec![
            others,
            vec![entry(
                Icon::Folder,
                words::choose_another_file(),
                Message::ChoosesAProgram(program.to_owned()),
            )],
        ]
    }

    pub fn entry_menu(&self, place: &Place) -> Vec<Vec<Entry<Message>>> {
        let places = if self.chosen.contains(place) {
            self.chosen.clone()
        } else {
            vec![place.clone()]
        };
        let is_shown = self.shown.as_ref().is_some_and(|(shown, _)| shown == place);
        let mut first = Vec::new();

        if places.len() == 1 {
            let (sign, name) = if is_shown {
                (Icon::EyeShut, words::hide_secret())
            } else {
                (Icon::Eye, words::show_secret())
            };

            first.extend([
                keyed(
                    entry(
                        Icon::Copy,
                        words::copy_secret(),
                        Message::Copies(place.clone()),
                    ),
                    "ctrl+c",
                ),
                keyed(entry(sign, name, Message::Shows(place.clone())), "ctrl+h"),
                keyed(
                    entry(
                        Icon::Pencil,
                        words::rename_ellipsis(),
                        Message::Renames(place.clone()),
                    ),
                    "f2",
                ),
                entry(
                    Icon::Edit,
                    words::change_secret(),
                    Message::Changes(place.clone()),
                ),
            ]);
        }

        if !self.rings_to_move_to(&places).is_empty() {
            first.push(leads_on(entry(
                Icon::Exchange,
                words::move_to(),
                Message::OffersToMove(places.clone()),
            )));
        }

        vec![
            first,
            vec![keyed(
                entry(Icon::Trash, words::remove(), Message::Removes(places)),
                "delete",
            )],
        ]
    }

    pub fn ring_menu(&self, ring: &str) -> Vec<Vec<Entry<Message>>> {
        let mut first = vec![keyed(
            entry(
                Icon::Pencil,
                words::rename_ellipsis(),
                Message::RenamesTheRing(ring.to_owned()),
            ),
            "f2",
        )];

        if ring != self.usual_ring() {
            first.push(entry(
                Icon::Pin,
                words::make_it_the_usual_one(),
                Message::MakesUsual(ring.to_owned()),
            ));
        }

        vec![
            first,
            vec![entry(
                Icon::Trash,
                words::remove_keyring(),
                Message::AsksToRemoveTheRing(ring.to_owned()),
            )],
        ]
    }

    pub fn main_menu(&self) -> Vec<Vec<Entry<Message>>> {
        let config::Keyring {
            locks_with_the_screen,
            locks_after,
            ..
        } = self.settings;
        let asks = self.listed.asks;

        vec![
            vec![keyed(
                entry(Icon::Lock, words::lock_now(), Message::LocksNow),
                "ctrl+l",
            )],
            vec![
                ticked(
                    words::lock_with_the_screen(),
                    locks_with_the_screen,
                    Message::LocksWithTheScreen(!locks_with_the_screen),
                ),
                Entry {
                    about: rest_time(locks_after),
                    ..leads_on(entry(
                        Icon::Blank,
                        words::lock_after_resting(),
                        Message::OffersRestTimes,
                    ))
                },
                ticked(
                    words::ask_before_programs_read(),
                    asks,
                    Message::AsksBeforeReading(!asks),
                ),
            ],
            vec![
                entry(Icon::Save, words::save_a_copy(), Message::AsksToSaveACopy),
                entry(
                    Icon::Upload,
                    words::bring_back_a_saved_copy(),
                    Message::AsksToBringBack,
                ),
            ]
            .into_iter()
            .chain(self.others_that_keep().into_iter().map(|desktop| {
                entry(
                    Icon::Key,
                    words::bring_over_from_ellipsis(name_of(desktop)),
                    Message::AsksToBringOver(desktop),
                )
            }))
            .collect(),
        ]
    }

    pub fn others_that_keep(&self) -> Vec<Desktop> {
        [Desktop::Kde, Desktop::Gnome]
            .into_iter()
            .filter(|desktop| self.wallets_of(*desktop).next().is_some())
            .collect()
    }

    pub fn wallets_of(&self, desktop: Desktop) -> impl Iterator<Item = &Wallet> {
        self.wallets
            .iter()
            .filter(move |wallet| wallet.of == desktop)
    }

    pub fn wallets_menu(&self, chosen: &Wallet) -> Vec<Vec<Entry<Message>>> {
        vec![
            self.wallets_of(chosen.of)
                .map(|wallet| {
                    ticked(
                        wallet.name.clone(),
                        wallet == chosen,
                        Message::ChoosesTheWallet(wallet.clone()),
                    )
                })
                .collect(),
        ]
    }

    fn does(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::AskedAgain(AskedAgain { token, .. }) => {
                if let Some(token) = token {
                    desk.come_forward(token);
                }
            }

            Message::Answered(answer) => self.answered(answer, desk),
            Message::Looked(found) => self.faces.learns(found),

            Message::OwnIcons(small, large) => {
                self.small_icon = small;
                self.large_icon = large;
            }

            Message::Tick(now) => self.ticks(now, desk),
            Message::Goes(page) => self.goes(page),
            Message::Steps(stepping) => self.steps_by_the_mouse(stepping),

            Message::FindsChosen => {
                if self.stage == Stage::Open {
                    desk.give_the_keys_to_a_field(SEARCH);
                }
            }

            Message::Searched(query) => {
                self.query = query;
                self.searched();
            }

            Message::Pressed(place) => self.picks(place, desk),
            Message::Unfolds(place) => self.unfolds(place),
            Message::Folds => self.folds(),
            Message::Shows(place) => self.shows(place),

            Message::Copies(place) => {
                self.takes_up(Some(place.clone()));
                self.reveals(place, Purpose::Copy);
            }

            Message::ClearsTheClipboard => self.takes_back_the_clipboard(desk),

            Message::Renames(place) => {
                let name = model::held(&self.listed, &place).map(|held| held.item.label.clone());

                if let Some(name) = name {
                    self.unfolds(place.clone());
                    self.editing = Some(Editing::Name { place, name });
                }
            }

            Message::Renamed(typed) => {
                if let Some(Editing::Name { name, .. }) = &mut self.editing {
                    *name = typed;
                }
            }

            Message::KeepsTheName => {
                if let Some(Editing::Name { place, name }) = self.editing.take() {
                    desk.give_the_keys_to_an_area(row_key(&place));

                    if !name.trim().is_empty() {
                        self.changes(place, Change::Label(name));
                    }
                }
            }

            Message::Changes(place) => {
                self.unfolds(place.clone());
                self.forgets_what_is_shown();
                self.editing = Some(Editing::Value {
                    place,
                    typed: Secret::default(),
                    is_hidden: true,
                });
            }

            Message::Typed(secret) => {
                if let Some(Editing::Value { typed, .. }) = &mut self.editing {
                    *typed = secret;
                }
            }

            Message::ShowsWhatIsTyped => {
                if self.asking.is_some() {
                    self.shows_what_is_typed = !self.shows_what_is_typed;
                } else if let Some(Editing::Value { is_hidden, .. }) = &mut self.editing {
                    *is_hidden = !*is_hidden;
                }
            }

            Message::Saves => {
                if matches!(&self.editing, Some(Editing::Value { typed, .. }) if !typed.is_empty())
                    && let Some(Editing::Value { place, typed, .. }) = self.editing.take()
                {
                    desk.give_the_keys_to_an_area(row_key(&place));
                    self.changes(place, Change::Value(Bytes::of(typed.reveal().as_bytes())));
                }
            }

            Message::Leaves => {
                if let Some(editing) = self.editing.take() {
                    desk.give_the_keys_to_an_area(row_key(editing.place()));
                }
            }

            Message::TakesBack(place, program) => {
                self.changes(place, Change::IsNoLongerReadBy(program));
            }

            Message::Removes(places) => self.removes(places),
            Message::Undoes => self.undoes(),

            Message::Moves(places, ring) => {
                let requests = places
                    .into_iter()
                    .filter(|place| place.ring != ring)
                    .map(|place| Request::Changes {
                        place,
                        change: Change::MovesTo(ring.clone()),
                    })
                    .collect();

                self.chosen.clear();
                self.folds();
                self.takes_up(None);
                self.sends(Errand::Tells(requests));
            }

            Message::OffersToMove(places) => desk.offer(self.move_menu(&places)),

            Message::Rules(program, rule) => {
                if rule == Rule::Ask {
                    self.listed.rules.remove(&program);
                } else {
                    self.listed.rules.insert(program.clone(), rule);
                }

                self.sends(Errand::Tells(vec![Request::Rules { program, rule }]));
            }

            Message::Filters(only_the_refused) => {
                self.shows_only_the_refused = only_the_refused;
            }

            Message::LocksNow => self.locks(desk),

            Message::LocksWithTheScreen(locks) => {
                self.settings_change(SettingsChange::LocksWithTheScreen(locks));
            }

            Message::OffersRestTimes => desk.offer(self.rest_times_menu()),

            Message::LocksAfter(minutes) => {
                self.settings_change(SettingsChange::LocksAfter(minutes));
            }

            Message::AsksBeforeReading(asks) => {
                self.listed.asks = asks;
                self.sends(Errand::Tells(vec![Request::AsksBeforeReading(asks)]));
            }

            Message::TakesTheHeed => {
                self.listed.heed = None;
                self.sends(Errand::Tells(vec![Request::HeedIsTaken]));
            }

            Message::AsksForARing => {
                self.asking = Some(Asks::NewKeyring {
                    name: String::new(),
                });
            }

            Message::NamedTheNewRing(typed) => {
                if let Some(Asks::NewKeyring { name }) = &mut self.asking {
                    *name = typed;
                }
            }

            Message::MakesTheRing => {
                if let Some(Asks::NewKeyring { name }) = &self.asking
                    && !name.trim().is_empty()
                {
                    let label = name.trim().to_owned();

                    self.asking = None;
                    self.sends(Errand::Tells(vec![Request::AddsARing { label }]));
                }
            }

            Message::RenamesTheRing(ring) => {
                self.goes(Page::Ring(ring));
                desk.give_the_keys_to_a_field(RING_NAME);
            }

            Message::RingNamed(typed) => {
                if let Some(Page::Ring(id)) = &self.page
                    && let Some(ring) = self.listed.rings.iter_mut().find(|ring| ring.id == *id)
                {
                    ring.label = typed;
                }
            }

            Message::NamesTheRing(ring) => {
                let label = self.called_ring(&ring);

                desk.give_the_keys_to_an_area("");
                self.changes_the_ring(ring, RingChange::Label(label));
            }

            Message::MakesUsual(ring) => {
                self.listed.usual.clone_from(&ring);
                self.changes_the_ring(ring, RingChange::IsTheUsual);
            }

            Message::AsksToRemoveTheRing(ring) => {
                self.asking = Some(Asks::RemoveKeyring { ring });
            }

            Message::RemovesTheRing => {
                if let Some(Asks::RemoveKeyring { ring }) = self.asking.take() {
                    self.page = None;
                    self.changes_the_ring(ring, RingChange::IsRemoved);
                }
            }

            Message::AsksToSaveACopy => {
                self.asking = Some(Asks::SaveACopy {
                    first: Secret::default(),
                    second: Secret::default(),
                    do_differ: false,
                });
            }

            Message::TypedTheFirst(typed) => {
                if let Some(Asks::SaveACopy {
                    first, do_differ, ..
                }) = &mut self.asking
                {
                    *first = typed;
                    *do_differ = false;
                }
            }

            Message::TypedTheSecond(typed) => {
                if let Some(Asks::SaveACopy {
                    second, do_differ, ..
                }) = &mut self.asking
                {
                    *second = typed;
                    *do_differ = false;
                }
            }

            Message::SavesTheCopy => {
                if let Some(Asks::SaveACopy {
                    first,
                    second,
                    do_differ,
                }) = &mut self.asking
                    && !first.is_empty()
                {
                    if first == second {
                        let password = first.clone();

                        self.asking = None;
                        self.sends(Errand::ChoosesWhereToSave(password));
                    } else {
                        *do_differ = true;
                    }
                }
            }

            Message::AsksToBringBack => {
                self.asking = None;
                self.sends(Errand::ChoosesACopy);
            }

            Message::TypedTheCopyPassword(typed) => {
                if let Some(Asks::BringBack {
                    password, problem, ..
                }) = &mut self.asking
                {
                    *password = typed;
                    *problem = None;
                }
            }

            Message::TypedTheLoginPassword(typed) => {
                if let Some(Asks::BringBack {
                    login: Some(login),
                    problem,
                    ..
                }) = &mut self.asking
                {
                    *login = typed;
                    *problem = None;
                }
            }

            Message::BringsTheCopyBack => {
                if let Some(Asks::BringBack {
                    from,
                    password,
                    login,
                    is_working,
                    ..
                }) = &mut self.asking
                    && !password.is_empty()
                    && login.as_ref().is_none_or(|login| !login.is_empty())
                    && !*is_working
                {
                    let (from, password) = (from.clone(), password.clone());
                    let login = login.clone().zip(self.recipe);

                    *is_working = true;
                    self.sends(match login {
                        Some((login, recipe)) => Errand::BeginsWithACopy {
                            from,
                            password,
                            recipe,
                            login,
                        },
                        None => Errand::BringsBack { from, password },
                    });
                }
            }

            Message::AsksToForgetTheOwn(program) => {
                self.asking = Some(Asks::ForgetTheOwn { program });
            }

            Message::ForgetsTheOwn => {
                if let Some(Asks::ForgetTheOwn { program }) = self.asking.take() {
                    self.listed.own.retain(|known| *known != program);
                    self.sends(Errand::Tells(vec![Request::ForgetsTheOwn { program }]));
                }
            }

            Message::OffersNewPlaces(program) => desk.offer(self.places_menu(&program)),

            Message::ChoosesAProgram(program) => self.sends(Errand::ChoosesAProgram(program)),

            Message::AsksToMoveTheProgram { program, to } => self.asks_to_move(program, to),

            Message::MovesTheProgram => {
                if let Some(Asks::MoveTheProgram { program, to }) = self.asking.take() {
                    self.goes(Page::Program(to.clone()));
                    self.sends(Errand::Tells(vec![Request::HasMoved { program, to }]));
                }
            }

            Message::AsksToBringOver(desktop) => {
                let first = self.wallets_of(desktop).next().cloned();

                self.asking = first.map(|wallet| Asks::BringOver {
                    wallet,
                    password: Secret::default(),
                    stage: BroughtOver::Asked,
                });
            }

            Message::ChoosesTheWallet(chosen) => {
                if let Some(Asks::BringOver { wallet, stage, .. }) = &mut self.asking
                    && matches!(stage, BroughtOver::Asked | BroughtOver::Refused(_))
                {
                    *wallet = chosen;
                    *stage = BroughtOver::Asked;
                }
            }

            Message::TypedTheWalletPassword(typed) => {
                if let Some(Asks::BringOver {
                    password, stage, ..
                }) = &mut self.asking
                    && matches!(stage, BroughtOver::Asked | BroughtOver::Refused(_))
                {
                    *password = typed;
                    *stage = BroughtOver::Asked;
                }
            }

            Message::OpensTheWallet => {
                if let Some(Asks::BringOver {
                    wallet,
                    password,
                    stage,
                }) = &mut self.asking
                    && matches!(stage, BroughtOver::Asked | BroughtOver::Refused(_))
                {
                    let wallet = wallet.clone();
                    let password = password.clone();

                    *stage = BroughtOver::Opens;
                    self.sends(Errand::OpensAWallet { wallet, password });
                }
            }

            Message::TakesTheWalletIn => {
                if let Some(Asks::BringOver { stage, .. }) = &mut self.asking
                    && matches!(stage, BroughtOver::Opened(_))
                {
                    *stage = BroughtOver::ComesOver;
                    self.sends(Errand::TakesTheWalletIn);
                }
            }

            Message::ClosesTheDialog => {
                if let Some(Asks::BringOver {
                    stage: BroughtOver::Opened(_),
                    ..
                }) = self.asking.take()
                {
                    self.sends(Errand::LeavesTheWallet);
                }
            }

            Message::PasswordTyped(typed) => {
                self.password = typed;

                if self.unlocking != Unlocking::Checked {
                    self.unlocking = Unlocking::Awaited;
                }
            }

            Message::Unlocks => self.unlocks(),

            Message::BeginsAnew => {
                self.password.clear();
                self.unlocking = Unlocking::Awaited;
                self.sends(Errand::BeginsAnew);
            }

            Message::TriesAgain => {
                self.stage = Stage::Reaching;
                self.sends(Errand::Reconnects);
            }

            Message::CopiesChosen => {
                if let Some(place) = self.entry_in_hand() {
                    self.does(Message::Copies(place), desk);
                }
            }

            Message::ShowsChosen => {
                if let Some(place) = self.entry_in_hand() {
                    self.shows(place);
                }
            }

            Message::RenamesChosen => match self.page() {
                Page::Ring(ring) if !self.is_searching() && ring != PASSING => {
                    desk.give_the_keys_to_a_field(RING_NAME);
                }

                _ => {
                    if let Some(place) = self.entry_in_hand() {
                        self.does(Message::Renames(place), desk);
                    }
                }
            },

            Message::RemovesChosen => {
                let places = if self.chosen.is_empty() {
                    self.entry_in_hand().into_iter().collect()
                } else {
                    self.chosen.clone()
                };

                self.removes(places);
            }

            Message::Nothing => {}
        }
    }
}

impl Editing {
    pub const fn place(&self) -> &Place {
        match self {
            Self::Name { place, .. } | Self::Value { place, .. } => place,
        }
    }
}

impl Drop for Keyring {
    fn drop(&mut self) {
        self.carries_out_the_removal();
        self.runs_the_errands();
    }
}

impl App for Keyring {
    type Message = Message;

    fn is_found_where_it_was(&self) -> bool {
        true
    }

    fn is_worked_by_screen_readers(&self) -> bool {
        false
    }

    fn title(&self) -> String {
        words::keyring().to_owned()
    }

    fn icon(&self) -> Option<Picture> {
        self.small_icon.clone()
    }

    fn about(&self) -> Option<About> {
        Some(About {
            name: words::keyring(),
            sentence: words::keyring_about(),
            picture: self.large_icon.clone(),
        })
    }

    fn size(&self) -> vde_core::Size {
        vde_core::Size {
            width: 1180,
            height: 760,
        }
    }

    fn least_size(&self) -> vde_core::Size {
        vde_core::Size {
            width: 560,
            height: 480,
        }
    }

    fn view(&self) -> Element<Message> {
        crate::view::window(self)
    }

    fn dialog(&self) -> Option<Dialog<Message>> {
        crate::view::dialog(self)
    }

    fn page(&self) -> String {
        match &self.stage {
            Stage::Open if self.is_searching() => "search".to_owned(),
            Stage::Open => format!("{:?}", self.page()),
            stage => format!("{stage:?}"),
        }
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        if let Some(alone) = self.to_be_served.take() {
            self.is_served(alone, &desk.post());
        }

        self.writes = self.courier.is_some().then(|| {
            Resting::after(
                Duration::from_millis(100),
                |changes: Vec<SettingsChange>| {
                    let written = Settings::change(|settings| {
                        for change in changes {
                            change.makes(&mut settings.keyring);
                        }
                    });

                    if let Err(error) = written {
                        eprintln!("vde-keyring: the settings are not written: {error}");
                    }
                },
            )
        });
        self.sends(Errand::Looks);
        self.runs_the_errands();
        desk.renew_the_commands();
    }

    fn settled(&mut self, settings: &Settings, _: &mut Desk<Message>) {
        let dress = Dress {
            theme: settings.icons.theme.clone(),
            folders: None,
            is_on_dark: settings.appearance == Appearance::Dark,
            accent: Some(settings.accent_on_dark()),
        };

        if dress != self.dress {
            self.dress = dress;
            self.faces = Faces::default();
            self.asked_for_faces.clear();
            self.looks_up_the_programs();
        }

        self.settings = settings.keyring;
        self.text_share = settings.text_of(&own_name()).share() as f32;
        self.times.dates = Dates::of_the_person(settings.time.hours);
        self.times.now = ZonedDateTime::now();
    }

    fn is_fitted(&mut self, width: f32, _: f32) -> bool {
        let has_changed = crate::view::is_laid_out_differently(self.width, width);

        self.width = width;
        has_changed
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        if matches!(message, Message::Answered(_) | Message::Goes(_)) && self.post.is_some() {
            self.times.now = ZonedDateTime::now();
        }

        self.does(message, desk);
        self.shows_what_is_typed &= self.asking.is_some();
        self.runs_the_errands();
    }

    fn keys_left(&mut self, _: &mut Desk<Message>) {
        self.forgets_what_is_shown();
        self.held = Modifiers::NONE;
    }

    fn asked_to_close(&mut self, desk: &mut Desk<Message>) {
        self.carries_out_the_removal();
        self.forgets_what_is_shown();
        self.takes_back_the_clipboard(desk);
        self.runs_the_errands();
        desk.close();
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        _: Rect,
        _: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        match input {
            Input::Held(held) => {
                self.held = held;
                Heeded::Not
            }

            Input::Key(event) => {
                self.held = event.modifiers.without_locks();

                let heeded = self.hears_a_key(event, desk);

                self.runs_the_errands();
                heeded
            }

            _ => Heeded::Not,
        }
    }

    fn stepped(&self, stepping: Stepping, _: Option<&str>) -> Option<Message> {
        Some(Message::Steps(stepping))
    }

    fn commands(&self) -> Vec<Command<Message>> {
        if self.stage != Stage::Open || self.asking.is_some() {
            return Vec::new();
        }

        let command = |icon, name: &str, key, means| {
            Command::new(icon, name, means).on(Chord::new(Modifiers::CONTROL, key))
        };
        let bare = |icon, name: &str, key, means| {
            Command::new(icon, name, means).on(Chord::new(Modifiers::NONE, key))
        };
        let mut all = vec![
            command(
                Icon::Lock,
                words::lock_now(),
                Key::Letter('l'),
                Message::LocksNow,
            ),
            command(
                Icon::Search,
                words::search_the_keyring(),
                Key::Letter('f'),
                Message::FindsChosen,
            ),
        ];

        if self.entry_in_hand().is_some() || !self.chosen.is_empty() {
            all.extend([
                command(
                    Icon::Copy,
                    words::copy_secret(),
                    Key::Letter('c'),
                    Message::CopiesChosen,
                ),
                command(
                    Icon::Eye,
                    words::show_secret(),
                    Key::Letter('h'),
                    Message::ShowsChosen,
                ),
                bare(
                    Icon::Trash,
                    words::remove(),
                    Key::Delete,
                    Message::RemovesChosen,
                ),
            ]);
        }

        all.push(bare(
            Icon::Pencil,
            vde_words::common::rename(),
            Key::Function(2),
            Message::RenamesChosen,
        ));

        if self.removal.is_some() {
            all.push(command(
                Icon::Undo,
                vde_words::common::undo(),
                Key::Letter('z'),
                Message::Undoes,
            ));
        }

        all
    }

    fn title_buttons(&self) -> Vec<TitleButton<Message>> {
        if self.stage != Stage::Open {
            return Vec::new();
        }

        let entries = self.main_menu();

        vec![
            TitleButton {
                tone: Tone::Success,
                said: Some(words::opened()),
                means: Some(Message::Nothing),
                ..TitleButton::of(Icon::Unlocked, words::opened())
            },
            TitleButton {
                means: Some(Message::LocksNow),
                chord: Some(Chord::new(Modifiers::CONTROL, Key::Letter('l'))),
                ..TitleButton::of(Icon::Lock, words::lock_now())
            },
            TitleButton {
                menu: Some(std::rc::Rc::new(move || entries.clone())),
                ..TitleButton::of(Icon::More, words::more())
            },
        ]
    }
}

pub const ROW: &str = "row:";

pub fn row_key(place: &Place) -> String {
    format!("{ROW}{}:{}", place.ring, place.item.0)
}

pub fn seconds_left(until: Instant, now: Instant) -> u64 {
    let left = until.saturating_duration_since(now);

    left.as_secs() + u64::from(left.subsec_millis() > 0)
}

pub fn first_button_key(place: &Place) -> String {
    format!("show:{}:{}", place.ring, place.item.0)
}

pub fn rest_time(minutes: u32) -> String {
    match minutes {
        0 => words::rest_never().to_owned(),
        whole_hours if whole_hours % 60 == 0 => words::rest_hours(u64::from(whole_hours / 60)),
        minutes => words::rest_minutes(u64::from(minutes)),
    }
}

pub fn entry(icon: Icon, text: impl Into<String>, means: Message) -> Entry<Message> {
    Entry {
        means,
        icon,
        text: text.into(),
        about: String::new(),
        chords: Vec::new(),
        marked: None,
    }
}

pub const fn name_of(desktop: Desktop) -> &'static str {
    match desktop {
        Desktop::Kde => "KDE",
        Desktop::Gnome => "GNOME",
    }
}

fn ticked(text: impl Into<String>, is_on: bool, means: Message) -> Entry<Message> {
    let icon = if is_on { Icon::Check } else { Icon::Blank };

    entry(icon, text, means)
}

fn keyed(entry: Entry<Message>, chord: &str) -> Entry<Message> {
    Entry {
        chords: vec![chord.to_owned()],
        ..entry
    }
}

fn leads_on(entry: Entry<Message>) -> Entry<Message> {
    keyed(entry, Entry::<Message>::LEADS_ON)
}

fn chosen(choosing: &Choosing) -> io::Result<Option<PathBuf>> {
    let chosen = choosing.put(&Asked::default())?;

    Ok(chosen.and_then(|chosen| chosen.paths.into_iter().next()))
}
