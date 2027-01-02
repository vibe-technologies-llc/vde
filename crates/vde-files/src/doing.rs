use std::{
    collections::{HashMap, HashSet, VecDeque},
    ffi::{OsStr, OsString},
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use vde_programs::FOLDER;
use vde_status::Progress;
use vde_toolkit::{
    Desk, soft_graph, wayland,
    widgets::{Entry, Icon, Question},
};
use vde_words::common;
use vde_work::{
    About, Allowed, Bin, Clash, Done, Folder, Going, Helper, May, One, Outcome, Told, Trouble, Way,
    Weight, Whose, Why, Work, checked_name, is_a_bin, is_on_the_same_drive, name_of,
};

use crate::{
    admin::{Asking, Pending},
    asking::{Compared, Doomed},
    behind::{self, Line},
    checksum::Sums,
    files::{Files, Message},
    keeping,
    pace::Pace,
    properties::{Asked, Properties},
    renaming::{Renames, Renaming},
    seen::Step,
    view, words,
};

pub const SHOWN_AT_ONCE: usize = 3;

#[derive(Clone, Debug)]
pub enum Deed {
    Start(Work),
    ReplaceForGood(Way, Vec<(PathBuf, PathBuf)>),
    GoesOn(u64, Told),
    IsDone(u64, Arc<Outcome>),
    Stop(u64),
    Decide(Clash),
    Name(Naming),
    Named(String),
    TakeTheName,
    NameAll(Renames),
    Take(bool),
    Paste,
    Drop(Vec<PathBuf>, PathBuf),
    Keep(Arc<wayland::Gift>, PathBuf),
    LookedAt(u64, Vec<PathBuf>),
    Dropped(Vec<PathBuf>, PathBuf, Between),
    Found(Box<About>, Vec<String>),
    FoundAnew(u64, Vec<One>),
    ThrowAway,
    Delete,
    ForgetWhatFailed,
    RetryAsAdministrator,
    EmptyTheBin,
    DeleteAfterAsking(Vec<PathBuf>),
    Undo,
    Redo,
    TellAbout(Vec<PathBuf>),
    Weighs(u64, Weight, bool),
    Allow(Allowed),
    AllowInside,
    Properties(Asked),
    LeaveAnyway,
    GoOnBehind,
    CutIsBrought(Arc<Vec<PathBuf>>),
    Compared(PathBuf, Compared),
    Doom,
    Spare,
    NotNow,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Naming {
    Anew(PathBuf),
    AFolder,
    AFile,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Between {
    into_a_bin: bool,
    is_one_drive: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Cut {
    paths: Vec<PathBuf>,
    number: u64,
}

pub struct Clashing {
    work: Work,
    cut: Option<Cut>,
    pub there: Vec<PathBuf>,
    pub compared: Option<Compared>,
}

pub struct Looking {
    number: u64,
    work: Work,
    cut: Option<Cut>,
}

pub struct Running {
    pub number: u64,
    pub told: Option<Told>,
    pub work: Work,
    pub began: Instant,
    going: Option<Arc<Going>>,
    cut: Option<Cut>,
    gone: HashSet<PathBuf>,
    empties: HashSet<PathBuf>,
    was_stopped: bool,
    pub(crate) line: Line,
    pub(crate) goes_on_alone: bool,
    pub(crate) is_remembered: bool,
    pub(crate) pace: Pace,
}

pub struct Failed {
    pub number: u64,
    pub work: Work,
    pub went: u64,
    pub troubles: Vec<Trouble>,
    pub retries: Option<Work>,
    pub pace: Pace,
}

#[derive(Default)]
pub struct Doing {
    pub running: Vec<Running>,
    pub failed: Option<Failed>,
    pub looking: Vec<Looking>,
    pub clashing: Option<Clashing>,
    clashing_next: VecDeque<Clashing>,
    pub doomed: Option<Doomed>,
    pub naming: Option<Naming>,
    pub renaming: Option<Renaming>,
    pub is_named_in_place: bool,
    pub selects: usize,
    pub typed: String,
    pub cut: Rc<HashSet<PathBuf>>,
    pub about: About,
    pub properties: Option<Properties>,
    cut_number: u64,
    counting: Option<Arc<Going>>,
    pub(crate) summing: Option<Arc<Going>>,
    done: Vec<Vec<Done>>,
    undone: Vec<Vec<Done>>,
    last: u64,
    leaves: bool,
    leaves_it_behind: bool,
    pub(crate) line: Option<Line>,
    progress: Progress,
    pub small_graphs: [soft_graph::Kept; SHOWN_AT_ONCE],
    pub large_graph: soft_graph::Kept,
    emptied_was_read: Option<Instant>,
}

impl Running {
    pub fn of(number: u64, work: Work, going: Option<Arc<Going>>, line: Line) -> Self {
        Self {
            gone: HashSet::new(),
            empties: work
                .empties()
                .iter()
                .filter_map(|path| path.parent())
                .collect::<HashSet<_>>()
                .into_iter()
                .map(Path::to_path_buf)
                .collect(),
            number,
            told: None,
            work,
            began: Instant::now(),
            going,
            cut: None,
            was_stopped: false,
            line,
            goes_on_alone: false,
            is_remembered: false,
            pace: Pace::default(),
        }
    }

    pub fn goes_on(&mut self, told: Told) {
        self.pace.notes(self.began.elapsed(), told.done);
        self.gone.extend(told.gone.iter().cloned());
        self.told = Some(told);
    }

    pub fn is_worth_showing(&self) -> bool {
        self.began.elapsed() >= behind::WORTH_SHOWING
    }

    pub(crate) fn brought_of_a_cut(&self, outcome: &Outcome) -> Option<&[PathBuf]> {
        let cut = self.cut.as_ref()?;

        let remaining = left_of(&cut.paths, outcome);
        let is_over = !self.was_stopped() && outcome.failed.is_empty();

        (is_over || remaining.len() < cut.paths.len()).then_some(&cut.paths)
    }

    pub fn is_by_the_helper(&self) -> bool {
        self.going.is_none()
    }

    pub fn was_stopped(&self) -> bool {
        self.was_stopped || self.going.as_ref().is_some_and(|going| going.is_stopped())
    }

    pub fn stops(&mut self, helper: Option<&Helper>) {
        self.was_stopped = true;

        match (&self.going, helper) {
            (Some(going), _) => going.stop(),
            (None, Some(helper)) => helper.stop(self.number),
            (None, None) => {}
        }
    }
}

impl Naming {
    pub fn asked(&self) -> String {
        match self {
            Self::Anew(path) => words::naming_anew(name_of(path)),
            Self::AFolder => words::naming_folder().to_owned(),
            Self::AFile => words::naming_file().to_owned(),
        }
    }

    fn at_first(&self) -> String {
        match self {
            Self::Anew(path) => name_of(path),
            Self::AFolder => words::naming_default_folder().to_owned(),
            Self::AFile => words::naming_default_file().to_owned(),
        }
    }

    pub fn name_for(&self, typed: &str) -> OsString {
        match self {
            Self::Anew(path) => path
                .file_name()
                .map_or_else(|| OsString::from(typed), |was| typed_name(was, typed)),
            Self::AFolder | Self::AFile => OsString::from(typed),
        }
    }

    fn selects(&self, is_a_folder: bool) -> usize {
        let name = self.at_first();

        name.find(".tar.")
            .or_else(|| name.rfind('.'))
            .filter(|at| *at > 0 && !is_a_folder)
            .unwrap_or(name.len())
    }
}

impl Clashing {
    fn the_only_two(&self) -> Option<(PathBuf, PathBuf)> {
        let [existing] = self.there.as_slice() else {
            return None;
        };
        let Work::Bring { paths, .. } = &self.work else {
            return None;
        };

        let new = paths
            .iter()
            .find(|path| path.file_name() == existing.file_name())?;

        Some((new.clone(), existing.clone()))
    }

    pub fn is_of_a_folder(&self) -> bool {
        self.compared
            .as_ref()
            .is_some_and(|compared| compared.existing.is_folder())
    }
}

impl Doing {
    pub(crate) fn is_at_work(&self) -> bool {
        !self.running.is_empty() || !self.looking.is_empty()
    }

    pub(crate) fn is_gone(&self, path: &Path) -> bool {
        self.running
            .iter()
            .any(|running| running.gone.contains(path))
    }

    pub(crate) fn is_emptied_and_was_just_read(&mut self, folder: &Path) -> bool {
        const EVERY: Duration = Duration::from_secs(2);

        if !self
            .running
            .iter()
            .any(|running| running.empties.contains(folder))
        {
            return false;
        }

        let was_just_read = self
            .emptied_was_read
            .is_some_and(|read| read.elapsed() < EVERY);

        if !was_just_read {
            self.emptied_was_read = Some(Instant::now());
        }

        was_just_read
    }

    fn percent(&self) -> Option<u8> {
        let told: Vec<&Told> = self
            .running
            .iter()
            .filter_map(|running| running.told.as_ref())
            .collect();
        let done: f64 = told.iter().map(|told| told.done as f64).sum();
        let whole: f64 = told.iter().map(|told| told.whole as f64).sum();

        (whole > 0.0).then(|| (done / whole * 100.0).clamp(0.0, 100.0) as u8)
    }

    fn tell_how_far_it_is(&mut self) {
        let percent = self.percent();

        self.progress.is_at("vde-files", percent);
    }

    pub fn lose_what_the_helper_did(&mut self) -> bool {
        let before = self.running.len();

        self.running.retain(|running| running.going.is_some());
        self.tell_how_far_it_is();
        self.running.len() < before
    }

    #[cfg(test)]
    pub(crate) fn remembered(&self) -> usize {
        self.done.len()
    }

    pub fn note_copied(&mut self) {
        self.cut_number = behind::next_number();
        self.cut = Rc::default();
    }

    pub(crate) fn remembers(&mut self, work: Option<&Work>, done: Vec<Done>) {
        if done.is_empty() {
            return;
        }

        let is_undone = matches!(work, Some(Work::Undo(_)));
        let is_anew = !is_undone && !matches!(work, Some(Work::DoAgain(_)));

        if is_anew {
            self.undone.clear();
        }

        let remembered = if is_undone {
            &mut self.undone
        } else {
            &mut self.done
        };

        remembered.push(done);

        if remembered.len() > behind::REMEMBERED {
            remembered.remove(0);
        }
    }
}

impl Files {
    pub fn is_in_the_bin(&self) -> bool {
        self.shown().listing.folder.is_a_bin()
    }

    pub fn does(&mut self, deed: Deed, desk: &mut Desk<Message>) {
        match deed {
            Deed::Start(work) => self.start_work(work, desk),

            Deed::ReplaceForGood(way, all) => {
                for (by, into) in all {
                    self.start_now(
                        Work::Bring {
                            paths: vec![by],
                            into,
                            way,
                            clash: Clash::ReplaceForGood,
                        },
                        desk,
                    );
                }
            }

            Deed::GoesOn(number, told) => self.goes_on(number, told),

            Deed::IsDone(number, outcome) => {
                self.is_done(number, &outcome, desk);
                self.look_into_the_bin(desk);
            }

            Deed::Decide(clash) => self.decide(clash, desk),
            Deed::Named(name) => self.doing.typed = name,
            Deed::TakeTheName => self.take_the_name(desk),
            Deed::NameAll(said) => self.name_all(said, desk),
            Deed::Take(are_cut) => self.take_with(are_cut, desk),
            Deed::Paste => desk.paste_files(),
            Deed::Drop(paths, into) => Self::look_between(paths, into, desk),
            Deed::Keep(gift, into) => keeping::keep(gift, into, desk),
            Deed::LookedAt(number, there) => self.looked_at(number, there, desk),

            Deed::Dropped(paths, into, between) => {
                self.offer_what_to_do(paths, &into, between, desk);
            }

            Deed::Found(about, kinds) => self.show_what_was_found(*about, kinds, desk),

            Deed::FoundAnew(number, all) => {
                if self.doing.about.number == number {
                    let is_other = |(one, other): (&One, &One)| one.changed != other.changed;

                    if self.doing.about.all.iter().zip(&all).any(is_other)
                        && let Some(shown) = &mut self.doing.properties
                    {
                        shown.sums = Sums::default();
                    }

                    self.doing.about.all = all;
                }
            }

            Deed::ThrowAway => self.throw_away(desk),
            Deed::Delete => self.ask_to_delete(self.shown().listing.chosen_paths(), desk),

            Deed::ForgetWhatFailed => {
                self.doing.failed = None;
                self.shows_the_work(None);
            }

            Deed::RetryAsAdministrator => {
                if let Some(work) = self.doing.failed.take().and_then(|failed| failed.retries) {
                    self.administer(Asking::Begin(Some(Box::new(Pending::Do(work, None)))), desk);
                }
            }

            Deed::Undo => self.undo(desk),
            Deed::Redo => self.redo(desk),

            Deed::TellAbout(paths) => self.tell_about(&paths, desk),
            Deed::Properties(asked) => self.show_in_the_properties(asked, desk),
            Deed::Allow(allowed) => self.allow(vec![allowed], false, desk),
            Deed::AllowInside => self.allow_inside(desk),

            Deed::Weighs(number, weight, is_counted) => {
                if self.doing.about.number == number {
                    self.doing.about.weight = weight;
                    self.doing.about.is_counted = is_counted;
                }
            }

            Deed::Stop(number) => {
                self.stop(number);
            }

            Deed::Name(naming) => {
                let is_a_folder = match &naming {
                    Naming::Anew(path) => self.kind_of(path) == FOLDER,
                    Naming::AFolder => true,
                    Naming::AFile => false,
                };

                self.doing.typed = naming.at_first();
                self.doing.selects = naming.selects(is_a_folder);
                self.doing.is_named_in_place = matches!(
                    &naming,
                    Naming::Anew(path) if self.shown().listing.place_of(path).is_some()
                );
                self.doing.naming = Some(naming);

                if !self.doing.is_named_in_place {
                    desk.raise(view::NAMING);
                }
            }

            Deed::DeleteAfterAsking(paths) => self.ask_to_delete(paths, desk),
            Deed::EmptyTheBin if !self.is_in_the_bin() => self.gather_what_is_in_the_bin(desk),

            Deed::EmptyTheBin => {
                let all = self
                    .shown()
                    .listing
                    .folder
                    .entries
                    .iter()
                    .map(|entry| self.shown().path().join(&entry.name))
                    .filter(|path| !self.doing.is_gone(path))
                    .collect();

                self.ask_to_delete(all, desk);
            }

            Deed::LeaveAnyway => {
                self.doing.leaves = true;
                self.doing.looking.clear();
                self.doing.clashing_next.clear();

                let numbers: Vec<u64> = self
                    .doing
                    .running
                    .iter()
                    .map(|running| running.number)
                    .collect();

                for number in numbers {
                    self.stop(number);
                }

                self.leave_once_done(desk);
            }

            Deed::GoOnBehind => {
                self.doing.leaves_it_behind = true;
                self.leave_it_behind_once_looked(desk);
            }

            Deed::CutIsBrought(paths) => {
                let holds_it = self.doing.cut.len() == paths.len()
                    && paths.iter().all(|path| self.doing.cut.contains(path));

                if holds_it {
                    self.doing.cut = Rc::default();
                    desk.forget_the_cut();
                }
            }

            Deed::Compared(existing, both) => {
                if let Some(clashing) = self
                    .doing
                    .clashing
                    .as_mut()
                    .filter(|clashing| clashing.there.as_slice() == [existing.as_path()])
                {
                    clashing.compared = Some(both);
                }
            }

            Deed::Doom => {
                if let Some(doomed) = self.doing.doomed.take() {
                    self.does(doomed.starts, desk);
                }
            }

            Deed::Spare => self.doing.doomed = None,

            Deed::NotNow => {
                self.doing.clashing = None;
                self.doing.naming = None;
                self.doing.renaming = None;
                self.packer.close_the_dialog();
                self.plugged.close_the_lock();
                self.shares.close_the_door();
                desk.leave_the_leaf();
            }
        }
    }

    fn tell_about(&mut self, paths: &[PathBuf], desk: &mut Desk<Message>) {
        self.stop_counting();
        self.doing.last += 1;
        self.doing.properties = None;
        self.doing.about = About {
            number: self.doing.last,
            ..About::default()
        };

        let listed: Vec<(PathBuf, Option<String>)> = paths
            .iter()
            .map(|path| {
                let entry = self.shown().listing.entry_at(path);

                (path.clone(), entry.map(|entry| entry.kind.clone()))
            })
            .collect();
        let (number, mimes, post) = (self.doing.last, Arc::clone(&self.mimes), desk.post());

        thread::spawn(move || {
            let paths: Vec<PathBuf> = listed.iter().map(|(path, _)| path.clone()).collect();
            let about = About::of(&paths, number);
            let listed: HashMap<PathBuf, Option<String>> = listed.into_iter().collect();

            let kinds = about
                .all
                .iter()
                .map(|one| {
                    listed
                        .get(&one.path)
                        .cloned()
                        .flatten()
                        .unwrap_or_else(|| mimes.of_a_file(&one.path))
                })
                .collect();

            post.send(Message::Do(Deed::Found(Box::new(about), kinds)))
        });
    }

    fn show_what_was_found(&mut self, about: About, kinds: Vec<String>, desk: &mut Desk<Message>) {
        const EVERY: Duration = Duration::from_millis(150);

        let number = about.number;

        if number != self.doing.about.number {
            return;
        }

        if about.all.is_empty() {
            desk.say(words::gone_now());
            return;
        }

        let going = Arc::new(Going::new(|_| {}));
        let (post, all, still) = (desk.post(), about.paths(), Arc::clone(&going));

        self.doing.about = about;
        self.doing.properties = Some(Properties {
            kinds,
            ..Properties::default()
        });
        self.doing.counting = Some(going);
        self.tell_the_facts(desk, number);

        thread::spawn(move || {
            let mut whole = Weight::default();
            let mut said_at = Instant::now();

            for path in all {
                let one = Weight::of(&path, &still, &mut |so_far| {
                    if said_at.elapsed() > EVERY {
                        said_at = Instant::now();
                        post.send(Message::Do(Deed::Weighs(number, whole.and(so_far), false)));
                    }
                });

                whole = whole.and(&one);
            }

            post.send(Message::Do(Deed::Weighs(number, whole, true)))
        });
    }

    fn look_at_the_told_again(&self, desk: &Desk<Message>) {
        if self.doing.about.all.is_empty() {
            return;
        }

        let (mut about, post) = (self.doing.about.clone(), desk.post());

        thread::spawn(move || {
            about.look_again();
            post.send(Message::Do(Deed::FoundAnew(about.number, about.all)))
        });
    }

    pub fn stop_counting(&mut self) {
        let all = [self.doing.counting.take(), self.doing.summing.take()];

        for going in all.into_iter().flatten() {
            going.stop();
        }
    }

    fn allow(&mut self, allowed: Vec<Allowed>, goes_inside: bool, desk: &mut Desk<Message>) {
        self.start_now(
            Work::Allow {
                paths: self.doing.about.paths(),
                allowed,
                goes_inside,
            },
            desk,
        );
    }

    fn allow_inside(&mut self, desk: &mut Desk<Message>) {
        let Some(mode) = self.doing.about.shared(|one| one.mode) else {
            return;
        };
        let allowed = Whose::ALL
            .into_iter()
            .filter_map(|whose| Some(Allowed::To(whose, May::of(mode, whose)?)))
            .chain(self.doing.about.shared(|one| one.group).map(Allowed::Group))
            .collect();

        self.allow(allowed, true, desk);
    }

    pub fn leave(&mut self, desk: &mut Desk<Message>) {
        if !self.doing.is_at_work() {
            desk.close();
            return;
        }

        if self.doing.looking.is_empty()
            && self
                .doing
                .running
                .iter()
                .all(|running| running.goes_on_alone)
        {
            self.goes_on_behind(desk);
            return;
        }

        desk.ask(
            Question::new(
                words::leave_title().to_owned(),
                words::leave_about().to_owned(),
                words::leave_going_on(),
                Message::Do(Deed::GoOnBehind),
            )
            .or(common::not_now())
            .or_else(words::leave_accept(), Message::Do(Deed::LeaveAnyway)),
        );
    }

    fn leave_it_behind_once_looked(&mut self, desk: &mut Desk<Message>) {
        if self.doing.clashing.is_some() {
            self.doing.leaves_it_behind = false;
        }

        if !self.doing.leaves_it_behind || !self.doing.looking.is_empty() {
            return;
        }

        if self.doing.running.is_empty() {
            desk.close();
        } else {
            self.goes_on_behind(desk);
        }
    }

    fn leave_once_done(&self, desk: &mut Desk<Message>) {
        if self.doing.leaves && !self.doing.is_at_work() {
            desk.close();
        }
    }

    pub fn bring(&mut self, files: wayland::Files, desk: &mut Desk<Message>) {
        if files.paths.is_empty() {
            return;
        }

        if files.are_cut && self.is_bringing_cut(&files.paths) {
            return;
        }

        let way = if files.are_cut { Way::Move } else { Way::Copy };
        let cut = files.are_cut.then(|| Cut {
            paths: files.paths.clone(),
            number: self.doing.cut_number,
        });

        self.start_work_for(
            Work::Bring {
                paths: files.paths,
                into: self.shown().path().to_path_buf(),
                way,
                clash: Clash::KeepBoth,
            },
            cut,
            desk,
        );
    }

    fn is_bringing_cut(&self, paths: &[PathBuf]) -> bool {
        let matches = |cut: &Option<Cut>| {
            cut.as_ref()
                .is_some_and(|cut| same_paths(&cut.paths, paths))
        };

        self.doing
            .clashing
            .iter()
            .chain(&self.doing.clashing_next)
            .any(|clashing| matches(&clashing.cut))
            || self
                .doing
                .looking
                .iter()
                .any(|looking| matches(&looking.cut))
            || self
                .doing
                .running
                .iter()
                .any(|running| matches(&running.cut))
    }

    fn running(&mut self, number: u64) -> Option<&mut Running> {
        self.doing
            .running
            .iter_mut()
            .find(|running| running.number == number)
    }

    fn start_work(&mut self, work: Work, desk: &mut Desk<Message>) {
        self.start_work_for(work, None, desk);
    }

    fn start_work_for(&mut self, work: Work, cut: Option<Cut>, desk: &mut Desk<Message>) {
        if !matches!(work, Work::Bring { .. }) {
            self.start_now_for(work, cut, desk);
            return;
        }

        if self
            .doing
            .looking
            .iter()
            .any(|looking| looking.work == work)
        {
            return;
        }

        self.doing.last += 1;

        let (number, post) = (self.doing.last, desk.post());

        self.doing.looking.push(Looking {
            number,
            work: work.clone(),
            cut,
        });
        thread::spawn(move || {
            let there = work.clashes();

            post.send(Message::Do(Deed::LookedAt(number, there)))
        });
    }

    fn looked_at(&mut self, number: u64, there: Vec<PathBuf>, desk: &mut Desk<Message>) {
        let Some(at) = self
            .doing
            .looking
            .iter()
            .position(|looking| looking.number == number)
        else {
            return;
        };
        let Looking { work, cut, .. } = self.doing.looking.remove(at);

        if there.is_empty() {
            self.start_now_for(work, cut, desk);
            self.leave_it_behind_once_looked(desk);
            return;
        }

        let is_asked_about = self
            .doing
            .clashing
            .iter()
            .chain(&self.doing.clashing_next)
            .any(|clashing| clashing.work == work);

        if !is_asked_about {
            self.doing.clashing_next.push_back(Clashing {
                work,
                cut,
                there,
                compared: None,
            });
        }

        if self.doing.clashing.is_none() {
            self.ask_about_the_next_clash(desk);
        }

        self.leave_it_behind_once_looked(desk);
    }

    pub fn ask_about_the_next_clash(&mut self, desk: &mut Desk<Message>) {
        self.doing.clashing = self.doing.clashing_next.pop_front();

        if let Some(clashing) = &self.doing.clashing {
            if let Some((new, existing)) = clashing.the_only_two() {
                self.compares(new, existing, desk);
            }

            desk.answer_a_press();
            desk.raise(view::CLASHING);
        }
    }

    fn decide(&mut self, clash: Clash, desk: &mut Desk<Message>) {
        desk.leave_the_leaf();

        if let Some(Clashing {
            work: Work::Bring {
                paths, into, way, ..
            },
            cut,
            ..
        }) = self.doing.clashing.take()
        {
            self.start_now_for(
                Work::Bring {
                    paths,
                    into,
                    way,
                    clash,
                },
                cut,
                desk,
            );
        }
    }

    fn stop(&mut self, number: u64) {
        let helper = self.admin.helper().cloned();

        if let Some(running) = self.running(number) {
            running.stops(helper.as_ref());
        }
    }

    pub fn start_now(&mut self, work: Work, desk: &Desk<Message>) {
        self.start_now_for(work, None, desk);
    }

    pub(crate) fn start_now_for(&mut self, work: Work, cut: Option<Cut>, desk: &Desk<Message>) {
        let number = behind::next_number();

        if let (Some(helper), Some(line)) = (self.admin.helper(), self.admin.line.clone()) {
            let running = Running {
                cut,
                ..Running::of(number, work.clone(), None, line)
            };

            behind::is_begun(&running);
            helper.does(number, work);
            self.doing.running.push(running);
            return;
        }

        let line = self
            .doing
            .line
            .get_or_insert_with(|| Line::to(desk.post()))
            .clone();
        let (says, ends) = (line.clone(), line.clone());
        let going = Arc::new(Going::new(move |told| {
            says.send(Message::Do(Deed::GoesOn(number, told)));
        }));

        let running = Running {
            cut,
            ..Running::of(number, work.clone(), Some(Arc::clone(&going)), line)
        };

        behind::is_begun(&running);
        self.doing.running.push(running);

        thread::spawn(move || {
            let outcome = work.done_by(&Bin::of_the_person(), &going);

            ends.send(Message::Do(Deed::IsDone(number, Arc::new(outcome))))
        });
    }

    fn goes_on(&mut self, number: u64, told: Told) {
        if let Some(running) = self.running(number) {
            running.goes_on(told);
        }

        self.take_out_what_is_gone();
        self.doing.tell_how_far_it_is();
    }

    pub(crate) fn take_out_what_is_gone(&mut self) {
        let emptying = self
            .doing
            .running
            .iter()
            .filter(|running| !running.gone.is_empty());

        for running in emptying {
            let all = self
                .seen
                .values_mut()
                .filter(|seen| running.empties.iter().any(|folder| seen.shows(folder)));

            for seen in all {
                seen.loses(&running.gone);
            }
        }
    }

    fn is_done(&mut self, number: u64, outcome: &Outcome, desk: &mut Desk<Message>) {
        let finished = self
            .doing
            .running
            .extract_if(.., |running| running.number == number)
            .next();

        self.doing.tell_how_far_it_is();

        let was_stopped = finished.as_ref().is_some_and(Running::was_stopped);
        let is_remembered = finished.as_ref().is_some_and(|one| one.is_remembered);

        if let Some(paths) = finished
            .as_ref()
            .and_then(|one| one.brought_of_a_cut(outcome))
        {
            behind::the_cut_is_brought(paths);
        }

        let (work, cut, empties, pace) = match finished {
            Some(running) => (
                Some(running.work),
                running.cut,
                running.empties,
                running.pace,
            ),
            None => (None, None, HashSet::new(), Pace::default()),
        };
        let finished = work.clone();
        let is_denied = outcome.done.is_empty()
            && outcome.deleted == 0
            && !outcome.failed.is_empty()
            && outcome
                .failed
                .iter()
                .all(|trouble| trouble.why == Why::Denied);

        let is_on_a_share = work.as_ref().is_some_and(|work| {
            work.touches()
                .into_iter()
                .any(|path| self.shares.hold(path))
        });

        if let Some(Work::Bin(paths)) = &work
            && is_denied
            && is_on_a_share
        {
            let failed: Vec<Trouble> = paths
                .iter()
                .zip(&outcome.failed)
                .map(|(path, trouble)| {
                    if self.shares.hold(path) {
                        Trouble {
                            told: String::new(),
                            why: Why::NotBinned(path.clone()),
                            at: None,
                        }
                    } else {
                        trouble.clone()
                    }
                })
                .collect();

            self.tell_what_failed(&failed, None, desk);
            self.leave_once_done(desk);
            return;
        }

        if is_denied
            && is_on_a_share
            && let Some(note) = self.shares.nfs_denied_writing(&self.shown().listing.folder)
        {
            desk.say(note);
            self.leave_once_done(desk);
            return;
        }

        if let Some(work) =
            work.filter(|_| is_denied && !is_on_a_share && self.admin.helper().is_none())
        {
            self.offer_an_administrator(Pending::Do(work, cut), desk);
            self.leave_once_done(desk);
            return;
        }

        if let Some(cut) = cut {
            self.finish_cut(cut, outcome, was_stopped, desk);
        }

        if !is_remembered {
            self.doing
                .remembers(finished.as_ref(), outcome.done.clone());
        }

        if outcome
            .done
            .iter()
            .any(|done| matches!(done, Done::Binned(_)))
        {
            self.keep_their_bins_in_mind(outcome);
            self.read_the_bin_again(desk);
        }

        self.ask_for_the_password(finished.as_ref(), outcome, desk);
        self.look_at_the_told_again(desk);
        self.show_what_came(outcome, desk);
        self.read_what_was_emptied(empties, desk);

        let may_retry = !was_stopped && !is_on_a_share && self.admin.helper().is_none();
        let failed = finished.clone().map(|work| Failed {
            number,
            went: match &work {
                Work::Delete(_) => outcome.deleted,
                _ => outcome.done.len() as u64,
            },
            retries: matches!(work, Work::Delete(_))
                .then(|| Work::Delete(outcome.stays.clone()))
                .filter(|_| may_retry && outcome.failed.iter().any(|one| one.why == Why::Denied)),
            work,
            troubles: Vec::new(),
            pace,
        });

        self.tell_what_failed(&outcome.failed, failed, desk);

        if was_stopped && matches!(finished, Some(Work::Delete(_))) {
            desk.say(words::stopped_deleting(outcome.deleted));
        }

        if let Some(Work::Bring { way, .. }) = finished
            && let Some(doomed) = what_would_be_replaced_for_good(way, &outcome.failed)
        {
            self.asks_before(doomed, desk);
        }

        self.leave_once_done(desk);
    }

    fn read_what_was_emptied(&mut self, empties: HashSet<PathBuf>, desk: &Desk<Message>) {
        for folder in empties {
            self.read_again(&folder, desk);
        }
    }

    fn keep_their_bins_in_mind(&self, outcome: &Outcome) {
        if self.admin.helper().is_none() {
            return;
        }

        let bin = Bin::of_the_person();

        for done in &outcome.done {
            if let Done::Binned(binned) = done {
                bin.keep_in_mind(binned);
            }
        }
    }

    fn finish_cut(
        &mut self,
        cut: Cut,
        outcome: &Outcome,
        was_stopped: bool,
        desk: &mut Desk<Message>,
    ) {
        if cut.number != self.doing.cut_number {
            return;
        }

        let remaining = left_of(&cut.paths, outcome);

        if remaining.is_empty() || (!was_stopped && outcome.failed.is_empty()) {
            self.doing.cut = Rc::default();
            desk.forget_the_cut();
            return;
        }

        if remaining.len() < cut.paths.len() && !self.doing.cut.is_empty() {
            self.doing.cut_number = behind::next_number();
            self.doing.cut = Rc::new(remaining.iter().cloned().collect());
            desk.leave_cut(remaining);
        }
    }

    fn show_what_came(&mut self, outcome: &Outcome, desk: &Desk<Message>) {
        let names: Vec<OsString> = outcome
            .shows
            .iter()
            .filter(|path| path.parent() == Some(self.shown().path()))
            .filter_map(|path| Some(path.file_name()?.to_owned()))
            .collect();

        for side in self.sides() {
            self.step(side, Step::Again, desk);
        }

        if !names.is_empty() {
            self.shown_mut().choose_once_read(names);
        }

        for side in self.sides() {
            self.look_again(side, desk);
        }
    }

    fn tell_what_failed(
        &mut self,
        failed: &[Trouble],
        of: Option<Failed>,
        desk: &mut Desk<Message>,
    ) {
        let unbinned: Vec<PathBuf> = failed
            .iter()
            .filter_map(|trouble| match &trouble.why {
                Why::NotBinned(path) => Some(path.clone()),
                Why::Denied
                | Why::TooLong
                | Why::NotReplaced { .. }
                | Why::Locked(_)
                | Why::WrongPassword(_)
                | Why::Cut
                | Why::Other => None,
            })
            .collect();
        let troubles: Vec<Trouble> = failed
            .iter()
            .filter(|trouble| {
                !matches!(
                    trouble.why,
                    Why::NotBinned(_)
                        | Why::NotReplaced { .. }
                        | Why::Locked(_)
                        | Why::WrongPassword(_)
                )
            })
            .cloned()
            .collect();

        if !unbinned.is_empty() {
            let asked = match unbinned.as_slice() {
                [path] => words::unbinned_one(name_of(path)),
                several => words::unbinned_many(several.len() as u64),
            };

            self.asks_before(
                Doomed {
                    asked,
                    about: words::unbinned_about(),
                    title: common::delete(),
                    answer: common::delete(),
                    paths: unbinned.clone(),
                    starts: Deed::Start(Work::Delete(unbinned)),
                },
                desk,
            );
        }

        let is_listed = |of: &Failed| {
            self.chooser.is_none() && (troubles.len() > 1 || matches!(of.work, Work::Delete(_)))
        };

        match (troubles.first(), of.filter(is_listed)) {
            (None, _) => {}
            (Some(_), Some(of)) => self.doing.failed = Some(Failed { troubles, ..of }),
            (Some(trouble), None) => desk.say(trouble.told.clone()),
        }
    }

    pub(crate) fn named_in_place(&self) -> Option<&Path> {
        match &self.doing.naming {
            Some(Naming::Anew(path)) if self.doing.is_named_in_place => Some(path),
            _ => None,
        }
    }

    pub(crate) fn end_the_naming_in_place(&mut self, desk: &mut Desk<Message>) {
        if self.named_in_place().is_some() {
            self.take_the_name(desk);
        }
    }

    fn take_the_name(&mut self, desk: &mut Desk<Message>) {
        let Some(naming) = self.doing.naming.take() else {
            return;
        };
        let typed = std::mem::take(&mut self.doing.typed);

        let name = naming.name_for(&typed);

        desk.leave_the_leaf();

        if let Naming::Anew(path) = &naming
            && path.file_name() == Some(name.as_os_str())
        {
            return;
        }

        if let Err(error) = checked_name(&name) {
            desk.say(error.told());
            return;
        }

        let folder = self.shown().path().to_path_buf();
        let work = match naming {
            Naming::Anew(path) => Work::Rename { path, name },
            Naming::AFolder => Work::MakeAFolder(folder.join(name)),
            Naming::AFile => Work::MakeAFile(folder.join(name)),
        };

        self.start_now(work, desk);
    }

    fn name_all(&mut self, said: Renames, desk: &mut Desk<Message>) {
        match (said, &mut self.doing.renaming) {
            (Renames::Begin, _) => {
                self.doing.renaming = Some(Renaming::of(&self.shown().listing));
                desk.raise(view::RENAMING);
            }

            (Renames::By(by), Some(renaming)) => renaming.is_by(by),
            (Renames::Typed(field, text), Some(renaming)) => renaming.is_typed(field, text),

            (Renames::Done, renaming) => {
                if let Some(renaming) = renaming.take_if(|renaming| renaming.is_ready()) {
                    desk.leave_the_leaf();
                    self.start_now(Work::RenameAll(renaming.names()), desk);
                }
            }

            (Renames::By(_) | Renames::Typed(..), None) => {}
        }
    }

    fn take_with(&mut self, are_cut: bool, desk: &mut Desk<Message>) {
        let paths = self.shown().listing.chosen_paths();

        self.take_paths(paths, are_cut, desk);
    }

    pub(crate) fn take_paths(
        &mut self,
        paths: Vec<PathBuf>,
        are_cut: bool,
        desk: &mut Desk<Message>,
    ) {
        if paths.is_empty() {
            return;
        }

        desk.announce(if are_cut {
            words::taken_cut(paths.len() as u64)
        } else {
            words::taken_copied(paths.len() as u64)
        });
        self.doing.cut_number = behind::next_number();
        self.doing.cut = Rc::new(if are_cut {
            paths.iter().cloned().collect()
        } else {
            HashSet::new()
        });
        desk.copy_files(wayland::Files { paths, are_cut });
    }

    fn look_between(paths: Vec<PathBuf>, into: PathBuf, desk: &Desk<Message>) {
        let paths: Vec<PathBuf> = paths
            .into_iter()
            .filter(|path| *path != into && path.parent() != Some(&into))
            .collect();
        let Some(first) = paths.first().cloned() else {
            return;
        };
        let post = desk.post();

        thread::spawn(move || {
            let between = Between {
                into_a_bin: is_a_bin(&into),
                is_one_drive: is_on_the_same_drive(&first, &into),
            };

            post.send(Message::Do(Deed::Dropped(paths, into, between)))
        });
    }

    fn offer_what_to_do(
        &mut self,
        paths: Vec<PathBuf>,
        into: &Path,
        between: Between,
        desk: &mut Desk<Message>,
    ) {
        if between.into_a_bin {
            self.start_now(Work::Bin(paths), desk);
            return;
        }

        let entry = |icon, text: &str, way| Entry {
            means: Message::Do(Deed::Start(Work::Bring {
                paths: paths.clone(),
                into: into.to_path_buf(),
                way,
                clash: Clash::KeepBoth,
            })),
            icon,
            text: text.to_owned(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        };
        let mut ways = vec![
            entry(Icon::Arrow, words::drop_move(), Way::Move),
            entry(Icon::Copy, words::drop_copy(), Way::Copy),
        ];

        if !between.is_one_drive {
            ways.reverse();
        }

        ways.push(entry(Icon::Link, words::drop_link(), Way::Link));

        let nothing = Entry {
            means: Message::Do(Deed::NotNow),
            icon: Icon::Close,
            text: words::drop_nothing().to_owned(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        };

        desk.answer_a_press();
        desk.offer(vec![ways, vec![nothing]]);
    }

    fn throw_away(&mut self, desk: &mut Desk<Message>) {
        let paths = self.shown().listing.chosen_paths();

        if paths.is_empty() {
            return;
        }

        if self.is_in_the_bin() {
            self.ask_to_delete(paths, desk);
        } else {
            self.start_now(Work::Bin(paths), desk);
        }
    }

    fn gather_what_is_in_the_bin(&self, desk: &Desk<Message>) {
        let (mimes, gathered) = (Arc::clone(&self.mimes), desk.post());

        thread::spawn(move || {
            let bin = Bin::of_the_person().files();
            let all = Folder::read(bin.clone(), &mimes)
                .map(|folder| {
                    folder
                        .entries
                        .iter()
                        .map(|entry| bin.join(&entry.name))
                        .collect()
                })
                .unwrap_or_default();

            gathered.send(Message::Do(Deed::DeleteAfterAsking(all)))
        });
    }

    fn ask_to_delete(&mut self, paths: Vec<PathBuf>, desk: &mut Desk<Message>) {
        let asked = match paths.as_slice() {
            [] => return,
            [path] => words::delete_one(self.shown_name_of(path)),
            several => words::delete_many(several.len() as u64),
        };

        self.asks_before(
            Doomed {
                asked,
                about: words::delete_about(),
                title: common::delete(),
                answer: common::delete(),
                paths: paths.clone(),
                starts: Deed::Start(Work::Delete(paths)),
            },
            desk,
        );
    }

    fn shown_name_of(&self, path: &Path) -> String {
        self.shown()
            .listing
            .chosen_entries()
            .find(|entry| Some(entry.name.as_os_str()) == path.file_name())
            .map_or_else(|| name_of(path), |entry| entry.shown.clone())
    }

    fn undo(&mut self, desk: &mut Desk<Message>) {
        match self.doing.done.pop() {
            Some(done) => self.start_now(Work::Undo(done), desk),
            None => desk.say(words::undo_nothing()),
        }
    }

    fn redo(&mut self, desk: &mut Desk<Message>) {
        match self.doing.undone.pop() {
            Some(undone) => self.start_now(Work::DoAgain(undone), desk),
            None => desk.say(words::redo_nothing()),
        }
    }
}

fn left_of(cut: &[PathBuf], outcome: &Outcome) -> Vec<PathBuf> {
    let moved: HashSet<&Path> = outcome
        .done
        .iter()
        .filter_map(|done| match done {
            Done::Moved { from, .. } => Some(from.as_path()),
            Done::Emptied { path, .. } => Some(path.as_path()),
            _ => None,
        })
        .collect();

    cut.iter()
        .filter(|path| !moved.contains(path.as_path()))
        .cloned()
        .collect()
}

fn same_paths(one: &[PathBuf], other: &[PathBuf]) -> bool {
    one == other
        || (one.len() == other.len()
            && one.iter().collect::<HashSet<_>>() == other.iter().collect::<HashSet<_>>())
}

pub fn typed_name(was: &OsStr, typed: &str) -> OsString {
    const REPLACEMENT: char = '\u{FFFD}';

    let mut pieces: Vec<&[u8]> = Vec::new();

    for chunk in was.as_bytes().utf8_chunks() {
        for _ in chunk.valid().matches(REPLACEMENT) {
            pieces.push("\u{FFFD}".as_bytes());
        }

        if !chunk.invalid().is_empty() {
            pieces.push(chunk.invalid());
        }
    }

    if pieces.is_empty() || typed.matches(REPLACEMENT).count() != pieces.len() {
        return OsString::from(typed);
    }

    let mut bytes = Vec::with_capacity(typed.len());
    let mut pieces = pieces.into_iter();
    let mut parts = typed.split(REPLACEMENT);

    if let Some(first) = parts.next() {
        bytes.extend_from_slice(first.as_bytes());
    }

    for part in parts {
        if let Some(piece) = pieces.next() {
            bytes.extend_from_slice(piece);
        }

        bytes.extend_from_slice(part.as_bytes());
    }

    OsString::from_vec(bytes)
}

fn what_would_be_replaced_for_good(way: Way, failed: &[Trouble]) -> Option<Doomed> {
    let all: Vec<(PathBuf, PathBuf)> = failed
        .iter()
        .filter_map(|trouble| match &trouble.why {
            Why::NotReplaced { by, into } => Some((by.clone(), into.clone())),
            _ => None,
        })
        .collect();
    let asked = match all.as_slice() {
        [] => return None,
        [(by, _)] => words::no_bin_one(name_of(by)),
        several => words::no_bin_many(several.len() as u64),
    };

    Some(Doomed {
        asked,
        about: words::no_bin_about(),
        title: words::clashing_replace(),
        answer: words::clashing_replace(),
        paths: all.iter().map(|(by, _)| by.clone()).collect(),
        starts: Deed::ReplaceForGood(way, all),
    })
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashSet,
        env,
        ffi::{OsStr, OsString},
        fs,
        os::unix::ffi::{OsStrExt, OsStringExt},
        path::{Path, PathBuf},
        process,
        rc::Rc,
        sync::{
            Arc,
            atomic::{AtomicU64, Ordering},
        },
        time::{Duration, Instant},
    };

    use vde_shares::Joined;
    use vde_toolkit::{App, Desk, Pick, Wish, wayland};
    use vde_words::common;
    use vde_work::{Clash, Done, Folder, Outcome, Told, Trouble, Why, Work};

    use super::{Deed, Doing, Naming, Running, typed_name};
    use crate::{
        behind::Line,
        files::{Files, Message},
        view, words,
    };

    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);

            let path = env::temp_dir().join(format!(
                "vde-files-doing-{name}-{}-{}",
                process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));

            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn looked(files: &mut Files, desk: &mut Desk<Message>) {
        const PATIENCE: Duration = Duration::from_secs(10);

        while !files.doing.looking.is_empty() {
            let message = desk.next_posted(PATIENCE).expect("an answer");

            if matches!(message, Message::Do(Deed::LookedAt(..))) {
                files.update(message, desk);
            }
        }
    }

    #[test]
    fn typed_name_keeps_non_utf8_pieces_in_order_or_takes_what_was_typed() {
        let single = OsString::from_vec(vec![b'a', 0xff, b'b']);
        let two = OsString::from_vec(vec![b'a', 0xff, b'b', 0xfe, b'c']);
        let multi_byte = OsString::from_vec(vec![b'a', 0xe2, 0x82, b'b']);
        let with_literal = OsString::from_vec(b"a\xef\xbf\xbdb\xffc".to_vec());

        assert_eq!(typed_name(&single, "a\u{FFFD}b").as_bytes(), b"a\xffb");
        assert_eq!(
            typed_name(&single, "new-\u{FFFD}.txt").as_bytes(),
            b"new-\xff.txt"
        );
        assert_eq!(
            typed_name(&two, "x\u{FFFD}y\u{FFFD}z").as_bytes(),
            b"x\xffy\xfez"
        );
        assert_eq!(
            typed_name(&multi_byte, "x\u{FFFD}y").as_bytes(),
            b"x\xe2\x82y"
        );
        assert_eq!(
            typed_name(&with_literal, "a\u{FFFD}b\u{FFFD}c").as_bytes(),
            b"a\xef\xbf\xbdb\xffc"
        );
        assert_eq!(typed_name(&two, "x\u{FFFD}z"), OsString::from("x\u{FFFD}z"));
        assert_eq!(
            typed_name(&single, "clean.txt"),
            OsString::from("clean.txt")
        );
        assert_eq!(
            typed_name(&single, "a\u{FFFD}\u{FFFD}b"),
            OsString::from("a\u{FFFD}\u{FFFD}b")
        );
        assert_eq!(
            typed_name(OsStr::new("plain.txt"), "plain.txt"),
            OsString::from("plain.txt")
        );
        assert_eq!(
            typed_name(OsStr::new("plain.txt"), "has\u{FFFD}mark"),
            OsString::from("has\u{FFFD}mark")
        );
    }

    #[test]
    fn leaving_a_non_utf8_name_as_shown_renames_nothing() {
        let folder = Temp::new("non-utf8-unchanged");
        let name = OsString::from_vec(vec![b'a', 0xff, b'b', b'.', b't', b'x', b't']);

        let path = folder.0.join(&name);

        fs::write(&path, "hi").unwrap();

        let mut files = Files::new(folder.0.clone());
        let mut desk = Desk::default();

        files.does(Deed::Name(Naming::Anew(path.clone())), &mut desk);
        files.does(Deed::TakeTheName, &mut desk);

        assert!(files.doing.running.is_empty());
        assert!(path.exists());
    }

    #[test]
    fn editing_a_non_utf8_name_keeps_its_raw_bytes_and_refuses_too_long_names() {
        let folder = Temp::new("non-utf8-edited");
        let name = OsString::from_vec(vec![b'a', 0xff, b'b', b'.', b't', b'x', b't']);

        let path = folder.0.join(&name);

        fs::write(&path, "hi").unwrap();

        let mut files = Files::new(folder.0.clone());
        let mut desk = Desk::default();

        files.does(Deed::Name(Naming::Anew(path.clone())), &mut desk);
        files.does(Deed::Named("x\u{FFFD}y.txt".to_owned()), &mut desk);
        files.does(Deed::TakeTheName, &mut desk);

        assert_eq!(files.doing.running.len(), 1);
        assert!(matches!(
            &files.doing.running[0].work,
            Work::Rename { name, .. } if name.as_bytes() == b"x\xffy.txt"
        ));

        let too_long = "a".repeat(256);

        for naming in [Naming::Anew(path.clone()), Naming::AFile, Naming::AFolder] {
            files.does(Deed::Name(naming), &mut desk);
            files.does(Deed::Named(too_long.clone()), &mut desk);
            files.does(Deed::TakeTheName, &mut desk);
        }

        assert_eq!(files.doing.running.len(), 1);
    }

    #[test]
    fn a_name_is_typed_where_it_stands_and_kept_once_something_else_is_clicked() {
        let folder = Temp::new("named-in-place");
        let (first, second) = (folder.0.join("a.txt"), folder.0.join("b.txt"));

        for path in [&first, &second] {
            fs::write(path, "hi").unwrap();
        }

        let mut files = Files::new(folder.0.clone());
        let mut desk = Desk::default();

        files.go(folder.0.clone(), &desk);

        let (tab, seen) = files.seen.iter().next().unwrap();

        let (tab, number) = (*tab, seen.asked.clone().unwrap().number);
        let read = Arc::new(Folder::read(folder.0.clone(), &files.mimes).map_err(Trouble::from));

        files.update(Message::Read(tab, number, read, None), &mut desk);
        files.does(Deed::Name(Naming::Anew(first.clone())), &mut desk);

        assert_eq!(files.named_in_place(), Some(&*first));

        files.update(Message::StopTyping, &mut desk);

        assert_eq!(files.named_in_place(), None);
        assert!(files.doing.running.is_empty());

        files.update(Message::Picked(Pick::Only(0)), &mut desk);

        assert_eq!(files.named_in_place(), None);

        files.update(Message::Picked(Pick::Name(0)), &mut desk);

        assert_eq!(files.named_in_place(), Some(&*first));

        files.does(Deed::Named("c.txt".to_owned()), &mut desk);
        files.update(Message::Picked(Pick::Only(1)), &mut desk);

        assert_eq!(files.named_in_place(), None);
        assert!(matches!(
            &files.doing.running[0].work,
            Work::Rename { name, .. } if name == "c.txt"
        ));

        files.does(Deed::Name(Naming::AFolder), &mut desk);

        assert_eq!(files.named_in_place(), None);
        assert!(files.doing.naming.is_some());
    }

    fn cut_files(paths: Vec<PathBuf>) -> wayland::Files {
        wayland::Files {
            paths,
            are_cut: true,
        }
    }

    #[test]
    fn the_menu_for_what_was_dropped_takes_the_keys_though_the_drives_were_looked_at_elsewhere() {
        let folder = Temp::new("dropped-takes-the-keys");
        let file = folder.0.join("a.txt");

        fs::write(&file, "new").unwrap();

        let mut files = Files::new(folder.0.clone());
        let mut desk = Desk::default();

        files.does(Deed::Drop(vec![file], folder.0.join("into")), &mut desk);

        assert!(!desk.is_answering_a_press());

        let answer = desk
            .next_posted(Duration::from_secs(10))
            .expect("an answer");

        files.update(answer, &mut desk);

        assert!(desk.is_answering_a_press());
    }

    #[test]
    fn what_is_copied_or_cut_is_said_to_a_screen_reader() {
        let folder = Temp::new("taken-said");
        let paths = vec![folder.0.join("a.txt"), folder.0.join("b.txt")];

        let mut files = Files::new(folder.0.clone());
        let mut desk = Desk::default();

        files.take_paths(paths.clone(), false, &mut desk);
        files.take_paths(paths[..1].to_vec(), true, &mut desk);

        for said in ["2 items copied", "1 item cut"] {
            assert!(
                desk.wishes().contains(&Wish::Announce(said.to_owned())),
                "{:?}",
                desk.wishes()
            );
        }
    }

    #[test]
    fn calling_off_a_clashing_cut_keeps_it_cut_and_never_forgets_it() {
        let folder = Temp::new("cut-called-off");
        let (src, dst) = (folder.0.join("src"), folder.0.join("dst"));

        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&dst).unwrap();

        let a = src.join("a.txt");

        fs::write(&a, "new").unwrap();
        fs::write(dst.join("a.txt"), "old").unwrap();

        let mut files = Files::new(dst);
        let mut desk = Desk::default();

        files.doing.cut = Rc::new(HashSet::from([a.clone()]));
        files.bring(cut_files(vec![a.clone()]), &mut desk);
        files.bring(cut_files(vec![a.clone()]), &mut desk);

        assert_eq!(files.doing.looking.len(), 1);

        looked(&mut files, &mut desk);

        assert!(files.doing.clashing.is_some());
        assert!(desk.is_answering_a_press());
        assert!(files.doing.cut.contains(&a));
        assert!(!desk.wishes().contains(&Wish::ForgetTheCut));

        files.does(Deed::NotNow, &mut desk);

        assert!(files.doing.clashing.is_none());
        assert!(files.doing.cut.contains(&a));
        assert!(!desk.wishes().contains(&Wish::ForgetTheCut));

        files.bring(cut_files(vec![a.clone()]), &mut desk);
        looked(&mut files, &mut desk);
        files.leaf_turned(view::CLASHING, false, &mut desk);

        assert!(files.doing.clashing.is_none());
        assert!(files.doing.cut.contains(&a));
        assert!(!desk.wishes().contains(&Wish::ForgetTheCut));
    }

    #[test]
    fn a_cut_is_forgotten_only_when_the_move_ends_cleanly() {
        let folder = Temp::new("cut-done");
        let (src, dst) = (folder.0.join("src"), folder.0.join("dst"));

        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&dst).unwrap();

        let a = src.join("a.txt");

        fs::write(&a, "a").unwrap();

        let mut files = Files::new(dst.clone());
        let mut desk = Desk::default();

        files.doing.cut = Rc::new(HashSet::from([a.clone()]));
        files.bring(cut_files(vec![a.clone()]), &mut desk);
        looked(&mut files, &mut desk);

        assert_eq!(files.doing.running.len(), 1);
        assert!(files.doing.cut.contains(&a));
        assert!(!desk.wishes().contains(&Wish::ForgetTheCut));

        let number = files.doing.running[0].number;
        let outcome = Outcome {
            done: vec![Done::Moved {
                from: a.clone(),
                to: dst.join("a.txt"),
            }],
            shows: vec![dst.join("a.txt")],
            failed: Vec::new(),
            ..Outcome::default()
        };

        files.does(Deed::IsDone(number, Arc::new(outcome)), &mut desk);

        assert!(files.doing.cut.is_empty());
        assert!(desk.wishes().contains(&Wish::ForgetTheCut));
    }

    #[test]
    fn a_partly_failed_cut_keeps_only_what_did_not_move() {
        let folder = Temp::new("cut-partly-failed");
        let (src, dst) = (folder.0.join("src"), folder.0.join("dst"));

        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&dst).unwrap();

        let (a, b) = (src.join("a.txt"), src.join("b.txt"));

        fs::write(&a, "a").unwrap();
        fs::write(&b, "b").unwrap();

        let mut files = Files::new(dst.clone());
        let mut desk = Desk::default();

        files.doing.cut = Rc::new(HashSet::from([a.clone(), b.clone()]));
        files.bring(cut_files(vec![a.clone(), b.clone()]), &mut desk);
        looked(&mut files, &mut desk);

        let number = files.doing.running[0].number;
        let outcome = Outcome {
            done: vec![Done::Moved {
                from: a.clone(),
                to: dst.join("a.txt"),
            }],
            shows: vec![dst.join("a.txt")],
            failed: vec![Trouble {
                told: "could not move b".to_owned(),
                why: Why::Other,
                at: None,
            }],
            ..Outcome::default()
        };

        files.does(Deed::IsDone(number, Arc::new(outcome)), &mut desk);

        assert!(!files.doing.cut.contains(&a));
        assert!(files.doing.cut.contains(&b));
        assert!(!desk.wishes().contains(&Wish::ForgetTheCut));
        assert!(desk.wishes().contains(&Wish::LeaveCut(vec![b])));
    }

    #[test]
    fn what_was_undone_is_done_again_until_something_else_is_done() {
        let folder = Temp::new("again");
        let (was, is) = (folder.0.join("was.txt"), folder.0.join("is.txt"));

        fs::write(&was, "a").unwrap();

        let mut files = Files::new(folder.0.clone());
        let mut desk = Desk::default();

        let mut goes = |deed| {
            files.does(deed, &mut desk);

            while !files.doing.running.is_empty() {
                let said = desk.next_posted(Duration::from_secs(10)).expect("an end");

                files.update(said, &mut desk);
            }

            (is.exists(), was.exists())
        };
        let rename = |path: &Path, name: &str| {
            Deed::Start(Work::Rename {
                path: path.to_path_buf(),
                name: name.into(),
            })
        };

        assert_eq!(goes(Deed::Redo), (false, true));
        assert_eq!(goes(rename(&was, "is.txt")), (true, false));
        assert_eq!(goes(Deed::Undo), (false, true));
        assert_eq!(goes(Deed::Redo), (true, false));
        assert_eq!(goes(Deed::Undo), (false, true));
        assert_eq!(goes(rename(&was, "else.txt")), (false, false));
        assert_eq!(goes(Deed::Redo), (false, false));
        assert_eq!(goes(Deed::Undo), (false, true));
    }

    #[test]
    fn several_copies_are_told_as_one_by_their_size() {
        let line = crate::behind::Line::to(Desk::default().post());
        let copy = |told| Running {
            told,
            ..Running::of(0, Work::Bin(Vec::new()), None, line.clone())
        };
        let at = |done, whole| {
            Some(Told {
                done,
                whole,
                name: String::new(),
                gone: Vec::new(),
            })
        };

        let mut doing = Doing::default();

        doing.running.push(copy(None));

        assert_eq!(doing.percent(), None);

        doing.running.push(copy(at(50, 100)));

        assert_eq!(doing.percent(), Some(50));

        doing.running.push(copy(at(0, 900)));

        assert_eq!(doing.percent(), Some(5));
    }

    #[test]
    fn a_stopped_cut_is_not_forgotten() {
        let folder = Temp::new("cut-stopped");
        let (src, dst) = (folder.0.join("src"), folder.0.join("dst"));

        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&dst).unwrap();

        let (a, b) = (src.join("a.txt"), src.join("b.txt"));

        let mut files = Files::new(dst.clone());
        let mut desk = Desk::default();

        files.doing.cut = Rc::new(HashSet::from([a.clone(), b.clone()]));
        files.bring(cut_files(vec![a.clone(), b.clone()]), &mut desk);
        looked(&mut files, &mut desk);

        let number = files.doing.running[0].number;

        files.does(Deed::Stop(number), &mut desk);
        files.does(
            Deed::IsDone(number, Arc::new(Outcome::default())),
            &mut desk,
        );

        assert!(files.doing.cut.contains(&a));
        assert!(files.doing.cut.contains(&b));
        assert!(!desk.wishes().contains(&Wish::ForgetTheCut));

        files.bring(cut_files(vec![a.clone(), b.clone()]), &mut desk);
        looked(&mut files, &mut desk);

        let second = files.doing.running[0].number;

        files.does(Deed::Stop(second), &mut desk);
        files.does(
            Deed::IsDone(
                second,
                Arc::new(Outcome {
                    done: vec![Done::Moved {
                        from: a.clone(),
                        to: dst.join("a.txt"),
                    }],
                    shows: vec![dst.join("a.txt")],
                    failed: Vec::new(),
                    ..Outcome::default()
                }),
            ),
            &mut desk,
        );

        assert!(!files.doing.cut.contains(&a));
        assert!(files.doing.cut.contains(&b));
        assert!(!desk.wishes().contains(&Wish::ForgetTheCut));

        files.bring(cut_files(vec![b.clone()]), &mut desk);
        looked(&mut files, &mut desk);

        let third = files.doing.running[0].number;

        files.does(Deed::Stop(third), &mut desk);
        files.does(
            Deed::IsDone(
                third,
                Arc::new(Outcome {
                    done: vec![Done::Moved {
                        from: b,
                        to: dst.join("b.txt"),
                    }],
                    shows: vec![dst.join("b.txt")],
                    failed: Vec::new(),
                    ..Outcome::default()
                }),
            ),
            &mut desk,
        );

        assert!(files.doing.cut.is_empty());
        assert!(desk.wishes().contains(&Wish::ForgetTheCut));
    }

    #[test]
    fn a_cut_or_copy_made_meanwhile_is_not_forgotten_by_an_older_move() {
        let folder = Temp::new("cut-replaced");
        let (src, dst) = (folder.0.join("src"), folder.0.join("dst"));

        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&dst).unwrap();

        let (a, b) = (src.join("a.txt"), src.join("b.txt"));

        fs::write(&a, "a").unwrap();
        fs::write(&b, "b").unwrap();

        let mut files = Files::new(dst.clone());
        let mut desk = Desk::default();

        files.doing.cut = Rc::new(HashSet::from([a.clone()]));
        files.bring(cut_files(vec![a.clone()]), &mut desk);
        looked(&mut files, &mut desk);

        let number = files.doing.running[0].number;

        files.take_paths(vec![b.clone()], true, &mut desk);
        desk.take_wishes();

        let outcome = Outcome {
            done: vec![Done::Moved {
                from: a,
                to: dst.join("a.txt"),
            }],
            shows: vec![dst.join("a.txt")],
            failed: Vec::new(),
            ..Outcome::default()
        };

        files.does(Deed::IsDone(number, Arc::new(outcome)), &mut desk);

        assert!(files.doing.cut.contains(&b));
        assert!(!desk.wishes().contains(&Wish::ForgetTheCut));

        let c = src.join("c.txt");

        fs::write(&c, "c").unwrap();
        files.take_paths(vec![b.clone()], true, &mut desk);
        files.bring(cut_files(vec![b.clone()]), &mut desk);
        looked(&mut files, &mut desk);

        let second = files.doing.running[0].number;

        files.take_paths(vec![c], false, &mut desk);
        desk.take_wishes();

        let second_outcome = Outcome {
            done: vec![Done::Moved {
                from: b,
                to: dst.join("b.txt"),
            }],
            shows: vec![dst.join("b.txt")],
            failed: Vec::new(),
            ..Outcome::default()
        };

        files.does(Deed::IsDone(second, Arc::new(second_outcome)), &mut desk);

        assert!(!desk.wishes().contains(&Wish::ForgetTheCut));
    }

    #[test]
    fn of_two_copies_that_find_the_same_names_the_second_waits_until_the_first_is_answered() {
        let folder = Temp::new("two-clashes");
        let dst = folder.0.join("dst");
        let sources = [folder.0.join("one"), folder.0.join("two")];

        for place in sources.iter().chain([&dst]) {
            fs::create_dir_all(place).unwrap();
            fs::write(place.join("a.txt"), "text").unwrap();
        }

        let [one, two] = sources.map(|source| wayland::Files {
            paths: vec![source.join("a.txt")],
            are_cut: false,
        });
        let mut files = Files::new(dst);
        let mut desk = Desk::default();

        for pasted in [&one, &two, &two] {
            files.bring(pasted.clone(), &mut desk);
            looked(&mut files, &mut desk);
        }

        let asked_about = |files: &Files| {
            files
                .doing
                .clashing
                .as_ref()
                .map(|clashing| match &clashing.work {
                    Work::Bring { paths, .. } => paths.clone(),
                    other => panic!("{other:?}"),
                })
        };

        assert_eq!(asked_about(&files), Some(one.paths));

        files.does(Deed::Decide(Clash::KeepBoth), &mut desk);
        files.leaf_turned(view::CLASHING, false, &mut desk);

        assert_eq!(files.doing.running.len(), 1);
        assert_eq!(asked_about(&files), Some(two.paths));

        files.does(Deed::NotNow, &mut desk);
        files.leaf_turned(view::CLASHING, false, &mut desk);

        assert_eq!(files.doing.running.len(), 1);
        assert_eq!(asked_about(&files), None);
    }

    #[test]
    fn what_cannot_be_binned_is_judged_by_where_it_lies_and_not_by_what_is_shown() {
        let share = PathBuf::from("/run/user/1000/share");
        let denied = |told: &str| Trouble {
            told: told.to_owned(),
            why: Why::Denied,
            at: None,
        };

        let asked_after = |shown: &Path, paths: &[PathBuf]| {
            let mut files = Files::new(shown.to_path_buf());
            let mut desk = Desk::default();

            files.shares.joined = vec![Joined::Share {
                kind: vde_shares::ShareKind::Smb,
                host: "box".to_owned(),
                share: "share".to_owned(),
                at: share.clone(),
            }];
            files.doing.running.push(Running::of(
                7,
                Work::Bin(paths.to_vec()),
                None,
                Line::to(desk.post()),
            ));

            let outcome = Outcome {
                failed: paths
                    .iter()
                    .map(|path| denied(&path.to_string_lossy()))
                    .collect(),
                ..Outcome::default()
            };

            files.does(Deed::IsDone(7, Arc::new(outcome)), &mut desk);
            files
                .doing
                .doomed
                .map(|doomed| doomed.answer.to_owned())
                .or_else(|| desk.question().map(|question| question.yes.clone()))
        };
        let (here, there) = (PathBuf::from("/etc/hosts"), share.join("a"));

        let offered = asked_after(&share, std::slice::from_ref(&here));
        let deleted = asked_after(Path::new("/"), std::slice::from_ref(&there));
        let mixed = asked_after(Path::new("/"), &[here, there]);

        assert_eq!(offered.as_deref(), Some(words::admin_begin()));
        assert_eq!(deleted.as_deref(), Some(common::delete()));
        assert_eq!(mixed.as_deref(), Some(common::delete()));
    }

    #[test]
    fn pasting_the_same_cut_twice_while_asking_or_running_starts_no_second_move() {
        let folder = Temp::new("cut-twice");
        let (src, dst) = (folder.0.join("src"), folder.0.join("dst"));

        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&dst).unwrap();

        let a = src.join("a.txt");

        fs::write(&a, "new").unwrap();
        fs::write(dst.join("a.txt"), "old").unwrap();

        let mut files = Files::new(dst);
        let mut desk = Desk::default();
        let pasted = cut_files(vec![a]);

        files.bring(pasted.clone(), &mut desk);
        files.bring(pasted.clone(), &mut desk);

        assert_eq!(files.doing.looking.len(), 1);

        looked(&mut files, &mut desk);

        assert!(files.doing.clashing.is_some());
        assert!(files.doing.running.is_empty());

        files.bring(pasted.clone(), &mut desk);
        looked(&mut files, &mut desk);

        assert!(files.doing.clashing.is_some());
        assert!(files.doing.running.is_empty());

        files.does(Deed::Decide(Clash::KeepBoth), &mut desk);

        assert!(files.doing.clashing.is_none());
        assert_eq!(files.doing.running.len(), 1);

        files.bring(pasted, &mut desk);
        looked(&mut files, &mut desk);

        assert_eq!(files.doing.running.len(), 1);
    }

    fn emptying(files: &mut Files, desk: &Desk<Message>, paths: Vec<PathBuf>) -> u64 {
        let number = crate::behind::next_number();
        let going = Arc::new(vde_work::Going::new(|_| {}));

        files.doing.running.push(Running::of(
            number,
            Work::Delete(paths),
            Some(going),
            Line::to(desk.post()),
        ));
        number
    }

    fn told(done: u64, whole: u64, gone: &[PathBuf]) -> Told {
        Told {
            done,
            whole,
            name: "a picture".to_owned(),
            gone: gone.to_vec(),
        }
    }

    #[test]
    fn what_was_deleted_leaves_the_list_as_it_goes_and_an_older_reading_does_not_bring_it_back() {
        let folder = Temp::new("leaves-the-list");
        let paths: Vec<PathBuf> = (0..6)
            .map(|at| folder.0.join(format!("{at}.txt")))
            .collect();

        for path in &paths {
            fs::write(path, "here").unwrap();
        }

        let mut files = Files::new(folder.0.clone());
        let mut desk = Desk::default();
        let shown = |files: &Files| -> Vec<String> {
            let listing = &files.shown().listing;

            (0..listing.order.len())
                .map(|place| listing.entry(place).unwrap().shown.clone())
                .collect()
        };
        let reads = |files: &mut Files, desk: &mut Desk<Message>| {
            let tab = files.in_use();

            files.step(tab, crate::seen::Step::Again, desk);

            while files.shown().asked.is_some() {
                let read = desk.next_posted(Duration::from_secs(10)).unwrap();

                files.update(read, desk);
            }
        };

        reads(&mut files, &mut desk);
        files.shown_mut().choose(&["4.txt".into()]);

        let number = emptying(&mut files, &desk, paths[..4].to_vec());

        files.does(
            Deed::GoesOn(number, told(2, 4, &[paths[0].clone(), paths[2].clone()])),
            &mut desk,
        );

        assert_eq!(shown(&files), ["1.txt", "3.txt", "4.txt", "5.txt"]);
        assert_eq!(files.shown().listing.chosen_paths(), [paths[4].clone()]);

        reads(&mut files, &mut desk);

        assert_eq!(shown(&files), ["1.txt", "3.txt", "4.txt", "5.txt"]);
        assert_eq!(files.shown().listing.chosen_paths(), [paths[4].clone()]);
    }

    #[test]
    fn a_folder_that_is_emptied_is_not_read_over_and_over() {
        let folder = PathBuf::from("/somewhere");
        let mut files = Files::new(folder.clone());
        let desk = Desk::default();

        assert!(!files.doing.is_emptied_and_was_just_read(&folder));

        emptying(&mut files, &desk, vec![folder.join("a")]);

        assert!(!files.doing.is_emptied_and_was_just_read(&folder));
        assert!(files.doing.is_emptied_and_was_just_read(&folder));
        assert!(
            !files
                .doing
                .is_emptied_and_was_just_read(Path::new("/other"))
        );
    }

    #[test]
    fn what_could_not_be_deleted_is_listed_and_only_that_is_tried_again_as_administrator() {
        let mut files = Files::new(PathBuf::from("/somewhere"));
        let mut desk = Desk::default();

        let all = [PathBuf::from("/somewhere/a"), PathBuf::from("/somewhere/b")];
        let number = emptying(&mut files, &desk, all.to_vec());

        let outcome = Outcome {
            failed: vec![Trouble {
                told: "could not delete /somewhere/b/c: you do not have permission".to_owned(),
                why: Why::Denied,
                at: None,
            }],
            deleted: 7,
            stays: vec![all[1].clone()],
            ..Outcome::default()
        };

        files.does(Deed::IsDone(number, Arc::new(outcome)), &mut desk);

        let failed = files.doing.failed.as_ref().unwrap();

        assert_eq!(failed.troubles.len(), 1);
        assert_eq!(failed.went, 7);
        assert_eq!(failed.retries, Some(Work::Delete(vec![all[1].clone()])));
        assert!(!desk.is_asking());
    }

    #[test]
    fn deleting_that_was_canceled_says_what_is_already_gone() {
        let mut files = Files::new(PathBuf::from("/somewhere"));
        let mut desk = Desk::default();

        let number = emptying(&mut files, &desk, vec![PathBuf::from("/somewhere/a")]);

        files.does(Deed::Stop(number), &mut desk);

        let outcome = Outcome {
            deleted: 1240,
            stays: vec![PathBuf::from("/somewhere/a")],
            ..Outcome::default()
        };

        files.does(Deed::IsDone(number, Arc::new(outcome)), &mut desk);

        assert_eq!(desk.said(), Some(words::stopped_deleting(1240).as_str()));
        assert!(files.doing.failed.is_none());
    }

    #[test]
    fn work_is_shown_only_once_it_takes_long() {
        let mut files = Files::new(PathBuf::from("/somewhere"));
        let desk = Desk::default();

        emptying(&mut files, &desk, vec![PathBuf::from("/somewhere/a")]);

        let running = &mut files.doing.running[0];

        running.goes_on(told(1, 2, &[]));

        assert!(!running.is_worth_showing());

        running.began = Instant::now().checked_sub(Duration::from_secs(1)).unwrap();

        assert!(running.is_worth_showing());
    }
}
