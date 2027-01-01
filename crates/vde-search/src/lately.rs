use std::{
    collections::HashMap,
    env, fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use jiff::Timestamp;

use crate::files::{OwnFile, own_roots};

pub fn used_lately(most: usize) -> Vec<OwnFile> {
    let opened = opened_in(&said_by_programs());

    newest(opened.into_iter().chain(changed_in(&own_roots())), most)
}

fn said_by_programs() -> String {
    const LARGEST: u64 = 8 * 1024 * 1024;

    let folder = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .or_else(|| Some(env::home_dir()?.join(".local/share")));

    folder
        .map(|folder| folder.join("recently-used.xbel"))
        .filter(|path| fs::metadata(path).is_ok_and(|about| about.len() <= LARGEST))
        .and_then(|path| fs::read_to_string(path).ok())
        .unwrap_or_default()
}

fn opened_in(said: &str) -> Vec<(SystemTime, PathBuf)> {
    said.split("<bookmark ")
        .skip(1)
        .filter_map(|bookmark| {
            let (head, _) = bookmark.split_once('>')?;
            let path = path_in(said_of(head, "href")?)?;
            let when = ["modified", "visited", "added"]
                .into_iter()
                .filter_map(|name| said_of(head, name)?.parse::<Timestamp>().ok())
                .max()?;

            let since = Duration::from_secs(when.as_second().try_into().ok()?);

            Some((SystemTime::UNIX_EPOCH + since, path))
        })
        .collect()
}

fn said_of<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    let (_, after) = head.split_once(&format!("{name}=\""))?;

    after.split_once('"').map(|(value, _)| value)
}

fn path_in(address: &str) -> Option<PathBuf> {
    let address = address
        .replace("&amp;", "&")
        .replace("&apos;", "'")
        .replace("&quot;", "\"");
    let said = address.strip_prefix("file://")?;
    let mut bytes = Vec::with_capacity(said.len());
    let mut rest = said.as_bytes();

    while let [first, others @ ..] = rest {
        if *first == b'%' {
            let digits = std::str::from_utf8(others.get(..2)?).ok()?;

            bytes.push(u8::from_str_radix(digits, 16).ok()?);
            rest = &others[2..];
        } else {
            bytes.push(*first);
            rest = others;
        }
    }

    let path = PathBuf::from(String::from_utf8(bytes).ok()?);

    path.is_absolute().then_some(path)
}

fn changed_in(folders: &[PathBuf]) -> Vec<(SystemTime, PathBuf)> {
    const MOST_SEEN: usize = 4000;

    folders
        .iter()
        .filter_map(|folder| fs::read_dir(folder).ok())
        .flat_map(|entries| entries.flatten().take(MOST_SEEN))
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect()
}

fn newest(files: impl Iterator<Item = (SystemTime, PathBuf)>, most: usize) -> Vec<OwnFile> {
    let mut latest: HashMap<PathBuf, SystemTime> = HashMap::new();

    for (when, path) in files {
        let known = latest.entry(path).or_insert(when);

        *known = when.max(*known);
    }

    let mut all: Vec<(PathBuf, SystemTime)> = latest.into_iter().collect();

    all.sort_by(|one, other| other.1.cmp(&one.1).then_with(|| one.0.cmp(&other.0)));
    all.into_iter()
        .filter_map(|(path, _)| shown(path))
        .take(most)
        .collect()
}

fn shown(path: PathBuf) -> Option<OwnFile> {
    const STILL_COMING: [&str; 4] = ["part", "crdownload", "download", "tmp"];

    let name = path.file_name()?.to_str()?.to_owned();
    let is_coming = path
        .extension()
        .and_then(|end| end.to_str())
        .is_some_and(|end| STILL_COMING.contains(&end));
    let is_hidden = path
        .iter()
        .any(|part| part.to_str().is_some_and(|part| part.starts_with('.')));

    (!is_coming && !is_hidden && path.is_file()).then(|| OwnFile {
        place: path
            .parent()
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        name,
        path,
    })
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs, process,
        time::{Duration, SystemTime},
    };

    use super::{changed_in, newest, opened_in};

    #[test]
    fn what_was_opened_or_changed_last_comes_first_and_what_is_gone_is_left_out() {
        let folder = env::temp_dir().join(format!("vde-lately-{}", process::id()));
        let file = |name: &str| folder.join(name);

        fs::create_dir_all(&folder).unwrap();

        for (name, age) in [
            ("old.txt", 900),
            ("new one.txt", 300),
            ("coming.part", 1),
            (".hidden", 1),
        ] {
            let made = fs::File::create(file(name)).unwrap();
            let when = SystemTime::now() - Duration::from_secs(age);

            made.set_modified(when).unwrap();
        }

        let said = format!(
            "<xbel><bookmark href=\"file://{0}/old.txt\" added=\"2001-01-01T00:00:00Z\" \
             modified=\"2001-01-01T00:00:00Z\" visited=\"2100-01-01T00:00:00.5Z\">\
             </bookmark><bookmark href=\"file://{0}/new%20one.txt\" \
             visited=\"2001-01-01T00:00:00Z\"/><bookmark href=\"file://{0}/gone.txt\" \
             visited=\"2100-01-02T00:00:00Z\"/><bookmark href=\"https://example.com\" \
             visited=\"2100-01-02T00:00:00Z\"/></xbel>",
            folder.display()
        );

        let opened = opened_in(&said);

        assert_eq!(opened.len(), 3);

        let changed = changed_in(std::slice::from_ref(&folder));
        let names: Vec<String> = newest(opened.into_iter().chain(changed), 5)
            .into_iter()
            .map(|file| file.name)
            .collect();

        assert_eq!(names, ["old.txt", "new one.txt"]);

        fs::remove_dir_all(folder).unwrap();
    }
}
