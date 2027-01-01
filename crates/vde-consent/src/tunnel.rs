use std::{rc::Rc, sync::mpsc::Receiver, thread};

use vde_core::{Chord, Key, Modifiers, Secret};
use vde_status::{VpnReply, VpnSignIn, Wanted};
use vde_toolkit::{
    Answer, App, Command, Desk, Element, Emblem, Place, Plea, SecretTyping, widgets::Icon,
};
use vde_words::common;

use crate::{parts, words};

pub struct SigningIn {
    name: String,
    said: Option<String>,
    wanted: Vec<Wanted>,
    typed: Vec<Secret>,
    is_again: bool,
    is_revealed: bool,
    trouble: Option<String>,
    reply: VpnReply,
    over: Option<Receiver<()>>,
}

#[derive(Clone, Debug)]
pub enum Message {
    Typed(usize, Secret),
    Reveal(usize),
    Answer,
    NotNow,
    Over,
}

impl SigningIn {
    pub fn new(sign_in: VpnSignIn) -> Self {
        Self {
            name: sign_in.name,
            said: sign_in.said,
            typed: vec![Secret::default(); sign_in.wanted.len()],
            wanted: sign_in.wanted,
            is_again: sign_in.is_again,
            is_revealed: false,
            trouble: sign_in.trouble,
            reply: sign_in.reply,
            over: Some(sign_in.over),
        }
    }

    fn may_answer(&self) -> bool {
        self.trouble.is_some()
            || !self.typed.is_empty() && self.typed.iter().all(|typed| !typed.is_empty())
    }

    fn field(&self, at: usize, wanted: &Wanted) -> Element<Message> {
        let label = label_of(wanted);
        let is_alone = self.wanted.len() == 1;

        let typing = SecretTyping {
            key: key_of(at),
            text: self.typed[at].clone(),
            unless_typed: if is_alone {
                label.clone()
            } else {
                String::new()
            },
            icon: Some(Icon::Lock),
            takes_the_keys: at == 0,
            is_wide: true,
            is_hidden: !wanted.is_shown() && !self.is_revealed,
            typed: Rc::new(move |typed| Message::Typed(at, typed)),
            entered: self.may_answer().then_some(Message::Answer),
        };
        let field = if wanted.is_shown() {
            Element::Secret(typing)
        } else {
            parts::password(typing, (self.is_again, false), Message::Reveal(at))
        };

        if is_alone {
            field
        } else {
            Element::close(vec![Element::label(label), field])
        }
    }

    fn asked(&self) -> Element<Message> {
        let fields = self
            .wanted
            .iter()
            .enumerate()
            .map(|(at, wanted)| self.field(at, wanted));
        let wrong = self
            .is_again
            .then(|| Element::went_wrong(words::that_was_not_it()));

        Plea {
            icon: Icon::Shield,
            heading: words::vpn().to_owned(),
            emblem: Emblem::Sign(Icon::Shield),
            title: match &self.trouble {
                Some(_) => words::not_signed_in_to(&self.name),
                None => words::sign_in_to(&self.name),
            },
            about: self.said.iter().chain(&self.trouble).cloned().collect(),
            within: fields.chain(wrong).collect(),
            tick: None,
            answers: vec![
                Answer::quiet(common::cancel(), Message::NotNow),
                Answer::main(
                    match &self.trouble {
                        Some(_) => words::try_again(),
                        None => common::connect(),
                    },
                    self.may_answer().then_some(Message::Answer),
                ),
            ],
            closes: Message::NotNow,
        }
        .into()
    }
}

impl App for SigningIn {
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

        if let Some(over) = self.over.take() {
            thread::spawn(move || {
                if over.recv().is_ok() {
                    post.send(Message::Over);
                }
            });
        }
    }

    fn view(&self) -> Element<Message> {
        self.asked()
    }

    fn commands(&self) -> Vec<Command<Message>> {
        let close = Command::new(Icon::Close, common::cancel(), Message::NotNow)
            .on(Chord::new(Modifiers::NONE, Key::Escape));
        let again = self.trouble.is_some().then(|| {
            Command::new(Icon::TurnBack, words::try_again(), Message::Answer)
                .on(Chord::new(Modifiers::NONE, Key::Enter))
        });

        again.into_iter().chain([close]).collect()
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Typed(at, typed) => {
                if let Some(field) = self.typed.get_mut(at) {
                    *field = typed;
                }
            }

            Message::Reveal(at) => {
                self.is_revealed = !self.is_revealed;
                desk.give_the_keys_to_a_field(key_of(at));
            }

            Message::Answer => {
                if self.may_answer() {
                    self.reply.give(std::mem::take(&mut self.typed));
                    desk.close();
                }
            }

            Message::NotNow | Message::Over => {
                self.typed.clear();
                desk.close();
            }
        }
    }
}

fn key_of(at: usize) -> String {
    format!("tunnel {at}")
}

fn label_of(wanted: &Wanted) -> String {
    match wanted {
        Wanted::Password => words::password().to_owned(),
        Wanted::KeyPassword => words::password_of_the_key().to_owned(),
        Wanted::ProxyPassword => words::password_of_the_proxy().to_owned(),
        Wanted::Code { .. } => words::code().to_owned(),
        Wanted::Named(name) => name.clone(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use vde_core::Secret;
    use vde_status::{VpnReply, VpnSignIn, Wanted};
    use vde_toolkit::{App, Desk};

    use super::{Message, SigningIn};

    fn signing_in(wanted: Vec<Wanted>) -> (SigningIn, Desk<Message>) {
        let sign_in = VpnSignIn {
            name: "Office".to_owned(),
            said: None,
            wanted,
            is_again: false,
            trouble: None,
            reply: VpnReply::to_nobody(),
            over: channel().1,
        };

        (SigningIn::new(sign_in), Desk::default())
    }

    #[test]
    fn it_is_answered_only_once_every_field_has_something_and_keeps_nothing_after() {
        let (mut asking, mut desk) =
            signing_in(vec![Wanted::Password, Wanted::Code { is_shown: false }]);

        asking.update(Message::Typed(0, Secret::of("opens")), &mut desk);

        assert!(!asking.may_answer());

        asking.update(Message::Answer, &mut desk);

        assert_eq!(asking.typed[0].reveal(), "opens");

        asking.update(Message::Typed(1, Secret::of("123456")), &mut desk);
        asking.update(Message::Answer, &mut desk);

        assert!(asking.typed.is_empty());
    }

    #[test]
    fn a_sign_in_on_the_web_that_did_not_work_can_be_tried_again_without_typing() {
        let (mut asking, _) = signing_in(Vec::new());

        assert!(!asking.may_answer());

        asking.trouble = Some("The sign-in was not completed".to_owned());

        assert!(asking.may_answer());
        assert_eq!(asking.commands().len(), 2);
    }

    #[test]
    fn what_was_typed_is_wiped_when_the_person_closes_it() {
        for last in [Message::NotNow, Message::Over] {
            let (mut asking, mut desk) = signing_in(vec![Wanted::Password]);

            asking.update(Message::Typed(0, Secret::of("opens")), &mut desk);
            asking.update(last, &mut desk);

            assert!(asking.typed.is_empty());
        }
    }

    #[test]
    fn debug_of_what_is_typed_says_nothing_of_it() {
        let shown = format!("{:?}", Message::Typed(0, Secret::of("hunter2")));

        assert!(!shown.contains("hunter2"));
    }
}
