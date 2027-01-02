use xtask::Result;

use crate::{
    drives::{Trial, tests_of},
    vm::{Folder, programs},
};

pub fn tested() -> Result<()> {
    println!("== the NFS mount tests of vde-work");

    let tests = tests_of("vde-work", "machine-of-its-own")?;

    println!("== a virtual machine with a loopback NFS server");

    let trial = Trial {
        of: "nfs",
        guest: "nfs.sh",
        log: "vm-nfs-boot.log",
        words: format!(
            "vde.machine-of-its-own vde.tests={} vde.helper={}",
            tests.display(),
            programs()?.join("vde-helper").display()
        ),
    };

    trial.is_passed(&Folder::new()?, |_| Ok(()))
}
