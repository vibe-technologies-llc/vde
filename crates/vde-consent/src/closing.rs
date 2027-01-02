use vde_core::{Chord, Key, Modifiers};
use vde_toolkit::{
    Answer, Answered, App, Command, Desk, Element, Place, Prompt, config::Settings, widgets::Icon,
};
use vde_work::{Closes, Silent};

use crate::{
    keyring::{Programs, looked_up},
    parts::emblem_of,
    words,
};

pub struct Closing {
    silent: Silent,
    programs: Programs,
    says: Box<dyn Fn(Closes)>,
}

#[derive(Clone)]
pub enum Message {
    Known(Programs),
    Wait,
    Close,
}

impl Closing {
    pub fn new(silent: Silent, says: impl Fn(Closes) + 'static) -> Self {
        Self {
            silent,
            programs: Programs::new(),
            says: Box::new(says),
        }
    }

    fn asked(&self) -> Element<Message> {
        let picture = self
            .programs
            .get(&self.silent.app_id)
            .and_then(|known| known.picture.clone());
        let (icon, heading, title, about) = if self.silent.is_paused {
            (
                Icon::Pause,
                words::paused(),
                words::is_paused(self.silent.name.as_str()),
                words::cannot_close_while_paused(),
            )
        } else {
            (
                Icon::Hourglass,
                words::not_responding(),
                words::is_not_responding(self.silent.name.as_str()),
                words::wait_or_lose_what_is_not_saved(),
            )
        };

        let asked = Answered {
            is_careful: true,
            ..Answered::by(
                Element::asked(
                    emblem_of(picture, Icon::Window),
                    title,
                    vec![about.to_owned()],
                ),
                vec![
                    Answer::quiet(words::wait(), Message::Wait),
                    Answer::deletes(words::close_app(), Message::Close),
                ],
            )
        };

        Prompt::of(icon, heading, asked.into(), Message::Wait).into()
    }
}

impl App for Closing {
    type Message = Message;

    fn title(&self) -> String {
        words::not_responding().to_owned()
    }

    fn place(&self) -> Place {
        Place::Overlay
    }

    fn waits_for_an_answer(&self) -> bool {
        true
    }

    fn hangs_at(&self) -> Option<String> {
        Some(self.silent.window.clone())
    }

    fn settled(&mut self, settings: &Settings, desk: &mut Desk<Message>) {
        let programs = vec![self.silent.app_id.clone()];

        looked_up(programs, settings, desk.post(), Message::Known);
    }

    fn view(&self) -> Element<Message> {
        self.asked()
    }

    fn commands(&self) -> Vec<Command<Message>> {
        vec![
            Command::new(Icon::Close, words::wait(), Message::Wait)
                .on(Chord::new(Modifiers::NONE, Key::Escape)),
        ]
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Known(programs) => self.programs = programs,
            Message::Wait => desk.close(),

            Message::Close => {
                (self.says)(Closes);
                desk.close();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use vde_toolkit::{App, Desk};
    use vde_work::Silent;

    use super::{Closing, Message};

    #[test]
    fn a_program_is_closed_only_where_that_was_pressed_and_the_question_hangs_at_its_window() {
        let (sender, said) = channel();
        let silent = Silent {
            window: "vde-1-7".to_owned(),
            name: "Notes".to_owned(),
            ..Silent::default()
        };

        let mut closing = Closing::new(silent, move |closes| sender.send(closes).unwrap());
        let mut desk = Desk::default();

        closing.update(Message::Wait, &mut desk);

        assert!(said.try_recv().is_err());
        assert_eq!(closing.hangs_at().as_deref(), Some("vde-1-7"));
        assert!(!closing.is_a_question());

        closing.update(Message::Close, &mut desk);

        assert!(said.try_recv().is_ok());
    }
}
