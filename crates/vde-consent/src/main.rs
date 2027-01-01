mod error;
mod keyring;
mod keys;
mod leave;
#[cfg(test)]
mod pictures;
mod question;
mod seeing;
mod share;
mod tunnel;
mod wanting;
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
use vde_status::{Consent, Heard, Person, Reply, VpnSignIn};
use vde_toolkit::{
    App, Command, Desk, Element, Item, Place, Plea, Post, SecretTyping, Text, Tone,
    config::Settings,
    darkened,
    theme::Appearance,
    wayland::OpenWindows,
    widgets::{Icon, Rect, Size, Sketch},
};
use vde_words::common;
use vde_work::{
    Answered, Given, GivenKeys, Granted, Lasting, Leave, Shared, Sharing, WantsAnAnswer, WantsKeys,
    WantsPowers, WantsSecrets, WantsTheKeyring, WantsToSee,
};

use crate::error::{Error, Result};

struct Asking {
    about: String,
    program: Option<String>,
    asker: Option<String>,
    picture: Option<Picture>,
    people: Vec<Person>,
    person: usize,
    reply: Reply,
    heard: Option<Receiver<Heard>>,
    waits_for_a_touch: bool,
    is_shown: bool,
    finger: Option<ForAFinger>,
    wants: Option<(String, bool)>,
    typed: Secret,
    said: String,
    is_wrong: bool,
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

#[derive(Clone, Debug)]
enum Message {
    Heard(Heard),
    SessionIsLocked(bool),
    Known(String, Option<Picture>),
    Typed(Secret),
    Answer,
    As(usize),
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
            person: 0,
            reply: consent.reply,
            heard: Some(consent.heard),
            waits_for_a_touch,
            is_shown: false,
            finger: None,
            wants: None,
            typed: Secret::default(),
            said: String::new(),
            is_wrong: false,
            is_over: false,
        }
    }

    fn hear(&mut self, heard: Heard, desk: &mut Desk<Message>) {
        match heard {
            Heard::Wants { asked, is_secret } => {
                let was_typed_ahead = self.finger.take().is_some() && is_secret;

                if !was_typed_ahead {
                    self.typed.clear();
                }

                self.wants = Some((asked, is_secret));
            }

            Heard::Says(said) => self.hears_said(said, ForAFinger::Waits),
            Heard::Warns(said) => self.hears_said(said, ForAFinger::Missed),

            Heard::Wrong => {
                self.typed.clear();
                self.is_wrong = true;
            }

            Heard::Unreachable(why) => {
                self.typed.clear();
                self.finger = None;
                self.wants = None;
                self.is_wrong = false;
                self.said = words::nobody_to_ask(why);
            }

            Heard::Over => {
                self.typed.clear();
                self.is_over = true;
                desk.close();
            }
        }
    }

    fn hears_said(&mut self, said: String, finger: ForAFinger) {
        if self.waits_for_a_touch && self.wants.is_none() && names_a_finger(&said) {
            self.finger = Some(finger);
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
            self.reply.gives_up();
            self.is_over = true;
            desk.close();
        }
    }

    fn touched(&self) -> Option<Element<Message>> {
        const BESIDE_THE_SIGN: f32 = 2.0;

        let (text, tone) = match self.finger? {
            ForAFinger::Waits => (words::touch_the_reader(), Tone::Plain),
            ForAFinger::Missed => (words::finger_not_read(), Tone::Warning),
        };

        let told = Element::close(vec![
            Element::toned(text, tone),
            Element::Text(Text {
                text: words::password_once_the_reader_gives_up().to_owned(),
                size: Size::Small,
                tone: Tone::Faint,
                is_bold: false,
            }),
        ]);

        Some(Element::row(vec![
            Element::around(BESIDE_THE_SIGN, 0.0, Element::icon(Icon::Fingerprint, None)),
            told,
        ]))
    }

    fn answer(&mut self) {
        if self.wants.take().is_some() {
            self.is_wrong = false;
            self.said.clear();
            self.reply.secret(std::mem::take(&mut self.typed));
        }
    }

    fn answers_as(&mut self, person: usize) {
        if let Some(other) = self.people.get(person).filter(|_| person != self.person) {
            self.reply.answers_as(other.clone());
            self.person = person;
            self.wants = None;
            self.finger = None;
            self.typed.clear();
            self.said.clear();
            self.is_wrong = false;
        }
    }

    fn who(&self) -> Vec<Element<Message>> {
        let item = |(place, person): (usize, &Person)| {
            Element::Item(Item {
                icon: Some(if place == self.person {
                    Icon::Check
                } else {
                    Icon::Minus
                }),
                picture: None,
                text: person.name.clone(),
                tone: Tone::Plain,
                about: String::new(),
                is_chosen: place == self.person,
                means: Some(Message::As(place)),
                menu: None,
            })
        };

        if self.people.len() > 1 {
            self.people.iter().enumerate().map(item).collect()
        } else {
            Vec::new()
        }
    }

    fn asked(&self) -> Element<Message> {
        let (asked, is_secret) = self
            .wants
            .clone()
            .unwrap_or_else(|| (words::password().to_owned(), true));

        let password = Element::Secret(SecretTyping {
            key: "secret".to_owned(),
            text: self.typed.clone(),
            unless_typed: asked.trim_end_matches(':').to_owned(),
            icon: Some(Icon::Lock),
            takes_the_keys: true,
            is_wide: true,
            is_hidden: is_secret,
            typed: Rc::new(Message::Typed),
            entered: self.wants.is_some().then_some(Message::Answer),
        });
        let wrong = self
            .is_wrong
            .then(|| Element::toned(words::that_was_not_it(), Tone::Danger));
        let said = (!self.said.is_empty()).then(|| Element::prose(self.said.clone(), Tone::Faint));

        Plea {
            icon: Icon::Shield,
            picture: self.picture.clone(),
            title: match &self.program {
                Some(program) => words::named_asks_for_the_password(program),
                None => words::program_asks_for_the_password().to_owned(),
            },
            about: vec![self.about.clone()],
            within: self
                .who()
                .into_iter()
                .chain(self.touched())
                .chain([password])
                .chain(wrong)
                .chain(said)
                .collect(),
            denies: (words::do_not_allow().to_owned(), Message::NotNow),
            also: None,
            grants: (
                common::allow().to_owned(),
                self.wants.is_some().then_some(Message::Answer),
            ),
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

    fn draw_what_is_behind(&self, whole: Rect, on: &mut Sketch<'_>) {
        darkened(whole, on);
    }

    fn view(&self) -> Element<Message> {
        const WIDE: f32 = 420.0;

        Element::column(vec![
            Element::Spread,
            Element::row(vec![
                Element::Spread,
                Element::at_most(WIDE, Element::card(self.asked())),
                Element::Spread,
            ]),
            Element::Spread,
        ])
    }

    fn commands(&self) -> Vec<Command<Message>> {
        vec![
            Command::new(Icon::Close, words::do_not_allow(), Message::NotNow)
                .on(Chord::new(Modifiers::NONE, Key::Escape)),
        ]
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Heard(heard) => self.hear(heard, desk),
            Message::SessionIsLocked(is_locked) => self.the_session_is_locked(is_locked, desk),

            Message::Known(name, picture) => {
                self.program = Some(name);
                self.picture = picture;
            }

            Message::Typed(typed) => self.typed = typed,
            Message::Answer => self.answer(),
            Message::As(person) => self.answers_as(person),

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

fn names_a_finger(said: &str) -> bool {
    const NAMES: [&str; 5] = ["finger", "palec", "palc", "إصبع", "بصم"];

    let said = said.to_lowercase();

    NAMES.iter().any(|name| said.contains(name))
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

    let (asks, asked) = channel();
    let of_polkit = asks.clone();

    Consent::watched(move |consent| of_polkit.send(Asked::Polkit(Box::new(consent))).is_ok());
    VpnSignIn::watched(move |sign_in| asks.send(Asked::Vpn(Box::new(sign_in))).is_ok());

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
    use vde_status::Heard;
    use vde_toolkit::{App, Desk};

    use super::{Asking, ForAFinger, Message};

    fn asking() -> (Asking, Desk<Message>) {
        let (_, heard): (Sender<Heard>, Receiver<Heard>) = channel();

        (
            Asking {
                about: "Do it".to_owned(),
                program: None,
                asker: None,
                picture: None,
                people: Vec::new(),
                person: 0,
                reply: vde_status::Reply::to_nobody(),
                heard: Some(heard),
                waits_for_a_touch: false,
                is_shown: false,
                finger: None,
                wants: None,
                typed: Secret::default(),
                said: String::new(),
                is_wrong: false,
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

            assert_eq!(asking.finger, Some(ForAFinger::Waits), "{said}");
            assert!(asking.said.is_empty());
        }

        says(
            &mut asking,
            &mut desk,
            Heard::Warns("Failed to match fingerprint".to_owned()),
        );

        assert_eq!(asking.finger, Some(ForAFinger::Missed));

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
}
