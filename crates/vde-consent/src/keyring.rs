use std::{collections::BTreeMap, rc::Rc, sync::Arc, thread};

use parking_lot::Mutex;
use vde_core::{Chord, Key as Pressed, Modifiers, Picture, Secret};
use vde_password::{Checker, People, waits_after};
use vde_toolkit::{
    Answer as Button, App, Command, Desk, Element, Heeded, Input, Item, Place, Plea, Post,
    SecretTyping, Tone,
    config::Settings,
    widgets::{Icon, Measure, Rect},
};
use vde_vault::{Error as VaultError, Line, Reply, Request, Stands, UNKNOWN_PROGRAM};
use vde_words::common;
use vde_work::{Doing, Given, WantsSecrets, WantsTheKeyring};

use crate::{
    dress_of,
    parts::{self, caps_lock_turned, emblem_of},
    words,
};

const SECRET: &str = "secret";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Known {
    name: Option<String>,
    pub picture: Option<Picture>,
}

pub type Programs = BTreeMap<String, Known>;

pub struct Reading {
    wants: WantsSecrets,
    programs: Programs,
    says: Box<dyn Fn(Given)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Known(Programs),
    Give(Given),
    Deny,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typed {
    TheLogin,
    TheFormer,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Came {
    Opened,
    Wrong,
    WantsTheFormer,
    NotVerified(String),
    Failed(String),
}

#[derive(Debug)]
pub enum Try {
    Password(Typed, Secret),
    Anew,
}

type Opens = fn(&Mutex<Option<Line>>, Try) -> Came;

pub struct Opening {
    wants: WantsTheKeyring,
    programs: Programs,
    line: Arc<Mutex<Option<Line>>>,
    opens: Opens,
    asks_for: Typed,
    is_new: bool,
    typed: Secret,
    is_tried: bool,
    is_revealed: bool,
    has_caps_lock: bool,
    wrong: u32,
    trouble: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Message {
    Known(Programs),
    Stands(Stands),
    Typed(Secret),
    Try,
    Anew,
    Came(Came),
    Reveal,
    CapsLock(bool),
    NotNow,
}

impl Known {
    pub fn called(&self) -> &str {
        self.name.as_deref().unwrap_or_else(|| words::a_program())
    }

    fn called_within_a_sentence(&self) -> &str {
        self.name
            .as_deref()
            .unwrap_or_else(|| words::a_program_within_a_sentence())
    }
}

impl Reading {
    pub fn new(wants: WantsSecrets, says: impl Fn(Given) + 'static) -> Self {
        Self {
            wants,
            programs: Programs::new(),
            says: Box::new(says),
        }
    }

    const fn says_yes_with(&self) -> Given {
        match self.wants.doing {
            Doing::TakesOver => Given::Always,
            Doing::Reads | Doing::Changes | Doing::Deletes => Given::Once,
        }
    }

    fn for_good(&self) -> Option<Button<Answer>> {
        let is_for_reading = self.wants.doing == Doing::Reads;

        (is_for_reading && self.wants.program != UNKNOWN_PROGRAM)
            .then(|| Button::quiet(words::always_allow(), Answer::Give(Given::Always)))
    }

    fn worded(&self) -> (String, &'static str, &'static str) {
        let known = |program: &str| self.programs.get(program).cloned().unwrap_or_default();
        let asker = known(&self.wants.program);
        let owner = known(self.wants.kept.first().map_or("", |kept| kept.by.as_str()));
        match (self.wants.doing, self.wants.kept.as_slice()) {
            (Doing::Changes, _) => (
                words::change_one(owner.called_within_a_sentence(), asker.called()),
                words::would_replace_the_secret(),
                words::allow_once(),
            ),

            (Doing::Deletes, _) => (
                words::delete_one(owner.called_within_a_sentence(), asker.called()),
                words::would_delete_the_secret(),
                common::delete(),
            ),

            (Doing::TakesOver, [_]) => (
                words::take_over_one(owner.called(), asker.called()),
                words::would_belong_to_the_app(),
                common::allow(),
            ),

            (Doing::TakesOver, several) => (
                words::take_over_several(several.len(), owner.called(), asker.called()),
                words::would_belong_to_the_app(),
                common::allow(),
            ),

            (Doing::Reads, [_]) => (
                words::read_one(owner.called_within_a_sentence(), asker.called()),
                words::would_see_the_secret(),
                words::allow_once(),
            ),

            (Doing::Reads, several) => (
                words::read_several(several.len(), asker.called()),
                words::would_see_the_secret(),
                words::allow_once(),
            ),
        }
    }

    fn asked(&self) -> Element<Answer> {
        let known = |program: &str| self.programs.get(program).cloned().unwrap_or_default();
        let asker = known(&self.wants.program);

        let (title, about, grants) = self.worded();
        let once = Answer::Give(self.says_yes_with());

        let grants = if self.wants.doing == Doing::Deletes {
            Button::deletes(grants, once)
        } else {
            Button::main(grants, Some(once))
        };
        let kept = self.wants.kept.iter().map(|kept| {
            let owner = known(&kept.by);

            Element::Item(Item {
                icon: owner.picture.is_none().then_some(Icon::Lock),
                about: words::kept_by(owner.called_within_a_sentence()),
                picture: owner.picture,
                text: kept.label.clone(),
                tone: Tone::Plain,
                is_chosen: false,
                means: None,
                menu: None,
            })
        });

        Plea {
            icon: Icon::Key,
            heading: words::saved_passwords().to_owned(),
            emblem: emblem_of(asker.picture.clone(), Icon::Lock),
            title,
            about: vec![about.to_owned()],
            within: kept.collect(),
            tick: None,
            answers: [Button::quiet(words::do_not_allow(), Answer::Deny)]
                .into_iter()
                .chain(self.for_good())
                .chain([grants])
                .collect(),
            closes: Answer::Deny,
        }
        .into()
    }
}

impl App for Reading {
    type Message = Answer;

    fn title(&self) -> String {
        words::consent().to_owned()
    }

    fn place(&self) -> Place {
        Place::Overlay
    }

    fn is_a_question(&self) -> bool {
        true
    }

    fn is_worked_by_screen_readers(&self) -> bool {
        false
    }

    fn settled(&mut self, settings: &Settings, desk: &mut Desk<Answer>) {
        let programs = self
            .wants
            .kept
            .iter()
            .map(|kept| kept.by.clone())
            .chain([self.wants.program.clone()])
            .collect();

        looked_up(programs, settings, desk.post(), Answer::Known);
    }

    fn view(&self) -> Element<Answer> {
        self.asked()
    }

    fn commands(&self) -> Vec<Command<Answer>> {
        vec![
            Command::new(Icon::Close, words::do_not_allow(), Answer::Deny)
                .on(Chord::new(Modifiers::NONE, Pressed::Escape)),
        ]
    }

    fn update(&mut self, message: Answer, desk: &mut Desk<Answer>) {
        match message {
            Answer::Known(programs) => self.programs = programs,
            Answer::Deny => desk.close(),

            Answer::Give(given) => {
                (self.says)(given);
                desk.close();
            }
        }
    }
}

impl Opening {
    pub fn new(wants: WantsTheKeyring, opens: Opens) -> Self {
        Self {
            wants,
            programs: Programs::new(),
            line: Arc::default(),
            opens,
            asks_for: Typed::TheLogin,
            is_new: false,
            typed: Secret::default(),
            is_tried: false,
            is_revealed: false,
            has_caps_lock: false,
            wrong: 0,
            trouble: None,
        }
    }

    fn tries(&mut self, what: Try, desk: &Desk<Message>) {
        if self.is_tried {
            return;
        }

        self.is_tried = true;
        self.trouble = None;

        let (line, opens, post) = (Arc::clone(&self.line), self.opens, desk.post());
        let waits = waits_after(self.wrong);

        thread::spawn(move || {
            let came = opens(&line, what);

            if came == Came::Wrong {
                thread::sleep(waits);
            }

            post.send(Message::Came(came))
        });
    }

    fn came(&mut self, came: Came, desk: &mut Desk<Message>) {
        self.is_tried = false;

        match came {
            Came::Opened => desk.close(),

            Came::Wrong => {
                self.wrong += 1;
                self.trouble = Some(
                    match self.asks_for {
                        Typed::TheLogin => words::not_this_computers_password(),
                        Typed::TheFormer => words::not_the_former_password(),
                    }
                    .to_owned(),
                );
            }

            Came::WantsTheFormer => {
                self.asks_for = Typed::TheFormer;
                self.wrong = 0;
            }

            Came::NotVerified(why) => {
                eprintln!("vde-consent: the keyring is not opened: {why}");
                self.trouble = Some(words::keyring_not_verified().to_owned());
            }

            Came::Failed(why) => {
                eprintln!("vde-consent: the keyring is not opened: {why}");
                self.trouble = Some(words::keyring_cannot_be_opened().to_owned());
            }
        }
    }

    fn asked(&self) -> Element<Message> {
        let asker = self
            .programs
            .get(&self.wants.program)
            .cloned()
            .unwrap_or_default();
        let wants_the_former = self.asks_for == Typed::TheFormer;

        let (title, about, unless_typed) = if wants_the_former {
            (
                words::password_has_changed().to_owned(),
                words::type_the_former_one(),
                words::former_password(),
            )
        } else {
            (
                words::needs_the_keyring(asker.called()),
                if self.is_new {
                    words::keyring_is_new()
                } else {
                    words::keyring_opens_with_the_login()
                },
                words::password(),
            )
        };
        let may_try = !self.is_tried && !self.typed.is_empty();

        let typing = SecretTyping {
            key: SECRET.to_owned(),
            text: self.typed.clone(),
            unless_typed: unless_typed.to_owned(),
            icon: Some(Icon::Lock),
            takes_the_keys: true,
            is_wide: true,
            is_hidden: !self.is_revealed,
            typed: Rc::new(Message::Typed),
            entered: may_try.then_some(Message::Try),
        };
        let password = parts::password(
            typing,
            (self.trouble.is_some(), self.is_tried),
            Message::Reveal,
        );
        let trouble = self
            .trouble
            .as_ref()
            .map(|trouble| Element::went_wrong(trouble.clone()))
            .or_else(|| parts::caps_lock(self.has_caps_lock));

        Plea {
            icon: Icon::Key,
            heading: words::unlock_keyring().to_owned(),
            emblem: emblem_of(asker.picture, Icon::Lock),
            title,
            about: vec![about.to_owned()],
            within: [password].into_iter().chain(trouble).collect(),
            tick: None,
            answers: [Button::quiet(common::cancel(), Message::NotNow)]
                .into_iter()
                .chain(
                    wants_the_former
                        .then(|| Button::quiet(words::start_a_new_keyring(), Message::Anew)),
                )
                .chain([
                    Button::main(words::unlock(), may_try.then_some(Message::Try))
                        .busy_if(self.is_tried),
                ])
                .collect(),
            closes: Message::NotNow,
        }
        .into()
    }
}

impl App for Opening {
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
        let (line, post) = (Arc::clone(&self.line), desk.post());

        thread::spawn(move || {
            let mut here = line.lock();

            match Line::here().and_then(|mut line| {
                let reply = line.asks(&Request::Stands)?;

                Ok((line, reply))
            }) {
                Ok((line, Reply::Stands(stands))) => {
                    *here = Some(line);
                    post.send(Message::Stands(stands))
                }

                Ok(_) => false,
                Err(error) => post.send(Message::Came(unreached(&error))),
            }
        });
    }

    fn settled(&mut self, settings: &Settings, desk: &mut Desk<Message>) {
        looked_up(
            vec![self.wants.program.clone()],
            settings,
            desk.post(),
            Message::Known,
        );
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
                .on(Chord::new(Modifiers::NONE, Pressed::Escape)),
        ]
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Known(programs) => self.programs = programs,
            Message::Stands(stands) if stands.is_open => desk.close(),

            Message::Stands(stands) => {
                self.is_new = stands.is_new;

                if stands.wants_the_former_password {
                    self.asks_for = Typed::TheFormer;
                }
            }

            Message::Typed(typed) => self.typed = typed,
            Message::CapsLock(is_on) => self.has_caps_lock = is_on,

            Message::Reveal => {
                self.is_revealed = !self.is_revealed;
                desk.give_the_keys_to_a_field(SECRET);
            }

            Message::Try => {
                let typed = std::mem::take(&mut self.typed);

                self.tries(Try::Password(self.asks_for, typed), desk);
            }

            Message::Anew => self.tries(Try::Anew, desk),
            Message::Came(came) => self.came(came, desk),

            Message::NotNow => {
                self.typed.clear();
                desk.close();
            }
        }
    }
}

pub fn opened_here(line: &Mutex<Option<Line>>, what: Try) -> Came {
    let mut line = line.lock();

    let line = match line.take().map_or_else(Line::here, Ok) {
        Ok(reached) => line.insert(reached),
        Err(error) => return unreached(&error),
    };

    match what {
        Try::Anew => told(line, &Request::BeginsAnew),

        Try::Password(typed, password) => {
            let is_checked = typed == Typed::TheLogin;

            if is_checked {
                match is_the_login(&password) {
                    Ok(true) => {}
                    Ok(false) => return Came::Wrong,
                    Err(error) => return Came::Failed(error.to_string()),
                }
            }

            let recipe = match line.asks(&Request::Stands) {
                Ok(Reply::Stands(stands)) => stands.recipe,
                Ok(_) => return Came::Failed("an answer to something else came".to_owned()),
                Err(error) => return Came::Failed(error.to_string()),
            };

            match recipe.makes(&password) {
                Ok(key) => match told(
                    line,
                    &Request::Opens {
                        recipe,
                        key,
                        is_checked,
                    },
                ) {
                    Came::Wrong if is_checked => Came::WantsTheFormer,
                    came => came,
                },

                Err(error) => Came::Failed(error.to_string()),
            }
        }
    }
}

fn unreached(error: &VaultError) -> Came {
    let why = error.to_string();

    match error {
        VaultError::AnotherAtTheDoor { .. } | VaultError::DoorNotKnown { .. } => {
            Came::NotVerified(why)
        }

        _ => Came::Failed(why),
    }
}

fn told(line: &mut Line, request: &Request) -> Came {
    match line.asks(request) {
        Ok(Reply::Done) => Came::Opened,
        Ok(Reply::WrongKey) => Came::Wrong,
        Ok(Reply::Failed { why }) => Came::Failed(why),
        Ok(_) => Came::Failed("an answer to something else came".to_owned()),
        Err(error) => Came::Failed(error.to_string()),
    }
}

fn is_the_login(password: &Secret) -> vde_password::Result<bool> {
    Checker::found()?.is_right(&People::who_runs_this()?.name, password)
}

pub fn looked_up<M: Send + 'static>(
    programs: Vec<String>,
    settings: &Settings,
    post: Post<M>,
    means: fn(Programs) -> M,
) {
    const SIDE: u32 = 76;

    let dress = dress_of(settings);

    thread::spawn(move || {
        let entries = vde_programs::all();
        let known = programs
            .into_iter()
            .map(|program| {
                let (entry, name) = vde_programs::kept_by(&entries, &program);
                let picture = entry
                    .and_then(|entry| entry.icon.as_deref())
                    .and_then(|icon| vde_programs::icon_of(icon, &dress, SIDE));

                (program, Known { name, picture })
            })
            .collect();

        post.send(means(known))
    });
}

#[cfg(test)]
mod tests {
    use std::{sync::mpsc::channel, time::Duration};

    use vde_core::Secret;
    use vde_toolkit::{App, Desk, Wish};
    use vde_vault::UNKNOWN_PROGRAM;
    use vde_work::{Doing, Given, KeptSecret, WantsSecrets, WantsTheKeyring};

    use super::{Answer, Came, Message, Opening, Reading, Try, Typed, unreached};

    const PATIENCE: Duration = Duration::from_secs(10);

    fn opening() -> Opening {
        Opening::new(WantsTheKeyring::default(), |_, what| match what {
            Try::Anew => Came::Opened,
            Try::Password(typed, password) => match (typed, password.reveal()) {
                (Typed::TheLogin, "changed") => Came::WantsTheFormer,
                (Typed::TheLogin, "right") | (Typed::TheFormer, "former") => Came::Opened,
                _ => Came::Wrong,
            },
        })
    }

    fn types(opening: &mut Opening, password: &str, desk: &mut Desk<Message>) {
        opening.update(Message::Typed(Secret::of(password)), desk);
        opening.update(Message::Try, desk);

        assert!(opening.typed.is_empty());

        let came = desk.next_posted(PATIENCE).expect("an answer");

        opening.update(came, desk);
    }

    #[test]
    fn leave_to_read_is_said_once_and_only_when_it_is_given() {
        let (sender, said) = channel();
        let wants = WantsSecrets {
            program: "/usr/bin/gh".to_owned(),
            kept: vec![KeptSecret::default()],
            ..WantsSecrets::default()
        };

        let mut reading = Reading::new(wants, move |given| sender.send(given).unwrap());
        let mut desk = Desk::default();

        reading.update(Answer::Deny, &mut desk);

        assert!(said.try_recv().is_err());

        reading.update(Answer::Give(Given::Always), &mut desk);

        assert_eq!(said.try_recv(), Ok(Given::Always));
        assert_eq!(desk.wishes(), [Wish::Close, Wish::Close]);
    }

    #[test]
    fn a_program_that_cannot_be_told_is_not_offered_to_read_for_good() {
        let asking = |program: &str, doing| {
            let wants = WantsSecrets {
                program: program.to_owned(),
                doing,
                kept: vec![KeptSecret::default()],
            };

            Reading::new(wants, |_| ()).for_good()
        };

        assert!(asking("/usr/bin/gh", Doing::Reads).is_some());
        assert!(asking("/usr/bin/gh", Doing::Changes).is_none());
        assert!(asking("/usr/bin/gh", Doing::Deletes).is_none());
        assert!(asking(UNKNOWN_PROGRAM, Doing::Reads).is_none());
    }

    #[test]
    fn the_question_says_what_the_program_will_do() {
        for (doing, said) in [
            (Doing::Reads, "wants to read a password saved by"),
            (Doing::Changes, "wants to change a password saved by"),
            (Doing::Deletes, "wants to delete a password saved by"),
            (Doing::TakesOver, "wants to use a password saved by"),
        ] {
            let wants = WantsSecrets {
                program: "/usr/bin/gh".to_owned(),
                doing,
                kept: vec![KeptSecret::default()],
            };
            let (asked, ..) = Reading::new(wants, |_| ()).worded();

            assert!(asked.contains(said), "{asked}");
        }
    }

    #[test]
    fn what_a_program_takes_over_is_its_own_for_good_and_nothing_else_is() {
        for (doing, given) in [
            (Doing::Reads, Given::Once),
            (Doing::Changes, Given::Once),
            (Doing::Deletes, Given::Once),
            (Doing::TakesOver, Given::Always),
        ] {
            let wants = WantsSecrets {
                doing,
                ..WantsSecrets::default()
            };
            let reading = Reading::new(wants, |_| ());

            assert_eq!(reading.says_yes_with(), given);
            assert_eq!(reading.for_good().is_some(), doing == Doing::Reads);
        }
    }

    #[test]
    fn a_keyring_that_somebody_else_answers_for_is_told_of_plainly() {
        let (mut opening, mut desk) = (opening(), Desk::default());
        let another = vde_vault::Error::AnotherAtTheDoor {
            path: "/run/user/1000/vde-secrets".into(),
        };

        opening.update(Message::Came(unreached(&another)), &mut desk);

        assert!(
            opening
                .trouble
                .as_deref()
                .is_some_and(|said| said.contains("your password was not sent"))
        );
        assert!(desk.wishes().is_empty());
    }

    #[test]
    fn a_wrong_password_is_told_and_the_right_one_opens_and_closes_the_window() {
        let (mut opening, mut desk) = (opening(), Desk::default());

        types(&mut opening, "wrong", &mut desk);

        assert_eq!(opening.trouble.as_deref(), Some("Wrong login password."));
        assert!(desk.wishes().is_empty());

        types(&mut opening, "right", &mut desk);

        assert_eq!(opening.trouble, None);
        assert_eq!(desk.wishes(), [Wish::Close]);
    }

    #[test]
    fn after_a_new_password_the_former_one_is_asked_for_or_a_new_keyring_begun() {
        let (mut opening, mut desk) = (opening(), Desk::default());

        types(&mut opening, "changed", &mut desk);

        assert_eq!(opening.asks_for, Typed::TheFormer);
        assert!(desk.wishes().is_empty());

        types(&mut opening, "changed", &mut desk);

        assert_eq!(opening.trouble.as_deref(), Some("Wrong old password."));

        types(&mut opening, "former", &mut desk);

        assert_eq!(desk.wishes(), [Wish::Close]);
    }

    #[test]
    fn debug_of_a_message_says_nothing_of_the_password() {
        let shown = format!("{:?}", Message::Typed(Secret::of("hunter2")));

        assert!(!shown.contains("hunter2"));
    }
}
