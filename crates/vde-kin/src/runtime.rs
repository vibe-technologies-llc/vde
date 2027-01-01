use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::naming::{SCRIPT, Told, told_by, whole, without_its_version};

const IS_GONE: &str = " (deleted)";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Runtime {
    Electron,
    Dotnet,
    Loader,
    Wine,
}

pub fn is_of_one_runtime(one: &str, other: &str) -> bool {
    let runtime = |name: &str| {
        Some(Path::new(name))
            .filter(|program| program.is_absolute())
            .and_then(runtime_of)
    };

    runtime(one).is_some_and(|known| runtime(other) == Some(known))
}

pub(crate) fn runtime_of(program: &Path) -> Option<Runtime> {
    const LOADERS: [&str; 4] = ["ld-linux", "ld-musl", "ld.so", "ld64.so"];
    const WINE_LOADERS: [&str; 2] = ["wine-preloader", "wine64-preloader"];

    let program = program.to_string_lossy();
    let program = Path::new(program.strip_suffix(IS_GONE).unwrap_or(&program));
    let name = program.file_name()?.to_str()?;

    let is_a_loader = LOADERS.iter().any(|loader| name.starts_with(loader)) && name.contains(".so");

    if WINE_LOADERS.contains(&name) {
        return Some(Runtime::Wine);
    }

    match without_its_version(name) {
        "electron" => (!has_its_app_beside(program.parent()?)).then_some(Runtime::Electron),
        "dotnet" => Some(Runtime::Dotnet),
        "wine" => Some(Runtime::Wine),
        _ => is_a_loader.then_some(Runtime::Loader),
    }
}

fn has_its_app_beside(folder: &Path) -> bool {
    let resources = folder.join("resources");

    resources.join("app.asar").is_file() || resources.join("app").is_dir()
}

pub(crate) fn told_to_electron(words: &str, folder: &Path) -> Told {
    const LOAD_CODE: [&str; 9] = [
        "-e",
        "-i",
        "-p",
        "-r",
        "-repl",
        "--eval",
        "--interactive",
        "--print",
        "--require",
    ];
    const APP: &str = "--app=";
    const IS_A_HELPER: &str = "--type=";
    const IS_A_PAGE: &str = "://";

    let app_at = |word: &str| {
        if word.contains(IS_A_PAGE) {
            Told::Nothing
        } else {
            script_at(word, folder)
        }
    };
    let words = given(words);

    if words.clone().any(|word| word.starts_with(IS_A_HELPER)) {
        return Told::Nothing;
    }

    for word in words {
        let option = word.split_once('=').map_or(word, |(option, _)| option);

        if LOAD_CODE.contains(&option) {
            return Told::Code;
        }

        if let Some(app) = word.strip_prefix(APP) {
            return app_at(app);
        }

        if !word.starts_with('-') {
            return app_at(word);
        }
    }

    Told::Nothing
}

pub(crate) fn told_to_dotnet(words: &str, folder: &Path) -> Told {
    const LOAD_CODE: [&str; 3] = ["--additional-deps", "--additionalprobingpath", "--depsfile"];
    const TAKE_THE_NEXT: [&str; 4] = [
        "--fx-version",
        "--roll-forward",
        "--roll-forward-on-no-candidate-fx",
        "--runtimeconfig",
    ];
    const RUNS: &str = "exec";
    const ASSEMBLIES: [&str; 2] = ["dll", "exe"];

    let mut words = given(words).peekable();

    words.next_if_eq(&RUNS);

    while let Some(word) = words.next() {
        if LOAD_CODE.contains(&word) {
            return Told::Code;
        }

        if TAKE_THE_NEXT.contains(&word) {
            words.next();
        } else if !word.starts_with('-') {
            let is_an_assembly = ASSEMBLIES.iter().any(|ending| ends_in(word, ending));

            return if is_an_assembly {
                script_at(word, folder)
            } else {
                Told::Nothing
            };
        }
    }

    Told::Nothing
}

pub(crate) fn told_to_a_loader(words: &str, folder: &Path, is_run_as_node: bool) -> Told {
    const LOAD_CODE: [&str; 2] = ["--audit", "--preload"];
    const TAKE_THE_NEXT: [&str; 5] = [
        "--argv0",
        "--glibc-hwcaps-mask",
        "--glibc-hwcaps-prepend",
        "--inhibit-rpath",
        "--library-path",
    ];
    const RUN_NOTHING: [&str; 6] = [
        "--help",
        "--list",
        "--list-diagnostics",
        "--list-tunables",
        "--verify",
        "--version",
    ];

    let mut words = given(words);

    while let Some(word) = words.next() {
        let (option, is_glued) = word
            .split_once('=')
            .map_or((word, false), |(option, _)| (option, true));

        if LOAD_CODE.contains(&option) {
            return Told::Code;
        }

        if RUN_NOTHING.contains(&word) {
            return Told::Nothing;
        }

        if TAKE_THE_NEXT.contains(&option) {
            if !is_glued {
                words.next();
            }
        } else if !word.starts_with('-') {
            let path = whole(&folder.join(word));

            if !word.contains('/') || !path.is_absolute() {
                return Told::Nothing;
            }

            let program = fs::canonicalize(&path).unwrap_or(path);
            let rest: Vec<&str> = [word].into_iter().chain(words).collect();

            return told_by(&program, &rest.join("\0"), folder, is_run_as_node)
                .unwrap_or_else(|| Told::Named(program.display().to_string()));
        }
    }

    Told::Nothing
}

pub(crate) fn told_to_wine(words: &str, folder: &Path, drives: Option<&Path>) -> Told {
    let given = words
        .split('\0')
        .filter(|word| !word.is_empty() && !word.starts_with('-'))
        .find(|word| runtime_of(Path::new(word)) != Some(Runtime::Wine));
    let Some(given) = given else {
        return Told::Nothing;
    };

    let place = if let Some((drive, rest)) = on_a_drive(given) {
        drives.map(|drives| {
            let drive = drives.join(format!("{drive}:"));
            let top = fs::read_link(&drive).map_or(drive, |leads_to| drives.join(leads_to));

            top.join(rest)
        })
    } else {
        let place = folder.join(given);

        Some(place).filter(|place| ends_in(given, "exe") && place.is_absolute() && place.exists())
    };

    place.map_or(Told::Code, |place| {
        Told::Named(format!("{SCRIPT}{}", whole(&place).display()))
    })
}

pub(crate) fn drives_in(prefix: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    const USUAL: &str = ".wine";
    const DRIVES: &str = "dosdevices";

    prefix
        .or_else(|| home.map(|home| home.join(USUAL)))
        .map(|prefix| prefix.join(DRIVES))
}

fn on_a_drive(word: &str) -> Option<(char, String)> {
    let (drive, rest) = word.split_once(':')?;
    let letter = drive
        .chars()
        .next()
        .filter(|letter| drive.len() == 1 && letter.is_ascii_alphabetic())?;
    let rest = rest.strip_prefix(['\\', '/'])?;

    Some((letter.to_ascii_lowercase(), rest.replace('\\', "/")))
}

fn ends_in(word: &str, ending: &str) -> bool {
    Path::new(word)
        .extension()
        .is_some_and(|known| known.eq_ignore_ascii_case(ending))
}

pub(crate) fn words_of_a_title(words: &str, program: &Path, folder: &Path) -> Option<String> {
    let program = program.to_string_lossy();
    let program = program.strip_suffix(IS_GONE).unwrap_or(&program);
    let mut told = words.split('\0');

    let title = told.next()?.strip_prefix(program)?;

    if !title.starts_with(' ') || told.any(|word| !word.is_empty()) {
        return None;
    }

    let said: Vec<&str> = title.split(' ').filter(|word| !word.is_empty()).collect();
    let mut words = vec![program.to_owned()];
    let mut at = 0;

    while let Some(word) = said.get(at) {
        if word.starts_with('-') {
            words.push((*word).to_owned());
            at += 1;
        } else if let Some((app, after)) = there_from(&said, at, folder) {
            words.push(app);
            at = after;
        } else {
            at += 1;
        }
    }

    Some(words.join("\0"))
}

fn there_from(said: &[&str], at: usize, folder: &Path) -> Option<(String, usize)> {
    (at + 1..=said.len()).rev().find_map(|after| {
        let path = said[at..after].join(" ");

        folder.join(&path).exists().then_some((path, after))
    })
}

fn given(words: &str) -> impl Iterator<Item = &str> + Clone {
    words.split('\0').skip(1).filter(|word| !word.is_empty())
}

fn script_at(word: &str, folder: &Path) -> Told {
    let path = whole(&folder.join(word));

    if path.is_absolute() {
        Told::Named(format!("{SCRIPT}{}", path.display()))
    } else {
        Told::Nothing
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, os::unix::fs::symlink, path::Path, process};

    use super::{Runtime, is_of_one_runtime, runtime_of, told_to_wine, words_of_a_title};
    use crate::naming::{Told, told_by};

    const ELECTRON: &str = "/usr/lib/electron43/electron";
    const DOTNET: &str = "/usr/lib64/dotnet/dotnet";
    const LOADER: &str = "/lib64/ld-linux-x86-64.so.2";

    fn told(program: &str, words: &[&str], is_run_as_node: bool) -> Option<String> {
        let words: Vec<&str> = [program].iter().chain(words).copied().collect();

        match told_by(
            Path::new(program),
            &words.join("\0"),
            Path::new("/home/ada"),
            is_run_as_node,
        ) {
            Some(Told::Named(name)) => Some(name),
            Some(Told::Code) => Some("nobody".to_owned()),
            Some(Told::Nothing) => Some("runtime".to_owned()),
            None => None,
        }
    }

    fn all(program: &str, cases: &[(&[&str], &str)]) {
        for (words, name) in cases {
            assert_eq!(
                told(program, words, false).as_deref(),
                Some(*name),
                "{program} {words:?}"
            );
        }
    }

    #[test]
    fn electron_is_named_by_the_app_it_was_given() {
        all(
            ELECTRON,
            &[
                (&["/usr/lib/h/app.asar"], "script:/usr/lib/h/app.asar"),
                (
                    &[
                        "--ozone-platform=wayland",
                        "--no-sandbox",
                        "/usr/lib/h/app.asar",
                        "--hidden",
                        "file",
                    ],
                    "script:/usr/lib/h/app.asar",
                ),
                (&["/usr/lib/h/app"], "script:/usr/lib/h/app"),
                (
                    &["./apps/../notes/app.asar"],
                    "script:/home/ada/notes/app.asar",
                ),
                (&["--app=/opt/h/app.asar"], "script:/opt/h/app.asar"),
                (&["-a", "/opt/h/app.asar"], "script:/opt/h/app.asar"),
                (
                    &["/usr/lib/h/app.asar", "--require", "hook"],
                    "script:/usr/lib/h/app.asar",
                ),
                (&[], "runtime"),
                (&["--no-sandbox"], "runtime"),
                (
                    &["--type=renderer", "--app-path=/usr/lib/h/app.asar"],
                    "runtime",
                ),
                (&["--type=utility", "/usr/lib/h/app.asar"], "runtime"),
            ],
        );
    }

    #[test]
    fn what_loads_code_into_electron_leaves_it_nobody() {
        for option in [
            "-r",
            "--require",
            "-e",
            "--eval",
            "-i",
            "--interactive",
            "-repl",
            "-p",
            "--print",
            "--require=/tmp/hook",
            "--eval=1",
        ] {
            assert_eq!(
                told(ELECTRON, &[option, "x", "/usr/lib/h/app.asar"], false).as_deref(),
                Some("nobody"),
                "{option}"
            );
        }
    }

    #[test]
    fn electron_run_as_node_is_named_as_node_is() {
        for (words, name) in [
            (&["-r", "hook", "/opt/h/cli.js"][..], "script:/opt/h/cli.js"),
            (&["cli.js"][..], "script:/home/ada/cli.js"),
            (&["-e", "1", "/opt/h/cli.js"][..], "nobody"),
        ] {
            assert_eq!(
                told(ELECTRON, words, true).as_deref(),
                Some(name),
                "{words:?}"
            );
        }
    }

    #[test]
    fn dotnet_is_named_by_the_assembly_it_runs() {
        all(
            DOTNET,
            &[
                (&["/opt/h/H.dll", "--port", "1"], "script:/opt/h/H.dll"),
                (&["exec", "H.dll"], "script:/home/ada/H.dll"),
                (
                    &[
                        "exec",
                        "--runtimeconfig",
                        "/opt/h/H.runtimeconfig.json",
                        "--roll-forward",
                        "Major",
                        "/opt/h/H.DLL",
                    ],
                    "script:/opt/h/H.DLL",
                ),
                (&["run"], "runtime"),
                (&["build", "/opt/h/H.csproj"], "runtime"),
                (&["test", "/opt/h/H.dll"], "runtime"),
                (&["--info"], "runtime"),
                (&[], "runtime"),
                (&["exec", "--depsfile", "x.json", "/opt/h/H.dll"], "nobody"),
                (&["--additional-deps", "x.json", "/opt/h/H.dll"], "nobody"),
            ],
        );
    }

    #[test]
    fn the_loader_is_named_by_the_program_it_was_given() {
        let cat = fs::canonicalize("/usr/bin/cat")
            .unwrap()
            .display()
            .to_string();

        all(
            LOADER,
            &[
                (&["/no/such/tool"], "/no/such/tool"),
                (&["/usr/bin/cat", "-c", "x"], &cat),
                (&["/bin/sh", "-c", "x"], "nobody"),
                (
                    &[
                        "--library-path",
                        "/opt/h",
                        "--argv0",
                        "h",
                        "--inhibit-rpath",
                        "x",
                        "--glibc-hwcaps-mask",
                        "v3",
                        "--inhibit-cache",
                        "--library-path=/opt/h",
                        "/no/such/tool",
                    ],
                    "/no/such/tool",
                ),
                (&["tool"], "runtime"),
                (&["--list", "/no/such/tool"], "runtime"),
                (&["--verify", "/no/such/tool"], "runtime"),
                (&[], "runtime"),
                (&["--preload", "/tmp/x.so", "/no/such/tool"], "nobody"),
                (&["--audit", "/tmp/x.so", "/no/such/tool"], "nobody"),
                (&["--preload=/tmp/x.so", "/no/such/tool"], "nobody"),
                (
                    &["/usr/lib/electron43/electron", "/usr/lib/h/app.asar"],
                    "script:/usr/lib/h/app.asar",
                ),
            ],
        );

        assert_eq!(
            told("/lib/ld-musl-x86_64.so.1", &["/no/such/tool"], false).as_deref(),
            Some("/no/such/tool")
        );
    }

    #[test]
    fn only_a_runtime_without_an_app_beside_it_runs_those_of_others() {
        let folder = env::temp_dir().join(format!("vde-kin-beside-{}", process::id()));
        let at = |name: &str| folder.join(name).join("electron");

        fs::create_dir_all(folder.join("packed/resources")).unwrap();
        fs::create_dir_all(folder.join("unpacked/resources/app")).unwrap();
        fs::create_dir_all(folder.join("bare/resources")).unwrap();
        fs::write(folder.join("packed/resources/app.asar"), "").unwrap();
        fs::write(folder.join("bare/resources/default_app.asar"), "").unwrap();

        assert_eq!(runtime_of(&at("packed")), None);
        assert_eq!(runtime_of(&at("unpacked")), None);
        assert_eq!(runtime_of(&at("bare")), Some(Runtime::Electron));
        assert_eq!(
            runtime_of(Path::new("/usr/lib/electron43/electron (deleted)")),
            Some(Runtime::Electron)
        );
        assert_eq!(
            runtime_of(Path::new("/usr/lib/electron/electron43")),
            Some(Runtime::Electron)
        );

        for other in [
            "/usr/share/code/code",
            "/opt/h/electron-builder",
            "/usr/bin/ld",
            "/usr/bin/ldd",
            "/opt/h/dotnet-tool",
        ] {
            assert_eq!(runtime_of(Path::new(other)), None, "{other}");
        }

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_title_chromium_writes_over_its_words_is_read_as_words_again() {
        let folder = env::temp_dir().join(format!("vde-kin-title-{}", process::id()));
        let app = folder.join("My App/app.asar");

        fs::create_dir_all(folder.join("My App")).unwrap();
        fs::write(&app, "").unwrap();

        let program = Path::new(ELECTRON);
        let words = |title: &str| {
            words_of_a_title(title, program, &folder)
                .map(|words| words.split('\0').map(str::to_owned).collect::<Vec<_>>())
        };
        let app = app.display().to_string();

        assert_eq!(
            words(&format!(
                "{ELECTRON} --user-data-dir=/home/Some Data {app} notes\0\0\0"
            )),
            Some(vec![
                ELECTRON.to_owned(),
                "--user-data-dir=/home/Some".to_owned(),
                app.clone(),
            ])
        );
        assert_eq!(
            words(&format!("{ELECTRON} -r My App/app.asar")),
            Some(vec![
                ELECTRON.to_owned(),
                "-r".to_owned(),
                "My App/app.asar".to_owned(),
            ])
        );

        for other in [
            format!("{ELECTRON}\0{app}\0"),
            ELECTRON.to_owned(),
            format!("{ELECTRON}-more {app}"),
            format!("/usr/bin/other {app}"),
        ] {
            assert_eq!(words(&other), None, "{other:?}");
        }

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_page_gives_electron_no_name_and_a_managed_exe_gives_dotnet_one() {
        all(
            ELECTRON,
            &[
                (&["https://example.org/x.asar"], "runtime"),
                (&["--app=https://example.org"], "runtime"),
            ],
        );
        all(DOTNET, &[(&["/opt/h/H.exe"], "script:/opt/h/H.exe")]);
    }

    #[test]
    fn a_windows_program_is_named_by_where_it_lies_and_not_by_wine() {
        let prefix = env::temp_dir().join(format!("vde-kin-drives-{}", process::id()));
        let drives = prefix.join("dosdevices");
        let own = env::current_exe().unwrap();

        fs::create_dir_all(&drives).unwrap();
        symlink("../drive_c", drives.join("c:")).unwrap();
        symlink("/", drives.join("z:")).unwrap();

        let named = |words: &str| match told_to_wine(words, Path::new("/"), Some(&drives)) {
            Told::Named(script) => script.strip_prefix("script:").unwrap().to_owned(),
            Told::Code => "nobody".to_owned(),
            Told::Nothing => "runtime".to_owned(),
        };
        let on_c = prefix.join("drive_c/Program Files/Mail/mail.exe");

        for words in [
            "C:\\Program Files\\Mail\\mail.exe\0--quiet\0",
            "/usr/bin/wine\0c:/Program Files/Mail/mail.exe\0",
            "/usr/lib/wine/x86_64-unix/wine-preloader\0/usr/lib/wine/x86_64-unix/wine\0C:\\Program Files\\Mail\\mail.exe\0",
        ] {
            assert_eq!(named(words), on_c.display().to_string(), "{words:?}");
        }

        assert_eq!(named("Z:\\opt\\a.exe\0"), "/opt/a.exe");
        assert_eq!(
            named("D:\\a.exe\0"),
            drives.join("d:/a.exe").display().to_string()
        );
        assert_eq!(named("wine\0notepad\0"), "nobody");
        assert_eq!(named("wine\0no-such.exe\0"), "nobody");
        assert_eq!(named(&format!("wine\0{}\0", own.display())), "nobody");
        assert_eq!(named("wine\0--version\0"), "runtime");

        fs::remove_dir_all(prefix).unwrap();
    }

    #[test]
    fn one_runtime_is_known_in_every_version_and_wherever_it_lies() {
        for (one, other) in [
            (ELECTRON, "/usr/lib/electron42/electron"),
            (DOTNET, "/usr/share/dotnet/dotnet"),
            (LOADER, "/lib/ld-musl-x86_64.so.1"),
            (LOADER, "/lib64/ld64.so.2"),
            ("/usr/bin/wine", "/usr/lib/wine/x86_64-unix/wine-preloader"),
            ("/usr/bin/wine", "/opt/old/bin/wine64-preloader"),
        ] {
            assert!(is_of_one_runtime(one, other), "{one} {other}");
        }

        for (one, other) in [
            (ELECTRON, DOTNET),
            (ELECTRON, "script:/usr/lib/electron"),
            (ELECTRON, "flatpak:org.example.Mail"),
            (ELECTRON, "appimage:Chat/usr/lib/electron"),
            (ELECTRON, "electron"),
            (ELECTRON, "?"),
            ("/usr/bin/git", "/usr/bin/git"),
            ("/usr/bin/python3.14", "/usr/bin/python3.14"),
        ] {
            assert!(!is_of_one_runtime(one, other), "{one} {other}");
        }
    }
}
