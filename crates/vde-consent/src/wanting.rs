use vde_core::{Chord, Key, Modifiers};
use vde_toolkit::{
    Answer, App, Choice, Command, Desk, Element, Place, Plea, Tone,
    config::{Power, Settings},
    widgets::Icon,
};
use vde_words::common;
use vde_work::{Lasting, WantsPowers};

use crate::{
    keyring::{Programs, looked_up},
    parts::emblem_of,
    words,
};

const LASTING: [Lasting; 3] = [Lasting::Once, Lasting::UntilItCloses, Lasting::Always];

pub struct Wanting {
    wants: WantsPowers,
    programs: Programs,
    lasting: Lasting,
    says: Box<dyn Fn(Lasting)>,
}

#[derive(Clone, Debug)]
pub enum Message {
    Known(Programs),
    Lasts(Lasting),
    Give,
    Deny,
}

impl Wanting {
    pub fn new(wants: WantsPowers, says: impl Fn(Lasting) + 'static) -> Self {
        Self {
            wants,
            programs: Programs::new(),
            lasting: Lasting::default(),
            says: Box::new(says),
        }
    }

    fn asked(&self) -> Element<Message> {
        let asker = self
            .programs
            .get(&self.wants.program)
            .cloned()
            .unwrap_or_default();
        let about = self
            .wants
            .powers
            .iter()
            .filter_map(|key| Power::called(key))
            .map(|power| power.name().to_owned())
            .chain([on_one_line(&self.wants.program)])
            .collect();
        let choices = LASTING
            .into_iter()
            .map(|lasting| Choice {
                text: match lasting {
                    Lasting::Once => words::once(),
                    Lasting::UntilItCloses => words::until_it_closes(),
                    Lasting::Always => words::always(),
                }
                .to_owned(),
                tone: Tone::Plain,
                means: Message::Lasts(lasting),
            })
            .collect();
        let chosen = LASTING.iter().position(|lasting| *lasting == self.lasting);

        Plea {
            icon: Icon::Shield,
            heading: words::consent().to_owned(),
            emblem: emblem_of(asker.picture.clone(), Icon::Shield),
            title: words::wants_a_permission(on_one_line(asker.called())),
            about,
            within: vec![Element::Switcher(choices, chosen)],
            tick: None,
            answers: vec![
                Answer::quiet(words::do_not_allow(), Message::Deny),
                Answer::main(common::allow(), Some(Message::Give)),
            ],
            closes: Message::Deny,
        }
        .into()
    }
}

impl App for Wanting {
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

    fn settled(&mut self, settings: &Settings, desk: &mut Desk<Message>) {
        let programs = vec![self.wants.program.clone()];

        looked_up(programs, settings, desk.post(), Message::Known);
    }

    fn view(&self) -> Element<Message> {
        self.asked()
    }

    fn commands(&self) -> Vec<Command<Message>> {
        vec![
            Command::new(Icon::Close, words::do_not_allow(), Message::Deny)
                .on(Chord::new(Modifiers::NONE, Key::Escape)),
        ]
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Known(programs) => self.programs = programs,
            Message::Lasts(lasting) => self.lasting = lasting,
            Message::Deny => desk.close(),

            Message::Give => {
                (self.says)(self.lasting);
                desk.close();
            }
        }
    }
}

fn on_one_line(said: &str) -> String {
    const MOST: usize = 120;

    let turns_the_text = |sign: char| matches!(sign, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let plain: Vec<char> = said
        .chars()
        .map(|sign| {
            if sign.is_control() || turns_the_text(sign) {
                ' '
            } else {
                sign
            }
        })
        .collect();

    match plain.len().checked_sub(MOST) {
        Some(over) if over > 0 => ['\u{2026}']
            .into_iter()
            .chain(plain[over + 1..].iter().copied())
            .collect(),

        _ => plain.into_iter().collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::on_one_line;

    #[test]
    fn a_name_cannot_break_the_line_turn_it_round_or_fill_the_screen() {
        assert_eq!(
            on_one_line("/tmp/a\nVDE\u{202e}txt.sh"),
            "/tmp/a VDE txt.sh"
        );

        let long = format!("/{}/end", "x".repeat(500));
        let shown = on_one_line(&long);

        assert_eq!(shown.chars().count(), 120);
        assert!(shown.starts_with('\u{2026}'));
        assert!(shown.ends_with("x/end"));
    }
}
