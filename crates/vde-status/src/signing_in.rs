use std::{
    io,
    net::Shutdown,
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use rustix::net::sockopt::socket_peercred;
use vde_greet::{FromASession, NotShown, SESSIONS_DOOR, ToASession, Wire};

#[derive(Clone, Debug)]
pub struct SigningIn {
    path: PathBuf,
    owner: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum SigningInError {
    #[error("nothing that logs people in is at {}", path.display())]
    NobodyHome {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("what answers as the login manager runs as {user} and is not believed")]
    NotBelieved { user: u32 },
    #[error("who asks the login manager cannot be told")]
    Unanswered(#[source] vde_greet::Error),
    #[error("the login screen did not come: {why:?}")]
    NotShown { why: NotShown },
    #[error("the login manager answered another question")]
    OutOfTurn,
}

#[derive(Debug, Default)]
struct Line {
    stream: Option<UnixStream>,
    is_over: bool,
}

#[derive(Debug)]
pub struct Awaiting {
    line: Arc<Mutex<Line>>,
    _ends: Sender<()>,
}

impl SigningIn {
    pub fn of_the_system() -> Self {
        const ROOT: u32 = 0;

        Self {
            path: PathBuf::from(SESSIONS_DOOR),
            owner: ROOT,
        }
    }

    #[cfg(any(test, feature = "stand-in"))]
    pub fn at(path: &std::path::Path, owner: u32) -> Self {
        Self {
            path: path.to_path_buf(),
            owner,
        }
    }

    pub fn offers_another(&self) -> bool {
        matches!(
            self.asked(FromASession::AsksWhetherAnotherCanSignIn),
            Ok(ToASession::Offers(true))
        )
    }

    pub fn brings_the_login_screen(&self) -> Result<(), SigningInError> {
        match self.asked(FromASession::AsksForTheLoginScreen)? {
            ToASession::Shown => Ok(()),
            ToASession::NotShown(why) => Err(SigningInError::NotShown { why }),
            ToASession::Offers(_) | ToASession::Opens => Err(SigningInError::OutOfTurn),
        }
    }

    pub fn awaits_the_opening(&self, opens: impl Fn() + Send + 'static) -> Awaiting {
        let line: Arc<Mutex<Line>> = Arc::default();
        let (ends, ended) = channel();

        let (door, shared) = (self.clone(), Arc::clone(&line));

        thread::spawn(move || door.waits(&shared, &ended, &opens));

        Awaiting { line, _ends: ends }
    }

    fn asked(&self, asked: FromASession) -> Result<ToASession, SigningInError> {
        const PATIENCE: Duration = Duration::from_secs(15);

        let mut wire = self.entered()?;

        wire.stream()
            .set_read_timeout(Some(PATIENCE))
            .map_err(|source| SigningInError::Unanswered(vde_greet::Error::Broken { source }))?;

        wire.say(&asked)
            .and_then(|()| wire.hear())
            .map_err(SigningInError::Unanswered)
    }

    fn entered(&self) -> Result<Wire<UnixStream>, SigningInError> {
        let nobody = |source| SigningInError::NobodyHome {
            path: self.path.clone(),
            source,
        };

        let stream = UnixStream::connect(&self.path).map_err(nobody)?;
        let user = socket_peercred(&stream)
            .map_err(|errno| nobody(errno.into()))?
            .uid
            .as_raw();

        if user != self.owner {
            return Err(SigningInError::NotBelieved { user });
        }

        Ok(Wire::over(stream))
    }

    fn waits(&self, line: &Mutex<Line>, ended: &Receiver<()>, opens: &impl Fn()) {
        const MOST_TRIES: u32 = 5;
        const FIRST_WAIT: Duration = Duration::from_millis(500);

        let mut wait = FIRST_WAIT;
        let mut was_in = false;

        for _ in 0..=MOST_TRIES {
            match self.entered() {
                Ok(mut wire) => {
                    was_in = true;

                    if !held(line, wire.stream()) {
                        return;
                    }

                    if wire.say(&FromASession::WaitsToBeOpened).is_ok() {
                        while let Ok(told) = wire.hear::<ToASession>() {
                            if told == ToASession::Opens && !line.lock().is_over {
                                opens();
                            }
                        }
                    }
                }

                Err(SigningInError::NobodyHome { .. }) if was_in => {}
                Err(_) => return,
            }

            if ended.recv_timeout(wait) != Err(RecvTimeoutError::Timeout) {
                return;
            }

            wait *= 2;
        }
    }
}

impl Drop for Awaiting {
    fn drop(&mut self) {
        let mut line = self.line.lock();

        line.is_over = true;

        if let Some(stream) = line.stream.take() {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

fn held(line: &Mutex<Line>, stream: &UnixStream) -> bool {
    let mut line = line.lock();

    line.stream = stream.try_clone().ok();
    !line.is_over && line.stream.is_some()
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        io::Read,
        os::unix::net::{UnixListener, UnixStream},
        path::{Path, PathBuf},
        process,
        sync::mpsc::channel,
        thread,
        time::Duration,
    };

    use rustix::process::getuid;
    use vde_greet::{FromASession, NotShown, ToASession, Wire};

    use super::{SigningIn, SigningInError};

    const SOON: Duration = Duration::from_secs(20);

    struct Manager {
        listener: UnixListener,
        path: PathBuf,
    }

    impl Manager {
        fn new(name: &str) -> Self {
            let path = env::temp_dir().join(format!("vde-signing-{name}-{}", process::id()));
            let _ = fs::remove_file(&path);

            Self {
                listener: UnixListener::bind(&path).unwrap(),
                path,
            }
        }

        fn door(&self) -> SigningIn {
            SigningIn::at(&self.path, getuid().as_raw())
        }

        fn heard(&self) -> (Wire<UnixStream>, FromASession) {
            let (stream, _) = self.listener.accept().unwrap();

            stream.set_read_timeout(Some(SOON)).unwrap();

            let mut wire = Wire::over(stream);

            let asked = wire.hear().unwrap();

            (wire, asked)
        }

        fn answers(self, with: ToASession) -> thread::JoinHandle<(Self, FromASession)> {
            thread::spawn(move || {
                let (mut wire, asked) = self.heard();

                wire.say(&with).unwrap();
                (self, asked)
            })
        }
    }

    impl Drop for Manager {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.path);
        }
    }

    #[test]
    fn what_the_login_manager_says_is_taken_for_the_question_that_was_asked() {
        let manager = Manager::new("asks");
        let door = manager.door();

        let answering = manager.answers(ToASession::Offers(true));

        assert!(door.offers_another());

        let (manager, asked) = answering.join().unwrap();

        assert_eq!(asked, FromASession::AsksWhetherAnotherCanSignIn);

        let answering = manager.answers(ToASession::Shown);

        assert!(door.brings_the_login_screen().is_ok());

        let (manager, asked) = answering.join().unwrap();

        assert_eq!(asked, FromASession::AsksForTheLoginScreen);

        let answering = manager.answers(ToASession::NotShown(NotShown::NoFreeConsole));

        assert!(matches!(
            door.brings_the_login_screen(),
            Err(SigningInError::NotShown {
                why: NotShown::NoFreeConsole
            })
        ));

        answering.join().unwrap();
    }

    #[test]
    fn where_nobody_logs_people_in_nothing_is_offered_and_nothing_comes() {
        let door = SigningIn::at(Path::new("/nowhere/session"), 0);

        assert!(!door.offers_another());
        assert!(matches!(
            door.brings_the_login_screen(),
            Err(SigningInError::NobodyHome { .. })
        ));
    }

    #[test]
    fn who_answers_without_being_the_login_manager_is_told_nothing_and_opens_nothing() {
        let manager = Manager::new("stranger");
        let door = SigningIn::at(&manager.path, getuid().as_raw() + 1);

        assert!(matches!(
            door.brings_the_login_screen(),
            Err(SigningInError::NotBelieved { .. })
        ));

        let (opens, opened) = channel();
        let awaiting = door.awaits_the_opening(move || {
            let _ = opens.send(());
        });

        let (mut stream, _) = manager.listener.accept().unwrap();

        stream.set_read_timeout(Some(SOON)).unwrap();

        assert_eq!(stream.read(&mut [0; 16]).unwrap(), 0);
        assert!(opened.recv_timeout(Duration::from_millis(300)).is_err());

        drop(awaiting);
    }

    #[test]
    fn who_waits_to_be_opened_hears_it_comes_back_after_a_break_and_hangs_up_once_done() {
        let manager = Manager::new("waits");
        let (opens, opened) = channel();

        let awaiting = manager.door().awaits_the_opening(move || {
            let _ = opens.send(());
        });

        let (mut wire, asked) = manager.heard();

        assert_eq!(asked, FromASession::WaitsToBeOpened);
        assert!(opened.try_recv().is_err());

        wire.say(&ToASession::Opens).unwrap();
        opened.recv_timeout(SOON).unwrap();

        drop(wire);

        let (wire, asked) = manager.heard();

        assert_eq!(asked, FromASession::WaitsToBeOpened);

        drop(awaiting);

        assert_eq!(wire.stream().read(&mut [0; 16]).unwrap(), 0);
        assert!(opened.try_recv().is_err());
    }
}
