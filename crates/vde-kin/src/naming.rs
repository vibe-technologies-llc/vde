use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Component, Path, PathBuf},
};

pub const FLATPAK: &str = "flatpak:";
pub const APP_IMAGE: &str = "appimage:";
pub const SCRIPT: &str = "script:";

pub fn of_a_process(process: u32) -> Option<String> {
    let sandbox = fs::read_to_string(format!("/proc/{process}/root/.flatpak-info"))
        .ok()
        .and_then(|about| flatpak_in(&about));

    sandbox.or_else(|| {
        let program = fs::read_link(format!("/proc/{process}/exe")).ok()?;

        if is_an_interpreter(&program) {
            let words = fs::read(format!("/proc/{process}/cmdline")).ok()?;
            let folder = fs::read_link(format!("/proc/{process}/cwd")).ok()?;

            script_in(&String::from_utf8_lossy(&words), &folder)
        } else {
            Some(named(&program))
        }
    })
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

pub fn is_the_screen_reader(process: u32) -> bool {
    const ROOT: u32 = 0;
    const WRITABLE_BY_OTHERS: u32 = 0o022;

    let told = PathBuf::from(format!("/proc/{process}"));
    let is_of_root = |file: &Path| {
        fs::metadata(file)
            .is_ok_and(|file| file.uid() == ROOT && file.mode() & WRITABLE_BY_OTHERS == 0)
    };

    if told.join("root/.flatpak-info").exists() || !is_in_our_mounts(&told) {
        return false;
    }

    let Some(name) = of_a_process(process) else {
        return false;
    };
    let program = Path::new(name.strip_prefix(SCRIPT).unwrap_or(&name));

    fs::canonicalize(program).is_ok_and(|program| {
        is_where_a_screen_reader_is_installed(&program)
            && is_of_root(&program)
            && is_of_root(&told.join("exe"))
    })
}

fn is_where_a_screen_reader_is_installed(program: &Path) -> bool {
    const NAMES: [&str; 2] = ["orca", ".orca-wrapped"];
    const FOLDERS: [&str; 2] = ["/usr/bin", "/usr/local/bin"];
    const STORE: &str = "/nix/store";
    const WITHIN_A_PACKAGE: &str = "bin";

    let (Some(name), Some(folder)) = (program.file_name(), program.parent()) else {
        return false;
    };
    let is_of_a_package = folder.ends_with(WITHIN_A_PACKAGE)
        && folder.parent().and_then(Path::parent) == Some(Path::new(STORE));

    NAMES.iter().any(|known| name == *known)
        && (is_of_a_package || FOLDERS.iter().any(|known| folder == Path::new(known)))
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
    let mounts = |told: &Path| fs::metadata(told.join("ns/mnt")).map(|mounts| mounts.ino());

    mounts(told)
        .is_ok_and(|theirs| mounts(Path::new("/proc/self")).is_ok_and(|ours| ours == theirs))
}

fn flatpak_in(about: &str) -> Option<String> {
    about
        .lines()
        .skip_while(|line| line.trim() != "[Application]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .find_map(|line| line.strip_prefix("name="))
        .map(|name| format!("{FLATPAK}{}", name.trim()))
}

fn named(program: &Path) -> String {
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

    INTERPRETERS.contains(&name)
}

fn script_in(words: &str, folder: &Path) -> Option<String> {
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
    const HAVE_NO_FILE: [&str; 10] = [
        "-C", "-E", "-c", "-e", "-ec", "-lc", "-m", "-p", "--eval", "--print",
    ];

    let mut words = words.split('\0').skip(1).filter(|word| !word.is_empty());

    while let Some(word) = words.next() {
        if HAVE_NO_FILE.contains(&word) {
            return None;
        }

        if TAKE_THE_NEXT.contains(&word) {
            words.next();
        } else if !word.starts_with('-') {
            return Some(format!("{SCRIPT}{}", whole(&folder.join(word)).display()));
        }
    }

    None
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
        path::Path,
        process::{Child, Command, Stdio},
        thread,
        time::{Duration, Instant},
    };

    use super::{
        flatpak_in, is_an_interpreter, is_in_our_mounts, is_the_portal, is_the_screen_reader,
        is_where_a_screen_reader_is_installed, is_where_the_portal_is_installed, named,
        of_a_process, script_in,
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
    fn a_script_that_only_calls_itself_orca_is_not_the_screen_reader() {
        let folder = std::env::temp_dir().join(format!("vde-orca-{}", std::process::id()));
        let pretends = folder.join("orca");

        fs::create_dir_all(&folder).unwrap();
        fs::write(&pretends, "read answer\n").unwrap();

        let mut child = Command::new("/bin/sh")
            .arg(&pretends)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);

        while of_a_process(child.id()) != Some(format!("script:{}", pretends.display())) {
            assert!(Instant::now() < deadline, "the script did not begin");

            thread::sleep(Duration::from_millis(10));
        }

        let is_believed = is_the_screen_reader(child.id());

        child.kill().unwrap();
        child.wait().unwrap();
        fs::remove_dir_all(folder).unwrap();

        assert!(!is_believed);
        assert!(!is_the_screen_reader(std::process::id()));
        assert!(!is_the_screen_reader(u32::MAX));
    }

    #[test]
    fn a_screen_reader_is_looked_for_where_distributions_install_it() {
        for program in [
            "/usr/bin/orca",
            "/usr/local/bin/orca",
            "/nix/store/0c4n-orca-48.1/bin/orca",
            "/nix/store/0c4n-orca-48.1/bin/.orca-wrapped",
        ] {
            assert!(
                is_where_a_screen_reader_is_installed(Path::new(program)),
                "{program}"
            );
        }

        for program in [
            "/tmp/orca",
            "/tmp/usr/bin/orca",
            "/home/ada/.local/bin/orca",
            "/usr/bin/orca-something",
            "/usr/lib/orca",
            "/nix/store/orca",
            "/nix/store/0c4n-orca/share/bin/orca",
            "flatpak:org.gnome.Orca",
        ] {
            assert!(
                !is_where_a_screen_reader_is_installed(Path::new(program)),
                "{program}"
            );
        }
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
                script_in(words, Path::new("/home")),
                name.map(|name| format!("script:{name}")),
                "{words:?}"
            );
        }
    }
}
