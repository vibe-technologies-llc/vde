use std::{
    collections::{HashMap, HashSet},
    env, io, mem,
    path::{Path, PathBuf},
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use parking_lot::{Condvar, Mutex};
use vde_toolkit::{GridFit, config::state_file, widgets::PaneId};

use crate::{
    kept::{self, KeptWindow, Leaf},
    shell::Shell,
};

const LINES_KEPT: u64 = 2_000;
const CLOSED_TOGETHER: Duration = Duration::from_secs(10);

#[derive(Clone, Debug)]
pub struct Places {
    pub windows: PathBuf,
    pub written: Option<PathBuf>,
}

#[derive(Clone)]
pub struct Lain {
    pub number: u64,
    pub shell: Weak<Shell>,
    pub folder: Option<PathBuf>,
    pub fit: Option<GridFit>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowKey(u64);

struct Window {
    key: WindowKey,
    arranged: KeptWindow<Lain>,
    last: KeptWindow,
    closed_at: Option<Instant>,
}

#[derive(Default)]
struct Known {
    windows: Vec<Window>,
    opened: u64,
    waiting: Vec<KeptWindow>,
    numbers: HashMap<PaneId, u64>,
    next_number: u64,
}

#[derive(Default)]
struct OnDisk {
    windows: Option<String>,
    pieces: HashMap<u64, u64>,
    folders: HashMap<u64, PathBuf>,
    has_told_of_a_failure: bool,
}

pub struct Keeper {
    places: Places,
    is_on: AtomicBool,
    awaits_a_save: AtomicBool,
    known: Mutex<Known>,
    on_disk: Mutex<OnDisk>,
    turn: Mutex<()>,
    wake: Condvar,
}

impl Places {
    pub fn usual() -> Option<Self> {
        let runs_in = env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|folder| folder.is_absolute());

        Some(Self {
            windows: state_file("vde/terminal-windows")?,
            written: runs_in.map(|folder| folder.join("vde-terminal")),
        })
    }

    fn written_in(&self, number: u64) -> Option<PathBuf> {
        Some(self.written.as_ref()?.join(format!("{number}.text")))
    }
}

impl Keeper {
    pub fn over(places: Places, is_on: bool) -> Self {
        let waiting = is_on
            .then_some(&places.windows)
            .and_then(|windows| kept::read_private(windows).ok())
            .and_then(|text| kept::understood(&text))
            .unwrap_or_default();
        let next_number = waiting
            .iter()
            .flat_map(KeptWindow::leaves)
            .map(|leaf| leaf.number.saturating_add(1))
            .max()
            .unwrap_or(0);

        Self {
            places,
            is_on: AtomicBool::new(is_on),
            awaits_a_save: AtomicBool::new(false),
            known: Mutex::new(Known {
                waiting,
                next_number,
                ..Known::default()
            }),
            on_disk: Mutex::default(),
            turn: Mutex::new(()),
            wake: Condvar::new(),
        }
    }

    pub fn saves_by_itself(self: &Arc<Self>) {
        let keeper = Arc::clone(self);

        thread::spawn(move || keeper.saves_when_asked());
    }

    pub fn waits_first(&self) -> Option<Vec<(Leaf, Option<PathBuf>)>> {
        let known = self.known.lock();

        Some(self.seen_at_once(known.waiting.first()?))
    }

    pub fn seen_at_once(&self, window: &KeptWindow) -> Vec<(Leaf, Option<PathBuf>)> {
        window
            .seen_at_once()
            .into_iter()
            .map(|leaf| (leaf.clone(), self.places.written_in(leaf.number)))
            .collect()
    }

    pub fn takes_what_waits(&self) -> Vec<KeptWindow> {
        mem::take(&mut self.known.lock().waiting)
    }

    pub fn opens(&self) -> WindowKey {
        let mut known = self.known.lock();

        let key = WindowKey(known.opened);

        known.opened += 1;
        known.windows.push(Window {
            key,
            arranged: KeptWindow::default(),
            last: KeptWindow::default(),
            closed_at: None,
        });
        key
    }

    pub fn brings_back(&self, pane: PaneId, number: u64) -> Option<PathBuf> {
        self.known.lock().numbers.insert(pane, number);
        self.places.written_in(number)
    }

    pub fn number_of(&self, pane: PaneId) -> u64 {
        let mut known = self.known.lock();

        let next = known.next_number;
        let number = *known.numbers.entry(pane).or_insert(next);

        if number == next {
            known.next_number += 1;
        }

        number
    }

    pub fn arranges(&self, key: WindowKey, arranged: KeptWindow<Lain>) {
        if let Some(window) = self.known.lock().window(key) {
            window.arranged = arranged;
        }

        self.asks_for_a_save();
    }

    pub fn asks_for_a_save(&self) {
        if self.is_on.load(Ordering::Relaxed) && !self.awaits_a_save.swap(true, Ordering::AcqRel) {
            let _turn = self.turn.lock();

            self.wake.notify_one();
        }
    }

    pub fn is_wanted(&self, is_on: bool) {
        if self.is_on.swap(is_on, Ordering::AcqRel) == is_on {
            return;
        }

        if is_on {
            self.asks_for_a_save();
            return;
        }

        self.known.lock().waiting.clear();

        let mut on_disk = self.on_disk.lock();

        *on_disk = OnDisk::default();

        let removed = self.writes(&[], &mut on_disk);

        on_disk.tells_once(removed);
    }

    pub fn closes(&self, key: WindowKey) {
        self.saves();

        if let Some(window) = self.known.lock().window(key) {
            window.closed_at = Some(Instant::now());
        }

        self.asks_for_a_save();
    }

    pub fn saves(&self) -> bool {
        let mut on_disk = self.on_disk.lock();

        if !self.is_on.load(Ordering::Acquire) {
            return false;
        }

        let (open, mut windows) = self.known.lock().now();
        let mut has_found_more = false;

        for (key, arranged) in open {
            let seen = arranged.with_each(&mut |lain| {
                has_found_more |= self.saves_what_was_written(&lain, &mut on_disk);
                on_disk.looked_up(lain)
            });

            if let Some(window) = self.known.lock().window(key) {
                window.last.clone_from(&seen);
            }

            windows.push(seen);
        }

        windows.retain(|window| !window.tabs.is_empty());

        let written = self.writes(&windows, &mut on_disk);

        on_disk.tells_once(written);
        has_found_more
    }

    fn saves_what_was_written(&self, lain: &Lain, on_disk: &mut OnDisk) -> bool {
        let file = self.places.written_in(lain.number);
        let Some((shell, file)) = lain.shell.upgrade().zip(file) else {
            return false;
        };
        let pieces = shell.pieces();

        if shell.has_ended() || on_disk.pieces.get(&lain.number) == Some(&pieces) {
            return false;
        }

        let Some(text) = shell.written(LINES_KEPT) else {
            return false;
        };
        let written = kept::write_private(&file, &text);

        on_disk.pieces.insert(lain.number, pieces);
        on_disk.tells_once(written);
        true
    }

    fn writes(&self, windows: &[KeptWindow], on_disk: &mut OnDisk) -> io::Result<()> {
        let text = kept::written(windows);

        if on_disk.windows.as_ref() == Some(&text) {
            return Ok(());
        }

        if windows.is_empty() {
            kept::remove(&self.places.windows)?;
        } else {
            kept::write_private(&self.places.windows, &text)?;
        }

        let used: HashSet<u64> = windows
            .iter()
            .flat_map(KeptWindow::leaves)
            .map(|leaf| leaf.number)
            .collect();

        on_disk.windows = Some(text);
        on_disk.pieces.retain(|number, _| used.contains(number));
        on_disk.folders.retain(|number, _| used.contains(number));

        match &self.places.written {
            Some(folder) => removes_all_but(&used, folder),
            None => Ok(()),
        }
    }

    fn saves_when_asked(&self) {
        const REST: Duration = Duration::from_secs(5);

        loop {
            self.waits_until_asked();
            thread::sleep(REST);
            self.awaits_a_save.store(false, Ordering::Release);

            if self.saves() {
                self.awaits_a_save.store(true, Ordering::Release);
            }
        }
    }

    fn waits_until_asked(&self) {
        let mut turn = self.turn.lock();

        while !self.awaits_a_save.load(Ordering::Acquire) {
            if !self.known.lock().has_closed_ones_beside_open_ones() {
                self.wake.wait(&mut turn);
            } else if self.wake.wait_for(&mut turn, CLOSED_TOGETHER).timed_out() {
                return;
            }
        }
    }
}

impl Known {
    fn window(&mut self, key: WindowKey) -> Option<&mut Window> {
        self.windows.iter_mut().find(|window| window.key == key)
    }

    fn has_closed_ones_beside_open_ones(&self) -> bool {
        let is_closed = |window: &Window| window.closed_at.is_some();

        self.windows.iter().any(is_closed) && !self.windows.iter().all(is_closed)
    }

    fn now(&mut self) -> (Vec<(WindowKey, KeptWindow<Lain>)>, Vec<KeptWindow>) {
        if self.has_closed_ones_beside_open_ones() {
            self.windows.retain(|window| {
                window
                    .closed_at
                    .is_none_or(|at| at.elapsed() < CLOSED_TOGETHER)
            });
        }

        let (closed, open): (Vec<_>, Vec<_>) = self
            .windows
            .iter()
            .partition(|window| window.closed_at.is_some());

        (
            open.iter()
                .map(|window| (window.key, window.arranged.clone()))
                .collect(),
            closed
                .iter()
                .map(|window| &window.last)
                .chain(&self.waiting)
                .cloned()
                .collect(),
        )
    }
}

impl OnDisk {
    fn looked_up(&mut self, lain: Lain) -> Leaf {
        let Lain {
            number,
            shell,
            folder,
            fit,
        } = lain;
        let found = shell
            .upgrade()
            .filter(|shell| !shell.has_ended())
            .and_then(|shell| shell.folder());

        if let Some(found) = found {
            self.folders.insert(number, found);
        }

        Leaf {
            number,
            folder: self.folders.get(&number).cloned().or(folder),
            fit,
        }
    }

    fn tells_once(&mut self, done: io::Result<()>) {
        if let Err(error) = done
            && !mem::replace(&mut self.has_told_of_a_failure, true)
        {
            eprintln!("vde-terminal: the windows are not kept: {error}");
        }
    }
}

fn removes_all_but(used: &HashSet<u64>, folder: &Path) -> io::Result<()> {
    let files = match folder.read_dir() {
        Ok(files) => files,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };

    for file in files {
        let path = file?.path();
        let number = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .and_then(|stem| stem.parse().ok());

        if number.is_none_or(|number| !used.contains(&number)) {
            kept::remove(&path)?;
        }
    }

    Ok(())
}
