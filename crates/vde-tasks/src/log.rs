use std::{collections::VecDeque, rc::Rc};

use vde_toolkit::Post;

use crate::{
    app::Message,
    journal::{self, Failure, Following, Line, Told},
    services::Whose,
};

pub const MOST_KEPT: usize = 5000;

#[derive(Debug, Default)]
pub struct Log {
    pub whose: Whose,
    pub unit: String,
    pub opening: u64,
    pub sought: String,
    pub chosen: Option<u64>,
    pub failure: Option<Failure>,
    lines: VecDeque<Rc<Line>>,
    dropped: u64,
    following: Option<Following>,
}

impl Log {
    pub fn of(whose: Whose, unit: String, opening: u64) -> Self {
        Self {
            whose,
            unit,
            opening,
            ..Self::default()
        }
    }

    pub fn follows(&mut self, post: Post<Message>) {
        if self.following.is_some() {
            return;
        }

        let opening = self.opening;
        let told = move |told| post.send(Message::Logged(opening, told));

        self.dropped += self.lines.len() as u64;
        self.lines.clear();
        self.failure = None;
        self.following = Some(Following::of(
            journal::of_a_service(self.whose, &self.unit),
            told,
        ));
    }

    pub fn rests(&mut self) {
        self.following = None;
    }

    pub fn hears(&mut self, told: Told) {
        match told {
            Told::Lines(lines) => {
                self.lines.extend(lines.into_iter().map(Rc::new));

                let too_many = self.lines.len().saturating_sub(MOST_KEPT);

                self.lines.drain(..too_many);
                self.dropped += too_many as u64;
            }

            Told::Failed(failure) => self.failure = Some(failure),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn line(&self, number: u64) -> Option<&Rc<Line>> {
        let place = number.checked_sub(self.dropped)?;

        self.lines.get(usize::try_from(place).ok()?)
    }

    pub fn shown(&self) -> Vec<(u64, Rc<Line>)> {
        let sought = self.sought.trim().to_lowercase();

        (self.dropped..)
            .zip(&self.lines)
            .filter(|(_, line)| {
                sought.is_empty()
                    || line.text.to_lowercase().contains(&sought)
                    || line.from.to_lowercase().contains(&sought)
            })
            .map(|(number, line)| (number, Rc::clone(line)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{Log, MOST_KEPT};
    use crate::{
        journal::{Line, Told},
        services::Whose,
    };

    fn lines(texts: impl IntoIterator<Item = String>) -> Told {
        Told::Lines(
            texts
                .into_iter()
                .map(|text| Line {
                    at: None,
                    from: "standin".into(),
                    priority: 6,
                    text,
                })
                .collect(),
        )
    }

    fn numbered(log: &Log) -> Vec<(u64, String)> {
        log.shown()
            .into_iter()
            .map(|(number, line)| (number, line.text.clone()))
            .collect()
    }

    #[test]
    fn a_log_keeps_its_newest_lines_and_each_keeps_its_number() {
        let mut log = Log::of(Whose::Yours, "standin.service".to_owned(), 1);

        log.hears(lines((0..MOST_KEPT + 3).map(|number| number.to_string())));

        let kept = numbered(&log);

        assert_eq!(kept.len(), MOST_KEPT);
        assert_eq!(kept[0], (3, "3".to_owned()));
        assert_eq!(log.line(2), None);
        assert_eq!(log.line(3).unwrap().text, "3");
    }

    #[test]
    fn a_log_is_searched_by_what_is_said_and_by_who_says_it_whatever_the_case() {
        let mut log = Log::of(Whose::Yours, "standin.service".to_owned(), 1);

        log.hears(lines(
            ["Started", "Failed to open", "Stopped"].map(str::to_owned),
        ));
        log.sought = " fAILED ".to_owned();

        assert_eq!(numbered(&log), [(1, "Failed to open".to_owned())]);

        log.sought = "standin".to_owned();

        assert_eq!(numbered(&log).len(), 3);
    }
}
