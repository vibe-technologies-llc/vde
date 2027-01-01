use std::{
    env,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use vde_core::Secret;

use crate::caller::{Tool, Trusted};

pub const REPEATS_WHAT_IT_HEARS: &str = "VDE_ASKPASS_REPEATS";

#[derive(Debug)]
pub struct Trial {
    program: PathBuf,
}

impl Trial {
    pub fn of(trusted: &Trusted) -> Option<Self> {
        (trusted.tool == Tool::SshKeygen)
            .then(|| Self::by(format!("/proc/{}/exe", trusted.process.id)))
    }

    pub fn by(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
        }
    }

    pub fn opens(&self, key: &Path, passphrase: &Secret) -> io::Result<bool> {
        let mut tries = Command::new(&self.program)
            .arg("-y")
            .arg("-f")
            .arg(key)
            .env_clear()
            .env("SSH_ASKPASS", env::current_exe()?)
            .env("SSH_ASKPASS_REQUIRE", "force")
            .env(REPEATS_WHAT_IT_HEARS, "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;

        let is_told = tries.stdin.take().map_or(Ok(()), |mut asked| {
            asked.write_all(passphrase.reveal().as_bytes())?;
            asked.write_all(b"\n")
        });
        let has_opened = tries.wait()?.success();

        match is_told {
            Err(error) if error.kind() != io::ErrorKind::BrokenPipe => Err(error),
            _ => Ok(has_opened),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, fs::Permissions, os::unix::fs::PermissionsExt, path::Path, process};

    use vde_core::Secret;

    use super::Trial;

    #[test]
    fn a_passphrase_is_tried_without_being_seen_among_the_words_of_a_command() {
        let folder = env::temp_dir().join(format!("vde-askpass-trial-{}", process::id()));
        let program = folder.join("keygen");
        let words = folder.join("words");

        fs::create_dir_all(&folder).unwrap();
        fs::write(
            &program,
            format!(
                "#!/bin/sh\necho \"$*\" > {}\nread -r said\n[ \"$said\" = 'right one' ]\n",
                words.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&program, Permissions::from_mode(0o755)).unwrap();

        let trial = Trial::by(&program);
        let opens = |said: &str| {
            trial
                .opens(Path::new("/keys/id"), &Secret::of(said))
                .unwrap()
        };

        assert!(opens("right one"));
        assert!(!opens("wrong one"));
        assert_eq!(fs::read_to_string(&words).unwrap(), "-y -f /keys/id\n");
        assert!(
            Trial::by(folder.join("gone"))
                .opens(Path::new("/keys/id"), &Secret::of("any"))
                .is_err()
        );

        fs::remove_dir_all(folder).unwrap();
    }
}
