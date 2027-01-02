use xtask::{Error, Result, Tool};

pub const USAGE: &str = "\
cargo xtask <task>

  check   format check, advisories, clippy and tests: the gate before a push
  fmt     format the workspace, and the one of the phones
  audit   look both lock files up in the advisory database
  lint    clippy over every target, warnings refused
  test    every test, through nextest
  phones  format check, clippy and tests of `phones/`, which is a workspace of its own
  phones-android the library of the apps for Android with its Kotlin, laid in
          `phones/target/android`; needs the NDK in the SDK that `ANDROID_HOME` names
  phones-android-app builds the Android app APK and runs its unit tests and lint
  phones-ios the same for iPhones with its Swift, laid in `phones/target/ios`; needs a Mac
  nested  VDE in a window of the desktop you are in, with a home of its own and nothing of
          this machine but its GPU; `cargo xtask nested kwrite` opens a program in it.
          Before the program: `--size 1920x1080`, `--screens 2`, `--stretches` for a
          window whose size can be changed, `--at-home` for your own home folder
  vm      VDE in a window, in a virtual machine with this machine's GPU;
          `cargo xtask vm kwrite` opens a program in it
  vm-login the same from the login screen on, where the password is `vde`
  vm-test a session in a virtual machine, its parts killed and its console switched
  vm-try  a scenario done by made-up hands in a virtual machine nobody sees, with pictures of
          its screen: `cargo xtask vm-try <file> [folder for the pictures]`, or `-` to have
          each line done as it is typed. A line is one of `open vde-files /etc`,
          `ask pgrep vde-files`, `tap alt+tab 2`, `hold alt`, `release alt`, `type hello`,
          `move 960 540 300` (the last in ms), `press left`, `lift left`, `click right`,
          `wheel down 3`, `wait 500`, `picture name`, `film name 12`, `plug 1280x720`, `unplug`
  drives-test what `vde-drives` and `vde-keeping` do to drives, done to made-up ones in a virtual
          machine
  traffic-test what `vde-traffic` counts, over a made-up network in a virtual machine
  tunnel-apps-test per-app WireGuard steering and zero-gap eBPF updates in a virtual machine
  nfs-test what `vde-helper` mounts over NFS, against a loopback server in a virtual machine
  keys-test a security key made of software signs in and answers polkit in a virtual machine
  pack    every program built for good and put where a system wants it, below
          `target/pack` or the folder named after it
  emoji   the names of emoji and symbols made anew from the files of Unicode and CLDR in the
          folder named after it
  help    this list
";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    Check,
    Format,
    Audit,
    Lint,
    Test,
    Phones,
    PhonesAndroid,
    PhonesAndroidApp,
    PhonesIos,
    Nested,
    Vm,
    VmLogin,
    VmTest,
    VmTry,
    DrivesTest,
    TrafficTest,
    TunnelAppsTest,
    NfsTest,
    KeysTest,
    Pack,
    Emoji,
    Help,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub task: Task,
    pub program: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    pub name: &'static str,
    pub program: &'static str,
    pub args: &'static [&'static str],
    pub needs: Option<Tool>,
}

const FORMAT: Step = Step {
    name: "format",
    program: "rust-formatter",
    args: &[],
    needs: Some(Tool::Formatter),
};
const FORMAT_CHECK: Step = Step {
    name: "format check",
    args: &["--check"],
    ..FORMAT
};
const AUDIT: Step = Step {
    name: "advisories",
    program: "cargo",
    args: &["audit"],
    needs: Some(Tool::Audit),
};
const PHONES_FORMAT: Step = Step {
    name: "format of the phones",
    args: &["phones"],
    ..FORMAT
};
const PHONES_FORMAT_CHECK: Step = Step {
    name: "format check of the phones",
    args: &["--check", "phones"],
    ..FORMAT
};
const PHONES_AUDIT: Step = Step {
    name: "advisories of the phones",
    args: &["audit", "--file", "phones/Cargo.lock"],
    ..AUDIT
};
const PHONES_LINT: Step = Step {
    name: "clippy of the phones",
    program: "cargo",
    args: &[
        "clippy",
        "--manifest-path",
        "phones/Cargo.toml",
        "--workspace",
        "--all-targets",
        "--locked",
        "--",
        "-D",
        "warnings",
    ],
    needs: None,
};
const PHONES_TEST: Step = Step {
    name: "tests of the phones",
    program: "cargo",
    args: &[
        "nextest",
        "run",
        "--manifest-path",
        "phones/Cargo.toml",
        "--workspace",
        "--locked",
    ],
    needs: Some(Tool::Nextest),
};
const LINT: Step = Step {
    name: "clippy",
    program: "cargo",
    args: &[
        "clippy",
        "--workspace",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ],
    needs: None,
};
const LINT_FOR_A_WINDOW: Step = Step {
    name: "clippy for a window",
    program: "cargo",
    args: &[
        "clippy",
        "-p",
        "vde-compositor",
        "--all-targets",
        "--features",
        "nested",
        "--",
        "-D",
        "warnings",
    ],
    needs: None,
};
const TEST: Step = Step {
    name: "tests",
    program: "cargo",
    args: &["nextest", "run", "--workspace"],
    needs: Some(Tool::Nextest),
};
const BUILD_FOR_A_WINDOW: Step = Step {
    name: "build for a window",
    program: "cargo",
    args: &["build", "-p", "vde-compositor", "--features", "nested"],
    needs: None,
};
pub const BUILD: Step = Step {
    name: "build",
    program: "cargo",
    args: &["build", "--workspace", "--bins", "--examples"],
    needs: None,
};
const BUILD_THE_HELPER: Step = Step {
    name: "build the helper",
    program: "cargo",
    args: &["build", "-p", "vde-helper"],
    needs: None,
};
const RELEASE: Step = Step {
    name: "release",
    program: "cargo",
    args: &["build", "--workspace", "--bins", "--release", "--locked"],
    needs: None,
};

impl Task {
    const fn takes(self) -> usize {
        match self {
            Self::Nested | Self::Vm => usize::MAX,
            Self::Pack | Self::Emoji => 1,
            Self::VmTry => 2,
            _ => 0,
        }
    }

    pub const fn steps(self) -> &'static [Step] {
        match self {
            Self::Check => &[
                FORMAT_CHECK,
                PHONES_FORMAT_CHECK,
                AUDIT,
                PHONES_AUDIT,
                PHONES_LINT,
                PHONES_TEST,
                LINT,
                LINT_FOR_A_WINDOW,
                TEST,
            ],
            Self::Format => &[FORMAT, PHONES_FORMAT],
            Self::Audit => &[AUDIT, PHONES_AUDIT],
            Self::Phones => &[PHONES_FORMAT_CHECK, PHONES_LINT, PHONES_TEST],
            Self::Lint => &[LINT, LINT_FOR_A_WINDOW],
            Self::Test => &[TEST],
            Self::Nested => &[BUILD_FOR_A_WINDOW],
            Self::Vm | Self::VmLogin | Self::VmTest | Self::VmTry | Self::KeysTest => &[BUILD],
            Self::TrafficTest | Self::TunnelAppsTest | Self::NfsTest => &[BUILD_THE_HELPER],
            Self::Pack => &[RELEASE],

            Self::DrivesTest
            | Self::PhonesAndroid
            | Self::PhonesAndroidApp
            | Self::PhonesIos
            | Self::Emoji
            | Self::Help => &[],
        }
    }
}

pub fn parsed(words: impl IntoIterator<Item = String>) -> Result<Asked> {
    let mut words = words.into_iter();

    let named = words.next().ok_or(Error::NoTask)?;

    let task = match named.as_str() {
        "check" => Task::Check,
        "fmt" => Task::Format,
        "audit" => Task::Audit,
        "lint" => Task::Lint,
        "test" => Task::Test,
        "phones" => Task::Phones,
        "phones-android" => Task::PhonesAndroid,
        "phones-android-app" => Task::PhonesAndroidApp,
        "phones-ios" => Task::PhonesIos,
        "nested" => Task::Nested,
        "vm" => Task::Vm,
        "vm-login" => Task::VmLogin,
        "vm-test" => Task::VmTest,
        "vm-try" => Task::VmTry,
        "drives-test" => Task::DrivesTest,
        "traffic-test" => Task::TrafficTest,
        "tunnel-apps-test" => Task::TunnelAppsTest,
        "nfs-test" => Task::NfsTest,
        "keys-test" => Task::KeysTest,
        "pack" => Task::Pack,
        "emoji" => Task::Emoji,
        "help" => Task::Help,
        _ => return Err(Error::UnknownTask { word: named }),
    };

    let program: Vec<String> = words.collect();

    match program.get(task.takes()) {
        Some(word) => Err(Error::WordTooMany { word: word.clone() }),
        _ => Ok(Asked { task, program }),
    }
}

#[cfg(test)]
mod tests {
    use xtask::Error;

    use super::{Task, parsed};

    fn typed(line: &str) -> xtask::Result<Task> {
        parsed(line.split_whitespace().map(str::to_owned)).map(|asked| asked.task)
    }

    #[test]
    fn only_the_virtual_machine_takes_a_program_and_only_packing_a_folder() {
        let words = ["vm", "foot", "--log-level=info"].map(str::to_owned);

        assert_eq!(parsed(words).unwrap().program, ["foot", "--log-level=info"]);
        assert_eq!(typed("pack /tmp/vde").unwrap(), Task::Pack);

        for line in ["vm-test foot", "pack one two"] {
            assert!(matches!(typed(line), Err(Error::WordTooMany { .. })));
        }
    }

    #[test]
    fn a_task_is_named_by_one_word() {
        assert_eq!(typed("check").unwrap(), Task::Check);
        assert_eq!(typed("fmt").unwrap(), Task::Format);
        assert_eq!(typed("phones-android-app").unwrap(), Task::PhonesAndroidApp);

        assert!(matches!(typed(""), Err(Error::NoTask)));
        assert!(matches!(typed("chekc"), Err(Error::UnknownTask { word }) if word == "chekc"));
        assert!(matches!(typed("lint test"), Err(Error::WordTooMany { word }) if word == "test"));
    }

    #[test]
    fn the_gate_goes_from_the_quickest_step_to_the_slowest() {
        let names: Vec<&str> = Task::Check.steps().iter().map(|step| step.name).collect();

        assert_eq!(
            names,
            [
                "format check",
                "format check of the phones",
                "advisories",
                "advisories of the phones",
                "clippy of the phones",
                "tests of the phones",
                "clippy",
                "clippy for a window",
                "tests"
            ]
        );
    }
}
