mod binary;
mod failure;
mod package;
mod scope;
mod telling;
mod waiting;
mod words;

use std::{
    env,
    ffi::OsString,
    io::{self, Read},
    os::unix::process::CommandExt,
    process::{self, Child, Command, ExitCode, Stdio},
    time::Duration,
};

use rustix::process::setsid;

use crate::{failure::Failure, scope::Scope, waiting::ended_within};

const WATCHES: &str = "--watch";
const GOES_ON_ONCE_TOLD: &str = "--once-told";

fn main() -> ExitCode {
    let mut words: Vec<OsString> = env::args_os().skip(1).collect();

    let way = words.first().and_then(|word| word.to_str());

    match way {
        Some(WATCHES) if words.len() > 4 => {
            let command = words.split_off(4);
            let [_, name, icon, id] = &words[..] else {
                return ExitCode::FAILURE;
            };

            let [name, icon, id] = [name, icon, id].map(|word| word.to_string_lossy());

            watches((&name, &icon), &id, &command)
        }

        Some(GOES_ON_ONCE_TOLD) if words.len() > 1 => {
            let _ = io::stdin().read_to_end(&mut Vec::new());
            let _ = setsid();

            becomes(&words[1..], Stdio::null())
        }

        Some(_) if words.len() > 1 => {
            let command = words.split_off(1);

            Scope::asked_for(&words[0].to_string_lossy(), &command).takes(process::id());
            becomes(&command, Stdio::inherit())
        }

        _ => {
            eprintln!("vde-begin: it takes the name of an application and its command");
            ExitCode::FAILURE
        }
    }
}

fn watches((name, icon): (&str, &str), id: &str, command: &[OsString]) -> ExitCode {
    const BEGINS_WITHIN: Duration = Duration::from_secs(5);

    let scope = Scope::asked_for(id, command);

    let mut program = match held_back(command) {
        Ok(program) => program,

        Err(error) => {
            eprintln!("vde-begin: {name} is not watched: {error}");
            scope.takes(process::id());
            return becomes(command, Stdio::inherit());
        }
    };

    scope.takes(program.id());
    drop(program.stdin.take());

    let failure = ended_within(&mut program, BEGINS_WITHIN)
        .and_then(|status| Failure::found_in(command, status));

    if let Some(failure) = failure
        && let Err(error) = telling::tells(name, icon, &failure.told())
    {
        eprintln!("vde-begin: nobody was told that {name} did not start: {error}");
    }

    ExitCode::SUCCESS
}

fn held_back(command: &[OsString]) -> io::Result<Child> {
    Command::new(env::current_exe()?)
        .arg(GOES_ON_ONCE_TOLD)
        .args(command)
        .stdin(Stdio::piped())
        .spawn()
}

fn becomes(command: &[OsString], given: Stdio) -> ExitCode {
    const NOT_FOUND: u8 = 127;
    const NOT_RUN: u8 = 126;

    let error = Command::new(&command[0])
        .args(&command[1..])
        .stdin(given)
        .exec();

    eprintln!("vde-begin: {}: {error}", command[0].display());

    ExitCode::from(if error.kind() == io::ErrorKind::NotFound {
        NOT_FOUND
    } else {
        NOT_RUN
    })
}
