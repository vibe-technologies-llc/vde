use std::{
    fs::{self, File, Metadata},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use rustix::process::{Pid, getppid};
use vde_work::Asker;

use crate::prompt::plain;

const KNOWN: [(Tool, &str); 24] = [
    (Tool::Ssh, "/usr/bin/ssh"),
    (Tool::Ssh, "/usr/bin/ssh-add"),
    (Tool::Ssh, "/bin/ssh"),
    (Tool::Ssh, "/bin/ssh-add"),
    (Tool::Ssh, "/usr/local/bin/ssh"),
    (Tool::Ssh, "/usr/local/bin/ssh-add"),
    (Tool::Ssh, "/run/current-system/sw/bin/ssh"),
    (Tool::Ssh, "/run/current-system/sw/bin/ssh-add"),
    (Tool::SshKeygen, "/usr/bin/ssh-keygen"),
    (Tool::SshKeygen, "/bin/ssh-keygen"),
    (Tool::SshKeygen, "/usr/local/bin/ssh-keygen"),
    (Tool::SshKeygen, "/run/current-system/sw/bin/ssh-keygen"),
    (Tool::GitRemote, "/usr/lib/git-core/git-remote-http"),
    (Tool::GitRemote, "/usr/libexec/git-core/git-remote-http"),
    (
        Tool::GitRemote,
        "/usr/local/libexec/git-core/git-remote-http",
    ),
    (
        Tool::GitRemote,
        "/run/current-system/sw/libexec/git-core/git-remote-http",
    ),
    (Tool::Git, "/usr/bin/git"),
    (Tool::Git, "/bin/git"),
    (Tool::Git, "/usr/local/bin/git"),
    (Tool::Git, "/run/current-system/sw/bin/git"),
    (Tool::Git, "/usr/lib/git-core/git"),
    (Tool::Git, "/usr/libexec/git-core/git"),
    (Tool::Git, "/usr/local/libexec/git-core/git"),
    (Tool::Git, "/run/current-system/sw/libexec/git-core/git"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Ssh,
    SshKeygen,
    Git,
    GitRemote,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Process {
    pub id: i32,
    pub began: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trusted {
    pub tool: Tool,
    pub process: Process,
    pub folder: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caller {
    pub asker: Asker,
    pub trusted: Option<Trusted>,
}

impl Tool {
    pub fn may_be_answered_from_memory(self, begun_with: &[&[u8]]) -> bool {
        const SIGNS: [&[u8]; 2] = [b"-Y", b"sign"];
        const GOES_WITH_SIGNING: [&[u8]; 5] = [b"-n", b"-f", b"-U", b"-q", b"-O"];

        match self {
            Self::Ssh | Self::GitRemote => true,

            Self::SshKeygen => {
                begun_with.get(1..3) == Some(&SIGNS)
                    && begun_with[3..]
                        .iter()
                        .filter(|word| word.starts_with(b"-"))
                        .all(|word| GOES_WITH_SIGNING.contains(word))
            }

            Self::Git => false,
        }
    }

    const fn asker(self) -> Asker {
        match self {
            Self::Ssh | Self::SshKeygen => Asker::Ssh,
            Self::Git | Self::GitRemote => Asker::Git,
        }
    }
}

impl Caller {
    pub fn of_this_process() -> Self {
        getppid().map_or_else(
            || Self {
                asker: program_of(None),
                trusted: None,
            },
            Self::of,
        )
    }

    fn of(parent: Pid) -> Self {
        let id = parent.as_raw_nonzero().get();
        let told = PathBuf::from(format!("/proc/{id}"));
        let program = File::open(told.join("exe"));
        let tool = program
            .as_ref()
            .ok()
            .and_then(|program| program.metadata().ok())
            .and_then(|program| tool_of(&program, &KNOWN));

        let asker = tool.map(Tool::asker).unwrap_or_else(|| {
            if is_sudo(&told) {
                Asker::Sudo
            } else {
                program_of(Some(id))
            }
        });
        let trusted = tool
            .filter(|tool| is_begun_to_be_answered(*tool, &told))
            .filter(|tool| is_in_the_first_world() && is_left_alone(&told, *tool))
            .filter(|_| is_read_by(&told))
            .zip(began(&told))
            .map(|(tool, began)| Trusted {
                tool,
                process: Process { id, began },
                folder: fs::read_link(told.join("cwd")).ok(),
            })
            .filter(|_| getppid() == Some(parent));

        Self { asker, trusted }
    }
}

pub fn tool_of(program: &Metadata, known: &[(Tool, &str)]) -> Option<Tool> {
    if !is_of_the_system(program) {
        return None;
    }

    known
        .iter()
        .find(|(_, path)| {
            fs::metadata(path)
                .is_ok_and(|there| (there.dev(), there.ino()) == (program.dev(), program.ino()))
        })
        .map(|(tool, _)| *tool)
}

fn is_begun_to_be_answered(tool: Tool, told: &Path) -> bool {
    fs::read(told.join("cmdline")).is_ok_and(|words| {
        let words: Vec<&[u8]> = words.split(|byte| *byte == 0).collect();

        tool.may_be_answered_from_memory(&words)
    })
}

fn is_of_the_system(file: &Metadata) -> bool {
    file.is_file() && file.uid() == 0 && file.mode() & 0o022 == 0
}

fn is_in_the_first_world() -> bool {
    fs::read_to_string("/proc/self/uid_map")
        .is_ok_and(|map| map.split_whitespace().eq(["0", "0", "4294967295"]))
}

fn is_left_alone(told: &Path, tool: Tool) -> bool {
    let is_watched = fs::read_to_string(told.join("status"))
        .map_or(true, |status| value_in(&status, "TracerPid:") != Some("0"));
    let runs_only_what_is_of_the_system = fs::read_to_string(told.join("maps")).is_ok_and(|maps| {
        maps.lines()
            .filter_map(run_from)
            .all(|path| fs::metadata(path).is_ok_and(|file| is_of_the_system(&file)))
    });
    let tells_what_is_sent = tool == Tool::GitRemote
        && fs::read(told.join("environ")).map_or(true, |said| {
            said.split(|byte| *byte == 0)
                .any(|one| one.starts_with(b"GIT_TRACE_REDACT="))
        });

    !is_watched && runs_only_what_is_of_the_system && !tells_what_is_sent
}

fn run_from(mapping: &str) -> Option<&str> {
    let mut words = mapping.split_whitespace();

    words.nth(1).filter(|may| may.contains('x'))?;

    let from = mapping.find('/')?;

    Some(&mapping[from..])
}

fn is_read_by(told: &Path) -> bool {
    let Ok(pipe) = fs::read_link("/proc/self/fd/1") else {
        return false;
    };
    let Ok(open) = fs::read_dir(told.join("fd")) else {
        return false;
    };
    let is_a_pipe_without_a_name = pipe.to_string_lossy().starts_with("pipe:[");
    let is_for_reading = |number: &std::ffi::OsStr| {
        fs::read_to_string(told.join("fdinfo").join(number)).is_ok_and(|about| {
            value_in(&about, "flags:")
                .and_then(|flags| u32::from_str_radix(flags, 8).ok())
                .is_some_and(|flags| flags & 0o3 == 0)
        })
    };

    is_a_pipe_without_a_name
        && open.flatten().any(|held| {
            fs::read_link(held.path()).is_ok_and(|to| to == pipe)
                && is_for_reading(&held.file_name())
        })
}

fn value_in<'a>(told: &'a str, name: &str) -> Option<&'a str> {
    told.lines()
        .find_map(|line| line.strip_prefix(name))
        .map(str::trim)
}

fn began(told: &Path) -> Option<u64> {
    let stat = fs::read_to_string(told.join("stat")).ok()?;
    let (_, after_the_name) = stat.rsplit_once(')')?;

    after_the_name.split_whitespace().nth(19)?.parse().ok()
}

fn is_sudo(told: &Path) -> bool {
    let runs_as_root = fs::read_to_string(told.join("status")).is_ok_and(|status| {
        value_in(&status, "Uid:").and_then(|users| users.split_whitespace().nth(1)) == Some("0")
    });
    let is_named_so = fs::read_to_string(told.join("comm"))
        .is_ok_and(|name| matches!(name.trim_end(), "sudo" | "sudo-rs"));

    runs_as_root && is_named_so
}

fn program_of(id: Option<i32>) -> Asker {
    const MOST_OF_A_NAME: usize = 40;
    const MOST_OF_A_PATH: usize = 120;
    const UNKNOWN: &str = "?";

    let path = id
        .and_then(|id| vde_kin::of_a_process(id.cast_unsigned()))
        .unwrap_or_default();
    let name = path
        .rsplit(['/', ':'])
        .next()
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            let told = fs::read_to_string(format!("/proc/{}/comm", id?)).ok()?;

            Some(told.trim_end().to_owned())
        })
        .unwrap_or_else(|| UNKNOWN.to_owned());

    Asker::Program {
        name: plain(&name, MOST_OF_A_NAME),
        path: plain(
            path.strip_prefix("script:").unwrap_or(&path),
            MOST_OF_A_PATH,
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, os::unix::fs::symlink, process};

    use super::{Tool, run_from, tool_of};

    #[test]
    fn only_the_very_file_of_a_system_program_is_that_program() {
        let folder = env::temp_dir().join(format!("vde-askpass-tools-{}", process::id()));
        let copy = folder.join("bash");
        let link = folder.join("ssh");

        fs::create_dir_all(&folder).unwrap();
        fs::copy("/usr/bin/bash", &copy).unwrap();

        let _ = fs::remove_file(&link);

        symlink("/usr/bin/bash", &link).unwrap();

        let known = [
            (Tool::Ssh, "/usr/bin/bash"),
            (Tool::Git, copy.to_str().unwrap()),
        ];
        let of = |path: &std::path::Path| tool_of(&fs::metadata(path).unwrap(), &known);

        assert_eq!(of("/usr/bin/bash".as_ref()), Some(Tool::Ssh));
        assert_eq!(of(&link), Some(Tool::Ssh));
        assert_eq!(of(&copy), None);
        assert_eq!(of("/usr/bin/git".as_ref()), None);

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_ssh_and_the_part_of_git_that_talks_to_servers_are_answered_from_memory() {
        let answered = [Tool::Ssh, Tool::SshKeygen, Tool::Git, Tool::GitRemote]
            .map(|tool| tool.may_be_answered_from_memory(&[b"tool", b"key"]));

        assert_eq!(answered, [true, false, false, true]);
    }

    #[test]
    fn ssh_keygen_is_answered_from_memory_while_it_signs_and_never_to_change_or_show_a_key() {
        let is_answered = |line: &str| {
            let words: Vec<&[u8]> = line.split(' ').map(str::as_bytes).collect();

            Tool::SshKeygen.may_be_answered_from_memory(&words)
        };

        assert!(is_answered(
            "ssh-keygen -Y sign -n git -f /home/ada/.ssh/id /tmp/buffer"
        ));
        assert!(is_answered("ssh-keygen -Y sign -n git -f id -U -q buffer"));

        for other in [
            "ssh-keygen",
            "ssh-keygen -p -N new -f id",
            "ssh-keygen -y -f id",
            "ssh-keygen -p -N new -f id -C -Y sign",
            "ssh-keygen -Y verify -f id",
            "ssh-keygen -Y sign -f id -p -N new",
            "-Y sign",
        ] {
            assert!(!is_answered(other), "{other}");
        }
    }

    #[test]
    fn what_is_run_is_found_among_what_a_process_has_mapped() {
        let run = "7f00-7f10 r-xp 00001000 103:02 42    /usr/lib/a library.so (deleted)";
        let read = "7f00-7f10 r--p 00000000 103:02 42    /usr/lib/locale/locale-archive";
        let made = "7ffc-7ffd r-xp 00000000 00:00 0      [vdso]";

        assert_eq!(run_from(run), Some("/usr/lib/a library.so (deleted)"));
        assert_eq!(run_from(read), None);
        assert_eq!(run_from(made), None);
    }
}
