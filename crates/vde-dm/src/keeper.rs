use std::{
    collections::HashMap,
    os::fd::BorrowedFd,
    process::Command,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_greet::{Authenticator, FingerNews, Refusal, Reply, Secret, Step};
use vde_password::{Changing, Checker, Person, Standing, Turn, waits_after};

use crate::{other_ways::OtherWays, threshold::Proof};

#[derive(Clone, Copy, Debug)]
struct Guesses {
    wrong: u32,
    again_at: Instant,
}

#[derive(Clone, Debug, Default)]
pub struct Granted(Arc<Mutex<Option<(Person, Proof)>>>);

#[derive(Debug)]
struct Former {
    name: String,
    password: Secret,
    at: Instant,
}

pub struct Keeper {
    checker: Checker,
    known: fn(&str) -> vde_password::Result<Option<Person>>,
    asked_for: Option<String>,
    guesses: HashMap<Option<String>, Guesses>,
    wrong_takes: Duration,
    granted_by: Granted,
    changes_by: fn(&str) -> Command,
    changing: Option<Changing>,
    changed_from: Option<Former>,
    other_ways: OtherWays,
}

impl Granted {
    pub fn person(&self) -> Option<Person> {
        self.0.lock().as_ref().map(|(person, _)| person.clone())
    }

    pub fn taken(&self) -> Option<(Person, Proof)> {
        self.0.lock().take()
    }
}

impl Keeper {
    pub fn new(
        checker: Checker,
        known: fn(&str) -> vde_password::Result<Option<Person>>,
        changes_by: fn(&str) -> Command,
        other_ways: OtherWays,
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
            changed_from: None,
            other_ways,
        }
    }

    pub fn leaves(&mut self) {
        self.cancel();
        self.other_ways.leaves();
        self.changed_from = None;
    }

    pub fn finger_news_before(&mut self, the_screen_speaks: BorrowedFd<'_>) -> Option<FingerNews> {
        self.other_ways.news_before(the_screen_speaks)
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

        self.other_ways.is_known_by_the_password(&person.name);
        self.stands(person)
    }

    fn stands(&self, person: Person) -> Result<Person, Refusal> {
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
    fn known_here(&self, name: &str) -> Option<Person> {
        (self.known)(name)
            .inspect_err(|error| {
                tracing::warn!(
                    error = error as &dyn std::error::Error,
                    "only a password can let in"
                );
            })
            .ok()
            .flatten()
            .filter(|person| person.may_log_in() && person.is_checkable)
    }

    fn is_proved(&mut self, proved: Result<Person, Refusal>) -> Step {
        match proved.and_then(|person| self.stands(person)) {
            Ok(person) => {
                *self.granted_by.0.lock() = Some((person, Proof::WithoutAPassword));
                Step::Granted
            }

            Err(refusal) => Step::Refused(refusal),
        }
    }

    fn former_password_of(&mut self, name: &str) -> Option<Secret> {
        const LASTS: Duration = Duration::from_secs(600);

        self.changed_from
            .take()
            .filter(|former| former.name == name && former.at.elapsed() < LASTS)
            .map(|former| former.password)
    }

    fn begins_to_change(&mut self, name: &str, password: &Secret) -> Step {
        self.changing = None;
        self.changed_from = Some(Former {
            name: self
                .known_here(name)
                .map(|person| person.name)
                .unwrap_or_default(),
            password: password.clone(),
            at: Instant::now(),
        });

        match Changing::begun((self.changes_by)(name)) {
            Ok(mut changing) => {
                let turn = changing.turn();

                self.changing = Some(changing);
                self.stepped(turn)
            }

            Err(error) => {
                self.changed_from = None;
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

            Ok(Turn::Unchanged { said }) => {
                self.changed_from = None;
                Step::Unchanged { said }
            }

            Err(error) => {
                self.changed_from = None;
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
                let proof = Proof::Password {
                    typed: secret.clone(),
                    former: self.former_password_of(&person.name),
                };

                *self.granted_by.0.lock() = Some((person, proof));
                Step::Granted
            }

            Err(Refusal::MustChangeThePassword) => self.begins_to_change(&name, secret),

            Err(refusal) => {
                if matches!(refusal, Refusal::Wrong { .. }) {
                    thread::sleep(self.wrong_takes.saturating_sub(began.elapsed()));
                }

                Step::Refused(refusal)
            }
        }
    }

    fn cancel(&mut self) {
        if self.changing.take().is_some() {
            self.changed_from = None;
        }

        self.asked_for = None;
        self.granted_by.taken();
    }

    fn challenge(&mut self, user: &str) -> Reply {
        let person = self.known_here(user);

        self.other_ways.challenge(person, Instant::now())
    }

    fn signed(&mut self, which: usize, signed: (Vec<u8>, Vec<u8>)) -> Step {
        let proved = self.other_ways.signed(which, signed, Instant::now());

        self.is_proved(proved)
    }

    fn reads_fingers(&mut self, user: &str) -> Reply {
        let person = self.known_here(user);

        self.other_ways.reads_fingers(person)
    }

    fn leaves_fingers(&mut self) {
        self.other_ways.leaves_fingers();
    }

    fn was_the_finger(&mut self) -> Step {
        let proved = self.other_ways.was_the_finger(Instant::now());

        self.is_proved(proved)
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
    use crate::{other_ways, threshold::Proof};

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
                 bea:x:1003:1003::/home/bea:/bin/sh\n\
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
            Keeper::new(
                Checker::with(program),
                known,
                changes_by,
                other_ways::tests::none_in(&folder),
            ),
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
            granted_by.taken().map(|(person, proof)| match proof {
                Proof::Password { typed, former } => {
                    assert!(former.is_none());
                    (person.name, typed.reveal().to_owned())
                }

                other => panic!("{other:?}"),
            })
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
    fn the_former_password_goes_along_with_the_new_one_once_and_only_for_who_changed_it() {
        let (mut keeper, folder) = keeper("former");
        let granted_by = keeper.granted_by();
        let former = |granted_by: &Granted| match granted_by.taken() {
            Some((_, Proof::Password { former, .. })) => {
                former.map(|former| former.reveal().to_owned())
            }

            other => panic!("{other:?}"),
        };
        let signs_in = |keeper: &mut Keeper, name: &str| {
            keeper.begin(name);

            assert_eq!(keeper.answer(&Secret::of("right")), Step::Granted);
        };

        for (name, went_along) in [("ada", Some("before")), ("bea", None)] {
            keeper.changed_from = Some(super::Former {
                name: "ada".to_owned(),
                password: Secret::of("before"),
                at: Instant::now(),
            });
            signs_in(&mut keeper, name);

            assert_eq!(former(&granted_by).as_deref(), went_along, "{name}");

            signs_in(&mut keeper, "ada");

            assert_eq!(former(&granted_by), None);
        }

        keeper.wrong_takes = Duration::ZERO;
        keeper.begin("old");
        keeper.answer(&Secret::of("right"));

        assert!(keeper.changed_from.is_some());

        keeper.leaves();

        assert!(keeper.changed_from.is_none());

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
