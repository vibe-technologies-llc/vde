use vde_core::{Chord, Key, Modifiers, Picture};
use vde_toolkit::{
    App, Command, Desk, Drawn, Element, Place, Plea, Setting, darkened,
    widgets::{Icon, Rect, Sketch},
};
use vde_words::common;
use vde_work::{Ask, Granted, Leave};

use crate::words;

pub struct Asking {
    leave: Leave,
    picture: Option<Picture>,
    says: Box<dyn Fn(&Granted)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Answer(usize, String),
    Grant,
    Otherwise,
    Deny,
}

impl Asking {
    pub fn new(leave: Leave, says: impl Fn(&Granted) + 'static) -> Self {
        const SIDE: u32 = 800;

        let picture = leave.picture.as_deref().and_then(|path| {
            vde_picture::preview(path, SIDE, false)
                .inspect_err(|error| eprintln!("vde-consent: {}: {error}", path.display()))
                .ok()
        });

        Self {
            leave,
            picture: picture.map(Picture::from),
            says: Box::new(says),
        }
    }

    fn asked(&self) -> Element<Message> {
        let label = |said: &str, usual: &str| if said.is_empty() { usual } else { said }.to_owned();
        let picture = self.picture.clone().map(|picture| {
            Element::Drawn(Drawn {
                wide: None,
                tall: 230.0,
                draw: std::rc::Rc::new(move |within, on| on.picture(within, &picture)),
            })
        });

        Plea {
            icon: Icon::Shield,
            picture: None,
            title: self.leave.title.clone(),
            about: vec![self.leave.about.clone(), self.leave.more.clone()],
            within: picture
                .into_iter()
                .chain(self.leave.asks.iter().enumerate().map(control_of))
                .collect(),
            denies: (
                label(&self.leave.denies, words::do_not_allow()),
                Message::Deny,
            ),
            also: (!self.leave.also.is_empty())
                .then(|| (self.leave.also.clone(), Message::Otherwise)),
            grants: (
                label(&self.leave.grants, common::allow()),
                Some(Message::Grant),
            ),
        }
        .into()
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

    fn is_a_question(&self) -> bool {
        true
    }

    fn is_worked_by_screen_readers(&self) -> bool {
        false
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
            Command::new(Icon::Close, words::do_not_allow(), Message::Deny)
                .on(Chord::new(Modifiers::NONE, Key::Escape)),
        ]
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Deny => desk.close(),

            Message::Grant => {
                (self.says)(&Granted::to(&self.leave.asks));
                desk.close();
            }

            Message::Otherwise => {
                (self.says)(&Granted::otherwise());
                desk.close();
            }

            Message::Answer(place, answer) => {
                if let Some(ask) = self.leave.asks.get_mut(place) {
                    ask.answer = answer;
                }
            }
        }
    }
}

fn control_of((place, ask): (usize, &Ask)) -> Element<Message> {
    if ask.is_yes_or_no() {
        let is_so = ask.answer == Ask::YES;
        let other = if is_so { Ask::NO } else { Ask::YES };

        return Element::switch(&ask.text, is_so, Message::Answer(place, other.to_owned()));
    }

    Element::Setting {
        name: ask.text.clone(),
        about: String::new(),
        control: Setting::Choice {
            options: ask
                .options
                .iter()
                .map(|(id, text)| (text.clone(), Message::Answer(place, id.clone())))
                .collect(),
            chosen: ask.options.iter().position(|(id, _)| *id == ask.answer),
        },
        before: None,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use vde_toolkit::{App, Desk};
    use vde_work::{Ask, Granted, Leave};

    use super::{Asking, Message};

    #[test]
    fn what_was_answered_is_said_only_when_leave_is_given() {
        let (sender, said) = channel();
        let leave = Leave {
            asks: vec![Ask {
                id: "sound".to_owned(),
                text: "Sound too".to_owned(),
                options: Vec::new(),
                answer: Ask::NO.to_owned(),
            }],
            ..Leave::default()
        };

        let mut asking = Asking::new(leave, move |granted: &Granted| {
            sender.send(granted.clone()).unwrap();
        });
        let mut desk = Desk::default();

        asking.update(Message::Answer(0, Ask::YES.to_owned()), &mut desk);
        asking.update(Message::Deny, &mut desk);

        assert!(said.try_recv().is_err());

        asking.update(Message::Grant, &mut desk);

        assert_eq!(
            said.try_recv().unwrap().answers,
            [("sound".to_owned(), Ask::YES.to_owned())]
        );
    }

    #[test]
    fn a_third_way_is_told_apart_from_leave_and_from_saying_no() {
        let (sender, said) = channel();
        let leave = Leave {
            also: "Stop it".to_owned(),
            ..Leave::default()
        };

        let mut asking = Asking::new(leave, move |granted: &Granted| {
            sender.send(granted.clone()).unwrap();
        });
        let mut desk = Desk::default();

        asking.update(Message::Otherwise, &mut desk);
        asking.update(Message::Grant, &mut desk);

        assert!(said.try_recv().unwrap().is_otherwise());
        assert!(!said.try_recv().unwrap().is_otherwise());
    }
}
