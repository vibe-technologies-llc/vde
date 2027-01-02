use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

use crate::waiting::ended_within;

pub fn that_brings(library: &str, is_of_32_bits: bool) -> Option<String> {
    let of_pacman = || {
        let is_kept = has_a_file("/var/lib/pacman/sync", ".files");

        is_kept
            .then(|| said_by("pacman", &["-F", "--machinereadable", library]))
            .flatten()
            .and_then(|said| told_by_pacman(&said, library, is_of_32_bits))
    };
    let of_pkgfile = || {
        let is_kept = has_a_file("/var/cache/pkgfile", "");

        is_kept
            .then(|| said_by("pkgfile", &["--verbose", library]))
            .flatten()
            .and_then(|said| told_by_pkgfile(&said, library, is_of_32_bits))
    };

    of_pacman().or_else(of_pkgfile)
}

fn has_a_file(folder: &str, ending: &str) -> bool {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .any(|file| file.file_name().to_string_lossy().ends_with(ending))
}

fn said_by(program: &str, words: &[&str]) -> Option<String> {
    const PATIENCE: Duration = Duration::from_secs(3);

    let mut asked = Command::new(program)
        .args(words)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;

    if ended_within(&mut asked, PATIENCE).is_none() {
        let _ = asked.kill();
    }

    let said = asked.wait_with_output().ok()?;

    String::from_utf8(said.stdout).ok()
}

fn told_by_pacman(said: &str, library: &str, is_of_32_bits: bool) -> Option<String> {
    said.lines().find_map(|line| {
        let mut parts = line.split('\0').skip(1);

        let package = parts.next()?;
        let file = parts.nth(1)?;

        is_where_libraries_lie(file, library, is_of_32_bits).then(|| package.to_owned())
    })
}

fn told_by_pkgfile(said: &str, library: &str, is_of_32_bits: bool) -> Option<String> {
    said.lines().find_map(|line| {
        let (told, file) = line.split_once('\t')?;
        let (_, package) = told.split_whitespace().next()?.split_once('/')?;

        is_where_libraries_lie(file, library, is_of_32_bits).then(|| package.to_owned())
    })
}

fn is_where_libraries_lie(file: &str, library: &str, is_of_32_bits: bool) -> bool {
    let folder = if is_of_32_bits {
        "usr/lib32"
    } else {
        "usr/lib"
    };

    Path::new(file.trim_start_matches('/')) == Path::new(folder).join(library)
}

#[cfg(test)]
mod tests {
    use super::{told_by_pacman, told_by_pkgfile};

    const LIBRARY: &str = "libgtk-x11-2.0.so.0";

    #[test]
    fn the_package_of_a_library_is_the_one_that_has_it_where_the_loader_looks() {
        let of_pacman = [
            ["extra", "scratch", "1-1", "opt/scratch/libgtk-x11-2.0.so.0"],
            ["extra", "gtk2", "2.24.33-5", "usr/lib/libgtk-x11-2.0.so.0"],
            [
                "multilib",
                "lib32-gtk2",
                "2.24.33-5",
                "usr/lib32/libgtk-x11-2.0.so.0",
            ],
        ]
        .map(|parts| parts.join("\0"))
        .join("\n");
        let of_pkgfile = "extra/scratch 1-1\t/opt/scratch/libgtk-x11-2.0.so.0\n\
                          extra/gtk2 2.24.33-5\t/usr/lib/libgtk-x11-2.0.so.0\n\
                          multilib/lib32-gtk2 2.24.33-5\t/usr/lib32/libgtk-x11-2.0.so.0\n";

        for (is_of_32_bits, package) in [(false, "gtk2"), (true, "lib32-gtk2")] {
            let package = Some(package.to_owned());

            assert_eq!(told_by_pacman(&of_pacman, LIBRARY, is_of_32_bits), package);
            assert_eq!(told_by_pkgfile(of_pkgfile, LIBRARY, is_of_32_bits), package);
        }

        for said in ["", "error: no database\n", "extra\0gtk2\n"] {
            assert_eq!(told_by_pacman(said, LIBRARY, false), None);
            assert_eq!(told_by_pkgfile(said, LIBRARY, false), None);
        }
    }
}
