use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use vde_vt::laid_bare;

use crate::{asked::Start, remote::Connection, shell::is_here, words};

const SCP: &str = "scp";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    Send {
        files: Vec<PathBuf>,
        to: Option<String>,
    },
    Fetch {
        path: String,
        into: PathBuf,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transfer {
    pub connection: Connection,
    pub what: What,
}

impl Transfer {
    pub fn start(self) -> Start {
        let command = [SCP.into()].into_iter().chain(self.arguments()).collect();

        Start {
            folder: self.connection.folder.clone(),
            command,
            reaches: Some(self.connection.name.clone()),
            transfer: Some(Box::new(self)),
            ..Start::default()
        }
    }

    fn arguments(&self) -> Vec<OsString> {
        let mut arguments: Vec<OsString> = ["-s", "-r"].map(Into::into).to_vec();

        arguments.extend(self.connection.options_of_a_transfer());
        arguments.push("--".into());

        match &self.what {
            What::Send { files, to } => {
                arguments.extend(files.iter().map(|file| file.clone().into_os_string()));
                arguments.push(self.there(&as_a_folder(to.as_deref())));
            }

            What::Fetch { path, into } => {
                arguments.push(self.there(&taken_as_it_is(from_home(path))));
                arguments.push(into.clone().into_os_string());
            }
        }

        arguments
    }

    fn there(&self, path: &str) -> OsString {
        self.connection.place_of(path).into()
    }

    pub fn title(&self) -> String {
        match &self.what {
            What::Send { files, .. } => words::sending(told(files)),
            What::Fetch { path, .. } => words::downloading(name_in(path)),
        }
    }

    pub fn done(&self) -> String {
        match &self.what {
            What::Send { files, .. } => words::sent(self.connection.address.as_str(), told(files)),
            What::Fetch { into, .. } => words::saved(laid_bare(&shown(into))),
        }
    }

    pub fn failed(&self) -> String {
        match &self.what {
            What::Send { files, .. } => {
                words::not_sent(self.connection.address.as_str(), told(files))
            }

            What::Fetch { path, .. } => words::not_downloaded(name_in(path)),
        }
    }

    pub fn counts_one_thing(&self) -> bool {
        match &self.what {
            What::Send { files, .. } => matches!(&files[..], [file] if file.is_file()),
            What::Fetch { path, .. } => !path.ends_with('/'),
        }
    }
}

pub fn told(files: &[PathBuf]) -> String {
    match files {
        [file] => name_in(&file.to_string_lossy()),
        files => words::several_files(files.len()),
    }
}

fn shown(path: &Path) -> String {
    let in_the_home = std::env::home_dir()
        .and_then(|home| Some(Path::new("~").join(path.strip_prefix(home).ok()?)));

    in_the_home
        .as_deref()
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

pub fn name_in(path: &str) -> String {
    laid_bare(last_part(path))
}

fn last_part(path: &str) -> &str {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default()
}

pub fn joined(folder: Option<&str>, path: &str) -> String {
    if path.starts_with(['/', '~']) {
        return path.to_owned();
    }

    let path = path.trim_start_matches("./");

    match folder {
        Some(folder) => format!("{}/{path}", folder.trim_end_matches('/')),
        None => path.to_owned(),
    }
}

pub fn folder_in_a_title(title: &str) -> Option<&str> {
    let (who, path) = title.trim().split_once(':')?;
    let path = path.trim();
    let (_, computer) = who.split_once('@')?;

    let is_a_prompt_there = !who.contains(char::is_whitespace) && !is_here(computer);

    (is_a_prompt_there && path.starts_with(['/', '~'])).then_some(path)
}

pub fn percent_in(line: &str) -> Option<u8> {
    let (before, _) = line.split_once('%')?;

    before
        .rsplit(char::is_whitespace)
        .next()?
        .parse()
        .ok()
        .filter(|percent| *percent <= 100)
}

fn from_home(path: &str) -> &str {
    if path == "~" {
        return "";
    }

    path.strip_prefix("~/").unwrap_or(path)
}

fn as_a_folder(folder: Option<&str>) -> String {
    match from_home(folder.unwrap_or_default()).trim_end_matches('/') {
        "" if folder.is_some_and(|folder| folder.starts_with('/')) => "/".to_owned(),
        "" => String::new(),
        folder => format!("{folder}/"),
    }
}

fn taken_as_it_is(path: &str) -> String {
    let mut taken = String::with_capacity(path.len());

    for letter in path.chars() {
        if "*?[]{}\\".contains(letter) {
            taken.push('\\');
        }

        taken.push(letter);
    }

    taken
}

pub fn free_place(folder: &Path, path: &str, taken: &[PathBuf]) -> Option<PathBuf> {
    const LONGEST_NAME: usize = 120;
    const MOST_TRIED: usize = 1000;

    fs::create_dir_all(folder).ok()?;

    let name: String = last_part(path)
        .chars()
        .filter(|letter| !letter.is_control())
        .take(LONGEST_NAME)
        .collect();
    let name = name.trim_start_matches(['.', '~']);
    let name = if name.is_empty() { "download" } else { name };

    let (stem, ending) = match name.rsplit_once('.') {
        Some((stem, ending)) if !stem.is_empty() => (stem, format!(".{ending}")),
        _ => (name, String::new()),
    };

    (1..=MOST_TRIED)
        .map(|count| match count {
            1 => folder.join(name),
            count => folder.join(format!("{stem} ({count}){ending}")),
        })
        .find(|place| !taken.contains(place) && place.symlink_metadata().is_err())
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::PathBuf, process};

    use super::{
        Transfer, What, folder_in_a_title, free_place, joined, percent_in, taken_as_it_is,
    };
    use crate::remote::tests::made_by;

    fn arguments(what: What, line: &str) -> Vec<String> {
        let transfer = Transfer {
            connection: made_by(line),
            what,
        };

        transfer
            .start()
            .command
            .into_iter()
            .map(|word| word.into_string().unwrap())
            .collect()
    }

    #[test]
    fn files_go_to_the_folder_by_the_options_of_the_connection() {
        let send = What::Send {
            files: vec![PathBuf::from("/tmp/-a b"), PathBuf::from("/tmp/c:d")],
            to: Some("~/src".to_owned()),
        };

        assert_eq!(
            arguments(send, "ssh -A -p 2222 -i key -l me -L 80:x:80 box"),
            [
                "scp",
                "-s",
                "-r",
                "-o",
                "Port=2222",
                "-i",
                "key",
                "-o",
                "User=me",
                "--",
                "/tmp/-a b",
                "/tmp/c:d",
                "box:src/"
            ]
        );
    }

    #[test]
    fn what_is_fetched_is_one_path_and_no_pattern() {
        let fetch = What::Fetch {
            path: "/srv/a*[1].log; reboot".to_owned(),
            into: PathBuf::from("/home/me/Downloads/a.log"),
        };

        assert_eq!(
            arguments(fetch, "ssh me@::1")[3..],
            [
                "--",
                "me@[::1]:/srv/a\\*\\[1\\].log; reboot",
                "/home/me/Downloads/a.log"
            ]
        );
        assert_eq!(taken_as_it_is("~/a"), "~/a");
    }

    #[test]
    fn a_folder_is_read_out_of_the_title_of_a_prompt_alone() {
        assert_eq!(folder_in_a_title("me@box: ~/src"), Some("~/src"));
        assert_eq!(folder_in_a_title("me@box:/srv"), Some("/srv"));

        for other in [
            "box: ~/src",
            "me@localhost: ~/src",
            "note to me@x: /a",
            "me@box: vim",
            "12:30",
        ] {
            assert_eq!(folder_in_a_title(other), None, "{other}");
        }
    }

    #[test]
    fn a_path_is_found_from_the_folder_it_was_seen_in() {
        assert_eq!(joined(Some("~/src/"), "./a.txt"), "~/src/a.txt");
        assert_eq!(joined(Some("/srv"), "/etc/hosts"), "/etc/hosts");
        assert_eq!(joined(None, "a.txt"), "a.txt");
    }

    #[test]
    fn how_far_it_is_stands_in_the_line_that_is_written() {
        let line = "lake.tar     42%  120MB  11.2MB/s   00:12 ETA";

        assert_eq!(percent_in(line), Some(42));
        assert_eq!(percent_in("100% of it   100%  1KB"), Some(100));
        assert_eq!(percent_in("me@box's password:"), None);
        assert_eq!(percent_in("a 700% b"), None);
    }

    #[test]
    fn a_download_replaces_nothing_and_stays_in_its_folder() {
        let folder = env::temp_dir().join(format!("vde-terminal-fetch-{}", process::id()));

        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("a.tar.gz"), "").unwrap();

        let place = |path: &str| {
            let place = free_place(&folder, path, &[folder.join("b.log")]).unwrap();

            assert_eq!(place.parent(), Some(folder.as_path()));

            place.file_name().unwrap().to_str().unwrap().to_owned()
        };

        assert_eq!(place("/srv/a.tar.gz"), "a.tar (2).gz");
        assert_eq!(place("/srv/b.log"), "b (2).log");
        assert_eq!(place("/srv/.."), "download");
        assert_eq!(place("/srv/.bashrc"), "bashrc");
        assert_eq!(place("logs/"), "logs");

        fs::remove_dir_all(&folder).unwrap();
    }
}
