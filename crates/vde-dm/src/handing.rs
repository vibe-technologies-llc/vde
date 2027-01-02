use std::{
    fs::{self, Permissions},
    io,
    os::{
        fd::{AsFd, OwnedFd},
        unix::{
            fs::{PermissionsExt, chown},
            net::{UnixListener, UnixStream},
        },
    },
    path::{Path, PathBuf},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    net::sockopt::socket_peercred,
    pipe::pipe,
};
use vde_core::Secret;
use vde_kin::{Kin, Session};
use vde_password::Person;
use vde_vault::{Line, Recipe};

use crate::run;

#[derive(Debug)]
pub struct Handing {
    path: PathBuf,
    lasts: Option<(OwnedFd, JoinHandle<()>)>,
}

#[derive(Clone, Debug)]
pub struct Held {
    pub password: Secret,
    pub former: Option<Secret>,
}

impl Handing {
    pub fn begun(person: &Person, held: Held, unit: String) -> Self {
        let path = vde_vault::handed_over_at(person.number);

        Self::at(path, person.number, held, move |asking| {
            is_of_the_unit(asking, &unit)
        })
    }

    fn at(
        path: PathBuf,
        whose: u32,
        held: Held,
        may_have_it: impl Fn(&UnixStream) -> bool + Send + 'static,
    ) -> Self {
        const LASTS: Duration = Duration::from_secs(120);

        let lasts = opened(&path, whose).and_then(|listener| {
            let (ends, lasts) = pipe()?;
            let path = path.clone();

            let handing = thread::spawn(move || {
                let until = Instant::now() + LASTS;

                while let Some(asking) = next(&listener, &ends, until) {
                    let is_theirs = socket_peercred(&asking)
                        .is_ok_and(|peer| peer.uid.as_raw() == whose)
                        && may_have_it(&asking);

                    if !is_theirs {
                        tracing::warn!("somebody else asked for the key of the keyring");
                        continue;
                    }

                    if let Err(error) = hands(asking, &held) {
                        tracing::warn!(
                            error = &error as &dyn std::error::Error,
                            "the keyring did not get its key"
                        );
                    }

                    break;
                }

                let _ = fs::remove_file(path);
            });
            Ok((lasts, handing))
        });

        Self {
            path,
            lasts: lasts
                .inspect_err(|error| {
                    tracing::warn!(
                        error = error as &dyn std::error::Error,
                        "the keyring will have to ask for the password"
                    );
                })
                .ok(),
        }
    }
}

impl Drop for Handing {
    fn drop(&mut self) {
        if let Some((lasts, handing)) = self.lasts.take() {
            drop(lasts);

            let _ = handing.join();
        }

        let _ = fs::remove_file(&self.path);
    }
}

fn opened(path: &Path, whose: u32) -> io::Result<UnixListener> {
    const ONLY_THE_OWNER: u32 = 0o600;

    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }

    let listener = UnixListener::bind(path)?;

    fs::set_permissions(path, Permissions::from_mode(ONLY_THE_OWNER))?;
    chown(path, Some(whose), None)?;
    Ok(listener)
}

fn next(listener: &UnixListener, ends: &OwnedFd, until: Instant) -> Option<UnixStream> {
    let left = Timespec::try_from(until.saturating_duration_since(Instant::now())).ok()?;
    let mut polled = [
        PollFd::new(listener, PollFlags::IN),
        PollFd::from_borrowed_fd(ends.as_fd(), PollFlags::empty()),
    ];

    poll(&mut polled, Some(&left)).ok()?;

    if polled[1].revents().is_empty() && polled[0].revents().contains(PollFlags::IN) {
        listener.accept().ok().map(|(asking, _)| asking)
    } else {
        None
    }
}

fn is_of_the_unit(asking: &UnixStream, unit: &str) -> bool {
    run::leader_of(unit)
        .is_ok_and(|leader| Session::led_by(leader, None).knows(asking) == Kin::Part)
}

fn hands(asking: UnixStream, held: &Held) -> vde_vault::Result<()> {
    const PATIENCE: Duration = Duration::from_secs(5);

    asking
        .set_read_timeout(Some(PATIENCE))
        .and_then(|()| asking.set_write_timeout(Some(PATIENCE)))
        .map_err(|source| vde_vault::Error::LineBroke { source })?;

    let mut line = Line::over(asking);

    let recipe: Recipe = line.hears()?;

    line.says(&recipe.makes(&held.password)?)?;

    let Some(former) = &held.former else {
        return Ok(());
    };

    match line.hears::<Recipe>() {
        Ok(again) => line.says(&again.makes(former)?),
        Err(vde_vault::Error::LineBroke { .. }) => Ok(()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use std::{env, os::unix::net::UnixStream, path::PathBuf, process};

    use rustix::process::getuid;
    use vde_core::Secret;
    use vde_vault::{Key, Line, Recipe};

    use super::{Handing, Held};

    fn at(name: &str) -> PathBuf {
        env::temp_dir().join(format!("vde-handing-{name}-{}", process::id()))
    }

    fn held(password: &str, former: Option<&str>) -> Held {
        Held {
            password: Secret::of(password),
            former: former.map(Secret::of),
        }
    }

    #[test]
    fn the_key_of_the_former_password_is_handed_over_as_well_where_it_was_just_changed() {
        for former in [Some("former"), None] {
            let path = at(&format!("former-{}", former.is_some()));
            let _handing = Handing::at(
                path.clone(),
                getuid().as_raw(),
                held("newer", former),
                |_| true,
            );
            let recipe = Recipe::fresh().unwrap();
            let mut line = Line::over(UnixStream::connect(&path).unwrap());

            line.says(&recipe).unwrap();

            assert_eq!(
                line.hears::<Key>().unwrap(),
                recipe.makes(&Secret::of("newer")).unwrap()
            );

            let _ = line.says(&recipe);

            assert_eq!(
                line.hears::<Key>().ok(),
                former.map(|former| recipe.makes(&Secret::of(former)).unwrap())
            );
        }
    }

    #[test]
    fn the_key_of_the_keyring_is_handed_over_once_and_never_the_password() {
        let path = at("once");
        let password = Secret::of("right");

        let _handing = Handing::at(path.clone(), getuid().as_raw(), held("right", None), |_| {
            true
        });
        let recipe = Recipe::fresh().unwrap();
        let mut line = Line::over(UnixStream::connect(&path).unwrap());

        line.says(&recipe).unwrap();

        assert_eq!(
            line.hears::<Key>().unwrap(),
            recipe.makes(&password).unwrap()
        );

        let again = UnixStream::connect(&path).map(Line::over).map(|mut line| {
            let _ = line.says(&recipe);

            line.hears::<Key>().is_ok()
        });

        assert!(!again.unwrap_or(false));
    }

    #[test]
    fn nobody_else_gets_the_key_and_none_is_left_when_the_session_is_over() {
        let path = at("else");
        let handing = Handing::at(path.clone(), getuid().as_raw(), held("right", None), |_| {
            false
        });
        let mut line = Line::over(UnixStream::connect(&path).unwrap());

        let _ = line.says(&Recipe::fresh().unwrap());

        assert!(line.hears::<Key>().is_err());

        drop(handing);

        assert!(!path.exists());
    }
}
