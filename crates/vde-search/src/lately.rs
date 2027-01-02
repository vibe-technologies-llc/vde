use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use vde_programs::RecentFiles;

use crate::files::{OwnFile, own_roots};

pub fn used_lately(most: usize) -> Vec<OwnFile> {
    used_lately_and_when(most)
        .into_iter()
        .map(|(_, file)| file)
        .collect()
}

pub fn used_lately_and_when(most: usize) -> Vec<(SystemTime, OwnFile)> {
    let opened = RecentFiles::opened();
    let forgotten = RecentFiles::were_forgotten_at();
    let changed = changed_in(&own_roots())
        .into_iter()
        .filter(|(when, _)| forgotten.is_none_or(|forgotten| *when > forgotten));

    newest(opened.into_iter().chain(changed), most)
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

fn newest(
    files: impl Iterator<Item = (SystemTime, PathBuf)>,
    most: usize,
) -> Vec<(SystemTime, OwnFile)> {
    let mut latest: HashMap<PathBuf, SystemTime> = HashMap::new();

    for (when, path) in files {
        let known = latest.entry(path).or_insert(when);

        *known = when.max(*known);
    }

    let mut all: Vec<(PathBuf, SystemTime)> = latest.into_iter().collect();

    all.sort_by(|one, other| other.1.cmp(&one.1).then_with(|| one.0.cmp(&other.0)));
    all.into_iter()
        .filter_map(|(path, when)| Some((when, shown(path)?)))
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

    use super::{changed_in, newest};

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

        let later = SystemTime::now() + Duration::from_secs(60);
        let opened = [(later, file("old.txt")), (later, file("gone.txt"))];
        let changed = changed_in(std::slice::from_ref(&folder));

        let names: Vec<String> = newest(opened.into_iter().chain(changed), 5)
            .into_iter()
            .map(|(_, file)| file.name)
            .collect();

        assert_eq!(names, ["old.txt", "new one.txt"]);

        fs::remove_dir_all(folder).unwrap();
    }
}
