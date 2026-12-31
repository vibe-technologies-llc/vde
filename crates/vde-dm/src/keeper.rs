use std::{
    collections::HashMap,
    process::Command,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_greet::{Authenticator, Refusal, Secret, Step};
use vde_password::{Changing, Checker, Person, Standing, Turn, waits_after};

#[derive(Clone, Copy, Debug)]
struct Guesses {
    wrong: u32,
    again_at: Instant,
}

#[derive(Clone, Debug, Default)]
pub struct Granted(Arc<Mutex<Option<(Person, Secret)>>>);

pub struct Keeper {
    checker: Checker,
    known: fn(&str) -> vde_password::Result<Option<Person>>,
    asked_for: Option<String>,
    guesses: HashMap<Option<String>, Guesses>,
    wrong_takes: Duration,
    granted_by: Granted,
    changes_by: fn(&str) -> Command,
    changing: Option<Changing>,
}

impl Granted {
    pub fn person(&self) -> Option<Person> {
        self.0.lock().as_ref().map(|(person, _)| person.clone())
    }

    pub fn taken(&self) -> Option<(Person, Secret)> {
        self.0.lock().take()
    }
}

impl Keeper {
    pub fn new(
        checker: Checker,
        known: fn(&str) -> vde_password::Result<Option<Person>>,
        changes_by: fn(&str) -> Command,
    ) -> Self {
        const WRONG_TAKES: Duration = Duration::from_millis(700);

        Self {
            checker,
            known,
            asked_for: None,
            guesses: HashMap::new(),
            wrong_takes: WRONG_TAKES,
            granted_by: Granted::default(),
            changes_by,
            changing: None,
        }
    }

    pub fn granted_by(&self) -> Granted {
        self.granted_by.clone()
    }

    fn guessed_wrong(&mut self, who: Option<String>, now: Instant) -> Refusal {
        const FREE: u32 = 2;

        let guesses = self.guesses.entry(who).or_insert(Guesses {
            wrong: 0,
            again_at: now,
        });

        guesses.wrong = guesses.wrong.saturating_add(1);

        let again_in = guesses
            .wrong
            .checked_sub(FREE + 1)
            .map_or(Duration::ZERO, |beyond| waits_after(beyond + 1));

        guesses.again_at = now + again_in;
        Refusal::Wrong { again_in }
    }

    fn is_granted(&mut self, name: &str, secret: &Secret, now: Instant) -> Result<Person, Refusal> {
        let found = (self.known)(name)
            .map_err(cannot_be_checked)?
            .filter(Person::may_log_in);

        if let Some(person) = found.as_ref().filter(|person| !person.is_checkable) {
            tracing::warn!(
                name = person.name,
                "nobody can be let in whose password unix_chkpwd cannot check"
            );
        }

        let person = found.filter(|person| person.is_checkable);
        let known = person.as_ref().map(|person| person.name.clone());
        let again_in = self.guesses.get(&known).map_or(Duration::ZERO, |guesses| {
            guesses.again_at.saturating_duration_since(now)
        });

        if !again_in.is_zero() {
            return Err(Refusal::TooSoon { again_in });
        }

        let is_right = known
            .as_ref()
            .map_or(Ok(false), |name| self.checker.is_right(name, secret))
            .map_err(cannot_be_checked)?;
        let Some(person) = person.filter(|_| is_right) else {
            return Err(self.guessed_wrong(known, now));
        };

        self.guesses.remove(&known);

        match self
            .checker
            .standing_of(&person.name)
            .map_err(cannot_be_checked)?
        {
            Standing::Open => Ok(person),
            Standing::MustChangeThePassword => Err(Refusal::MustChangeThePassword),
            Standing::HasExpired => Err(Refusal::HasExpired),

            Standing::Unknown { said } => {
                tracing::error!(said, "unix_chkpwd does not say how the account stands");
                Err(Refusal::CannotBeChecked)
            }
        }
    }
}

impl Keeper {
    fn begins_to_change(&mut self, name: &str) -> Step {
        self.changing = None;

        match Changing::begun((self.changes_by)(name)) {
            Ok(mut changing) => {
                let turn = changing.turn();

                self.changing = Some(changing);
                self.stepped(turn)
            }

            Err(error) => {
                tracing::error!(
                    error = &error as &dyn std::error::Error,
                    "the password that has run out cannot be changed"
                );
                Step::Refused(Refusal::MustChangeThePassword)
            }
        }
    }

    fn stepped(&mut self, turn: vde_password::Result<Turn>) -> Step {
        let step = match turn {
            Ok(Turn::Asks { said, prompt }) => return Step::Change { said, prompt },
            Ok(Turn::Changed { said }) => Step::Changed { said },
            Ok(Turn::Unchanged { said }) => Step::Unchanged { said },

            Err(error) => {
                tracing::error!(
                    error = &error as &dyn std::error::Error,
                    "the password is not changed"
                );
                Step::Unchanged { said: Vec::new() }
            }
        };

        self.changing = None;
        step
    }
}

impl Authenticator for Keeper {
    fn begin(&mut self, user: &str) -> Step {
        self.changing = None;
        self.asked_for = Some(user.to_owned());
        self.granted_by.taken();

        Step::Ask {
            prompt: "Password".to_owned(),
            is_hidden: true,
        }
    }

    fn answer(&mut self, secret: &Secret) -> Step {
        let began = Instant::now();

        if let Some(changing) = &mut self.changing {
            let turn = changing.answer(secret);

            return self.stepped(turn);
        }

        let name = self.asked_for.take().unwrap_or_default();

        match self.is_granted(&name, secret, began) {
            Ok(person) => {
                *self.granted_by.0.lock() = Some((person, secret.clone()));
                Step::Granted
            }

            Err(Refusal::MustChangeThePassword) => self.begins_to_change(&name),

            Err(refusal) => {
                if matches!(refusal, Refusal::Wrong { .. }) {
                    thread::sleep(self.wrong_takes.saturating_sub(began.elapsed()));
                }

                Step::Refused(refusal)
            }
        }
    }

    fn cancel(&mut self) {
        self.changing = None;
        self.asked_for = None;
        self.granted_by.taken();
    }
}

fn cannot_be_checked(error: vde_password::Error) -> Refusal {
    tracing::error!(
        error = &error as &dyn std::error::Error,
        "no password can be checked"
    );
    Refusal::CannotBeChecked
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        os::unix::fs::PermissionsExt,
        path::PathBuf,
        process::{self, Command},
        time::{Duration, Instant},
    };

    use vde_greet::{Authenticator, Refusal, Secret, Step};
    use vde_password::{Checker, People, Person};

    use super::{Granted, Keeper};

    fn keeper(name: &str) -> (Keeper, PathBuf) {
        let folder = env::temp_dir().join(format!("vde-keeper-{name}-{}", process::id()));
        let program = folder.join("checker");

        fs::create_dir_all(&folder).unwrap();
        fs::write(
            &program,
            r#"#!/bin/sh
case "$1 $2" in
    "gone chkexpiry") exit 13 ;;
    "old chkexpiry") exit 12 ;;
    *chkexpiry) exit 0 ;;
    *) [ "$(tr -d '\0')" = right ] ;;
esac
"#,
        )
        .unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();

        let known: fn(&str) -> vde_password::Result<Option<Person>> = |name| {
            if name == "away" {
                return Err(vde_password::Error::NoDirectory);
            }

            let people = People::read(
                "root:x:0:0::/root:/bin/sh\n\
                 ada:x:1000:1000::/home/ada:/bin/sh\n\
                 gone:x:1001:1001::/home/gone:/bin/sh\n\
                 old:x:1002:1002::/home/old:/bin/sh\n\
                 carl:*:1234567890:100::/home/carl:/bin/sh\n",
            );

            Ok(people.named(&name.to_lowercase()).cloned())
        };

        let changes_by = |name: &str| {
            let mut program = Command::new("/bin/sh");

            program.args([
                "-c",
                r#"printf 'Current password of %s: ' "$0" >&2; read -r old; [ "$old" = right ] || exit 1
                   printf 'New password: ' >&2; read -r new; echo "passwd: password updated successfully""#,
                name,
            ]);
            program
        };

        (
            Keeper::new(Checker::with(program), known, changes_by),
            folder,
        )
    }

    #[test]
    fn only_a_person_with_the_right_password_and_an_open_account_gets_in() {
        let (mut keeper, folder) = keeper("in");
        let now = Instant::now();

        let mut tried = |name: &str, typed: &str| keeper.is_granted(name, &Secret::of(typed), now);

        assert_eq!(tried("ada", "right").map(|person| person.number), Ok(1000));
        assert!(matches!(tried("ada", "left"), Err(Refusal::Wrong { .. })));
        assert!(matches!(tried("root", "right"), Err(Refusal::Wrong { .. })));
        assert_eq!(tried("gone", "right").err(), Some(Refusal::HasExpired));
        assert_eq!(
            tried("old", "right").err(),
            Some(Refusal::MustChangeThePassword)
        );
        assert!(matches!(tried("gone", "left"), Err(Refusal::Wrong { .. })));

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn guessing_for_one_person_is_slowed_down_and_does_not_keep_another_out() {
        let (mut keeper, folder) = keeper("slow");
        let now = Instant::now();
        let wrong = Secret::of("left");
        let right = Secret::of("right");

        let waits: Vec<Duration> = (0..3)
            .map(|_| match keeper.is_granted("ada", &wrong, now) {
                Err(Refusal::Wrong { again_in }) => again_in,
                other => panic!("{other:?}"),
            })
            .collect();

        assert_eq!(waits[..2], [Duration::ZERO; 2]);
        assert_eq!(waits[2], Duration::from_secs(1));
        assert!(matches!(
            keeper.is_granted("ada", &right, now),
            Err(Refusal::TooSoon { .. })
        ));
        assert_eq!(
            keeper.is_granted("old", &right, now).err(),
            Some(Refusal::MustChangeThePassword)
        );
        assert!(
            keeper
                .is_granted("ada", &right, now + Duration::from_secs(1))
                .is_ok()
        );
        assert!(keeper.guesses.is_empty());

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn names_that_nobody_has_share_one_count_and_are_told_nothing() {
        let (mut keeper, folder) = keeper("strangers");
        let now = Instant::now();

        for name in ["eve", "-x", "", "../ada"] {
            let refused = keeper.is_granted(name, &Secret::of("right"), now);

            assert!(matches!(
                refused,
                Err(Refusal::Wrong { .. } | Refusal::TooSoon { .. })
            ));
        }

        assert_eq!(keeper.guesses.len(), 1);

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_password_that_let_somebody_in_is_handed_on_once_and_never_a_wrong_one() {
        let (mut keeper, folder) = keeper("handed");
        let granted_by = keeper.granted_by();

        keeper.wrong_takes = Duration::ZERO;

        let handed_on = |granted_by: &Granted| {
            granted_by
                .taken()
                .map(|(person, password)| (person.name, password.reveal().to_owned()))
        };

        for (typed, then) in [
            ("left", None),
            ("right", Some(("ada".to_owned(), "right".to_owned()))),
        ] {
            keeper.begin("Ada");
            keeper.answer(&Secret::of(typed));

            assert_eq!(handed_on(&granted_by), then);
        }

        assert!(handed_on(&granted_by).is_none());

        keeper.begin("ada");
        keeper.answer(&Secret::of("right"));
        keeper.cancel();

        assert!(granted_by.taken().is_none());

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_password_that_has_run_out_is_changed_only_by_who_knew_it_and_lets_nobody_in_itself() {
        let (mut keeper, folder) = keeper("change");
        let granted_by = keeper.granted_by();
        let asks = |step: Step| match step {
            Step::Change { prompt, .. } => prompt,
            other => panic!("{other:?}"),
        };

        keeper.wrong_takes = Duration::ZERO;
        keeper.begin("old");

        assert!(matches!(
            keeper.answer(&Secret::of("left")),
            Step::Refused(Refusal::Wrong { .. })
        ));

        keeper.begin("old");

        assert_eq!(
            asks(keeper.answer(&Secret::of("right"))),
            "Current password of old:"
        );
        assert_eq!(asks(keeper.answer(&Secret::of("right"))), "New password:");
        assert!(matches!(
            keeper.answer(&Secret::of("newer")),
            Step::Changed { .. }
        ));
        assert!(keeper.changing.is_none());
        assert!(granted_by.taken().is_none());

        keeper.begin("old");
        keeper.answer(&Secret::of("right"));
        keeper.cancel();

        assert!(keeper.changing.is_none());

        keeper.changes_by = |_| Command::new("/nowhere/passwd");
        keeper.begin("old");

        assert_eq!(
            keeper.answer(&Secret::of("right")),
            Step::Refused(Refusal::MustChangeThePassword)
        );

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn whose_password_cannot_be_checked_is_told_what_a_stranger_is_told_and_a_silent_directory_is_said()
     {
        let (mut keeper, folder) = keeper("elsewhere");
        let now = Instant::now();
        let right = Secret::of("right");

        for name in ["carl", "eve"] {
            assert!(matches!(
                keeper.is_granted(name, &right, now),
                Err(Refusal::Wrong { .. })
            ));
        }

        assert_eq!(keeper.guesses.len(), 1);
        assert_eq!(
            keeper.is_granted("away", &right, now).err(),
            Some(Refusal::CannotBeChecked)
        );

        fs::remove_dir_all(folder).unwrap();
    }
}
