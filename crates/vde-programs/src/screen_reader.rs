use std::{
    io,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
};

use rustix::process::{Pid, Signal, kill_process};

use crate::command::found;

pub fn screen_reader() -> Option<PathBuf> {
    found("orca")
}

pub fn can_speak() -> bool {
    found("speech-dispatcher").is_some()
}

pub fn begin_the_screen_reader(
    program: &Path,
    environment: &[(&str, PathBuf)],
) -> io::Result<Child> {
    Command::new(program)
        .arg("--replace")
        .envs(environment.iter().map(|(name, said)| (name, said)))
        .stdin(Stdio::null())
        .process_group(0)
        .spawn()
}

pub fn end_the_screen_reader(mut program: Child) -> io::Result<()> {
    let asked = match Pid::from_raw(program.id().cast_signed()) {
        Some(pid) if matches!(program.try_wait(), Ok(None)) => {
            kill_process(pid, Signal::TERM).map_err(io::Error::from)
        }

        _ => Ok(()),
    };

    thread::spawn(move || program.wait());
    asked
}
