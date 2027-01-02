use vde_core::Picture;
use vde_widgets::Icon;

use crate::element::{Button, Element, Offers, Tick, Way};

const USUAL_WIDTH: f32 = 440.0;
const USUAL_HEIGHT: f32 = 200.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AnswerKind {
    #[default]
    Quiet,
    Main,
    Deletes,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer<M> {
    pub text: String,
    pub kind: AnswerKind,
    pub is_busy: bool,
    pub means: Option<M>,
}

#[derive(Clone)]
pub enum OnTheFoot<M> {
    Tick(Tick<M>),
    Offers(Offers<M>),
    Said(String),
    Answer(Answer<M>),
}

#[derive(Clone)]
pub struct Answered<M> {
    pub body: Element<M>,
    pub aside: Option<OnTheFoot<M>>,
    pub answers: Vec<Answer<M>>,
    pub is_careful: bool,
    pub is_a_question: bool,
}

#[derive(Clone)]
pub struct Prompt<M> {
    pub wide: f32,
    pub usual_height: f32,
    pub view: Element<M>,
}

#[derive(Clone, Debug)]
pub enum Emblem {
    Picture(Picture),
    Sign(Icon),
    Danger(Icon),
    Letters(String),
}

impl<M> Answer<M> {
    pub fn quiet(text: impl Into<String>, means: M) -> Self {
        Self {
            text: text.into(),
            kind: AnswerKind::Quiet,
            is_busy: false,
            means: Some(means),
        }
    }

    pub fn main(text: impl Into<String>, means: Option<M>) -> Self {
        Self {
            text: text.into(),
            kind: AnswerKind::Main,
            is_busy: false,
            means,
        }
    }

    pub fn deletes(text: impl Into<String>, means: impl Into<Option<M>>) -> Self {
        Self {
            text: text.into(),
            kind: AnswerKind::Deletes,
            is_busy: false,
            means: means.into(),
        }
    }

    #[must_use]
    pub fn busy_if(self, is_busy: bool) -> Self {
        Self { is_busy, ..self }
    }
}

impl<M> OnTheFoot<M> {
    pub(crate) fn text(&self) -> &str {
        match self {
            Self::Tick(tick) => &tick.text,
            Self::Offers(offers) => offers.text(),
            Self::Said(said) => said,
            Self::Answer(answer) => &answer.text,
        }
    }
}

impl<M> From<Button<M>> for Answer<M> {
    fn from(button: Button<M>) -> Self {
        Self {
            text: button.text,
            kind: if button.is_main {
                AnswerKind::Main
            } else {
                AnswerKind::Quiet
            },
            is_busy: false,
            means: button.means,
        }
    }
}

impl<M> Answered<M> {
    pub fn by(body: Element<M>, answers: Vec<Answer<M>>) -> Self {
        Self {
            body,
            aside: None,
            answers,
            is_careful: false,
            is_a_question: false,
        }
    }

    pub fn asking(body: Element<M>, answers: Vec<Answer<M>>) -> Self {
        Self {
            is_a_question: true,
            ..Self::by(body, answers)
        }
    }

    #[must_use]
    pub fn with_aside(self, aside: Option<OnTheFoot<M>>) -> Self {
        Self { aside, ..self }
    }

    #[must_use]
    pub fn with_a_tick(self, tick: Option<Tick<M>>) -> Self {
        self.with_aside(tick.map(OnTheFoot::Tick))
    }

    pub(crate) fn rests_on(&self) -> Option<usize> {
        let deletes = self
            .answers
            .iter()
            .any(|answer| answer.kind == AnswerKind::Deletes);

        (self.is_careful || deletes)
            .then(|| {
                self.answers
                    .iter()
                    .rposition(|answer| answer.kind == AnswerKind::Quiet && answer.means.is_some())
            })
            .flatten()
    }
}

impl<M> Prompt<M> {
    pub fn of(view: Element<M>) -> Self {
        Self {
            wide: USUAL_WIDTH,
            usual_height: USUAL_HEIGHT,
            view,
        }
    }
}

impl<M> From<Answer<M>> for Element<M> {
    fn from(answer: Answer<M>) -> Self {
        Self::Answer(answer)
    }
}

impl<M> From<Answered<M>> for Element<M> {
    fn from(answered: Answered<M>) -> Self {
        Self::Answered(Box::new(answered))
    }
}

impl<M> From<Prompt<M>> for Element<M> {
    fn from(prompt: Prompt<M>) -> Self {
        Self::Prompt(Box::new(prompt))
    }
}

impl<M> Element<M> {
    pub(crate) fn with_its_answers_on_a_foot(self) -> Self {
        match self {
            Self::Several(Way::Down, mut all)
                if all.len() > 1 && all.last().is_some_and(Self::is_a_row_of_answers) =>
            {
                let answers = match all.pop() {
                    Some(Self::Several(_, answers)) => answers,
                    _ => Vec::new(),
                };
                let answers = answers
                    .into_iter()
                    .filter_map(|element| match element {
                        Self::Button(button) => Some(button.into()),
                        Self::Answer(answer) => Some(answer),
                        _ => None,
                    })
                    .collect();

                Answered::by(Self::column(all), answers).into()
            }

            other => other,
        }
    }

    fn is_a_row_of_answers(&self) -> bool {
        let Self::Several(Way::Across, all) = self else {
            return false;
        };

        match all.as_slice() {
            [Self::Spread, answers @ ..] => {
                !answers.is_empty()
                    && answers.iter().all(|answer| {
                        matches!(answer, Self::Answer(_))
                            || matches!(
                                answer,
                                Self::Button(Button { text, icon: None, .. }) if !text.is_empty()
                            )
                    })
            }

            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Answer, AnswerKind, Answered};
    use crate::element::Element;

    #[test]
    fn the_answers_at_the_end_of_a_dialog_come_to_lie_on_its_foot() {
        let view = Element::column(vec![
            Element::text("Rename"),
            Element::answers(vec![
                Element::button("Cancel", 0),
                Element::main_button("Rename", 1),
            ]),
        ]);

        let Element::Answered(answered) = view.with_its_answers_on_a_foot() else {
            panic!("the answers are still among the rest");
        };

        assert_eq!(
            answered.answers,
            [Answer::quiet("Cancel", 0), Answer::main("Rename", Some(1))]
        );
    }

    #[test]
    fn what_ends_otherwise_stays_as_it_is() {
        let view: Element<u8> = Element::column(vec![Element::text("About"), Element::text("3")]);

        assert!(matches!(
            view.with_its_answers_on_a_foot(),
            Element::Several(..)
        ));
    }

    #[test]
    fn the_keys_rest_on_cancel_only_where_the_other_answer_deletes() {
        let asked = |kind| {
            Answered::asking(
                Element::text("3 items"),
                vec![
                    Answer::quiet("Skip", 0),
                    Answer::quiet("Cancel", 1),
                    Answer {
                        kind,
                        ..Answer::main("Delete", Some(2))
                    },
                ],
            )
        };

        assert_eq!(asked(AnswerKind::Deletes).rests_on(), Some(1));
        assert_eq!(asked(AnswerKind::Main).rests_on(), None);
    }
}
