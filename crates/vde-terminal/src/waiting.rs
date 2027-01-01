use parking_lot::Mutex;

use crate::errand::{Answer, Asker};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Until {
    ACommandEnds,
    TheProgramEnds,
}

#[derive(Default)]
struct Inner {
    ended_with: Option<Option<i32>>,
    askers: Vec<(Until, Asker)>,
}

#[derive(Default)]
pub struct Waiting(Mutex<Inner>);

impl Waiting {
    pub fn waits(&self, until: Until, asker: Asker) {
        let mut inner = self.0.lock();

        match inner.ended_with {
            Some(code) => asker.hears(&Answer::Done(code)),
            None => inner.askers.push((until, asker)),
        }
    }

    pub fn has_ended_a_command(&self, code: Option<i32>) {
        let waited = self
            .0
            .lock()
            .askers
            .extract_if(.., |(until, _)| *until == Until::ACommandEnds)
            .collect::<Vec<_>>();

        for (_, asker) in waited {
            asker.hears(&Answer::Done(code));
        }
    }

    pub fn has_ended(&self, code: Option<i32>) {
        let waited = {
            let mut inner = self.0.lock();

            inner.ended_with = Some(code);
            std::mem::take(&mut inner.askers)
        };

        for (_, asker) in waited {
            asker.hears(&Answer::Done(code));
        }
    }
}
