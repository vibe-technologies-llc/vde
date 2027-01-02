use std::{
    env, fs,
    io::{self, BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::{self, Child, ChildStdout, Command, Stdio},
    sync::mpsc::{Receiver, channel},
    thread,
    time::{Duration, Instant},
};

use xtask::{Error, Result, Tool};

use crate::{
    headset::{self, Extent},
    icon_theme::lay_the_icons,
    run::lay_the_pointers,
    trying,
};

const FILES_SOCKET: &str = "files.sock";
pub const KEYS_SOCKET: &str = "keys.sock";
pub const SCREEN_SOCKET: &str = "screen.sock";
pub const SECOND_SCREEN_SOCKET: &str = "headset.sock";
const PATIENCE: Duration = Duration::from_secs(90);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Window { has_a_program: bool },
    Login,
    Test,
    Try,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum News<'a> {
    Press(&'static [&'static str]),
    Headset(Extent),
    Failed(&'a str),
    Done,
    Else,
}

impl Purpose {
    const fn screen(self) -> (u16, u16) {
        match self {
            Self::Try => trying::SCREEN,
            _ => (1280, 800),
        }
    }
}

impl<'a> News<'a> {
    fn of(line: &'a str) -> Self {
        let Some(said) = line.trim_end().strip_prefix("vm: ") else {
            return Self::Else;
        };

        match said.split_once(' ') {
            Some(("press", "console")) => Self::Press(&[
                r#"{"execute":"send-key","arguments":{"keys":[{"type":"qcode","data":"ctrl"},{"type":"qcode","data":"alt"},{"type":"qcode","data":"f2"}]}}"#,
            ]),
            Some(("press", "leave")) => Self::Press(&[
                r#"{"execute":"send-key","arguments":{"keys":[{"type":"qcode","data":"ctrl"},{"type":"qcode","data":"alt"},{"type":"qcode","data":"backspace"}]}}"#,
            ]),
            Some(("press", "lock")) => Self::Press(&[
                r#"{"execute":"send-key","arguments":{"keys":[{"type":"qcode","data":"meta_l"},{"type":"qcode","data":"l"}]}}"#,
            ]),
            Some(("press", "enter")) => Self::Press(&[
                r#"{"execute":"send-key","arguments":{"keys":[{"type":"qcode","data":"ret"}]}}"#,
            ]),
            Some(("press", "letter")) => Self::Press(&[
                r#"{"execute":"send-key","arguments":{"keys":[{"type":"qcode","data":"a"}]}}"#,
            ]),
            Some(("press", "switch")) => Self::Press(&[
                r#"{"execute":"send-key","arguments":{"keys":[{"type":"qcode","data":"alt"},{"type":"qcode","data":"tab"}]}}"#,
            ]),
            Some(("press", "mouse")) => Self::Press(&[
                r#"{"execute":"input-send-event","arguments":{"events":[{"type":"abs","data":{"axis":"x","value":16384}},{"type":"abs","data":{"axis":"y","value":16384}}]}}"#,
                r#"{"execute":"input-send-event","arguments":{"events":[{"type":"btn","data":{"button":"left","down":true}}]}}"#,
                r#"{"execute":"input-send-event","arguments":{"events":[{"type":"btn","data":{"button":"left","down":false}}]}}"#,
            ]),
            Some(("plug", "headset")) => Self::Headset(headset::PLUGGED_IN),
            Some(("unplug", "headset")) => Self::Headset(headset::UNPLUGGED),
            Some(("FAILED", check)) => Self::Failed(check.trim_start()),
            None if said == "done" => Self::Done,
            _ => Self::Else,
        }
    }
}

pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new() -> Result<Self> {
        let folder = env::var_os("XDG_RUNTIME_DIR")
            .map_or_else(env::temp_dir, PathBuf::from)
            .join(format!("vde-vm-{}", process::id()));

        fs::create_dir(&folder).map_err(|source| Error::Write {
            path: folder.clone(),
            source,
        })?;
        Ok(Self(folder))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub struct Running(pub Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub struct Machine {
    pub qemu: Running,
    _files: Running,
    pub folder: Folder,
    pub boot_log: PathBuf,
}

pub fn shown(program: &[String]) -> Result<()> {
    println!("== a window with VDE in it");
    println!("   Ctrl+Alt+Backspace or closing the window ends it.");
    println!("   Ctrl+Alt+F1 to F12 go to your own desktop, not to the window.");

    let noted: String = program.iter().map(|word| format!("{word}\0")).collect();
    let path = programs()?.join("vm-program");

    fs::write(&path, noted).map_err(|source| Error::Write { path, source })?;

    Machine::started(Purpose::Window {
        has_a_program: !program.is_empty(),
    })?
    .closed()
}

pub fn logged_in() -> Result<()> {
    println!("== a window with the login screen of VDE in it");
    println!("   Two people can sign in, the password of both is vde. Closing the window ends it.");

    Machine::started(Purpose::Login)?.closed()
}

pub fn tested() -> Result<()> {
    println!("== a session in a virtual machine");

    let mut machine = Machine::started(Purpose::Test)?;

    let lines = lines_of(machine.qemu.0.stdout.take());
    let until = Instant::now() + PATIENCE;

    while let Ok(line) = lines.recv_timeout(until.saturating_duration_since(Instant::now())) {
        println!("{line}");

        match News::of(&line) {
            News::Press(commands) => machine.press(commands)?,
            News::Headset(extent) => machine.has_a_headset(extent)?,

            News::Failed(check) => {
                return Err(Error::CheckFailed {
                    check: check.to_owned(),
                });
            }

            News::Done => return Ok(()),
            News::Else => {}
        }
    }

    Err(Error::MachineStopped {
        boot_log: machine.boot_log.clone(),
    })
}

impl Machine {
    pub fn started(purpose: Purpose) -> Result<Self> {
        let programs = programs()?;

        lay_the_pointers(&programs, &programs.join("share/icons"))?;
        lay_the_icons(&programs.join("share/icons"))?;

        let guest = Path::new(env!("CARGO_MANIFEST_DIR")).join("vm/guest.sh");

        for path in [&programs, &guest] {
            if path.to_string_lossy().contains(char::is_whitespace) {
                return Err(Error::Whitespace { path: path.clone() });
            }
        }

        let kernel = kernel()?;
        let boot_log = programs.join("vm-boot.log");
        let folder = Folder::new()?;
        let files = files_served(&folder.0)?;

        let task = match purpose {
            Purpose::Window {
                has_a_program: true,
            } => "program",
            Purpose::Window { .. } => "window",
            Purpose::Login => "login",
            Purpose::Test => "test",
            Purpose::Try => "try",
        };
        let (width, height) = purpose.screen();
        let has_a_second_screen = matches!(purpose, Purpose::Test | Purpose::Try);
        let settings = settings().filter(|_| matches!(purpose, Purpose::Window { .. }));
        let mut qemu = Command::new("qemu-system-x86_64");

        qemu.current_dir(&folder.0)
            .args(["-enable-kvm", "-cpu", "host", "-smp", "4", "-m", "4G"])
            .args(["-object", "memory-backend-memfd,id=memory,size=4G,share=on"])
            .args(["-machine", "q35,memory-backend=memory"])
            .arg("-kernel")
            .arg(kernel)
            .arg("-append")
            .arg(format!(
                "console=ttyS0 quiet panic=-1 rootfstype=virtiofs root=root ro init={} \
                 vde.programs={} vde.task={task}{}",
                guest.display(),
                programs.display(),
                settings.map_or_else(String::new, |path| format!(
                    " vde.settings={}",
                    path.display()
                ))
            ))
            .args(["-chardev", &format!("socket,id=files,path={FILES_SOCKET}")])
            .args(["-device", "vhost-user-fs-pci,chardev=files,tag=root"])
            .args(["-vga", "none", "-nic", "none", "-monitor", "none"])
            .arg("-device")
            .arg(format!(
                "virtio-gpu-gl-pci,id=gpu,blob=on,hostmem=4G,drm_native_context=on,\
                 xres={width},yres={height},max_outputs={}",
                if has_a_second_screen { 2 } else { 1 }
            ))
            .args(["-device", "virtio-keyboard-pci"])
            .args(["-device", "virtio-tablet-pci"])
            .arg("-serial")
            .arg(format!("file:{}", boot_log.display()))
            .args(["-serial", "stdio", "-no-reboot"])
            .stdin(Stdio::null());

        match purpose {
            Purpose::Window { .. } | Purpose::Login => {
                qemu.args(["-display", "sdl,gl=on"]).args(["-name", "VDE"]);
            }

            Purpose::Test | Purpose::Try => {
                qemu.args(["-display", "egl-headless"])
                    .args([
                        "-vnc",
                        &format!("unix:{SECOND_SCREEN_SOCKET},display=gpu,head=1"),
                    ])
                    .args(["-qmp", &format!("unix:{KEYS_SOCKET},server=on,wait=off")])
                    .stdout(Stdio::piped());

                if purpose == Purpose::Try {
                    qemu.args(["-vnc", &format!("unix:{SCREEN_SOCKET},display=gpu,head=0")])
                        .stdin(Stdio::piped());
                }
            }
        }

        Ok(Self {
            qemu: spawned(qemu, "qemu-system-x86_64", Tool::Qemu)?,
            _files: files,
            folder,
            boot_log,
        })
    }

    fn closed(mut self) -> Result<()> {
        let status = self.qemu.0.wait().map_err(|source| Error::Spawn {
            program: "qemu-system-x86_64",
            source,
        })?;

        if status.success() {
            Ok(())
        } else {
            Err(Error::StepFailed {
                step: "virtual machine",
                code: status.code(),
            })
        }
    }

    fn has_a_headset(&self, extent: Extent) -> Result<()> {
        headset::turns_into(&self.folder.0.join(SECOND_SCREEN_SOCKET), extent)
            .map_err(|source| Error::Headset { source })
    }

    fn press(&self, commands: &[&str]) -> Result<()> {
        const HELLO: &str = r#"{"execute":"qmp_capabilities"}"#;

        let pressed = || {
            let mut keys = UnixStream::connect(self.folder.0.join(KEYS_SOCKET))?;

            let mut answers = BufReader::new(keys.try_clone()?).lines();

            answers.next().transpose()?;

            for command in [HELLO].iter().chain(commands) {
                writeln!(keys, "{command}")?;
                answers.next().transpose()?;
            }

            Ok(())
        };

        pressed().map_err(|source| Error::Keys { source })
    }
}

pub fn settings() -> Option<PathBuf> {
    let folder = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(env::var_os("HOME")?).join(".config")))?;
    let path = folder.join("vde/settings.toml");

    (path.is_file() && !path.to_string_lossy().contains(char::is_whitespace)).then_some(path)
}

pub fn programs() -> Result<PathBuf> {
    env::current_exe()
        .ok()
        .and_then(|program| program.parent().map(Path::to_path_buf))
        .ok_or(Error::NoPrograms)
}

pub fn files_served(folder: &Path) -> Result<Running> {
    const PLACES: [&str; 2] = ["/usr/lib/virtiofsd", "/usr/libexec/virtiofsd"];
    const PATIENCE: Duration = Duration::from_secs(5);

    let program = PLACES
        .into_iter()
        .find(|place| Path::new(place).is_file())
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("PATH").and_then(|paths| {
                env::split_paths(&paths)
                    .map(|dir| dir.join("virtiofsd"))
                    .find(|candidate| candidate.is_file())
            })
        })
        .ok_or(Error::ToolMissing {
            tool: Tool::Virtiofsd,
        })?;
    let mut server = Command::new(&program);

    server
        .current_dir(folder)
        .args(["--socket-path", FILES_SOCKET, "--shared-dir", "/"])
        .args(["--readonly", "--sandbox", "none"])
        .args(["--inode-file-handles=never", "--log-level", "error"])
        .stdin(Stdio::null());

    let serving = spawned(server, "virtiofsd", Tool::Virtiofsd)?;
    let until = Instant::now() + PATIENCE;

    while !folder.join(FILES_SOCKET).exists() {
        if Instant::now() > until {
            return Err(Error::Spawn {
                program: "virtiofsd",
                source: io::ErrorKind::TimedOut.into(),
            });
        }

        thread::sleep(Duration::from_millis(10));
    }

    Ok(serving)
}

pub fn spawned(mut command: Command, program: &'static str, tool: Tool) -> Result<Running> {
    match command.spawn() {
        Ok(child) => Ok(Running(child)),
        Err(source) if source.kind() == io::ErrorKind::NotFound => Err(Error::ToolMissing { tool }),
        Err(source) => Err(Error::Spawn { program, source }),
    }
}

pub fn kernel() -> Result<PathBuf> {
    const RELEASE: &str = "/proc/sys/kernel/osrelease";
    const MODULES: &str = "/usr/lib/modules";

    if let Some(custom) = env::var_os("VDE_VM_KERNEL") {
        let kernel = PathBuf::from(custom);

        return if kernel.is_file() {
            Ok(kernel)
        } else {
            Err(Error::NoKernel { path: kernel })
        };
    }

    let release = xtask::source::read(Path::new(RELEASE))?;
    let kernel = Path::new(MODULES).join(release.trim()).join("vmlinuz");

    if kernel.is_file() {
        Ok(kernel)
    } else {
        Err(Error::NoKernel { path: kernel })
    }
}

pub fn lines_of(output: Option<ChildStdout>) -> Receiver<String> {
    let (sender, lines) = channel();

    if let Some(output) = output {
        thread::spawn(move || {
            for line in BufReader::new(output)
                .split(b'\n')
                .map_while(io::Result::ok)
            {
                let line = String::from_utf8_lossy(&line).trim_end().to_owned();

                if sender.send(line).is_err() {
                    return;
                }
            }
        });
    }

    lines
}

#[cfg(test)]
mod tests {
    use super::News;
    use crate::headset;

    #[test]
    fn what_the_machine_says_is_told_from_what_runs_in_it() {
        assert_eq!(News::of("vm: done\r"), News::Done);
        assert_eq!(
            News::of("vm: FAILED  the screen is lit"),
            News::Failed("the screen is lit")
        );
        assert_eq!(News::of("vm: ok      the screen is lit"), News::Else);
        assert_eq!(News::of("done"), News::Else);

        let is_pressed = |line, key| matches!(News::of(line), News::Press(commands) if commands[0].contains(key));

        assert!(is_pressed("vm: press console", "f2"));
        assert!(is_pressed("vm: press leave", "backspace"));
        assert!(is_pressed("vm: press switch", "tab"));
        assert!(is_pressed("vm: press mouse", "abs"));
        assert_eq!(News::of("vm: press nothing"), News::Else);
        assert_eq!(
            News::of("vm: plug headset"),
            News::Headset(headset::PLUGGED_IN)
        );
        assert_eq!(
            News::of("vm: unplug headset"),
            News::Headset(headset::UNPLUGGED)
        );
    }
}
