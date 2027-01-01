use std::rc::Rc;

use vde_core::{Chord, Key, Modifiers};
use vde_toolkit::{
    App, Command, Desk, Element, Place, Plea, Setting, Tone,
    config::{Bindings, Settings},
    darkened,
    widgets::{Icon, Rect, Sketch, keys_in_words},
};
use vde_words::common;
use vde_work::{GivenKeys, WantsKeys};

use crate::words;

pub struct Giving {
    wants: WantsKeys,
    taken: Bindings,
    refused: Option<String>,
    says: Box<dyn Fn(&GivenKeys)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Strike(usize, Option<Chord>),
    Give,
    Deny,
}

impl Giving {
    pub fn new(wants: WantsKeys, taken: Bindings, says: impl Fn(&GivenKeys) + 'static) -> Self {
        Self {
            wants,
            taken,
            refused: None,
            says: Box::new(says),
        }
    }

    fn strike(&mut self, place: usize, chord: Option<Chord>) {
        self.refused = chord.and_then(|chord| {
            let is_wanted_twice = self
                .wants
                .all
                .iter()
                .enumerate()
                .any(|(other, wanted)| other != place && wanted.keys == Some(chord));

            if chord.is_needed_to_type() {
                Some(words::key_needed_to_write().to_owned())
            } else if is_wanted_twice || self.taken.taken(chord).is_some() {
                Some(words::chord_is_used(keys_in_words(&chord.to_string())))
            } else {
                None
            }
        });

        if self.refused.is_none()
            && let Some(wanted) = self.wants.all.get_mut(place)
        {
            wanted.keys = chord;
        }
    }

    fn asked(&self) -> Element<Message> {
        let keys = self.wants.all.iter().enumerate().map(|(place, wanted)| {
            Element::setting(
                wanted.about.clone(),
                "",
                Setting::Chords {
                    chords: wanted.keys.into_iter().collect(),
                    struck: Rc::new(move |chord| Message::Strike(place, chord)),
                },
                None,
            )
        });
        let refused = self
            .refused
            .iter()
            .map(|why| Element::prose(why.clone(), Tone::Warning));

        Plea {
            icon: Icon::Keys,
            picture: None,
            title: self.wants.title.clone(),
            about: vec![words::keys_work_everywhere().to_owned()],
            within: keys.chain(refused).collect(),
            denies: (words::do_not_allow().to_owned(), Message::Deny),
            also: None,
            grants: (common::allow().to_owned(), Some(Message::Give)),
        }
        .into()
    }
}

impl App for Giving {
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

    fn settled(&mut self, settings: &Settings, _: &mut Desk<Message>) {
        self.taken = settings.keys.clone();
    }

    fn view(&self) -> Element<Message> {
        const WIDE: f32 = 460.0;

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
            Message::Strike(place, chord) => self.strike(place, chord),
            Message::Deny => desk.close(),

            Message::Give => {
                (self.says)(&GivenKeys {
                    keys: self.wants.all.iter().map(|wanted| wanted.keys).collect(),
                });
                desk.close();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use vde_toolkit::{App, Desk, config::Bindings};
    use vde_work::{ToStrike, WantsKeys};

    use super::{Giving, Message};

    #[test]
    fn keys_are_given_as_they_were_chosen_and_never_those_of_another() {
        let (sender, said) = channel();
        let wants = WantsKeys {
            title: String::new(),
            all: vec![
                ToStrike {
                    about: "Talk".to_owned(),
                    keys: "ctrl+shift+f9".parse().ok(),
                },
                ToStrike::default(),
            ],
        };

        let mut giving = Giving::new(wants, Bindings::default(), move |given| {
            sender.send(given.clone()).unwrap();
        });
        let mut desk = Desk::default();

        let mut strike = |giving: &mut Giving, chord: &str| {
            giving.update(Message::Strike(1, chord.parse().ok()), &mut desk);
            giving.refused.is_some()
        };

        assert!(strike(&mut giving, "super+l"));
        assert!(strike(&mut giving, "ctrl+shift+f9"));
        assert!(strike(&mut giving, "k"));
        assert!(!strike(&mut giving, "super+k"));

        giving.update(Message::Deny, &mut Desk::default());

        assert!(said.try_recv().is_err());

        giving.update(Message::Give, &mut Desk::default());

        assert_eq!(
            said.try_recv().unwrap().keys,
            ["ctrl+shift+f9".parse().ok(), "super+k".parse().ok()]
        );
    }
}
