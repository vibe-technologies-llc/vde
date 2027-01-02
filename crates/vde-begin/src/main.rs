mod binary;
mod failure;
mod package;
mod scope;
mod telling;
mod tunnel;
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

use crate::{
    failure::Failure,
    scope::Scope,
    tunnel::{Placement, placement_for},
    waiting::ended_within,
};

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
            let id = words[0].to_string_lossy();
            let placement = placement_for(&id);

            if placement == Placement::Refuse {
                eprintln!("vde-begin: {id} was not started because its VPN rule is not active");
                return ExitCode::FAILURE;
            }

            let placed = Scope::asked_for(&id, &command, placement.slice()).takes(process::id());

            if placement == Placement::MustUseTunnel && !placed {
                eprintln!(
                    "vde-begin: {id} was not started because it could not enter its VPN slice"
                );
                return ExitCode::FAILURE;
            }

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

    let placement = placement_for(id);

    if placement == Placement::Refuse {
        if let Err(error) = telling::tells(name, icon, words::vpn_rule_not_active()) {
            eprintln!("vde-begin: nobody was told that {name} did not start: {error}");
        }

        return ExitCode::FAILURE;
    }

    let scope = Scope::asked_for(id, command, placement.slice());

    let mut program = match held_back(command) {
        Ok(program) => program,

        Err(error) => {
            eprintln!("vde-begin: {name} is not watched: {error}");

            if placement == Placement::MustUseTunnel {
                let _ = telling::tells(name, icon, words::vpn_rule_not_active());

                return ExitCode::FAILURE;
            }

            scope.takes(process::id());
            return becomes(command, Stdio::inherit());
        }
    };

    let placed = scope.takes(program.id());

    if placement == Placement::MustUseTunnel && !placed {
        let _ = program.kill();
        let _ = program.wait();

        if let Err(error) = telling::tells(name, icon, words::vpn_rule_not_active()) {
            eprintln!("vde-begin: nobody was told that {name} did not start: {error}");
        }

        return ExitCode::FAILURE;
    }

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
