use xtask::Result;

use crate::{
    drives::{Trial, built},
    vm::{Folder, programs},
};

pub fn tested() -> Result<()> {
    println!("== the per-app WireGuard tests of vde-status");

    let tests = built("vde-status", &["--lib"])?;

    println!("== a virtual machine with a tunnel and cgroup2");

    let trial = Trial {
        guest: "tunnel-apps.sh",
        log: "vm-tunnel-apps-boot.log",
        words: format!(
            "vde.machine-of-its-own vde.tests={} vde.helper={}",
            tests.display(),
            programs()?.join("vde-helper").display()
        ),
    };

    trial.is_passed(&Folder::new()?, |_| Ok(()))
}
