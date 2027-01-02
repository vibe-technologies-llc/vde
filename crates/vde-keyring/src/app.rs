use std::{
    collections::HashSet,
    io,
    path::PathBuf,
    rc::Rc,
    thread,
    time::{Duration, Instant},
};

use jiff::ZonedDateTime;
use vde_core::{Chord, Key, Keypad, Modifiers, Picture, Secret, Stroke};
use vde_dates::Dates;
use vde_programs::Dress;
use vde_toolkit::{
    About, Alone, App, AskedAgain, Command, Desk, Dialog, Element, Heeded, Input, Keys, Post,
    Resting, Stepping, Visited,
    config::{self, Settings},
    own_name,
    soft_graph::Kept,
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
    menus::{self, MenusOfItems, entry, keyed, leads_on, ticked},
    model::{self, Group, Held, NOBODY, Order},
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
pub const ROW: &str = "row:";
pub const GROUP: &str = "group:";
const FIRST_BUTTON: &str = "copy:";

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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    All,
    Lately,
    Program(String),
    Ring(String),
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
        takes: Vec<Place>,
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

#[derive(Clone, Debug, PartialEq, Eq)]
struct IntoANewRing {
    label: String,
    places: Vec<Place>,
    known: HashSet<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Locks {
    pub at: Instant,
    pub after: Duration,
    told: u64,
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
    IsAskedAbout(Place),
    Opens(Place),
    Finds(Place),
    GoesInto(Place),
    GoesBack,
    FoldsAGroup(String),
    Sorts(Order),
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
    FiltersByProgram(Option<String>),
    ShowsWhatItAsked(String),
    LocksNow,
    LocksWithTheScreen(bool),
    LocksAfter(u32),
    AsksBeforeReading(bool),
    TakesTheHeed,
    AsksForARing(Vec<Place>),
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
    GoesIntoChosen,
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
    pub listed: Rc<Listed>,
    pub page: Page,
    visited: Visited<Page>,
    pub query: String,
    pub is_finding: bool,
    pub is_deep: bool,
    pub order: Order,
    folded: HashSet<String>,
    pub lately_of: Option<String>,
    pub cursor: Option<Place>,
    pub chosen: Vec<Place>,
    pub shown: Option<(Place, Bytes)>,
    pub awaited: Option<(Place, Purpose)>,
    pub editing: Option<Editing>,
    pub asking: Option<Asks>,
    pub wallets: Vec<Wallet>,
    pub clipboard_until: Option<Instant>,
    pub copied: Option<Place>,
    pub locks: Option<Locks>,
    pub curve: Kept,
    pub curve_of_all: Kept,
    pub removal: Option<Removal>,
    pub gone: Vec<Place>,
    pub shows_only_the_refused: bool,
    pub shows_what_is_typed: bool,
    pub settings: config::Keyring,
    pub faces: Rc<Faces>,
    pub small_icon: Option<Picture>,
    pub large_icon: Option<Picture>,
    pub times: Times,
    pub width: f32,
    pub text_share: f32,
    pub errands: Vec<Errand>,
    held: Modifiers,
    dress: Dress,
    asked_for_faces: Vec<String>,
    into_a_new_ring: Option<IntoANewRing>,
    is_out_of_sight: bool,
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

impl Locks {
    fn within(seconds: u64, of: u64, now: Instant) -> Option<Self> {
        let at = now.checked_add(Duration::from_secs(seconds))?;

        Some(Self {
            at,
            after: Duration::from_secs(of),
            told: minutes_left(at, now),
        })
    }

    pub const fn minutes(&self) -> u64 {
        self.told
    }

    pub fn share(&self) -> f32 {
        let minutes = self.after.as_secs_f32() / 60.0;

        (self.told as f32 / minutes.max(1.0)).clamp(0.0, 1.0)
    }

    fn turns_at(&self) -> Option<Instant> {
        self.at
            .checked_sub(Duration::from_secs(60 * self.told.saturating_sub(1)))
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

    pub const fn is_searching(&self) -> bool {
        !self.query.is_empty()
    }

    pub fn has_nothing(&self) -> bool {
        model::everything(&self.listed, &self.gone).next().is_none() && self.removal.is_none()
    }

    pub fn usual_ring(&self) -> String {
        if self.listed.usual.is_empty() {
            USUAL.to_owned()
        } else {
            self.listed.usual.clone()
        }
    }

    pub fn called_ring(&self, id: &str) -> String {
        menus::called_ring(&self.listed, id)
    }

    pub fn groups(&self) -> Vec<Group> {
        let (listed, gone, order) = (&self.listed, &self.gone, self.order);

        if self.is_searching() {
            return model::by_program(listed, gone, order, |held| {
                model::is_found(held, &self.query, |program| self.faces.called(program))
            });
        }

        match &self.page {
            Page::All => model::by_program(listed, gone, order, |_| true),
            Page::Program(program) => model::of_a_program(listed, gone, order, program),
            Page::Ring(_) | Page::Lately => Vec::new(),
        }
    }

    pub fn is_folded(&self, group: &str) -> bool {
        self.folded.contains(group)
    }

    pub fn rows(&self) -> Vec<Place> {
        self.rows_of(&self.groups())
    }

    fn rows_of(&self, groups: &[Group]) -> Vec<Place> {
        groups
            .iter()
            .filter(|group| !self.is_folded(&group.key))
            .flat_map(|group| &group.rows)
            .filter_map(|at| at.held(&self.listed))
            .map(Held::place)
            .collect()
    }

    pub fn in_hand_among(&self, groups: &[Group]) -> Option<Place> {
        let all = || {
            groups
                .iter()
                .flat_map(|group| &group.rows)
                .filter_map(|at| at.held(&self.listed))
        };
        let first_seen = || {
            groups
                .iter()
                .filter(|group| !self.is_folded(&group.key))
                .flat_map(|group| &group.rows)
                .find_map(|at| at.held(&self.listed))
                .map(Held::place)
        };

        self.cursor
            .clone()
            .filter(|cursor| all().any(|held| held.is_at(cursor)))
            .or_else(first_seen)
    }

    pub fn in_hand(&self) -> Option<Place> {
        self.in_hand_among(&self.groups())
    }

    pub fn has_a_pane(&self) -> bool {
        crate::view::has_a_pane(self.width, self.text_share)
    }

    fn whose_details_are_seen(&self) -> Option<Place> {
        let is_seen = self.stage == Stage::Open
            && self.chosen.is_empty()
            && (self.has_a_pane() || self.is_deep);

        is_seen.then(|| self.in_hand()).flatten()
    }

    fn keeps_only_what_is_seen(&mut self) {
        let is_held = self.shown.is_some()
            || self.editing.is_some()
            || matches!(self.awaited, Some((_, Purpose::Show)));

        if !is_held {
            return;
        }

        let seen = self.whose_details_are_seen();

        if self
            .shown
            .as_ref()
            .is_some_and(|(shown, _)| Some(shown) != seen.as_ref())
        {
            self.shown = None;
        }

        if matches!(&self.awaited, Some((place, Purpose::Show)) if Some(place) != seen.as_ref()) {
            self.awaited = None;
        }

        if self
            .editing
            .as_ref()
            .is_some_and(|editing| Some(editing.place()) != seen.as_ref())
        {
            self.editing = None;
        }
    }

    pub fn rings_to_move_to(&self, places: &[Place]) -> Vec<String> {
        menus::rings_to_move_to(&self.listed, places)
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
                    why: vde_words::reason(&error),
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
            .chain(self.listed.asking.iter().cloned())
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
            self.editing = None;
        }

        self.cursor = place;
    }

    fn goes(&mut self, page: Page) {
        if self.page != page {
            let before = self.page.clone();

            self.visited.leaves(before);
        }

        self.turns_to(page);
    }

    fn steps_by_the_mouse(&mut self, stepping: Stepping, desk: &mut Desk<Message>) {
        if stepping == Stepping::Back && self.is_deep && !self.has_a_pane() {
            self.goes_back_to_the_list(desk);
            return;
        }

        let programs = model::programs(&self.listed, &self.gone);
        let is_there = |page: &Page| match page {
            Page::Ring(ring) => self.listed.rings.iter().any(|known| known.id == *ring),
            Page::Program(program) => programs.iter().any(|known| known.id == *program),
            Page::All | Page::Lately => true,
        };

        if let Some(page) = self.visited.steps(stepping, self.page.clone(), is_there) {
            self.turns_to(page);
        }
    }

    fn turns_to(&mut self, page: Page) {
        self.page = page;
        self.query.clear();
        self.is_finding = false;
        self.is_deep = false;
        self.chosen.clear();
        self.takes_up(None);
        self.editing = None;
    }

    fn goes_into(&mut self, place: Place, desk: &mut Desk<Message>) {
        self.chosen.clear();
        self.is_deep = true;
        desk.give_the_keys_to_an_area(first_button_key(&place));
        self.takes_up(Some(place));
    }

    fn goes_back_to_the_list(&mut self, desk: &mut Desk<Message>) {
        self.is_deep = false;
        self.editing = None;
        self.forgets_what_is_shown();

        if let Some(place) = self.in_hand() {
            desk.give_the_keys_to_an_area(row_key(&place));
        }
    }

    fn opens(&mut self, place: Place, desk: &mut Desk<Message>) {
        self.chosen.clear();
        self.is_deep = true;
        desk.give_the_keys_to_an_area(row_key(&place));
        self.takes_up(Some(place));
    }

    fn settles_on(&mut self, chosen: Vec<Place>) {
        match <[Place; 1]>::try_from(chosen) {
            Ok([only]) => {
                self.chosen.clear();
                self.takes_up(Some(only));
            }

            Err(chosen) => {
                if !chosen.is_empty() {
                    self.forgets_what_is_shown();
                    self.editing = None;
                    self.is_deep = false;
                }

                self.chosen = chosen;
            }
        }
    }

    fn picks(&mut self, place: Place, desk: &mut Desk<Message>) {
        if self.held.has(Modifiers::CONTROL) {
            let mut chosen = if self.chosen.is_empty() {
                self.in_hand().into_iter().collect()
            } else {
                self.chosen.clone()
            };

            if let Some(at) = chosen.iter().position(|chosen| *chosen == place) {
                if chosen.len() > 1 {
                    chosen.remove(at);
                }
            } else {
                chosen.push(place);
            }

            self.settles_on(chosen);
        } else if self.held.has(Modifiers::SHIFT) {
            let rows = self.rows();
            let from = self.in_hand().unwrap_or_else(|| place.clone());
            let at = |place: &Place| rows.iter().position(|row| row == place).unwrap_or(0);

            let (one, other) = (at(&from), at(&place));

            let between = rows
                .get(one.min(other)..=one.max(other))
                .unwrap_or_default()
                .to_vec();

            self.settles_on(between);
        } else {
            self.opens(place, desk);
        }
    }

    fn is_asked_about(&mut self, place: Place) {
        if !self.chosen.contains(&place) {
            self.chosen.clear();
            self.takes_up(Some(place));
        }
    }

    fn folds_a_group(&mut self, group: String) {
        if !self.folded.remove(&group) {
            self.folded.insert(group);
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

        self.chosen.clear();
        self.is_deep = true;
        self.takes_up(Some(place.clone()));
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
                self.copied = Some(place);
                self.clipboard_until = Some(until);
                self.follows_the_clock(until);
            }
        }
    }

    fn takes_back_the_clipboard(&mut self, desk: &mut Desk<Message>) {
        self.copied = None;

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

        let in_hand = self.in_hand();
        let next = self
            .rows()
            .into_iter()
            .skip_while(|row| Some(row) != in_hand.as_ref())
            .find(|row| !places.contains(row));

        self.takes_up(
            if in_hand.as_ref().is_some_and(|hand| places.contains(hand)) {
                next
            } else {
                in_hand
            },
        );
        self.chosen.clear();
        self.is_deep = false;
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
        self.listed = Rc::default();
        self.locks = None;
        self.into_a_new_ring = None;
        self.query.clear();
        self.is_finding = false;
        self.is_deep = false;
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
        self.locks = listed
            .locks_within
            .and_then(|within| Locks::within(within.seconds, within.of, Instant::now()));
        self.listed = Rc::new(listed);
        self.stage = Stage::Open;
        self.moves_into_the_new_ring();

        if self
            .removal
            .as_ref()
            .is_some_and(|removal| removal.until <= Instant::now())
        {
            self.carries_out_the_removal();
        }

        let is_there = |listed: &Listed, place: &Place| model::held(listed, place).is_some();

        let chosen = self
            .chosen
            .iter()
            .filter(|place| is_there(&self.listed, place))
            .cloned()
            .collect();

        self.settles_on(chosen);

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

        let is_still_there = match &self.page {
            Page::Ring(ring) => self.listed.rings.iter().any(|known| known.id == *ring),
            Page::Program(program) => model::programs(&self.listed, &[])
                .iter()
                .any(|known| known.id == *program),
            Page::All | Page::Lately => true,
        };

        if !is_still_there {
            self.page = Page::All;
        }

        self.looks_up_the_programs();
    }

    fn moves_into_the_new_ring(&mut self) {
        let Some(waiting) = &self.into_a_new_ring else {
            return;
        };
        let made = self
            .listed
            .rings
            .iter()
            .find(|ring| ring.label == waiting.label && !waiting.known.contains(&ring.id))
            .map(|ring| ring.id.clone());

        if let (Some(ring), Some(waiting)) = (made, self.into_a_new_ring.take()) {
            self.moves(waiting.places, &ring);
        }
    }

    fn moves(&mut self, places: Vec<Place>, ring: &str) {
        let requests = places
            .into_iter()
            .filter(|place| place.ring != ring)
            .map(|place| Request::Changes {
                place,
                change: Change::MovesTo(ring.to_owned()),
            })
            .collect();

        self.follows_to(ring);
        self.sends(Errand::Tells(requests));
    }

    fn follows_to(&mut self, ring: &str) {
        let moved = self.in_hand().map(|place| Place {
            ring: ring.to_owned(),
            ..place
        });

        self.chosen.clear();
        self.takes_up(moved);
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
        } else if self.is_deep && !self.has_a_pane() {
            self.goes_back_to_the_list(desk);
        } else if self.is_searching() || self.is_finding {
            self.query.clear();
            self.is_finding = false;
            self.chosen.clear();
            desk.give_the_keys_to_an_area("");
        } else if !self.chosen.is_empty() {
            self.chosen.clear();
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
            .in_hand()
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

            self.is_deep = false;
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
                let goes_on = matches!(event.key, Key::Right | Key::Keypad(Keypad::Right));
                let Keys::Area(key) = &keys else {
                    return Heeded::Not;
                };

                if let Some(group) = key.strip_prefix(GROUP) {
                    if self.is_folded(group) == goes_on {
                        self.folds_a_group(group.to_owned());
                    }

                    return Heeded::Anew;
                }

                let is_on_a_row = key.starts_with(ROW);

                match self.in_hand() {
                    Some(place) if goes_on && is_on_a_row => self.goes_into(place, desk),

                    Some(_) if !goes_on && key.starts_with(FIRST_BUTTON) => {
                        self.goes_back_to_the_list(desk);
                    }

                    _ => return Heeded::Not,
                }

                Heeded::Anew
            }

            Key::Enter | Key::Keypad(Keypad::Enter) if can_walk && held.is_empty() => {
                let is_on_a_row = matches!(&keys, Keys::Area(key) if key.starts_with(ROW));

                match self.in_hand().filter(|_| is_on_a_row) {
                    Some(place) => {
                        self.goes_into(place, desk);
                        Heeded::Anew
                    }

                    None => Heeded::Not,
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
        self.is_deep = false;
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
        menus::where_to_move(&self.listed, places)
    }

    pub fn order_menu(&self) -> Vec<Vec<Entry<Message>>> {
        let named = [
            (words::last_read(), Order::LastRead),
            (vde_words::common::name(), Order::Name),
            (words::last_modified(), Order::Modified),
        ];

        vec![
            named
                .into_iter()
                .map(|(name, order)| ticked(name, order == self.order, Message::Sorts(order)))
                .collect(),
        ]
    }

    pub fn programs_menu(&self) -> Vec<Vec<Entry<Message>>> {
        let all = ticked(
            words::all_apps(),
            self.lately_of.is_none(),
            Message::FiltersByProgram(None),
        );
        let programs = model::programs(&self.listed, &self.gone)
            .into_iter()
            .map(|program| {
                ticked(
                    self.faces.called(&program.id),
                    self.lately_of.as_ref() == Some(&program.id),
                    Message::FiltersByProgram(Some(program.id)),
                )
            })
            .collect();

        vec![vec![all], programs]
    }

    pub fn program_menu(&self, program: &str) -> Vec<Vec<Entry<Message>>> {
        let mut all = vec![entry(
            Icon::History,
            words::show_recent_access(),
            Message::ShowsWhatItAsked(program.to_owned()),
        )];

        if !NOBODY.contains(&program) {
            all.push(leads_on(entry(
                Icon::Folder,
                words::change_the_location(),
                Message::OffersNewPlaces(program.to_owned()),
            )));
        }

        vec![all]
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

    pub fn menus_of_items(&self) -> MenusOfItems {
        MenusOfItems {
            listed: Rc::clone(&self.listed),
            chosen: self.chosen.clone(),
            shown: self.shown.as_ref().map(|(shown, _)| shown.clone()),
        }
    }

    pub fn entry_menu(&self, place: &Place) -> Vec<Vec<Entry<Message>>> {
        self.menus_of_items().of(place)
    }

    pub fn ring_menu(&self, ring: &str) -> Vec<Vec<Entry<Message>>> {
        let mut first = vec![keyed(
            entry(
                Icon::Pencil,
                vde_words::common::rename(),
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
        let asks = self.listed.asks;

        vec![
            vec![ticked(
                words::ask_before_programs_read(),
                asks,
                Message::AsksBeforeReading(!asks),
            )],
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
                    Icon::Fetch,
                    words::bring_over_from_ellipsis(name_of(desktop)),
                    Message::AsksToBringOver(desktop),
                )
            }))
            .collect(),
            vec![entry(
                Icon::Settings,
                words::keyring_settings(),
                Message::Goes(Page::Ring(self.usual_ring())),
            )],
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
            Message::Looked(found) => Rc::make_mut(&mut self.faces).learns(found),

            Message::OwnIcons(small, large) => {
                self.small_icon = small;
                self.large_icon = large;
            }

            Message::Tick(now) => self.ticks(now, desk),
            Message::Goes(page) => self.goes(page),
            Message::Steps(stepping) => self.steps_by_the_mouse(stepping, desk),

            Message::FindsChosen => {
                if self.stage == Stage::Open {
                    self.is_finding = true;
                    self.is_deep = false;
                    desk.give_the_keys_to_a_field(SEARCH);
                }
            }

            Message::Searched(query) => {
                self.query = query;
                self.searched();
            }

            Message::Pressed(place) => self.picks(place, desk),
            Message::IsAskedAbout(place) => self.is_asked_about(place),
            Message::Opens(place) => self.opens(place, desk),

            Message::Finds(place) => {
                self.goes(Page::All);

                if let Some(held) = model::held(&self.listed, &place) {
                    self.folded
                        .remove(&model::group_of_a_program(&held.item.by));
                }

                self.opens(place, desk);
            }

            Message::GoesInto(place) => self.goes_into(place, desk),
            Message::GoesBack => self.goes_back_to_the_list(desk),
            Message::FoldsAGroup(group) => self.folds_a_group(group),
            Message::Sorts(order) => self.order = order,
            Message::Shows(place) => self.shows(place),

            Message::Copies(place) => {
                self.chosen.clear();
                self.takes_up(Some(place.clone()));
                self.reveals(place, Purpose::Copy);
            }

            Message::ClearsTheClipboard => self.takes_back_the_clipboard(desk),

            Message::Renames(place) => {
                let name = model::held(&self.listed, &place).map(|held| held.item.label.clone());

                if let Some(name) = name {
                    self.opens(place.clone(), desk);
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
                self.opens(place.clone(), desk);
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

            Message::Moves(places, ring) => self.moves(places, &ring),

            Message::OffersToMove(places) => desk.offer(self.move_menu(&places)),

            Message::Rules(program, rule) => {
                let rules = &mut Rc::make_mut(&mut self.listed).rules;

                if rule == Rule::Ask {
                    rules.remove(&program);
                } else {
                    rules.insert(program.clone(), rule);
                }

                self.sends(Errand::Tells(vec![Request::Rules { program, rule }]));
            }

            Message::Filters(only_the_refused) => {
                self.shows_only_the_refused = only_the_refused;
            }

            Message::FiltersByProgram(program) => self.lately_of = program,

            Message::ShowsWhatItAsked(program) => {
                self.goes(Page::Lately);
                self.lately_of = Some(program);
                self.shows_only_the_refused = false;
            }

            Message::LocksNow => self.locks(desk),

            Message::LocksWithTheScreen(locks) => {
                self.settings_change(SettingsChange::LocksWithTheScreen(locks));
            }

            Message::LocksAfter(minutes) => {
                self.settings_change(SettingsChange::LocksAfter(minutes));
            }

            Message::AsksBeforeReading(asks) => {
                Rc::make_mut(&mut self.listed).asks = asks;
                self.sends(Errand::Tells(vec![Request::AsksBeforeReading(asks)]));
            }

            Message::TakesTheHeed => {
                Rc::make_mut(&mut self.listed).heed = None;
                self.sends(Errand::Tells(vec![Request::HeedIsTaken]));
            }

            Message::AsksForARing(takes) => {
                self.asking = Some(Asks::NewKeyring {
                    name: String::new(),
                    takes,
                });
            }

            Message::NamedTheNewRing(typed) => {
                if let Some(Asks::NewKeyring { name, .. }) = &mut self.asking {
                    *name = typed;
                }
            }

            Message::MakesTheRing => {
                let is_named = matches!(
                    &self.asking,
                    Some(Asks::NewKeyring { name, .. }) if !name.trim().is_empty()
                );

                if is_named && let Some(Asks::NewKeyring { name, takes }) = self.asking.take() {
                    let label = name.trim().to_owned();

                    self.into_a_new_ring = (!takes.is_empty()).then(|| IntoANewRing {
                        label: label.clone(),
                        places: takes,
                        known: self
                            .listed
                            .rings
                            .iter()
                            .map(|ring| ring.id.clone())
                            .collect(),
                    });
                    self.sends(Errand::Tells(vec![Request::AddsARing { label }]));
                }
            }

            Message::RenamesTheRing(ring) => {
                self.goes(Page::Ring(ring));
                desk.give_the_keys_to_a_field(RING_NAME);
            }

            Message::RingNamed(typed) => {
                if let Page::Ring(id) = &self.page
                    && let Some(ring) = Rc::make_mut(&mut self.listed)
                        .rings
                        .iter_mut()
                        .find(|ring| ring.id == *id)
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
                Rc::make_mut(&mut self.listed).usual.clone_from(&ring);
                self.changes_the_ring(ring, RingChange::IsTheUsual);
            }

            Message::AsksToRemoveTheRing(ring) => {
                self.asking = Some(Asks::RemoveKeyring { ring });
            }

            Message::RemovesTheRing => {
                if let Some(Asks::RemoveKeyring { ring }) = self.asking.take() {
                    self.page = Page::All;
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
                    Rc::make_mut(&mut self.listed)
                        .own
                        .retain(|known| *known != program);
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
                if let Some(place) = self.in_hand() {
                    self.does(Message::Copies(place), desk);
                }
            }

            Message::ShowsChosen => {
                if let Some(place) = self.in_hand() {
                    self.shows(place);
                }
            }

            Message::GoesIntoChosen => {
                if let Some(place) = self.in_hand() {
                    self.goes_into(place, desk);
                }
            }

            Message::RenamesChosen => match &self.page {
                Page::Ring(ring) if !self.is_searching() && ring != PASSING => {
                    desk.give_the_keys_to_a_field(RING_NAME);
                }

                _ => {
                    if let Some(place) = self.in_hand() {
                        self.does(Message::Renames(place), desk);
                    }
                }
            },

            Message::RemovesChosen => {
                let places = if self.chosen.is_empty() {
                    self.in_hand().into_iter().collect()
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
            width: 1000,
            height: 660,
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
            Stage::Open => format!("{:?}", self.page),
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
            self.faces = Rc::default();
            self.asked_for_faces.clear();
            self.looks_up_the_programs();
        }

        self.settings = settings.keyring;
        self.text_share = settings.text_of(&own_name()).share() as f32;
        self.times.dates = Dates::of_the_person(settings.time.hours);
        self.times.now = ZonedDateTime::now();
    }

    fn is_fitted(&mut self, width: f32, _: f32) -> bool {
        let has_changed = crate::view::is_laid_out_differently(self.width, width, self.text_share);

        self.width = width;
        self.keeps_only_what_is_seen();
        has_changed
    }

    fn comes_into_sight(&mut self, is_in_sight: bool, _: &mut Desk<Message>) {
        self.is_out_of_sight = !is_in_sight;
    }

    fn catches_up_at(&self) -> Option<Instant> {
        const IS_LOCKED_BY: Duration = Duration::from_secs(2);

        let locks = self.locks.filter(|_| !self.is_out_of_sight)?;

        if locks.told == 0 {
            locks.at.checked_add(IS_LOCKED_BY)
        } else {
            locks.turns_at()
        }
    }

    fn catches_up(&mut self) -> bool {
        let now = Instant::now();
        let is_due = self.catches_up_at().is_some_and(|at| at <= now);
        let Some(locks) = self.locks.as_mut().filter(|_| is_due) else {
            return false;
        };
        let has_waited_for_the_lock = locks.told == 0;

        locks.told = minutes_left(locks.at, now);

        if has_waited_for_the_lock {
            self.locks = None;
            self.sends(Errand::Looks);
            self.runs_the_errands();
        }

        true
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        if matches!(message, Message::Answered(_) | Message::Goes(_)) && self.post.is_some() {
            self.times.now = ZonedDateTime::now();
        }

        self.does(message, desk);
        self.keeps_only_what_is_seen();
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

                self.keeps_only_what_is_seen();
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

        if self.in_hand().is_some() || !self.chosen.is_empty() {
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
                Command::new(Icon::Info, words::details(), Message::GoesIntoChosen)
                    .on(Chord::new(Modifiers::ALT, Key::Enter)),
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
}

pub fn row_key(place: &Place) -> String {
    format!("{ROW}{}:{}", place.ring, place.item.0)
}

pub fn seconds_left(until: Instant, now: Instant) -> u64 {
    let left = until.saturating_duration_since(now);

    left.as_secs() + u64::from(left.subsec_millis() > 0)
}

fn minutes_left(until: Instant, now: Instant) -> u64 {
    seconds_left(until, now).div_ceil(60)
}

pub fn first_button_key(place: &Place) -> String {
    format!("{FIRST_BUTTON}{}:{}", place.ring, place.item.0)
}

pub fn rest_time(minutes: u32) -> String {
    match minutes {
        0 => words::rest_never().to_owned(),
        whole_hours if whole_hours % 60 == 0 => words::rest_hours(u64::from(whole_hours / 60)),
        minutes => words::rest_minutes(u64::from(minutes)),
    }
}

pub const fn name_of(desktop: Desktop) -> &'static str {
    match desktop {
        Desktop::Kde => "KDE",
        Desktop::Gnome => "GNOME",
    }
}

fn chosen(choosing: &Choosing) -> io::Result<Option<PathBuf>> {
    let chosen = choosing.put(&Asked::default())?;

    Ok(chosen.and_then(|chosen| chosen.paths.into_iter().next()))
}
