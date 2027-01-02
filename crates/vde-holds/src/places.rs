use std::{
    env,
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::{Path, PathBuf},
    process::Command,
};

use crate::{error::Error, json::clean, shell::found_in};

const SYSTEM_DOCKER: &str = "/run/docker.sock";
const SYSTEM_PODMAN: &str = "/run/podman/podman.sock";
const ADMINISTRATOR: u32 = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Socket {
    OwnPodman,
    Named,
    OwnDocker,
    SystemDocker,
    SystemPodman,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    Yours,
    Root,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Ready,
    SocketOff,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub socket: Socket,
    pub path: PathBuf,
    pub reach: Reach,
    pub standing: Standing,
}

#[derive(Clone, Debug)]
pub struct Places {
    pub runtime: Option<PathBuf>,
    pub docker_host: Option<String>,
    pub system_docker: PathBuf,
    pub system_podman: PathBuf,
    pub programs: Vec<PathBuf>,
}

fn is_there(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|told| told.file_type().is_socket())
}

fn reach_of(path: &Path) -> Reach {
    match path.metadata() {
        Ok(told) if told.uid() != ADMINISTRATOR => Reach::Yours,
        _ => Reach::Root,
    }
}

impl Places {
    pub fn of_this_session() -> Self {
        Self {
            runtime: env::var_os("XDG_RUNTIME_DIR")
                .map(PathBuf::from)
                .filter(|folder| folder.is_absolute()),
            docker_host: env::var("DOCKER_HOST").ok(),
            system_docker: SYSTEM_DOCKER.into(),
            system_podman: SYSTEM_PODMAN.into(),
            programs: env::var_os("PATH")
                .map(|path| env::split_paths(&path).collect())
                .unwrap_or_default(),
        }
    }

    fn named(&self) -> Option<PathBuf> {
        self.docker_host
            .as_deref()?
            .strip_prefix("unix://")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    }

    pub fn offers(&self) -> Vec<Offer> {
        let own_podman = self
            .runtime
            .as_ref()
            .map(|folder| folder.join("podman/podman.sock"));
        let own_docker = self
            .runtime
            .as_ref()
            .map(|folder| folder.join("docker.sock"));
        let mut offers: Vec<Offer> = Vec::new();

        let candidates = [
            (Socket::OwnPodman, own_podman),
            (Socket::Named, self.named()),
            (Socket::OwnDocker, own_docker),
            (Socket::SystemDocker, Some(self.system_docker.clone())),
            (Socket::SystemPodman, Some(self.system_podman.clone())),
        ];

        for (socket, path) in candidates {
            let Some(path) = path else {
                continue;
            };
            let standing = if is_there(&path) {
                Standing::Ready
            } else if socket == Socket::OwnPodman && found_in(&self.programs, "podman").is_some() {
                Standing::SocketOff
            } else {
                continue;
            };

            if offers.iter().any(|offer| offer.path == path) {
                continue;
            }

            let reach = match socket {
                Socket::SystemDocker | Socket::SystemPodman => Reach::Root,
                Socket::OwnPodman | Socket::OwnDocker => Reach::Yours,

                Socket::Named if path == self.system_docker || path == self.system_podman => {
                    Reach::Root
                }

                Socket::Named => reach_of(&path),
            };

            offers.push(Offer {
                socket,
                path,
                reach,
                standing,
            });
        }

        offers
    }

    pub fn start_own_podman(&self) -> Result<(), Error> {
        let systemctl = found_in(&self.programs, "systemctl").ok_or(Error::NoCommandLine {
            program: "systemctl",
        })?;
        let told = Command::new(systemctl)
            .args(["--user", "start", "podman.socket"])
            .output()
            .map_err(Error::Io)?;

        if told.status.success() {
            Ok(())
        } else {
            Err(Error::NotStarted {
                said: clean(&String::from_utf8_lossy(&told.stderr)),
            })
        }
    }
}
