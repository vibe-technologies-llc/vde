use std::rc::Rc;

use vde_core::{Chord, Key, Modifiers, Secret};
use vde_toolkit::{
    Answer, App, Command, Desk, Element, Emblem, Heeded, Input, Place, Plea, SecretTyping, Text,
    Tick, Ticked, Tone,
    widgets::{Icon, Measure, Rect, Size as Letters},
};
use vde_words::common;
use vde_work::{Answered, Asker, Missed, Question, WantsAnAnswer};

use crate::{
    parts::{self, caps_lock_turned},
    words,
};

const FIELD: &str = "secret";

pub struct Answering {
    wants: WantsAnAnswer,
    typed: Secret,
    is_remembered: bool,
    is_revealed: bool,
    has_caps_lock: bool,
    says: Box<dyn Fn(&Answered)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Typed(Secret),
    Remember(bool),
    Reveal,
    CapsLock(bool),
    Answer,
    NotNow,
}

struct Field {
    unless_typed: &'static str,
    is_hidden: bool,
}

struct Shown {
    icon: Icon,
    title: String,
    about: Vec<String>,
    fingerprint: Option<(String, String)>,
    field: Option<Field>,
    denies: &'static str,
    grants: Option<&'static str>,
}

impl Field {
    fn hidden(unless_typed: &'static str) -> Self {
        Self {
            unless_typed,
            is_hidden: true,
        }
    }
}

impl Shown {
    fn asking(icon: Icon, title: String, field: Field, grants: &'static str) -> Self {
        Self {
            icon,
            title,
            about: Vec::new(),
            fingerprint: None,
            field: Some(field),
            denies: common::cancel(),
            grants: Some(grants),
        }
    }

    fn of(question: &Question, program: &str) -> Self {
        let passphrase = || Field::hidden(words::passphrase());
        let password = || Field::hidden(words::password());

        match question {
            Question::Passphrase { key } => Self {
                about: vec![key.clone()],
                ..Self::asking(
                    Icon::Key,
                    words::needs_the_passphrase(file_of(key), program),
                    passphrase(),
                    words::unlock(),
                )
            },

            Question::Password { person, host } => Self {
                about: vec![words::asks_for_it(program)],
                ..Self::asking(
                    Icon::Lock,
                    words::the_password_of(format!("{person}@{host}")),
                    password(),
                    words::sign_in(),
                )
            },

            Question::Pin { of } => Self::asking(
                Icon::Lock,
                words::needs_the_pin(of, program),
                Field::hidden(words::pin()),
                words::unlock(),
            ),

            Question::GitName { at } => Self {
                about: vec![at.clone()],
                ..Self::asking(
                    Icon::Person,
                    words::needs_your_name_for(host_of(at), program),
                    Field {
                        unless_typed: common::name(),
                        is_hidden: false,
                    },
                    words::sign_in(),
                )
            },

            Question::GitPassword { at } => Self {
                about: vec![at.clone()],
                ..Self::asking(
                    Icon::Lock,
                    words::needs_the_password_for(host_of(at), program),
                    password(),
                    words::sign_in(),
                )
            },

            Question::Sudo { person } => Self::asking(
                Icon::Shield,
                person.as_ref().map_or_else(
                    || words::needs_your_password(program),
                    |person| words::needs_the_password_of(person, program),
                ),
                password(),
                common::allow(),
            ),

            Question::UnknownHost {
                host,
                kind,
                fingerprint,
            } => Self {
                icon: Icon::Shield,
                title: words::does_not_know_yet(host, program),
                about: vec![words::connect_only_if().to_owned()],
                fingerprint: Some((words::fingerprint_of_the_kind(kind), fingerprint.clone())),
                field: None,
                denies: words::do_not_connect(),
                grants: Some(common::connect()),
            },

            Question::KeyUse { key, fingerprint } => Self {
                icon: Icon::Key,
                title: words::wants_to_use_the_key(key, program),
                about: Vec::new(),
                fingerprint: Some((words::fingerprint().to_owned(), fingerprint.clone())),
                field: None,
                denies: words::do_not_allow(),
                grants: Some(common::allow()),
            },

            Question::Touch { fingerprint } => Self {
                icon: Icon::Key,
                title: words::touch_your_security_key().to_owned(),
                about: vec![words::is_waiting_for_it(program)],
                fingerprint: Some((words::fingerprint().to_owned(), fingerprint.clone())),
                field: None,
                denies: common::close(),
                grants: None,
            },

            Question::FromAServer { server, said } => Self {
                about: vec![said.clone()],
                ..Self::asking(
                    Icon::Lock,
                    words::asks(server),
                    Field::hidden(words::answer_field()),
                    words::answer(),
                )
            },

            Question::Other { said } => Self {
                about: vec![said.clone()],
                ..Self::asking(
                    Icon::Lock,
                    words::asks(program),
                    Field::hidden(words::answer_field()),
                    words::answer(),
                )
            },

            Question::YesOrNo { said } => Self {
                icon: Icon::Info,
                title: words::asks(program),
                about: vec![said.clone()],
                fingerprint: None,
                field: None,
                denies: words::no(),
                grants: Some(words::yes()),
            },

            Question::Notice { said } => Self {
                icon: Icon::Info,
                title: words::says(program),
                about: vec![said.clone()],
                fingerprint: None,
                field: None,
                denies: common::close(),
                grants: None,
            },
        }
    }
}

impl Answering {
    pub fn new(wants: WantsAnAnswer, says: impl Fn(&Answered) + 'static) -> Self {
        let was_remembered = matches!(wants.missed, Some(Missed::Remembered | Missed::KeyChanged));

        Self {
            is_remembered: wants.can_be_remembered && was_remembered,
            wants,
            typed: Secret::default(),
            is_revealed: false,
            has_caps_lock: false,
            says: Box::new(says),
        }
    }

    fn program(&self) -> &str {
        match &self.wants.asker {
            Asker::Ssh => "SSH",
            Asker::Git => "git",
            Asker::Sudo => "sudo",
            Asker::Program { name, .. } => name,
        }
    }

    fn may_answer(&self) -> bool {
        Shown::of(&self.wants.question, self.program())
            .field
            .is_none()
            || !self.typed.is_empty()
    }

    fn asked(&self) -> Element<Message> {
        let shown = Shown::of(&self.wants.question, self.program());
        let asked_by = match &self.wants.asker {
            Asker::Program { name, path } => {
                let from = if path.is_empty() { name } else { path };

                Some(words::asked_by(from))
            }

            _ => None,
        };
        let missed = self.wants.missed.map(|missed| match missed {
            Missed::Typed => Element::went_wrong(words::that_was_not_it()),
            Missed::Remembered => Element::went_wrong(words::remembered_did_not_work()),
            Missed::KeyChanged => Element::warned(words::key_has_changed()),
        });
        let is_wrong = self
            .wants
            .missed
            .is_some_and(|missed| missed != Missed::KeyChanged);
        let fingerprint = shown.fingerprint.map(|(of, fingerprint)| {
            Element::close(vec![
                Element::Text(Text {
                    text: of,
                    size: Letters::Small,
                    tone: Tone::Faint,
                    is_bold: true,
                }),
                Element::Prose(Text {
                    text: fingerprint,
                    size: Letters::Code,
                    ..Text::default()
                }),
            ])
        });
        let has_a_field = shown.field.is_some();

        let field = shown.field.map(|field| {
            let typing = SecretTyping {
                key: FIELD.to_owned(),
                text: self.typed.clone(),
                unless_typed: field.unless_typed.to_owned(),
                icon: None,
                takes_the_keys: true,
                is_wide: true,
                is_hidden: field.is_hidden && !self.is_revealed,
                typed: Rc::new(Message::Typed),
                entered: self.may_answer().then_some(Message::Answer),
            };

            parts::password(
                typing,
                (is_wrong, false),
                field.is_hidden.then_some(Message::Reveal),
            )
        });
        let tick = self.wants.can_be_remembered.then(|| Tick {
            ticked: if self.is_remembered {
                Ticked::Yes
            } else {
                Ticked::No
            },
            text: words::remember_it().to_owned(),
            means: Some(Message::Remember(!self.is_remembered)),
        });
        let told = missed.or_else(|| parts::caps_lock(self.has_caps_lock && has_a_field));
        let grants = shown
            .grants
            .map(|grants| Answer::main(grants, self.may_answer().then_some(Message::Answer)));

        Plea {
            icon: shown.icon,
            heading: heading_of(&self.wants).to_owned(),
            emblem: Emblem::Sign(shown.icon),
            title: shown.title,
            about: shown.about.into_iter().chain(asked_by).collect(),
            within: fingerprint.into_iter().chain(field).chain(told).collect(),
            tick,
            answers: [Answer::quiet(shown.denies, Message::NotNow)]
                .into_iter()
                .chain(grants)
                .collect(),
            closes: Message::NotNow,
        }
        .into()
    }
}

impl App for Answering {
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

    fn is_a_question(&self) -> bool {
        Shown::of(&self.wants.question, self.program())
            .field
            .is_none()
    }

    fn is_worked_by_screen_readers(&self) -> bool {
        false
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
        let denies = Shown::of(&self.wants.question, self.program()).denies;

        vec![
            Command::new(Icon::Close, denies, Message::NotNow)
                .on(Chord::new(Modifiers::NONE, Key::Escape)),
        ]
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Typed(typed) => self.typed = typed,
            Message::CapsLock(is_on) => self.has_caps_lock = is_on,

            Message::Reveal => {
                self.is_revealed = !self.is_revealed;
                desk.give_the_keys_to_a_field(FIELD);
            }

            Message::Remember(is_so) => {
                self.is_remembered = is_so;
                desk.give_the_keys_to_a_field(FIELD);
            }

            Message::Answer => {
                if self.may_answer() {
                    (self.says)(&Answered {
                        said: std::mem::take(&mut self.typed),
                        is_remembered: self.is_remembered,
                    });
                    desk.close();
                }
            }

            Message::NotNow => {
                self.typed.clear();
                desk.close();
            }
        }
    }
}

fn heading_of(wants: &WantsAnAnswer) -> &'static str {
    let is_by_a_program = matches!(wants.asker, Asker::Program { .. });

    match &wants.question {
        Question::Passphrase { .. } if is_by_a_program => words::passphrase(),
        Question::Sudo { .. } if is_by_a_program => words::password(),
        Question::KeyUse { .. } if is_by_a_program => words::question(),
        Question::Passphrase { .. } | Question::KeyUse { .. } => words::ssh_key(),

        Question::Password { .. }
        | Question::GitName { .. }
        | Question::GitPassword { .. }
        | Question::FromAServer { .. } => words::sign_in(),

        Question::Pin { .. } => words::pin(),
        Question::Sudo { .. } => words::administrator_password(),
        Question::UnknownHost { .. } => words::unknown_server(),
        Question::Touch { .. } => words::security_key(),

        Question::YesOrNo { .. } | Question::Notice { .. } | Question::Other { .. } => {
            words::question()
        }
    }
}

fn file_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn host_of(url: &str) -> &str {
    let after = url.split_once("://").map_or(url, |(_, after)| after);
    let authority = after
        .split_once('/')
        .map_or(after, |(authority, _)| authority);
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);

    if host.is_empty() { url } else { host }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, channel};

    use vde_core::Secret;
    use vde_toolkit::{App, Desk, Keys, Wish};
    use vde_work::{Answered, Asker, Missed, Question, WantsAnAnswer};

    use super::{Answering, FIELD, Message, Shown, host_of};

    fn answering(wants: WantsAnAnswer) -> (Answering, Receiver<Answered>) {
        let (sender, said) = channel();
        let answering = Answering::new(wants, move |answered| {
            sender.send(answered.clone()).unwrap();
        });

        (answering, said)
    }

    fn wants(question: Question, can_be_remembered: bool) -> WantsAnAnswer {
        WantsAnAnswer {
            asker: Asker::Ssh,
            question,
            can_be_remembered,
            missed: None,
        }
    }

    fn passphrase() -> Question {
        Question::Passphrase {
            key: "/home/ada/.ssh/id_ed25519".to_owned(),
        }
    }

    #[test]
    fn what_is_typed_is_given_once_and_nothing_at_all_where_the_person_says_not_now() {
        let (mut answering, said) = answering(wants(passphrase(), true));
        let mut desk = Desk::default();

        answering.update(Message::Answer, &mut desk);

        assert!(said.try_recv().is_err());
        assert!(desk.wishes().is_empty());

        answering.update(Message::Typed(Secret::of("pass phrase")), &mut desk);
        answering.update(Message::NotNow, &mut desk);

        assert!(said.try_recv().is_err());
        assert!(answering.typed.is_empty());
        assert_eq!(desk.wishes(), [Wish::Close]);

        answering.update(Message::Typed(Secret::of("pass phrase")), &mut desk);
        answering.update(Message::Remember(true), &mut desk);

        assert_eq!(desk.wanted_keys(), Some(&Keys::Field(FIELD.to_owned())));

        answering.update(Message::Answer, &mut desk);

        assert_eq!(
            said.try_recv(),
            Ok(Answered {
                said: Secret::of("pass phrase"),
                is_remembered: true,
            })
        );
        assert!(answering.typed.is_empty());
    }

    #[test]
    fn remembering_is_off_at_first_and_on_where_what_was_remembered_failed() {
        for (missed, can_be_remembered, is_on) in [
            (None, true, false),
            (Some(Missed::Typed), true, false),
            (Some(Missed::Remembered), true, true),
            (Some(Missed::KeyChanged), true, true),
            (Some(Missed::Remembered), false, false),
        ] {
            let asked = WantsAnAnswer {
                missed,
                ..wants(passphrase(), can_be_remembered)
            };

            assert_eq!(answering(asked).0.is_remembered, is_on, "{missed:?}");
        }
    }

    #[test]
    fn a_question_of_yes_or_no_is_answered_by_its_button_alone() {
        let unknown = Question::UnknownHost {
            host: "files.example".to_owned(),
            kind: "ED25519".to_owned(),
            fingerprint: "SHA256:abc".to_owned(),
        };
        let (mut answering, said) = answering(wants(unknown, false));
        let mut desk = Desk::default();

        answering.update(Message::Answer, &mut desk);

        assert_eq!(said.try_recv(), Ok(Answered::default()));
    }

    #[test]
    fn a_program_that_is_no_tool_of_ours_is_named_and_no_other() {
        let asked = WantsAnAnswer {
            asker: Asker::Program {
                name: "fetch.py".to_owned(),
                path: "script:/home/ada/fetch.py".to_owned(),
            },
            ..wants(passphrase(), false)
        };
        let (answering, _) = answering(asked);
        let shown = format!("{:?}", answering.asked());

        assert!(shown.contains("fetch.py needs the passphrase"), "{shown}");
        assert!(shown.contains("script:/home/ada/fetch.py"), "{shown}");
        assert!(!shown.contains("SSH"), "{shown}");
        assert!(!shown.contains("Remember"), "{shown}");
    }

    #[test]
    fn a_title_says_who_asks_and_for_what() {
        let title = |question: Question, program: &str| Shown::of(&question, program).title;

        assert_eq!(
            title(passphrase(), "SSH"),
            "SSH needs the passphrase for the key id_ed25519"
        );
        assert_eq!(
            title(
                Question::Password {
                    person: "ada".to_owned(),
                    host: "files.example".to_owned(),
                },
                "SSH"
            ),
            "Password for ada@files.example"
        );
        assert_eq!(
            title(
                Question::GitPassword {
                    at: "https://ada@git.example:8443/team".to_owned(),
                },
                "git"
            ),
            "git needs the password for git.example:8443"
        );
        assert_eq!(host_of("cert:///etc/client.pem"), "cert:///etc/client.pem");
    }
}
