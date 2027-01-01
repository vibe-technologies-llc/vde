use std::{
    fs::{self, Permissions},
    io,
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{Sender, channel},
    },
    thread,
    time::Duration,
};

use rustix::process::Pid;
use vde_greet::{Error as NotHeard, FromASession, NotShown, ToASession, Wire};

use crate::{
    error::{Error, Result},
    seating::Event,
    signed_in::SignedIn,
};

#[derive(Debug)]
pub struct SessionsDoor {
    listener: UnixListener,
    served: Served,
}

#[derive(Clone, Debug)]
pub struct Served {
    pub signed_in: SignedIn,
    pub events: Sender<Event>,
    pub leader_of: fn(u32) -> Option<Pid>,
    pub may_another_sign_in: fn() -> bool,
}

impl SessionsDoor {
    pub fn opened(path: &Path, served: Served) -> Result<Self> {
        const ANYBODY_MAY_KNOCK: u32 = 0o666;

        let opened = || {
            match fs::remove_file(path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }

            let listener = UnixListener::bind(path)?;

            fs::set_permissions(path, Permissions::from_mode(ANYBODY_MAY_KNOCK))?;
            Ok(listener)
        };

        Ok(Self {
            listener: opened().map_err(|source| Error::Door {
                path: path.to_path_buf(),
                source,
            })?,
            served,
        })
    }

    pub fn attended(self) {
        const MOST_AT_ONCE: usize = 16;

        let Self { listener, served } = self;

        thread::spawn(move || {
            let attending = Arc::new(AtomicUsize::new(0));

            for asking in listener.incoming() {
                let asking = match asking {
                    Ok(asking) => asking,

                    Err(error) => {
                        tracing::warn!(
                            error = &error as &dyn std::error::Error,
                            "somebody at the door of the sessions was not let in"
                        );
                        continue;
                    }
                };

                let Some(console) = served
                    .signed_in
                    .console_of_the_part(&asking, served.leader_of)
                else {
                    tracing::debug!("who is no part of a session begun here was turned away");
                    continue;
                };

                if attending.fetch_add(1, Ordering::AcqRel) >= MOST_AT_ONCE {
                    attending.fetch_sub(1, Ordering::AcqRel);
                    continue;
                }

                let (served, attending) = (served.clone(), Arc::clone(&attending));

                thread::spawn(move || {
                    if let Err(error) = served.attend(console, asking) {
                        tracing::debug!(
                            why = &error as &dyn std::error::Error,
                            "a part of a session was not heard out"
                        );
                    }

                    attending.fetch_sub(1, Ordering::AcqRel);
                });
            }
        });
    }
}

impl Served {
    fn attend(&self, console: u32, asking: UnixStream) -> std::result::Result<(), NotHeard> {
        const PATIENCE: Duration = Duration::from_secs(5);
        const ANSWERED_WITHIN: Duration = Duration::from_secs(10);

        asking
            .set_read_timeout(Some(PATIENCE))
            .and_then(|()| asking.set_write_timeout(Some(PATIENCE)))
            .map_err(|source| NotHeard::Broken { source })?;

        let mut wire = Wire::over(asking);

        match wire.hear::<FromASession>()? {
            FromASession::AsksWhetherAnotherCanSignIn => {
                wire.say(&ToASession::Offers((self.may_another_sign_in)()))
            }

            FromASession::AsksForTheLoginScreen => {
                let (answers, answered) = channel();

                let _ = self.events.send(Event::Asks { console, answers });
                let answer = answered
                    .recv_timeout(ANSWERED_WITHIN)
                    .unwrap_or(ToASession::NotShown(NotShown::DidNotCome));

                wire.say(&answer)
            }

            FromASession::WaitsToBeOpened => {
                self.signed_in.lock_waits(console, wire);
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests;
