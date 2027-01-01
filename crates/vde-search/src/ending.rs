use std::time::Duration;

use vde_status::{Leaving, Ongoing};
use vde_toolkit::widgets::Icon;
use vde_words::common;

use crate::{
    error::{Error, Result},
    sought::begins_a_word,
    words,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    LogOut,
    Machine(Leaving),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub asks: String,
    pub about: String,
    pub can_be_done: bool,
}

impl Ending {
    pub const fn icon(self) -> Icon {
        match self {
            Self::LogOut => Icon::SignOut,
            Self::Machine(Leaving::Sleep) => Icon::Moon,
            Self::Machine(Leaving::Restart) => Icon::Restart,
            Self::Machine(Leaving::TurnOff) => Icon::Power,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::LogOut => common::log_out(),
            Self::Machine(Leaving::Sleep) => common::sleep(),
            Self::Machine(Leaving::Restart) => common::restart(),
            Self::Machine(Leaving::TurnOff) => common::turn_off(),
        }
    }

    pub fn question_while(self, going_on: &[Ongoing], are_others_in: bool) -> Question {
        let mut question = self.question_of_what_goes_on(going_on);
        let ends_their_work = matches!(self, Self::Machine(Leaving::Restart | Leaving::TurnOff));

        if are_others_in && ends_their_work && question.can_be_done {
            let lost = words::somebody_else_is_signed_in();

            question.about = if question.about.is_empty() {
                lost.to_owned()
            } else {
                format!("{} {lost}", question.about)
            };
        }

        question
    }

    fn question_of_what_goes_on(self, going_on: &[Ongoing]) -> Question {
        let stops_and_ends = match self {
            Self::LogOut => words::stop_and_log_out(),
            Self::Machine(Leaving::Restart) => words::stop_and_restart(),
            Self::Machine(Leaving::TurnOff) => words::stop_and_turn_off(),
            Self::Machine(Leaving::Sleep) => return self.question(),
        };

        if let Some(ongoing) = going_on.iter().find(|ongoing| !ongoing.can_be_stopped) {
            return Question {
                asks: words::cannot_be_stopped(&ongoing.what),
                about: String::new(),
                can_be_done: false,
            };
        }

        let about = match going_on {
            [] => return self.question(),
            [ongoing] => words::one_is_unfinished(&ongoing.what),
            all => words::things_are_unfinished(all.len()),
        };

        Question {
            asks: stops_and_ends.to_owned(),
            about,
            can_be_done: true,
        }
    }

    pub fn once_nothing_goes_on(self) -> Result<()> {
        const PATIENCE: Duration = Duration::from_secs(10);

        if self == Self::Machine(Leaving::Sleep) {
            return Ok(());
        }

        match Ongoing::stop_all_and_wait(PATIENCE).into_iter().next() {
            Some(Ongoing {
                what,
                can_be_stopped: false,
                ..
            }) => Err(Error::CannotBeStopped { what }),

            Some(Ongoing { what, .. }) => Err(Error::DidNotStop { what }),
            None => Ok(()),
        }
    }

    fn question(self) -> Question {
        let asks = match self {
            Self::LogOut => words::close_and_log_out(),
            Self::Machine(Leaving::Sleep) => words::put_to_sleep(),
            Self::Machine(Leaving::Restart) => words::close_and_restart(),
            Self::Machine(Leaving::TurnOff) => words::close_and_turn_off(),
        };

        Question {
            asks: asks.to_owned(),
            about: String::new(),
            can_be_done: true,
        }
    }

    pub(crate) fn also_called(self) -> &'static str {
        match self {
            Self::LogOut => words::log_out_also(),
            Self::Machine(Leaving::Sleep) => words::sleep_also(),
            Self::Machine(Leaving::Restart) => words::restart_also(),
            Self::Machine(Leaving::TurnOff) => words::turn_off_also(),
        }
    }
}

pub(crate) fn is_called(names: [&str; 2], sought: &[String]) -> bool {
    const SHORTEST: usize = 3;

    let letters: usize = sought.iter().map(|word| word.chars().count()).sum();
    let names = names.map(str::to_lowercase);

    letters >= SHORTEST
        && names.iter().any(|name| {
            name.split(", ")
                .any(|name| sought.iter().all(|word| begins_a_word(name, word)))
        })
}

#[cfg(test)]
mod tests {
    use vde_status::{Leaving, Ongoing};

    use super::Ending;
    use crate::words;

    fn going_on(what: &str, can_be_stopped: bool) -> Ongoing {
        Ongoing {
            what: what.to_owned(),
            can_be_stopped,
            ..Ongoing::default()
        }
    }

    #[test]
    fn leaving_asks_about_what_is_not_finished_and_sleep_does_not_mind() {
        let copy = going_on("Copying 3 items", true);
        let asked = Ending::LogOut.question_while(std::slice::from_ref(&copy), false);

        assert_eq!(asked.asks, "Stop it and log out?");
        assert!(asked.about.contains("Copying 3 items"));
        assert!(asked.can_be_done);

        let several = [copy.clone(), copy.clone()];
        let asked = Ending::Machine(Leaving::Restart).question_while(&several, false);

        assert_eq!(asked.about, "2 tasks are still in progress.");
        assert_eq!(
            Ending::Machine(Leaving::Sleep).question_while(&several, false),
            Ending::Machine(Leaving::Sleep).question_while(&[], false)
        );
        assert!(Ending::LogOut.question_while(&[], false).about.is_empty());
    }

    #[test]
    fn that_somebody_else_is_signed_in_is_said_before_the_computer_goes_down_and_only_then() {
        let lost = words::somebody_else_is_signed_in();
        let copy = going_on("Copying 3 items", true);

        for (ending, is_said) in [
            (Ending::Machine(Leaving::TurnOff), true),
            (Ending::Machine(Leaving::Restart), true),
            (Ending::Machine(Leaving::Sleep), false),
            (Ending::LogOut, false),
        ] {
            let asked = ending.question_while(&[], true);

            assert_eq!(asked.about.contains(lost), is_said, "{ending:?}");
            assert!(asked.can_be_done);
        }

        let asked =
            Ending::Machine(Leaving::TurnOff).question_while(std::slice::from_ref(&copy), true);

        assert!(asked.about.contains("Copying 3 items"));
        assert!(asked.about.ends_with(lost));
    }

    #[test]
    fn what_cannot_be_stopped_halfway_keeps_the_session_open() {
        let all = [
            going_on("Copying 3 items", true),
            going_on("Formatting Stick", false),
        ];
        let asked = Ending::Machine(Leaving::TurnOff).question_while(&all, true);

        assert!(!asked.can_be_done);
        assert!(asked.asks.contains("Formatting Stick"));
    }
}
