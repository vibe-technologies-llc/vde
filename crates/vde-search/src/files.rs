use std::{
    collections::VecDeque,
    env, fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use vde_programs::{Mimes, Openers, own_folder};

use crate::{
    error::{Error, Result},
    sought::words_of,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnFile {
    pub name: String,
    pub place: String,
    pub path: PathBuf,
}

#[derive(Debug, Default)]
pub struct Seeker {
    latest: Arc<AtomicU64>,
}

#[derive(Clone, Copy, Debug)]
struct Bounds {
    deepest: usize,
    most_seen: usize,
    longest: Duration,
}

impl OwnFile {
    pub fn is_called(&self, words: &[String]) -> bool {
        let name = self.name.to_lowercase();

        words.iter().all(|word| name.contains(word))
    }
}

impl Seeker {
    pub fn seek(&self, sought: String, told: impl FnOnce(Vec<OwnFile>) + Send + 'static) {
        const SHORTEST: usize = 2;
        const BOUNDS: Bounds = Bounds {
            deepest: 4,
            most_seen: 20_000,
            longest: Duration::from_millis(400),
        };

        let wanted = self.stop();

        if sought.trim().chars().count() < SHORTEST {
            return;
        }

        let latest = Arc::clone(&self.latest);

        thread::spawn(move || {
            let is_wanted = || latest.load(Ordering::Relaxed) == wanted;
            let words = words_of(&sought);

            if let Some(found) = found_in(&own_roots(), &words, BOUNDS, is_wanted) {
                told(found);
            }
        });
    }

    pub fn stop(&self) -> u64 {
        self.latest.fetch_add(1, Ordering::Relaxed) + 1
    }
}

pub fn open(path: &Path, environment: &[(&str, String)]) -> Result<()> {
    let (openers, mimes) = (Openers::load(), Mimes::load());
    let mime = mimes.of_a_file(path);

    let programs = openers.of(&mime, &mimes);
    let program = programs.first().ok_or_else(|| Error::NothingOpens {
        path: path.to_path_buf(),
    })?;

    Ok(vde_programs::open(
        program,
        &[path.to_path_buf()],
        environment,
    )?)
}

pub fn own_roots() -> Vec<PathBuf> {
    const FOLDERS: [(&str, &str); 6] = [
        ("XDG_DESKTOP_DIR", "Desktop"),
        ("XDG_DOCUMENTS_DIR", "Documents"),
        ("XDG_DOWNLOAD_DIR", "Downloads"),
        ("XDG_MUSIC_DIR", "Music"),
        ("XDG_PICTURES_DIR", "Pictures"),
        ("XDG_VIDEOS_DIR", "Videos"),
    ];

    let home = env::home_dir();
    let mut roots: Vec<PathBuf> = Vec::new();

    for (key, usual) in FOLDERS {
        if let Some(root) = own_folder(key, usual)
            && Some(&root) != home.as_ref()
            && !roots.contains(&root)
        {
            roots.push(root);
        }
    }

    roots
}

fn found_in(
    roots: &[PathBuf],
    words: &[String],
    bounds: Bounds,
    is_wanted: impl Fn() -> bool,
) -> Option<Vec<OwnFile>> {
    const MOST_FOUND: usize = 5;

    let began = Instant::now();
    let mut seen = 0;
    let mut found: Vec<(bool, String, OwnFile)> = Vec::new();
    let mut folders: VecDeque<(PathBuf, &Path, usize)> = roots
        .iter()
        .map(|root| (root.clone(), root.as_path(), 1))
        .collect();

    while let Some((folder, root, depth)) = folders.pop_front() {
        if !is_wanted() {
            return None;
        }

        if seen >= bounds.most_seen || began.elapsed() >= bounds.longest {
            break;
        }

        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };

        for entry in entries.flatten().take(bounds.most_seen - seen) {
            seen += 1;

            if !is_wanted() {
                return None;
            }

            let (Ok(kind), Ok(name)) = (entry.file_type(), entry.file_name().into_string()) else {
                continue;
            };

            if name.starts_with('.') {
                continue;
            }

            if kind.is_dir() && depth < bounds.deepest {
                folders.push_back((entry.path(), root, depth + 1));
            } else if kind.is_file() {
                let file = OwnFile {
                    place: place_of(&folder, root),
                    path: entry.path(),
                    name,
                };

                if file.is_called(words) {
                    let lower = file.name.to_lowercase();
                    let is_inside = !words.first().is_some_and(|word| lower.starts_with(word));

                    found.push((is_inside, lower, file));
                }
            }
        }
    }

    found.sort_by(|one, other| (one.0, &one.1).cmp(&(other.0, &other.1)));

    Some(
        found
            .into_iter()
            .take(MOST_FOUND)
            .map(|(.., file)| file)
            .collect(),
    )
}

fn place_of(folder: &Path, root: &Path) -> String {
    let above = root.parent().unwrap_or(root);

    folder
        .strip_prefix(above)
        .unwrap_or(folder)
        .display()
        .to_string()
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, env, fs, os::unix::fs::symlink, path::PathBuf, process, time::Duration};

    use super::{Bounds, OwnFile, found_in, words_of};

    const AMPLE: Bounds = Bounds {
        deepest: 4,
        most_seen: 1000,
        longest: Duration::from_secs(60),
    };

    fn scratch(name: &str) -> PathBuf {
        let folder = env::temp_dir().join(format!("vde-own-files-{name}-{}", process::id()));
        let _ = fs::remove_dir_all(&folder);

        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn names(found: Option<Vec<OwnFile>>) -> Vec<String> {
        found.unwrap().into_iter().map(|file| file.name).collect()
    }

    #[test]
    fn files_are_found_below_the_own_folders_but_not_hidden_ones_nor_through_links() {
        let home = scratch("found");
        let documents = home.join("Documents");
        let elsewhere = home.join("elsewhere");

        for folder in ["Documents/trips", "Documents/.kept", "elsewhere"] {
            fs::create_dir_all(home.join(folder)).unwrap();
        }

        for file in [
            "Documents/trips/field notes.md",
            "Documents/notes on fields.txt",
            "Documents/.field",
            "Documents/.kept/field.txt",
            "elsewhere/field.ods",
        ] {
            fs::write(home.join(file), "").unwrap();
        }

        symlink(&elsewhere, documents.join("out")).unwrap();
        symlink(elsewhere.join("field.ods"), documents.join("field link")).unwrap();

        let found = found_in(
            std::slice::from_ref(&documents),
            &words_of("Field"),
            AMPLE,
            || true,
        )
        .unwrap();

        assert_eq!(
            found
                .iter()
                .map(|file| (file.name.as_str(), file.place.as_str()))
                .collect::<Vec<_>>(),
            [
                ("field notes.md", "Documents/trips"),
                ("notes on fields.txt", "Documents"),
            ]
        );

        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_search_goes_no_deeper_and_sees_no_more_than_it_may() {
        let root = scratch("bounded");

        fs::create_dir_all(root.join("one/two")).unwrap();
        fs::write(root.join("field"), "").unwrap();
        fs::write(root.join("one/two/field deep"), "").unwrap();

        let search = |bounds| {
            names(found_in(
                std::slice::from_ref(&root),
                &words_of("field"),
                bounds,
                || true,
            ))
        };

        assert_eq!(search(AMPLE), ["field", "field deep"]);
        assert_eq!(
            search(Bounds {
                deepest: 2,
                ..AMPLE
            }),
            ["field"]
        );
        assert!(
            search(Bounds {
                most_seen: 0,
                ..AMPLE
            })
            .is_empty()
        );
        assert!(
            search(Bounds {
                longest: Duration::ZERO,
                ..AMPLE
            })
            .is_empty()
        );

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_search_nobody_waits_for_stops_and_tells_nothing() {
        let root = scratch("stopped");

        for place in 0..50 {
            fs::write(root.join(format!("field {place}")), "").unwrap();
        }

        let asked = Cell::new(0);
        let found = found_in(
            std::slice::from_ref(&root),
            &words_of("field"),
            AMPLE,
            || {
                asked.set(asked.get() + 1);
                asked.get() < 5
            },
        );

        assert_eq!(found, None);
        assert_eq!(asked.get(), 5);

        fs::remove_dir_all(root).unwrap();
    }
}
