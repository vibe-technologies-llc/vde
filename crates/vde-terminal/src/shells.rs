use std::{fs, path::Path, sync::LazyLock};

pub fn installed() -> &'static [(String, String)] {
    static INSTALLED: LazyLock<Vec<(String, String)>> = LazyLock::new(|| {
        let listed = fs::read_to_string("/etc/shells").unwrap_or_default();

        named_in(&listed, |path| Path::new(path).is_file())
    });

    &INSTALLED
}

pub fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn named_in(listed: &str, is_there: impl Fn(&str) -> bool) -> Vec<(String, String)> {
    const NO_SHELLS: [&str; 4] = [
        "git-shell",
        "nologin",
        "false",
        "systemd-home-fallback-shell",
    ];

    let mut shells: Vec<(String, String)> = Vec::new();

    for path in listed.lines().map(str::trim) {
        let name = name_of(path);
        let is_known = shells.iter().any(|(known, _)| known == name);

        if path.starts_with('/') && !is_known && !NO_SHELLS.contains(&name) && is_there(path) {
            shells.push((name.to_owned(), path.to_owned()));
        }
    }

    shells
}

#[cfg(test)]
mod tests {
    use super::named_in;

    #[test]
    fn each_shell_that_is_there_is_offered_once() {
        let listed = "# shells\n\n/bin/sh\n/bin/bash\n/usr/bin/bash\n/usr/bin/git-shell\n/usr/bin/fish\n/opt/gone\n";
        let shells = named_in(listed, |path| path != "/opt/gone");

        assert_eq!(
            shells,
            [
                ("sh", "/bin/sh"),
                ("bash", "/bin/bash"),
                ("fish", "/usr/bin/fish")
            ]
            .map(|(name, path)| (name.to_owned(), path.to_owned()))
        );
    }
}
