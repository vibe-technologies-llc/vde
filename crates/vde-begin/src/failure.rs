use std::{
    env,
    ffi::OsString,
    fs::{self, File},
    io::Read,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::ExitStatus,
};

use vde_kin::{Behind, what_is_behind};

use crate::{binary::Binary, package, words};

const NOT_RUN: i32 = 126;
const NOT_FOUND: i32 = 127;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    LibrariesMissing {
        libraries: Vec<String>,
        are_of_32_bits: bool,
    },
    LibraryTooOld(String),
    MadeForAnotherProcessor,
    ProgramMissing(String),
    NotExecutable(String),
}

impl Failure {
    pub fn found_in(command: &[OsString], ended: ExitStatus) -> Option<Self> {
        let code = ended.code().filter(|code| *code != 0)?;

        match what_is_behind(command)? {
            Behind::NotFound(program) => {
                (code == NOT_FOUND).then(|| Self::ProgramMissing(name_of(Path::new(&program))))
            }

            Behind::Program(program) => Self::of_a_program(&program, code),
        }
    }

    fn of_a_program(program: &Path, code: i32) -> Option<Self> {
        const NOT_A_SCRIPT: i32 = 2;

        let binary = Binary::at(program).ok().flatten();

        match (code, binary) {
            (NOT_RUN | NOT_FOUND | NOT_A_SCRIPT, Some(binary))
                if !binary.is_for_this_processor() =>
            {
                Some(Self::MadeForAnotherProcessor)
            }

            (NOT_FOUND, Some(binary)) => Self::of_a_binary(program, &binary),
            (NOT_FOUND, None) => interpreter_missing_for(program).map(Self::ProgramMissing),

            (NOT_RUN, _) if !is_executable(program) => Some(Self::NotExecutable(name_of(program))),

            _ => None,
        }
    }

    fn of_a_binary(program: &Path, binary: &Binary) -> Option<Self> {
        const OPENS_APP_IMAGES: &str = "libfuse.so.2";

        let missing = |libraries| Self::LibrariesMissing {
            libraries,
            are_of_32_bits: binary.is_of_32_bits,
        };

        if let Some(loader) = binary.loader.as_deref().filter(|loader| !loader.exists()) {
            return Some(missing(vec![name_of(loader)]));
        }

        let lacks = binary.lacks(program);

        if !lacks.missing.is_empty() {
            return Some(missing(lacks.missing));
        }

        if let Some(library) = lacks.too_old {
            return Some(Self::LibraryTooOld(library));
        }

        (binary.is_an_app_image && !is_a_library_here(OPENS_APP_IMAGES))
            .then(|| missing(vec![OPENS_APP_IMAGES.to_owned()]))
    }

    pub fn told(&self) -> String {
        match self {
            Self::LibrariesMissing {
                libraries,
                are_of_32_bits,
            } => libraries_told(libraries, |library| {
                package::that_brings(library, *are_of_32_bits)
            }),

            Self::LibraryTooOld(library) => words::library_too_old(library),
            Self::MadeForAnotherProcessor => words::made_for_another_processor().to_owned(),
            Self::ProgramMissing(program) => words::needs_another_program(program),
            Self::NotExecutable(program) => words::not_executable(program),
        }
    }
}

fn libraries_told(libraries: &[String], package_of: impl Fn(&str) -> Option<String>) -> String {
    const MOST_NAMED: usize = 3;

    let named = &libraries[..libraries.len().min(MOST_NAMED)];
    let missing = match named {
        [library] => words::library_missing(library),
        _ => words::libraries_missing(named.join(", ")),
    };
    let mut packages: Vec<String> = named
        .iter()
        .filter_map(|library| package_of(library))
        .collect();

    packages.dedup();

    if packages.is_empty() {
        missing
    } else {
        format!("{missing}\n{}", words::comes_with(packages.join(", ")))
    }
}

fn interpreter_missing_for(script: &Path) -> Option<String> {
    const LONGEST_LINE: u64 = 512;

    let mut start = Vec::new();

    File::open(script)
        .ok()?
        .take(LONGEST_LINE)
        .read_to_end(&mut start)
        .ok()?;

    let start = String::from_utf8_lossy(&start);
    let mut words = start.strip_prefix("#!")?.lines().next()?.split_whitespace();

    let interpreter = Path::new(words.next()?);

    if !interpreter.exists() {
        return Some(name_of(interpreter));
    }

    if interpreter.file_name()? != "env" {
        return None;
    }

    words
        .find(|word| !word.starts_with('-') && !word.contains('='))
        .filter(|program| !is_on_the_path(program))
        .map(|program| name_of(Path::new(program)))
}

fn is_on_the_path(program: &str) -> bool {
    let path = env::var_os("PATH").unwrap_or_default();

    env::split_paths(&path).any(|folder| is_executable(&folder.join(program)))
}

fn is_executable(program: &Path) -> bool {
    fs::metadata(program)
        .is_ok_and(|about| about.is_file() && about.permissions().mode() & 0o111 != 0)
}

fn is_a_library_here(library: &str) -> bool {
    const FOLDERS: [&str; 5] = [
        "/usr/lib",
        "/usr/lib64",
        "/usr/local/lib",
        "/usr/lib/x86_64-linux-gnu",
        "/usr/lib/aarch64-linux-gnu",
    ];

    let asked_for = env::var_os("LD_LIBRARY_PATH").unwrap_or_default();

    env::split_paths(&asked_for)
        .chain(FOLDERS.map(PathBuf::from))
        .any(|folder| folder.join(library).exists())
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use std::{
        env,
        ffi::OsString,
        fs,
        os::unix::{fs::PermissionsExt, process::ExitStatusExt},
        path::{Path, PathBuf},
        process::{self, Command, ExitStatus},
    };

    use super::{Failure, libraries_told};

    struct Folder(PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    impl Folder {
        fn made(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-begin-{name}-{}", process::id()));

            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        fn file(&self, name: &str, holds: &[u8], mode: u32) -> PathBuf {
            let path = self.0.join(name);

            fs::write(&path, holds).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
            path
        }

        fn script(&self, name: &str, holds: &str) -> PathBuf {
            self.file(name, holds.as_bytes(), 0o755)
        }
    }

    fn ended(code: i32) -> ExitStatus {
        ExitStatus::from_raw(code << 8)
    }

    fn why(program: &Path, code: i32) -> Option<Failure> {
        Failure::found_in(&[program.into()], ended(code))
    }

    fn this_program_without(library: &str, instead: &str) -> Vec<u8> {
        assert_eq!(library.len(), instead.len());

        let mut bytes = fs::read("/proc/self/exe").unwrap();
        let places: Vec<usize> = bytes
            .windows(library.len())
            .enumerate()
            .filter(|(_, bytes)| *bytes == library.as_bytes())
            .map(|(at, _)| at)
            .collect();

        for at in places {
            bytes[at..at + library.len()].copy_from_slice(instead.as_bytes());
        }

        bytes
    }

    #[test]
    fn a_program_without_its_library_says_which_also_behind_a_wrapper() {
        let folder = Folder::made("library");
        let broken = this_program_without(&["libgcc", "_s.so.1"].concat(), "libgon_1.so.1");

        let program = folder.file("app", &broken, 0o755);
        let wrapper = folder.script(
            "wrapper",
            "#!/bin/sh\nhere=$(dirname \"$0\")\nexec \"$here/app\" \"$@\"\n",
        );
        let missing = Some(Failure::LibrariesMissing {
            libraries: vec!["libgon_1.so.1".to_owned()],
            are_of_32_bits: false,
        });

        for command in [&program, &wrapper] {
            let status = Command::new(command).arg("--list").status().unwrap();

            assert_eq!(Failure::found_in(&[command.into()], status), missing);
        }

        assert_eq!(why(&program, 0), None);
        assert_eq!(why(&program, 1), None);
    }

    #[test]
    fn a_script_without_its_interpreter_says_what_it_needs() {
        let folder = Folder::made("interpreter");
        let gone = folder.script("gone", "#!/no/such/folder/python2\nprint\n");
        let by_env = folder.script("by-env", "#!/usr/bin/env -S no-such-python -u\nprint\n");
        let wrapper = folder.script("wrapper", "#!/bin/sh\nexec no-such-java -jar a.jar\n");

        for (script, needs) in [
            (gone, "python2"),
            (by_env, "no-such-python"),
            (wrapper, "no-such-java"),
        ] {
            let needs = Some(Failure::ProgramMissing(needs.to_owned()));

            assert_eq!(why(&script, 127), needs, "{}", script.display());
        }
    }

    #[test]
    fn a_program_of_another_processor_and_one_that_may_not_be_run_are_told_apart() {
        const MACHINE: usize = 18;
        const OF_SPARC: [u8; 2] = [2, 0];

        let folder = Folder::made("foreign");
        let mut foreign = fs::read("/proc/self/exe").unwrap();

        foreign[MACHINE..MACHINE + 2].copy_from_slice(&OF_SPARC);

        let foreign = folder.file("foreign", &foreign, 0o755);
        let plain = folder.file("plain", b"#!/bin/sh\n", 0o644);

        assert_eq!(why(&foreign, 126), Some(Failure::MadeForAnotherProcessor));
        assert_eq!(why(&foreign, 1), None);
        assert_eq!(
            why(&plain, 126),
            Some(Failure::NotExecutable("plain".to_owned()))
        );
    }

    #[test]
    fn what_ran_and_ended_as_it_wished_is_no_failure() {
        let folder = Folder::made("ran");
        let script = folder.script("script", "#!/bin/sh\nno-such-command\n");

        for code in [0, 1, 2, 126, 127] {
            assert_eq!(why(Path::new("/bin/sh"), code), None, "{code}");
            assert_eq!(why(&script, code), None, "{code}");
        }

        assert_eq!(
            Failure::found_in(
                &[OsString::from("no-such-program")],
                ExitStatus::from_raw(15)
            ),
            None
        );
    }

    #[test]
    fn a_package_is_named_only_where_it_is_known() {
        let libraries = ["libgtk-x11-2.0.so.0", "libgdk-x11-2.0.so.0"].map(str::to_owned);

        assert_eq!(
            libraries_told(&libraries[..1], |_| None),
            "A library is missing: libgtk-x11-2.0.so.0"
        );
        assert_eq!(
            libraries_told(&libraries, |_| Some("gtk2".to_owned())),
            "Libraries are missing: libgtk-x11-2.0.so.0, libgdk-x11-2.0.so.0\n\
             Install gtk2 to get it."
        );
    }
}
