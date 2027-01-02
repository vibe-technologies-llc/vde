use std::{
    fs::File,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use xtask::{Error, Result, Tool};

use crate::vm::{Folder, files_served, kernel, lines_of, programs, spawned};

const MEBIBYTE: u64 = 1 << 20;

pub struct Trial {
    pub guest: &'static str,
    pub log: &'static str,
    pub words: String,
}

impl Trial {
    pub fn is_passed(
        &self,
        folder: &Folder,
        adds: impl FnOnce(&mut Command) -> Result<()>,
    ) -> Result<()> {
        const PATIENCE: Duration = Duration::from_secs(240);

        let _files = files_served(&folder.0)?;
        let boot_log = programs()?.join(self.log);
        let guest = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("vm")
            .join(self.guest);

        let mut machine = Command::new("qemu-system-x86_64");

        machine
            .current_dir(&folder.0)
            .args(["-enable-kvm", "-cpu", "host", "-smp", "4", "-m", "3G"])
            .args(["-object", "memory-backend-memfd,id=memory,size=3G,share=on"])
            .args(["-machine", "q35,memory-backend=memory"])
            .arg("-kernel")
            .arg(kernel()?)
            .arg("-append")
            .arg(format!(
                "console=ttyS0 quiet panic=-1 rootfstype=virtiofs root=root ro init={} {}",
                guest.display(),
                self.words
            ))
            .args(["-chardev", "socket,id=files,path=files.sock"])
            .args(["-device", "vhost-user-fs-pci,chardev=files,tag=root"])
            .args(["-vga", "none", "-nic", "none", "-monitor", "none"])
            .args(["-display", "none", "-device", "qemu-xhci"]);

        adds(&mut machine)?;

        machine
            .arg("-serial")
            .arg(format!("file:{}", boot_log.display()))
            .args(["-serial", "stdio", "-no-reboot"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped());

        let mut machine = spawned(machine, "qemu-system-x86_64", Tool::Qemu)?;

        let lines = lines_of(machine.0.stdout.take());
        let until = Instant::now() + PATIENCE;

        while let Ok(line) = lines.recv_timeout(until.saturating_duration_since(Instant::now())) {
            let line = line.trim_end();

            if line == "vm: done" {
                return Ok(());
            }

            if let Some(check) = line.strip_prefix("vm: FAILED ") {
                return Err(Error::CheckFailed {
                    check: check.to_owned(),
                });
            }

            println!("{line}");
        }

        Err(Error::MachineStopped { boot_log })
    }
}

pub fn tested() -> Result<()> {
    println!("== the tests of vde-drives and of what vde-keeping keeps on drives");

    let tests = tests_of("vde-drives", "throwaway-drives")?;
    let keeping = built("vde-keeping", &["--test", "on_drives"])?;

    println!("== a virtual machine with drives that are made up");

    let folder = Folder::new()?;
    let trial = Trial {
        guest: "drives.sh",
        log: "vm-drives-boot.log",
        words: format!(
            "vde.throwaway-drives vde.tests={} vde.keeping={}",
            tests.display(),
            keeping.display()
        ),
    };

    trial.is_passed(&folder, |machine| {
        for (name, size, device) in [
            ("a", 700, "ide-hd,bus=ide.0"),
            ("b", 700, "ide-hd,bus=ide.1"),
            ("c", 700, "ide-hd,bus=ide.2"),
            ("d", 128, "ide-hd,bus=ide.3"),
            ("e", 128, "usb-storage,removable=on"),
            ("f", 700, "nvme,serial=made-up"),
            ("g", 700, "ide-hd,bus=ide.4"),
            ("h", 700, "ide-hd,bus=ide.5"),
            ("i", 128, "nvme,serial=made-up-too"),
        ] {
            let path = folder.0.join(name);

            File::create(&path)
                .and_then(|drive| drive.set_len(size * MEBIBYTE))
                .map_err(|source| Error::Write { path, source })?;
            machine
                .args([
                    "-drive",
                    &format!("file={name},if=none,id={name},format=raw,cache=unsafe"),
                ])
                .args(["-device", &format!("{device},drive={name}")]);
        }

        Ok(())
    })
}

pub fn tests_of(package: &'static str, feature: &str) -> Result<PathBuf> {
    built(package, &["--lib", "--features", feature])
}

pub fn built(package: &'static str, tests: &[&str]) -> Result<PathBuf> {
    let built = Command::new("cargo")
        .args(["test", "-p", package, "--no-run"])
        .args(tests)
        .output()
        .map_err(|source| Error::Spawn {
            program: "cargo",
            source,
        })?;
    let said = String::from_utf8_lossy(&built.stderr);

    if !built.status.success() {
        eprint!("{said}");
        return Err(Error::StepFailed {
            step: package,
            code: built.status.code(),
        });
    }

    let path = said
        .lines()
        .find_map(|line| {
            line.trim()
                .strip_prefix("Executable ")?
                .strip_suffix(')')?
                .rsplit_once('(')
        })
        .map(|(_, path)| path)
        .ok_or(Error::NoTests { package })?;

    std::path::absolute(path).map_err(|source| Error::Read {
        path: PathBuf::from(path),
        source,
    })
}
