use std::io;

use serde::{Deserialize, Serialize};

use crate::{
    asking::Asked,
    keyring::put,
    said::{heard, told},
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct WantsPowers {
    pub program: String,
    pub powers: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Lasting {
    #[default]
    Once,
    UntilItCloses,
    Always,
}

impl WantsPowers {
    pub const ASKED_BY: &str = "--give-powers";

    pub fn put(&self, asked: &Asked) -> io::Result<Option<Lasting>> {
        put(Self::ASKED_BY, self, asked)
    }

    pub fn heard(source: impl io::Read) -> io::Result<Self> {
        heard(source)
    }
}

impl Lasting {
    pub fn told(&self, to: impl io::Write) -> io::Result<()> {
        told(self, to)
    }
}

#[cfg(test)]
mod tests {
    use super::{Lasting, WantsPowers};
    use crate::said::{heard, told};

    #[test]
    fn a_question_about_powers_and_its_answer_come_through_a_pipe() {
        let wants = WantsPowers {
            program: "/usr/bin/bar".to_owned(),
            powers: vec!["overlay".to_owned(), "windows".to_owned()],
        };
        let mut said = Vec::new();
        let mut answer = Vec::new();

        told(&wants, &mut said).unwrap();
        Lasting::UntilItCloses.told(&mut answer).unwrap();

        assert_eq!(WantsPowers::heard(said.as_slice()).unwrap(), wants);
        assert_eq!(
            heard::<Lasting>(answer.as_slice()).unwrap(),
            Lasting::UntilItCloses
        );
    }
}
