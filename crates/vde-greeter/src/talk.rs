use std::{
    collections::VecDeque,
    io,
    os::unix::net::UnixStream,
    sync::mpsc::{Receiver, Sender, channel},
    thread,
    time::Duration,
};

use vde_core::Secret;
use vde_greet::{DOOR, Error, FingerNews, Refusal, Reply, Request, Welcome, Wire};
use vde_status::Signed;

pub type Challenged = ([u8; 32], Vec<String>);

#[derive(Clone, Debug)]
pub struct Attempt {
    pub user: String,
    pub password: Secret,
    pub desktop: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyAnswer {
    pub credential: Vec<u8>,
    pub signed: Signed,
}

#[derive(Clone, Debug)]
pub enum Asked {
    Attempt(Attempt),
    Answer {
        step: u32,
        secret: Secret,
    },
    Cancel,
    Challenge {
        user: String,
        tells: Sender<Option<Challenged>>,
    },
    Signed {
        answer: KeyAnswer,
        desktop: String,
    },
    ReadsFingers {
        user: String,
    },
    LeavesFingers,
    EntersByTheFinger {
        desktop: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Told {
    Welcome(Welcome),
    Refused(Refusal),
    Change {
        step: u32,
        said: Vec<String>,
        prompt: String,
    },
    Changed {
        said: Vec<String>,
    },
    Unchanged {
        said: Vec<String>,
    },
    NoSuchDesktop,
    Begins,
    Lost,
    Finger(FingerNews),
    NotProven(Refusal),
}

#[derive(Debug)]
pub enum Incoming {
    Asked(Asked),
    Heard(Result<Reply, Error>),
}

#[derive(Clone, Debug)]
pub struct Talk(Sender<Incoming>);

struct Held<'a> {
    wire: Wire<UnixStream>,
    incoming: &'a Receiver<Incoming>,
    told: &'a dyn Fn(Told),
    waiting: VecDeque<Asked>,
    questions: u32,
    is_changing: bool,
    offered: Vec<String>,
}

impl Talk {
    pub fn begun(told: impl Fn(Told) + Send + 'static) -> Self {
        let (asks, incoming) = channel();
        let hears = asks.clone();

        thread::spawn(move || {
            let ended = UnixStream::connect(DOOR)
                .map_err(|source| Error::Broken { source })
                .and_then(|stream| held(stream, hears, &incoming, &told));

            if let Err(error) = ended {
                eprintln!("vde-greeter: nobody can be let in: {error}");
                told(Told::Lost);
            }
        });

        Self(asks)
    }

    pub fn attempt(&self, attempt: Attempt) {
        self.asks(Asked::Attempt(attempt));
    }

    pub fn answer(&self, step: u32, secret: Secret) {
        self.asks(Asked::Answer { step, secret });
    }

    pub fn cancel(&self) {
        self.asks(Asked::Cancel);
    }

    pub fn challenge(&self, user: &str) -> Option<Challenged> {
        const ANSWERED_WITHIN: Duration = Duration::from_secs(10);

        let (tells, told) = channel();

        self.asks(Asked::Challenge {
            user: user.to_owned(),
            tells,
        });
        told.recv_timeout(ANSWERED_WITHIN).ok().flatten()
    }

    pub fn signed(&self, answer: KeyAnswer, desktop: String) {
        self.asks(Asked::Signed { answer, desktop });
    }

    pub fn reads_fingers(&self, user: &str) {
        self.asks(Asked::ReadsFingers {
            user: user.to_owned(),
        });
    }

    pub fn leaves_fingers(&self) {
        self.asks(Asked::LeavesFingers);
    }

    pub fn enters_by_the_finger(&self, desktop: String) {
        self.asks(Asked::EntersByTheFinger { desktop });
    }

    fn asks(&self, asked: Asked) {
        let _ = self.0.send(Incoming::Asked(asked));
    }

    #[cfg(test)]
    pub const fn heard_by(asks: Sender<Incoming>) -> Self {
        Self(asks)
    }
}

fn held(
    stream: UnixStream,
    hears: Sender<Incoming>,
    incoming: &Receiver<Incoming>,
    told: &dyn Fn(Told),
) -> Result<(), Error> {
    let mut listening = Wire::over(
        stream
            .try_clone()
            .map_err(|source| Error::Broken { source })?,
    );

    told(Told::Welcome(listening.hear()?));
    thread::spawn(move || {
        loop {
            let heard = listening.hear::<Reply>();
            let is_over = heard.is_err();

            if hears.send(Incoming::Heard(heard)).is_err() || is_over {
                return;
            }
        }
    });

    Held {
        wire: Wire::over(stream),
        incoming,
        told,
        waiting: VecDeque::new(),
        questions: 0,
        is_changing: false,
        offered: Vec::new(),
    }
    .goes_on()
}

impl Held<'_> {
    fn goes_on(mut self) -> Result<(), Error> {
        while let Some(asked) = self.next()? {
            let Some(mut answer) = self.hears_out(asked)? else {
                continue;
            };

            self.is_changing = matches!(answer, Told::Change { .. });

            if let Told::Change { step, .. } = &mut answer {
                self.questions += 1;
                *step = self.questions;
            }

            let is_over = answer == Told::Begins;

            (self.told)(answer);

            if is_over {
                break;
            }
        }

        Ok(())
    }

    fn next(&mut self) -> Result<Option<Asked>, Error> {
        if let Some(asked) = self.waiting.pop_front() {
            return Ok(Some(asked));
        }

        loop {
            match self.incoming.recv() {
                Ok(Incoming::Asked(asked)) => return Ok(Some(asked)),
                Ok(Incoming::Heard(Ok(Reply::Finger(news)))) => (self.told)(Told::Finger(news)),
                Ok(Incoming::Heard(Ok(_))) => return Err(out_of_turn()),
                Ok(Incoming::Heard(Err(error))) => return Err(error),
                Err(_) => return Ok(None),
            }
        }
    }

    fn asks(&mut self, request: &Request) -> Result<Reply, Error> {
        self.wire.say(request)?;

        loop {
            match self.incoming.recv() {
                Ok(Incoming::Asked(asked)) => self.waiting.push_back(asked),

                Ok(Incoming::Heard(Ok(Reply::Finger(news)))) => (self.told)(Told::Finger(news)),
                Ok(Incoming::Heard(heard)) => return heard,
                Err(_) => return Err(out_of_turn()),
            }
        }
    }

    fn hears_out(&mut self, asked: Asked) -> Result<Option<Told>, Error> {
        match asked {
            Asked::Attempt(attempt) => self.tries(attempt).map(Some),

            Asked::Answer { step, secret } if step == self.questions => {
                let reply = self.asks(&Request::Answer(secret))?;

                told_of(reply).map(Some)
            }

            Asked::Answer { .. } => Ok(None),

            Asked::Cancel => {
                self.questions += 1;
                self.is_changing = false;
                self.asks(&Request::Cancel)?;
                Ok(None)
            }

            Asked::Challenge { user, tells } => {
                let challenged = self.is_challenged(user)?;
                let _ = tells.send(challenged);

                Ok(None)
            }

            Asked::LeavesFingers => {
                self.asks(&Request::LeavesFingers)?;
                Ok(None)
            }

            _ if self.is_changing => Ok(None),

            Asked::ReadsFingers { user } => {
                let news = match self.asks(&Request::ReadsFingers { user })? {
                    Reply::ReadsFingers(news) => news,
                    _ => FingerNews::Silent,
                };

                (self.told)(Told::Finger(news));
                Ok(None)
            }

            Asked::Signed { answer, desktop } => self.signs(&answer, desktop).map(Some),

            Asked::EntersByTheFinger { desktop } => {
                self.proves(&Request::WasTheFinger, desktop).map(Some)
            }
        }
    }

    fn is_challenged(&mut self, user: String) -> Result<Option<Challenged>, Error> {
        if self.is_changing {
            return Ok(None);
        }

        Ok(match self.asks(&Request::AsksForAChallenge { user })? {
            Reply::Challenge { challenge, keys } => {
                self.offered.clone_from(&keys);
                Some((challenge, keys))
            }

            _ => None,
        })
    }

    fn signs(&mut self, answer: &KeyAnswer, desktop: String) -> Result<Told, Error> {
        let credential = vde_password::hex(&answer.credential);
        let which = self
            .offered
            .iter()
            .position(|line| line.split(' ').nth(1) == Some(credential.as_str()));

        let Some(which) = which else {
            return Ok(Told::NotProven(Refusal::NotProven));
        };

        self.proves(
            &Request::Signed {
                which,
                data: answer.signed.data.clone(),
                signature: answer.signed.signature.clone(),
            },
            desktop,
        )
    }

    fn proves(&mut self, by: &Request, desktop: String) -> Result<Told, Error> {
        match self.asks(by)? {
            Reply::Granted => self.starts(desktop),

            Reply::Refused(why @ (Refusal::HasExpired | Refusal::MustChangeThePassword)) => {
                Ok(Told::Refused(why))
            }

            Reply::Refused(why) => Ok(Told::NotProven(why)),
            _ => Err(out_of_turn()),
        }
    }

    fn tries(&mut self, attempt: Attempt) -> Result<Told, Error> {
        let Attempt {
            user,
            password,
            desktop,
        } = attempt;

        let mut reply = self.asks(&Request::Begin { user })?;

        if matches!(reply, Reply::Ask { .. }) {
            reply = self.asks(&Request::Answer(password))?;
        }

        if reply == Reply::Granted {
            return self.starts(desktop);
        }

        told_of(reply)
    }

    fn starts(&mut self, desktop: String) -> Result<Told, Error> {
        let reply = self.asks(&Request::Start { desktop })?;

        if reply == Reply::NoSuchDesktop {
            self.asks(&Request::Cancel)?;

            return Ok(Told::NoSuchDesktop);
        }

        told_of(reply)
    }
}

fn told_of(reply: Reply) -> Result<Told, Error> {
    match reply {
        Reply::Starting => Ok(Told::Begins),
        Reply::Refused(why) => Ok(Told::Refused(why)),
        Reply::Change { said, prompt } => Ok(Told::Change {
            step: 0,
            said,
            prompt,
        }),
        Reply::Changed { said } => Ok(Told::Changed { said }),
        Reply::Unchanged { said } => Ok(Told::Unchanged { said }),
        _ => Err(out_of_turn()),
    }
}

fn out_of_turn() -> Error {
    Error::Broken {
        source: io::ErrorKind::InvalidData.into(),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        os::unix::net::UnixStream,
        sync::mpsc::{Receiver, Sender, channel},
        thread,
        time::Duration,
    };

    use vde_core::Secret;
    use vde_greet::{
        Authenticator, Error, FingerNews, Launcher, Login, Refusal, Reply, Request, Step, Welcome,
        Wire,
    };
    use vde_status::Signed;

    use super::{Attempt, KeyAnswer, Talk, Told, held};

    const AGAIN: Refusal = Refusal::Wrong {
        again_in: Duration::ZERO,
    };

    struct OnePassword;

    struct OneDesktop;

    impl Authenticator for OnePassword {
        fn begin(&mut self, _: &str) -> Step {
            Step::Ask {
                prompt: "Password".to_owned(),
                is_hidden: true,
            }
        }

        fn answer(&mut self, secret: &Secret) -> Step {
            match secret.reveal() {
                "right" => Step::Granted,
                "run out" => asks("New password:"),
                "newer" => asks("Retype new password:"),
                "newer again" => Step::Changed { said: Vec::new() },
                _ => Step::Refused(AGAIN),
            }
        }

        fn cancel(&mut self) {}

        fn challenge(&mut self, user: &str) -> Reply {
            if user == "ada" {
                Reply::Challenge {
                    challenge: [3; 32],
                    keys: vec!["key 0a 04 who 0 0 x".to_owned()],
                }
            } else {
                Reply::Refused(Refusal::NotOffered)
            }
        }

        fn signed(&mut self, which: usize, (data, _): (Vec<u8>, Vec<u8>)) -> Step {
            if which == 0 && data == [1] {
                Step::Granted
            } else {
                Step::Refused(Refusal::NotProven)
            }
        }

        fn reads_fingers(&mut self, _: &str) -> Reply {
            Reply::ReadsFingers(FingerNews::Silent)
        }

        fn was_the_finger(&mut self) -> Step {
            Step::Granted
        }
    }

    fn asks(prompt: &str) -> Step {
        Step::Change {
            said: Vec::new(),
            prompt: prompt.to_owned(),
        }
    }

    impl Launcher for OneDesktop {
        fn start(&mut self, _: &str, desktop: &str) -> bool {
            desktop == "vde"
        }
    }

    fn at_a_door() -> (Talk, Receiver<Told>, Sender<FingerNews>) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let (asks, incoming) = channel();
        let (tells, told) = channel();
        let (finds, found) = channel::<FingerNews>();
        let hears = asks.clone();

        thread::spawn(move || -> Result<(), Error> {
            let mut beside = Wire::over(theirs.try_clone().unwrap());
            let mut wire = Wire::over(theirs);
            let mut login = Login::new(OnePassword, OneDesktop);

            wire.say(&Welcome::default())?;
            thread::spawn(move || {
                for news in found {
                    let _ = beside.say(&Reply::Finger(news));
                }
            });

            loop {
                let request: Request = wire.hear()?;

                wire.say(&login.told(request))?;
            }
        });
        thread::spawn(move || {
            held(ours, hears, &incoming, &|answer| {
                let _ = tells.send(answer);
            })
        });

        assert_eq!(told.recv().unwrap(), Told::Welcome(Welcome::default()));

        (Talk::heard_by(asks), told, finds)
    }

    fn attempt(password: &str, desktop: &str) -> Attempt {
        Attempt {
            user: "ada".to_owned(),
            password: Secret::of(password),
            desktop: desktop.to_owned(),
        }
    }

    fn signed(credential: u8, data: u8) -> KeyAnswer {
        KeyAnswer {
            credential: vec![credential],
            signed: Signed {
                credential: None,
                data: vec![data],
                signature: Vec::new(),
            },
        }
    }

    #[test]
    fn one_can_try_again_after_a_wrong_password_and_after_a_desktop_that_is_gone() {
        let (talk, told, _finds) = at_a_door();

        for (password, desktop, answer) in [
            ("left", "vde", Told::Refused(AGAIN)),
            ("right", "gone", Told::NoSuchDesktop),
            ("left", "vde", Told::Refused(AGAIN)),
            ("right", "vde", Told::Begins),
        ] {
            talk.attempt(attempt(password, desktop));

            assert_eq!(told.recv().unwrap(), answer);
        }
    }

    #[test]
    fn a_password_that_has_run_out_is_changed_question_by_question_and_one_can_give_up_in_between()
    {
        let (talk, told, _finds) = at_a_door();
        let prompt = |step, prompt: &str| Told::Change {
            step,
            said: Vec::new(),
            prompt: prompt.to_owned(),
        };

        talk.attempt(attempt("run out", "vde"));

        assert_eq!(told.recv().unwrap(), prompt(1, "New password:"));

        talk.cancel();
        talk.answer(1, Secret::of("newer"));
        talk.attempt(attempt("run out", "vde"));

        assert_eq!(told.recv().unwrap(), prompt(3, "New password:"));

        talk.answer(1, Secret::of("newer"));
        talk.answer(3, Secret::of("newer"));

        assert_eq!(told.recv().unwrap(), prompt(4, "Retype new password:"));

        talk.answer(3, Secret::of("newer"));
        talk.answer(4, Secret::of("newer again"));

        assert_eq!(told.recv().unwrap(), Told::Changed { said: Vec::new() });

        talk.attempt(attempt("right", "vde"));

        assert_eq!(told.recv().unwrap(), Told::Begins);
    }

    #[test]
    fn a_key_or_a_finger_lets_in_and_what_is_not_proven_leaves_the_password_to_be_typed() {
        let (talk, told, finds) = at_a_door();

        assert_eq!(
            talk.challenge("ada"),
            Some(([3; 32], vec!["key 0a 04 who 0 0 x".to_owned()]))
        );
        assert_eq!(talk.challenge("bea"), None);

        for wrong in [signed(0x0b, 1), signed(0x0a, 2)] {
            talk.signed(wrong, "vde".to_owned());

            assert_eq!(told.recv().unwrap(), Told::NotProven(Refusal::NotProven));
        }

        talk.reads_fingers("ada");

        assert_eq!(told.recv().unwrap(), Told::Finger(FingerNews::Silent));

        for news in [FingerNews::Press, FingerNews::NotThatOne] {
            finds.send(news).unwrap();

            assert_eq!(told.recv().unwrap(), Told::Finger(news));
        }

        talk.attempt(attempt("left", "vde"));

        assert_eq!(told.recv().unwrap(), Told::Refused(AGAIN));

        talk.signed(signed(0x0a, 1), "vde".to_owned());

        assert_eq!(told.recv().unwrap(), Told::Begins);

        let (talk, told, _finds) = at_a_door();

        talk.enters_by_the_finger("vde".to_owned());

        assert_eq!(told.recv().unwrap(), Told::Begins);
    }

    #[test]
    fn while_a_password_is_being_changed_neither_a_key_nor_a_finger_is_heard() {
        let (talk, told, _finds) = at_a_door();

        talk.attempt(attempt("run out", "vde"));

        assert!(matches!(told.recv().unwrap(), Told::Change { step: 1, .. }));
        assert_eq!(talk.challenge("ada"), None);

        talk.enters_by_the_finger("vde".to_owned());
        talk.signed(signed(0x0a, 1), "vde".to_owned());
        talk.answer(1, Secret::of("newer"));

        assert!(matches!(told.recv().unwrap(), Told::Change { step: 2, .. }));
    }
}
