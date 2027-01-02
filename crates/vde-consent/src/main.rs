mod by_key;
mod closing;
mod error;
mod keyring;
mod keys;
mod leave;
mod parts;
#[cfg(test)]
mod pictures;
mod question;
mod region;
mod seeing;
mod share;
mod tunnel;
mod vpn_secrets;
mod wanting;
mod web;
mod words;

use std::{
    env, io,
    process::ExitCode,
    rc::Rc,
    sync::mpsc::{Receiver, channel},
    thread,
};

use rustix::process::{Signal, set_parent_process_death_signal};
use vde_core::{Chord, Key, Modifiers, Picture, Secret};
use vde_password::Pam;
use vde_programs::Dress;
use vde_proof::AskedOfAKey;
use vde_status::{
    Consent, Heard, KeyStands, KeyWink, Mood, Person, Reply, VpnSignIn, WebSignIn, keep_the_tunnels,
};
use vde_toolkit::{
    Answer, App, Area, Command, Desk, Drawn, Element, Emblem, Ground, Heeded, Input, Menus, Place,
    Plea, Post, Room, SecretTyping, Text, Tone,
    config::Settings,
    theme::Appearance,
    wayland::OpenWindows,
    widgets::{Entry, Icon, Measure, Rect, Size},
};
use vde_words::common;
use vde_work::{
    Answered, Closes, Given, GivenKeys, Granted, Lasting, Leave, Shared, Sharing, Silent,
    WantsAnAnswer, WantsKeys, WantsPowers, WantsSecrets, WantsTheKeyring, WantsToSee,
};

use crate::{
    by_key::ByKey,
    error::{Error, Result},
    parts::{caps_lock_turned, letters_of},
};

const SECRET: &str = "secret";

struct Asking {
    about: String,
    program: Option<String>,
    asker: Option<String>,
    picture: Option<Picture>,
    people: Vec<Person>,
    waiting_for: Option<u32>,
    person: usize,
    has_chosen: bool,
    reply: Reply,
    heard: Option<Receiver<Heard>>,
    waits_for_a_touch: bool,
    is_shown: bool,
    finger: Option<Finger>,
    by_key: ByKey,
    was_the_key_refused: bool,
    wants: Option<(String, bool)>,
    typed: Secret,
    said: String,
    is_wrong: bool,
    is_revealed: bool,
    is_checking: bool,
    is_ready: bool,
    prefers_typing: bool,
    has_caps_lock: bool,
    is_over: bool,
}

enum Asked {
    Polkit(Box<Consent>),
    Vpn(Box<VpnSignIn>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ForAFinger {
    Waits,
    Missed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Finger {
    stands: ForAFinger,
    called: Option<String>,
}

#[derive(Clone, Debug)]
enum Message {
    Heard(Heard),
    OfTheKey(u32, KeyWink),
    UseTheKey,
    UseThePassword,
    SessionIsLocked(bool),
    Known(String, Option<Picture>),
    Typed(Secret),
    Answer,
    As(usize),
    Reveal,
    PreferTyping,
    CapsLock(bool),
    NotNow,
}

impl Asking {
    fn new(consent: Consent, waits_for_a_touch: bool) -> Self {
        Self {
            about: consent.about,
            program: consent.program.clone(),
            asker: consent.program,
            picture: None,
            people: consent.people,
            waiting_for: consent.waiting_for,
            person: 0,
            has_chosen: false,
            reply: consent.reply,
            heard: Some(consent.heard),
            waits_for_a_touch,
            is_shown: false,
            finger: None,
            by_key: ByKey::of_the_system(),
            was_the_key_refused: false,
            wants: None,
            typed: Secret::default(),
            said: String::new(),
            is_wrong: false,
            is_revealed: false,
            is_checking: false,
            is_ready: false,
            prefers_typing: false,
            has_caps_lock: false,
            is_over: false,
        }
    }

    fn hear(&mut self, heard: Heard, desk: &mut Desk<Message>) {
        match heard {
            Heard::People(people) => {
                let current = self.people.get(self.person).map(Person::number);
                let has_interacted = self.has_chosen || !self.typed.is_empty() || self.is_checking;

                self.people = people;
                self.waiting_for = None;

                if let Some(current) = current {
                    if !has_interacted
                        && let Some(first) = self.people.first()
                        && first.number() != current
                    {
                        self.person = 0;
                        self.reply.answers_as(first.clone());
                        self.wants = None;
                        self.finger = None;
                        self.said.clear();
                        self.is_wrong = false;
                        self.is_ready = false;
                    } else if let Some(place) = self
                        .people
                        .iter()
                        .position(|person| person.number() == current)
                    {
                        self.person = place;
                    } else {
                        self.person = 0;
                    }
                } else {
                    self.person = 0;
                }
            }

            Heard::Wants { asked, is_secret } => {
                let was_typed_ahead = self.finger.take().is_some() && is_secret;

                if !was_typed_ahead {
                    self.typed.clear();
                }

                self.wants = Some((asked, is_secret));
                self.is_checking = false;

                if is_secret && self.by_key.has_answered() {
                    self.is_ready = false;
                    self.answers_by_the_key();
                } else if std::mem::take(&mut self.is_ready) && was_typed_ahead {
                    self.answer();
                }
            }

            Heard::Says(said) => match AskedOfAKey::heard(&said) {
                Some(asked) => self.asks_the_keys(asked, desk.post()),
                None => self.hears_said(said, ForAFinger::Waits),
            },

            Heard::Warns(said) => self.hears_said(said, ForAFinger::Missed),

            Heard::Wrong => {
                self.typed.clear();
                self.by_key.stops();
                self.is_wrong = !self.was_the_key_refused;
                self.is_checking = false;
                self.is_ready = false;
            }

            Heard::Unreachable(why) => {
                self.typed.clear();
                self.by_key.stops();
                self.finger = None;
                self.wants = None;
                self.is_wrong = false;
                self.is_checking = false;
                self.is_ready = false;
                self.said = words::nobody_to_ask(why);
            }

            Heard::AccountNotFound => {
                self.typed.clear();
                self.finger = None;
                self.wants = None;
                self.is_wrong = false;
                self.is_checking = false;
                self.is_ready = false;
                self.said = words::account_not_found().to_owned();
            }

            Heard::DirectorySilent => {
                self.typed.clear();
                self.finger = None;
                self.wants = None;
                self.is_wrong = false;
                self.is_checking = false;
                self.is_ready = false;
                self.said = words::directory_not_responding().to_owned();
            }

            Heard::Over => {
                self.typed.clear();
                self.by_key.stops();
                self.is_over = true;
                desk.close();
            }
        }
    }

    fn asks_the_keys(&mut self, asked: AskedOfAKey, post: Post<Message>) {
        let person = self.people.get(self.person);

        if let Some(person) = person.filter(|_| self.is_shown && !self.was_the_key_refused) {
            self.by_key.asks(&person.name, asked, move |round, wink| {
                post.send(Message::OfTheKey(round, wink));
            });
        }
    }

    fn hears_of_the_key(&mut self, round: u32, wink: KeyWink, desk: &mut Desk<Message>) {
        let asked_the_pin = self.by_key.asks_the_pin();

        self.by_key.hears(round, wink);

        if self.by_key.asks_the_pin() != asked_the_pin {
            self.typed.clear();
            self.is_revealed = false;
            desk.give_the_keys_to_a_field(SECRET);
        }

        if self.by_key.has_answered() && !self.is_checking {
            self.answers_by_the_key();
        }
    }

    fn answers_by_the_key(&mut self) {
        self.typed.clear();
        self.is_wrong = false;
        self.is_checking = true;

        if self.wants.is_none() {
            self.is_ready = true;
        } else if let Some(answer) = self.by_key.takes_its_answer() {
            self.wants = None;
            self.was_the_key_refused = true;
            self.said.clear();
            self.reply.secret(answer);
        }
    }

    fn uses_the_key(&mut self, is_so: bool, desk: &mut Desk<Message>) {
        self.by_key.uses_the_pin(is_so);
        self.prefers_typing = true;
        self.is_wrong = false;
        self.is_revealed = false;
        self.typed.clear();
        desk.give_the_keys_to_a_field(SECRET);
    }

    fn hears_said(&mut self, said: String, stands: ForAFinger) {
        if self.waits_for_a_touch && self.wants.is_none() && names_a_finger(&said) {
            let called =
                named_finger(&said).or_else(|| self.finger.take().and_then(|finger| finger.called));

            self.finger = Some(Finger { stands, called });
            self.said.clear();
        } else {
            self.said = said;
        }
    }

    fn shows(&mut self) {
        if !std::mem::replace(&mut self.is_shown, true) {
            self.reply.is_shown();
        }
    }

    fn the_session_is_locked(&mut self, is_locked: bool, desk: &mut Desk<Message>) {
        if !is_locked {
            self.shows();
        } else if self.is_shown && self.waits_for_a_touch {
            self.typed.clear();
            self.by_key.stops();
            self.reply.gives_up();
            self.is_over = true;
            desk.close();
        }
    }

    fn touched(&self) -> Option<Element<Message>> {
        let finger = self.finger.as_ref().filter(|_| !self.prefers_typing)?;

        Some(card(
            "finger",
            (Icon::Fingerprint, finger.stands == ForAFinger::Missed),
            words::touch_the_reader(),
            finger.called.clone(),
        ))
    }

    fn touched_key(&self) -> Option<Element<Message>> {
        let is_wanted = !self.prefers_typing || self.by_key.asks_the_pin();
        let shown = self.by_key.card().filter(|_| is_wanted)?;

        Some(card(
            "key",
            (Icon::Key, shown.has_missed),
            shown.text,
            shown.below,
        ))
    }

    fn may_answer(&self) -> bool {
        if self.by_key.asks_the_pin() {
            return !self.is_checking && self.by_key.may_try(&self.typed);
        }

        let is_ahead_of_the_reader =
            self.finger.is_some() && self.prefers_typing && !self.typed.is_empty();

        let may_be_empty = self.wants.as_ref().is_some_and(|(_, is_secret)| !is_secret);
        let is_wanted = self.wants.is_some() && (may_be_empty || !self.typed.is_empty());

        !self.is_checking && (is_wanted || is_ahead_of_the_reader)
    }

    fn answer(&mut self) {
        if self.by_key.asks_the_pin() {
            if self.may_answer() {
                self.by_key.tries(std::mem::take(&mut self.typed));
            }
        } else if self.wants.take().is_some() {
            self.by_key.stops();
            self.was_the_key_refused = false;
            self.is_wrong = false;
            self.is_checking = true;
            self.said.clear();
            self.reply.secret(std::mem::take(&mut self.typed));
        } else if self.may_answer() {
            self.is_wrong = false;
            self.is_checking = true;
            self.is_ready = true;
        }
    }

    fn answers_as(&mut self, person: usize) {
        if let Some(other) = self.people.get(person).filter(|_| person != self.person) {
            self.reply.answers_as(other.clone());
            self.person = person;
            self.has_chosen = true;
            self.wants = None;
            self.finger = None;
            self.by_key.stops();
            self.was_the_key_refused = false;
            self.typed.clear();
            self.said.clear();
            self.is_wrong = false;
            self.is_checking = false;
            self.is_ready = false;
        }
    }

    fn who(&self) -> Option<Element<Message>> {
        const FACE: f32 = 32.0;
        const BESIDE_THE_FACE: f32 = 4.0;
        const LIT: f32 = 6.0;

        let Some(person) = self.people.get(self.person) else {
            let number = self.waiting_for?;
            let told = Element::close(vec![
                Element::text(words::user_numbered(number)),
                Element::Text(Text {
                    text: words::administrator().to_owned(),
                    size: Size::Small,
                    tone: Tone::Faint,
                    is_bold: false,
                }),
            ]);
            let row = Element::row(vec![
                Element::Around(
                    Room {
                        after: BESIDE_THE_FACE,
                        ..Room::default()
                    },
                    Box::new(Element::emblem(Emblem::Sign(Icon::Person), FACE)),
                ),
                told,
            ]);

            return Some(row);
        };
        let can_be_another = self.people.len() > 1;
        let role = if person.called != person.name {
            words::administrator_as(&person.name)
        } else {
            words::administrator().to_owned()
        };

        let told = Element::close(vec![
            Element::text(person.called.clone()),
            Element::Text(Text {
                text: role,
                size: Size::Small,
                tone: Tone::Faint,
                is_bold: false,
            }),
        ]);
        let chevron = Element::Drawn(Drawn {
            wide: Some(13.0),
            tall: 13.0,
            draw: Rc::new(|whole, on| {
                on.icon_within(whole, 13.0, Icon::Down, on.wear.faint, on.wear.ground);
            }),
        });

        let row = Element::row(
            [
                Element::Around(
                    Room {
                        after: BESIDE_THE_FACE,
                        ..Room::default()
                    },
                    Box::new(Element::emblem(
                        Emblem::Letters(letters_of(&person.called)),
                        FACE,
                    )),
                ),
                told,
            ]
            .into_iter()
            .chain(can_be_another.then_some(Element::Spread))
            .chain(can_be_another.then_some(chevron))
            .collect(),
        );

        let names: Vec<(String, String)> = self
            .people
            .iter()
            .map(|person| {
                let about = if person.called != person.name {
                    person.name.clone()
                } else {
                    String::new()
                };

                (person.called.clone(), about)
            })
            .collect();
        let chosen = self.person;

        let menu: Menus<Message> = Rc::new(move || {
            let entries = names
                .iter()
                .enumerate()
                .map(|(place, (called, about))| Entry {
                    means: Message::As(place),
                    icon: if place == chosen {
                        Icon::Check
                    } else {
                        Icon::Blank
                    },
                    text: called.clone(),
                    about: about.clone(),
                    chords: Vec::new(),
                    marked: None,
                })
                .collect();

            vec![entries]
        });
        let area = Area {
            around: (LIT, 3.0),
            menu: can_be_another.then_some(menu),
            ..Area::of("person", row)
        };

        Some(Element::Around(
            Room {
                before: -LIT,
                after: -LIT,
                ..Room::default()
            },
            Box::new(area.into()),
        ))
    }

    fn password(&self) -> Element<Message> {
        let of_the_key = self
            .by_key
            .asks_the_pin()
            .then(|| (KeyStands::name_of_its_pin().to_owned(), true));
        let (asked, is_secret) = of_the_key
            .or_else(|| self.wants.clone())
            .unwrap_or_else(|| (words::password().to_owned(), true));

        let typing = SecretTyping {
            key: SECRET.to_owned(),
            text: self.typed.clone(),
            unless_typed: asked.trim_end_matches(':').to_owned(),
            icon: None,
            takes_the_keys: true,
            is_wide: true,
            is_hidden: is_secret && !self.is_revealed,
            typed: Rc::new(Message::Typed),
            entered: self.may_answer().then_some(Message::Answer),
        };

        let is_wrong = self.is_wrong || self.by_key.was_the_pin_wrong();
        let reveals = is_secret.then_some(Message::Reveal);

        parts::password(typing, (is_wrong, self.is_checking), reveals)
    }

    fn told(&self) -> Option<Element<Message>> {
        let has_missed = self
            .finger
            .as_ref()
            .is_some_and(|finger| finger.stands == ForAFinger::Missed);
        let of_the_key = self
            .by_key
            .told()
            .filter(|_| self.touched_key().is_none() && self.touched().is_none())
            .map(|told| match told.mood {
                Mood::Fails => Element::went_wrong(told.text),
                Mood::Warns => Element::warned(told.text),
                Mood::Offers | Mood::Plain => Element::prose(told.text, Tone::Faint),
            });

        if has_missed && !self.prefers_typing {
            Some(Element::went_wrong(words::finger_not_read()))
        } else if self.is_wrong {
            Some(Element::went_wrong(words::that_was_not_it()))
        } else if self.was_the_key_refused && !self.is_checking {
            Some(Element::went_wrong(words::security_key_not_accepted()))
        } else if self.is_ready && self.by_key.has_answered() {
            Some(Element::prose(
                words::key_checked_once_the_reader_gives_up(),
                Tone::Faint,
            ))
        } else if self.is_ready {
            Some(Element::prose(
                words::checked_once_the_reader_gives_up(),
                Tone::Faint,
            ))
        } else {
            of_the_key.or_else(|| parts::caps_lock(self.has_caps_lock))
        }
    }

    fn asked(&self) -> Element<Message> {
        let touched: Vec<Element<Message>> = self
            .touched()
            .into_iter()
            .chain(self.touched_key())
            .collect();
        let denies = Answer::quiet(common::cancel(), Message::NotNow);
        let by_the_key = self
            .by_key
            .offers_the_pin()
            .then(|| Answer::quiet(words::use_security_key(), Message::UseTheKey));
        let back = self
            .by_key
            .asks_the_pin()
            .then(|| Answer::quiet(words::use_password(), Message::UseThePassword));

        let answers = if touched.is_empty() {
            let allows = Answer::main(
                common::allow(),
                self.may_answer().then_some(Message::Answer),
            )
            .busy_if(self.is_checking);

            [denies]
                .into_iter()
                .chain(by_the_key)
                .chain(back)
                .chain([allows])
                .collect()
        } else {
            let typing =
                back.unwrap_or_else(|| Answer::quiet(words::use_password(), Message::PreferTyping));

            [denies]
                .into_iter()
                .chain(by_the_key)
                .chain([typing])
                .collect()
        };
        let said = (!self.said.is_empty()).then(|| Element::prose(self.said.clone(), Tone::Faint));
        let asks = if touched.is_empty() {
            vec![self.password()]
        } else {
            touched
        };

        Plea {
            icon: Icon::Shield,
            heading: if self.by_key.asks_the_pin() {
                words::security_key().to_owned()
            } else {
                words::administrator_password().to_owned()
            },
            emblem: parts::emblem_of(self.picture.clone(), Icon::Shield),
            title: match &self.program {
                Some(program) => words::named_wants_to_make_changes(program),
                None => words::program_wants_to_make_changes().to_owned(),
            },
            about: vec![self.about.clone()],
            within: self
                .who()
                .into_iter()
                .chain(asks)
                .chain(self.told())
                .chain(said)
                .collect(),
            tick: None,
            answers,
            closes: Message::NotNow,
        }
        .into()
    }

    fn look_for_the_picture(&self, settings: &Settings, post: Post<Message>) {
        const SIDE: u32 = 76;

        let Some(program) = self.asker.clone() else {
            return;
        };
        let dress = dress_of(settings);

        thread::spawn(move || {
            let entries = vde_programs::all();

            if let Some(entry) = vde_programs::of_a_window(&entries, &program) {
                let picture = entry
                    .icon
                    .as_deref()
                    .and_then(|icon| vde_programs::icon_of(icon, &dress, SIDE));

                post.send(Message::Known(entry.name.clone(), picture));
            }
        });
    }
}

impl App for Asking {
    type Message = Message;

    fn title(&self) -> String {
        words::consent().to_owned()
    }

    fn place(&self) -> Place {
        Place::Overlay
    }

    fn waits_for_an_answer(&self) -> bool {
        true
    }

    fn is_worked_by_screen_readers(&self) -> bool {
        false
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        let post = desk.post();

        if self.waits_for_a_touch {
            follow_the_lock(desk.post());
        } else {
            self.shows();
        }

        if let Some(heard) = self.heard.take() {
            thread::spawn(move || {
                heard
                    .into_iter()
                    .take_while(|heard| post.send(Message::Heard(heard.clone())))
                    .for_each(drop);
            });
        }
    }

    fn settled(&mut self, settings: &Settings, desk: &mut Desk<Message>) {
        self.look_for_the_picture(settings, desk.post());
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        _: Rect,
        _: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        if let Some(is_on) = caps_lock_turned(input, self.has_caps_lock) {
            desk.post().send(Message::CapsLock(is_on));
        }

        Heeded::Not
    }

    fn view(&self) -> Element<Message> {
        self.asked()
    }

    fn commands(&self) -> Vec<Command<Message>> {
        vec![
            Command::new(Icon::Close, common::cancel(), Message::NotNow)
                .on(Chord::new(Modifiers::NONE, Key::Escape)),
        ]
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Heard(heard) => self.hear(heard, desk),
            Message::OfTheKey(round, wink) => self.hears_of_the_key(round, wink, desk),
            Message::UseTheKey => self.uses_the_key(true, desk),
            Message::UseThePassword => self.uses_the_key(false, desk),
            Message::SessionIsLocked(is_locked) => self.the_session_is_locked(is_locked, desk),

            Message::Known(name, picture) => {
                self.program = Some(name);
                self.picture = picture;
            }

            Message::Typed(typed) => self.typed = typed,
            Message::Answer => self.answer(),
            Message::CapsLock(is_on) => self.has_caps_lock = is_on,

            Message::As(person) => {
                self.answers_as(person);
                desk.give_the_keys_to_a_field(SECRET);
            }

            Message::Reveal => {
                self.is_revealed = !self.is_revealed;
                desk.give_the_keys_to_a_field(SECRET);
            }

            Message::PreferTyping => self.prefers_typing = true,

            Message::NotNow => {
                self.typed.clear();
                desk.close();
            }
        }
    }
}

impl Drop for Asking {
    fn drop(&mut self) {
        if !self.is_over {
            self.reply.gives_up();
        }
    }
}

fn card(
    key: &str,
    (icon, has_missed): (Icon, bool),
    text: &str,
    below: Option<String>,
) -> Element<Message> {
    const SIDE: f32 = 32.0;
    const AFTER_THE_SIGN: f32 = 4.0;

    let sign = Element::Drawn(Drawn {
        wide: Some(SIDE),
        tall: SIDE,
        draw: Rc::new(move |whole, on| {
            let ink = if has_missed {
                on.wear.danger
            } else {
                on.wear.accent_ink
            };

            on.icon_within(whole, SIDE, icon, ink, on.wear.raised);
        }),
    });
    let below = below.map(|below| {
        Element::Text(Text {
            text: below,
            size: Size::Small,
            tone: Tone::Faint,
            is_bold: false,
        })
    });
    let told = [Element::text(text)].into_iter().chain(below).collect();

    let row = Element::row(vec![
        sign,
        Element::Around(
            Room {
                before: AFTER_THE_SIGN,
                ..Room::default()
            },
            Box::new(Element::close(told)),
        ),
    ]);

    Area {
        ground: Ground::Card,
        around: (12.0, 10.0),
        ..Area::of(key, row)
    }
    .into()
}

fn names_a_finger(said: &str) -> bool {
    const NAMES: [&str; 5] = ["finger", "palec", "palc", "إصبع", "بصم"];

    let said = said.to_lowercase();

    NAMES.iter().any(|name| said.contains(name))
}

fn named_finger(said: &str) -> Option<String> {
    const LONGEST: usize = 24;

    let (_, after) = said.split_once("your ")?;
    let (called, _) = after.split_once(" on ")?;
    let is_a_finger = called.ends_with("finger") || called.ends_with("thumb");
    let mut letters = called.chars();

    let first = letters.next()?;

    (is_a_finger && called.len() <= LONGEST).then(|| first.to_uppercase().chain(letters).collect())
}

fn follow_the_lock(post: Post<Message>) {
    match OpenWindows::watched() {
        Ok(windows) => {
            windows.tell(move |open| post.send(Message::SessionIsLocked(open.is_locked)));
        }

        Err(error) => {
            eprintln!("vde-consent: whether the session is locked is not seen: {error}");
            post.send(Message::Heard(Heard::Unreachable(error.to_string())));
        }
    }
}

pub fn dress_of(settings: &Settings) -> Dress {
    Dress {
        theme: settings.icons.theme.clone(),
        folders: settings.folders(),
        is_on_dark: settings.appearance == Appearance::Dark,
        accent: Some(settings.accent_on_dark()),
    }
}

fn main() -> ExitCode {
    if let Some(made) = vde_picture::makes_pictures(&vde_toolkit::render::Pages) {
        return made;
    }

    vde_toolkit::config::speak();
    vde_core::outcome("vde-consent", done())
}

fn done() -> Result<()> {
    if let Some(address) = env::args().nth(1).filter(|said| web::is_a_page(said)) {
        return web::opens(&address);
    }

    if env::args().nth(1).as_deref() == Some(Leave::ASKED_BY) {
        let leave =
            Leave::heard(io::stdin().lock()).map_err(|source| Error::NotAsked { source })?;
        let says = |granted: &Granted| {
            if let Err(error) = granted.told(io::stdout().lock()) {
                eprintln!("vde-consent: nobody heard that leave was given: {error}");
            }
        };

        return Ok(vde_toolkit::run(leave::Asking::new(leave, says))?);
    }

    if env::args().nth(1).as_deref() == Some(Silent::ASKED_BY) {
        if let Err(errno) = set_parent_process_death_signal(Some(Signal::TERM)) {
            eprintln!("vde-consent: the window stays when the question is called off: {errno}");
        }

        let silent =
            Silent::heard(io::stdin().lock()).map_err(|source| Error::NotAsked { source })?;
        let says = |closes: Closes| {
            if let Err(error) = closes.told(io::stdout().lock()) {
                eprintln!("vde-consent: nobody heard that the program is closed: {error}");
            }
        };

        return Ok(vde_toolkit::run(closing::Closing::new(silent, says))?);
    }

    if env::args().nth(1).as_deref() == Some(Sharing::ASKED_BY) {
        let sharing =
            Sharing::heard(io::stdin().lock()).map_err(|source| Error::NotAsked { source })?;
        let says = |shared: &Shared| {
            if let Err(error) = shared.told(io::stdout().lock()) {
                eprintln!("vde-consent: nobody heard what is shared: {error}");
            }
        };

        return Ok(vde_toolkit::run(share::Choosing::new(sharing, says))?);
    }

    if env::args().nth(1).as_deref() == Some(WantsKeys::ASKED_BY) {
        let wants =
            WantsKeys::heard(io::stdin().lock()).map_err(|source| Error::NotAsked { source })?;
        let taken = Settings::load().unwrap_or_default().keys;
        let says = |given: &GivenKeys| {
            if let Err(error) = given.told(io::stdout().lock()) {
                eprintln!("vde-consent: nobody heard which keys are given: {error}");
            }
        };

        return Ok(vde_toolkit::run(keys::Giving::new(wants, taken, says))?);
    }

    if env::args().nth(1).as_deref() == Some(WantsSecrets::ASKED_BY) {
        let wants =
            WantsSecrets::heard(io::stdin().lock()).map_err(|source| Error::NotAsked { source })?;
        let says = |given: Given| {
            if let Err(error) = given.told(io::stdout().lock()) {
                eprintln!("vde-consent: nobody heard that leave was given: {error}");
            }
        };

        return Ok(vde_toolkit::run(keyring::Reading::new(wants, says))?);
    }

    if env::args().nth(1).as_deref() == Some(WantsToSee::ASKED_BY) {
        let wants =
            WantsToSee::heard(io::stdin().lock()).map_err(|source| Error::NotAsked { source })?;
        let says = |given: Given| {
            if let Err(error) = given.told(io::stdout().lock()) {
                eprintln!("vde-consent: nobody heard that leave was given: {error}");
            }
        };

        return Ok(vde_toolkit::run(seeing::Seeing::new(wants, says))?);
    }

    if env::args().nth(1).as_deref() == Some(WantsPowers::ASKED_BY) {
        let wants =
            WantsPowers::heard(io::stdin().lock()).map_err(|source| Error::NotAsked { source })?;
        let says = |lasting: Lasting| {
            if let Err(error) = lasting.told(io::stdout().lock()) {
                eprintln!("vde-consent: nobody heard that leave was given: {error}");
            }
        };

        return Ok(vde_toolkit::run(wanting::Wanting::new(wants, says))?);
    }

    if env::args().nth(1).as_deref() == Some(WantsTheKeyring::ASKED_BY) {
        let wants = WantsTheKeyring::heard(io::stdin().lock())
            .map_err(|source| Error::NotAsked { source })?;

        return Ok(vde_toolkit::run(keyring::Opening::new(
            wants,
            keyring::opened_here,
        ))?);
    }

    if env::args().nth(1).as_deref() == Some(WantsAnAnswer::ASKED_BY) {
        if let Err(errno) = set_parent_process_death_signal(Some(Signal::TERM)) {
            eprintln!("vde-consent: the window stays when the question is called off: {errno}");
        }

        let wants = WantsAnAnswer::heard(io::stdin().lock())
            .map_err(|source| Error::NotAsked { source })?;
        let says = |answered: &Answered| {
            if let Err(error) = answered.told(io::stdout().lock()) {
                eprintln!("vde-consent: nobody heard the answer: {error}");
            }
        };

        return Ok(vde_toolkit::run(question::Answering::new(wants, says))?);
    }

    let this_program = env::current_exe().map_err(|source| Error::NotFound { source })?;
    let (asks, asked) = channel();
    let of_polkit = asks.clone();

    Consent::watched(move |consent| of_polkit.send(Asked::Polkit(Box::new(consent))).is_ok());
    VpnSignIn::watched(
        move |sign_in| asks.send(Asked::Vpn(Box::new(sign_in))).is_ok(),
        vpn_secrets::InTheKeyring,
        WebSignIn::opened_by(this_program),
    );
    keep_the_tunnels();

    for asked in asked {
        vde_toolkit::config::speak();

        match asked {
            Asked::Polkit(consent) => {
                let waits_for_a_touch = Pam::of_the_system().polkit_waits_for_a_touch();

                vde_toolkit::run(Asking::new(*consent, waits_for_a_touch))?;
            }

            Asked::Vpn(sign_in) => {
                if sign_in.over.try_recv().is_err() {
                    vde_toolkit::run(tunnel::SigningIn::new(*sign_in))?;
                }
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, Sender, channel};

    use vde_core::Secret;
    use vde_password::SecurityKey;
    use vde_proof::{AskedOfAKey, Challenge, Signed};
    use vde_status::{Heard, KeyRack, KeyStands, KeyWink, Person, Proves};
    use vde_toolkit::{App, Desk};

    use super::{Asking, ByKey, ForAFinger, Message};

    fn asking() -> (Asking, Desk<Message>) {
        let (_, heard): (Sender<Heard>, Receiver<Heard>) = channel();

        (
            Asking {
                about: "Do it".to_owned(),
                program: None,
                asker: None,
                picture: None,
                people: Vec::new(),
                waiting_for: None,
                person: 0,
                has_chosen: false,
                reply: vde_status::Reply::to_nobody(),
                heard: Some(heard),
                waits_for_a_touch: false,
                is_shown: false,
                finger: None,
                by_key: ByKey::of(KeyRack::default().keyholes(), |_| Vec::new()),
                was_the_key_refused: false,
                wants: None,
                typed: Secret::default(),
                said: String::new(),
                is_wrong: false,
                is_revealed: false,
                is_checking: false,
                is_ready: false,
                prefers_typing: false,
                has_caps_lock: false,
                is_over: false,
            },
            Desk::default(),
        )
    }

    #[test]
    fn debug_of_a_consent_message_says_nothing_of_the_password() {
        let message = Message::Typed(Secret::of("hunter2"));
        let shown = format!("{message:?}");

        assert!(!shown.contains("hunter2"));
        assert!(!shown.contains('7'));
    }

    #[test]
    fn what_is_typed_is_given_once_and_only_when_it_is_wanted() {
        let (mut asking, mut desk) = asking();

        asking.update(Message::Typed(Secret::of("secret")), &mut desk);
        asking.update(Message::Answer, &mut desk);

        assert_eq!(asking.typed.reveal(), "secret");

        let wants = Heard::Wants {
            asked: "Password:".to_owned(),
            is_secret: true,
        };

        asking.update(Message::Heard(wants), &mut desk);
        asking.update(Message::Typed(Secret::of("secret")), &mut desk);
        asking.update(Message::Answer, &mut desk);

        assert!(asking.typed.is_empty());
        assert_eq!(asking.wants, None);

        asking.update(Message::Typed(Secret::of("stale")), &mut desk);
        asking.update(Message::Heard(Heard::Wrong), &mut desk);

        assert!(asking.is_wrong);
        assert!(asking.typed.is_empty());

        asking.update(Message::Typed(Secret::of("called-off")), &mut desk);
        asking.update(Message::NotNow, &mut desk);

        assert!(asking.typed.is_empty());

        asking.update(Message::Typed(Secret::of("closed")), &mut desk);
        asking.update(Message::Heard(Heard::Over), &mut desk);

        assert!(asking.typed.is_empty());
    }

    fn stands(asking: &Asking) -> Option<ForAFinger> {
        asking.finger.as_ref().map(|finger| finger.stands)
    }

    fn says(asking: &mut Asking, desk: &mut Desk<Message>, heard: Heard) {
        asking.update(Message::Heard(heard), desk);
    }

    fn asks_for_the_password() -> Heard {
        Heard::Wants {
            asked: "Password:".to_owned(),
            is_secret: true,
        }
    }

    #[test]
    fn what_pam_says_of_a_finger_is_shown_as_a_sign_and_anything_else_as_it_was_said() {
        let (mut asking, mut desk) = asking();

        asking.waits_for_a_touch = true;

        for said in [
            "Place your right index finger on the fingerprint reader",
            "Wische mit dem Finger über den Leser",
            "Przyłóż palec do czytnika",
        ] {
            says(&mut asking, &mut desk, Heard::Says(said.to_owned()));

            assert_eq!(stands(&asking), Some(ForAFinger::Waits), "{said}");
            assert!(asking.said.is_empty());
        }

        says(
            &mut asking,
            &mut desk,
            Heard::Warns("Failed to match fingerprint".to_owned()),
        );

        assert_eq!(stands(&asking), Some(ForAFinger::Missed));

        says(
            &mut asking,
            &mut desk,
            Heard::Warns("The account is locked".to_owned()),
        );

        assert_eq!(asking.said, "The account is locked");
    }

    #[test]
    fn where_pam_takes_no_finger_its_words_stay_as_they_are() {
        let (mut asking, mut desk) = asking();

        says(
            &mut asking,
            &mut desk,
            Heard::Says("Place your finger on the reader".to_owned()),
        );

        assert_eq!(asking.finger, None);
        assert_eq!(asking.said, "Place your finger on the reader");
    }

    #[test]
    fn a_password_typed_while_the_finger_is_waited_for_is_kept_until_it_is_asked_for() {
        let (mut asking, mut desk) = asking();

        asking.waits_for_a_touch = true;
        says(
            &mut asking,
            &mut desk,
            Heard::Says("Place your finger on the reader".to_owned()),
        );
        asking.update(Message::Typed(Secret::of("ahead")), &mut desk);
        asking.update(Message::Answer, &mut desk);

        assert_eq!(asking.typed.reveal(), "ahead");

        says(&mut asking, &mut desk, asks_for_the_password());

        assert_eq!(asking.typed.reveal(), "ahead");
        assert_eq!(asking.finger, None);
    }

    #[test]
    fn a_password_allowed_ahead_of_the_reader_is_given_as_soon_as_it_is_asked_for() {
        let (mut asking, mut desk) = asking();

        asking.waits_for_a_touch = true;
        says(
            &mut asking,
            &mut desk,
            Heard::Says("Place your right index finger on the reader".to_owned()),
        );

        assert!(asking.touched().is_some());
        assert_eq!(
            asking
                .finger
                .as_ref()
                .and_then(|finger| finger.called.as_deref()),
            Some("Right index finger")
        );

        asking.update(Message::PreferTyping, &mut desk);

        assert!(asking.touched().is_none());

        asking.update(Message::Typed(Secret::of("ahead")), &mut desk);
        asking.update(Message::Answer, &mut desk);

        assert!(asking.is_checking);
        assert_eq!(asking.typed.reveal(), "ahead");

        says(&mut asking, &mut desk, asks_for_the_password());

        assert!(asking.is_checking);
        assert!(asking.typed.is_empty());
        assert_eq!(asking.wants, None);

        says(&mut asking, &mut desk, Heard::Wrong);

        assert!(asking.is_wrong && !asking.is_checking);
    }

    #[test]
    fn a_password_typed_ahead_is_never_left_in_a_field_that_shows_it() {
        let (mut asking, mut desk) = asking();

        asking.waits_for_a_touch = true;
        says(
            &mut asking,
            &mut desk,
            Heard::Says("Place your finger on the reader".to_owned()),
        );
        asking.update(Message::Typed(Secret::of("ahead")), &mut desk);
        says(
            &mut asking,
            &mut desk,
            Heard::Wants {
                asked: "Name:".to_owned(),
                is_secret: false,
            },
        );

        assert!(asking.typed.is_empty());
    }

    #[test]
    fn a_question_that_a_finger_could_answer_waits_while_the_session_is_locked() {
        let (mut asking, mut desk) = asking();

        asking.waits_for_a_touch = true;
        asking.update(Message::SessionIsLocked(true), &mut desk);

        assert!(!asking.is_shown);
        assert!(!asking.is_over);

        asking.update(Message::SessionIsLocked(false), &mut desk);

        assert!(asking.is_shown);
        assert!(!asking.is_over);

        asking.update(Message::Typed(Secret::of("typed")), &mut desk);
        asking.update(Message::SessionIsLocked(true), &mut desk);

        assert!(asking.typed.is_empty());
        assert!(asking.is_over);
    }

    #[test]
    fn nothing_is_answered_before_a_password_is_typed() {
        let (mut asking, mut desk) = asking();

        asking.update(
            Message::Heard(Heard::Wants {
                asked: "Password:".to_owned(),
                is_secret: true,
            }),
            &mut desk,
        );

        assert!(!asking.may_answer());

        asking.update(Message::Typed(Secret::of("secret")), &mut desk);

        assert!(asking.may_answer());
    }

    #[test]
    fn people_arriving_later_promote_only_before_the_user_types_or_picks() {
        let (mut asking, mut desk) = asking();
        let root = vde_status::Person::of("root".to_owned(), 0);
        let nora = vde_status::Person::called("nora".to_owned(), "Nora Lind".to_owned(), 60_123);
        let carl =
            vde_status::Person::called("carl".to_owned(), "Carl Meyer".to_owned(), 1_234_567_890);

        asking.people = vec![root.clone()];
        says(
            &mut asking,
            &mut desk,
            Heard::People(vec![nora.clone(), root.clone()]),
        );

        assert_eq!(asking.person, 0);
        assert_eq!(asking.people[asking.person], nora);

        asking.update(Message::Typed(Secret::of("half")), &mut desk);
        says(
            &mut asking,
            &mut desk,
            Heard::People(vec![carl.clone(), nora.clone(), root]),
        );

        assert_eq!(asking.person, 1);
        assert_eq!(asking.people[asking.person], nora);
        assert_eq!(asking.typed.reveal(), "half");
    }

    fn by_a_key(
        asking: &mut Asking,
        desk: &mut Desk<Message>,
    ) -> impl Fn(KeyWink) -> Message + use<> {
        asking.waits_for_a_touch = true;
        asking.is_shown = true;
        asking.people = vec![Person::of("ada".to_owned(), 1000)];
        asking.by_key = ByKey::of(KeyRack::default().keyholes(), |_| {
            vec![SecurityKey {
                credential: vec![1],
                point: [4; 65],
                asks_who: true,
                count: 0,
                added: 0,
                name: "Blue".to_owned(),
            }]
        });

        says(
            asking,
            desk,
            Heard::Says(AskedOfAKey(Challenge::of([3; 32])).said()),
        );

        let round = asking.by_key.round();

        move |wink| Message::OfTheKey(round, wink)
    }

    fn opens() -> KeyWink {
        KeyWink::Opens {
            credential: vec![1],
            count: 1,
            signed: Signed {
                credential: None,
                data: vec![1],
                signature: vec![2],
            },
        }
    }

    #[test]
    fn what_polkit_asks_of_a_key_is_never_shown_and_the_key_answers_in_place_of_the_password() {
        let (mut asking, mut desk) = asking();

        let of_the_key = by_a_key(&mut asking, &mut desk);

        assert!(asking.said.is_empty());

        says(&mut asking, &mut desk, asks_for_the_password());
        asking.update(
            of_the_key(KeyWink::Stands(KeyStands::Awaits(Proves::Touch))),
            &mut desk,
        );

        assert!(asking.touched_key().is_some());

        asking.update(of_the_key(opens()), &mut desk);

        assert!(asking.is_checking && !asking.is_ready);
        assert_eq!(asking.wants, None);

        says(&mut asking, &mut desk, Heard::Wrong);

        assert!(asking.was_the_key_refused && !asking.is_wrong && !asking.is_checking);

        says(
            &mut asking,
            &mut desk,
            Heard::Says(AskedOfAKey(Challenge::of([4; 32])).said()),
        );
        asking.update(
            of_the_key(KeyWink::Stands(KeyStands::Awaits(Proves::Touch))),
            &mut desk,
        );

        assert!(asking.touched_key().is_none());
    }

    #[test]
    fn a_key_that_answers_while_a_finger_is_waited_for_counts_as_soon_as_pam_asks() {
        let (mut asking, mut desk) = asking();

        let of_the_key = by_a_key(&mut asking, &mut desk);

        says(
            &mut asking,
            &mut desk,
            Heard::Says("Place your finger on the reader".to_owned()),
        );
        asking.update(of_the_key(opens()), &mut desk);

        assert!(asking.is_checking && asking.is_ready && asking.by_key.has_answered());

        says(&mut asking, &mut desk, asks_for_the_password());

        assert!(asking.is_checking && !asking.is_ready && !asking.by_key.has_answered());
        assert_eq!(asking.wants, None);
    }

    #[test]
    fn the_pin_of_a_key_is_never_taken_for_the_password_nor_the_password_for_a_pin() {
        let (mut asking, mut desk) = asking();

        let of_the_key = by_a_key(&mut asking, &mut desk);

        says(&mut asking, &mut desk, asks_for_the_password());
        asking.update(Message::Typed(Secret::of("half")), &mut desk);
        asking.update(of_the_key(KeyWink::Stands(KeyStands::WantsPin)), &mut desk);

        assert!(!asking.by_key.asks_the_pin());

        asking.update(Message::UseTheKey, &mut desk);

        assert!(asking.by_key.asks_the_pin() && asking.typed.is_empty());

        asking.update(Message::Typed(Secret::of("1234")), &mut desk);
        asking.update(Message::Answer, &mut desk);

        assert!(asking.typed.is_empty());
        assert!(asking.wants.is_some() && !asking.is_checking);

        asking.update(Message::Typed(Secret::of("1234")), &mut desk);
        asking.update(Message::UseThePassword, &mut desk);

        assert!(!asking.by_key.asks_the_pin() && asking.typed.is_empty());
    }

    #[test]
    fn a_locked_session_asks_no_key() {
        let (mut asking, mut desk) = asking();

        let of_the_key = by_a_key(&mut asking, &mut desk);

        asking.update(Message::SessionIsLocked(true), &mut desk);
        asking.update(of_the_key(KeyWink::Stands(KeyStands::WantsPin)), &mut desk);

        assert!(asking.is_over && !asking.by_key.offers_the_pin());
    }
}
