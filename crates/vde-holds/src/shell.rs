use std::{ffi::OsString, os::unix::fs::PermissionsExt, path::PathBuf};

use crate::{
    client::{Client, Engine},
    error::Error,
    json::clean,
};

const ASKED_OF_SH: &str =
    "for shell in bash zsh fish ash sh; do command -v \"$shell\" && exit 0; done; exit 1";
const WITHOUT_SH: [&str; 3] = ["/bin/bash", "/usr/bin/bash", "/bin/ash"];

pub(crate) fn found_in(folders: &[PathBuf], program: &str) -> Option<PathBuf> {
    folders
        .iter()
        .map(|folder| folder.join(program))
        .find(|path| {
            path.metadata()
                .is_ok_and(|told| told.is_file() && told.permissions().mode() & 0o111 != 0)
        })
}

impl Client {
    pub fn shell_of(&self, container: &str) -> Result<String, Error> {
        match self.said_by(container, &["/bin/sh", "-c", ASKED_OF_SH]) {
            Ok((Some(0), said)) => {
                if let Some(shell) = said.lines().next().filter(|line| line.starts_with('/')) {
                    return Ok(clean(shell));
                }
            }

            Ok(_) => {}
            Err(error) => lacking(error)?,
        }

        for shell in WITHOUT_SH {
            match self.said_by(container, &[shell, "-c", "exit 0"]) {
                Ok((Some(0), _)) => return Ok(shell.to_owned()),
                Ok(_) => {}
                Err(error) => lacking(error)?,
            }
        }

        Err(Error::NoShell)
    }

    pub fn shell_command(&self, container: &str) -> Result<Vec<OsString>, Error> {
        let (program, flag) = match self.engine() {
            Engine::Podman => ("podman", "--url"),
            Engine::Docker => ("docker", "--host"),
        };
        let found = found_in(self.programs(), program).ok_or(Error::NoCommandLine { program })?;
        let shell = self.shell_of(container)?;

        let mut address = OsString::from("unix://");

        address.push(self.socket());

        let mut command = vec![found.into_os_string(), flag.into(), address];

        command.extend(
            ["exec", "--interactive", "--tty", "--", container, &shell].map(OsString::from),
        );

        Ok(command)
    }
}

fn lacking(error: Error) -> Result<(), Error> {
    match error {
        Error::Refused { .. } => Ok(()),
        error => Err(error),
    }
}
