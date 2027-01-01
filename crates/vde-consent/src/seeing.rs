use vde_core::{Chord, Key, Modifiers};
use vde_toolkit::{
    App, Command, Desk, Element, Place, Plea,
    config::Settings,
    darkened,
    widgets::{Icon, Rect, Sketch},
};
use vde_work::{Given, WantsToSee};

use crate::{
    keyring::{Answer, Programs, in_the_middle, looked_up},
    words,
};

pub struct Seeing {
    wants: WantsToSee,
    programs: Programs,
    says: Box<dyn Fn(Given)>,
}

impl Seeing {
    pub fn new(wants: WantsToSee, says: impl Fn(Given) + 'static) -> Self {
        Self {
            wants,
            programs: Programs::new(),
            says: Box::new(says),
        }
    }

    fn asked(&self) -> Element<Answer> {
        let asker = self
            .programs
            .get(&self.wants.program)
            .cloned()
            .unwrap_or_default();

        Plea {
            icon: Icon::Screen,
            title: words::wants_to_see(asker.called()),
            about: vec![words::would_see_everything().to_owned()],
            within: Vec::new(),
            denies: (words::do_not_allow().to_owned(), Answer::Deny),
            also: Some((
                words::always_allow().to_owned(),
                Answer::Give(Given::Always),
            )),
            grants: (
                words::allow_once().to_owned(),
                Some(Answer::Give(Given::Once)),
            ),
            picture: asker.picture,
        }
        .into()
    }
}

impl App for Seeing {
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
        let programs = vec![self.wants.program.clone()];

        looked_up(programs, settings, desk.post(), Answer::Known);
    }

    fn draw_what_is_behind(&self, whole: Rect, on: &mut Sketch<'_>) {
        darkened(whole, on);
    }

    fn view(&self) -> Element<Answer> {
        in_the_middle(self.asked())
    }

    fn commands(&self) -> Vec<Command<Answer>> {
        vec![
            Command::new(Icon::Close, words::do_not_allow(), Answer::Deny)
                .on(Chord::new(Modifiers::NONE, Key::Escape)),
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
