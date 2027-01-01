use xtask::Result;

use crate::{
    drives::{Trial, tests_of},
    vm::{Folder, programs},
};

pub fn tested() -> Result<()> {
    println!("== the tests of vde-traffic");

    let tests = tests_of("vde-traffic", "machine-of-its-own")?;

    println!("== a virtual machine with a network that is made up");

    let trial = Trial {
        of: "traffic",
        guest: "traffic.sh",
        log: "vm-traffic-boot.log",
        words: format!(
            "vde.machine-of-its-own vde.tests={} vde.helper={}",
            tests.display(),
            programs()?.join("vde-helper").display()
        ),
    };

    trial.is_passed(&Folder::new()?, |_| Ok(()))
}
