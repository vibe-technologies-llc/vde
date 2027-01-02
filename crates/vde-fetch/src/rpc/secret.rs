use std::{
    fs::{self, OpenOptions, Permissions},
    io::{self, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::PathBuf,
    process,
};

use vde_core::Secret;

const OWNER_ONLY: u32 = 0o600;
const BYTES: usize = 16;

#[derive(Debug, thiserror::Error)]
pub enum CannotKeep {
    #[error("the secret file {path} could not be read or written")]
    File {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("no random bytes could be had for a secret")]
    NoRandomness(getrandom::Error),
}

#[derive(Clone, Debug)]
pub struct SecretFile(PathBuf);

impl SecretFile {
    pub const fn at(path: PathBuf) -> Self {
        Self(path)
    }

    pub fn read_or_made(&self) -> Result<Secret, CannotKeep> {
        match fs::read_to_string(&self.0) {
            Ok(text) if is_a_secret(text.trim()) => {
                self.keeps_to_the_owner()?;
                Ok(Secret::of(text.trim()))
            }

            Ok(_) => self.made_anew(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => self.made_anew(),
            Err(source) => Err(self.failed(source)),
        }
    }

    pub fn made_anew(&self) -> Result<Secret, CannotKeep> {
        let secret = random_hex::<BYTES>().map_err(CannotKeep::NoRandomness)?;

        self.written(&secret)
            .map_err(|source| self.failed(source))?;
        Ok(Secret::new(secret))
    }

    fn written(&self, secret: &str) -> io::Result<()> {
        let beside = self
            .0
            .with_added_extension(format!("{}.new", process::id()));

        if let Some(folder) = self.0.parent() {
            fs::create_dir_all(folder)?;
        }

        let _ = fs::remove_file(&beside);

        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(OWNER_ONLY)
            .open(&beside)
            .and_then(|mut file| {
                file.set_permissions(Permissions::from_mode(OWNER_ONLY))?;
                file.write_all(secret.as_bytes())?;
                file.sync_all()
            })
            .and_then(|()| fs::rename(&beside, &self.0))
            .inspect_err(|_| {
                let _ = fs::remove_file(&beside);
            })
    }

    fn keeps_to_the_owner(&self) -> Result<(), CannotKeep> {
        fs::set_permissions(&self.0, Permissions::from_mode(OWNER_ONLY))
            .map_err(|source| self.failed(source))
    }

    fn failed(&self, source: io::Error) -> CannotKeep {
        CannotKeep::File {
            path: self.0.clone(),
            source,
        }
    }
}

pub fn random_hex<const N: usize>() -> Result<String, getrandom::Error> {
    let mut bytes = [0; N];

    getrandom::fill(&mut bytes)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn is_a_secret(text: &str) -> bool {
    text.len() >= BYTES * 2 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}
