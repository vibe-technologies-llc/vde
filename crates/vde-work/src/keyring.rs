use std::io;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    asking::{Asked, answered_by},
    said::{heard, told},
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct WantsTheKeyring {
    pub program: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct WantsSecrets {
    pub program: String,
    #[serde(default)]
    pub doing: Doing,
    pub kept: Vec<KeptSecret>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct KeptSecret {
    pub label: String,
    pub by: String,
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq, Deserialize, Serialize)]
pub enum Doing {
    #[default]
    Reads,
    Changes,
    Deletes,
    TakesOver,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Given {
    Once,
    Always,
}

impl WantsTheKeyring {
    pub const ASKED_BY: &str = "--open-keyring";

    pub fn put(&self, asked: &Asked) -> io::Result<()> {
        put::<()>(Self::ASKED_BY, self, asked).map(drop)
    }

    pub fn heard(source: impl io::Read) -> io::Result<Self> {
        heard(source)
    }
}

impl WantsSecrets {
    pub const ASKED_BY: &str = "--read-secrets";

    pub fn put(&self, asked: &Asked) -> io::Result<Option<Given>> {
        put(Self::ASKED_BY, self, asked)
    }

    pub fn heard(source: impl io::Read) -> io::Result<Self> {
        heard(source)
    }
}

impl Given {
    pub fn told(&self, to: impl io::Write) -> io::Result<()> {
        told(self, to)
    }
}

pub fn put<A: DeserializeOwned>(
    by: &str,
    wants: &impl Serialize,
    asked: &Asked,
) -> io::Result<Option<A>> {
    const CONSENT: &str = "vde-consent";

    let mut said = Vec::new();

    told(wants, &mut said)?;

    let answer = answered_by(CONSENT, [by.to_owned()], &said, asked)?;

    Ok(answer.and_then(|answer| heard(answer.as_slice()).ok()))
}

#[cfg(test)]
mod tests {
    use super::{Doing, Given, KeptSecret, WantsSecrets};
    use crate::said::{heard, told};

    #[test]
    fn a_question_about_secrets_and_its_answer_come_through_a_pipe() {
        let wants = WantsSecrets {
            doing: Doing::Deletes,
            program: "/usr/bin/gh".to_owned(),
            kept: vec![KeptSecret {
                label: "A token".to_owned(),
                by: "/usr/bin/git".to_owned(),
            }],
        };
        let (mut asked, mut answered) = (Vec::new(), Vec::new());

        told(&wants, &mut asked).unwrap();
        Given::Always.told(&mut answered).unwrap();

        assert_eq!(WantsSecrets::heard(asked.as_slice()).unwrap(), wants);
        assert_eq!(heard::<Given>(answered.as_slice()).unwrap(), Given::Always);
        assert!(heard::<Given>(&[][..]).is_err());
    }
}
