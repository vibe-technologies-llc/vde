use std::{
    collections::HashMap,
    process,
    rc::Rc,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use jiff::ZonedDateTime;
use parking_lot::Mutex;
use vde_core::{Chord, Key, Modifiers, Picture, Rgb, Secret};
use vde_dates::Dates;
use vde_greet::{Desktop, Guest, Refusal, Welcome, WithoutAPassword};
use vde_keys::Inside;
use vde_password::is_a_name;
use vde_programs::Dress;
use vde_scenery::Scenery;
use vde_status::{
    Battery, BesideThePassword, Clock, KeyStands, Leaving, Mood, Power, ToldOfAReader, Touched,
};
use vde_toolkit::{
    App, Command, Crew, Desk, Element, Face, Greeting, Guest as Shown, Hangs, Heeded, Hung, Input,
    Leaf, Offered, PasswordPill, Place, Seat, SecretTyping, Square, Stroke, Tag, Text, Tone, Tried,
    Word,
    config::{Console, Layout, Settings},
    theme::Appearance,
    wayland::ForTheHands,
    widgets::{Icon, Measure, Rect, Size, Sketch},
};
use vde_words::common;

use crate::{
    looks::Looks,
    reading::Unread,
    talk::{Attempt, KeyAnswer, Talk, Told},
    ways_in::WaysIn,
    words,
};

const DESKTOPS: &str = "desktops";
const KEYBOARD: &str = "keyboard";
const POWER: &str = "power";
const GOES_WITHIN: Duration = Duration::from_millis(240);
const WIDEST_SAID: f32 = 560.0;

#[derive(Clone, Default)]
pub struct Teller {
    crew: Crew<Message>,
    told: Arc<Mutex<Vec<Message>>>,
}

#[derive(Clone)]
pub struct Host {
    pub teller: Teller,
    pub talk: Talk,
    pub ways: WaysIn,
    pub wears: Arc<dyn Fn(&str) + Send + Sync>,
}

pub struct Greeter {
    screen: Option<String>,
    host: Host,
    seat: Option<Seat<Message>>,
    leads: Option<bool>,
    scenery: Scenery,
    settings: Settings,
    dates: Dates,
    now: ZonedDateTime,
    welcome: Option<Welcome>,
    looks: Arc<Looks>,
    person: usize,
    first_shown: usize,
    desktops: HashMap<String, String>,
    typed: Secret,
    is_hidden: bool,
    answer: Answer,
    changing: Option<Changing>,
    said: Vec<String>,
    naming: Option<Secret>,
    typed_in: Option<usize>,
    has_caps_lock: bool,
    layouts: Vec<Layout>,
    says_the_layout: bool,
    battery: Option<Battery>,
    ends: Vec<Leaving>,
    asks_to_end: Option<Leaving>,
    leaves: bool,
    unread: Option<Unread>,
    finger: Touched,
    security_key: KeyStands,
    asks_the_pin: bool,
    keys: Inside,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Answer {
    #[default]
    Awaited,
    Checked,
    Wrong {
        again_at: Option<Instant>,
    },
    MustWait {
        until: Instant,
    },
    Refused(Refusal),
    NoSuchDesktop,
    Changed,
    Unchanged,
    KeyNotProven,
    FingerNotProven,
    Lost,
}

#[derive(Clone, Debug)]
struct Changing {
    step: u32,
    prompt: String,
}

#[derive(Clone, Debug)]
pub enum Message {
    Ready,
    SeatsChanged,
    PointedAtOn(Option<String>),
    Minute(ZonedDateTime),
    Told(Told),
    Looks(Arc<Looks>),
    Battery(Option<Battery>),
    Ends(Vec<Leaving>),
    CapsLock(bool),
    Typed(Secret),
    Shows,
    Try,
    Clear,
    GivesUp,
    GaveUp,
    Person(usize),
    From(usize),
    SomebodyElse,
    Naming(Secret),
    Names,
    Named(String),
    Desktop(String),
    Layout(usize),
    End(Leaving),
    EndAnyway(Leaving),
    KeepsOn,
    Unread(Option<Unread>),
    Finger(Touched),
    FingerMatched,
    SecurityKey(KeyStands),
    KeySigned(KeyAnswer),
    UsesTheKey,
    UsesThePassword,
    TryPin,
    Tick,
    Hands(ForTheHands),
    TurnsTheKeys,
    Stroked(Stroke),
}

impl Teller {
    pub fn tell(&self, message: Message) {
        let mut told = self.told.lock();

        self.crew.tell_all(&message);
        told.push(message);
    }

    pub fn tells_now(&self, message: &Message) {
        self.crew.tell_all(message);
    }
}

impl Greeter {
    pub fn new(host: Host, screen: Option<String>) -> Self {
        Self {
            screen,
            host,
            seat: None,
            leads: None,
            scenery: Scenery::in_its_own_colours(),
            settings: Settings::default(),
            dates: Dates::default(),
            now: ZonedDateTime::now(),
            welcome: None,
            looks: Arc::default(),
            person: 0,
            first_shown: 0,
            desktops: HashMap::new(),
            typed: Secret::default(),
            is_hidden: true,
            answer: Answer::default(),
            changing: None,
            said: Vec::new(),
            naming: None,
            typed_in: None,
            has_caps_lock: false,
            layouts: Vec::new(),
            says_the_layout: false,
            battery: None,
            ends: Vec::new(),
            asks_to_end: None,
            leaves: false,
            unread: None,
            finger: Touched::Silent,
            security_key: KeyStands::Silent,
            asks_the_pin: false,
            keys: Inside::default(),
        }
    }

    fn is_the_one(&self) -> bool {
        self.leads
            .unwrap_or_else(|| self.seat.as_ref().is_none_or(Seat::is_the_first))
    }

    fn people(&self) -> &[Guest] {
        self.welcome.as_ref().map_or(&[], |welcome| &welcome.people)
    }

    fn all_desktops(&self) -> &[Desktop] {
        self.welcome
            .as_ref()
            .map_or(&[], |welcome| &welcome.desktops)
    }

    fn person(&self) -> Option<&Guest> {
        self.people().get(self.person)
    }

    fn is_anybody_signed_in(&self) -> bool {
        self.people().iter().any(|person| person.is_signed_in)
    }

    fn desktop(&self) -> Option<&Desktop> {
        let person = self.person()?;
        let wished = self.desktops.get(&person.name).or(person.desktop.as_ref());

        self.all_desktops()
            .iter()
            .find(|desktop| Some(&desktop.id) == wished)
            .or_else(|| self.all_desktops().first())
    }

    fn used_layout(&self) -> (String, String) {
        self.settings
            .keyboard
            .layouts()
            .into_iter()
            .chain(Console::here().layouts())
            .next()
            .unwrap_or_else(|| ("us".to_owned(), String::new()))
    }

    fn layout(&self) -> Option<&Layout> {
        let used = self.used_layout();

        self.layouts.iter().find(|layout| is_it(layout, &used))
    }

    fn closed_at_once(&self) -> Option<&str> {
        let last = self.welcome.as_ref()?.last.as_ref()?;
        let is_theirs = self.person().is_some_and(|person| person.name == last.user);

        (last.ended_at_once && is_theirs).then_some(last.desktop.as_str())
    }

    fn try_it(&mut self) {
        let now = Instant::now();
        let has_to_wait = match self.answer {
            Answer::Checked | Answer::Refused(_) | Answer::Lost => true,
            Answer::Wrong { again_at } => again_at.is_some_and(|at| at > now),
            Answer::MustWait { until } => until > now,
            Answer::Awaited
            | Answer::NoSuchDesktop
            | Answer::Changed
            | Answer::Unchanged
            | Answer::KeyNotProven
            | Answer::FingerNotProven => false,
        };

        if let Some(Changing { step, .. }) = self.changing {
            if !has_to_wait && !self.typed.is_empty() {
                self.host.talk.answer(step, std::mem::take(&mut self.typed));
                self.is_hidden = true;
                self.answer = Answer::Checked;
            }

            return;
        }

        if self.naming.is_some() {
            return;
        }

        let (Some(person), Some(desktop)) = (self.person(), self.desktop()) else {
            return;
        };

        if has_to_wait || self.leaves {
            return;
        }

        let attempt = Attempt {
            user: person.name.clone(),
            password: self.typed.clone(),
            desktop: desktop.id.clone(),
        };

        self.host.talk.attempt(attempt);
        self.typed.clear();
        self.is_hidden = true;
        self.answer = Answer::Checked;
        self.said.clear();

        if let Some(welcome) = &mut self.welcome {
            welcome.last = None;
        }
    }

    fn heard(&mut self, told: Told, desk: &mut Desk<Message>) {
        const IS_TOLD_TO_WAIT: Duration = Duration::from_secs(3);

        let now = Instant::now();

        if self.changing.take().is_some() {
            self.typed.clear();
            self.is_hidden = true;
        }

        self.said = Vec::new();
        self.answer = match told {
            Told::Change { step, said, prompt } => {
                self.said = said;
                self.changing = Some(Changing { step, prompt });
                Answer::Awaited
            }

            Told::Changed { said } => {
                self.said = said;
                Answer::Changed
            }

            Told::Unchanged { said } => {
                self.said = said;
                Answer::Unchanged
            }

            Told::Welcome(welcome) => {
                self.naming =
                    (welcome.takes_a_name && welcome.people.is_empty()).then(Secret::default);
                self.typed_in = None;
                self.welcome = Some(welcome);
                self.looks_like_the_desktop_of_the_person();
                Answer::Awaited
            }

            Told::Begins => {
                self.leaves = true;
                go_soon();
                Answer::Checked
            }

            Told::Refused(Refusal::Wrong { again_in } | Refusal::TooSoon { again_in })
                if again_in >= IS_TOLD_TO_WAIT =>
            {
                tick(desk);
                Answer::MustWait {
                    until: now + again_in,
                }
            }

            Told::Refused(Refusal::Wrong { again_in } | Refusal::TooSoon { again_in }) => {
                Answer::Wrong {
                    again_at: Some(now + again_in),
                }
            }

            Told::Refused(why) => Answer::Refused(why),
            Told::Finger(_) => self.answer,

            Told::NotProven(_) if self.finger == Touched::Matched => {
                self.finger = Touched::Silent;

                if self.is_the_one() {
                    self.host.ways.reads_a_finger_again();
                }

                Answer::FingerNotProven
            }

            Told::NotProven(_) => {
                if self.is_the_one() {
                    self.host.ways.asks_the_key_again();
                }

                Answer::KeyNotProven
            }

            Told::NoSuchDesktop => Answer::NoSuchDesktop,
            Told::Lost => Answer::Lost,
        };
        self.ways_are_for_the_person();
    }

    fn ways_are_for_the_person(&mut self) {
        if !self.is_the_one() {
            return;
        }

        let are_held_back = self.changing.is_some()
            || self.naming.is_some()
            || self.leaves
            || matches!(self.answer, Answer::Lost | Answer::Refused(_));

        self.host.ways.are_held_back(are_held_back);
        self.host.ways.are_for(self.person());

        (self.security_key, self.finger) = self.host.ways.stand();

        if self.asks_the_pin && !self.security_key.is_at_its_pin() {
            self.asks_for_the_pin(false);
        }
    }

    fn asks_for_the_pin(&mut self, asks_the_pin: bool) {
        self.asks_the_pin = asks_the_pin;
        self.typed.clear();
        self.is_hidden = true;

        if asks_the_pin && self.answer != Answer::Checked {
            self.answer = Answer::Awaited;
        }
    }

    fn try_the_pin(&mut self) {
        const SHORTEST: usize = 4;

        let is_whole = self.typed.reveal().chars().count() >= SHORTEST;

        if self.asks_the_pin && self.security_key.takes_a_pin() && is_whole {
            self.security_key = KeyStands::TriesPin;
            self.is_hidden = true;
            self.host.ways.tries_pin(std::mem::take(&mut self.typed));
        }
    }

    fn hears_of_the_key(&mut self, stands: KeyStands) {
        self.security_key = stands;

        if self.asks_the_pin && !stands.is_at_its_pin() {
            self.asks_for_the_pin(false);
        }
    }

    fn enters_without_a_password(&mut self, enters: impl FnOnce(&Talk, String)) {
        let is_free = !matches!(
            self.answer,
            Answer::Checked | Answer::Refused(_) | Answer::Lost
        );
        let desktop = self.desktop().map(|desktop| desktop.id.clone());

        let Some(desktop) = desktop.filter(|_| self.is_the_one() && is_free && !self.leaves) else {
            return;
        };

        enters(&self.host.talk, desktop);
        self.typed.clear();
        self.said.clear();
        self.answer = Answer::Checked;
    }

    fn give_up_the_change(&mut self) {
        if self.changing.is_some() && self.answer != Answer::Checked {
            self.host.talk.cancel();
            self.host.teller.tell(Message::GaveUp);
            self.leave_the_change();
        }
    }

    fn leave_the_change(&mut self) {
        if self.changing.take().is_some() {
            self.said.clear();
            self.typed.clear();
            self.is_hidden = true;
            self.answer = Answer::Awaited;
            self.ways_are_for_the_person();
        }
    }

    fn choose(&mut self, person: usize) {
        if self.changing.is_some() && self.answer == Answer::Checked {
            return;
        }

        self.give_up_the_change();
        self.said.clear();
        self.naming = None;
        self.person = person;
        self.typed.clear();
        self.is_hidden = true;

        if !matches!(self.answer, Answer::Checked | Answer::Lost) {
            self.answer = Answer::Awaited;
        }

        self.asks_the_pin = false;
        self.ways_are_for_the_person();
        self.looks_like_the_desktop_of_the_person();
    }

    fn looks_like_the_desktop_of_the_person(&self) {
        if let Some(person) = self.person().filter(|_| self.is_the_one()) {
            (self.host.wears)(&person.name);
        }
    }

    fn takes_a_name(&self) -> bool {
        self.welcome
            .as_ref()
            .is_some_and(|welcome| welcome.takes_a_name)
    }

    fn asks_for_a_name(&mut self) {
        if self.takes_a_name() && !matches!(self.answer, Answer::Checked | Answer::Lost) {
            self.give_up_the_change();
            self.typed.clear();
            self.said.clear();
            self.answer = Answer::Awaited;
            self.asks_the_pin = false;
            self.naming = Some(Secret::default());
            self.ways_are_for_the_person();
        }
    }

    fn named(&mut self, name: String) {
        let Some(welcome) = &mut self.welcome else {
            return;
        };

        let place = match welcome.people.iter().position(|guest| guest.name == name) {
            Some(place) => place,

            None => {
                let guest = Guest {
                    called: name.clone(),
                    name,
                    picture: None,
                    desktop: None,
                    is_signed_in: false,
                    without_a_password: WithoutAPassword::default(),
                };

                match self.typed_in {
                    Some(place) => welcome.people[place] = guest,
                    None => welcome.people.push(guest),
                }

                let place = self.typed_in.unwrap_or(welcome.people.len() - 1);

                self.typed_in = Some(place);
                place
            }
        };

        self.first_shown = place;
        self.choose(place);
    }

    fn word(&self) -> Option<Word> {
        let warns = |icon, text: String| Word {
            icon: Some(icon),
            text,
            tone: Tone::Warning,
        };
        let failed = |text: &str| Word {
            icon: Some(Icon::Trouble),
            text: text.to_owned(),
            tone: Tone::Danger,
        };
        let plain = |text: String| Word {
            icon: None,
            text,
            tone: Tone::Plain,
        };
        let keyboard = || {
            self.layout()
                .filter(|_| self.layouts.len() > 1)
                .map(|layout| layout.name.as_str())
        };

        let unread = || {
            self.unread.map(|unread| {
                let why = match unread {
                    Unread::NoScreenReader => words::orca_is_not_installed(),
                    Unread::NoSpeech => words::speech_is_not_installed(),
                    Unread::DidNotStart => words::orca_did_not_start(),
                };

                warns(Icon::Warning, why.to_owned())
            })
        };

        if self.naming.is_some() && self.answer != Answer::Lost {
            return if self.has_caps_lock {
                Some(warns(Icon::Warning, common::caps_lock_is_on().to_owned()))
            } else {
                unread()
            };
        }

        if self.asks_the_pin && self.answer == Answer::Awaited {
            return self.word_of_the_pin();
        }

        Some(match self.answer {
            Answer::Checked => plain(words::a_moment().to_owned()),

            Answer::Wrong { .. } => match keyboard() {
                Some(keyboard) => failed(&words::wrong_on_the_keyboard(keyboard)),
                None => failed(words::wrong()),
            },

            Answer::MustWait { until } => {
                let left = until.saturating_duration_since(Instant::now());

                warns(
                    Icon::Clock,
                    words::too_many_tries(left.as_secs_f32().ceil()),
                )
            }

            Answer::Refused(Refusal::CannotBeChecked) => failed(words::not_checked()),

            Answer::Lost => failed(words::out_of_order()),
            Answer::KeyNotProven => failed(words::key_not_proven()),
            Answer::FingerNotProven => failed(words::finger_not_proven()),

            Answer::NoSuchDesktop => warns(Icon::Warning, words::desktop_gone().to_owned()),

            Answer::Changed => Word {
                icon: Some(Icon::Check),
                text: words::password_changed().to_owned(),
                tone: Tone::Success,
            },

            Answer::Unchanged => failed(words::password_unchanged()),

            Answer::Awaited if self.changing.is_some() => {
                if self.has_caps_lock {
                    warns(Icon::Warning, common::caps_lock_is_on().to_owned())
                } else {
                    warns(Icon::Warning, words::choose_a_new_password().to_owned())
                }
            }

            Answer::Awaited | Answer::Refused(_) => {
                if self.has_caps_lock {
                    warns(Icon::Warning, common::caps_lock_is_on().to_owned())
                } else if let Some(unread) = unread() {
                    unread
                } else if let Some(desktop) = self.closed_at_once() {
                    warns(Icon::Warning, words::closed_at_once(desktop))
                } else if let Some(layout) = keyboard().filter(|_| self.says_the_layout) {
                    plain(common::the_keyboard(layout))
                } else {
                    word_of(Icon::Fingerprint, self.finger.told()?)
                }
            }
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
        matches!(self.answer, Answer::Wrong { .. }) && self.naming.is_none()
    }

    fn below_the_field(&self) -> Option<Word> {
        if !self.is_wrong() {
            return self.word();
        }

        if self.has_caps_lock {
            return Some(Word {
                icon: Some(Icon::Warning),
                text: common::caps_lock_is_on().to_owned(),
                tone: Tone::Warning,
            });
        }

        self.layout()
            .filter(|_| self.layouts.len() > 1)
            .map(|layout| Word {
                icon: Some(Icon::Keys),
                text: common::the_keyboard(&layout.name),
                tone: Tone::Plain,
            })
    }

    fn has_room_for_the_key(&self) -> bool {
        self.naming.is_none()
            && self.changing.is_none()
            && self.refusal().is_none()
            && self.answer != Answer::Checked
    }

    fn of_the_key(&self) -> Option<Element<Message>> {
        if !self.has_room_for_the_key() {
            return None;
        }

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
            .filter(|_| !self.asks_the_pin && self.has_room_for_the_key())
            .map(|text| way_to(text, Message::UsesTheKey))
    }

    fn refusal(&self) -> Option<(Icon, &'static str)> {
        match self.answer {
            _ if self.naming.is_some() => None,

            Answer::Refused(Refusal::HasExpired) => Some((Icon::Trouble, words::account_run_out())),

            Answer::Refused(Refusal::MustChangeThePassword) => {
                Some((Icon::Warning, words::password_run_out()))
            }

            _ if self.welcome.is_none() => None,
            _ if self.people().is_empty() => Some((Icon::Lock, words::nobody())),

            _ if self.all_desktops().is_empty() => Some((Icon::Trouble, words::no_desktop())),

            _ => None,
        }
    }

    fn face_of(&self, person: &Guest) -> Face {
        self.looks
            .face_of(&person.name)
            .cloned()
            .map_or_else(|| Face::of_a_name(&person.called), Face::Picture)
    }

    fn who(&self) -> Vec<(Hangs, Element<Message>)> {
        const FACE: f32 = 64.0;
        const WIDEST_NAME: f32 = 600.0;

        let at = self.keys.lets_hang(Hangs::At(0.393));
        let several_at = self.keys.lets_hang(Hangs::At(0.378));

        if self.naming.is_some() {
            let heading = Element::Text(Text {
                text: words::somebody_else().to_owned(),
                size: Size::Title,
                is_bold: true,
                ..Text::default()
            });

            return vec![
                (at, Greeting::Face(Face::of_a_name(""), FACE).into()),
                (Hangs::Below(9.0), Element::at_most(WIDEST_NAME, heading)),
                (Hangs::Below(10.0), Element::gap(0.0)),
            ];
        }

        match self.people() {
            [] => Vec::new(),

            [person] => {
                let name = Element::Text(Text {
                    text: person.called.clone(),
                    size: Size::Title,
                    is_bold: true,
                    ..Text::default()
                });

                let signed_in = person.is_signed_in.then(|| {
                    let quiet = Element::from(Greeting::Word(Word {
                        icon: None,
                        text: words::signed_in().to_owned(),
                        tone: Tone::Faint,
                    }));

                    (Hangs::Below(0.0), quiet)
                });

                [
                    (at, Greeting::Face(self.face_of(person), FACE).into()),
                    (Hangs::Below(9.0), Element::at_most(WIDEST_NAME, name)),
                ]
                .into_iter()
                .chain(signed_in)
                .chain([(Hangs::Below(10.0), Element::gap(0.0))])
                .collect()
            }

            _ => vec![
                (several_at, self.row_of_people()),
                (Hangs::Below(14.0), Element::gap(0.0)),
            ],
        }
    }

    fn row_of_people(&self) -> Element<Message> {
        const AT_ONCE: usize = 5;

        let people = self.people();
        let last_page = people.len().saturating_sub(AT_ONCE);
        let first = self.first_shown.min(last_page);
        let page = |icon, first: Option<usize>, told: &str| {
            Element::from(Greeting::Bare(vec![Square {
                icon,
                means: first.map(Message::From),
                told: told.to_owned(),
            }]))
        };

        let shown = people
            .iter()
            .enumerate()
            .skip(first)
            .take(AT_ONCE)
            .map(|(place, person)| {
                Greeting::Guest(Shown {
                    face: self.face_of(person),
                    name: person.called.clone(),
                    about: if person.is_signed_in {
                        words::signed_in().to_owned()
                    } else {
                        String::new()
                    },
                    is_beside_more: self.is_anybody_signed_in(),
                    is_chosen: place == self.person,
                    means: Message::Person(place),
                })
                .into()
            });
        let in_line = Element::beside(shown.collect());

        if last_page == 0 {
            return in_line;
        }

        let before = (first > 0).then(|| first.saturating_sub(AT_ONCE));
        let after = (first < last_page).then(|| (first + AT_ONCE).min(last_page));

        Element::row(vec![
            page(Icon::Left, before, words::those_before()),
            in_line,
            page(Icon::Right, after, words::more_people()),
        ])
    }

    fn pill(&self) -> Element<Message> {
        if let Some(name) = &self.naming {
            return Greeting::Name(SecretTyping {
                key: "name".to_owned(),
                text: name.clone(),
                unless_typed: words::name().to_owned(),
                icon: None,
                takes_the_keys: true,
                is_wide: true,
                is_hidden: false,
                typed: Rc::new(Message::Naming),
                entered: Some(Message::Names),
            })
            .into();
        }

        let tried = match self.answer {
            Answer::Awaited if self.asks_the_pin => match self.security_key {
                KeyStands::TriesPin => Tried::IsChecked,
                KeyStands::WrongPin { .. } => Tried::WasWrong,
                _ => Tried::NotYet,
            },
            Answer::Checked => Tried::IsChecked,
            Answer::Wrong { .. } | Answer::Refused(Refusal::CannotBeChecked) => Tried::WasWrong,
            Answer::MustWait { .. } | Answer::Lost => Tried::MustWait,
            _ => Tried::NotYet,
        };

        if let Some((icon, title)) = self.refusal() {
            return Greeting::Refusal(icon, title.to_owned(), words::ask_the_keeper().to_owned())
                .into();
        }

        let (key, unless_typed, entered) = match &self.changing {
            None if self.is_wrong() => (
                format!("password {}", self.person),
                words::wrong().to_owned(),
                Message::Try,
            ),
            Some(changing) => (
                format!("change {}", changing.step),
                changing.prompt.trim_end_matches([':', ' ']).to_owned(),
                Message::Try,
            ),
            None if self.asks_the_pin => (
                format!("pin {}", self.person),
                KeyStands::name_of_its_pin().to_owned(),
                Message::TryPin,
            ),
            None => (
                format!("password {}", self.person),
                words::password().to_owned(),
                Message::Try,
            ),
        };

        Greeting::Password(PasswordPill {
            typing: SecretTyping {
                key,
                text: self.typed.clone(),
                unless_typed,
                icon: self.asks_the_pin.then_some(Icon::Key),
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

    fn other_ways(&self) -> Option<Element<Message>> {
        let is_naming = self.naming.is_some();
        let can_go_back = self.changing.is_some() || (is_naming && !self.people().is_empty());

        if can_go_back {
            return Some(way_to(common::cancel(), Message::GivesUp));
        }

        (self.takes_a_name() && !is_naming)
            .then(|| way_to(words::somebody_else(), Message::SomebodyElse))
    }

    fn before(&self) -> Vec<Element<Message>> {
        if self.welcome.is_none() {
            return Vec::new();
        }

        let is_of_a_person = self.naming.is_none() && self.changing.is_none();
        let begins_anew =
            is_of_a_person && !self.person().is_some_and(|person| person.is_signed_in);
        let desktop = self.desktop().filter(|_| begins_anew).map(|desktop| {
            Element::from(Greeting::Tag(Tag {
                icon: Some(Icon::Screen),
                picture: self.looks.icon_of(&desktop.id).cloned(),
                text: desktop.name.clone(),
                leads: true,
            }))
            .called(words::desktop_called(&desktop.name))
            .raises(DESKTOPS)
        });
        let keyboard = self
            .layout()
            .filter(|_| self.layouts.len() > 1)
            .map(|layout| {
                Element::from(Greeting::Tag(Tag {
                    icon: Some(Icon::Keys),
                    picture: None,
                    text: layout.name.clone(),
                    leads: true,
                }))
                .called(common::the_keyboard(&layout.name))
                .raises(KEYBOARD)
            });

        desktop.into_iter().chain(keyboard).collect()
    }

    fn column(&self) -> Vec<(Hangs, Element<Message>)> {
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
                Element::Text(Text {
                    text: self.dates.time(self.now.time()),
                    size: Size::Huge,
                    ..Text::default()
                }),
            ),
            (
                Hangs::Below(-9.0),
                Element::Text(Text {
                    text: self.dates.day(self.now.date()),
                    size: Size::Title,
                    ..Text::default()
                }),
            ),
        ];

        column.extend(self.who());

        if self.welcome.is_some() {
            column.push((Hangs::Below(0.0), self.pill()));
            column.push((Hangs::Below(10.0), word));
            column.extend(below.map(|beside| (Hangs::Below(6.0), beside)));

            if !self.said.is_empty() {
                let said = Element::Centred(Text {
                    text: self.said.join("\n"),
                    ..Text::default()
                });

                column.push((Hangs::Below(2.0), Element::at_most(WIDEST_SAID, said)));
            }

            column.extend(self.other_ways().map(|way| (Hangs::Below(6.0), way)));
        }

        column
    }

    fn after(&self) -> Vec<Element<Message>> {
        let battery = self.battery.map(|battery| {
            let icon = match battery.power {
                Power::Fills => Icon::Charging,
                Power::Drains if battery.share <= 0.1 => Icon::BatteryWarning,
                Power::Drains | Power::Rests => Icon::of_a_charge(battery.share),
            };

            Greeting::Tag(Tag {
                icon: Some(icon),
                picture: None,
                text: words::share(format!("{:.0}", battery.share * 100.0)),
                leads: false,
            })
            .into()
        });
        let power = (!self.ends.is_empty() || self.is_anybody_signed_in()).then(|| {
            Element::from(Greeting::Tag(Tag {
                icon: Some(Icon::Power),
                picture: None,
                text: String::new(),
                leads: false,
            }))
            .called(words::power())
            .raises(POWER)
        });

        self.keys
            .button(Message::TurnsTheKeys)
            .into_iter()
            .chain(battery)
            .chain(power)
            .collect()
    }

    fn leaf_of_desktops(&self) -> Leaf<Message> {
        const WIDE: f32 = 180.0;

        let chosen = self.desktop().map(|desktop| desktop.id.as_str());

        let row = |desktop: &Desktop| {
            entry(
                (Icon::Screen, self.looks.icon_of(&desktop.id)),
                &desktop.name,
                chosen == Some(desktop.id.as_str()),
                Message::Desktop(desktop.id.clone()),
            )
        };
        let (of_x11, of_wayland): (Vec<&Desktop>, Vec<&Desktop>) = self
            .all_desktops()
            .iter()
            .partition(|desktop| desktop.speaks_x11);

        let rule = (!of_x11.is_empty() && !of_wayland.is_empty()).then_some(Element::Rule);

        listed(
            WIDE,
            of_wayland
                .into_iter()
                .map(row)
                .chain(rule)
                .chain(of_x11.into_iter().map(row))
                .collect(),
        )
    }

    fn leaf_of_layouts(&self) -> Leaf<Message> {
        const WIDE: f32 = 200.0;

        let used = self.used_layout();
        let rows = self
            .layouts
            .iter()
            .enumerate()
            .map(|(place, layout)| {
                entry(
                    (Icon::Keys, None),
                    &layout.name,
                    is_it(layout, &used),
                    Message::Layout(place),
                )
            })
            .collect();

        listed(WIDE, rows)
    }

    fn leaf_of_ends(&self) -> Leaf<Message> {
        const WIDE: f32 = 160.0;
        const WIDE_WITH_WORDS: f32 = 260.0;
        const AROUND_THE_WORDS: (f32, f32) = (10.0, 6.0);

        let said = |text: &str, tone| {
            let (beside, above) = AROUND_THE_WORDS;

            Element::around(beside, above, Element::prose(text, tone))
        };
        let row = |icon, name: &str, means| entry((icon, None), name, false, means);

        if let Some(end) = self.asks_to_end {
            let (icon, name) = told_of_ending(end);

            return listed(
                WIDE_WITH_WORDS,
                vec![
                    said(words::somebody_is_still_signed_in(), Tone::Plain),
                    row(icon, name, Message::EndAnyway(end)),
                    row(Icon::Close, common::cancel(), Message::KeepsOn),
                ],
            );
        }

        let rows = self.ends.iter().map(|end| {
            let (icon, name) = told_of_ending(*end);

            row(icon, name, Message::End(*end))
        });
        let is_left_out = self.is_anybody_signed_in()
            && [Leaving::Restart, Leaving::TurnOff]
                .iter()
                .any(|end| !self.ends.contains(end));
        let why = is_left_out.then(|| said(words::turn_off_from_their_session(), Tone::Faint));

        let wide = if is_left_out { WIDE_WITH_WORDS } else { WIDE };

        listed(wide, rows.chain(why).collect())
    }
}

impl App for Greeter {
    type Message = Message;

    fn title(&self) -> String {
        words::sign_in().to_owned()
    }

    fn place(&self) -> Place {
        Place::Lock
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        let (of_the_crew, of_the_clock) = (desk.post(), desk.post());
        let (of_the_battery, of_ends) = (desk.post(), desk.post());

        {
            let told = self.host.teller.told.lock();

            for message in told.iter() {
                of_the_crew.send(message.clone());
            }

            self.seat = Some(
                self.host
                    .teller
                    .crew
                    .joined(self.screen.clone(), move |message| {
                        of_the_crew.send(message);
                    }),
            );
        }

        self.host.teller.crew.tell_all(&Message::SeatsChanged);

        if cfg!(test) {
            return;
        }

        if let Ok(clock) = Clock::new() {
            clock.tell_every_minute(move |now| of_the_clock.send(Message::Minute(now)));
        }

        Inside::begins(desk.post(), Message::Hands);
        Battery::watched(move |battery| of_the_battery.send(Message::Battery(battery)));
        Leaving::possible_without_asking(move |ends| {
            of_ends.send(Message::Ends(ends));
        });
    }

    fn settled(&mut self, settings: &Settings, desk: &mut Desk<Message>) {
        let post = desk.post();
        let wall = settings.wallpaper.for_screen(self.screen.as_deref());

        self.dates = Dates::of_the_person(settings.time.hours);
        self.scenery.show(&wall, move || post.send(Message::Ready));
        self.settings = settings.clone();
        self.keys.shows(settings.ease.types_on_the_screen);
        self.layouts = offered(settings);
    }

    fn draw_what_is_behind(&self, whole: Rect, on: &mut Sketch<'_>) {
        const BLACK: Rgb = Rgb::new(0, 0, 0);
        const WHITE: Rgb = Rgb::new(255, 255, 255);
        const OVER_THE_HILLS: f32 = 0.12;
        const OVER_A_PICTURE: f32 = 0.5;

        let is_dark = self.settings.appearance == Appearance::Dark;
        let veil = if is_dark && self.scenery.is_of_the_theme() {
            OVER_THE_HILLS
        } else {
            OVER_A_PICTURE
        };

        self.scenery.draw(whole, on);
        on.faded(whole, if is_dark { BLACK } else { WHITE }, veil, 0.0);
    }

    fn view(&self) -> Element<Message> {
        if !self.is_the_one() || self.leaves {
            return Greeting::Hung(Hung {
                column: Vec::new(),
                before: Vec::new(),
                after: Vec::new(),
            })
            .into();
        }

        let hung = Greeting::Arriving(
            "column",
            Greeting::Hung(Hung {
                column: self.column(),
                before: self.before(),
                after: self.after(),
            })
            .into(),
        );

        self.keys.over(hung.into(), Message::Stroked)
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Message>> {
        match name {
            DESKTOPS => Some(self.leaf_of_desktops()),
            KEYBOARD => Some(self.leaf_of_layouts()),
            POWER => Some(self.leaf_of_ends()),
            _ => None,
        }
    }

    fn is_a_list(&self, _: &str) -> bool {
        true
    }

    fn leaf_turned(&mut self, name: &'static str, is_open: bool, _: &mut Desk<Message>) {
        if name == POWER && !is_open {
            self.asks_to_end = None;
        }
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        _: Rect,
        _: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        match input {
            Input::Held(held) if held.has(Modifiers::CAPS_LOCK) != self.has_caps_lock => {
                desk.post().send(Message::CapsLock(!self.has_caps_lock));
            }

            Input::Pointed(Some(_)) if !self.is_the_one() => self
                .host
                .teller
                .crew
                .tell_all(&Message::PointedAtOn(self.screen.clone())),

            _ => {}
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

            Message::SeatsChanged => {
                self.leads = None;
                self.ways_are_for_the_person();
            }

            Message::Minute(now) => self.now = now,
            Message::Told(told) => self.heard(told, desk),
            Message::Looks(looks) => self.looks = looks,
            Message::Battery(battery) => self.battery = battery,
            Message::Ends(ends) => self.ends = ends,
            Message::CapsLock(is_on) => self.has_caps_lock = is_on,
            Message::Shows => self.is_hidden = !self.is_hidden,
            Message::Try => self.try_it(),
            Message::TryPin => self.try_the_pin(),
            Message::UsesTheKey => self.asks_for_the_pin(true),
            Message::UsesThePassword => self.asks_for_the_pin(false),
            Message::Finger(touched) => self.finger = touched,
            Message::SecurityKey(stands) => self.hears_of_the_key(stands),

            Message::FingerMatched => {
                self.enters_without_a_password(Talk::enters_by_the_finger);
            }

            Message::KeySigned(answer) => {
                self.enters_without_a_password(|talk, desktop| talk.signed(answer, desktop));
            }

            Message::Person(person) => self.choose(person),
            Message::From(first) => self.first_shown = first,

            Message::PointedAtOn(screen) => {
                self.leads = Some(screen == self.screen);
                self.typed.clear();
                self.ways_are_for_the_person();
            }

            Message::Clear if self.naming.is_some() => {
                let is_empty = self.naming.as_ref().is_some_and(Secret::is_empty);

                self.naming = (!is_empty || self.people().is_empty()).then(Secret::default);
            }

            Message::Clear => {
                if self.typed.is_empty() {
                    self.asks_the_pin = false;
                    self.give_up_the_change();
                }

                self.typed.clear();
                self.is_hidden = true;
            }

            Message::GivesUp if self.naming.is_some() => {
                self.naming = None;
                self.ways_are_for_the_person();
            }

            Message::GivesUp => self.give_up_the_change(),
            Message::SomebodyElse => self.asks_for_a_name(),
            Message::Naming(name) => self.naming = Some(name),

            Message::Names => {
                let name = self
                    .naming
                    .as_ref()
                    .map(|name| name.reveal().trim().to_owned());

                if let Some(name) = name.filter(|name| is_a_name(name)) {
                    self.named(name.clone());
                    self.host.teller.tell(Message::Named(name));
                }
            }

            Message::Named(name) => self.named(name),
            Message::GaveUp => self.leave_the_change(),

            Message::Typed(typed) => {
                self.typed = typed;
                self.says_the_layout = false;

                if matches!(
                    self.answer,
                    Answer::Wrong { .. }
                        | Answer::Changed
                        | Answer::Unchanged
                        | Answer::NoSuchDesktop
                        | Answer::KeyNotProven
                        | Answer::FingerNotProven
                        | Answer::Refused(Refusal::CannotBeChecked)
                ) {
                    self.answer = Answer::Awaited;
                }
            }

            Message::Desktop(desktop) => {
                if let Some(person) = self.person().map(|person| person.name.clone()) {
                    self.desktops.insert(person, desktop);
                }

                desk.leave_the_leaf();
            }

            Message::Unread(unread) => self.unread = unread,
            Message::Hands(told) => self.keys.hears(told),

            Message::TurnsTheKeys => {
                self.keys.shows(!self.keys.is_shown());
                self.keeps_the_keys();
            }

            Message::Stroked(stroke) => {
                for event in self.keys.types(stroke) {
                    desk.strikes(event);
                }
            }

            Message::Layout(place) => {
                let chosen = self.layouts.get(place).cloned();

                desk.leave_the_leaf();

                if let Some(layout) = chosen {
                    self.says_the_layout = true;
                    self.use_the_layout(&layout);
                }
            }

            Message::End(end) if end != Leaving::Sleep && self.is_anybody_signed_in() => {
                self.asks_to_end = Some(end);
            }

            Message::End(end) | Message::EndAnyway(end) => {
                self.asks_to_end = None;
                desk.leave_the_leaf();
                end.begin(|why| eprintln!("vde-greeter: the computer stays on: {why}"));
            }

            Message::KeepsOn => self.asks_to_end = None,

            Message::Tick => {
                if let Answer::MustWait { until } = self.answer {
                    if until > Instant::now() {
                        tick(desk);
                    } else {
                        self.answer = Answer::Awaited;
                    }
                }
            }
        }
    }
}

impl Greeter {
    fn keeps_the_keys(&mut self) {
        let is_shown = self.keys.is_shown();
        let changed = Settings::change(|settings| settings.ease.types_on_the_screen = is_shown);

        match changed {
            Ok(settings) => self.settings = settings,

            Err(error) => {
                eprintln!("vde-greeter: the keyboard is hidden at the next start: {error}");
            }
        }
    }

    fn use_the_layout(&mut self, layout: &Layout) {
        let changed = Settings::change(|settings| {
            settings.keyboard.layout = Some(layout.layout.clone());
            settings.keyboard.variant.clone_from(&layout.variant);
        });

        match changed {
            Ok(settings) => self.settings = settings,
            Err(error) => eprintln!("vde-greeter: the keyboard stays as it is: {error}"),
        }
    }
}

impl Drop for Greeter {
    fn drop(&mut self) {
        self.seat = None;
        self.host.teller.crew.tell_all(&Message::SeatsChanged);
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

pub fn dress_of(settings: &Settings) -> Dress {
    Dress {
        theme: settings.icons.theme.clone(),
        folders: settings.folders(),
        is_on_dark: true,
        accent: Some(settings.accent_on_dark()),
    }
}

fn offered(settings: &Settings) -> Vec<Layout> {
    let known = Layout::all();
    let everywhere = [("us".to_owned(), String::new())];
    let wished = Console::here()
        .layouts()
        .into_iter()
        .chain(settings.keyboard.layouts())
        .chain(everywhere);

    chosen_from(&known, wished)
}

fn chosen_from(known: &[Layout], wished: impl Iterator<Item = (String, String)>) -> Vec<Layout> {
    let mut offered: Vec<Layout> = Vec::new();

    for wished in wished {
        let found = known.iter().find(|layout| is_it(layout, &wished));

        if let Some(found) = found.filter(|found| !offered.contains(found)) {
            offered.push(found.clone());
        }
    }

    offered
}

fn is_it(layout: &Layout, (name, variant): &(String, String)) -> bool {
    layout.layout == *name && layout.variant == *variant
}

fn told_of_ending(end: Leaving) -> (Icon, &'static str) {
    match end {
        Leaving::Sleep => (Icon::Moon, common::sleep()),
        Leaving::Restart => (Icon::Restart, common::restart()),
        Leaving::TurnOff => (Icon::Power, common::turn_off()),
    }
}

fn entry(
    (icon, picture): (Icon, Option<&Picture>),
    name: &str,
    is_chosen: bool,
    means: Message,
) -> Element<Message> {
    Greeting::Offered(Offered {
        icon,
        picture: picture.cloned(),
        name: name.to_owned(),
        is_chosen,
        means,
    })
    .into()
}

fn listed(wide: f32, rows: Vec<Element<Message>>) -> Leaf<Message> {
    const TALLEST: f32 = 420.0;

    Leaf {
        view: Element::close(rows),
        wide,
        tallest: TALLEST,
    }
}

fn tick(desk: &Desk<Message>) {
    const A_WHILE: Duration = Duration::from_millis(500);

    let post = desk.post();

    thread::spawn(move || {
        thread::sleep(A_WHILE);
        post.send(Message::Tick);
    });
}

fn go_soon() {
    thread::spawn(|| {
        thread::sleep(GOES_WITHIN);
        process::exit(0);
    });
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc,
            mpsc::{Receiver, TryRecvError, channel},
        },
        time::Duration,
    };

    use vde_core::{Key, KeyEvent, Modifiers, Secret};
    use vde_greet::{Desktop, Ending, FingerNews, Guest, Refusal, Welcome, WithoutAPassword};
    use vde_status::{KeyRack, KeyStands, Leaving, Proves, Signed, Touched};
    use vde_toolkit::{
        App, Desk, Element, Greeting, Offscreen, Tone, config::Settings, widgets::Measure,
    };

    use super::{Greeter, Host, Message, POWER, Teller};
    use crate::{
        reading::Unread,
        talk::{Asked, Attempt, Incoming, KeyAnswer, Talk, Told},
        ways_in::WaysIn,
        words,
    };

    struct Door(Receiver<Incoming>);

    impl Door {
        fn try_recv(&self) -> Result<Asked, TryRecvError> {
            match self.0.try_recv()? {
                Incoming::Asked(asked) => Ok(asked),
                Incoming::Heard(heard) => panic!("{heard:?}"),
            }
        }
    }

    fn guest(name: &str, desktop: Option<&str>) -> Guest {
        Guest {
            name: name.to_owned(),
            called: name.to_owned(),
            picture: None,
            desktop: desktop.map(str::to_owned),
            is_signed_in: false,
            without_a_password: WithoutAPassword::default(),
        }
    }

    fn desktop(id: &str) -> Desktop {
        Desktop {
            id: id.to_owned(),
            name: id.to_owned(),
            speaks_x11: false,
        }
    }

    fn at_the_door(last: Option<Ending>) -> (Greeter, Desk<Message>, Door) {
        greeted(last, false)
    }

    fn greeted(last: Option<Ending>, takes_a_name: bool) -> (Greeter, Desk<Message>, Door) {
        let (asks, asked) = channel();
        let (talk, teller) = (Talk::heard_by(asks), Teller::default());

        let host = Host {
            ways: WaysIn::new(talk.clone(), teller.clone(), KeyRack::default().keyholes()),
            teller,
            talk,
            wears: Arc::new(|_| {}),
        };
        let mut greeter = Greeter::new(host, None);
        let mut desk = Desk::default();
        let welcome = Welcome {
            people: vec![
                guest("ada", Some("plasma")),
                guest("grace", Some("gone")),
                guest("alan", None),
            ],
            desktops: vec![desktop("vde"), desktop("plasma")],
            last,
            takes_a_name,
        };

        greeter.update(Message::Told(Told::Welcome(welcome)), &mut desk);
        (greeter, desk, Door(asked))
    }

    fn lets_grace_in_by_a_finger(greeter: &mut Greeter) {
        greeter.welcome.as_mut().unwrap().people[1]
            .without_a_password
            .by_a_finger = true;
    }

    fn attempted(asked: &Door) -> Attempt {
        match asked.try_recv().unwrap() {
            Asked::Attempt(attempt) => attempt,
            other => panic!("{other:?}"),
        }
    }

    fn chosen(greeter: &Greeter) -> &str {
        greeter.desktop().unwrap().id.as_str()
    }

    #[test]
    fn after_a_wrong_password_it_still_says_that_caps_lock_is_on() {
        let (mut greeter, mut desk, _asked) = at_the_door(None);

        greeter.update(
            Message::Told(Told::Refused(Refusal::Wrong {
                again_in: Duration::ZERO,
            })),
            &mut desk,
        );

        assert!(greeter.is_wrong());
        assert!(greeter.below_the_field().is_none());

        greeter.update(Message::CapsLock(true), &mut desk);

        assert_eq!(
            greeter.below_the_field().unwrap().text,
            vde_words::common::caps_lock_is_on()
        );
    }

    #[test]
    fn each_person_is_offered_the_desktop_they_had_and_keeps_the_one_they_choose() {
        let (mut greeter, mut desk, _asked) = at_the_door(None);

        assert_eq!(chosen(&greeter), "plasma");

        greeter.update(Message::Person(1), &mut desk);

        assert_eq!(chosen(&greeter), "vde");

        greeter.update(Message::Desktop("plasma".to_owned()), &mut desk);

        assert_eq!(chosen(&greeter), "plasma");

        greeter.update(Message::Person(2), &mut desk);

        assert_eq!(chosen(&greeter), "vde");

        greeter.update(Message::Person(1), &mut desk);

        assert_eq!(chosen(&greeter), "plasma");
    }

    #[test]
    fn a_password_is_asked_about_once_and_never_kept() {
        let (mut greeter, mut desk, asked) = at_the_door(None);

        greeter.update(Message::Typed(Secret::of("right")), &mut desk);
        greeter.update(Message::Try, &mut desk);
        greeter.update(Message::Try, &mut desk);

        let attempt = attempted(&asked);

        assert_eq!(attempt.user, "ada");
        assert_eq!(attempt.desktop, "plasma");
        assert_eq!(attempt.password, Secret::of("right"));
        assert!(asked.try_recv().is_err());
        assert_eq!(greeter.typed, Secret::default());
    }

    #[test]
    fn what_was_typed_for_one_person_is_not_tried_for_another() {
        let (mut greeter, mut desk, _asked) = at_the_door(None);

        greeter.update(Message::Typed(Secret::of("right")), &mut desk);
        greeter.update(Message::Person(2), &mut desk);

        assert_eq!(greeter.typed, Secret::default());
    }

    #[test]
    fn who_guesses_too_often_is_told_to_wait_and_not_asked_about_meanwhile() {
        let (mut greeter, mut desk, asked) = at_the_door(None);
        let again_in = Duration::from_secs(8);

        greeter.update(
            Message::Told(Told::Refused(Refusal::Wrong { again_in })),
            &mut desk,
        );
        greeter.update(Message::Try, &mut desk);

        let word = greeter.word().unwrap();

        assert_eq!(word.tone, Tone::Warning);
        assert_eq!(word.text, "Too many attempts. Try again in 8 s.");
        assert!(asked.try_recv().is_err());
    }

    #[test]
    fn a_desktop_that_closed_at_once_is_told_to_the_one_who_began_it_until_they_try_again() {
        let (mut greeter, mut desk, _asked) = at_the_door(Some(Ending {
            user: "ada".to_owned(),
            desktop: "Plasma".to_owned(),
            ended_at_once: true,
        }));

        assert_eq!(greeter.closed_at_once(), Some("Plasma"));

        greeter.update(Message::Person(1), &mut desk);

        assert_eq!(greeter.closed_at_once(), None);

        greeter.update(Message::Person(0), &mut desk);
        greeter.update(Message::Try, &mut desk);

        assert_eq!(greeter.closed_at_once(), None);
    }

    #[test]
    fn a_password_that_has_run_out_is_asked_about_in_the_words_of_the_system_and_can_be_given_up() {
        let (mut greeter, mut desk, asked) = at_the_door(None);
        let asks = |prompt: &str, said: &[&str]| {
            Message::Told(Told::Change {
                step: 5,
                said: said.iter().map(|line| (*line).to_owned()).collect(),
                prompt: prompt.to_owned(),
            })
        };
        let placeholder = |greeter: &Greeter| greeter.changing.clone().unwrap().prompt;

        greeter.update(asks("Current password: ", &[]), &mut desk);

        assert_eq!(placeholder(&greeter), "Current password: ");
        assert_eq!(greeter.word().unwrap().text, "Your password has expired");

        greeter.update(Message::Try, &mut desk);

        assert!(asked.try_recv().is_err());

        greeter.update(Message::Typed(Secret::of("old")), &mut desk);
        greeter.update(Message::Try, &mut desk);

        assert!(matches!(
            asked.try_recv(),
            Ok(Asked::Answer { step: 5, secret }) if secret == Secret::of("old")
        ));
        assert_eq!(greeter.typed, Secret::default());

        greeter.update(Message::Person(1), &mut desk);
        greeter.update(Message::GivesUp, &mut desk);

        assert_eq!(greeter.person, 0);
        assert!(asked.try_recv().is_err());

        greeter.update(
            asks("New password:", &["BAD PASSWORD: too short"]),
            &mut desk,
        );

        assert_eq!(greeter.said, ["BAD PASSWORD: too short"]);

        greeter.update(Message::Person(1), &mut desk);

        assert!(matches!(asked.try_recv(), Ok(Asked::Cancel)));
        assert!(greeter.changing.is_none());
        assert!(greeter.said.is_empty());
        assert_eq!(greeter.person, 1);

        greeter.update(asks("New password:", &[]), &mut desk);
        greeter.update(Message::Typed(Secret::of("half")), &mut desk);
        greeter.update(Message::Clear, &mut desk);

        assert!(greeter.changing.is_some());

        greeter.update(Message::Clear, &mut desk);

        assert!(greeter.changing.is_none());
        assert!(matches!(asked.try_recv(), Ok(Asked::Cancel)));

        let (mut other, mut other_desk, other_asked) = at_the_door(None);

        other.update(asks("New password:", &[]), &mut other_desk);
        other.update(Message::GaveUp, &mut other_desk);

        assert!(other.changing.is_none());
        assert!(other_asked.try_recv().is_err());
    }

    #[test]
    fn what_became_of_a_change_is_told_with_what_was_said_until_the_next_try() {
        let (mut greeter, mut desk, _asked) = at_the_door(None);
        let said = vec!["passwd: password unchanged".to_owned()];

        for (told, tone) in [
            (Told::Unchanged { said: said.clone() }, Tone::Danger),
            (Told::Changed { said: said.clone() }, Tone::Success),
        ] {
            greeter.update(Message::Told(told), &mut desk);

            assert_eq!(greeter.word().unwrap().tone, tone);
            assert_eq!(greeter.said, said);
        }

        greeter.update(Message::Typed(Secret::of("newer")), &mut desk);
        greeter.update(Message::Try, &mut desk);

        assert!(greeter.said.is_empty());
    }

    #[test]
    fn what_cannot_be_the_name_of_a_person_is_not_taken_for_one() {
        let (mut greeter, mut desk, asked) = greeted(None, true);

        let listed = greeter.people().len();

        for name in ["/tmp/x", "../x", "..", "a/b"] {
            greeter.update(Message::SomebodyElse, &mut desk);
            greeter.update(Message::Naming(Secret::of(name)), &mut desk);
            greeter.update(Message::Names, &mut desk);

            assert_eq!(greeter.people().len(), listed, "{name:?}");
            assert!(greeter.naming.is_some(), "{name:?}");
        }

        for name in ["anna@example.org", "CORP\\anna"] {
            greeter.update(Message::SomebodyElse, &mut desk);
            greeter.update(Message::Naming(Secret::of(name)), &mut desk);
            greeter.update(Message::Names, &mut desk);

            assert_eq!(greeter.person().unwrap().name, name);
        }

        assert!(asked.try_recv().is_err());
    }

    #[test]
    fn who_is_not_listed_types_their_name_and_then_their_password_as_the_others_do() {
        let (mut greeter, mut desk, asked) = greeted(None, true);
        let names = |greeter: &Greeter| -> Vec<String> {
            greeter
                .people()
                .iter()
                .map(|guest| guest.name.clone())
                .collect()
        };

        greeter.update(Message::Typed(Secret::of("for ada")), &mut desk);
        greeter.update(Message::SomebodyElse, &mut desk);

        assert_eq!(greeter.typed, Secret::default());

        greeter.update(Message::Try, &mut desk);
        greeter.update(Message::Names, &mut desk);

        assert!(asked.try_recv().is_err());
        assert!(greeter.naming.is_some());

        for name in [" nora ", "carl"] {
            greeter.update(Message::SomebodyElse, &mut desk);
            greeter.update(Message::Naming(Secret::of(name)), &mut desk);
            greeter.update(Message::Names, &mut desk);
        }

        assert_eq!(names(&greeter), ["ada", "grace", "alan", "carl"]);
        assert_eq!(greeter.person().unwrap().name, "carl");

        greeter.update(Message::Typed(Secret::of("right")), &mut desk);
        greeter.update(Message::Try, &mut desk);

        let attempt = attempted(&asked);

        assert_eq!(attempt.user, "carl");
        assert_eq!(attempt.desktop, "vde");
    }

    fn signed() -> KeyAnswer {
        KeyAnswer {
            credential: vec![1],
            signed: Signed {
                credential: None,
                data: vec![2],
                signature: vec![3],
            },
        }
    }

    #[test]
    fn what_a_key_signed_is_sent_once_with_the_chosen_desktop_and_never_beside_a_password() {
        let (mut greeter, mut desk, asked) = at_the_door(None);

        greeter.update(Message::Desktop("vde".to_owned()), &mut desk);
        greeter.update(Message::KeySigned(signed()), &mut desk);
        greeter.update(Message::KeySigned(signed()), &mut desk);

        assert!(matches!(
            asked.try_recv(),
            Ok(Asked::Signed { answer, desktop }) if answer == signed() && desktop == "vde"
        ));
        assert!(asked.try_recv().is_err());

        greeter.update(
            Message::Told(Told::NotProven(Refusal::NotProven)),
            &mut desk,
        );

        assert_eq!(greeter.word().unwrap().text, words::key_not_proven());

        greeter.update(Message::Typed(Secret::of("right")), &mut desk);

        assert!(greeter.word().is_none());

        greeter.update(Message::Try, &mut desk);

        assert!(matches!(asked.try_recv(), Ok(Asked::Attempt(_))));

        greeter.update(Message::KeySigned(signed()), &mut desk);

        assert!(asked.try_recv().is_err());
    }

    #[test]
    fn a_reader_is_asked_for_who_turned_it_on_and_let_go_of_for_anybody_else() {
        let (mut greeter, mut desk, asked) = at_the_door(None);

        lets_grace_in_by_a_finger(&mut greeter);

        assert!(asked.try_recv().is_err());

        greeter.update(Message::Person(1), &mut desk);

        assert!(matches!(
            asked.try_recv(),
            Ok(Asked::ReadsFingers { user }) if user == "grace"
        ));

        greeter.host.ways.hears_of_a_finger(FingerNews::Press);
        greeter.update(Message::Finger(greeter.host.ways.stand().1), &mut desk);

        assert_eq!(
            greeter.word().unwrap().text,
            greeter.finger.told().unwrap().text
        );

        greeter.update(Message::Finger(Touched::Matched), &mut desk);
        greeter.update(Message::FingerMatched, &mut desk);

        assert!(matches!(
            asked.try_recv(),
            Ok(Asked::EntersByTheFinger { desktop }) if desktop == "vde"
        ));

        greeter.update(
            Message::Told(Told::NotProven(Refusal::NotProven)),
            &mut desk,
        );

        assert_eq!(greeter.word().unwrap().text, words::finger_not_proven());
        assert!(matches!(asked.try_recv(), Ok(Asked::ReadsFingers { .. })));

        greeter.update(Message::Person(0), &mut desk);

        assert!(matches!(asked.try_recv(), Ok(Asked::LeavesFingers)));
        assert!(asked.try_recv().is_err());
    }

    #[test]
    fn a_reader_is_let_go_of_while_a_password_is_changed_or_a_name_is_typed() {
        let (mut greeter, mut desk, asked) = greeted(None, true);

        lets_grace_in_by_a_finger(&mut greeter);
        greeter.update(Message::Person(1), &mut desk);

        assert!(matches!(asked.try_recv(), Ok(Asked::ReadsFingers { .. })));

        greeter.update(Message::SomebodyElse, &mut desk);

        assert!(matches!(asked.try_recv(), Ok(Asked::LeavesFingers)));

        greeter.update(Message::GivesUp, &mut desk);

        assert!(matches!(asked.try_recv(), Ok(Asked::ReadsFingers { .. })));

        greeter.update(
            Message::Told(Told::Change {
                step: 1,
                said: Vec::new(),
                prompt: "New password:".to_owned(),
            }),
            &mut desk,
        );

        assert!(matches!(asked.try_recv(), Ok(Asked::LeavesFingers)));
    }

    #[test]
    fn a_password_that_is_being_typed_never_becomes_the_pin_of_a_key() {
        let (mut greeter, mut desk, asked) = at_the_door(None);

        greeter.update(Message::Typed(Secret::of("my passw")), &mut desk);
        greeter.update(
            Message::SecurityKey(KeyStands::Awaits(Proves::Touch)),
            &mut desk,
        );
        greeter.update(Message::SecurityKey(KeyStands::WantsPin), &mut desk);

        assert!(!greeter.asks_the_pin);
        assert_eq!(greeter.typed, Secret::of("my passw"));

        greeter.update(Message::UsesTheKey, &mut desk);

        assert!(greeter.asks_the_pin);
        assert!(greeter.typed.is_empty());

        greeter.update(Message::Typed(Secret::of("1234")), &mut desk);
        greeter.update(
            Message::SecurityKey(KeyStands::Awaits(Proves::Touch)),
            &mut desk,
        );

        assert!(!greeter.asks_the_pin);
        assert!(greeter.typed.is_empty());

        greeter.update(Message::SecurityKey(KeyStands::WantsPin), &mut desk);
        greeter.update(Message::UsesTheKey, &mut desk);
        greeter.update(Message::Typed(Secret::of("1234")), &mut desk);
        greeter.update(Message::TryPin, &mut desk);

        assert!(greeter.asks_the_pin && greeter.security_key == KeyStands::TriesPin);
        assert!(greeter.typed.is_empty());
        assert!(asked.try_recv().is_err());

        greeter.update(Message::Person(1), &mut desk);

        assert!(!greeter.asks_the_pin);
    }

    #[test]
    fn a_pin_is_offered_beside_the_touch_of_another_key() {
        let (mut greeter, mut desk, _asked) = at_the_door(None);

        greeter.update(
            Message::SecurityKey(KeyStands::AwaitsOrWantsPin(Proves::Touch)),
            &mut desk,
        );

        assert!(greeter.of_the_key().is_some() && greeter.offers_the_key().is_some());

        greeter.update(Message::UsesTheKey, &mut desk);

        assert!(greeter.asks_the_pin && greeter.offers_the_key().is_none());

        greeter.update(Message::UsesThePassword, &mut desk);
        greeter.update(
            Message::SecurityKey(KeyStands::Awaits(Proves::Touch)),
            &mut desk,
        );

        assert!(greeter.of_the_key().is_some() && greeter.offers_the_key().is_none());
    }

    #[test]
    fn a_name_is_asked_for_only_where_there_may_be_people_who_are_not_listed() {
        let (mut greeter, mut desk, _asked) = at_the_door(None);

        greeter.update(Message::SomebodyElse, &mut desk);

        assert!(greeter.naming.is_none());

        let (mut greeter, mut desk, _asked) = greeted(None, true);

        greeter.update(Message::SomebodyElse, &mut desk);
        greeter.update(Message::Naming(Secret::of("half")), &mut desk);
        greeter.update(Message::Clear, &mut desk);

        assert_eq!(greeter.naming, Some(Secret::default()));

        greeter.update(Message::Clear, &mut desk);

        assert!(greeter.naming.is_none());

        greeter.update(Message::SomebodyElse, &mut desk);
        greeter.update(Message::Person(1), &mut desk);

        assert!(greeter.naming.is_none());

        greeter.update(Message::SomebodyElse, &mut desk);
        greeter.update(Message::Told(Told::Lost), &mut desk);

        assert_eq!(greeter.word().unwrap().tone, Tone::Danger);
    }

    fn on_a_screen(greeter: Greeter) -> Offscreen<Greeter> {
        let mut window =
            Offscreen::of(greeter, &Settings::default(), Measure::like(1.0, 8.0, 17.0));

        window.is_sized(1920, 1080);
        window
    }

    fn strikes(window: &mut Offscreen<Greeter>, key: Key) {
        window.types(&KeyEvent::pressed(key, Modifiers::NONE));
    }

    fn tabs_to(window: &mut Offscreen<Greeter>, name: &str) {
        const MOST_STOPS: usize = 20;

        let mut passed = Vec::new();

        for held in [Modifiers::NONE, Modifiers::SHIFT] {
            for _ in 0..MOST_STOPS {
                window.types(&KeyEvent::pressed(Key::Tab, held));

                let focused = window.name_of_the_focused();

                if focused.as_deref() == Some(name) {
                    return;
                }

                passed.push(focused);
            }
        }

        panic!("{name} is not reached by Tab, only {passed:?}");
    }

    #[test]
    fn a_screen_reader_that_cannot_read_is_told_of_until_it_is_turned_off() {
        let (mut greeter, mut desk, _asked) = at_the_door(None);

        greeter.update(Message::Unread(Some(Unread::NoScreenReader)), &mut desk);

        let told = greeter.word().unwrap();

        assert_eq!(told.text, words::orca_is_not_installed());
        assert_eq!(told.tone, Tone::Warning);

        greeter.update(Message::Unread(None), &mut desk);

        assert!(greeter.word().is_none());
    }

    #[test]
    fn the_login_screen_is_read_and_worked_by_keys_alone() {
        let (greeter, _, asked) = at_the_door(None);
        let mut window = on_a_screen(greeter);

        window.check().assert_clean();

        let (greeter_with_keys, _, _) = at_the_door(None);
        let mut with_keys = on_a_screen(greeter_with_keys);

        with_keys.says(Message::Hands(vde_toolkit::wayland::ForTheHands::Keymap(
            vde_keys::stand_in::keymap("us"),
        )));
        with_keys.says(Message::TurnsTheKeys);
        with_keys.check().assert_clean();

        tabs_to(&mut window, "grace");
        strikes(&mut window, Key::Enter);

        assert_eq!(window.app().person().unwrap().name, "grace");

        tabs_to(&mut window, words::desktop_called("vde").as_str());
        strikes(&mut window, Key::Enter);
        tabs_to(&mut window, "plasma");
        strikes(&mut window, Key::Enter);

        assert_eq!(chosen(window.app()), "plasma");

        for letter in "word".chars() {
            window.types(&KeyEvent {
                text: letter.to_string(),
                ..KeyEvent::pressed(Key::Letter(letter), Modifiers::NONE)
            });
        }

        strikes(&mut window, Key::Enter);

        let attempt = attempted(&asked);

        assert_eq!(attempt.user, "grace");
        assert_eq!(attempt.desktop, "plasma");
        assert_eq!(attempt.password.reveal(), "word");
    }

    #[test]
    fn who_is_signed_in_is_said_so_beside_their_name_and_offered_no_desktop() {
        let (mut greeter, _, _asked) = at_the_door(None);

        assert!(!greeter.is_anybody_signed_in());

        let mut welcome = greeter.welcome.clone().unwrap();

        welcome.people[0].is_signed_in = true;
        greeter.welcome = Some(welcome);

        let Element::Several(_, row) = greeter.row_of_people() else {
            panic!("no row of people");
        };
        let beside_the_names: Vec<String> = row
            .into_iter()
            .filter_map(|part| match part {
                Element::Greeting(part) => match *part {
                    Greeting::Guest(shown) => Some(shown.about),
                    _ => None,
                },
                _ => None,
            })
            .collect();

        assert!(greeter.is_anybody_signed_in());
        assert_eq!(beside_the_names, [words::signed_in(), "", ""]);
        assert!(!format!("{:?}", greeter.before()).contains(&words::desktop_called("plasma")));

        greeter.choose(1);

        assert!(format!("{:?}", greeter.before()).contains(&words::desktop_called("vde")));
    }

    #[test]
    fn turning_off_while_somebody_is_signed_in_is_said_and_asked_first() {
        let (mut greeter, mut desk, _asked) = at_the_door(None);
        let said = |greeter: &Greeter| format!("{:?}", greeter.leaf_of_ends().view);
        let mut welcome = greeter.welcome.clone().unwrap();

        welcome.people[2].is_signed_in = true;
        greeter.welcome = Some(welcome);
        greeter.update(Message::Ends(vec![Leaving::Sleep]), &mut desk);

        assert!(said(&greeter).contains(words::turn_off_from_their_session()));

        greeter.update(
            Message::Ends(vec![Leaving::Sleep, Leaving::Restart, Leaving::TurnOff]),
            &mut desk,
        );

        assert!(!said(&greeter).contains(words::turn_off_from_their_session()));
        assert!(!said(&greeter).contains(words::somebody_is_still_signed_in()));

        greeter.update(Message::End(Leaving::TurnOff), &mut desk);

        assert_eq!(greeter.asks_to_end, Some(Leaving::TurnOff));
        assert!(said(&greeter).contains(words::somebody_is_still_signed_in()));

        greeter.update(Message::KeepsOn, &mut desk);

        assert_eq!(greeter.asks_to_end, None);

        greeter.update(Message::End(Leaving::Restart), &mut desk);
        greeter.leaf_turned(POWER, false, &mut desk);

        assert_eq!(greeter.asks_to_end, None);
    }
}
