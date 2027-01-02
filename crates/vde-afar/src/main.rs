mod error;
mod fuse;
mod link;
#[cfg(test)]
mod many_at_once;
mod mount;
mod names;
mod nodes;
mod phone;
#[cfg(test)]
mod phone_tests;
mod reading;
mod served;
#[cfg(test)]
mod stand_in;
mod tree;
mod writing;

use std::{
    env,
    ffi::OsString,
    io::{self, Read, Write},
    os::unix::{ffi::OsStringExt, net::UnixStream},
    path::{Component, Path, PathBuf},
    process::{self, ExitCode},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use fuser::Session;
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use vde_phones_client::{Client as PhonesClient, DeviceKey};
use vde_sftp::{Destination, Sftp, Ssh, Unreached as SftpUnreached, sftp};
use vde_shares::{
    Arrived, Computer, PhoneAddress, Unreached, folder_of_the_computers, let_go, said,
};

use crate::{
    error::{Error, Result},
    fuse::Fuse,
    link::{DialFailure, Dials, Link},
    phone::PhoneDialer,
    served::Served,
    tree::Tree,
};

enum Target {
    Computer(Computer),
    Phone(PhoneAddress),
}

struct Again {
    ssh: Ssh,
    computer: Computer,
}

struct Serving {
    tree: Arc<Tree>,
    session: Session<Fuse<Tree>>,
    at: PathBuf,
}

#[derive(Default)]
struct Ending {
    is_called_off: AtomicBool,
    serves: parking_lot::Mutex<Option<(Arc<Tree>, PathBuf)>>,
}

impl Dials for Again {
    fn dials(&self) -> std::result::Result<Sftp, DialFailure> {
        dial(&self.ssh, &self.computer, true, &|| false).map_err(DialFailure::GiveUp)
    }
}

fn dial(
    ssh: &Ssh,
    computer: &Computer,
    is_quiet: bool,
    is_called_off: &dyn Fn() -> bool,
) -> std::result::Result<Sftp, Unreached> {
    let target =
        Destination::new(computer.host(), computer.person(), computer.port()).ok_or_else(|| {
            Unreached::NotReached {
                host: computer.host().to_owned(),
            }
        })?;

    ssh.dials(&target, is_quiet, is_called_off)
        .map_err(|why| match why {
            SftpUnreached::NotReached { host } => Unreached::NotReached { host },
            SftpUnreached::NotKnown { host } => Unreached::NotKnown { host },
            SftpUnreached::KeyChanged { host } => Unreached::KeyChanged { host },
            SftpUnreached::NotTrusted { host } => Unreached::NotTrusted { host },
            SftpUnreached::Refused { host } => Unreached::Refused { host },
            SftpUnreached::NoSftp { host } => Unreached::NoSftp { host },
            SftpUnreached::NoSsh { host } => Unreached::NoSsh { host },
            SftpUnreached::CalledOff { host } => Unreached::CalledOff { host },
        })
}

impl Ending {
    fn is_called_off(&self) -> bool {
        self.is_called_off.load(Ordering::SeqCst)
    }

    fn ends(&self) {
        const LONGEST_TO_WRITE: Duration = Duration::from_secs(3);

        self.is_called_off.store(true, Ordering::SeqCst);

        let Some((tree, at)) = self.serves.lock().take() else {
            return;
        };
        let (says, settled) = mpsc::channel();
        let settles = Arc::clone(&tree);

        thread::spawn(move || {
            settles.settles();
            says.send(())
        });

        if settled.recv_timeout(LONGEST_TO_WRITE).is_err() {
            eprintln!("vde-afar: not all was written before it had to end");
        }

        if let Err(error) = let_go(&at) {
            eprintln!("vde-afar: {error}");
        }

        mount::removes(&at);
        tree.hangs_up();
        process::exit(0);
    }
}

fn main() -> ExitCode {
    vde_core::outcome("vde-afar", done())
}

fn done() -> Result<()> {
    let raw = env::args().nth(1).ok_or(Error::NoComputer)?;
    let target = PhoneAddress::read(&raw)
        .map(Target::Phone)
        .or_else(|| Computer::read(&raw).map(Target::Computer))
        .ok_or(Error::NoComputer)?;
    let ending = Arc::new(Ending::default());

    heeds_signals(&ending).map_err(|source| Error::NotHeard { source })?;
    heeds_the_caller(&ending);

    let outcome = match &target {
        Target::Computer(computer) => arrives(computer, &ending),
        Target::Phone(phone) => arrives_phone(phone, &ending),
    };
    let serving = match outcome {
        Ok((arrived, serving)) => {
            tells(&said(&Ok(arrived)));
            serving
        }

        Err(why) => {
            tells(&said(&Err(why.clone())));
            eprintln!("vde-afar: {why}");
            None
        }
    };

    serving.map_or(Ok(()), |serving| serves(serving, &ending))
}

fn arrives(
    computer: &Computer,
    ending: &Ending,
) -> std::result::Result<(Arrived, Option<Serving>), Unreached> {
    let host = || computer.host().to_owned();

    if !mount::is_fuse_here() {
        return Err(Unreached::NoFuse { host: host() });
    }

    let at = folder_of_the_computers()
        .ok_or_else(|| Unreached::NoFolder { host: host() })?
        .join(computer.folder_name());

    mount::clears_what_is_dead();

    let already = || {
        let shown = computer
            .below
            .as_deref()
            .map_or_else(|| at.clone(), |below| mount::shown_in(&at, below));

        (
            Arrived {
                at: at.clone(),
                shown,
            },
            None,
        )
    };

    if mount::is_mounted(&at) {
        return Ok(already());
    }

    let ssh = Ssh::of_the_system();
    let sftp = dial(&ssh, computer, false, &|| ending.is_called_off())?;
    let below = match &computer.below {
        Some(below) => below.clone(),
        None => home_of(&sftp).unwrap_or_else(|| PathBuf::from("/")),
    };

    if mount::is_mounted(&at) {
        return Ok(already());
    }

    mount::made(&at).map_err(|error| {
        eprintln!("vde-afar: {}: {error}", at.display());
        Unreached::NoFolder { host: host() }
    })?;

    let again = Again {
        ssh,
        computer: computer.clone(),
    };
    let tree = Arc::new(Tree::new(
        Link::new(sftp, again),
        PathBuf::from("/"),
        at.clone(),
    ));
    let source = computer.without_a_path().to_string();

    let session = mount::mounted(&tree, &source, &at).map_err(|error| {
        eprintln!("vde-afar: {} is not mounted: {error}", at.display());
        mount::removes(&at);
        Unreached::NoFuse { host: host() }
    })?;

    *ending.serves.lock() = Some((Arc::clone(&tree), at.clone()));

    Ok((
        Arrived {
            at: at.clone(),
            shown: mount::shown_in(&at, &below),
        },
        Some(Serving { tree, session, at }),
    ))
}

fn arrives_phone(
    phone: &PhoneAddress,
    ending: &Arc<Ending>,
) -> std::result::Result<(Arrived, Option<Serving>), Unreached> {
    let source = phone.to_string();
    let host = || source.clone();

    if !mount::is_fuse_here() {
        return Err(Unreached::NoFuse { host: host() });
    }

    let at = folder_of_the_computers()
        .ok_or_else(|| Unreached::NoFolder { host: host() })?
        .join(phone.folder_name());

    mount::clears_what_is_dead();

    if mount::is_mounted(&at) {
        return Ok((
            Arrived {
                at: at.clone(),
                shown: at,
            },
            None,
        ));
    }

    let on_forgotten_ending = Arc::clone(ending);
    let dialer = PhoneDialer::new(
        PhonesClient::here(),
        DeviceKey(phone.0),
        host(),
        Some(Arc::new(move || {
            let ending = Arc::clone(&on_forgotten_ending);

            thread::spawn(move || ending.ends());
        })),
    );
    let sftp = dialer.open()?;

    if mount::is_mounted(&at) {
        return Ok((
            Arrived {
                at: at.clone(),
                shown: at,
            },
            None,
        ));
    }

    mount::made(&at).map_err(|error| {
        eprintln!("vde-afar: {}: {error}", at.display());
        Unreached::NoFolder { host: host() }
    })?;

    let tree = Arc::new(Tree::new(
        Link::new(sftp, dialer),
        PathBuf::from("/"),
        at.clone(),
    ));
    let session = mount::mounted(&tree, &source, &at).map_err(|error| {
        eprintln!("vde-afar: {} is not mounted: {error}", at.display());
        mount::removes(&at);
        Unreached::NoFuse { host: host() }
    })?;

    *ending.serves.lock() = Some((Arc::clone(&tree), at.clone()));

    Ok((
        Arrived {
            at: at.clone(),
            shown: at.clone(),
        },
        Some(Serving { tree, session, at }),
    ))
}

fn home_of(sftp: &Sftp) -> Option<PathBuf> {
    let asked = sftp.realpath(Path::new("."));
    let names = sftp.get(asked).and_then(sftp::names).ok()??;
    let home = PathBuf::from(OsString::from_vec(names.into_iter().next()?.name));

    is_below_the_top(&home).then_some(home)
}

fn is_below_the_top(path: &Path) -> bool {
    path.is_absolute() && !path.components().any(|part| part == Component::ParentDir)
}

fn serves(serving: Serving, ending: &Ending) -> Result<()> {
    let served = serving.session.run();

    ending.serves.lock().take();
    serving.tree.settles();
    mount::removes(&serving.at);
    served.map_err(|source| Error::NotServed { source })
}

fn tells(answer: &[u8]) {
    let mut out = io::stdout().lock();

    if let Err(error) = out.write_all(answer).and_then(|()| out.flush()) {
        eprintln!("vde-afar: nobody heard how it went: {error}");
    }
}

fn heeds_signals(ending: &Arc<Ending>) -> io::Result<()> {
    let (mut heard, says) = UnixStream::pair()?;

    for signal in [SIGTERM, SIGINT, SIGHUP] {
        signal_hook::low_level::pipe::register(signal, says.try_clone()?)?;
    }

    let ending = Arc::clone(ending);

    thread::spawn(move || {
        while heard.read_exact(&mut [0]).is_ok() {
            ending.ends();
        }
    });
    Ok(())
}

fn heeds_the_caller(ending: &Arc<Ending>) {
    let ending = Arc::clone(ending);

    thread::spawn(move || {
        let mut heard = [0; 64];

        while matches!(io::stdin().read(&mut heard), Ok(1..)) {}

        if ending.serves.lock().is_none() {
            ending.is_called_off.store(true, Ordering::SeqCst);
        }
    });
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{home_of, is_below_the_top};
    use crate::stand_in::{Says, made_up};

    #[test]
    fn a_home_that_would_lead_out_of_the_mount_is_not_gone_to() {
        for (said, is_taken) in [("/home/ada", true), ("/../..", false), ("home", false)] {
            let sftp =
                made_up(move |_| Says::Names(vec![(said.as_bytes().to_vec(), 0o040_755, 0)]));

            assert_eq!(home_of(&sftp).is_some(), is_taken, "{said}");
        }

        assert!(!is_below_the_top(Path::new("/a/../..")));
    }
}
