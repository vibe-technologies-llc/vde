use std::io;

use serde::{Deserialize, Serialize};

use crate::{
    asking::{Asked, answered_by},
    said::{heard, told},
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Silent {
    pub window: String,
    pub app_id: String,
    pub name: String,
    pub is_paused: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Closes;

impl Silent {
    pub const ASKED_BY: &str = "--close";

    pub fn put(&self, asked: &Asked) -> io::Result<Option<Closes>> {
        const CONSENT: &str = "vde-consent";

        let mut said = Vec::new();

        told(self, &mut said)?;

        let answer = answered_by(CONSENT, [Self::ASKED_BY.to_owned()], &said, asked)?;

        Ok(answer
            .filter(|answer| *answer == Closes::SAID)
            .map(|_| Closes))
    }

    pub fn heard(source: impl io::Read) -> io::Result<Self> {
        heard(source)
    }
}

impl Closes {
    const SAID: &[u8] = b"close";

    pub fn told(self, mut to: impl io::Write) -> io::Result<()> {
        to.write_all(Self::SAID)?;
        to.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::{Closes, Silent};
    use crate::said::told;

    #[test]
    fn a_program_that_does_not_answer_is_told_of_whole() {
        let silent = Silent {
            window: "vde-1-7".to_owned(),
            app_id: "org.example.editor".to_owned(),
            name: "Notes".to_owned(),
            is_paused: true,
        };
        let (mut said, mut answer) = (Vec::new(), Vec::new());

        told(&silent, &mut said).unwrap();
        Closes.told(&mut answer).unwrap();

        assert_eq!(Silent::heard(said.as_slice()).unwrap(), silent);
        assert_eq!(answer, Closes::SAID);
    }
}
