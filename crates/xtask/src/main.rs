mod drives;
mod emoji;
mod headset;
mod icon_theme;
mod keys;
mod nested;
mod nfs;
mod pack;
mod phones;
mod run;
mod task;
mod traffic;
mod trying;
mod tunnel_apps;
mod vm;

use std::{env, error::Error as _, process::ExitCode};

use xtask::Result;

use crate::task::{Asked, Task};

fn main() -> ExitCode {
    match done() {
        Ok(()) => ExitCode::SUCCESS,

        Err(error) => {
            eprintln!("xtask: {error}");

            let mut cause = error.source();

            while let Some(below) = cause {
                eprintln!("  because {below}");
                cause = below.source();
            }

            ExitCode::FAILURE
        }
    }
}

fn done() -> Result<()> {
    let Asked { task, program } = task::parsed(env::args().skip(1))?;

    if task == Task::Help {
        print!("{}", task::USAGE);
        return Ok(());
    }

    run::all(task.steps())?;

    match task {
        Task::Nested => nested::shown(&program),
        Task::Vm => vm::shown(&program),
        Task::VmLogin => vm::logged_in(),

        Task::VmTest => {
            run::lay_the_tests_of_the_planes(&vm::programs()?).and_then(|()| vm::tested())
        }

        Task::VmTry => trying::tried(&program),
        Task::DrivesTest => drives::tested(),
        Task::TrafficTest => traffic::tested(),
        Task::TunnelAppsTest => tunnel_apps::tested(),
        Task::NfsTest => nfs::tested(),
        Task::KeysTest => keys::tested(),
        Task::Pack => pack::packed(program.first().map(String::as_str)),
        Task::PhonesAndroid => phones::built_for_android(),
        Task::PhonesAndroidApp => phones::built_android_app(),
        Task::PhonesIos => phones::built_for_iphones(),
        Task::Emoji => emoji::made(program.first().map(String::as_str)),
        _ => Ok(()),
    }
}
