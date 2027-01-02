use std::{
    env,
    ffi::{OsStr, OsString},
    fs::{self, DirBuilder, Permissions},
    io,
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt},
    },
    path::{Path, PathBuf},
};

use rustix::process::getuid;
use vde_supervisor::{Importance, Part};

pub const VARIABLE: &str = "SSH_AUTH_SOCK";

const PROGRAM: &str = "ssh-agent";
const FOLDER: &str = "vde";
const ONLY_THE_OWNER: u32 = 0o700;
const OTHERS: u32 = 0o077;
const LONGEST_SOCKET_PATH: usize = 108;
const OTHER_AGENTS: [&str; 5] = [
    "ssh-agent.socket",
    "openssh_agent",
    "gcr/ssh",
    "keyring/ssh",
    "gnupg/S.gpg-agent.ssh",
];

pub struct SshAgent {
    program: PathBuf,
    socket: PathBuf,
}

impl SshAgent {
    pub fn prepared(runtime_folder: &Path, display: &str) -> Option<Self> {
        Self::prepared_with(runtime_folder, display, |name| env::var_os(name))
    }

    pub(crate) fn prepared_with(
        runtime_folder: &Path,
        display: &str,
        said: impl Fn(&str) -> Option<OsString>,
    ) -> Option<Self> {
        if said(VARIABLE).is_some_and(|value| !value.is_empty()) {
            return None;
        }

        if another_agent_is_in(runtime_folder) {
            return None;
        }

        let program = program_on(said("PATH").as_deref()?)?;
        let folder = runtime_folder.join(FOLDER);
        let socket = folder.join(format!("{display}.ssh-agent"));

        if socket.as_os_str().as_bytes().len() >= LONGEST_SOCKET_PATH {
            tracing::warn!(
                path = %socket.display(),
                "the ssh-agent socket path is too long for a Unix socket, so no agent begins"
            );
            return None;
        }

        if let Err(error) = own_folder(&folder) {
            tracing::warn!(
                path = %folder.display(),
                error = &error as &dyn std::error::Error,
                "VDE's folder in the runtime directory is not for the person alone, so no ssh-agent begins"
            );
            return None;
        }

        if let Err(error) = without_socket(&socket) {
            tracing::warn!(
                path = %socket.display(),
                error = &error as &dyn std::error::Error,
                "a stale ssh-agent socket could not be cleared, so no agent begins"
            );
            return None;
        }

        Some(Self { program, socket })
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }

    pub fn part(&self) -> Part {
        Part {
            name: PROGRAM,
            program: self.program.clone(),
            arguments: vec!["-D".into(), "-a".into(), self.socket.clone().into()],
            environment: Vec::new(),
            importance: Importance::Replaceable,
            stdin: None,
            own_socket: Some(self.socket.clone()),
        }
    }
}

impl Drop for SshAgent {
    fn drop(&mut self) {
        let _ = without_socket(&self.socket);
    }
}

fn another_agent_is_in(runtime_folder: &Path) -> bool {
    OTHER_AGENTS.iter().any(|name| {
        fs::metadata(runtime_folder.join(name)).is_ok_and(|about| about.file_type().is_socket())
    })
}

fn program_on(path: &OsStr) -> Option<PathBuf> {
    env::split_paths(path)
        .filter(|folder| !folder.as_os_str().is_empty())
        .map(|folder| folder.join(PROGRAM))
        .find(|candidate| is_executable(candidate))
}

fn is_executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|about| about.is_file() && about.mode() & 0o111 != 0)
}

fn own_folder(folder: &Path) -> io::Result<()> {
    match DirBuilder::new().mode(ONLY_THE_OWNER).create(folder) {
        Ok(()) => fs::set_permissions(folder, Permissions::from_mode(ONLY_THE_OWNER))?,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }

    let about = fs::symlink_metadata(folder)?;

    if !about.is_dir() || about.uid() != getuid().as_raw() || about.mode() & OTHERS != 0 {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }

    Ok(())
}

fn without_socket(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(about) if about.file_type().is_socket() => match fs::remove_file(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        },

        Ok(_) => Err(io::Error::from(io::ErrorKind::AlreadyExists)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        env,
        ffi::OsString,
        fs::{self, Permissions},
        os::{
            fd::OwnedFd,
            unix::{
                ffi::OsStrExt,
                fs::PermissionsExt,
                net::{UnixListener, UnixStream},
            },
        },
        path::{Path, PathBuf},
        process::{self, Command},
        thread,
        time::{Duration, Instant},
    };

    use rustix::{
        io::Errno,
        net::sockopt::socket_peercred,
        process::{Signal, kill_process, test_kill_process},
    };
    use vde_supervisor::{Ended, Importance, Part, Supervisor};

    use super::{
        FOLDER, LONGEST_SOCKET_PATH, OTHER_AGENTS, PROGRAM, SshAgent, VARIABLE, is_executable,
        program_on,
    };

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-ssh-{name}-{}", process::id()));

            let _ = fs::remove_dir_all(&folder);

            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fake_agent_in(folder: &Path) -> PathBuf {
        let bin = folder.join("bin");
        let agent = bin.join(PROGRAM);

        fs::create_dir_all(&bin).unwrap();
        fs::write(&agent, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&agent, Permissions::from_mode(0o700)).unwrap();
        bin
    }

    fn with_path(bin: &Path, auth_sock: Option<&str>) -> impl Fn(&str) -> Option<OsString> {
        let path = OsString::from(bin);
        let auth_sock = auth_sock.map(OsString::from);

        move |name| match name {
            "PATH" => Some(path.clone()),
            VARIABLE => auth_sock.clone(),
            _ => None,
        }
    }

    #[test]
    fn begun_where_nothing_is_there_and_a_stale_socket_is_cleared() {
        let folder = Folder::new("begun");
        let run = folder.0.join("run");
        let bin = fake_agent_in(&folder.0);

        fs::create_dir_all(&run).unwrap();

        let agent = SshAgent::prepared_with(&run, "wayland-0", with_path(&bin, None)).unwrap();
        let part = agent.part();

        assert_eq!(agent.socket(), run.join(FOLDER).join("wayland-0.ssh-agent"));
        assert_eq!(
            fs::metadata(run.join(FOLDER)).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(part.name, PROGRAM);
        assert_eq!(part.program, bin.join(PROGRAM));
        assert_eq!(
            part.arguments,
            vec![
                OsString::from("-D"),
                OsString::from("-a"),
                agent.socket().into(),
            ]
        );
        assert_eq!(part.importance, Importance::Replaceable);
        assert_eq!(part.own_socket.as_deref(), Some(agent.socket()));

        let socket = agent.socket().to_path_buf();

        drop(agent);

        let _stale = UnixListener::bind(&socket).unwrap();

        assert!(socket.exists());

        let again = SshAgent::prepared_with(&run, "wayland-0", with_path(&bin, Some(""))).unwrap();

        assert!(!again.socket().exists());

        drop(again);
        fs::write(&socket, "not a socket").unwrap();

        assert!(SshAgent::prepared_with(&run, "wayland-0", with_path(&bin, None)).is_none());
        assert_eq!(fs::read_to_string(&socket).unwrap(), "not a socket");
    }

    #[test]
    fn not_begun_when_an_agent_is_already_named_in_the_environment() {
        let folder = Folder::new("named");
        let run = folder.0.join("run");
        let bin = fake_agent_in(&folder.0);

        fs::create_dir_all(&run).unwrap();

        assert!(
            SshAgent::prepared_with(&run, "wayland-0", with_path(&bin, Some("/tmp/existing")))
                .is_none()
        );
        assert!(!run.join(FOLDER).exists());
    }

    #[test]
    fn not_begun_when_ssh_agent_is_not_on_the_path() {
        let folder = Folder::new("absent");
        let run = folder.0.join("run");
        let empty_bin = folder.0.join("empty");
        let not_runnable = folder.0.join("nonexec");

        fs::create_dir_all(&run).unwrap();
        fs::create_dir_all(&empty_bin).unwrap();
        fs::create_dir_all(&not_runnable).unwrap();
        fs::write(not_runnable.join(PROGRAM), "").unwrap();
        fs::set_permissions(not_runnable.join(PROGRAM), Permissions::from_mode(0o600)).unwrap();

        assert!(SshAgent::prepared_with(&run, "wayland-0", |_| None).is_none());
        assert!(SshAgent::prepared_with(&run, "wayland-0", with_path(&empty_bin, None)).is_none());
        assert!(
            SshAgent::prepared_with(&run, "wayland-0", with_path(&not_runnable, None)).is_none()
        );
    }

    #[test]
    fn not_begun_when_another_agents_socket_lies_in_the_runtime_directory() {
        for (number, name) in OTHER_AGENTS.iter().enumerate() {
            let folder = Folder::new(&format!("other-{number}"));
            let run = folder.0.join("run");
            let bin = fake_agent_in(&folder.0);
            let socket = run.join(name);

            fs::create_dir_all(socket.parent().unwrap()).unwrap();

            let _listener = UnixListener::bind(&socket).unwrap();

            assert!(
                SshAgent::prepared_with(&run, "wayland-0", with_path(&bin, None)).is_none(),
                "begun despite {name}"
            );
        }
    }

    #[test]
    fn not_begun_when_vdes_folder_is_open_to_others() {
        let folder = Folder::new("open");
        let run = folder.0.join("run");
        let own = run.join(FOLDER);
        let bin = fake_agent_in(&folder.0);

        fs::create_dir_all(&own).unwrap();
        fs::set_permissions(&own, Permissions::from_mode(0o755)).unwrap();

        assert!(SshAgent::prepared_with(&run, "wayland-0", with_path(&bin, None)).is_none());
    }

    #[test]
    fn not_begun_when_the_socket_path_reaches_the_unix_limit() {
        let folder = Folder::new("long");
        let bin = fake_agent_in(&folder.0);
        let mut run = folder.0.join("run");

        while run
            .join(FOLDER)
            .join("wayland-0.ssh-agent")
            .as_os_str()
            .as_bytes()
            .len()
            < LONGEST_SOCKET_PATH
        {
            run.push("longer-segment");
        }

        fs::create_dir_all(&run).unwrap();

        assert!(SshAgent::prepared_with(&run, "wayland-0", with_path(&bin, None)).is_none());
        assert!(!run.join(FOLDER).exists());
    }

    #[test]
    fn the_real_ssh_agent_serves_keys_and_leaves_nothing_behind_when_the_supervisor_ends() {
        let Some(path) = env::var_os("PATH") else {
            eprintln!("skipping: PATH is not set");
            return;
        };

        let Some(_) = program_on(&path) else {
            eprintln!("skipping: ssh-agent is not on PATH");
            return;
        };

        let has_tool = |tool: &str| {
            env::split_paths(&path)
                .any(|dir| !dir.as_os_str().is_empty() && is_executable(&dir.join(tool)))
        };

        if !has_tool("ssh-add") || !has_tool("ssh-keygen") {
            eprintln!("skipping: ssh-add or ssh-keygen is not on PATH");
            return;
        }

        let folder = Folder::new("real");
        let run = folder.0.join("run");
        let key = folder.0.join("test_key");

        fs::create_dir_all(&run).unwrap();

        let agent = SshAgent::prepared_with(&run, "wayland-0", |name| {
            (name == "PATH").then(|| path.clone())
        })
        .expect("real ssh-agent prepared");
        let socket = agent.socket().to_path_buf();
        let (keep_read, keep_write) = UnixStream::pair().unwrap();
        let keeper = Part {
            name: "keeper",
            program: "/bin/sh".into(),
            arguments: vec!["-c".into(), "cat >/dev/null".into()],
            environment: Vec::new(),
            importance: Importance::Vital,
            stdin: Some(OwnedFd::from(keep_read)),
            own_socket: None,
        };

        let parts = vec![keeper, agent.part()];

        let running = thread::spawn(move || {
            Supervisor::new(parts)
                .expect("a supervisor")
                .run()
                .expect("a supervised session")
        });

        let deadline = Instant::now() + Duration::from_secs(5);
        let connection = loop {
            match UnixStream::connect(&socket) {
                Ok(stream) => break stream,
                Err(_) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
                Err(error) => panic!("ssh-agent did not listen at {}: {error}", socket.display()),
            }
        };
        let agent_pid = socket_peercred(&connection).unwrap().pid;

        drop(connection);

        let before = Command::new("ssh-add")
            .arg("-l")
            .env_clear()
            .env("PATH", &path)
            .env(VARIABLE, &socket)
            .output()
            .unwrap();

        assert_eq!(
            before.status.code(),
            Some(1),
            "expected empty agent, got stdout={} stderr={}",
            String::from_utf8_lossy(&before.stdout),
            String::from_utf8_lossy(&before.stderr),
        );

        let keygen = Command::new("ssh-keygen")
            .args(["-t", "ed25519", "-N", "", "-C", "vde-test-key", "-q", "-f"])
            .arg(&key)
            .env_clear()
            .env("PATH", &path)
            .output()
            .unwrap();

        assert!(
            keygen.status.success(),
            "ssh-keygen failed: {}",
            String::from_utf8_lossy(&keygen.stderr)
        );

        let added = Command::new("ssh-add")
            .arg(&key)
            .env_clear()
            .env("PATH", &path)
            .env(VARIABLE, &socket)
            .output()
            .unwrap();

        assert!(
            added.status.success(),
            "ssh-add failed: {}",
            String::from_utf8_lossy(&added.stderr)
        );

        let after = Command::new("ssh-add")
            .arg("-l")
            .env_clear()
            .env("PATH", &path)
            .env(VARIABLE, &socket)
            .output()
            .unwrap();

        assert!(
            after.status.success(),
            "ssh-add -l failed: {}",
            String::from_utf8_lossy(&after.stderr)
        );
        assert!(
            String::from_utf8_lossy(&after.stdout).contains("vde-test-key"),
            "listed keys did not contain the added key: {}",
            String::from_utf8_lossy(&after.stdout)
        );

        kill_process(agent_pid, Signal::KILL).unwrap();

        let restart_deadline = Instant::now() + Duration::from_secs(5);
        let restarted_pid = loop {
            if let Ok(stream) = UnixStream::connect(&socket)
                && let Ok(cred) = socket_peercred(&stream)
                && cred.pid != agent_pid
            {
                break cred.pid;
            }

            assert!(
                Instant::now() < restart_deadline,
                "ssh-agent did not come back at {} after SIGKILL",
                socket.display()
            );

            thread::sleep(Duration::from_millis(20));
        };

        let after_restart = Command::new("ssh-add")
            .arg("-l")
            .env_clear()
            .env("PATH", &path)
            .env(VARIABLE, &socket)
            .output()
            .unwrap();

        assert_eq!(
            after_restart.status.code(),
            Some(1),
            "restarted agent did not answer cleanly: stdout={} stderr={}",
            String::from_utf8_lossy(&after_restart.stdout),
            String::from_utf8_lossy(&after_restart.stderr),
        );

        drop(keep_write);

        assert_eq!(running.join().unwrap(), Ended::LoggedOut);
        assert_eq!(test_kill_process(agent_pid), Err(Errno::SRCH));
        assert_eq!(test_kill_process(restarted_pid), Err(Errno::SRCH));
        assert!(!socket.exists());

        drop(agent);
    }
}
