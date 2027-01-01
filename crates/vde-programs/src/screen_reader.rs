use std::{
    io,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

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
