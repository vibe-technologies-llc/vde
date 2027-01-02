use std::{
    cell::RefCell,
    env,
    ffi::OsString,
    fs, mem,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::{Command as ProcessCommand, Stdio},
    rc::Rc,
    thread,
    time::{Duration, Instant},
};

use rustix::process::geteuid;
use vde_core::{Chord, Key, KeyEvent, Modifiers, Picture, Size};
use vde_programs::own_icons;
use vde_status::{Drives, OfADrive};
use vde_toolkit::{
    About, App, Command, Desk, Dialog, Element, Heeded, Input, Keys, Leaf, OwnAsked, OwnSettings,
    SettingsTab, Stepping,
    config::Settings,
    sheet::Change,
    wayland::PointerButton,
    widgets::{COMES, Entry, Icon, Measure, Rect, Spring},
};
use vde_words::common;
use vde_work::{Asked, Bin, Choosing, Done, Going, Wanted, Work, name_of};

use crate::{
    count::{Node, Snapshot, Stop, count_in_background},
    error::{Error, Result},
    places::{Counted, Mounted, holding, keep, mounted},
    rings::{Before, Eye, Hit, Order, Rings, Row, Trail, node_or_file, rows_of},
    search::{Found, found_in},
    view, words,
};

pub const PLACES_LEAF: &str = "places";
pub const SEARCH: &str = "search";
pub const UNDO_LASTS: Duration = Duration::from_secs(8);
const DOUBLE_CLICK: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    Open,
    ShowInFiles,
    CopyPath,
    Bin,
}

#[derive(Clone, Debug)]
pub enum Message {
    Nothing,
    Icons(Option<Picture>, Option<Picture>),
    Mounted(Vec<Mounted>),
    Batch(u64, Box<Snapshot>),
    ScanFailed(u64, String),
    Scan(PathBuf),
    ChooseFolder,
    FolderChosen(Option<PathBuf>),
    Rescan,
    Stop,
    Back,
    Up,
    GoToDepth(usize),
    Press(Trail),
    LookAt(Trail, bool),
    Does(Deed),
    DoesTo(Trail, Deed),
    ChooseAll,
    Binned(Gone, Option<String>),
    Undo,
    Undone(Gone, Option<String>),
    Unreadable(bool),
    Binnable(u64, Vec<Trail>, bool),
    SortBy(Order),
    Seek(String),
    OpensTheSearch,
    OpensWhatIsFound,
    Own(OwnAsked),
    About,
}

#[derive(Clone, Debug, Default)]
pub struct Gone {
    pub names: Vec<String>,
    pub trails: Vec<Trail>,
    pub nodes: Vec<Node>,
    pub done: Vec<Done>,
}

#[derive(Clone, Debug)]
pub struct Undo {
    pub gone: Gone,
    pub until: Option<Instant>,
    pub is_shown: bool,
}

struct Turning {
    from: Trail,
    eye: Eye,
    gone: Spring,
    last: Instant,
}

pub struct SpaceApp {
    pub root: PathBuf,
    pub trail: Trail,
    pub history: Vec<Trail>,
    pub snapshot: Rc<Snapshot>,
    pub chosen: Vec<Trail>,
    pub row: Option<Trail>,
    pub pointer: Option<(f32, f32)>,
    pub is_held: bool,
    pub is_detailed: bool,
    pub order: Order,
    pub sought: String,
    pub found: Vec<Found>,
    pub is_searching: bool,
    pub mounted: Vec<Mounted>,
    pub counted: Vec<Counted>,
    pub undo: Option<Undo>,
    pub shows_unreadable: bool,
    pub own: OwnSettings,
    pub width: f32,
    pub text_share: f32,
    pub rings: Rc<RefCell<Rings>>,
    pub can_be_binned: bool,
    home: PathBuf,
    is_imagined: bool,
    is_chosen_by_itself: bool,
    held: Modifiers,
    pace: Option<f32>,
    turning: Option<Turning>,
    scan_id: u64,
    stop: Option<Stop>,
    drives: Option<Drives>,
    last_press: Option<(Instant, Trail)>,
    icons: (Option<Picture>, Option<Picture>),
}

impl From<OwnAsked> for Message {
    fn from(asked: OwnAsked) -> Self {
        Self::Own(asked)
    }
}

impl From<Change> for Message {
    fn from(change: Change) -> Self {
        Self::Own(OwnAsked::Change(change))
    }
}

impl SpaceApp {
    pub fn new(root: PathBuf) -> Self {
        let home = env::home_dir().unwrap_or_else(|| PathBuf::from("/"));

        Self {
            snapshot: Rc::new(not_counted_yet(&root, &home)),
            root,
            trail: Vec::new(),
            history: Vec::new(),
            chosen: Vec::new(),
            row: None,
            pointer: None,
            is_held: false,
            is_detailed: false,
            order: Order::default(),
            sought: String::new(),
            found: Vec::new(),
            is_searching: false,
            mounted: Vec::new(),
            counted: Vec::new(),
            undo: None,
            shows_unreadable: false,
            own: OwnSettings::new(),
            width: 1000.0,
            text_share: 1.0,
            rings: Rc::default(),
            can_be_binned: true,
            home,
            is_imagined: false,
            is_chosen_by_itself: true,
            held: Modifiers::NONE,
            pace: None,
            turning: None,
            scan_id: 0,
            stop: None,
            drives: None,
            last_press: None,
            icons: (None, None),
        }
    }

    #[cfg(test)]
    pub fn imagined(root: PathBuf, home: PathBuf, snapshot: Snapshot) -> Self {
        Self {
            root,
            home,
            snapshot: Rc::new(snapshot),
            is_imagined: true,
            ..Self::new(PathBuf::from("/"))
        }
    }

    #[cfg(test)]
    pub fn is_turned_from(&mut self, from: Trail, gone: f32) {
        self.turning = Some(Turning {
            eye: Eye::on(&self.snapshot.root, &from),
            from,
            gone: Spring::resting(gone),
            last: Instant::now(),
        });
    }

    pub fn home_path(&self) -> &Path {
        &self.home
    }

    pub fn is_counting(&self) -> bool {
        !self.snapshot.is_done && !self.snapshot.is_stopped
    }

    pub fn is_narrow(&self) -> bool {
        const NARROW_BELOW: f32 = 720.0;

        self.width < NARROW_BELOW * self.text_share.max(1.0)
    }

    pub fn current(&self) -> &Node {
        self.snapshot.at(&self.trail).unwrap_or(&self.snapshot.root)
    }

    pub fn rows(&self) -> Vec<Row> {
        rows_of(self.current(), self.order)
    }

    pub fn can_go_up(&self) -> bool {
        !self.trail.is_empty()
    }

    pub fn name_of_the_folder(&self) -> String {
        self.trail.last().map_or_else(
            || self.name_of_the_root(),
            |last| last.to_string_lossy().into_owned(),
        )
    }

    pub fn name_of_the_root(&self) -> String {
        let of_a_drive = self
            .mounted
            .iter()
            .find(|mounted| mounted.at == self.root && self.root != self.home)
            .map(|mounted| mounted.name.clone());

        of_a_drive.unwrap_or_else(|| folder_label(&self.root, &self.home))
    }

    pub fn before(&self) -> Option<Before> {
        self.turning.as_ref().map(|turning| Before {
            trail: turning.from.clone(),
            eye: turning.eye,
            gone: turning.gone.at,
        })
    }

    pub fn is_chosen(&self, trail: &Trail) -> bool {
        self.chosen.contains(trail)
    }

    pub fn node_of(&self, trail: &[OsString]) -> Option<&Node> {
        node_or_file(&self.snapshot.root, trail)
    }

    pub fn apart(&self) -> Vec<Trail> {
        self.chosen
            .iter()
            .filter(|trail| {
                !self
                    .chosen
                    .iter()
                    .any(|other| other.len() < trail.len() && trail.starts_with(other))
            })
            .cloned()
            .collect()
    }

    pub fn bytes_chosen(&self) -> u64 {
        self.apart()
            .iter()
            .filter_map(|trail| self.node_of(trail))
            .map(|node| node.bytes)
            .sum()
    }

    pub fn chosen_folder(&self) -> Option<&Trail> {
        let [trail] = self.chosen.as_slice() else {
            return None;
        };

        self.node_of(trail)
            .is_some_and(|node| node.is_folder)
            .then_some(trail)
    }

    fn listed(&self) -> Vec<Trail> {
        if !self.sought.is_empty() {
            return self.found.iter().map(|found| found.trail.clone()).collect();
        }

        self.rows()
            .into_iter()
            .filter_map(|row| Some(self.below(row.name?)))
            .collect()
    }

    pub fn below(&self, name: OsString) -> Trail {
        let mut trail = self.trail.clone();

        trail.push(name);
        trail
    }

    fn start_scan(&mut self, root: PathBuf, desk: &Desk<Message>) {
        if let Some(previous) = self.stop.take() {
            previous.stop();
        }

        self.scan_id += 1;

        let scan_id = self.scan_id;

        self.root = root.clone();
        self.trail.clear();
        self.history.clear();
        self.chosen.clear();
        self.is_chosen_by_itself = true;
        self.row = None;
        self.turning = None;
        self.shows_unreadable = false;
        self.undo = None;
        self.leave_the_search();
        self.snapshot = Rc::new(not_counted_yet(&root, &self.home));

        if self.is_imagined {
            return;
        }

        let stop = Stop::new();
        let post = desk.post();

        self.stop = Some(stop.clone());

        if let Err(error) = count_in_background(root, stop, move |snapshot| {
            post.send(Message::Batch(scan_id, Box::new(snapshot)))
        }) {
            desk.post()
                .send(Message::ScanFailed(scan_id, error.to_string()));
        }
    }

    fn goes_to(&mut self, trail: Trail) {
        let root = &self.snapshot.root;
        let from = mem::replace(&mut self.trail, trail);
        let now = Instant::now();

        let eye = match &self.turning {
            Some(turning) => turning
                .eye
                .on_the_way_to(Eye::on(root, &from), turning.gone.at),
            None => Eye::on(root, &from),
        };
        let turns = self.pace.is_some() && !self.is_counting() && !self.is_imagined;

        self.turning = turns.then_some(Turning {
            from,
            eye,
            gone: Spring::resting(0.0),
            last: now,
        });
        self.row = None;
        self.is_held = false;
        self.leave_the_search();
    }

    fn enters(&mut self, trail: Trail, desk: &Desk<Message>) {
        if self.snapshot.at(&trail).is_none() || trail == self.trail {
            return;
        }

        self.history.push(self.trail.clone());
        self.goes_to(trail);
        self.choose(Vec::new(), desk);
    }

    fn goes_up(&mut self, desk: &Desk<Message>) {
        let Some((_, above)) = self.trail.split_last() else {
            return;
        };
        let above = above.to_vec();
        let left = self.trail.clone();

        self.history.push(left.clone());
        self.goes_to(above);
        self.choose(vec![left], desk);
    }

    fn goes_back(&mut self, desk: &Desk<Message>) {
        if let Some(previous) = self.history.pop() {
            self.goes_to(previous);
            self.choose(Vec::new(), desk);
        } else {
            self.goes_up(desk);
        }
    }

    fn choose_the_largest(&mut self, desk: &Desk<Message>) {
        let largest = self
            .current()
            .children
            .first()
            .map(|child| self.below(child.name.clone()));

        self.choose(largest.into_iter().collect(), desk);
    }

    fn choose(&mut self, chosen: Vec<Trail>, desk: &Desk<Message>) {
        self.chosen = chosen;
        self.is_chosen_by_itself = false;
        self.can_be_binned = true;

        if self.is_imagined || self.chosen.is_empty() {
            return;
        }

        if holding(&self.mounted, &self.root).is_some_and(|mounted| mounted.is_read_only) {
            self.can_be_binned = false;
            return;
        }

        let paths = self.paths_chosen();
        let post = desk.post();
        let scan_id = self.scan_id;
        let chosen = self.chosen.clone();

        thread::spawn(move || {
            let can_be = paths.iter().all(|path| is_item_binnable(path));

            post.send(Message::Binnable(scan_id, chosen, can_be));
        });
    }

    fn paths_chosen(&self) -> Vec<PathBuf> {
        self.apart()
            .iter()
            .map(|trail| self.snapshot.path_of(trail))
            .collect()
    }

    fn press(&mut self, trail: Trail, desk: &Desk<Message>) {
        let now = Instant::now();

        if self.held.without_locks() == Modifiers::CONTROL {
            self.last_press = None;

            let mut chosen = self.chosen.clone();

            match chosen.iter().position(|one| *one == trail) {
                Some(place) => {
                    chosen.remove(place);
                }

                None => chosen.push(trail),
            }

            self.choose(chosen, desk);
            return;
        }

        let is_again = self
            .last_press
            .take()
            .is_some_and(|(at, last)| last == trail && now.duration_since(at) <= DOUBLE_CLICK);

        if is_again {
            self.opens(trail, desk);
            return;
        }

        self.last_press = Some((now, trail.clone()));
        self.choose(vec![trail], desk);
    }

    fn opens(&mut self, trail: Trail, desk: &Desk<Message>) {
        let Some(node) = self.node_of(&trail) else {
            return;
        };

        if node.is_folder {
            self.enters(trail, desk);
            return;
        }

        let Some((_, above)) = trail.split_last() else {
            return;
        };

        if above != self.trail {
            self.enters(above.to_vec(), desk);
        } else {
            self.leave_the_search();
        }

        self.choose(vec![trail], desk);
    }

    fn moves_by(&mut self, step: isize, adds: bool, desk: &mut Desk<Message>) {
        let listed = self.listed();

        if listed.is_empty() {
            return;
        }

        let last = self
            .chosen
            .last()
            .and_then(|chosen| listed.iter().position(|trail| trail == chosen));
        let next = last.map_or(0, |last| {
            last.saturating_add_signed(step).min(listed.len() - 1)
        });
        let trail = listed[next].clone();

        desk.bring_into_view(key_of(&trail));

        if adds {
            let mut chosen = self.chosen.clone();

            chosen.retain(|one| *one != trail);
            chosen.push(trail);
            self.choose(chosen, desk);
        } else {
            self.choose(vec![trail], desk);
        }
    }

    fn does(&mut self, deed: Deed, desk: &mut Desk<Message>) {
        match deed {
            Deed::Open => {
                if let [trail] = self.chosen.as_slice() {
                    self.opens(trail.clone(), desk);
                }
            }

            Deed::ShowInFiles => self.shows_in_files(desk),
            Deed::CopyPath => self.copies_the_path(desk),
            Deed::Bin => self.bins(desk),
        }
    }

    fn shows_in_files(&self, desk: &mut Desk<Message>) {
        let paths = self.paths_chosen();

        if self.is_imagined || paths.is_empty() {
            return;
        }

        if let Err(error) = start_files(&paths) {
            desk.say(format!("{}: {error}", words::files_not_started()));
        }
    }

    fn copies_the_path(&self, desk: &mut Desk<Message>) {
        let paths = self.paths_chosen();

        if paths.is_empty() {
            return;
        }

        let told = paths
            .iter()
            .map(|path| path.to_string_lossy())
            .collect::<Vec<_>>()
            .join("\n");

        desk.copy(told);
        desk.say(words::paths_copied(paths.len() as u64));
    }

    fn bins(&mut self, desk: &mut Desk<Message>) {
        let trails = self.apart();

        if trails.is_empty() {
            return;
        }

        if !self.can_be_binned {
            desk.say(words::cannot_bin_read_only());
            return;
        }

        let all: Vec<(Trail, String, PathBuf)> = trails
            .into_iter()
            .filter_map(|trail| {
                let shown = self.node_of(&trail)?.shown.clone();
                let path = self.snapshot.path_of(&trail);

                Some((trail, shown, path))
            })
            .collect();

        if self.is_imagined {
            let (trails, names) = all
                .into_iter()
                .map(|(trail, shown, _)| (trail, shown))
                .unzip();

            self.is_binned(
                Gone {
                    names,
                    trails,
                    ..Gone::default()
                },
                desk,
            );
            return;
        }

        let post = desk.post();

        thread::spawn(move || {
            let mut gone = Gone::default();
            let mut trouble = None;

            for (trail, shown, path) in all {
                let outcome =
                    Work::Bin(vec![path]).done_by(&Bin::of_the_person(), &Going::new(|_| {}));

                match outcome.failed.into_iter().next() {
                    Some(failed) => trouble = trouble.or(Some(failed.told)),

                    None => {
                        gone.names.push(shown);
                        gone.trails.push(trail);
                        gone.done.extend(outcome.done);
                    }
                }
            }

            post.send(Message::Binned(gone, trouble));
        });
    }

    fn is_binned(&mut self, mut gone: Gone, desk: &Desk<Message>) {
        let root = &mut Rc::make_mut(&mut self.snapshot).root;

        gone.nodes = gone
            .trails
            .iter()
            .filter_map(|trail| {
                let (name, above) = trail.split_last()?;

                root.remove_at(above, name)
            })
            .collect();

        if gone.nodes.len() != gone.trails.len() {
            return;
        }

        self.turning = None;
        self.undo = Some(Undo {
            gone,
            until: (!self.is_imagined).then(|| Instant::now() + UNDO_LASTS),
            is_shown: true,
        });
        self.seek_anew();

        self.choose(Vec::new(), desk);
    }

    fn undoes(&mut self, desk: &mut Desk<Message>) {
        let Some(Undo { mut gone, .. }) = self.undo.take() else {
            return;
        };
        let root = &mut Rc::make_mut(&mut self.snapshot).root;

        for (trail, node) in gone.trails.iter().zip(mem::take(&mut gone.nodes)) {
            if let Some((_, above)) = trail.split_last() {
                root.insert_at(above, node);
            }
        }

        self.seek_anew();
        self.choose(gone.trails.clone(), desk);

        if self.is_imagined {
            desk.say(told_as_back(&gone.names));
            return;
        }

        let post = desk.post();

        thread::spawn(move || {
            let outcome = Work::Undo(mem::take(&mut gone.done))
                .done_by(&Bin::of_the_person(), &Going::new(|_| {}));
            let trouble = outcome.failed.into_iter().next().map(|failed| failed.told);

            post.send(Message::Undone(gone, trouble));
        });
    }

    fn seek_anew(&mut self) {
        self.row = None;
        self.found = found_in(
            self.current(),
            &self.trail,
            &self.name_of_the_folder(),
            &self.sought,
        );
    }

    fn leave_the_search(&mut self) {
        self.is_searching = false;
        self.sought.clear();
        self.found.clear();
    }

    fn choose_folder(&self, desk: &Desk<Message>) {
        if self.is_imagined {
            return;
        }

        let post = desk.post();
        let folder = self.snapshot.path_of(&self.trail);
        let parent = post.name_of_the_window();
        let title = words::choose_folder_title().to_owned();

        thread::spawn(move || {
            let choosing = Choosing {
                title,
                wanted: Wanted::Folders { several: false },
                folder: Some(folder),
                parent,
                ..Choosing::default()
            };
            let chosen = choosing
                .put(&Asked::default())
                .ok()
                .flatten()
                .and_then(|chosen| chosen.paths.into_iter().next());

            post.send(Message::FolderChosen(chosen));
        });
    }

    fn is_covered(&self, desk: &Desk<Message>) -> bool {
        self.own.is_in_front() || self.shows_unreadable || desk.has_a_dialog()
    }

    fn hears_the_pointer(&mut self, at: Option<(f32, f32)>) -> Heeded {
        let rings = self.rings.borrow();
        let within = at.filter(|(x, y)| rings.lies.holds(*x, *y));

        let hit = within.and_then(|at| rings.hit(at));
        let was_lit = rings.lit;

        drop(rings);
        self.pointer = within;

        if hit == was_lit {
            return if hit.is_some() {
                Heeded::AsBefore
            } else {
                Heeded::Not
            };
        }

        self.is_detailed &= hit.is_some();
        Heeded::Anew
    }

    fn hears_a_press(
        &mut self,
        at: (f32, f32),
        button: PointerButton,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        self.is_detailed = false;

        if button == PointerButton::Right
            && let Some(trail) = self.row.clone()
        {
            self.offers_about(trail, desk);
            return Heeded::Anew;
        }

        let rings = self.rings.borrow();

        if !rings.lies.holds(at.0, at.1) || self.current().is_empty_folder() {
            return Heeded::Not;
        }

        let hit = rings.hit(at);
        let part = match hit {
            Some(Hit::Part(part)) => rings.trail_of(&self.snapshot.root, part),
            _ => None,
        };

        drop(rings);

        match (button, hit, part) {
            (PointerButton::Left, Some(Hit::Middle), _) if self.can_go_up() => {
                self.goes_up(desk);
                Heeded::Anew
            }

            (PointerButton::Left, _, Some(trail)) => {
                self.is_held = true;
                self.press(trail, desk);
                Heeded::Anew
            }

            (PointerButton::Left, None, _) if !self.chosen.is_empty() => {
                self.choose(Vec::new(), desk);
                Heeded::Anew
            }

            (PointerButton::Right, _, Some(trail)) => {
                self.offers_about(trail, desk);
                Heeded::Anew
            }

            _ => Heeded::Not,
        }
    }

    fn offers_about(&mut self, trail: Trail, desk: &mut Desk<Message>) {
        if !self.is_chosen(&trail) {
            self.choose(vec![trail], desk);
        }

        desk.offer(self.menu_of_the_chosen(Message::Does));
    }

    pub fn menu_of_the_chosen(&self, means: impl Fn(Deed) -> Message) -> Vec<Vec<Entry<Message>>> {
        self.menu_of_one(self.chosen_folder().is_some(), means)
    }

    pub fn menu_of_one(
        &self,
        is_a_folder: bool,
        means: impl Fn(Deed) -> Message,
    ) -> Vec<Vec<Entry<Message>>> {
        let plain = |key| Some(Chord::new(Modifiers::NONE, key));
        let entry = |icon, text: &str, deed, chord: Option<Chord>| Entry {
            means: means(deed),
            icon,
            text: text.to_owned(),
            about: String::new(),
            chords: chord.iter().map(ToString::to_string).collect(),
            marked: None,
        };

        let open = is_a_folder.then(|| {
            entry(
                Icon::FolderOpen,
                words::go_inside(),
                Deed::Open,
                plain(Key::Enter),
            )
        });
        let others = [
            entry(Icon::Open, words::show_in_files(), Deed::ShowInFiles, None),
            entry(
                Icon::Copy,
                words::copy_path(),
                Deed::CopyPath,
                Some(Chord::new(Modifiers::CONTROL, Key::Letter('c'))),
            ),
        ];
        let bin = self.can_be_binned.then(|| {
            entry(
                Icon::Trash,
                words::put_in_bin(),
                Deed::Bin,
                plain(Key::Delete),
            )
        });

        [
            open.into_iter().chain(others).collect::<Vec<_>>(),
            bin.into_iter().collect(),
        ]
        .into_iter()
        .filter(|group| !group.is_empty())
        .collect()
    }

    pub fn menu_of_the_app(&self) -> Vec<Vec<Entry<Message>>> {
        let with_control =
            |letter| vec![Chord::new(Modifiers::CONTROL, Key::Letter(letter)).to_string()];
        let entry = |means, icon, text: &str, chords| Entry {
            means,
            icon,
            text: text.to_owned(),
            about: String::new(),
            chords,
            marked: None,
        };

        let mut first = vec![entry(
            Message::ChooseFolder,
            Icon::FolderOpen,
            words::choose_folder(),
            with_control('o'),
        )];

        if self.undo.is_some() {
            first.push(entry(
                Message::Undo,
                Icon::Undo,
                common::undo(),
                with_control('z'),
            ));
        }

        vec![
            first,
            vec![
                entry(
                    Message::Own(OwnAsked::Open),
                    Icon::Settings,
                    common::settings(),
                    with_control(','),
                ),
                entry(Message::About, Icon::Info, words::about(), Vec::new()),
            ],
        ]
    }

    fn hears_a_key(&mut self, event: &KeyEvent, desk: &mut Desk<Message>) -> Heeded {
        let event = event.on_the_main_keys();
        let held = event.modifiers.without_locks();
        let is_typing = matches!(desk.who_has_the_keys(), Keys::Field(_));
        let has_chosen = !self.chosen.is_empty();

        match (held, event.key) {
            (Modifiers::NONE | Modifiers::SHIFT, Key::Up) => {
                self.moves_by(-1, held == Modifiers::SHIFT, desk);
            }

            (Modifiers::NONE | Modifiers::SHIFT, Key::Down) => {
                self.moves_by(1, held == Modifiers::SHIFT, desk);
            }

            (Modifiers::NONE, Key::Escape) => self.steps_out(desk),
            (Modifiers::CONTROL, Key::Letter('f')) => self.opens_the_search(desk),
            _ if is_typing => return Heeded::Not,

            (Modifiers::NONE, Key::Enter | Key::Right) if has_chosen => {
                self.does(Deed::Open, desk);

                if self.chosen.is_empty() {
                    self.choose_the_largest(desk);
                }
            }

            (Modifiers::NONE, Key::Backspace | Key::Left) if self.can_go_up() => {
                self.goes_up(desk);
            }

            (Modifiers::NONE, Key::Delete) if has_chosen => self.bins(desk),
            (Modifiers::CONTROL, Key::Letter('c')) if has_chosen => self.copies_the_path(desk),
            (Modifiers::CONTROL, Key::Letter('a')) => self.choose(self.listed(), desk),
            _ => return Heeded::Not,
        }

        Heeded::Anew
    }

    fn steps_out(&mut self, desk: &mut Desk<Message>) {
        if !self.sought.is_empty() || self.is_searching {
            self.leave_the_search();
        } else if self.is_counting() {
            self.stops();
        } else {
            desk.close();
        }
    }

    fn opens_the_search(&mut self, desk: &mut Desk<Message>) {
        self.is_searching = true;
        desk.give_the_keys_to_a_field(SEARCH);
    }

    fn stops(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop.stop();
        }

        let snapshot = Rc::make_mut(&mut self.snapshot);

        snapshot.is_stopped = true;
        snapshot.is_done = false;
        snapshot.scanning_at = None;
        snapshot.root.is_scanning = false;
    }

    fn is_counted_further(&mut self, snapshot: Snapshot, desk: &Desk<Message>) {
        self.snapshot = Rc::new(snapshot);

        if self.snapshot.at(&self.trail).is_none() {
            self.trail.clear();
        }

        let root = &self.snapshot.root;

        self.chosen
            .retain(|trail| node_or_file(root, trail).is_some());
        self.seek_anew();

        if self.is_counting() {
            return;
        }

        self.stop = None;

        if self.snapshot.is_done {
            keep(&mut self.counted, Counted::of(&self.snapshot));
        }

        if self.is_chosen_by_itself {
            self.choose_the_largest(desk);
        }
    }
}

impl App for SpaceApp {
    type Message = Message;

    fn title(&self) -> String {
        words::space().to_owned()
    }

    fn icon(&self) -> Option<Picture> {
        self.icons.0.clone()
    }

    fn is_found_where_it_was(&self) -> bool {
        true
    }

    fn size(&self) -> Size {
        Size {
            width: 1000,
            height: 700,
        }
    }

    fn least_size(&self) -> Size {
        Size {
            width: 440,
            height: 440,
        }
    }

    fn pointer(&self) -> &'static str {
        "default"
    }

    fn catches_up(&mut self) -> bool {
        const NEAR: f32 = 0.002;
        const LONGEST_STEP: f32 = 0.05;

        let now = Instant::now();
        let mut has_changed = false;

        if let (Some(turning), Some(pace)) = (&mut self.turning, self.pace) {
            let step = now.duration_since(turning.last).as_secs_f32();

            turning.last = now;
            has_changed = true;

            if !turning
                .gone
                .go(1.0, step.min(LONGEST_STEP) * pace, COMES, NEAR)
            {
                self.turning = None;
            }
        }

        if let Some(undo) = &mut self.undo
            && undo.is_shown
            && undo.until.is_some_and(|until| until <= now)
        {
            undo.is_shown = false;
            has_changed = true;
        }

        has_changed
    }

    fn catches_up_at(&self) -> Option<Instant> {
        let turned = self
            .turning
            .as_ref()
            .filter(|_| self.pace.is_some())
            .map(|turning| turning.last);
        let forgotten = self
            .undo
            .as_ref()
            .filter(|undo| undo.is_shown)
            .and_then(|undo| undo.until);

        turned.into_iter().chain(forgotten).min()
    }

    fn begin(&mut self, desk: &mut Desk<Message>) {
        if self.is_imagined {
            return;
        }

        let post = desk.post();

        thread::spawn(move || {
            let small = own_icons::drawn(own_icons::SPACE, 18, None);
            let large = own_icons::drawn(own_icons::SPACE, 128, None);

            post.send(Message::Icons(small, large));
        });

        let post = desk.post();

        self.drives = Some(Drives::watched(move |told| match told {
            OfADrive::All(drives) => post.send(Message::Mounted(mounted(drives))),
            _ => post.send(Message::Nothing),
        }));

        let root = self.root.clone();

        self.start_scan(root, desk);
    }

    fn settled(&mut self, settings: &Settings, _desk: &mut Desk<Message>) {
        self.own.settled(settings);
        self.text_share = settings.text_of(&vde_toolkit::own_name()).share() as f32;
        self.pace = (!settings.motion.is_reduced()).then(|| settings.motion.pace_inside() as f32);
    }

    fn is_fitted(&mut self, width: f32, _height: f32) -> bool {
        let was_narrow = self.is_narrow();

        self.width = width;
        self.is_narrow() != was_narrow
    }

    fn has_settings(&self) -> bool {
        true
    }

    fn settings_tab(&self) -> SettingsTab {
        self.own.tab()
    }

    fn opens_its_settings(&self) -> Option<Message> {
        Some(Message::Own(OwnAsked::Open))
    }

    fn about(&self) -> Option<About> {
        Some(About {
            name: words::space(),
            sentence: words::about_sentence(),
            picture: self.icons.1.clone(),
        })
    }

    fn leaf(&self, name: &str) -> Option<Leaf<Message>> {
        if name == PLACES_LEAF {
            return Some(view::places_leaf(self));
        }

        self.own.leaf(name)
    }

    fn is_a_list(&self, leaf: &str) -> bool {
        leaf == PLACES_LEAF
    }

    fn leaf_turned(&mut self, _name: &'static str, is_open: bool, _desk: &mut Desk<Message>) {
        if !is_open {
            self.own.leaf_turned();
        }
    }

    fn dialog(&self) -> Option<Dialog<Message>> {
        self.shows_unreadable.then(|| view::unreadable_dialog(self))
    }

    fn view(&self) -> Element<Message> {
        view::window(self)
    }

    fn stepped(&self, stepping: Stepping, _: Option<&str>) -> Option<Message> {
        let goes_back = stepping == Stepping::Back
            && !self.own.is_in_front()
            && !self.shows_unreadable
            && !self.history.is_empty();

        goes_back.then_some(Message::Back)
    }

    fn commands(&self) -> Vec<Command<Message>> {
        let mut all = self.own.commands();

        if self.own.is_in_front() {
            return all;
        }

        all.extend([
            Command::new(Icon::Restart, words::rescan(), Message::Rescan)
                .on(Chord::new(Modifiers::CONTROL, Key::Letter('r'))),
            Command::new(Icon::Restart, words::rescan(), Message::Rescan)
                .on(Chord::new(Modifiers::NONE, Key::Function(5))),
            Command::new(
                Icon::FolderOpen,
                words::choose_folder(),
                Message::ChooseFolder,
            )
            .on(Chord::new(Modifiers::CONTROL, Key::Letter('o'))),
            Command::new(
                Icon::Open,
                words::show_in_files(),
                Message::Does(Deed::ShowInFiles),
            )
            .on(Chord::new(
                Modifiers::CONTROL | Modifiers::SHIFT,
                Key::Letter('o'),
            )),
            Command::new(Icon::Search, common::search(), Message::OpensTheSearch),
            Command::new(Icon::Rows, words::select_all(), Message::ChooseAll),
        ]);

        if self.undo.is_some() {
            all.push(
                Command::new(Icon::Undo, common::undo(), Message::Undo)
                    .on(Chord::new(Modifiers::CONTROL, Key::Letter('z'))),
            );
        }

        if self.can_go_up() {
            all.push(
                Command::new(Icon::Above, words::up(), Message::Up)
                    .on(Chord::new(Modifiers::ALT, Key::Up)),
            );
        }

        all
    }

    fn hears(
        &mut self,
        input: Input<'_>,
        _whole: Rect,
        _measure: &Measure,
        desk: &mut Desk<Message>,
    ) -> Heeded {
        if let Input::Held(held) = input {
            self.held = held;
            return Heeded::Not;
        }

        if self.is_covered(desk) {
            return Heeded::Not;
        }

        match input {
            Input::Pointed(at) => self.hears_the_pointer(at),
            Input::Pressed(at, button) => self.hears_a_press(at, button, desk),

            Input::Released(_, PointerButton::Left) if self.is_held => {
                self.is_held = false;
                Heeded::Anew
            }

            Input::Rested(_) if self.pointer.is_some() && !self.is_detailed => {
                self.is_detailed = true;
                Heeded::Anew
            }

            Input::Key(event) if event.stroke != vde_core::Stroke::Release => {
                self.hears_a_key(event, desk)
            }

            _ => Heeded::Not,
        }
    }

    fn update(&mut self, message: Message, desk: &mut Desk<Message>) {
        match message {
            Message::Nothing => {}
            Message::Icons(small, large) => self.icons = (small, large),
            Message::Mounted(mounted) => self.mounted = mounted,

            Message::Batch(id, snapshot) => {
                if id == self.scan_id {
                    self.is_counted_further(*snapshot, desk);
                }
            }

            Message::ScanFailed(id, why) => {
                if id != self.scan_id {
                    return;
                }

                let snapshot = Rc::make_mut(&mut self.snapshot);

                snapshot.is_done = true;
                snapshot.root.is_scanning = false;
                self.stop = None;
                desk.say(why);
            }

            Message::Scan(path) => {
                desk.leave_the_leaf();
                self.start_scan(path, desk);
            }

            Message::ChooseFolder => {
                desk.leave_the_leaf();
                self.choose_folder(desk);
            }

            Message::FolderChosen(Some(path)) => self.start_scan(path, desk),
            Message::FolderChosen(None) => {}
            Message::Rescan => self.start_scan(self.snapshot.path_of(&self.trail), desk),
            Message::Stop => self.stops(),
            Message::Back => self.goes_back(desk),
            Message::Up => self.goes_up(desk),

            Message::GoToDepth(depth) => {
                if depth < self.trail.len() {
                    let left = self.trail[..=depth].to_vec();

                    self.enters(self.trail[..depth].to_vec(), desk);
                    self.choose(vec![left], desk);
                }
            }

            Message::Press(trail) => self.press(trail, desk),

            Message::LookAt(trail, is_over) => {
                if is_over {
                    self.row = Some(trail);
                } else if self.row.as_ref() == Some(&trail) {
                    self.row = None;
                }
            }

            Message::Does(deed) => self.does(deed, desk),

            Message::DoesTo(trail, deed) => {
                if !self.is_chosen(&trail) {
                    self.choose(vec![trail], desk);
                }

                self.does(deed, desk);
            }

            Message::ChooseAll => self.choose(self.listed(), desk),

            Message::Binned(gone, trouble) => {
                if !gone.trails.is_empty() {
                    self.is_binned(gone, desk);
                }

                if let Some(trouble) = trouble {
                    desk.say(trouble);
                }
            }

            Message::Undo => self.undoes(desk),

            Message::Undone(gone, None) => desk.say(told_as_back(&gone.names)),

            Message::Undone(gone, Some(why)) => {
                let root = &mut Rc::make_mut(&mut self.snapshot).root;

                for (name, above) in gone.trails.iter().filter_map(|trail| trail.split_last()) {
                    root.remove_at(above, name);
                }

                self.chosen.clear();
                self.seek_anew();
                desk.say(why);
            }

            Message::Unreadable(is_open) => self.shows_unreadable = is_open,

            Message::Binnable(scan_id, chosen, can_be) => {
                if scan_id == self.scan_id && chosen == self.chosen {
                    self.can_be_binned = can_be;
                }
            }

            Message::SortBy(order) => self.order = order,

            Message::Seek(sought) => {
                self.sought = sought;
                self.seek_anew();
            }

            Message::OpensTheSearch => self.opens_the_search(desk),

            Message::OpensWhatIsFound => {
                let wanted = match self.chosen.as_slice() {
                    [chosen] if self.found.iter().any(|found| found.trail == *chosen) => {
                        Some(chosen.clone())
                    }

                    _ => self.found.first().map(|found| found.trail.clone()),
                };

                if let Some(trail) = wanted {
                    self.opens(trail, desk);
                }
            }

            Message::Own(asked) => self.own.update(asked, desk),
            Message::About => desk.show_the_about(),
        }
    }
}

fn told_as_back(names: &[String]) -> String {
    match names {
        [name] => words::brought_back(name),
        names => words::several_brought_back(names.len() as u64),
    }
}

pub fn key_of(trail: &Trail) -> String {
    let names: Vec<_> = trail.iter().map(|name| name.to_string_lossy()).collect();

    format!("row:{}", names.join("/"))
}

fn not_counted_yet(root: &Path, home: &Path) -> Snapshot {
    Snapshot {
        root_path: root.to_owned(),
        root: Node {
            name: root
                .file_name()
                .map_or_else(|| root.as_os_str().to_owned(), ToOwned::to_owned),
            shown: folder_label(root, home),
            is_folder: true,
            is_scanning: true,
            ..Node::default()
        },
        ..Snapshot::default()
    }
}

pub fn folder_label(path: &Path, home: &Path) -> String {
    if path == home {
        words::home().to_owned()
    } else if path == Path::new("/") {
        words::this_computer().to_owned()
    } else {
        name_of(path)
    }
}

fn is_item_binnable(path: &Path) -> bool {
    let euid = geteuid().as_raw();
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };

    if meta.uid() != euid && euid != 0 {
        return false;
    }

    let Some(parent) = path.parent() else {
        return false;
    };

    rustix::fs::access(parent, rustix::fs::Access::WRITE_OK).is_ok()
}

fn start_files(paths: &[PathBuf]) -> Result<()> {
    const FILES: &str = "vde-files";

    let failed = |source| Error::NotStarted {
        program: FILES,
        source,
    };
    let beside = env::current_exe().map_err(failed)?.with_file_name(FILES);

    let mut begun = ProcessCommand::new(beside)
        .arg("--show")
        .args(paths)
        .envs(vde_toolkit::said_to_a_new_program())
        .stdin(Stdio::null())
        .spawn()
        .map_err(failed)?;

    thread::spawn(move || begun.wait());
    Ok(())
}
