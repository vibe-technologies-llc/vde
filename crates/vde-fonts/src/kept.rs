use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process,
    sync::mpsc::{self, RecvTimeoutError, Sender},
    thread::{self, JoinHandle},
    time::Duration,
};

use vde_toolkit::config;

use crate::error::{Error, Result};

const FIRST_LINE: &str = "vde-fonts\t1";
const STATE_NAME: &str = "fonts";
const SAVE_DEBOUNCE: Duration = Duration::from_millis(250);
pub const DEFAULT_SIZE: u32 = 32;
pub const MIN_SIZE: u32 = 12;
pub const MAX_SIZE: u32 = 144;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Styles,
    Letters,
    Features,
    Details,
}

impl Tab {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Styles => "styles",
            Self::Letters => "letters",
            Self::Features => "features",
            Self::Details => "details",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "styles" | "try" => Some(Self::Styles),
            "letters" => Some(Self::Letters),
            "features" => Some(Self::Features),
            "details" | "about" => Some(Self::Details),
            _ => None,
        }
    }

    pub const fn index(self) -> usize {
        match self {
            Self::Styles => 0,
            Self::Letters => 1,
            Self::Features => 2,
            Self::Details => 3,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    pub sample: String,
    pub size: u32,
    pub opened: Option<String>,
    pub tab: Tab,
    pub pinned: Option<String>,
}

impl Default for Kept {
    fn default() -> Self {
        Self {
            sample: crate::words::default_sample().to_owned(),
            size: DEFAULT_SIZE,
            opened: None,
            tab: Tab::Styles,
            pinned: None,
        }
    }
}

impl Kept {
    pub fn written(&self) -> String {
        let mut out = format!(
            "{FIRST_LINE}\nsample\t{}\nsize\t{}\ntab\t{}\n",
            on_one_line(&self.sample),
            self.size.clamp(MIN_SIZE, MAX_SIZE),
            self.tab.key(),
        );

        if let Some(opened) = &self.opened {
            out.push_str("opened\t");
            out.push_str(&on_one_line(opened));
            out.push('\n');
        }

        if let Some(pinned) = &self.pinned {
            out.push_str("pinned\t");
            out.push_str(&on_one_line(pinned));
            out.push('\n');
        }

        out
    }

    pub fn read(text: &str) -> std::result::Result<Self, usize> {
        let mut lines = text.split_inclusive('\n').zip(1_usize..);
        let mut kept = Self::default();

        if lines.next().map(|(line, _)| line.strip_suffix('\n')) != Some(Some(FIRST_LINE)) {
            return Err(1);
        }

        for (line, number) in lines {
            let line = line.strip_suffix('\n').ok_or(number)?;

            kept.take(line).ok_or(number)?;
        }

        Ok(kept)
    }

    fn take(&mut self, line: &str) -> Option<()> {
        let (key, value) = line.split_once('\t')?;

        match key {
            "sample" => self.sample = value.to_owned(),

            "size" => {
                let parsed: u32 = value.parse().ok()?;

                self.size = parsed.clamp(MIN_SIZE, MAX_SIZE);
            }

            "tab" => self.tab = Tab::from_key(value)?,

            "opened" => {
                self.opened = (!value.is_empty()).then(|| value.to_owned());
            }

            "pinned" => {
                self.pinned = (!value.is_empty()).then(|| value.to_owned());
            }

            _ => return None,
        }

        Some(())
    }

    pub fn load_from(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(text) => Self::read(&text).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn load() -> Self {
        state_path()
            .map(|path| Self::load_from(&path))
            .unwrap_or_default()
    }

    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(parent)
                .map_err(|source| Error::Write {
                    path: parent.to_path_buf(),
                    source,
                })?;
        }

        let beside = path.with_added_extension(format!("{}.tmp", process::id()));
        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(&beside)
            .map_err(|source| Error::Write {
                path: beside.clone(),
                source,
            })?;

        file.write_all(self.written().as_bytes())
            .map_err(|source| Error::Write {
                path: beside.clone(),
                source,
            })?;
        file.sync_all().map_err(|source| Error::Write {
            path: beside.clone(),
            source,
        })?;

        fs::rename(&beside, path).map_err(|source| {
            let _ = fs::remove_file(&beside);
            Error::Write {
                path: path.to_path_buf(),
                source,
            }
        })
    }
}

pub struct KeptSaver {
    sender: Option<Sender<Kept>>,
    worker: Option<JoinHandle<()>>,
}

impl KeptSaver {
    pub fn start(path: PathBuf) -> Self {
        Self::start_with_debounce(path, SAVE_DEBOUNCE)
    }

    pub fn start_with_debounce(path: PathBuf, debounce: Duration) -> Self {
        let (sender, receiver) = mpsc::channel::<Kept>();
        let worker = thread::spawn(move || {
            let mut pending: Option<Kept> = None;

            loop {
                let message = match &pending {
                    Some(_) => receiver.recv_timeout(debounce),
                    None => receiver.recv().map_err(|_| RecvTimeoutError::Disconnected),
                };

                match message {
                    Ok(kept) => pending = Some(kept),

                    Err(RecvTimeoutError::Timeout) => {
                        if let Some(kept) = pending.take()
                            && let Err(error) = kept.save_to(&path)
                        {
                            eprintln!("vde-fonts: {error}");
                        }
                    }

                    Err(RecvTimeoutError::Disconnected) => {
                        if let Some(kept) = pending.take()
                            && let Err(error) = kept.save_to(&path)
                        {
                            eprintln!("vde-fonts: {error}");
                        }

                        break;
                    }
                }
            }
        });

        Self {
            sender: Some(sender),
            worker: Some(worker),
        }
    }

    pub fn schedule(&self, kept: Kept) {
        if let Some(sender) = &self.sender {
            let _ = sender.send(kept);
        }
    }
}

impl Drop for KeptSaver {
    fn drop(&mut self) {
        drop(self.sender.take());

        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub fn state_path() -> Option<PathBuf> {
    config::state_file(STATE_NAME)
}

fn on_one_line(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            '\n' | '\r' | '\t' => ' ',
            _ => ch,
        })
        .collect()
}
