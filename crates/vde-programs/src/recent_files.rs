use std::{
    env,
    fs::{self, Permissions},
    io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use jiff::Timestamp;
use vde_config::{Settings, state_file};
use vde_core::{address_of, path_of};

use crate::{entry::Entry, folders::said, mimes::Mimes, used::written_whole};

const FORGOTTEN: &str = "recent-files-were-cleared";
const BEGINS: &str = "<bookmark ";
const ENDS: &str = "</bookmark>";
const ENDS_ALL: &str = "</xbel>";
const NOTHING: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
    "<xbel version=\"1.0\"\n",
    "      xmlns:bookmark=\"http://www.freedesktop.org/standards/desktop-bookmarks\"\n",
    "      xmlns:mime=\"http://www.freedesktop.org/standards/shared-mime-info\"\n",
    ">\n</xbel>\n",
);

pub struct RecentFiles;

struct Opened<'a> {
    path: &'a Path,
    mime: &'a str,
    by: &'a Entry,
    at: String,
}

impl RecentFiles {
    pub fn opened() -> Vec<(SystemTime, PathBuf)> {
        place()
            .and_then(|path| written_at(&path).ok())
            .map(|said| opened_in(&said))
            .unwrap_or_default()
    }

    pub fn were_forgotten_at() -> Option<SystemTime> {
        fs::metadata(state_file(FORGOTTEN)?).ok()?.modified().ok()
    }

    pub fn forget() -> io::Result<()> {
        if let Some(marker) = state_file(FORGOTTEN) {
            if let Some(folder) = marker.parent() {
                fs::create_dir_all(folder)?;
            }

            fs::write(marker, "")?;
        }

        match place() {
            Some(path) if path.exists() => written_to_oneself(&path, NOTHING),
            _ => Ok(()),
        }
    }

    pub fn remember(files: &[PathBuf], by: &Entry) {
        let files: Vec<&PathBuf> = files.iter().filter(|path| is_told(path)).collect();
        let is_wanted = Settings::load().unwrap_or_default().start.recent_files;

        let Some(place) = place().filter(|_| is_wanted && !files.is_empty()) else {
            return;
        };
        let Ok(mut said) = written_at(&place) else {
            return;
        };
        let (mimes, at) = (Mimes::load(), now());

        for path in files {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let opened = Opened {
                path,
                mime: mimes.of_a_name(&name).unwrap_or("application/octet-stream"),
                by,
                at: at.clone(),
            };

            let Some(with_it) = opened.noted_in(&said) else {
                return;
            };

            said = with_it;
        }

        let _ = written_to_oneself(&place, &said);
    }
}

impl Opened<'_> {
    fn noted_in(&self, said: &str) -> Option<String> {
        let address = escaped(&address_of(self.path));
        let named = format!("href=\"{address}\"");

        let known = said.match_indices(BEGINS).find_map(|(from, _)| {
            let head = &said[from..from + said[from..].find('>')?];

            head.contains(&named).then_some((from, head))
        });

        if let Some((from, head)) = known {
            let anew = ["modified", "visited"]
                .into_iter()
                .fold(head.to_owned(), |head, name| with(&head, name, &self.at));

            return Some(format!(
                "{}{anew}{}",
                &said[..from],
                &said[from + head.len()..]
            ));
        }

        let at = said.rfind(ENDS_ALL)?;
        let (before, after) = said.split_at(at);

        Some(format!(
            "{}{}{after}",
            without_the_oldest(before),
            self.written(&address)
        ))
    }

    fn written(&self, address: &str) -> String {
        let Self { mime, by, at, .. } = self;
        let (name, command) = (escaped(&by.name), escaped(&format!("'{}'", by.command)));

        format!(
            "  <bookmark href=\"{address}\" added=\"{at}\" modified=\"{at}\" visited=\"{at}\">\n    \
             <info>\n      \
             <metadata owner=\"http://freedesktop.org\">\n        \
             <mime:mime-type type=\"{mime}\"/>\n        \
             <bookmark:applications>\n          \
             <bookmark:application name=\"{name}\" exec=\"{command}\" modified=\"{at}\" count=\"1\"/>\n        \
             </bookmark:applications>\n      \
             </metadata>\n    \
             </info>\n  \
             {ENDS}\n"
        )
    }
}

fn is_told(path: &Path) -> bool {
    const PASSING: [&str; 4] = ["/tmp", "/var/tmp", "/dev/shm", "/run"];

    let is_passing = path.starts_with(env::temp_dir())
        || PASSING
            .iter()
            .any(|folder| path.starts_with(folder) && !path.starts_with("/run/media"));
    let is_hidden = path
        .iter()
        .any(|part| part.to_string_lossy().starts_with('.'));

    path.is_absolute() && !is_hidden && !is_passing && path.is_file()
}

fn now() -> String {
    let now = Timestamp::now();

    Timestamp::from_microsecond(now.as_microsecond())
        .unwrap_or(now)
        .to_string()
}

fn place() -> Option<PathBuf> {
    said("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
        .or_else(|| Some(env::home_dir()?.join(".local/share")))
        .map(|folder| folder.join("recently-used.xbel"))
}

fn written_at(path: &Path) -> io::Result<String> {
    const LARGEST: u64 = 8 * 1024 * 1024;

    match fs::metadata(path) {
        Ok(about) if about.len() > LARGEST => Err(io::ErrorKind::FileTooLarge.into()),
        Ok(_) => fs::read_to_string(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(NOTHING.to_owned()),
        Err(error) => Err(error),
    }
}

fn written_to_oneself(path: &Path, text: &str) -> io::Result<()> {
    const FOR_ONESELF: u32 = 0o600;

    written_whole(path, text)?;
    fs::set_permissions(path, Permissions::from_mode(FOR_ONESELF))
}

fn opened_in(said: &str) -> Vec<(SystemTime, PathBuf)> {
    said.split(BEGINS)
        .skip(1)
        .filter_map(|bookmark| {
            let (head, _) = bookmark.split_once('>')?;
            let path = path_of(&plain(said_of(head, "href")?)).filter(|path| path.is_absolute())?;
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

fn with(head: &str, name: &str, value: &str) -> String {
    let named = format!("{name}=\"");

    match head.split_once(&named) {
        Some((before, after)) => {
            let rest = after.split_once('"').map_or("", |(_, rest)| rest);

            format!("{before}{named}{value}\"{rest}")
        }

        None => format!("{BEGINS}{named}{value}\" {}", &head[BEGINS.len()..]),
    }
}

fn without_the_oldest(said: &str) -> String {
    const MOST_KEPT: usize = 1000;

    let oldest = || {
        let from = said.find(BEGINS)?;
        let to = from + said[from..].find(ENDS)? + ENDS.len();

        Some(format!("{}{}", &said[..from], said[to..].trim_start()))
    };

    if said.matches(BEGINS).count() < MOST_KEPT {
        said.to_owned()
    } else {
        oldest().unwrap_or_else(|| said.to_owned())
    }
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('\'', "&apos;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn plain(text: &str) -> String {
    text.replace("&apos;", "'")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{BEGINS, NOTHING, Opened, is_told, opened_in};
    use crate::entry::Entry;

    fn noted(said: &str, path: &str, at: &str) -> String {
        let by = Entry::of_a_command("Notes & \"more\"".to_owned(), "notes %f".to_owned());

        Opened {
            path: Path::new(path),
            mime: "text/plain",
            by: &by,
            at: at.to_owned(),
        }
        .noted_in(said)
        .unwrap()
    }

    fn paths(said: &str) -> Vec<String> {
        opened_in(said)
            .into_iter()
            .map(|(_, path)| path.display().to_string())
            .collect()
    }

    #[test]
    fn a_file_that_was_opened_is_written_down_and_read_back_whatever_its_name_is() {
        let names = [
            "/home/ada/Zoë & Bob's \"plan\" <1>.txt",
            "/home/ada/100%.txt",
        ];
        let said = names.iter().fold(NOTHING.to_owned(), |said, name| {
            noted(&said, name, "2026-01-01T10:00:00.5Z")
        });

        assert_eq!(paths(&said), names);
        assert!(said.ends_with("</xbel>\n"));
        assert!(said.contains("name=\"Notes &amp; &quot;more&quot;\""));
    }

    #[test]
    fn a_file_that_was_known_keeps_what_others_said_of_it_and_is_told_to_be_opened_anew() {
        let known = "<xbel><bookmark href=\"file:///srv/a.txt\" added=\"2001-01-01T00:00:00Z\" \
                     visited=\"2001-01-01T00:00:00Z\"><info>theirs</info></bookmark></xbel>";
        let said = noted(known, "/srv/a.txt", "2026-01-01T10:00:00Z");
        let (when, _) = &opened_in(&said)[0];

        assert_eq!(paths(&said), ["/srv/a.txt"]);
        assert!(said.contains("added=\"2001-01-01T00:00:00Z\""));
        assert!(said.contains("modified=\"2026-01-01T10:00:00Z\""));
        assert!(said.contains("<info>theirs</info>"));
        assert_eq!(
            when.duration_since(std::time::SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_secs(),
            1_767_261_600
        );
    }

    #[test]
    fn what_lies_in_a_passing_place_is_never_noted() {
        let passing = std::env::temp_dir().join(format!("recent-{}", std::process::id()));

        std::fs::write(&passing, "").unwrap();

        assert!(!is_told(&passing));
        assert!(is_told(Path::new("/etc/passwd")));
        assert!(!is_told(Path::new("/etc")));

        std::fs::remove_file(passing).unwrap();
    }

    #[test]
    fn the_oldest_goes_once_there_are_very_many_and_what_is_broken_is_left_alone() {
        let many = (0..1000).fold(NOTHING.to_owned(), |said, place| {
            noted(&said, &format!("/srv/{place}"), "2026-01-01T10:00:00Z")
        });
        let said = noted(&many, "/srv/new", "2026-01-01T10:00:00Z");
        let known = paths(&said);

        assert_eq!(said.matches(BEGINS).count(), 1000);
        assert_eq!(known.first().unwrap(), "/srv/1");
        assert_eq!(known.last().unwrap(), "/srv/new");

        let by = Entry::of_a_command("a".to_owned(), "a".to_owned());
        let opened = Opened {
            path: Path::new("/srv/a"),
            mime: "text/plain",
            by: &by,
            at: String::new(),
        };

        assert_eq!(opened.noted_in("<xbel><bookmark"), None);
    }
}
