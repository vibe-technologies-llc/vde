use std::{
    io::{self, Read, Write},
    os::unix::net::UnixStream,
    sync::mpsc::{Receiver, Sender, channel},
    thread,
};

use vde_core::Secret;
use vde_greet::{DOOR, Error, Refusal, Reply, Request, Welcome, Wire};

#[derive(Clone, Debug)]
pub struct Attempt {
    pub user: String,
    pub password: Secret,
    pub desktop: String,
}

#[derive(Clone, Debug)]
pub enum Asked {
    Attempt(Attempt),
    Answer { step: u32, secret: Secret },
    Cancel,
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
}

#[derive(Clone, Debug)]
pub struct Talk(Sender<Asked>);

impl Talk {
    pub fn begun(told: impl Fn(Told) + Send + 'static) -> Self {
        let (asks, asked) = channel();

        thread::spawn(move || {
            let ended = UnixStream::connect(DOOR)
                .map_err(|source| Error::Broken { source })
                .and_then(|stream| held(Wire::over(stream), &asked, &told));

            if let Err(error) = ended {
                eprintln!("vde-greeter: nobody can be let in: {error}");
                told(Told::Lost);
            }
        });

        Self(asks)
    }

    pub fn attempt(&self, attempt: Attempt) {
        let _ = self.0.send(Asked::Attempt(attempt));
    }

    pub fn answer(&self, step: u32, secret: Secret) {
        let _ = self.0.send(Asked::Answer { step, secret });
    }

    pub fn cancel(&self) {
        let _ = self.0.send(Asked::Cancel);
    }

    #[cfg(test)]
    pub const fn heard_by(asks: Sender<Asked>) -> Self {
        Self(asks)
    }
}

fn held(
    mut wire: Wire<impl Read + Write>,
    asked: &Receiver<Asked>,
    told: &impl Fn(Told),
) -> Result<(), Error> {
    told(Told::Welcome(wire.hear()?));

    let mut questions = 0;

    for asked in asked {
        let mut answer = match asked {
            Asked::Attempt(attempt) => tried(&mut wire, attempt)?,

            Asked::Answer { step, secret } if step == questions => {
                let reply = answer_to(&mut wire, &Request::Answer(secret))?;

                told_of(reply)?
            }

            Asked::Answer { .. } => continue,

            Asked::Cancel => {
                questions += 1;
                answer_to(&mut wire, &Request::Cancel)?;
                continue;
            }
        };

        if let Told::Change { step, .. } = &mut answer {
            questions += 1;
            *step = questions;
        }

        let is_over = answer == Told::Begins;

        told(answer);

        if is_over {
            break;
        }
    }

    Ok(())
}

fn answer_to(wire: &mut Wire<impl Read + Write>, request: &Request) -> Result<Reply, Error> {
    wire.say(request)?;
    wire.hear::<Reply>()
}

fn tried(wire: &mut Wire<impl Read + Write>, attempt: Attempt) -> Result<Told, Error> {
    let Attempt {
        user,
        password,
        desktop,
    } = attempt;

    let mut reply = answer_to(wire, &Request::Begin { user })?;

    if matches!(reply, Reply::Ask { .. }) {
        reply = answer_to(wire, &Request::Answer(password))?;
    }

    if reply == Reply::Granted {
        reply = answer_to(wire, &Request::Start { desktop })?;
    }

    if reply == Reply::NoSuchDesktop {
        answer_to(wire, &Request::Cancel)?;

        return Ok(Told::NoSuchDesktop);
    }

    told_of(reply)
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

        Reply::Ask { .. }
        | Reply::Granted
        | Reply::NoSuchDesktop
        | Reply::Cancelled
        | Reply::OutOfTurn => Err(Error::Broken {
            source: io::ErrorKind::InvalidData.into(),
        }),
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
    use vde_greet::{Authenticator, Error, Launcher, Login, Refusal, Reply, Step, Welcome, Wire};

    use super::{Asked, Attempt, Told, held};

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

    fn at_a_door() -> (Sender<Asked>, Receiver<Told>) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let (asks, asked) = channel();
        let (tells, told) = channel();

        thread::spawn(move || -> Result<(), Error> {
            let mut wire = Wire::over(theirs);
            let mut login = Login::new(OnePassword, OneDesktop);

            wire.say(&Welcome::default())?;

            loop {
                let reply: Reply = login.told(wire.hear()?);

                wire.say(&reply)?;
            }
        });
        thread::spawn(move || {
            held(Wire::over(ours), &asked, &|answer| {
                let _ = tells.send(answer);
            })
        });

        assert_eq!(told.recv().unwrap(), Told::Welcome(Welcome::default()));

        (asks, told)
    }

    fn attempt(password: &str, desktop: &str) -> Asked {
        Asked::Attempt(Attempt {
            user: "ada".to_owned(),
            password: Secret::of(password),
            desktop: desktop.to_owned(),
        })
    }

    #[test]
    fn one_can_try_again_after_a_wrong_password_and_after_a_desktop_that_is_gone() {
        let (asks, told) = at_a_door();

        for (password, desktop, answer) in [
            ("left", "vde", Told::Refused(AGAIN)),
            ("right", "gone", Told::NoSuchDesktop),
            ("left", "vde", Told::Refused(AGAIN)),
            ("right", "vde", Told::Begins),
        ] {
            asks.send(attempt(password, desktop)).unwrap();

            assert_eq!(told.recv().unwrap(), answer);
        }
    }

    #[test]
    fn a_password_that_has_run_out_is_changed_question_by_question_and_one_can_give_up_in_between()
    {
        let (asks, told) = at_a_door();
        let prompt = |step, prompt: &str| Told::Change {
            step,
            said: Vec::new(),
            prompt: prompt.to_owned(),
        };
        let answer = |step, typed: &str| Asked::Answer {
            step,
            secret: Secret::of(typed),
        };

        asks.send(attempt("run out", "vde")).unwrap();

        assert_eq!(told.recv().unwrap(), prompt(1, "New password:"));

        asks.send(Asked::Cancel).unwrap();
        asks.send(answer(1, "newer")).unwrap();
        asks.send(attempt("run out", "vde")).unwrap();

        assert_eq!(told.recv().unwrap(), prompt(3, "New password:"));

        asks.send(answer(1, "newer")).unwrap();
        asks.send(answer(3, "newer")).unwrap();

        assert_eq!(told.recv().unwrap(), prompt(4, "Retype new password:"));

        asks.send(answer(3, "newer")).unwrap();
        asks.send(answer(4, "newer again")).unwrap();

        assert_eq!(told.recv().unwrap(), Told::Changed { said: Vec::new() });

        asks.send(attempt("right", "vde")).unwrap();

        assert_eq!(told.recv().unwrap(), Told::Begins);
    }
}
