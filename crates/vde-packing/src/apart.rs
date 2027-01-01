mod hearing;
mod ring;
mod telling;

use std::{
    ffi::OsString,
    fs::File,
    io::{self, Seek},
    os::unix::ffi::OsStringExt,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use vde_apart::{Handed, Pourer};
use vde_core::Secret;

pub(crate) use self::{
    hearing::{Heard, Moving},
    telling::{Outlet, Teller, framed},
};
use crate::{
    error::{Error, Result},
    packing::{Editing, edited},
    tar::Sparse,
    tree::{Limits, Why},
    unpacking::{Reading, pours_out, tells_the_entries, tested},
};

static UNPACKS: Pourer = Pourer {
    asked: "--unpacks-archives",
    prepares: knows_the_time_zone,
    pours: reads_an_archive,
    patience: Duration::from_secs(120),
};

#[derive(Deserialize, Serialize)]
pub(crate) struct Asked<'a> {
    pub name: OsString,
    #[serde(borrow)]
    pub password: Option<&'a str>,
    pub limits: Limits,
    pub job: Job,
}

#[derive(Deserialize, Serialize)]
pub(crate) enum Job {
    Unpack { chosen: Option<Vec<OsString>> },
    Test,
    Pour,
    Edit(Editing),
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) enum Told {
    Begins,
    Expects(u64),
    Advanced(u64),
    Folder {
        place: Vec<u8>,
        changed: Option<i64>,
    },
    File {
        place: Vec<u8>,
        changed: Option<i64>,
        runs: bool,
    },
    Sparse {
        place: Vec<u8>,
        changed: Option<i64>,
        runs: bool,
        sparse: Sparse,
    },
    Bytes(u32),
    Held(u32),
    Within {
        at: u64,
        length: u64,
    },
    Ends,
    Link {
        place: Vec<u8>,
        target: Vec<u8>,
        changed: Option<i64>,
    },
    HardLink {
        place: Vec<u8>,
        target: Option<Vec<u8>>,
    },
    LeftOut {
        place: Vec<u8>,
        why: Why,
    },
    Wants,
    Done(u64),
    Failed(Fault),
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) enum Fault {
    Read(i32),
    Written(i32),
    NotAnArchive,
    HoldsFiles,
    Rar,
    Damaged(String),
    UnknownMethod,
    TooMuchMemory,
    Sparse(String),
    NeedsPassword,
    WrongPassword,
    UnsafeName(String),
    TooMany(u64),
    NameTaken(Vec<u8>),
    CannotEdit,
    ZipNotWritten(String),
    SevenZipNotWritten(String),
    NameNotText(Vec<u8>),
}

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
struct Said(String);

impl Fault {
    fn of(error: &Error) -> Self {
        let errno = |source: &io::Error| source.raw_os_error().unwrap_or_default();

        match error {
            Error::Read { source, .. } => Self::Read(errno(source)),
            Error::Written { source, .. } => Self::Written(errno(source)),
            Error::NotAnArchive { .. } => Self::NotAnArchive,
            Error::HoldsFiles { .. } => Self::HoldsFiles,
            Error::Rar { .. } => Self::Rar,
            Error::Damaged { source, .. } => Self::Damaged(shortened(source)),
            Error::DamagedZip { source, .. } => Self::Damaged(shortened(source)),
            Error::DamagedSevenZip { source, .. } => Self::Damaged(shortened(source)),
            Error::UnknownMethod { .. } => Self::UnknownMethod,
            Error::TooMuchMemory { .. } => Self::TooMuchMemory,
            Error::Sparse { name, .. } => Self::Sparse(name.clone()),
            Error::NeedsPassword { .. } => Self::NeedsPassword,
            Error::WrongPassword { .. } => Self::WrongPassword,
            Error::UnsafeName { name, .. } => Self::UnsafeName(shortened(name)),
            &Error::TooMany { most, .. } => Self::TooMany(most),

            Error::NameTaken { name, .. } => {
                Self::NameTaken(name.clone().into_os_string().into_vec())
            }

            Error::CannotEdit { .. } => Self::CannotEdit,
            Error::ZipNotWritten { source, .. } => Self::ZipNotWritten(shortened(source)),
            Error::SevenZipNotWritten { source, .. } => Self::SevenZipNotWritten(shortened(source)),

            Error::NameNotText { path } => {
                Self::NameNotText(path.clone().into_os_string().into_vec())
            }

            Error::Twice { .. }
            | Error::NoRoom { .. }
            | Error::Stopped
            | Error::Changed { .. }
            | Error::PasswordNotSupported { .. }
            | Error::ReaderNotStarted { .. }
            | Error::ReaderEnded { .. }
            | Error::ReaderSilent { .. }
            | Error::ReaderGarbled { .. } => Self::Damaged(shortened(error)),
        }
    }

    fn into_error(self, archive: &Path, goal: &Path) -> Error {
        let path = archive.to_path_buf();
        let said = |said| io::Error::new(io::ErrorKind::InvalidData, Said(said));

        match self {
            Self::Read(errno) => Error::read(archive, io::Error::from_raw_os_error(errno)),
            Self::Written(errno) => Error::written(goal, io::Error::from_raw_os_error(errno)),
            Self::NotAnArchive => Error::not_an_archive(archive),
            Self::HoldsFiles => Error::holds_files(archive),
            Self::Rar => Error::Rar { path },
            Self::Damaged(why) => Error::Damaged {
                path,
                source: said(why),
            },
            Self::UnknownMethod => Error::UnknownMethod { path },
            Self::TooMuchMemory => Error::TooMuchMemory { path },
            Self::Sparse(name) => Error::Sparse { path, name },
            Self::NeedsPassword => Error::NeedsPassword { path },
            Self::WrongPassword => Error::WrongPassword { path },
            Self::UnsafeName(name) => Error::UnsafeName { path, name },
            Self::TooMany(most) => Error::TooMany { path, most },
            Self::NameTaken(name) => Error::NameTaken {
                path,
                name: PathBuf::from(OsString::from_vec(name)),
            },
            Self::CannotEdit => Error::CannotEdit { path },
            Self::ZipNotWritten(why) => Error::ZipNotWritten {
                path: goal.to_path_buf(),
                source: zip::result::ZipError::Io(said(why)),
            },
            Self::SevenZipNotWritten(why) => Error::SevenZipNotWritten {
                path: goal.to_path_buf(),
                source: Box::new(said(why).into()),
            },
            Self::NameNotText(name) => Error::NameNotText {
                path: PathBuf::from(OsString::from_vec(name)),
            },
        }
    }
}

fn shortened(said: impl ToString) -> String {
    const LONGEST: usize = 4096;

    let mut said = said.to_string();

    if said.len() > LONGEST {
        said.truncate(said.floor_char_boundary(LONGEST));
    }

    said
}

pub fn reads_apart() -> Option<ExitCode> {
    vde_apart::pours(&[&UNPACKS])
}

fn knows_the_time_zone() {
    TimeZone::system();
}

fn reads_an_archive(handed: Handed) -> io::Result<()> {
    let Handed {
        mut read,
        goal,
        said,
        fed,
        out,
    } = handed;
    let asked: Asked = postcard::from_bytes(&said).map_err(io::Error::other)?;
    let password = asked.password.map(Secret::of);
    let path = PathBuf::from(asked.name);

    let (outlet, goal) = match asked.job {
        Job::Unpack { .. } | Job::Pour => (Outlet::with_a_ring(out, goal, fed.try_clone()?), None),
        Job::Test | Job::Edit(_) => (Outlet::new(out), goal),
    };
    let reading = Reading {
        owner: None,
        password: password.as_ref(),
        limits: asked.limits,
        watching: &outlet,
    };

    read.rewind()?;

    let done = done_for(asked.job, read, (goal, fed), &path, &reading, &outlet);

    outlet.say(&match done {
        Ok(count) => Told::Done(count),
        Err(error) => Told::Failed(Fault::of(&error)),
    });
    outlet.flush()
}

fn done_for(
    job: Job,
    read: File,
    (goal, fed): (Option<File>, File),
    path: &Path,
    reading: &Reading,
    outlet: &Outlet,
) -> Result<u64> {
    match job {
        Job::Unpack { chosen } => {
            tells_the_entries(read, path, reading, chosen.as_deref(), outlet)?;
            Ok(0)
        }

        Job::Test => tested(read, path, reading),

        Job::Pour => {
            pours_out(read, path, reading.watching, outlet)?;
            Ok(0)
        }

        Job::Edit(editing) => {
            let goal = goal.ok_or_else(|| Error::CannotEdit {
                path: path.to_path_buf(),
            })?;

            edited((read, goal, fed), path, reading, editing, outlet)?;
            Ok(0)
        }
    }
}
