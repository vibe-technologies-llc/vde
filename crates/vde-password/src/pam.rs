use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{
    error::{Error, Result},
    written,
};

const POLKIT: &str = "polkit-1";
const FINGER: &str = "pam_fprintd.so";
const NOTHING_IS_TYPED_FOR: [&str; 4] = [
    FINGER,
    "pam_fprintd_grosshack.so",
    "pam_u2f.so",
    "pam_howdy.so",
];
const RUNS_A_PROGRAM: &str = "pam_exec.so";
const OURS: &str = "#%PAM-1.0\n# Written by VDE: ";
const ASKS_A_KEY: &str = "answers-polkit asks";
const CHECKS_A_KEY: &str = "answers-polkit checks";
const SET_BY_HAND: &str = "etc/pam.d";
const SHIPPED: [&str; 2] = ["usr/lib/pam.d", "usr/etc/pam.d"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FingerForPolkit {
    Off,
    OnByVde,
    OnByTheSystem,
    SetByTheAdministrator,
    NotOffered,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyForPolkit {
    Off,
    OnByVde,
    SetByTheAdministrator,
    NotOffered,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Wanted {
    finger: bool,
    key_by: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct Pam {
    root: PathBuf,
}

impl Pam {
    pub fn of_the_system() -> Self {
        Self::below(PathBuf::from("/"))
    }

    pub const fn below(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn polkit_waits_for_a_touch(&self) -> bool {
        self.asks_in_auth(POLKIT, &NOTHING_IS_TYPED_FOR)
            || self.key_for_polkit() == KeyForPolkit::OnByVde
    }

    pub fn key_for_polkit(&self) -> KeyForPolkit {
        match self.ours() {
            Some(Wanted {
                key_by: Some(_), ..
            }) => KeyForPolkit::OnByVde,

            Some(_) => KeyForPolkit::Off,
            None if self.is_set_by_hand() => KeyForPolkit::SetByTheAdministrator,

            None if self.has_the_module(RUNS_A_PROGRAM) && self.shipped().is_some() => {
                KeyForPolkit::Off
            }

            None => KeyForPolkit::NotOffered,
        }
    }

    pub fn lets_a_key_answer_polkit(&self, by: Option<&Path>) -> Result<()> {
        match (self.key_for_polkit(), by) {
            (KeyForPolkit::SetByTheAdministrator, Some(_)) => Err(Error::PamSetByTheAdministrator),
            (KeyForPolkit::NotOffered, Some(_)) => Err(Error::NoKeyForPam),

            (KeyForPolkit::OnByVde | KeyForPolkit::Off, Some(by)) => self.keeps(&Wanted {
                key_by: Some(by.to_path_buf()),
                ..self.ours().unwrap_or_default()
            }),

            (KeyForPolkit::OnByVde, None) => self.keeps(&Wanted {
                key_by: None,
                ..self.ours().unwrap_or_default()
            }),

            (_, None) => Ok(()),
        }
    }

    fn ours(&self) -> Option<Wanted> {
        let said = fs::read_to_string(self.by_hand())
            .ok()
            .filter(|said| said.starts_with(OURS))?;

        Some(Wanted {
            finger: said.lines().any(|line| line.ends_with(FINGER)),
            key_by: said
                .lines()
                .find_map(|line| line.strip_suffix(CHECKS_A_KEY))
                .and_then(|line| line.split_whitespace().last())
                .map(PathBuf::from),
        })
    }

    fn is_set_by_hand(&self) -> bool {
        !matches!(
            fs::read_to_string(self.by_hand()),
            Err(error) if error.kind() == io::ErrorKind::NotFound
        )
    }

    fn keeps(&self, wanted: &Wanted) -> Result<()> {
        let not_kept = |source| Error::PamNotKept { source };

        if *wanted == Wanted::default() {
            return match fs::remove_file(self.by_hand()) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(not_kept(error)),
                _ => Ok(()),
            };
        }

        let shipped = self.shipped().ok_or(Error::NoFingerForPam)?;

        written::for_all_to_read(&self.by_hand(), &stack_over(&shipped, wanted)).map_err(not_kept)
    }

    pub fn finger_for_polkit(&self) -> FingerForPolkit {
        let ours = self.ours();

        if ours.as_ref().is_some_and(|ours| ours.finger) {
            FingerForPolkit::OnByVde
        } else if self.asks_in_auth(POLKIT, &[FINGER]) {
            FingerForPolkit::OnByTheSystem
        } else if ours.is_none() && self.is_set_by_hand() {
            FingerForPolkit::SetByTheAdministrator
        } else if self.has_the_module(FINGER) && self.shipped().is_some() {
            FingerForPolkit::Off
        } else {
            FingerForPolkit::NotOffered
        }
    }

    pub fn lets_a_finger_answer_polkit(&self, is_wanted: bool) -> Result<()> {
        let stands = self.finger_for_polkit();

        if !is_wanted {
            return match stands {
                FingerForPolkit::OnByVde => self.keeps(&Wanted {
                    finger: false,
                    ..self.ours().unwrap_or_default()
                }),

                FingerForPolkit::Off | FingerForPolkit::NotOffered => Ok(()),

                FingerForPolkit::OnByTheSystem | FingerForPolkit::SetByTheAdministrator => {
                    Err(Error::PamSetByTheAdministrator)
                }
            };
        }

        match stands {
            FingerForPolkit::OnByVde | FingerForPolkit::OnByTheSystem => Ok(()),
            FingerForPolkit::SetByTheAdministrator => Err(Error::PamSetByTheAdministrator),
            FingerForPolkit::NotOffered => Err(Error::NoFingerForPam),

            FingerForPolkit::Off => self.keeps(&Wanted {
                finger: true,
                ..self.ours().unwrap_or_default()
            }),
        }
    }

    fn by_hand(&self) -> PathBuf {
        self.root.join(SET_BY_HAND).join(POLKIT)
    }

    fn shipped(&self) -> Option<PathBuf> {
        SHIPPED
            .iter()
            .map(|folder| Path::new(folder).join(POLKIT))
            .find(|file| self.root.join(file).is_file())
            .map(|file| Path::new("/").join(file))
    }

    fn has_the_module(&self, module: &str) -> bool {
        const FOLDERS: [&str; 7] = [
            "usr/lib/security",
            "usr/lib64/security",
            "lib/security",
            "lib64/security",
            "usr/lib/x86_64-linux-gnu/security",
            "lib/x86_64-linux-gnu/security",
            "usr/lib/aarch64-linux-gnu/security",
        ];

        FOLDERS
            .iter()
            .any(|folder| self.root.join(folder).join(module).is_file())
    }

    fn asks_in_auth(&self, service: &str, modules: &[&str]) -> bool {
        let stack = self
            .read(service)
            .or_else(|| self.read("other"))
            .unwrap_or_default();

        self.names_one_of(&stack, modules, 0)
    }

    fn read(&self, name: &str) -> Option<String> {
        if let Some(anywhere) = name.strip_prefix('/') {
            return fs::read_to_string(self.root.join(anywhere)).ok();
        }

        std::iter::once(SET_BY_HAND)
            .chain(SHIPPED)
            .find_map(|folder| fs::read_to_string(self.root.join(folder).join(name)).ok())
    }

    fn names_one_of(&self, stack: &str, modules: &[&str], depth: u8) -> bool {
        const DEEPEST: u8 = 8;

        if depth > DEEPEST {
            return false;
        }

        let includes = |name: &str| {
            self.read(name)
                .is_some_and(|inner| self.names_one_of(&inner, modules, depth + 1))
        };

        stack.lines().any(|line| {
            let line = line.split('#').next().unwrap_or_default();
            let mut words = line.split_whitespace();

            let Some(kind) = words.next() else {
                return false;
            };

            if kind == "@include" {
                return words.next().is_some_and(includes);
            }

            if kind.trim_start_matches('-') != "auth" {
                return false;
            }

            let Some(control) = words.next() else {
                return false;
            };

            if control.starts_with('[') && !control.ends_with(']') {
                words.by_ref().find(|word| word.ends_with(']'));
            }

            let Some(named) = words.next() else {
                return false;
            };

            if control == "include" || control == "substack" {
                return includes(named);
            }

            let file = named.rsplit('/').next().unwrap_or(named);

            modules.contains(&file)
        })
    }
}

fn stack_over(shipped: &Path, wanted: &Wanted) -> String {
    const SUFFICES: &str = "auth       sufficient   ";

    let shipped = shipped.display();
    let about = match (wanted.finger, &wanted.key_by) {
        (true, None) => "a finger may answer what polkit asks",
        (false, _) => "a security key may answer what polkit asks",
        (true, Some(_)) => "a finger or a security key may answer what polkit asks",
    };
    let finger = if wanted.finger {
        format!("{SUFFICES}{FINGER}\n")
    } else {
        String::new()
    };
    let (asks, checks) = wanted
        .key_by
        .as_ref()
        .map(|by| {
            let by = by.display();

            (
                format!(
                    "auth       [default=ignore] {RUNS_A_PROGRAM} quiet stdout {by} {ASKS_A_KEY}\n"
                ),
                format!("{SUFFICES}{RUNS_A_PROGRAM} quiet expose_authtok {by} {CHECKS_A_KEY}\n"),
            )
        })
        .unwrap_or_default();
    let rest: String = ["auth", "account", "password", "session"]
        .iter()
        .map(|kind| format!("{kind:<10} include      {shipped}\n"))
        .collect();

    format!("{OURS}{about}\n{asks}{finger}{checks}{rest}")
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        path::{Path, PathBuf},
        process,
    };

    use super::{FingerForPolkit, KeyForPolkit, Pam};
    use crate::error::Error;

    const ARCH: &str = "#%PAM-1.0\n\nauth       include      system-auth\n\
                        account    include      system-auth\n";

    struct Machine {
        root: PathBuf,
        pam: Pam,
    }

    impl Machine {
        fn new(name: &str) -> Self {
            let root = env::temp_dir().join(format!("vde-pam-{name}-{}", process::id()));
            let _ = fs::remove_dir_all(&root);
            let machine = Self {
                pam: Pam::below(root.clone()),
                root,
            };

            machine.has("usr/lib/pam.d/polkit-1", ARCH);
            machine.has("etc/pam.d/system-auth", "auth required pam_unix.so\n");
            machine.has("usr/lib/security/pam_fprintd.so", "");
            machine.has("usr/lib/security/pam_exec.so", "");
            machine
        }

        fn has(&self, file: &str, said: &str) {
            let file = self.root.join(file);

            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, said).unwrap();
        }

        fn loses(&self, file: &str) {
            fs::remove_file(self.root.join(file)).unwrap();
        }
    }

    impl Drop for Machine {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn a_finger_is_put_before_what_the_system_ships_and_taken_away_again() {
        let machine = Machine::new("ours");

        assert_eq!(machine.pam.finger_for_polkit(), FingerForPolkit::Off);
        assert!(!machine.pam.polkit_waits_for_a_touch());

        machine.pam.lets_a_finger_answer_polkit(true).unwrap();

        assert_eq!(
            fs::read_to_string(machine.root.join("etc/pam.d/polkit-1")).unwrap(),
            "#%PAM-1.0\n\
             # Written by VDE: a finger may answer what polkit asks\n\
             auth       sufficient   pam_fprintd.so\n\
             auth       include      /usr/lib/pam.d/polkit-1\n\
             account    include      /usr/lib/pam.d/polkit-1\n\
             password   include      /usr/lib/pam.d/polkit-1\n\
             session    include      /usr/lib/pam.d/polkit-1\n"
        );
        assert_eq!(machine.pam.finger_for_polkit(), FingerForPolkit::OnByVde);
        assert!(machine.pam.polkit_waits_for_a_touch());

        machine.pam.lets_a_finger_answer_polkit(false).unwrap();

        assert_eq!(machine.pam.finger_for_polkit(), FingerForPolkit::Off);
        assert!(!machine.root.join("etc/pam.d/polkit-1").exists());
    }

    #[test]
    fn a_key_is_asked_before_a_finger_and_checked_after_it_and_each_goes_without_the_other() {
        const HELPER: &str = "/usr/lib/vde/vde-helper";
        const OF_THE_SYSTEM: &str = "auth       include      /usr/lib/pam.d/polkit-1\n\
             account    include      /usr/lib/pam.d/polkit-1\n\
             password   include      /usr/lib/pam.d/polkit-1\n\
             session    include      /usr/lib/pam.d/polkit-1\n";

        let machine = Machine::new("key");
        let said = || fs::read_to_string(machine.root.join("etc/pam.d/polkit-1")).unwrap();

        assert_eq!(machine.pam.key_for_polkit(), KeyForPolkit::Off);

        machine.pam.lets_a_key_answer_polkit(None).unwrap();

        assert!(!machine.root.join("etc/pam.d/polkit-1").exists());

        machine
            .pam
            .lets_a_key_answer_polkit(Some(Path::new(HELPER)))
            .unwrap();

        assert_eq!(
            said(),
            format!(
                "#%PAM-1.0\n\
                 # Written by VDE: a security key may answer what polkit asks\n\
                 auth       [default=ignore] pam_exec.so quiet stdout {HELPER} answers-polkit asks\n\
                 auth       sufficient   pam_exec.so quiet expose_authtok {HELPER} answers-polkit checks\n\
                 {OF_THE_SYSTEM}"
            )
        );
        assert_eq!(machine.pam.key_for_polkit(), KeyForPolkit::OnByVde);
        assert_eq!(machine.pam.finger_for_polkit(), FingerForPolkit::Off);
        assert!(machine.pam.polkit_waits_for_a_touch());

        machine.pam.lets_a_finger_answer_polkit(true).unwrap();

        let both = said();
        let place = |wanted: &str| both.find(wanted).unwrap();

        assert!(
            place("answers-polkit asks") < place("pam_fprintd.so")
                && place("pam_fprintd.so") < place("answers-polkit checks")
        );
        assert_eq!(machine.pam.key_for_polkit(), KeyForPolkit::OnByVde);
        assert_eq!(machine.pam.finger_for_polkit(), FingerForPolkit::OnByVde);

        machine.pam.lets_a_key_answer_polkit(None).unwrap();

        assert!(!said().contains("answers-polkit"));
        assert_eq!(machine.pam.finger_for_polkit(), FingerForPolkit::OnByVde);

        machine.pam.lets_a_finger_answer_polkit(false).unwrap();

        assert!(!machine.root.join("etc/pam.d/polkit-1").exists());
    }

    #[test]
    fn no_key_is_put_into_what_the_administrator_wrote_or_where_pam_runs_no_program() {
        let machine = Machine::new("key-theirs");
        let wanted = || {
            machine
                .pam
                .lets_a_key_answer_polkit(Some(Path::new("/vde-helper")))
        };

        machine.has("etc/pam.d/polkit-1", "auth required pam_unix.so\n");

        assert_eq!(
            machine.pam.key_for_polkit(),
            KeyForPolkit::SetByTheAdministrator
        );
        assert!(matches!(wanted(), Err(Error::PamSetByTheAdministrator)));

        machine.loses("etc/pam.d/polkit-1");
        machine.loses("usr/lib/security/pam_exec.so");

        assert_eq!(machine.pam.key_for_polkit(), KeyForPolkit::NotOffered);
        assert!(matches!(wanted(), Err(Error::NoKeyForPam)));
    }

    #[test]
    fn what_the_administrator_wrote_is_never_written_over_or_removed() {
        let machine = Machine::new("theirs");
        let theirs = "auth required pam_unix.so\n";

        machine.has("etc/pam.d/polkit-1", theirs);

        assert_eq!(
            machine.pam.finger_for_polkit(),
            FingerForPolkit::SetByTheAdministrator
        );

        for is_wanted in [true, false] {
            assert!(matches!(
                machine.pam.lets_a_finger_answer_polkit(is_wanted),
                Err(Error::PamSetByTheAdministrator)
            ));
        }

        assert_eq!(
            fs::read_to_string(machine.root.join("etc/pam.d/polkit-1")).unwrap(),
            theirs
        );
    }

    #[test]
    fn a_finger_the_system_already_takes_is_found_through_what_it_includes() {
        let machine = Machine::new("theirs-with-a-finger");

        machine.has(
            "etc/pam.d/system-auth",
            "-auth [success=2 default=ignore] pam_systemd_home.so\n\
             -auth [success=1 default=ignore] /usr/lib/security/pam_fprintd.so\n\
             auth required pam_unix.so\n",
        );

        assert_eq!(
            machine.pam.finger_for_polkit(),
            FingerForPolkit::OnByTheSystem
        );
        assert!(machine.pam.polkit_waits_for_a_touch());
        assert!(matches!(
            machine.pam.lets_a_finger_answer_polkit(false),
            Err(Error::PamSetByTheAdministrator)
        ));

        machine.pam.lets_a_finger_answer_polkit(true).unwrap();

        assert!(!machine.root.join("etc/pam.d/polkit-1").exists());

        machine.has(
            "etc/pam.d/system-auth",
            "auth sufficient pam_u2f.so cue\n# auth sufficient pam_fprintd.so\n\
             session optional pam_fprintd.so\n",
        );

        assert!(machine.pam.polkit_waits_for_a_touch());
        assert_eq!(machine.pam.finger_for_polkit(), FingerForPolkit::Off);

        for module in ["pam_fprintd_grosshack.so", "pam_howdy.so"] {
            machine.has(
                "etc/pam.d/system-auth",
                &format!("auth sufficient {module}\n"),
            );

            assert!(machine.pam.polkit_waits_for_a_touch(), "{module}");
        }

        machine.has("etc/pam.d/system-auth", "@include common-auth\n");
        machine.has("etc/pam.d/common-auth", "auth sufficient pam_fprintd.so\n");

        assert_eq!(
            machine.pam.finger_for_polkit(),
            FingerForPolkit::OnByTheSystem
        );
    }

    #[test]
    fn a_stack_that_includes_itself_is_read_to_an_end() {
        let machine = Machine::new("round");

        machine.has("etc/pam.d/system-auth", "auth include system-auth\n");

        assert!(!machine.pam.polkit_waits_for_a_touch());
    }

    #[test]
    fn nothing_is_offered_where_the_module_or_the_shipped_stack_is_missing() {
        for missing in ["usr/lib/security/pam_fprintd.so", "usr/lib/pam.d/polkit-1"] {
            let machine = Machine::new("missing");

            machine.loses(missing);

            assert_eq!(machine.pam.finger_for_polkit(), FingerForPolkit::NotOffered);
            assert!(matches!(
                machine.pam.lets_a_finger_answer_polkit(true),
                Err(Error::NoFingerForPam)
            ));
        }
    }
}
