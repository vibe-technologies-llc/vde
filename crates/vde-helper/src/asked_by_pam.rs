use std::{
    env,
    io::{self, Read, Write},
};

use vde_password::{
    KeptWays, Person, SecurityKey, SecurityKeys, is_a_name, person_named, seed_for_polkit,
};
use vde_proof::{AskedOfAKey, Challenge, Process, Purpose, Seed, verified};
use zeroize::Zeroizing;

const OF_POLKIT: &str = "polkit-1";
const TO_SIGN_IN: &str = "auth";

#[derive(Debug, thiserror::Error)]
pub enum NotProven {
    #[error("only PAM asks this, for a question of polkit")]
    NotAskedByPam,
    #[error("nobody here is called {name}")]
    Nobody { name: String },
    #[error("{name} answers polkit with the password alone")]
    NotTurnedOn { name: String },
    #[error("what the challenges are made of is not here")]
    NoSeed,
    #[error("the process that asks is not known")]
    AskerNotKnown,
    #[error("no answer of a security key was given")]
    NoAnswer,
    #[error("the answer names a security key that is not kept")]
    NoSuchKey,
    #[error("PAM could not be heard")]
    NotHeard(#[from] io::Error),
    #[error(transparent)]
    Password(#[from] vde_password::Error),
    #[error(transparent)]
    Proof(#[from] vde_proof::Error),
}

struct Question {
    person: Person,
    keys: Vec<SecurityKey>,
    challenge: Challenge,
}

impl NotProven {
    pub const fn is_usual(&self) -> bool {
        matches!(self, Self::NoAnswer | Self::NotTurnedOn { .. })
    }
}

impl Question {
    fn of_pam() -> Result<Self, NotProven> {
        let told = |name| env::var(name).unwrap_or_default();

        if told("PAM_SERVICE") != OF_POLKIT || told("PAM_TYPE") != TO_SIGN_IN {
            return Err(NotProven::NotAskedByPam);
        }

        let name = told("PAM_USER");
        let person = is_a_name(&name)
            .then(|| person_named(&name))
            .transpose()?
            .flatten()
            .ok_or(NotProven::Nobody { name })?;
        let seed = seed_for_polkit()?
            .as_deref()
            .and_then(|said| Seed::read(said))
            .ok_or(NotProven::NoSeed)?;
        let process = Process::that_began_this_one()?.ok_or(NotProven::AskerNotKnown)?;

        Self::of(
            person,
            &KeptWays::of_the_system(),
            &SecurityKeys::of_the_system(),
            |name| seed.challenge(&process, name),
        )
    }

    fn of(
        person: Person,
        ways: &KeptWays,
        keys: &SecurityKeys,
        challenge: impl Fn(&str) -> Challenge,
    ) -> Result<Self, NotProven> {
        let is_on = ways.of(&person)?.key_answers_polkit;
        let keys = keys.of(&person)?;

        if !is_on || !keys.iter().any(|key| key.asks_who) {
            return Err(NotProven::NotTurnedOn { name: person.name });
        }

        Ok(Self {
            challenge: challenge(&person.name),
            person,
            keys,
        })
    }

    fn is_answered_by(&self, said: &str) -> Result<(), NotProven> {
        let (which, signed) = AskedOfAKey::answer(said).ok_or(NotProven::NoAnswer)?;
        let key = self
            .keys
            .get(which)
            .filter(|key| key.asks_who)
            .ok_or(NotProven::NoSuchKey)?;

        let to_be_signed = self.challenge.to_be_signed(Purpose::Polkit {
            person: &self.person.name,
        });

        verified(&signed, key, &to_be_signed)?;
        Ok(())
    }
}

pub fn answered(said: &[String]) -> Result<(), NotProven> {
    const MOST_OF_PAM: u64 = 1024;

    match said {
        [what] if what == "asks" => {
            let question = Question::of_pam()?;
            let mut told = io::stdout();

            writeln!(told, "{}", AskedOfAKey(question.challenge).said())?;
            told.flush()?;
            Ok(())
        }

        [what] if what == "checks" => {
            let mut typed = Zeroizing::new(Vec::new());

            io::stdin().take(MOST_OF_PAM).read_to_end(&mut typed)?;

            let typed = str::from_utf8(&typed)
                .map(|typed| typed.trim_end_matches(['\0', '\n']))
                .unwrap_or_default();

            if AskedOfAKey::answer(typed).is_none() {
                return Err(NotProven::NoAnswer);
            }

            Question::of_pam()?.is_answered_by(typed)
        }

        _ => Err(NotProven::NotAskedByPam),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        path::PathBuf,
        process,
        time::{Duration, Instant},
    };

    use rustix::process::getuid;
    use vde_core::Secret;
    use vde_fido::{
        Key, Proof, Wait,
        stand_in::{Make, SoftKey},
    };
    use vde_password::{KeptWays, People, Person, SecurityKey, SecurityKeys, Ways};
    use vde_proof::{AskedOfAKey, Challenge, Purpose};

    use super::{NotProven, Question};

    const CHALLENGE: Challenge = Challenge::of([4; 32]);

    struct Machine {
        folder: PathBuf,
        ways: KeptWays,
        keys: SecurityKeys,
        ada: Person,
    }

    impl Machine {
        fn new(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-helper-pam-{name}-{}", process::id()));
            let _ = fs::remove_dir_all(&folder);
            let owner = getuid().as_raw();

            fs::create_dir_all(&folder).unwrap();

            Self {
                ways: KeptWays::kept_in(folder.join("ways"), owner),
                keys: SecurityKeys::kept_in(folder.join("keys"), owner),
                ada: People::read("ada:x:1000:1000::/home/ada:/bin/sh")
                    .named("ada")
                    .unwrap()
                    .clone(),
                folder,
            }
        }

        fn asks(&self) -> Result<Question, NotProven> {
            Question::of(self.ada.clone(), &self.ways, &self.keys, |_| CHALLENGE)
        }

        fn is_turned_on(&self) {
            self.ways
                .keep(
                    &self.ada,
                    Ways {
                        key_answers_polkit: true,
                        ..Ways::default()
                    },
                )
                .unwrap();
        }
    }

    impl Drop for Machine {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    fn waiting<T>(done: impl FnOnce(&mut Wait<'_>) -> T) -> T {
        const SOON: Duration = Duration::from_secs(20);

        done(&mut Wait {
            until: Instant::now() + SOON,
            woken_by: None,
            is_called_off: &mut || false,
        })
    }

    fn made(pin: Option<&'static str>) -> (Key, SecurityKey) {
        let soft = SoftKey::new(Make {
            pin,
            ..Make::default()
        });

        soft.is_touched_whenever_asked();

        let mut key = waiting(|wait| Key::opened(soft.plugged_in(), wait)).unwrap();
        let secret = pin.map(Secret::of);
        let proof = secret.as_ref().map_or(Proof::Touch, Proof::Pin);

        let kept = waiting(|wait| key.enrolled("ada", proof, wait)).unwrap();

        (key, kept)
    }

    fn signs(key: &mut Key, kept: &SecurityKey, purpose: Purpose<'_>, pin: &str) -> String {
        let to_be_signed = CHALLENGE.to_be_signed(purpose);
        let (_, signed) =
            waiting(|wait| key.signs(kept, &to_be_signed, Proof::Pin(&Secret::of(pin)), wait))
                .unwrap();

        AskedOfAKey::answered(0, &signed)
    }

    #[test]
    fn polkit_is_answered_only_by_a_key_of_that_person_that_knew_who_held_it() {
        let machine = Machine::new("answers");
        let (mut key, kept) = made(Some("1234"));

        machine.keys.add(&machine.ada, kept.clone(), None).unwrap();

        assert!(matches!(machine.asks(), Err(NotProven::NotTurnedOn { .. })));

        machine.is_turned_on();

        let question = machine.asks().unwrap();
        let right = signs(&mut key, &kept, Purpose::Polkit { person: "ada" }, "1234");

        question.is_answered_by(&right).unwrap();

        for purpose in [
            Purpose::Lock,
            Purpose::SignIn { person: "ada" },
            Purpose::Polkit { person: "bea" },
        ] {
            let other = signs(&mut key, &kept, purpose, "1234");

            assert!(matches!(
                question.is_answered_by(&other),
                Err(NotProven::Proof(vde_proof::Error::NotSigned))
            ));
        }

        let later = Question {
            challenge: Challenge::of([5; 32]),
            ..machine.asks().unwrap()
        };

        assert!(matches!(
            later.is_answered_by(&right),
            Err(NotProven::Proof(vde_proof::Error::NotSigned))
        ));
        assert!(matches!(
            question.is_answered_by(&right.replacen(" 0 ", " 1 ", 1)),
            Err(NotProven::NoSuchKey)
        ));

        for none in ["", "hunter2", "vde-security-key 0"] {
            assert!(matches!(
                question.is_answered_by(none),
                Err(NotProven::NoAnswer)
            ));
        }
    }

    #[test]
    fn a_key_that_only_needs_a_touch_answers_nothing_of_polkit() {
        let machine = Machine::new("touch");
        let ((_, touched), (mut strong, known)) = (made(None), made(Some("1234")));

        machine.is_turned_on();
        machine
            .keys
            .add(&machine.ada, touched.clone(), None)
            .unwrap();

        assert!(matches!(machine.asks(), Err(NotProven::NotTurnedOn { .. })));

        machine.keys.add(&machine.ada, known.clone(), None).unwrap();

        let question = machine.asks().unwrap();
        let answer = signs(
            &mut strong,
            &known,
            Purpose::Polkit { person: "ada" },
            "1234",
        );

        assert!(matches!(
            question.is_answered_by(&answer),
            Err(NotProven::NoSuchKey)
        ));

        question
            .is_answered_by(&answer.replacen(" 0 ", " 1 ", 1))
            .unwrap();
    }
}
