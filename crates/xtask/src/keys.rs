use std::{
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use xtask::{Error, Result, Tool};

use crate::{
    run::laid_beside,
    vm::{Folder, files_served, kernel, lines_of, programs, spawned},
};

pub fn tested() -> Result<()> {
    const PATIENCE: Duration = Duration::from_secs(300);

    println!("== a virtual machine with a security key made of software");

    let programs = programs()?;

    laid_beside(
        &programs,
        "vm-keys",
        "vde-greeter",
        &["--test", "a_key_in_a_machine"],
    )?;

    let folder = Folder::new()?;
    let _files = files_served(&folder.0)?;
    let boot_log = programs.join("vm-keys-boot.log");

    let mut machine = Command::new("qemu-system-x86_64");
    let guest = Path::new(env!("CARGO_MANIFEST_DIR")).join("vm/keys.sh");

    machine
        .current_dir(&folder.0)
        .args(["-enable-kvm", "-cpu", "host", "-smp", "4", "-m", "3G"])
        .args(["-object", "memory-backend-memfd,id=memory,size=3G,share=on"])
        .args(["-machine", "q35,memory-backend=memory"])
        .arg("-kernel")
        .arg(kernel()?)
        .arg("-append")
        .arg(format!(
            "console=ttyS0 quiet panic=-1 rootfstype=virtiofs root=root ro init={} \
             vde.task=keys vde.programs={}",
            guest.display(),
            programs.display()
        ))
        .args(["-chardev", "socket,id=files,path=files.sock"])
        .args(["-device", "vhost-user-fs-pci,chardev=files,tag=root"])
        .args(["-vga", "none", "-device", "virtio-gpu-pci"])
        .args(["-nic", "none", "-monitor", "none", "-display", "none"])
        .arg("-serial")
        .arg(format!("file:{}", boot_log.display()))
        .args(["-serial", "stdio", "-no-reboot"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped());

    let mut machine = spawned(machine, "qemu-system-x86_64", Tool::Qemu)?;

    let lines = lines_of(machine.0.stdout.take());
    let until = Instant::now() + PATIENCE;
    let mut failed = None;

    while let Ok(line) = lines.recv_timeout(until.saturating_duration_since(Instant::now())) {
        let line = line.trim_end();

        if line == "vm: done" {
            return Ok(());
        }

        if let Some(check) = line.strip_prefix("vm: FAILED  ") {
            failed = Some(check.to_owned());
        }

        println!("{line}");
    }

    Err(failed.map_or(Error::MachineStopped { boot_log }, |check| {
        Error::CheckFailed { check }
    }))
}
