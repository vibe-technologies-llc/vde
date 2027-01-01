use std::{thread, time::Duration};

use crate::{
    element::{End, Setting},
    quick::RowEnd,
    words,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Stage {
    #[default]
    Still,
    Going {
        wanted: bool,
    },
    Failed {
        wanted: bool,
        why: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Awaited {
    stage: Stage,
    attempt: u64,
}

impl Awaited {
    pub const PATIENCE: Duration = Duration::from_secs(10);

    pub fn begin(&mut self, wanted: bool, is_on: bool) -> u64 {
        self.attempt += 1;
        self.stage = if wanted == is_on {
            Stage::Still
        } else {
            Stage::Going { wanted }
        };
        self.attempt
    }

    pub fn begin_and_wait(
        &mut self,
        (wanted, is_on): (bool, bool),
        patience: Duration,
        ends: impl FnOnce(u64) + Send + 'static,
    ) -> u64 {
        let attempt = self.begin(wanted, is_on);

        if self.is_working() {
            thread::spawn(move || {
                thread::sleep(patience);
                ends(attempt);
            });
        }

        attempt
    }

    pub fn hear(&mut self, is_on: bool) {
        let has_come = match &self.stage {
            Stage::Still => false,
            Stage::Going { wanted } | Stage::Failed { wanted, .. } => *wanted == is_on,
        };

        if has_come {
            self.stage = Stage::Still;
        }
    }

    pub fn fail(&mut self, attempt: u64, why: impl Into<String>) -> bool {
        let Stage::Going { wanted } = self.stage else {
            return false;
        };

        if self.attempt != attempt {
            return false;
        }

        self.stage = Stage::Failed {
            wanted,
            why: why.into(),
        };
        true
    }

    pub fn fail_now(&mut self, why: impl Into<String>) -> bool {
        self.fail(self.attempt, why)
    }

    pub fn end(&mut self) {
        self.stage = Stage::Still;
    }

    pub fn forget_what_failed(&mut self) {
        if matches!(self.stage, Stage::Failed { .. }) {
            self.stage = Stage::Still;
        }
    }

    pub const fn is_working(&self) -> bool {
        matches!(self.stage, Stage::Going { .. })
    }

    pub const fn is_on(&self, is_on: bool) -> bool {
        match self.stage {
            Stage::Going { wanted } => wanted,
            Stage::Still | Stage::Failed { .. } => is_on,
        }
    }

    pub fn failed(&self) -> Option<&str> {
        match &self.stage {
            Stage::Failed { why, .. } => Some(why),
            Stage::Still | Stage::Going { .. } => None,
        }
    }

    pub fn word(&self) -> Option<&'static str> {
        match self.stage {
            Stage::Going { wanted: true } => Some(words::turning_on()),
            Stage::Going { wanted: false } => Some(words::turning_off()),
            Stage::Still | Stage::Failed { .. } => None,
        }
    }

    pub fn word_or_what_failed(&self) -> Option<&'static str> {
        match self.stage {
            Stage::Failed { wanted: true, .. } => Some(words::not_turned_on()),
            Stage::Failed { wanted: false, .. } => Some(words::not_turned_off()),
            Stage::Still | Stage::Going { .. } => self.word(),
        }
    }

    pub fn switch<M>(&self, is_on: bool, turned: impl FnOnce(bool) -> M) -> Setting<M> {
        let is_on = self.is_on(is_on);
        let turned = turned(!is_on);

        if self.is_working() {
            Setting::Turning { is_on, turned }
        } else {
            Setting::Switch { is_on, turned }
        }
    }

    pub fn end_of_a_row<M>(&self, is_on: bool, turned: M) -> RowEnd<M> {
        if self.is_working() {
            RowEnd::Turning(self.is_on(is_on), turned)
        } else {
            RowEnd::Switch(is_on, turned)
        }
    }

    pub fn end_of_a_plate<M>(&self, is_on: bool, turned: M) -> End<M> {
        if self.is_working() {
            End::Turning(self.is_on(is_on), turned)
        } else {
            End::Switch(is_on, turned)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::mpsc::channel, time::Duration};

    use super::Awaited;
    use crate::element::Setting;

    #[test]
    fn a_switch_stands_where_it_is_wished_until_the_truth_comes() {
        let mut awaited = Awaited::default();

        awaited.begin(true, false);

        assert!(awaited.is_on(false) && awaited.is_working());
        assert!(matches!(
            awaited.switch(false, |is_on| is_on),
            Setting::Turning {
                is_on: true,
                turned: false
            }
        ));

        awaited.hear(false);

        assert!(awaited.is_working());

        awaited.hear(true);

        assert!(!awaited.is_working());
        assert!(matches!(
            awaited.switch(true, |is_on| is_on),
            Setting::Switch {
                is_on: true,
                turned: false
            }
        ));
    }

    #[test]
    fn what_fails_goes_back_and_says_why_until_it_comes_after_all() {
        let mut awaited = Awaited::default();

        let attempt = awaited.begin(true, false);

        assert!(awaited.fail(attempt, "Not allowed"));
        assert!(!awaited.is_on(false) && !awaited.is_working());
        assert_eq!(awaited.failed(), Some("Not allowed"));

        awaited.hear(false);

        assert_eq!(awaited.failed(), Some("Not allowed"));

        awaited.hear(true);

        assert_eq!(awaited.failed(), None);
    }

    #[test]
    fn what_an_earlier_attempt_ends_with_is_not_taken_for_the_one_that_is_going_on() {
        let mut awaited = Awaited::default();

        let first = awaited.begin(true, false);

        awaited.begin(false, true);

        assert!(!awaited.fail(first, "Too late"));
        assert!(awaited.is_working());
        assert_eq!(awaited.failed(), None);
    }

    #[test]
    fn what_is_wished_as_it_is_waits_for_nothing() {
        let mut awaited = Awaited::default();

        awaited.begin(true, false);
        awaited.begin(false, false);

        assert!(!awaited.is_working());
        assert!(!awaited.fail_now("Nobody asked"));
    }

    #[test]
    fn it_is_told_once_nothing_came_for_long_enough() {
        let (says, hears) = channel();
        let mut awaited = Awaited::default();

        let attempt =
            awaited.begin_and_wait((true, false), Duration::from_millis(1), move |attempt| {
                says.send(attempt).unwrap();
            });

        assert_eq!(hears.recv_timeout(Duration::from_secs(5)), Ok(attempt));
        assert!(awaited.fail(attempt, "No answer"));
    }
}
