use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf},
};

use rustix::{fs::OFlags, process::getuid};

pub const FLATPAK: &str = "flatpak:";
pub const APP_IMAGE: &str = "appimage:";
pub const SCRIPT: &str = "script:";
const MOUNTS: &str = "mounts:";
const PROCESS: &str = "process:";

enum Short {
    HoldsTheCode,
    TakesTheNext,
    StandsAlone,
}

pub fn of_a_process(process: u32) -> Option<String> {
    let sandbox = told_plainly(Path::new(&format!("/proc/{process}/root/.flatpak-info")))
        .and_then(|about| flatpak_in(&about));

    sandbox.or_else(|| {
        let program = fs::read_link(format!("/proc/{process}/exe")).ok()?;

        if let Some(interpreter) = interpreter_in(&program) {
            let words = fs::read(format!("/proc/{process}/cmdline")).ok()?;
            let folder = fs::read_link(format!("/proc/{process}/cwd")).ok()?;

            script_in(interpreter, &String::from_utf8_lossy(&words), &folder)
        } else {
            Some(named(&program))
        }
    })
}

pub fn lasting_name_of(process: u32) -> Option<String> {
    let name = of_a_process(process)?;

    let is_lasting = if name.starts_with(FLATPAK) {
        told_plainly(Path::new(&format!("/proc/{process}/root/.flatpak-info")))
            .is_some_and(|about| is_told_by_flatpak_too(&about, &runtime_folder()))
    } else {
        sandbox_of(process).is_none()
    };

    is_lasting.then_some(name)
}

fn runtime_folder() -> PathBuf {
    env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .unwrap_or_else(|| PathBuf::from(format!("/run/user/{}", getuid().as_raw())))
}

fn is_told_by_flatpak_too(about: &str, runtime_folder: &Path) -> bool {
    let Some(number) = said_in(about, "[Instance]", "instance-id=")
        .filter(|number| number.bytes().all(|digit| digit.is_ascii_digit()))
        .filter(|number| !number.is_empty())
    else {
        return false;
    };
    let kept = runtime_folder.join(".flatpak").join(number).join("info");

    told_plainly(&kept)
        .and_then(|kept| flatpak_in(&kept))
        .is_some_and(|kept| Some(kept) == flatpak_in(about))
}

pub fn sandbox_of(process: u32) -> Option<String> {
    const SPEAKS_FOR_A_SANDBOX: &str = "xdg-dbus-proxy";

    let told = PathBuf::from(format!("/proc/{process}"));

    if let Some(flatpak) =
        told_plainly(&told.join("root/.flatpak-info")).and_then(|about| flatpak_in(&about))
    {
        return Some(flatpak);
    }

    let speaks_for_another = fs::read_link(told.join("exe"))
        .is_ok_and(|program| Path::new(&named(&program)).ends_with(SPEAKS_FOR_A_SANDBOX));

    match (mounts_of(&told), mounts_of(Path::new("/proc/self"))) {
        (Ok(theirs), Ok(ours)) if theirs == ours && !speaks_for_another => None,
        (Ok(theirs), Ok(ours)) if theirs != ours => Some(format!("{MOUNTS}{theirs}")),
        _ => Some(format!("{PROCESS}{process}")),
    }
}

fn told_plainly(path: &Path) -> Option<String> {
    const MOST_READ: u64 = 64 * 1024;

    let file = OpenOptions::new()
        .read(true)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits().cast_signed())
        .open(path)
        .ok()
        .filter(|file| file.metadata().is_ok_and(|about| about.is_file()))?;
    let mut told = String::new();

    file.take(MOST_READ).read_to_string(&mut told).ok()?;
    Some(told)
}

pub fn of_a_command(command: &str, folders: &[PathBuf]) -> Option<String> {
    let mut words = command
        .split_whitespace()
        .map(|word| word.trim_matches(['"', '\'']))
        .skip_while(|word| word.contains('=') || *word == "env" || word.ends_with("/env"));

    let first = words.next()?;

    if Path::new(first).file_name()? == "flatpak" {
        return words
            .skip_while(|word| *word != "run")
            .skip(1)
            .find(|word| !word.starts_with('-'))
            .map(|id| format!("{FLATPAK}{id}"));
    }

    of_a_file(&found(first, folders)?, folders, 0)
}

fn found(word: &str, folders: &[PathBuf]) -> Option<PathBuf> {
    const MAY_BE_RUN: u32 = 0o111;

    let runs = |path: &PathBuf| {
        fs::metadata(path).is_ok_and(|told| told.is_file() && told.mode() & MAY_BE_RUN != 0)
    };

    if word.starts_with('/') {
        Some(PathBuf::from(word)).filter(runs)
    } else {
        folders.iter().map(|folder| folder.join(word)).find(runs)
    }
}

fn of_a_file(path: &Path, folders: &[PathBuf], followed: u8) -> Option<String> {
    const MOST_READ: u64 = 16 * 1024;
    const MOST_FOLLOWED: u8 = 3;

    let mut head = Vec::new();

    File::open(path)
        .ok()?
        .take(MOST_READ)
        .read_to_end(&mut head)
        .ok()?;

    let Some(script) = head.strip_prefix(b"#!") else {
        return Some(named(&fs::canonicalize(path).ok()?));
    };
    let script = String::from_utf8_lossy(script);
    let mut lines = script.lines();

    let shebang = lines.next()?;
    let mut runner = shebang.split_whitespace();

    let interpreter = runner.next()?;
    let interpreter = match Path::new(interpreter).file_name()? {
        name if name == "env" => found(runner.find(|word| !word.starts_with('-'))?, folders)?,
        _ => PathBuf::from(interpreter),
    };

    if !is_an_interpreter(&interpreter) {
        return None;
    }

    let handed_on = lines
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        .and_then(|line| line.strip_prefix("exec "))
        .and_then(|rest| rest.split_whitespace().next())
        .map(|word| word.trim_matches(['"', '\'']))
        .filter(|word| word.starts_with('/'))
        .and_then(|word| found(word, folders));

    match handed_on {
        Some(next) if followed < MOST_FOLLOWED => of_a_file(&next, folders, followed + 1),
        _ => Some(format!("{SCRIPT}{}", path.display())),
    }
}

pub fn is_the_portal(process: u32) -> bool {
    const ROOT: u32 = 0;

    let told = PathBuf::from(format!("/proc/{process}"));
    let at = told.join("exe");
    let is_installed_so = fs::read_link(&at)
        .is_ok_and(|program| is_where_the_portal_is_installed(Path::new(&named(&program))));

    is_installed_so
        && fs::metadata(&at).is_ok_and(|program| program.uid() == ROOT)
        && is_in_our_mounts(&told)
}

fn is_where_the_portal_is_installed(program: &Path) -> bool {
    const NAMES: [&str; 2] = ["xdg-desktop-portal", ".xdg-desktop-portal-wrapped"];
    const FOLDERS: [&str; 4] = [
        "/usr/libexec",
        "/usr/lib",
        "/usr/local/libexec",
        "/usr/local/lib",
    ];
    const STORE: &str = "/nix/store";
    const WITHIN_A_PACKAGE: &str = "libexec";

    let (Some(name), Some(folder)) = (program.file_name(), program.parent()) else {
        return false;
    };
    let is_of_a_package = folder.ends_with(WITHIN_A_PACKAGE)
        && folder.parent().and_then(Path::parent) == Some(Path::new(STORE));

    NAMES.iter().any(|known| name == *known)
        && (is_of_a_package || FOLDERS.iter().any(|known| folder == Path::new(known)))
}

fn is_in_our_mounts(told: &Path) -> bool {
    mounts_of(told)
        .is_ok_and(|theirs| mounts_of(Path::new("/proc/self")).is_ok_and(|ours| ours == theirs))
}

fn mounts_of(told: &Path) -> io::Result<u64> {
    fs::metadata(told.join("ns/mnt")).map(|mounts| mounts.ino())
}

fn flatpak_in(about: &str) -> Option<String> {
    said_in(about, "[Application]", "name=").map(|name| format!("{FLATPAK}{name}"))
}

fn said_in<'a>(about: &'a str, group: &str, key: &str) -> Option<&'a str> {
    about
        .lines()
        .skip_while(|line| line.trim() != group)
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .find_map(|line| line.strip_prefix(key))
        .map(str::trim)
}

pub(crate) fn named(program: &Path) -> String {
    const IS_GONE: &str = " (deleted)";
    const MOUNTED: &str = "/tmp/.mount_";
    const BY_CHANCE: usize = 6;

    let program = program.to_string_lossy();
    let program = program.strip_suffix(IS_GONE).unwrap_or(&program);
    let app_image = program
        .strip_prefix(MOUNTED)
        .and_then(|rest| rest.split_once('/'))
        .and_then(|(folder, within)| {
            let kept = folder.len().checked_sub(BY_CHANCE)?;

            Some(format!("{APP_IMAGE}{}/{within}", folder.get(..kept)?))
        });

    app_image.unwrap_or_else(|| program.to_owned())
}

fn is_an_interpreter(program: &Path) -> bool {
    interpreter_in(program).is_some()
}

fn interpreter_in(program: &Path) -> Option<&'static str> {
    const INTERPRETERS: [&str; 24] = [
        "bash",
        "bun",
        "dash",
        "deno",
        "fish",
        "gjs",
        "gjs-console",
        "guile",
        "java",
        "ksh",
        "lua",
        "luajit",
        "mksh",
        "mono-sgen",
        "node",
        "nu",
        "perl",
        "php",
        "pypy",
        "python",
        "ruby",
        "sh",
        "tclsh",
        "zsh",
    ];

    let name = named(program);
    let name = name.rsplit('/').next().unwrap_or_default();
    let name = name
        .trim_end_matches(|letter: char| letter.is_ascii_digit() || matches!(letter, '.' | '-'));

    INTERPRETERS.into_iter().find(|known| *known == name)
}

fn script_in(interpreter: &str, words: &str, folder: &Path) -> Option<String> {
    const TAKE_THE_NEXT: [&str; 9] = [
        "-I",
        "-W",
        "-X",
        "-classpath",
        "-cp",
        "-r",
        "--import",
        "--module-path",
        "--require",
    ];
    const HAVE_NO_FILE: [&str; 11] = [
        "-", "-C", "-E", "-c", "-e", "-ec", "-lc", "-m", "-p", "--eval", "--print",
    ];

    let mut words = words.split('\0').skip(1).filter(|word| !word.is_empty());

    while let Some(word) = words.next() {
        if HAVE_NO_FILE.contains(&word) {
            return None;
        }

        if !word.starts_with('-') {
            return Some(format!("{SCRIPT}{}", whole(&folder.join(word)).display()));
        }

        let takes_the_next = match short_in(interpreter, word) {
            Some(Short::HoldsTheCode) => return None,
            Some(Short::TakesTheNext) => true,
            Some(Short::StandsAlone) => false,
            None => TAKE_THE_NEXT.contains(&word),
        };

        if takes_the_next {
            words.next();
        }
    }

    None
}

fn short_in(interpreter: &str, word: &str) -> Option<Short> {
    let letters = word
        .strip_prefix('-')
        .filter(|rest| !rest.starts_with('-'))?;

    let (code, takes_a_word, ends_it) = match interpreter {
        "bash" | "dash" | "fish" | "ksh" | "mksh" | "sh" | "zsh" => {
            return Some(if letters.contains(['c', 's']) {
                Short::HoldsTheCode
            } else if letters.contains(['o', 'O']) {
                Short::TakesTheNext
            } else {
                Short::StandsAlone
            });
        }

        "python" | "pypy" => ("cm", "WX", ""),
        "perl" => ("eE", "I", "CDFMVdimx"),
        "ruby" => ("e", "CEIr", "FKTWix"),
        "lua" | "luajit" => ("e", "l", ""),
        "php" => ("BERr", "Scdtz", ""),
        "node" => ("ep", "Cr", ""),
        _ => return None,
    };

    for (at, letter) in letters.char_indices() {
        if code.contains(letter) {
            return Some(Short::HoldsTheCode);
        }

        if takes_a_word.contains(letter) {
            let is_last = at + letter.len_utf8() == letters.len();

            return Some(if is_last {
                Short::TakesTheNext
            } else {
                Short::StandsAlone
            });
        }

        if ends_it.contains(letter) {
            break;
        }
    }

    Some(Short::StandsAlone)
}

fn whole(path: &Path) -> PathBuf {
    let mut whole = PathBuf::new();

    for part in path.components() {
        match part {
            Component::CurDir => {}

            Component::ParentDir => {
                whole.pop();
            }

            _ => whole.push(part),
        }
    }

    whole
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        io::Read as _,
        os::unix::fs::{PermissionsExt, symlink},
        path::Path,
        process::{Child, Command, Stdio},
        thread,
        time::{Duration, Instant},
    };

    use rustix::fs::{CWD, FileType, Mode, mknodat};

    use super::{
        flatpak_in, is_an_interpreter, is_in_our_mounts, is_the_portal, is_told_by_flatpak_too,
        is_where_the_portal_is_installed, lasting_name_of, mounts_of, named, of_a_command,
        of_a_process, sandbox_of, script_in, told_plainly,
    };

    fn once_it_runs(mut child: Child, program: &str) -> Child {
        const PATIENCE: Duration = Duration::from_secs(10);

        let at = format!("/proc/{}/exe", child.id());
        let began = Instant::now();

        while fs::read_link(&at).ok().as_deref() != Some(Path::new(program)) {
            assert!(
                child.try_wait().unwrap().is_none(),
                "{program} did not begin"
            );
            assert!(began.elapsed() < PATIENCE, "{program} did not begin");

            thread::sleep(Duration::from_millis(10));
        }

        child
    }

    #[test]
    fn a_program_keeps_its_name_when_it_is_updated_or_mounted_elsewhere() {
        for (path, name) in [
            ("/usr/lib/firefox/firefox", "/usr/lib/firefox/firefox"),
            ("/usr/bin/git (deleted)", "/usr/bin/git"),
            (
                "/tmp/.mount_CursorAb12Cd/usr/bin/cursor",
                "appimage:Cursor/usr/bin/cursor",
            ),
            ("/tmp/.mount_x/y", "/tmp/.mount_x/y"),
        ] {
            assert_eq!(named(Path::new(path)), name);
        }
    }

    #[test]
    fn only_a_plain_file_says_who_a_program_is_and_nobody_waits_for_it() {
        let folder = std::env::temp_dir().join(format!("vde-naming-{}", std::process::id()));
        let at = |name: &str| folder.join(name);

        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(at("plain"), "told").unwrap();
        std::os::unix::fs::symlink(at("plain"), at("link")).unwrap();
        mknodat(CWD, at("pipe"), FileType::Fifo, Mode::RUSR, 0).unwrap();

        assert_eq!(told_plainly(&at("plain")).as_deref(), Some("told"));

        for other in ["link", "pipe", ".", "gone"] {
            assert_eq!(told_plainly(&at(other)), None, "{other}");
        }

        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_flatpak_is_known_by_its_name_and_not_by_a_line_elsewhere() {
        let about =
            "[Context]\nname=no\n[Application]\nname=org.gnome.Geary\n[Instance]\nname=no\n";

        assert_eq!(
            flatpak_in(about).as_deref(),
            Some("flatpak:org.gnome.Geary")
        );
        assert_eq!(flatpak_in("[Instance]\nname=no\n"), None);
    }

    #[test]
    fn this_program_is_known_by_where_it_lies() {
        let own = std::env::current_exe().unwrap();

        assert_eq!(of_a_process(std::process::id()).as_deref(), own.to_str());
        assert_eq!(of_a_process(u32::MAX), None);
    }

    #[test]
    fn a_program_that_only_calls_itself_the_portal_is_not_it() {
        let folder = std::env::temp_dir().join(format!("vde-portal-{}", std::process::id()));
        let pretends = folder.join("xdg-desktop-portal");

        fs::create_dir_all(&folder).unwrap();
        fs::copy("/bin/sh", &pretends).unwrap();

        let spawned = Command::new(&pretends)
            .args(["-c", "read answer"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let mut child = once_it_runs(spawned, pretends.to_str().unwrap());

        let is_believed = is_the_portal(child.id());

        child.kill().unwrap();
        child.wait().unwrap();
        fs::remove_dir_all(folder).unwrap();

        assert!(!is_believed);
        assert!(!is_the_portal(std::process::id()));
    }

    #[test]
    fn the_portal_is_looked_for_where_distributions_install_it() {
        for program in [
            "/usr/lib/xdg-desktop-portal",
            "/usr/libexec/xdg-desktop-portal",
            "/usr/local/libexec/xdg-desktop-portal",
            "/nix/store/0c4n-xdg-desktop-portal-1.20.3/libexec/xdg-desktop-portal",
            "/nix/store/0c4n-xdg-desktop-portal-1.20.3/libexec/.xdg-desktop-portal-wrapped",
        ] {
            assert!(
                is_where_the_portal_is_installed(Path::new(program)),
                "{program}"
            );
        }

        for program in [
            "/usr/bin/xdg-desktop-portal",
            "/usr/lib/python3/xdg-desktop-portal",
            "/tmp/usr/lib/xdg-desktop-portal",
            "/home/ada/.local/libexec/xdg-desktop-portal",
            "/run/user/1000/doc/libexec/xdg-desktop-portal",
            "/nix/store/xdg-desktop-portal",
            "/nix/store/0c4n-portal/bin/xdg-desktop-portal",
            "/nix/store/0c4n-portal/share/libexec/xdg-desktop-portal",
            "/usr/lib/xdg-desktop-portal-gtk",
            "appimage:Portal/usr/lib/xdg-desktop-portal",
            "xdg-desktop-portal",
        ] {
            assert!(
                !is_where_the_portal_is_installed(Path::new(program)),
                "{program}"
            );
        }
    }

    #[test]
    fn a_process_that_cannot_be_looked_at_is_in_no_mounts_of_ours() {
        let ours = format!("/proc/{}", std::process::id());

        assert!(is_in_our_mounts(Path::new(&ours)));
        assert!(!is_in_our_mounts(Path::new("/proc/0")));
    }

    #[test]
    fn a_program_among_our_mounts_is_in_no_sandbox_and_one_that_is_gone_is_by_itself() {
        assert_eq!(sandbox_of(std::process::id()), None);
        assert_eq!(sandbox_of(0), Some("process:0".to_owned()));
    }

    #[test]
    fn what_speaks_for_a_sandbox_is_taken_for_one() {
        let folder = std::env::temp_dir().join(format!("vde-kin-proxy-{}", std::process::id()));
        let proxy = folder.join("xdg-dbus-proxy");

        fs::create_dir_all(&folder).unwrap();
        fs::copy(fs::canonicalize("/bin/sh").unwrap(), &proxy).unwrap();

        let child = Command::new(&proxy)
            .args(["-c", "read answer"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let mut child = once_it_runs(child, proxy.to_str().unwrap());

        let sandbox = sandbox_of(child.id());

        child.kill().unwrap();
        child.wait().unwrap();
        fs::remove_dir_all(folder).unwrap();

        assert_eq!(sandbox, Some(format!("process:{}", child.id())));
    }

    #[test]
    #[ignore = "needs unshare with user namespaces"]
    fn a_sandbox_of_any_maker_is_known_by_its_mounts() {
        let shell = fs::canonicalize("/bin/sh").unwrap();
        let child = Command::new("unshare")
            .args(["--user", "--map-root-user", "--mount"])
            .arg(&shell)
            .args(["-c", "read answer"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();

        let mut child = once_it_runs(child, shell.to_str().unwrap());

        let mounts = mounts_of(Path::new(&format!("/proc/{}", child.id()))).unwrap();
        let sandbox = sandbox_of(child.id());

        child.kill().unwrap();
        child.wait().unwrap();

        assert_eq!(sandbox, Some(format!("mounts:{mounts}")));
    }

    #[test]
    #[ignore = "needs unshare with user namespaces and an installed xdg-desktop-portal"]
    fn a_program_that_takes_the_place_of_the_portal_in_mounts_of_its_own_is_not_it() {
        const INSTALLED: [&str; 2] = [
            "/usr/lib/xdg-desktop-portal",
            "/usr/libexec/xdg-desktop-portal",
        ];

        let place = INSTALLED
            .into_iter()
            .find(|place| Path::new(place).is_file())
            .unwrap();
        let takes_its_place =
            format!("mount --bind /bin/sh {place} && exec {place} -c 'read answer'");
        let child = Command::new("unshare")
            .args(["--user", "--map-root-user", "--mount", "sh", "-c"])
            .arg(takes_its_place)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();

        let mut child = once_it_runs(child, place);

        let is_believed = is_the_portal(child.id());

        child.kill().unwrap();
        child.wait().unwrap();

        assert!(!is_believed);
    }

    #[test]
    fn what_runs_scripts_is_known_whatever_its_version() {
        for program in [
            "/usr/bin/python3.14",
            "/usr/bin/bash",
            "/usr/bin/perl5.42.0",
            "/usr/bin/node-24",
            "/usr/bin/python3 (deleted)",
        ] {
            assert!(is_an_interpreter(Path::new(program)), "{program}");
        }

        for program in ["/usr/bin/waybar", "/usr/bin/pythonista", "/opt/python/tool"] {
            assert!(!is_an_interpreter(Path::new(program)), "{program}");
        }
    }

    #[test]
    fn a_program_chosen_before_it_runs_is_named_as_it_will_be() {
        let folder = std::env::temp_dir().join(format!("vde-kin-commands-{}", std::process::id()));
        let written = |name: &str, said: &[u8]| {
            let path = folder.join(name);

            fs::write(&path, said).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            path.display().to_string()
        };

        fs::create_dir_all(&folder).unwrap();

        let binary = written("tool-2", b"\x7fELF");
        let script = written("script", b"#!/usr/bin/env python3\nprint()\n");
        let _wrapper = written(
            "wrapper",
            format!("#!/bin/sh\nexport A=1\nexec \"{binary}\" \"$@\"\n").as_bytes(),
        );
        let _runner = written("python3", b"\x7fELF");

        symlink(&binary, folder.join("tool")).unwrap();

        let folders = [folder.clone()];
        let named = |command: &str| of_a_command(command, &folders);
        let whole = fs::canonicalize(&binary).unwrap().display().to_string();

        assert_eq!(named("tool --new-window %U"), Some(whole.clone()));
        assert_eq!(named("env A=1 tool"), Some(whole.clone()));
        assert_eq!(named("wrapper %f"), Some(whole));
        assert_eq!(named(&script), Some(format!("script:{script}")));
        assert_eq!(
            named("/usr/bin/flatpak run --branch=stable --command=x org.example.Mail @@u %U @@"),
            Some("flatpak:org.example.Mail".to_owned())
        );
        assert_eq!(named("no-such-program"), None);

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_script_is_told_apart_from_what_runs_it_or_not_known_at_all() {
        for (words, name) in [
            ("python3\0/usr/bin/tool\0--fast\0", Some("/usr/bin/tool")),
            (
                "python3\0-u\0-W\0ignore\0./bin/../tool.py\0",
                Some("/home/tool.py"),
            ),
            ("java\0-cp\0a.jar\0-jar\0b.jar\0", Some("/home/b.jar")),
            ("python3\0-c\0import tool\0", None),
            ("python3\0-m\0tool\0", None),
            ("bash\0", None),
        ] {
            assert_eq!(
                script_in(
                    words.split('\0').next().unwrap().trim_end_matches('3'),
                    words,
                    Path::new("/home")
                ),
                name.map(|name| format!("script:{name}")),
                "{words:?}"
            );
        }
    }

    #[test]
    fn code_that_is_glued_to_its_letter_is_not_taken_for_the_file_that_follows() {
        const KNOWN: &str = "/usr/bin/known";

        for (interpreter, word) in [
            ("python", "-cimport x"),
            ("python", "-Ic"),
            ("python", "-mx"),
            ("python", "-"),
            ("bash", "-xc"),
            ("bash", "-oc"),
            ("bash", "-s"),
            ("perl", "-eprint"),
            ("perl", "-lne"),
            ("ruby", "-eputs"),
            ("lua", "-eprint()"),
            ("php", "-recho"),
            ("node", "-pe"),
        ] {
            let words = format!("{interpreter}\0{word}\0{KNOWN}\0");

            assert_eq!(
                script_in(interpreter, &words, Path::new("/")),
                None,
                "{words:?}"
            );
        }

        for (interpreter, words) in [
            ("python", "-I"),
            ("python", "-Wignore::SyntaxWarning"),
            ("python", "-W\0ignore"),
            ("bash", "-eu"),
            ("bash", "-eo\0pipefail"),
            ("perl", "-w"),
            ("perl", "-Ilib/recent"),
            ("perl", "-i.before"),
            ("ruby", "-rset"),
            ("node", "-r\0module"),
        ] {
            let words = format!("{interpreter}\0{words}\0{KNOWN}\0");

            assert_eq!(
                script_in(interpreter, &words, Path::new("/")),
                Some(format!("script:{KNOWN}")),
                "{words:?}"
            );
        }
    }

    #[test]
    fn a_running_shell_whose_code_is_glued_to_other_letters_has_no_name() {
        let shell = fs::canonicalize("/usr/bin/bash").unwrap();
        let mut child = Command::new(&shell)
            .args(["-xc", "read answer", "/usr/bin/known.sh"])
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();

        let mut traced = [0];

        child
            .stderr
            .take()
            .unwrap()
            .read_exact(&mut traced)
            .unwrap();

        let name = of_a_process(child.id());

        child.kill().unwrap();
        child.wait().unwrap();

        assert_eq!(name, None);
    }

    #[test]
    fn a_flatpak_is_believed_only_where_flatpak_itself_keeps_the_same_of_it() {
        let folder = std::env::temp_dir().join(format!("vde-kin-told-{}", std::process::id()));
        let kept = folder.join(".flatpak/42");
        let told = |name: &str, number: &str| {
            format!("[Application]\nname={name}\n\n[Instance]\ninstance-id={number}\n")
        };

        fs::create_dir_all(&kept).unwrap();
        fs::write(kept.join("info"), told("org.example.Mail", "42")).unwrap();

        assert!(is_told_by_flatpak_too(
            &told("org.example.Mail", "42"),
            &folder
        ));

        for (name, number) in [
            ("org.example.Bank", "42"),
            ("org.example.Mail", "43"),
            ("org.example.Mail", ""),
            ("org.example.Mail", "../.flatpak/42"),
        ] {
            assert!(!is_told_by_flatpak_too(&told(name, number), &folder));
        }

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "needs unshare with user namespaces"]
    fn a_program_in_mounts_of_its_own_does_not_take_the_name_of_one_outside() {
        const NAME: &str = "/usr/bin/umount";

        let takes_its_place =
            format!("mount --bind /usr/bin/bash {NAME} && exec {NAME} -c 'read answer'");
        let child = Command::new("unshare")
            .args(["--user", "--map-root-user", "--mount", "sh", "-c"])
            .arg(takes_its_place)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();

        let mut child = once_it_runs(child, NAME);

        let (borrowed, lasting) = (of_a_process(child.id()), lasting_name_of(child.id()));

        child.kill().unwrap();
        child.wait().unwrap();

        assert_eq!(borrowed.as_deref(), Some(NAME));
        assert_eq!(lasting, None);
        assert!(lasting_name_of(std::process::id()).is_some());
    }
}
