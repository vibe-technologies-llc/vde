mod around;
mod error;
mod finger;
mod keyring;
mod layouts;
mod notice;
#[cfg(test)]
mod pictures;
mod security_key;
mod switching;
mod words;

use std::{
    env,
    process::{self, ExitCode},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc,
    },
    thread,
    time::Instant,
};

use jiff::ZonedDateTime;
use parking_lot::Mutex;
use rustix::process::{DumpableBehavior, set_dumpable_behavior};
use vde_config::state_file;
use vde_core::{Chord, Key, Modifiers, Rgb, Secret};
use vde_dates::Dates;
use vde_keys::Inside;
use vde_password::{
    CHECKED_AT_LOGIN, Checker, People, Person, SecurityKeys, Standing, waits_after,
};
use vde_scenery::Scenery;
use vde_status::{
    BesideThePassword, Clock, Fprint, Guard, Guarded, Held, KeyStands, Keyholes, Mood, SigningIn,
    ToldOfAReader, Touched,
};
use vde_toolkit::{
    App, Command, Desk, Element, Greeting, Hangs, Heeded, Hung, Input, Leaf, PasswordPill, Place,
    SecretTyping, Stroke, Text, Tone, Tried, Word,
    config::Settings,
    theme::Appearance,
    wayland::{ForTheHands, Gate, Gated, Latch},
    widgets::{Icon, Measure, Rect, Size, Sketch},
};
use vde_words::common;

use crate::{
    around::{Around, News},
    error::{Error, Result},
    finger::Finger,
    layouts::{LAYOUTS, LayoutNews, Layouts},
    security_key::{Door, SecurityKeyWay},
    switching::{Stands, Switching},
};

#[derive(Clone)]
struct Way {
    checker: Checker,
    person: Person,
    unlocks: Arc<dyn Fn() + Send + Sync>,
    opens_the_keyring: fn(&Secret),
    is_open: Arc<AtomicBool>,
    is_being_checked: Arc<AtomicBool>,
    wrong: Arc<AtomicU32>,
    finger: Arc<Finger>,
    security_key: Arc<SecurityKeyWay>,
    switching: Arc<Switching>,
}

struct Lock {
    screen: Option<String>,
    scenery: Scenery,
    way: Way,
    now: ZonedDateTime,
    dates: Dates,
    appearance: Appearance,
    typed: Secret,
    is_hidden: bool,
    answer: Answer,
    has_caps_lock: bool,
    around: Around,
    rest: vde_toolkit::config::Rest,
    layouts: Layouts,
    finger: Touched,
    security_key: KeyStands,
    asks_the_pin: bool,
    switching: Stands,
    keys: Inside,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Answer {
    Awaited,
    Checked,
    Wrong,
    Unasked,
}

#[derive(Clone, Debug)]
enum Message {
    Ready,
    Told(ZonedDateTime),
    Typed(Secret),
    Try,
    Tried(Answer),
    CapsLock(bool),
    Finger(Touched),
    SecurityKey(KeyStands),
    UsesTheKey,
    UsesThePassword,
    TryPin,
    Switching(Stands),
    SwitchPerson,
    Shows,
    Clear,
    Around(News),
    Layout(LayoutNews),
    Hands(ForTheHands),
    TurnsTheKeys,
    Stroked(Stroke),
}

impl From<News> for Message {
    fn from(news: News) -> Self {
        Self::Around(news)
    }
}

impl From<LayoutNews> for Message {
    fn from(news: LayoutNews) -> Self {
        Self::Layout(news)
    }
}

impl Lock {
    fn new(way: Way, screen: Option<String>) -> Self {
        Self {
            screen,
            scenery: Scenery::in_its_own_colours(),
            way,
            now: ZonedDateTime::now(),
            dates: Dates::default(),
            appearance: Appearance::default(),
            typed: Secret::default(),
            is_hidden: true,
            answer: Answer::Awaited,
            has_caps_lock: false,
            around: Around::default(),
            rest: vde_toolkit::config::Rest::default(),
            layouts: Layouts::default(),
            finger: Touched::Silent,
            security_key: KeyStands::Silent,
            asks_the_pin: false,
            switching: Stands::default(),
            keys: Inside::default(),
        }
    }

    fn try_it(&mut self, desk: &Desk<Message>) {
        if self.way.switching.is_asking() || self.way.is_being_checked.swap(true, Ordering::AcqRel)
        {
            return;
        }

        let typed = std::mem::take(&mut self.typed);
        let (way, post) = (self.way.clone(), desk.post());
        let waits = waits_after(self.way.wrong.load(Ordering::Acquire));

        self.answer = Answer::Checked;
        self.is_hidden = true;
        thread::spawn(move || {
            let answer = match way.checker.is_right(&way.person.name, &typed) {
                Ok(true) => {
                    way.opens();

                    if way.is_open.load(Ordering::Acquire) {
                        (way.opens_the_keyring)(&typed);
                        return true;
                    }

                    Answer::Awaited
                }

                Ok(false) => {
                    way.wrong.fetch_add(1, Ordering::AcqRel);
                    Answer::Wrong
                }

                Err(error) => {
                    eprintln!("vde-lock: {error}");
                    Answer::Unasked
                }
            };

            drop(typed);
            thread::sleep(waits);
            way.is_being_checked.store(false, Ordering::Release);
            post.send(Message::Tried(answer))
        });
    }
}

impl Lock {
    fn asks_for_the_pin(&mut self, asks_the_pin: bool) {
        self.asks_the_pin = asks_the_pin;
        self.typed.clear();
        self.is_hidden = true;
    }

    fn try_the_pin(&mut self) {
        const SHORTEST: usize = 4;

        let is_asked = self.security_key.takes_a_pin();

        let is_whole = self.typed.reveal().chars().count() >= SHORTEST;

        if self.asks_the_pin && is_asked && is_whole {
            self.security_key = KeyStands::TriesPin;
            self.is_hidden = true;
            self.way
                .security_key
                .tries_pin(std::mem::take(&mut self.typed));
        }
    }

    fn hears_of_the_key(&mut self, stands: KeyStands) {
        self.security_key = stands;

        if self.asks_the_pin && !stands.is_at_its_pin() {
            self.asks_for_the_pin(false);
        }
    }
}

impl Way {
    fn opens(&self) -> bool {
        if !self.switching.opens() {
            return false;
        }

        let is_the_first = !self.is_open.swap(true, Ordering::AcqRel);

        if is_the_first {
            (self.unlocks)();
        }

        is_the_first
    }
}

impl Lock {
    fn word(&self) -> Option<Word> {
        if self.asks_the_pin {
            return self.word_of_the_pin();
        }

        let (icon, text, tone) = match self.answer {
            Answer::Awaited if self.switching.is_asking => (None, words::a_moment(), Tone::Plain),

            Answer::Awaited if self.switching.has_failed => (
                Some(Icon::Warning),
                words::nobody_else_can_sign_in(),
                Tone::Warning,
            ),

            Answer::Awaited if self.has_caps_lock => (
                Some(Icon::Warning),
                common::caps_lock_is_on(),
                Tone::Warning,
            ),

            Answer::Awaited => {
                return self
                    .finger
                    .told()
                    .map(|told| word_of(Icon::Fingerprint, told));
            }

            Answer::Checked => (None, words::a_moment(), Tone::Plain),
            Answer::Wrong => (Some(Icon::Trouble), words::that_was_not_it(), Tone::Danger),
            Answer::Unasked => (Some(Icon::Trouble), words::not_asked(), Tone::Danger),
        };

        Some(Word {
            icon,
            text: text.to_owned(),
            tone,
        })
    }

    fn word_of_the_pin(&self) -> Option<Word> {
        let caps_lock = || {
            self.has_caps_lock.then(|| Word {
                icon: Some(Icon::Warning),
                text: common::caps_lock_is_on().to_owned(),
                tone: Tone::Warning,
            })
        };

        self.security_key
            .below_its_pin()
            .map(|told| {
                let icon = match told.mood {
                    Mood::Fails => Icon::Trouble,
                    Mood::Offers | Mood::Plain | Mood::Warns => Icon::Key,
                };

                word_of(icon, told)
            })
            .or_else(caps_lock)
    }

    fn is_wrong(&self) -> bool {
        self.answer == Answer::Wrong && !self.asks_the_pin
    }

    fn below_the_field(&self) -> Option<Word> {
        if !self.is_wrong() {
            return self.word();
        }

        self.has_caps_lock.then(|| Word {
            icon: Some(Icon::Warning),
            text: common::caps_lock_is_on().to_owned(),
            tone: Tone::Warning,
        })
    }

    fn of_the_key(&self) -> Option<Element<Message>> {
        if self.asks_the_pin {
            return Some(way_to(
                KeyStands::back_to_the_password(),
                Message::UsesThePassword,
            ));
        }

        match self.security_key.beside_the_password() {
            BesideThePassword::Nothing => None,

            BesideThePassword::Says(told) => Some(Greeting::Word(word_of(Icon::Key, told)).into()),

            BesideThePassword::OffersThePin { text } => Some(way_to(text, Message::UsesTheKey)),
        }
    }

    fn offers_the_key(&self) -> Option<Element<Message>> {
        self.security_key
            .offers_its_pin_beside_a_touch()
            .filter(|_| !self.asks_the_pin)
            .map(|text| way_to(text, Message::UsesTheKey))
    }

    fn pill(&self) -> Element<Message> {
        if self.asks_the_pin {
            return self.pill_of(
                "pin of the security key",
                (Some(Icon::Key), KeyStands::name_of_its_pin()),
                Message::TryPin,
                match self.security_key {
                    KeyStands::TriesPin => Tried::IsChecked,
                    KeyStands::WrongPin { .. } => Tried::WasWrong,
                    _ => Tried::NotYet,
                },
            );
        }

        let tried = match self.answer {
            Answer::Awaited => Tried::NotYet,
            Answer::Checked => Tried::IsChecked,
            Answer::Wrong | Answer::Unasked => Tried::WasWrong,
        };

        let unless_typed = if self.is_wrong() {
            words::that_was_not_it()
        } else {
            words::password()
        };

        self.pill_of("password", (None, unless_typed), Message::Try, tried)
    }

    fn pill_of(
        &self,
        key: &str,
        (icon, unless_typed): (Option<Icon>, &str),
        entered: Message,
        tried: Tried,
    ) -> Element<Message> {
        Greeting::Password(PasswordPill {
            typing: SecretTyping {
                key: key.to_owned(),
                text: self.typed.clone(),
                unless_typed: unless_typed.to_owned(),
                icon,
                takes_the_keys: true,
                is_wide: true,
                is_hidden: self.is_hidden,
                typed: Rc::new(Message::Typed),
                entered: Some(entered),
            },
            shows: Message::Shows,
            tried,
        })
        .into()
    }
}

impl App for Lock {
    type Message = Message;

    fn title(&self) -> String {
        common::lock().to_owned()
    }

    fn place(&self) -> Place {
        Place::Lock
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        let post = desk.post();

        if let Ok(clock) = Clock::new() {
            clock.tell_every_minute(move |now| post.send(Message::Told(now)));
        }

        self.around.is_watched(&self.way.person, &desk.post());

        Inside::begins(desk.post(), Message::Hands);

        let post = desk.post();

        self.way
            .finger
            .shows_on(move |touched| post.send(Message::Finger(touched)));

        let post = desk.post();

        self.way
            .security_key
            .shows_on(move |stands| post.send(Message::SecurityKey(stands)));

        let post = desk.post();

        self.way
            .switching
            .shows_on(move |stands| post.send(Message::Switching(stands)));
    }

    fn settled(&mut self, settings: &Settings, desk: &mut Desk<Message>) {
        let post = desk.post();
        let wall = settings.wallpaper.for_screen(self.screen.as_deref());

        self.dates = Dates::of_the_person(settings.time.hours);
        self.appearance = settings.appearance;
        self.keys.shows(settings.ease.types_on_the_screen);
        self.scenery.show(&wall, move || post.send(Message::Ready));
        self.around
            .hears_what_plays(settings.rest.shows_what_plays, &desk.post());
        self.layouts.follow(settings, &desk.post());
        self.rest = settings.rest.clone();

        let on_battery = self.around.is_on_battery();

        self.way.finger.is_wanted(&self.rest, on_battery);
        self.way.security_key.is_rested_by(&self.rest, on_battery);
    }

    fn draw_what_is_behind(&self, whole: Rect, on: &mut Sketch<'_>) {
        const BLACK: Rgb = Rgb::new(0, 0, 0);
        const WHITE: Rgb = Rgb::new(255, 255, 255);
        const OVER_THE_HILLS: f32 = 0.12;
        const OVER_A_PICTURE: f32 = 0.5;

        let is_dark = self.appearance == Appearance::Dark;
        let veil = if is_dark && self.scenery.is_of_the_theme() {
            OVER_THE_HILLS
        } else {
            OVER_A_PICTURE
        };

        self.scenery.draw(whole, on);
        on.faded(whole, if is_dark { BLACK } else { WHITE }, veil, 0.0);
    }

    fn view(&self) -> Element<Message> {
        const FACE: f32 = 64.0;
        const WIDEST_NAME: f32 = 600.0;

        let person = &self.way.person;
        let written = |text: String, size, is_bold| {
            Element::Text(Text {
                text,
                size,
                is_bold,
                ..Text::default()
            })
        };
        let mut below = self
            .below_the_field()
            .map(|word| Element::from(Greeting::Word(word)))
            .into_iter()
            .chain(self.of_the_key())
            .chain(self.offers_the_key());

        let word = below.next().unwrap_or_else(|| Element::gap(24.0));
        let mut column = vec![
            (
                Hangs::At(0.092),
                written(self.dates.time(self.now.time()), Size::Huge, false),
            ),
            (
                Hangs::Below(-9.0),
                written(self.dates.day(self.now.date()), Size::Title, false),
            ),
            (
                self.keys.lets_hang(Hangs::At(0.393)),
                Greeting::Face(self.around.face(person), FACE).into(),
            ),
            (
                Hangs::Below(9.0),
                Element::at_most(
                    WIDEST_NAME,
                    written(person.called.clone(), Size::Title, true),
                ),
            ),
            (Hangs::Below(10.0), self.pill()),
            (Hangs::Below(10.0), word),
        ];

        column.extend(below.map(|key| (Hangs::Below(10.0), key)));

        let switch = self
            .switching
            .is_offered
            .then(|| way_to(common::switch_person(), Message::SwitchPerson));

        let hung = Greeting::Hung(Hung {
            column,
            before: self
                .around
                .what_plays()
                .filter(|_| !self.keys.is_shown())
                .into_iter()
                .flatten()
                .collect(),
            after: [
                switch,
                self.layouts.tag(),
                self.keys.button(Message::TurnsTheKeys),
                self.around.link(),
                self.around.battery(),
            ]
            .into_iter()
            .flatten()
            .collect(),
        });

        self.keys.over(hung.into(), Message::Stroked)
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Message>> {
        (name == LAYOUTS).then(|| self.layouts.leaf())
    }

    fn is_a_list(&self, _: &str) -> bool {
        true
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        _: Rect,
        _: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        if let Input::Held(held) = input
            && held.has(Modifiers::CAPS_LOCK) != self.has_caps_lock
        {
            desk.post().send(Message::CapsLock(!self.has_caps_lock));
        }

        Heeded::Not
    }

    fn commands(&self) -> Vec<Command<Message>> {
        vec![
            Command::new(Icon::Close, words::clear(), Message::Clear)
                .on(Chord::new(Modifiers::NONE, Key::Escape)),
        ]
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Ready => {}
            Message::Told(now) => self.now = now,
            Message::Try => self.try_it(desk),
            Message::Shows => self.is_hidden = !self.is_hidden,

            Message::Around(news) => {
                let is_battery = matches!(news, News::Battery(_));

                self.around.take(news, &desk.post());

                if is_battery {
                    let on_battery = self.around.is_on_battery();

                    self.way.finger.is_wanted(&self.rest, on_battery);
                    self.way.security_key.is_rested_by(&self.rest, on_battery);
                }
            }

            Message::Hands(told) => self.keys.hears(told),
            Message::TurnsTheKeys => self.keys.shows(!self.keys.is_shown()),

            Message::Stroked(stroke) => {
                for event in self.keys.types(stroke) {
                    desk.strikes(event);
                }
            }

            Message::Layout(news) => {
                if matches!(news, LayoutNews::Chosen(_)) {
                    desk.leave_the_leaf();
                }

                self.layouts.take(news);
            }

            Message::Clear => {
                let leaves_the_pin = self.asks_the_pin && self.typed.is_empty();

                self.asks_for_the_pin(self.asks_the_pin && !leaves_the_pin);
            }

            Message::CapsLock(is_on) => self.has_caps_lock = is_on,
            Message::Finger(touched) => self.finger = touched,
            Message::SecurityKey(stands) => self.hears_of_the_key(stands),
            Message::UsesTheKey => self.asks_for_the_pin(true),
            Message::UsesThePassword => self.asks_for_the_pin(false),
            Message::TryPin => self.try_the_pin(),
            Message::Switching(stands) => self.switching = stands,

            Message::SwitchPerson => {
                if !self.way.is_being_checked.load(Ordering::Acquire) {
                    self.typed.clear();
                    self.is_hidden = true;
                    self.answer = Answer::Awaited;
                    self.way.switching.another_is_wanted(Instant::now());
                }
            }

            Message::Typed(typed) => {
                self.typed = typed;
                self.way.switching.someone_is_here();

                if self.answer != Answer::Checked {
                    self.answer = Answer::Awaited;
                }
            }

            Message::Tried(answer) => self.answer = answer,
        }
    }
}

fn way_to(name: &str, means: Message) -> Element<Message> {
    Greeting::Way(name.to_owned(), means).into()
}

fn word_of(icon: Icon, told: ToldOfAReader) -> Word {
    Word {
        icon: Some(icon),
        text: told.text,
        tone: match told.mood {
            Mood::Offers => Tone::Faint,
            Mood::Plain => Tone::Plain,
            Mood::Warns => Tone::Warning,
            Mood::Fails => Tone::Danger,
        },
    }
}

fn main() -> ExitCode {
    if let Some(made) = vde_picture::makes_pictures(&vde_toolkit::render::Pages) {
        return made;
    }

    vde_toolkit::config::speak();
    vde_core::outcome("vde-lock", done())
}

fn done() -> Result<()> {
    if let Err(errno) = set_dumpable_behavior(DumpableBehavior::NotDumpable) {
        eprintln!("vde-lock: other programs may look into it: {errno}");
    }

    let (checker, person) = match who_can_unlock() {
        Ok(found) => found,

        Err(error @ Error::Password(vde_password::Error::DirectorySilent { .. })) => {
            return Err(error);
        }

        Err(error) => return says_why_not(&error),
    };
    let mut gate = Gate::kept()?;
    let sleeps: Arc<Mutex<Option<Held>>> = Arc::default();
    let door = Door {
        keyholes: Keyholes::of_the_machine(),
        keys: SecurityKeys::of_the_system(),
        person: person.clone(),
        counts: state_file("vde/security-key-counts"),
    };
    let security_key = Arc::new(SecurityKeyWay::new(Some(door)).heeds_who_is_there());

    let (latch, held) = (gate.latch(), Arc::clone(&sleeps));
    let is_locked = Arc::new(AtomicBool::new(false));
    let is_covered = Arc::clone(&is_locked);
    let finger = Arc::new(Finger::new(Some(Fprint::of_the_system())).heeds_who_is_there());
    let switching = Arc::new(Switching::new(
        SigningIn::of_the_system(),
        Arc::clone(&finger),
        Arc::clone(&security_key),
    ));
    let heeds = Arc::clone(&switching);
    let key_of_the_sleeper = Arc::clone(&security_key);

    Guard::watched(move |guarded| {
        match guarded {
            Guarded::IsToLock => latch.locks(),

            Guarded::FallsAsleep(sleep) => {
                key_of_the_sleeper.sleeps(true);

                let mut held = held.lock();

                if !is_covered.load(Ordering::Acquire) {
                    *held = Some(sleep);
                }

                drop(held);

                latch.locks();
            }

            Guarded::Wakes => key_of_the_sleeper.sleeps(false),
            Guarded::IsInFront(is_in_front) => heeds.is_in_front(is_in_front),
        }

        true
    });

    loop {
        for gated in gate.wait()? {
            match gated {
                Gated::IsLocked => open_the_lock(
                    checker.clone(),
                    person.clone(),
                    gate.latch(),
                    &is_locked,
                    &finger,
                    &security_key,
                    &switching,
                ),

                Gated::AnotherIsWanted => switching.another_is_wanted(Instant::now()),

                Gated::IsCovered => {
                    switching.is_covered(Instant::now());
                    finger.is_covered();
                    security_key.is_covered();
                    is_locked.store(true, Ordering::Release);
                    sleeps.lock().take();
                    thread::spawn(keyring::is_told_of_the_lock);
                    Guard::is_locked(true);
                }
            }
        }
    }
}

fn says_why_not(why: &Error) -> Result<()> {
    eprintln!("vde-lock: the session cannot be locked: {why}");

    let mut gate = Gate::unable()?;

    let latch = gate.latch();
    let (again, is_wanted) = mpsc::channel();
    let notice = notice::of(why);

    thread::spawn(move || notice::is_left(&notice, &is_wanted));

    Guard::watched(move |guarded| {
        if !matches!(guarded, Guarded::Wakes | Guarded::IsInFront(_)) {
            latch.locks();
        }

        true
    });

    loop {
        let _ = again.send(());

        gate.wait()?;
    }
}

fn who_can_unlock() -> Result<(Checker, Person)> {
    let checker = Checker::found()?;
    let person = People::who_runs_this()?;
    let is_listed_here = People::here()?.named(&person.name).is_some();
    let checked_at_login = env::var(CHECKED_AT_LOGIN).ok();

    let person = checkable(person, is_listed_here, checked_at_login.as_deref())?;

    match checker.standing_of(&person.name)? {
        Standing::Open | Standing::MustChangeThePassword => Ok((checker, person)),

        Standing::HasExpired => Err(Error::HasExpired { name: person.name }),

        Standing::Unknown { said } => Err(Error::NotKnown {
            name: person.name,
            said,
        }),
    }
}

fn checkable(
    person: Person,
    is_listed_here: bool,
    checked_at_login: Option<&str>,
) -> Result<Person> {
    let is_known_to_work = is_listed_here
        || person.has_a_home_of_homed()
        || checked_at_login == Some(person.name.as_str());

    if person.is_checkable && is_known_to_work {
        Ok(person)
    } else {
        Err(Error::NoPasswordToCheck { name: person.name })
    }
}

fn open_the_lock(
    checker: Checker,
    person: Person,
    latch: Latch,
    is_locked: &Arc<AtomicBool>,
    finger: &Arc<Finger>,
    security_key: &Arc<SecurityKeyWay>,
    switching: &Arc<Switching>,
) {
    let is_locked = Arc::clone(is_locked);
    let way = Way {
        checker,
        person,
        unlocks: Arc::new(move || latch.unlocks()),
        opens_the_keyring: keyring::opens_with,
        is_open: Arc::default(),
        is_being_checked: Arc::default(),
        wrong: Arc::default(),
        finger: Arc::clone(finger),
        security_key: Arc::clone(security_key),
        switching: Arc::clone(switching),
    };

    let turn = opens_by_finger(&way, keyring::is_told_of_the_opening);
    let turn_of_the_key = opens_by_security_key(&way, keyring::is_told_of_the_opening);
    let switch = opens_once_signed_in(&way, keyring::opens_with_the_key_handed_over);

    thread::spawn(move || {
        let is_open = Arc::clone(&way.is_open);
        let each = way.clone();

        let shown =
            vde_toolkit::run_on_each_named_screen(move |screen| Lock::new(each.clone(), screen))
                .map_err(Error::from)
                .and_then(|()| {
                    is_open
                        .load(Ordering::Acquire)
                        .then_some(())
                        .ok_or(Error::Closed)
                });

        way.finger.ends(turn);
        way.security_key.ends(turn_of_the_key);
        way.switching.ends(switch);

        if let Err(error) = shown {
            let _ = vde_core::outcome("vde-lock", Err(error));

            process::exit(1);
        }

        is_locked.store(false, Ordering::Release);
        Guard::is_locked(false);
    });
}

fn opens_by_finger(way: &Way, tells_the_keyring: fn()) -> u64 {
    let opened = way.clone();

    way.finger.begins(move || {
        if !opened.switching.keeps_the_readers_away() && opened.opens() {
            tells_the_keyring();
        }
    })
}

fn opens_by_security_key(way: &Way, tells_the_keyring: fn()) -> u64 {
    let opened = way.clone();

    way.security_key.begins(move || {
        if !opened.switching.keeps_the_readers_away() && opened.opens() {
            tells_the_keyring();
        }
    })
}

fn opens_once_signed_in(way: &Way, opens_the_keyring: fn()) -> u64 {
    let opened = way.clone();

    way.switching.begins(move || {
        opened.switching.is_signed_in_anew();

        if opened.opens() {
            opens_the_keyring();
        }
    })
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        os::unix::fs::PermissionsExt,
        path::{Path, PathBuf},
        process,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc::{Receiver, channel},
        },
        thread,
        time::{Duration, Instant},
    };

    use rustix::process::getuid;
    use vde_config::Rest;
    use vde_core::Secret;
    use vde_greet::{NotShown, ToASession};
    use vde_password::{Checker, People, SecurityKey, SecurityKeys};
    use vde_status::{
        Enrolling, KeyRack, KeyStands, Proves, Scan, SigningIn, Slip, SoftKey,
        SoftKeyAsked as Asked, SoftKeyMake, StandIn, Touched,
    };
    use vde_toolkit::{App, Desk};

    use super::{
        Answer, Door, Finger, Lock, Message, SecurityKeyWay, Stands, Switching, Way, checkable,
        opens_by_finger, opens_by_security_key,
    };
    use crate::{error::Error, switching::tests::Manager, words};

    const SOON: Duration = Duration::from_secs(20);

    struct Fingered {
        fprintd: StandIn,
        way: Way,
        lock: Lock,
        opened: Arc<AtomicBool>,
        heard: Receiver<Touched>,
        turn: u64,
        folder: PathBuf,
    }

    impl Fingered {
        fn locked(name: &str) -> Self {
            let fprintd = StandIn::new(name);
            let (mut way, opened, folder) = test_way(name, r#"[ "$(tr -d '\0')" = "open" ]"#);

            way.finger = Arc::new(Finger::new(Some(fprintd.door())));

            let (tells, heard) = channel();

            let turn = opens_by_finger(&way, || {});

            way.finger
                .shows_on(move |touched| tells.send(touched).is_ok());
            way.finger.is_wanted(&Rest::default(), false);

            Self {
                fprintd,
                lock: Lock::new(way.clone(), None),
                way,
                opened,
                heard,
                turn,
                folder,
            }
        }

        fn covered(name: &str) -> Self {
            let mut fingered = Self::locked(name);

            fingered.way.finger.is_covered();
            fingered.sees(Touched::Listening(Scan::Press));
            fingered
        }

        fn sees(&mut self, wanted: Touched) {
            loop {
                let touched = self.heard.recv_timeout(SOON).unwrap();

                self.lock
                    .update(Message::Finger(touched), &mut Desk::default());

                if touched == wanted {
                    return;
                }
            }
        }

        fn told(&self) -> String {
            self.lock.word().map(|word| word.text).unwrap_or_default()
        }

        fn is_open(&self) -> bool {
            self.opened.load(Ordering::Acquire)
        }
    }

    impl Drop for Fingered {
        fn drop(&mut self) {
            self.way.finger.ends(self.turn);

            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    fn test_way(name: &str, script: &str) -> (Way, Arc<AtomicBool>, PathBuf) {
        let folder = std::env::temp_dir().join(format!("vde-lock-app-{name}-{}", process::id()));
        let program = folder.join("checker");

        fs::create_dir_all(&folder).unwrap();
        fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();

        let unlocked = Arc::new(AtomicBool::new(false));
        let opens = Arc::clone(&unlocked);
        let way = Way {
            checker: Checker::with(program),
            person: People::read("someone:x:1000:1000:Some One:/home/someone:/bin/sh")
                .who_may_log_in()
                .next()
                .unwrap()
                .clone(),
            unlocks: Arc::new(move || opens.store(true, Ordering::Release)),
            opens_the_keyring: |_| {},
            is_open: Arc::default(),
            is_being_checked: Arc::default(),
            wrong: Arc::default(),
            finger: Arc::new(Finger::new(None)),
            security_key: Arc::new(SecurityKeyWay::new(None)),
            switching: Arc::new(Switching::new(
                SigningIn::at(Path::new("/nowhere/session"), 0),
                Arc::new(Finger::new(None)),
                Arc::new(SecurityKeyWay::new(None)),
            )),
        };

        (way, unlocked, folder)
    }

    #[test]
    fn nothing_opens_the_lock_while_the_login_screen_is_being_brought_and_a_refusal_is_said() {
        let manager = Manager::new("asking");
        let (mut way, unlocked, folder) = test_way("asking", r#"[ "$(tr -d '\0')" = "open" ]"#);
        let mut desk = Desk::default();

        way.switching = Arc::new(manager.switching());

        let turn = way.switching.begins(|| {});
        let _waits = manager.waits_for_the_lock();
        let (tells, told) = channel();

        way.switching
            .shows_on(move |stands| tells.send(stands).is_ok());

        let mut lock = Lock::new(way.clone(), None);
        let hears = |lock: &mut Lock, is_so: fn(Stands) -> bool| {
            let mut desk = Desk::default();

            loop {
                let stands = told.recv_timeout(SOON).unwrap();

                lock.update(Message::Switching(stands), &mut desk);

                if is_so(stands) {
                    return;
                }
            }
        };

        way.switching.is_covered(Instant::now());
        lock.update(Message::SwitchPerson, &mut desk);

        let mut asks = manager.is_asked_for_the_screen();

        hears(&mut lock, |stands| stands.is_asking);

        assert_eq!(lock.word().unwrap().text, words::a_moment());

        lock.update(Message::Typed(Secret::of("open")), &mut desk);
        lock.update(Message::Try, &mut desk);
        thread::sleep(Duration::from_millis(300));

        assert!(!unlocked.load(Ordering::Acquire));

        asks.say(&ToASession::NotShown(NotShown::NoFreeConsole))
            .unwrap();
        hears(&mut lock, |stands| !stands.is_asking);
        lock.answer = Answer::Awaited;

        assert_eq!(lock.word().unwrap().text, words::nobody_else_can_sign_in());

        lock.update(Message::Typed(Secret::of("open")), &mut desk);
        lock.update(Message::Try, &mut desk);

        for _ in 0..200 {
            if unlocked.load(Ordering::Acquire) {
                break;
            }

            thread::sleep(Duration::from_millis(25));
        }

        assert!(unlocked.load(Ordering::Acquire));

        way.switching.ends(turn);

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn the_reader_is_let_go_of_while_the_session_is_not_in_front() {
        let mut fingered = Fingered::covered("lock-behind");

        fingered.way.finger.is_kept_away(true);
        fingered.sees(Touched::Silent);
        fingered.fprintd.waits_for("Release", 1);

        assert!(!fingered.fprintd.is_claimed());
        assert!(!fingered.is_open());

        fingered.way.finger.is_kept_away(false);
        fingered.sees(Touched::Listening(Scan::Press));
        fingered.fprintd.touches("verify-match");
        fingered.sees(Touched::Matched);

        assert!(fingered.is_open());
    }

    #[test]
    fn who_could_never_be_let_back_in_is_never_locked_out() {
        let person = |kept: &str, number: u32| {
            People::read(&format!("carl:{kept}:{number}:1000::/home/carl:/bin/sh"))
                .named("carl")
                .unwrap()
                .clone()
        };
        let locks = |person, is_listed_here, checked_at_login| match checkable(
            person,
            is_listed_here,
            checked_at_login,
        ) {
            Ok(_) => true,
            Err(Error::NoPasswordToCheck { .. }) => false,
            Err(other) => panic!("{other}"),
        };

        assert!(locks(person("x", 1000), true, None));
        assert!(locks(person("x", 60_100), false, None));
        assert!(locks(person("x", 100_000), false, Some("carl")));
        assert!(locks(
            person("$y$j9T$salt$hash", 100_000),
            false,
            Some("carl")
        ));
        assert!(!locks(person("x", 100_000), false, None));
        assert!(!locks(person("x", 100_000), false, Some("dora")));

        for kept in ["*", "!*", "", "*NP*"] {
            for number in [60_100, 100_000] {
                assert!(!locks(person(kept, number), false, Some("carl")), "{kept}");
            }
        }
    }

    #[test]
    fn debug_of_a_lock_message_says_nothing_of_the_password() {
        let message = Message::Typed(Secret::of("hunter2"));
        let shown = format!("{message:?}");

        assert!(!shown.contains("hunter2"));
        assert!(!shown.contains('7'));
    }

    #[test]
    fn after_a_wrong_password_it_still_says_that_caps_lock_is_on() {
        let (way, _, folder) = test_way("caps", "exit 1");
        let mut lock = Lock::new(way, None);

        lock.answer = Answer::Wrong;

        assert!(lock.below_the_field().is_none());

        lock.has_caps_lock = true;

        assert_eq!(
            lock.below_the_field().unwrap().text,
            vde_words::common::caps_lock_is_on()
        );

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_lock_drops_its_password_on_right_wrong_clear_and_locking_anew() {
        let (way, unlocked, folder) = test_way("paths", r#"[ "$(tr -d '\0')" = "open" ]"#);
        let mut lock = Lock::new(way.clone(), None);
        let mut desk = Desk::default();

        lock.update(Message::Typed(Secret::of("cleared")), &mut desk);
        lock.update(Message::Clear, &mut desk);

        assert!(lock.typed.is_empty());

        lock.update(Message::Typed(Secret::of("wrong")), &mut desk);
        lock.update(Message::Try, &mut desk);

        assert!(lock.typed.is_empty());

        for _ in 0..40 {
            if !way.is_being_checked.load(Ordering::Acquire) {
                break;
            }

            thread::sleep(Duration::from_millis(25));
        }

        assert!(!unlocked.load(Ordering::Acquire));

        lock.update(Message::Typed(Secret::of("open")), &mut desk);
        lock.update(Message::Try, &mut desk);

        assert!(lock.typed.is_empty());

        for _ in 0..40 {
            if unlocked.load(Ordering::Acquire) {
                break;
            }

            thread::sleep(Duration::from_millis(25));
        }

        assert!(unlocked.load(Ordering::Acquire));

        let anew = Lock::new(way, None);

        assert!(anew.typed.is_empty());

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn an_enrolled_finger_opens_the_lock_once_it_covers_and_not_before() {
        let mut fingered = Fingered::locked("lock-match");

        thread::sleep(Duration::from_millis(300));

        assert!(fingered.fprintd.calls().is_empty());
        assert_eq!(fingered.told(), "");

        fingered.way.finger.is_covered();
        fingered.sees(Touched::Listening(Scan::Press));

        assert_eq!(
            fingered.told(),
            Touched::Listening(Scan::Press).told().unwrap().text
        );
        assert!(!fingered.is_open());

        fingered.fprintd.touches("verify-match");
        fingered.sees(Touched::Matched);

        assert!(fingered.is_open());
        assert_eq!(fingered.told(), "");
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn wrong_fingers_and_slips_are_told_and_never_open_the_lock() {
        let mut fingered = Fingered::covered("lock-wrong");

        fingered.fprintd.touches("verify-swipe-too-short");
        fingered.sees(Touched::Slipped(Slip::TooShort));

        assert_eq!(
            fingered.told(),
            Touched::Slipped(Slip::TooShort).told().unwrap().text
        );

        for tried in 1..=4 {
            fingered.fprintd.touches("verify-no-match");
            fingered.fprintd.waits_for("VerifyStart(any)", tried + 1);
        }

        fingered.sees(Touched::NotThatOne);

        assert_eq!(fingered.told(), Touched::NotThatOne.told().unwrap().text);

        fingered.fprintd.touches("verify-no-match");
        fingered.sees(Touched::GivenUp);

        assert_eq!(fingered.told(), Touched::GivenUp.told().unwrap().text);
        assert!(!fingered.is_open());
        assert!(!fingered.fprintd.is_claimed());
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn a_reader_that_goes_a_daemon_that_dies_or_a_stranger_never_open_the_lock() {
        let mut fingered = Fingered::covered("lock-gone");

        fingered.fprintd.stranger_says("verify-match");
        thread::sleep(Duration::from_millis(300));

        assert!(!fingered.is_open());

        fingered.fprintd.dies();
        fingered.sees(Touched::Silent);

        assert!(!fingered.is_open());

        fingered.fprintd.comes_back();
        fingered.sees(Touched::Listening(Scan::Press));
        fingered.fprintd.unplugs();
        fingered.sees(Touched::Silent);

        assert_eq!(fingered.told(), "");
        assert!(!fingered.is_open());
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn the_reader_is_taken_again_after_sleep() {
        let mut fingered = Fingered::covered("lock-sleep");

        fingered.fprintd.falls_asleep(true);
        fingered.sees(Touched::Silent);

        assert!(!fingered.fprintd.is_claimed());

        fingered.fprintd.falls_asleep(false);
        fingered.sees(Touched::Listening(Scan::Press));
        fingered.fprintd.touches("verify-match");
        fingered.sees(Touched::Matched);

        assert!(fingered.is_open());
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn the_password_works_while_a_finger_is_waited_for() {
        let mut fingered = Fingered::covered("lock-password");
        let mut desk = Desk::default();

        fingered
            .lock
            .update(Message::Typed(Secret::of("open")), &mut desk);
        fingered.lock.update(Message::Try, &mut desk);

        for _ in 0..200 {
            if fingered.is_open() {
                break;
            }

            thread::sleep(Duration::from_millis(25));
        }

        assert!(fingered.is_open());

        fingered.way.finger.ends(fingered.turn);
        fingered.fprintd.waits_for("Release", 1);
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn switched_off_in_the_settings_the_reader_is_not_asked_or_given_back() {
        let mut fingered = Fingered::covered("lock-off");
        let off = Rest {
            finger_opens: false,
            ..Rest::default()
        };

        fingered.way.finger.is_wanted(&off, false);
        fingered.sees(Touched::Silent);
        fingered.fprintd.waits_for("Release", 1);

        assert_eq!(fingered.told(), "");
        assert!(!fingered.is_open());
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn switching_the_finger_off_and_on_does_not_start_the_count_of_wrong_ones_over() {
        let mut fingered = Fingered::covered("lock-off-and-on");
        let off = Rest {
            finger_opens: false,
            ..Rest::default()
        };

        for tried in 1..=4 {
            fingered.fprintd.touches("verify-no-match");
            fingered.fprintd.waits_for("VerifyStart(any)", tried + 1);
        }

        fingered.sees(Touched::NotThatOne);
        fingered.way.finger.is_wanted(&off, false);
        fingered.sees(Touched::Silent);
        fingered.way.finger.is_wanted(&Rest::default(), false);
        fingered.sees(Touched::Listening(Scan::Press));
        fingered.fprintd.touches("verify-no-match");
        fingered.sees(Touched::GivenUp);

        assert!(!fingered.is_open());
    }

    #[test]
    #[ignore = "needs dbus-daemon"]
    fn a_lock_that_ends_late_leaves_the_one_that_came_after_it_its_reader() {
        let mut fingered = Fingered::covered("lock-after-lock");

        let first = fingered.turn;

        let (way, opened, folder) = test_way("lock-after-lock-second", "false");
        let way = Way {
            finger: Arc::clone(&fingered.way.finger),
            ..way
        };

        fingered.turn = opens_by_finger(&way, || {});
        fingered.way.finger.is_covered();
        fingered.way.finger.ends(first);
        fingered.fprintd.waits_for("VerifyStart(any)", 2);
        fingered.fprintd.touches("verify-match");

        for _ in 0..200 {
            if opened.load(Ordering::Acquire) {
                break;
            }

            thread::sleep(Duration::from_millis(25));
        }

        assert!(opened.load(Ordering::Acquire));
        assert!(!fingered.is_open());

        fs::remove_dir_all(folder).unwrap();
    }

    struct Keyed {
        rack: KeyRack,
        soft: SoftKey,
        way: Way,
        lock: Lock,
        opened: Arc<AtomicBool>,
        heard: Receiver<KeyStands>,
        turn: u64,
        folder: PathBuf,
    }

    impl Keyed {
        fn locked(name: &str, pin: Option<&'static str>) -> Self {
            let (mut way, opened, folder) = test_way(name, r#"[ "$(tr -d '\0')" = "open" ]"#);
            let soft = SoftKey::new(SoftKeyMake {
                pin,
                ..SoftKeyMake::default()
            });
            let rack = KeyRack::default();

            let door = Door {
                keyholes: rack.keyholes(),
                keys: SecurityKeys::kept_in(folder.join("security-keys"), getuid().as_raw()),
                person: way.person.clone(),
                counts: Some(folder.join("counts")),
            };

            door.keys
                .add(&way.person, enrolled(&rack, &soft, pin), None)
                .unwrap();
            way.security_key = Arc::new(SecurityKeyWay::new(Some(door)));

            let (tells, heard) = channel();

            let turn = opens_by_security_key(&way, || {});

            way.security_key
                .shows_on(move |stands| tells.send(stands).is_ok());

            Self {
                rack,
                soft,
                lock: Lock::new(way.clone(), None),
                way,
                opened,
                heard,
                turn,
                folder,
            }
        }

        fn covered(name: &str, pin: Option<&'static str>) -> Self {
            let keyed = Self::locked(name, pin);

            keyed.rack.plugs_in("Soft Key", &keyed.soft);
            keyed.way.security_key.is_covered();
            keyed
        }

        fn says(&mut self, message: Message) {
            self.lock.update(message, &mut Desk::default());
        }

        fn is_asked_for_a_touch(&self) {
            self.soft.waits_to_be_asked(
                Asked::ToAssert {
                    is_to_be_touched: true,
                },
                1,
            );
        }

        fn sees(&mut self, wanted: KeyStands) {
            loop {
                let stands = self.heard.recv_timeout(SOON).unwrap();

                self.says(Message::SecurityKey(stands));

                if stands == wanted {
                    return;
                }
            }
        }

        fn told(&self) -> String {
            self.lock.word().map(|word| word.text).unwrap_or_default()
        }

        fn is_open(&self) -> bool {
            self.opened.load(Ordering::Acquire)
        }

        fn waits_to_open(&self) {
            for _ in 0..800 {
                if self.is_open() {
                    return;
                }

                thread::sleep(Duration::from_millis(25));
            }

            panic!("the lock stayed shut");
        }

        fn types_and_enters(&mut self, typed: &str, entered: Message) {
            self.says(Message::Typed(Secret::of(typed)));
            self.says(entered);
        }
    }

    impl Drop for Keyed {
        fn drop(&mut self) {
            self.way.security_key.ends(self.turn);

            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    fn enrolled(rack: &KeyRack, soft: &SoftKey, pin: Option<&str>) -> SecurityKey {
        let (tells, heard) = channel();

        rack.plugs_in("Soft Key", soft);
        soft.is_touched();

        let enrolment = rack
            .keyholes()
            .enrols("someone".to_owned(), Vec::new(), move |enrolling| {
                let _ = tells.send(enrolling);
            })
            .unwrap();

        loop {
            match heard.recv_timeout(SOON).unwrap() {
                Enrolling::WantsPin { .. } => enrolment.tries_pin(Secret::of(pin.unwrap())),

                Enrolling::Made { key, .. } => {
                    rack.pulls_out("Soft Key");
                    return key;
                }

                _ => {}
            }
        }
    }

    #[test]
    fn a_touched_security_key_opens_the_lock_once_it_covers_and_not_before() {
        static TOLD: AtomicBool = AtomicBool::new(false);

        let mut keyed = Keyed::locked("key-touch", None);

        keyed.turn = opens_by_security_key(&keyed.way, || TOLD.store(true, Ordering::Release));

        let (tells, heard) = channel();

        keyed
            .way
            .security_key
            .shows_on(move |stands| tells.send(stands).is_ok());
        keyed.heard = heard;

        let looked = keyed.rack.looks();

        keyed.rack.plugs_in("Soft Key", &keyed.soft);
        thread::sleep(Duration::from_millis(100));

        assert_eq!(keyed.rack.looks(), looked);

        keyed.way.security_key.is_covered();
        keyed.sees(KeyStands::Awaits(Proves::Touch));

        assert!(keyed.lock.of_the_key().is_some());
        assert_eq!(keyed.told(), "");

        keyed.soft.is_touched();
        keyed.waits_to_open();

        for _ in 0..200 {
            if keyed.folder.join("counts").exists() && TOLD.load(Ordering::Acquire) {
                break;
            }

            thread::sleep(Duration::from_millis(25));
        }

        assert!(TOLD.load(Ordering::Acquire));
        assert!(
            fs::read_to_string(keyed.folder.join("counts"))
                .unwrap()
                .ends_with(" 1\n")
        );
    }

    #[test]
    fn a_pin_goes_to_the_key_only_once_the_person_chose_it_and_a_password_never_does() {
        let mut keyed = Keyed::covered("key-pin", Some("2468"));

        keyed.sees(KeyStands::WantsPin);

        keyed.says(Message::Typed(Secret::of("half a password")));
        keyed.says(Message::TryPin);
        keyed.says(Message::UsesTheKey);

        assert!(keyed.lock.typed.is_empty());
        assert_eq!(keyed.soft.tries_left(), 8);

        keyed.soft.is_touched();
        keyed.types_and_enters("2468", Message::TryPin);

        assert!(keyed.lock.typed.is_empty());

        keyed.waits_to_open();
    }

    #[test]
    fn a_wrong_pin_tells_the_tries_left_and_the_password_still_opens() {
        let mut keyed = Keyed::covered("key-wrong-pin", Some("2468"));

        keyed.sees(KeyStands::WantsPin);
        keyed.says(Message::UsesTheKey);
        keyed.types_and_enters("12", Message::TryPin);

        assert_eq!(keyed.lock.typed.reveal(), "12");

        keyed.types_and_enters("1111", Message::TryPin);
        keyed.sees(KeyStands::WrongPin { left: 7 });

        assert_eq!(
            keyed.told(),
            KeyStands::WrongPin { left: 7 }
                .below_its_pin()
                .unwrap()
                .text
        );

        keyed.says(Message::Typed(Secret::of("99")));
        keyed.says(Message::UsesThePassword);

        assert!(keyed.lock.typed.is_empty());

        keyed.types_and_enters("open", Message::Try);
        keyed.waits_to_open();

        assert_eq!(keyed.soft.tries_left(), 7);
    }

    #[test]
    fn a_key_pulled_out_while_its_pin_is_typed_gives_the_field_back_empty() {
        let mut keyed = Keyed::covered("key-pulled", Some("2468"));

        keyed.sees(KeyStands::WantsPin);
        keyed.says(Message::UsesTheKey);
        keyed.says(Message::Typed(Secret::of("246")));
        keyed.rack.pulls_out("Soft Key");
        keyed.sees(KeyStands::Silent);

        assert!(!keyed.lock.asks_the_pin);
        assert!(keyed.lock.typed.is_empty());
        assert!(keyed.lock.of_the_key().is_none());
        assert!(!keyed.is_open());
    }

    #[test]
    fn a_key_that_counts_less_than_it_did_before_opens_nothing() {
        let keyed = Keyed::locked("key-copy", None);
        let kept = fs::read_to_string(keyed.folder.join("security-keys/1000")).unwrap();
        let credential = kept.lines().nth(1).unwrap().split(' ').nth(1).unwrap();

        fs::write(keyed.folder.join("counts"), format!("{credential} 500\n")).unwrap();

        let mut keyed = keyed;

        keyed.soft.is_touched_whenever_asked();
        keyed.rack.plugs_in("Soft Key", &keyed.soft);
        keyed.way.security_key.is_covered();
        keyed.sees(KeyStands::MayBeACopy);

        assert!(!keyed.is_open());
        assert!(keyed.lock.of_the_key().is_some());
    }

    #[test]
    fn the_password_opens_while_a_key_waits_and_the_key_is_told_to_stop() {
        let mut keyed = Keyed::covered("key-password", None);

        keyed.sees(KeyStands::Awaits(Proves::Touch));
        keyed.is_asked_for_a_touch();
        keyed.types_and_enters("open", Message::Try);
        keyed.waits_to_open();

        keyed.way.security_key.ends(keyed.turn);
        keyed.soft.waits_to_be_asked(Asked::ToStop, 1);
    }

    #[test]
    fn a_machine_that_falls_asleep_calls_the_key_off_and_asks_it_again_on_waking() {
        let mut keyed = Keyed::covered("key-sleep", None);

        keyed.sees(KeyStands::Awaits(Proves::Touch));
        keyed.is_asked_for_a_touch();
        keyed.way.security_key.sleeps(true);
        keyed.sees(KeyStands::Silent);
        keyed.soft.waits_to_be_asked(Asked::ToStop, 1);
        keyed.way.security_key.sleeps(false);
        keyed.sees(KeyStands::Awaits(Proves::Touch));
        keyed.soft.is_touched();
        keyed.waits_to_open();
    }

    #[test]
    fn a_lock_behind_the_session_of_another_calls_the_key_off_until_it_is_in_front_and_awake() {
        let mut keyed = Keyed::covered("key-behind", None);

        keyed.sees(KeyStands::Awaits(Proves::Touch));
        keyed.is_asked_for_a_touch();
        keyed.way.security_key.is_kept_away(true);
        keyed.sees(KeyStands::Silent);
        keyed.soft.waits_to_be_asked(Asked::ToStop, 1);
        keyed.way.security_key.sleeps(true);
        keyed.way.security_key.sleeps(false);
        keyed.soft.waits_to_be_asked(Asked::ToStop, 1);
        keyed.way.security_key.is_kept_away(false);
        keyed.sees(KeyStands::Awaits(Proves::Touch));
        keyed.soft.is_touched();
        keyed.waits_to_open();
    }

    #[test]
    fn a_pin_key_beside_a_touch_key_offers_both_and_drops_the_pin_field_if_pulled_out() {
        let mut keyed = Keyed::locked("key-both", None);
        let pin = SoftKey::new(SoftKeyMake {
            pin: Some("2468"),
            ..SoftKeyMake::default()
        });
        let door = Door {
            keyholes: keyed.rack.keyholes(),
            keys: SecurityKeys::kept_in(keyed.folder.join("security-keys"), getuid().as_raw()),
            person: keyed.way.person.clone(),
            counts: Some(keyed.folder.join("counts")),
        };

        door.keys
            .add(
                &keyed.way.person,
                enrolled(&keyed.rack, &pin, Some("2468")),
                None,
            )
            .unwrap();
        keyed.rack.plugs_in("Soft Key", &keyed.soft);
        keyed.rack.plugs_in("Pin Key", &pin);
        keyed.way.security_key.is_covered();
        keyed.sees(KeyStands::AwaitsOrWantsPin(Proves::Touch));

        assert!(keyed.lock.of_the_key().is_some());
        assert!(keyed.lock.offers_the_key().is_some());

        keyed.says(Message::UsesTheKey);
        keyed.says(Message::Typed(Secret::of("246")));
        keyed.rack.pulls_out("Pin Key");
        keyed.sees(KeyStands::Awaits(Proves::Touch));

        assert!(!keyed.lock.asks_the_pin);
        assert!(keyed.lock.typed.is_empty());
        assert!(keyed.lock.of_the_key().is_some());
        assert!(keyed.lock.offers_the_key().is_none());

        keyed.rack.plugs_in("Pin Key", &pin);
        keyed.sees(KeyStands::AwaitsOrWantsPin(Proves::Touch));
        keyed.is_asked_for_a_touch();
        keyed.says(Message::UsesTheKey);
        pin.is_touched();
        keyed.types_and_enters("2468", Message::TryPin);
        keyed.waits_to_open();
        keyed.soft.waits_to_be_asked(Asked::ToStop, 1);
    }

    #[test]
    fn finger_and_security_key_follow_battery_and_power_screen_timeout() {
        use vde_status::{Battery, Power};
        use vde_toolkit::config::Settings;

        use crate::around::News;

        let mut settings = Settings::default();

        settings.rest.darkens_after = 0;
        settings.rest.darkens_after_on_battery = Some(2);

        let (way, _opened, folder) = test_way("reader-battery", "exit 1");
        let mut lock = Lock::new(way.clone(), None);
        let mut desk = Desk::default();

        lock.settled(&settings, &mut desk);

        assert_eq!(way.finger.rests_after(), None);
        assert_eq!(way.security_key.rests_after(), None);

        lock.update(
            Message::Around(News::Battery(Some(Battery {
                share: 0.5,
                power: Power::Drains,
                lasts: None,
            }))),
            &mut desk,
        );

        assert_eq!(way.finger.rests_after(), Some(Duration::from_secs(60)));
        assert_eq!(
            way.security_key.rests_after(),
            Some(Duration::from_secs(60))
        );

        lock.update(
            Message::Around(News::Battery(Some(Battery {
                share: 0.5,
                power: Power::Fills,
                lasts: None,
            }))),
            &mut desk,
        );

        assert_eq!(way.finger.rests_after(), None);
        assert_eq!(way.security_key.rests_after(), None);

        let _ = fs::remove_dir_all(folder);
    }
}
