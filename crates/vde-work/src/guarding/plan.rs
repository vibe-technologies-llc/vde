use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
};

pub const OWN_NAME: &str = "90-vde.conf";

const FOLDERS: [&str; 5] = [
    "etc/sysctl.d",
    "run/sysctl.d",
    "usr/local/lib/sysctl.d",
    "usr/lib/sysctl.d",
    "lib/sysctl.d",
];

#[derive(Debug, PartialEq, Eq)]
pub struct Line {
    pub path: String,
    pub value: Option<String>,
}

#[derive(Debug)]
pub struct Said {
    pub file: PathBuf,
    pub line: Line,
}

#[derive(Debug, Default)]
pub struct Plan {
    said: Vec<Said>,
}

impl Plan {
    pub fn below(root: &Path) -> Self {
        Self::of(files_below(root))
    }

    pub fn with_ours_as(root: &Path, ours: String) -> Self {
        let mut files = files_below(root);

        files.insert(
            OWN_NAME.into(),
            (Path::new("/").join(FOLDERS[0]).join(OWN_NAME), ours),
        );
        Self::of(files)
    }

    fn of(files: BTreeMap<OsString, (PathBuf, String)>) -> Self {
        let said = files
            .into_values()
            .flat_map(|(file, text)| {
                lines_of(&text)
                    .into_iter()
                    .map(move |line| Said {
                        file: file.clone(),
                        line,
                    })
                    .collect::<Vec<_>>()
            })
            .collect();

        Self { said }
    }

    pub fn winner(&self, path: &str) -> Option<&Said> {
        let last =
            |wins: &dyn Fn(&str) -> bool| self.said.iter().rfind(|said| wins(&said.line.path));

        last(&|said| said == path)
            .or_else(|| last(&|said| is_like(said.as_bytes(), path.as_bytes())))
    }

    pub fn value(&self, path: &str) -> Option<i64> {
        self.winner(path)?.line.value.as_ref()?.parse().ok()
    }
}

pub fn lines_of(text: &str) -> Vec<Line> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with(['#', ';']))
        .filter_map(|line| {
            let (may_fail, line) = line
                .strip_prefix('-')
                .map_or((false, line), |line| (true, line));

            match line.split_once('=') {
                Some((key, value)) => Some(Line {
                    path: path_of(key.trim()),
                    value: Some(value.trim().to_owned()),
                }),

                None => may_fail.then(|| Line {
                    path: path_of(line.trim()),
                    value: None,
                }),
            }
        })
        .collect()
}

fn path_of(key: &str) -> String {
    let is_dotted = key
        .find(['.', '/'])
        .is_some_and(|first| key[first..].starts_with('.'));

    if !is_dotted {
        return key.trim_start_matches('/').to_owned();
    }

    key.chars()
        .map(|letter| match letter {
            '.' => '/',
            '/' => '.',
            other => other,
        })
        .collect()
}

fn is_like(pattern: &[u8], name: &[u8]) -> bool {
    match (pattern.split_first(), name.split_first()) {
        (None, None) => true,

        (Some((b'*', rest)), _) => {
            is_like(rest, name)
                || name
                    .split_first()
                    .is_some_and(|(letter, after)| *letter != b'/' && is_like(pattern, after))
        }

        (Some((b'?', rest)), Some((letter, after))) => *letter != b'/' && is_like(rest, after),
        (Some((wanted, rest)), Some((letter, after))) => wanted == letter && is_like(rest, after),
        _ => false,
    }
}

fn files_below(root: &Path) -> BTreeMap<OsString, (PathBuf, String)> {
    let mut files = BTreeMap::new();

    for folder in FOLDERS {
        let found = fs::read_dir(root.join(folder))
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.file_name())
            .filter(|name| Path::new(name).extension() == Some(OsStr::new("conf")));

        for name in found {
            let file = Path::new("/").join(folder).join(&name);
            let text = || fs::read_to_string(root.join(folder).join(&name)).unwrap_or_default();

            files.entry(name.clone()).or_insert_with(|| (file, text()));
        }
    }

    files
}

#[cfg(test)]
mod tests {
    use super::{Line, is_like, lines_of};

    #[test]
    fn a_line_is_read_with_dots_or_slashes_and_without_a_value_where_it_only_leaves_out() {
        let line = |path: &str, value: Option<&str>| Line {
            path: path.to_owned(),
            value: value.map(str::to_owned),
        };

        assert_eq!(
            lines_of(
                "# no\n; no\n\nkernel.sysrq=16\n -net/ipv4/conf/eth0.1/rp_filter = 2 \n\
                 net.ipv4.conf.eth0/1.rp_filter = 1\n-net.ipv4.conf.lo.rp_filter\nnothing\n"
            ),
            [
                line("kernel/sysrq", Some("16")),
                line("net/ipv4/conf/eth0.1/rp_filter", Some("2")),
                line("net/ipv4/conf/eth0.1/rp_filter", Some("1")),
                line("net/ipv4/conf/lo/rp_filter", None),
            ]
        );
    }

    #[test]
    fn a_star_stands_for_one_name_and_never_for_a_folder_more() {
        for (pattern, name, is_meant) in [
            ("a/*/c", "a/b/c", true),
            ("a/*/c", "a/b/b/c", false),
            ("a/b*", "a/b", true),
            ("a/?", "a/b", true),
            ("a/?", "a/", false),
            ("a", "ab", false),
        ] {
            assert_eq!(
                is_like(pattern.as_bytes(), name.as_bytes()),
                is_meant,
                "{pattern} {name}"
            );
        }
    }
}
