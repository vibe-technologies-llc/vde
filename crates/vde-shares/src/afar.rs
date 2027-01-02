use std::{
    env,
    ffi::{OsStr, OsString},
    io::{self, BufRead, BufReader},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{ChildStdin, Command, Stdio},
    sync::Arc,
    thread,
};

use parking_lot::Mutex;

use crate::{
    computer::{Computer, PhoneAddress},
    error::{NotLetGo, Unreached},
};

pub const PROGRAM: &str = "vde-afar";
pub const SUBTYPE: &str = PROGRAM;

const MOUNTED: &[u8] = b"mounted";
const FAILED: &[u8] = b"failed";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arrived {
    pub at: PathBuf,
    pub shown: PathBuf,
}

#[derive(Debug, Default)]
struct Called {
    is_off: bool,
    line: Option<ChildStdin>,
}

#[derive(Clone, Debug, Default)]
pub struct CallOff(Arc<Mutex<Called>>);

impl CallOff {
    pub fn call_off(&self) {
        let mut called = self.0.lock();

        called.is_off = true;
        called.line = None;
    }

    pub fn is_off(&self) -> bool {
        self.0.lock().is_off
    }

    fn holds(&self, line: Option<ChildStdin>) {
        let mut called = self.0.lock();

        if !called.is_off {
            called.line = line;
        }
    }
}

pub fn reach(computer: &Computer, call_off: &CallOff) -> Result<Arrived, Unreached> {
    reach_target(&computer.to_string(), computer.host(), call_off)
}

pub fn reach_phone(
    phone: &PhoneAddress,
    name: &str,
    call_off: &CallOff,
) -> Result<Arrived, Unreached> {
    reach_target(&phone.to_string(), name, call_off)
}

fn reach_target(target: &str, host: &str, call_off: &CallOff) -> Result<Arrived, Unreached> {
    let beside = env::current_exe().map_err(|_| no_helper(host))?;
    let beginner = beside.with_file_name("vde-begin");

    let mut command = if beginner.is_file() {
        let mut command = Command::new(beginner);

        command.arg(PROGRAM).arg(beside.with_file_name(PROGRAM));
        command
    } else {
        Command::new(beside.with_file_name(PROGRAM))
    };

    command.arg(target);
    reached_by(command, host, call_off)
}

fn reached_by(mut command: Command, host: &str, call_off: &CallOff) -> Result<Arrived, Unreached> {
    let called_off = || Unreached::CalledOff {
        host: host.to_owned(),
    };

    if call_off.is_off() {
        return Err(called_off());
    }

    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|_| no_helper(host))?;

    call_off.holds(child.stdin.take());

    let answer = child
        .stdout
        .take()
        .and_then(|out| heard(BufReader::new(out), host));

    thread::spawn(move || child.wait());

    match answer {
        _ if call_off.is_off() => Err(called_off()),
        Some(answer) => answer,
        None => Err(no_helper(host)),
    }
}

fn no_helper(host: &str) -> Unreached {
    Unreached::NoHelper {
        host: host.to_owned(),
    }
}

pub fn said(outcome: &Result<Arrived, Unreached>) -> Vec<u8> {
    let fields: Vec<&[u8]> = match outcome {
        Ok(arrived) => vec![
            MOUNTED,
            arrived.at.as_os_str().as_bytes(),
            arrived.shown.as_os_str().as_bytes(),
        ],
        Err(why) => vec![FAILED, why.code().as_bytes()],
    };

    fields
        .into_iter()
        .flat_map(|field| field.iter().copied().chain([0]))
        .collect()
}

fn heard(from: impl BufRead, host: &str) -> Option<Result<Arrived, Unreached>> {
    const MOST: u64 = 64 << 10;

    let mut from = from.take(MOST);

    let mut field = || {
        let mut field = Vec::new();

        from.read_until(0, &mut field).ok()?;
        (field.pop() == Some(0)).then_some(field)
    };
    let path = |field: Vec<u8>| PathBuf::from(OsString::from_vec(field));

    match field()?.as_slice() {
        MOUNTED => Some(Ok(Arrived {
            at: path(field()?),
            shown: path(field()?),
        })),
        FAILED => Unreached::of_code(&field()?, host).map(Err),
        _ => None,
    }
}

pub fn folder_of_the_computers() -> Option<PathBuf> {
    env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join("vde/afar"))
}

pub fn let_go(at: &Path) -> Result<(), NotLetGo> {
    let not_let_go = |source| NotLetGo {
        at: at.to_path_buf(),
        source,
    };

    unmounted(at, &["-u"])
        .or_else(|_| unmounted(at, &["-u", "-z"]))
        .map_err(not_let_go)
}

fn unmounted(at: &Path, how: &[&str]) -> io::Result<()> {
    let status = Command::new("fusermount3")
        .args(how)
        .arg("--")
        .arg(OsStr::new(at))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;

    if status.success() {
        Ok(())
    } else {
        Err(io::Error::from(io::ErrorKind::ResourceBusy))
    }
}

#[cfg(test)]
mod tests {
    use std::{path::PathBuf, process::Command, thread, time::Duration};

    use super::{Arrived, CallOff, heard, reached_by, said};
    use crate::{Computer, Unreached};

    fn a_computer() -> Computer {
        Computer::read("sftp://box").unwrap()
    }

    fn a_shell(does: &str) -> Command {
        let mut command = Command::new("sh");

        command.args(["-c", does]);
        command
    }

    #[test]
    fn what_the_program_says_is_heard_as_it_was_said() {
        let arrived = Ok(Arrived {
            at: PathBuf::from("/run/a b"),
            shown: PathBuf::from("/run/a b/home/ada"),
        });
        let failed = Err(Unreached::KeyChanged {
            host: "box".to_owned(),
        });

        for outcome in [arrived, failed] {
            assert_eq!(heard(said(&outcome).as_slice(), "box"), Some(outcome));
        }

        for odd in ["", "mounted\0/a", "failed\0what\0", "else\0"] {
            assert_eq!(heard(odd.as_bytes(), "box"), None, "{odd:?}");
        }
    }

    #[test]
    fn a_program_that_ends_without_a_word_did_not_start() {
        let outcome = reached_by(a_shell("exit 1"), a_computer().host(), &CallOff::default());

        assert!(
            matches!(outcome, Err(Unreached::NoHelper { .. })),
            "{outcome:?}"
        );
    }

    #[test]
    fn calling_it_off_closes_the_line_the_program_waits_at() {
        let call_off = CallOff::default();
        let calls = call_off.clone();

        thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            calls.call_off();
        });

        let outcome = reached_by(a_shell("read line; exit 0"), a_computer().host(), &call_off);

        assert!(
            matches!(outcome, Err(Unreached::CalledOff { .. })),
            "{outcome:?}"
        );

        let outcome = reached_by(a_shell("exit 0"), a_computer().host(), &call_off);

        assert!(matches!(outcome, Err(Unreached::CalledOff { .. })));
    }
}
