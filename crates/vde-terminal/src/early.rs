use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{Receiver, channel},
    },
    thread::{self, JoinHandle},
};

use parking_lot::Mutex;
use vde_toolkit::{
    GridFit,
    config::{self, Settings, state_file},
};

use crate::{
    asked::Start,
    kept::{Leaf, fit_in, fit_told},
    pane::{Manner, shell_for, written_in},
    schemes::colours_for,
    shell::{Before, News, Shell},
};

pub struct Early {
    pub shell: Arc<Shell>,
    pub news: Receiver<News>,
}

pub struct ComesEarly(Mutex<Option<JoinHandle<ThoseEarly>>>);

#[derive(Default)]
pub struct ThoseEarly {
    pub fresh: Option<Early>,
    pub of_kept: HashMap<u64, Early>,
}

#[derive(Default)]
pub struct LastFit {
    fit: Option<GridFit>,
    kept_in: Option<PathBuf>,
}

impl ThoseEarly {
    pub fn starts_what_is_missing(&mut self, leaves: Vec<(Leaf, Option<PathBuf>)>) {
        let missing: Vec<_> = leaves
            .into_iter()
            .filter(|(leaf, _)| leaf.fit.is_some() && !self.of_kept.contains_key(&leaf.number))
            .collect();

        if missing.is_empty() {
            return;
        }

        let settings = Settings::load().unwrap_or_default();

        for (leaf, written) in missing {
            let start = Start {
                folder: leaf.folder.filter(|folder| folder.is_dir()),
                ..Start::default()
            };
            let written = written.map(written_in).unwrap_or_default();

            let early = leaf
                .fit
                .and_then(|fit| started(&start, written, fit, &settings));

            self.of_kept.extend(early.map(|early| (leaf.number, early)));
        }
    }
}

impl Drop for ThoseEarly {
    fn drop(&mut self) {
        for early in self.fresh.iter().chain(self.of_kept.values()) {
            early.shell.hang_up();
        }
    }
}

impl ComesEarly {
    pub fn starting(start: &Start, kept: Option<Vec<(Leaf, Option<PathBuf>)>>) -> Self {
        let mut early = ThoseEarly::default();

        if let Some(leaves) = kept {
            return Self(Mutex::new(Some(thread::spawn(move || {
                early.starts_what_is_missing(leaves);
                early
            }))));
        }

        let fit = kept_in()
            .filter(|_| start.command.is_empty())
            .and_then(|path| told_in(&fs::read_to_string(path).ok()?));
        let start = start.clone();

        Self(Mutex::new(fit.map(|fit| {
            thread::spawn(move || {
                let settings = Settings::load().unwrap_or_default();

                early.fresh = started(&start, String::new(), fit, &settings);
                early
            })
        })))
    }

    pub fn taken(&self) -> ThoseEarly {
        self.0
            .lock()
            .take()
            .and_then(|early| early.join().ok())
            .unwrap_or_default()
    }
}

impl LastFit {
    pub fn kept() -> Self {
        Self {
            fit: None,
            kept_in: kept_in(),
        }
    }

    pub const fn is_now(&mut self, fit: GridFit) {
        self.fit = Some(fit);
    }

    fn keep_in(path: &Path, fit: GridFit) {
        let known = fs::read_to_string(path).ok();

        if known.as_deref().and_then(told_in) == Some(fit) {
            return;
        }

        if let Some(folder) = path.parent() {
            let _ = fs::create_dir_all(folder);
        }

        if let Err(error) = config::replaced(path, &format!("{}\n", fit_told(fit))) {
            eprintln!("vde-terminal: its size is not kept: {error}");
        }
    }
}

impl Drop for LastFit {
    fn drop(&mut self) {
        if let (Some(path), Some(fit)) = (&self.kept_in, self.fit) {
            Self::keep_in(path, fit);
        }
    }
}

fn kept_in() -> Option<PathBuf> {
    state_file("vde/terminal-size")
}

fn told_in(text: &str) -> Option<GridFit> {
    fit_in(&mut text.split_whitespace())
}

fn started(start: &Start, written: String, fit: GridFit, settings: &Settings) -> Option<Early> {
    let manner = Manner::of(&settings.terminal);
    let (sender, news) = channel();
    let before = Before {
        written,
        is_a_command: false,
        reaches: None,
    };

    let shell = shell_for(
        (before, start),
        settings.terminal.shell.as_deref(),
        (manner.settings_for(fit), colours_for(settings)),
        Arc::new(move |news| drop(sender.send(news))),
    )
    .ok()?;

    Some(Early { shell, news })
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use vde_toolkit::GridFit;

    use super::{LastFit, told_in};
    use crate::kept::fit_told;

    const FIT: GridFit = GridFit {
        columns: 120,
        rows: 36,
        cell: (8, 17),
    };

    #[test]
    fn a_size_is_read_as_it_was_written_and_nonsense_is_none() {
        assert_eq!(told_in(&fit_told(FIT)), Some(FIT));
        assert_eq!(told_in(""), None);
        assert_eq!(told_in("120 0 8 17"), None);
        assert_eq!(told_in("120 thirty 8 17"), None);
    }

    #[test]
    fn the_size_a_window_had_last_is_kept_when_it_goes() {
        let folder = env::temp_dir().join(format!("vde-terminal-size-{}", process::id()));
        let path = folder.join("size");
        let mut last = LastFit {
            fit: None,
            kept_in: Some(path.clone()),
        };

        last.is_now(FIT);

        assert!(!path.exists());

        drop(last);

        assert_eq!(told_in(&fs::read_to_string(&path).unwrap()), Some(FIT));

        fs::remove_dir_all(folder).unwrap();
    }
}
