use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_status::{AskedOfOngoing, Heeded, Ongoing, TellsOngoing, Tidings};
use vde_toolkit::{Desk, Door, Post, Stay};
use vde_words::{common, sized};
use vde_work::{Answer, Done, Helper, Outcome, Told, Trouble, Way, Why, Work, name_of, title_of};

use crate::{
    admin::Asking,
    doing::{Deed, Running},
    files::{Files, Message},
    words,
};

pub const REMEMBERED: usize = 50;
pub const WORTH_SHOWING: Duration = Duration::from_millis(500);
const ITSELF: &str = "vde-files";

static BEHIND: LazyLock<Behind> = LazyLock::new(Behind::default);
static NUMBERS: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
pub struct Line(Arc<Mutex<Option<Post<Message>>>>);

#[derive(Default)]
struct Behind {
    left: Mutex<Vec<Left>>,
    shown: Mutex<Vec<Shown>>,
    windows: Mutex<Vec<Post<Message>>>,
    ended: Mutex<Vec<Recalled>>,
}

struct Recalled {
    number: u64,
    work: Work,
    done: Vec<Done>,
}

struct Left {
    number: u64,
    running: Vec<Running>,
    unsettled: Vec<(Running, Arc<Outcome>)>,
    helper: Option<(Helper, u64)>,
    door: Option<Door>,
    stay: Option<Arc<Stay>>,
}

struct Shown {
    number: u64,
    line: Line,
    ongoing: Ongoing,
    is_by_the_helper: bool,
    tells: Tells,
    since: Instant,
    begun: Instant,
    had: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tells {
    Bytes,
    Items,
    Nothing,
}

impl Tells {
    pub fn of(work: &Work) -> Self {
        match work {
            Work::Bring { way: Way::Link, .. } => Self::Nothing,
            Work::Bring { .. } | Work::Pack { .. } | Work::Unpack { .. } => Self::Bytes,

            Work::Bin(_)
            | Work::PutBack(_)
            | Work::Delete(_)
            | Work::Allow { .. }
            | Work::RenameAll(_) => Self::Items,

            Work::Rename { .. }
            | Work::MakeAFolder(_)
            | Work::MakeAFile(_)
            | Work::Keep { .. }
            | Work::Undo(_)
            | Work::DoAgain(_) => Self::Nothing,
        }
    }

    pub fn how_much(self, told: &Told) -> Option<String> {
        match self {
            Self::Bytes if told.whole > 0 => {
                Some(words::behind_of(sized(told.done), sized(told.whole)))
            }

            Self::Items if told.whole > 0 => Some(words::behind_items_of(told.done, told.whole)),
            Self::Items if told.done > 0 => Some(common::items(told.done)),
            _ => None,
        }
    }

    pub fn how_fast(self, done: u64, gone: Duration) -> Option<String> {
        const KNOWN_AFTER: Duration = Duration::from_secs(1);

        if gone < KNOWN_AFTER || done == 0 {
            return None;
        }

        let in_a_second = (done as f64 / gone.as_secs_f64()).round() as u64;

        if in_a_second == 0 {
            return None;
        }

        match self {
            Self::Bytes => Some(words::behind_bytes_a_second(sized(in_a_second))),
            Self::Items => Some(words::behind_items_a_second(in_a_second)),
            Self::Nothing => None,
        }
    }
}

impl Line {
    pub fn to(post: Post<Message>) -> Self {
        Self(Arc::new(Mutex::new(Some(post))))
    }

    pub fn send(&self, message: Message) -> bool {
        BEHIND.notes(self, &message);

        let to = self.0.lock();

        if let Some(post) = &*to {
            return post.send(message);
        }

        drop(to);
        BEHIND.hears(message);
        true
    }

    fn turns_behind(&self) {
        *self.0.lock() = None;
    }

    fn turns_to(&self, post: Post<Message>) {
        *self.0.lock() = Some(post);
    }

    fn is(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Left {
    fn hears(&mut self, message: Message) -> Vec<(Running, Arc<Outcome>)> {
        match message {
            Message::Do(Deed::GoesOn(number, told)) => {
                if let Some(running) = self.running(number) {
                    running.goes_on(told);
                }

                Vec::new()
            }

            Message::Do(Deed::IsDone(number, outcome)) => self.ends(number, &outcome),

            Message::Do(Deed::Stop(number)) => {
                self.stops(number);
                Vec::new()
            }

            Message::Admin(Asking::Said(helper, answer)) if self.is_helped_by(helper) => {
                match *answer {
                    Answer::GoesOn(number, told) => {
                        self.hears(Message::Do(Deed::GoesOn(number, told)))
                    }

                    Answer::IsDone(number, outcome) => self.ends(number, &Arc::new(outcome)),
                    Answer::IsGone => self.loses_the_helper(),
                    Answer::IsReady | Answer::Read(..) => Vec::new(),
                }
            }

            _ => Vec::new(),
        }
    }

    fn running(&mut self, number: u64) -> Option<&mut Running> {
        self.running
            .iter_mut()
            .find(|running| running.number == number)
    }

    fn is_helped_by(&self, helper: u64) -> bool {
        self.helper
            .as_ref()
            .is_some_and(|(_, number)| *number == helper)
    }

    fn ends(&mut self, number: u64, outcome: &Arc<Outcome>) -> Vec<(Running, Arc<Outcome>)> {
        self.running
            .extract_if(.., |running| running.number == number)
            .map(|running| (running, Arc::clone(outcome)))
            .collect()
    }

    fn stops(&mut self, number: u64) {
        let helper = self.helper.as_ref().map(|(helper, _)| helper.clone());

        if let Some(running) = self.running(number) {
            running.stops(helper.as_ref());
        }
    }

    fn loses_the_helper(&mut self) -> Vec<(Running, Arc<Outcome>)> {
        let cut_off = Arc::new(Outcome {
            failed: vec![Trouble {
                told: words::admin_cut_off().to_owned(),
                why: Why::Other,
            }],
            ..Outcome::default()
        });

        self.helper = None;
        self.running
            .extract_if(.., |running| running.is_by_the_helper())
            .map(|running| (running, Arc::clone(&cut_off)))
            .collect()
    }

    fn is_over(&self) -> bool {
        self.running.is_empty() && self.unsettled.is_empty()
    }
}

impl Behind {
    fn hears(&self, message: Message) {
        let mut ended = Vec::new();
        let mut message = Some(message);
        let mut all = self.left.lock();

        let left = all.iter_mut().find(|left| {
            message
                .as_ref()
                .is_some_and(|message| is_about(message, left))
        });

        if let Some((left, message)) = left.zip(message.take()) {
            for (running, outcome) in left.hears(message) {
                self.recalls(&running, &outcome);

                ended.push(Ended {
                    of: left.number,
                    tidings: tidings_of(&running, &outcome),
                    is_unsettled: is_unsettled(&running, &outcome),
                    folder: folder_of(&running.work),
                    door: left.door.clone(),
                    stay: left.stay.clone(),
                });

                if is_unsettled(&running, &outcome) {
                    left.unsettled.push((running, outcome));
                }
            }
        }

        all.retain(|left| !left.is_over());
        drop(all);

        for ended in ended {
            ended.tells();
        }
    }

    fn recalls(&self, running: &Running, outcome: &Outcome) {
        if let Some(paths) = running.brought_of_a_cut(outcome) {
            the_cut_is_brought(paths);
        }

        if outcome.done.is_empty() {
            return;
        }

        let mut ended = self.ended.lock();

        ended.push(Recalled {
            number: running.number,
            work: running.work.clone(),
            done: outcome.done.clone(),
        });

        if ended.len() > REMEMBERED {
            ended.remove(0);
        }
    }

    fn notes(&self, line: &Line, message: &Message) {
        match message {
            Message::Do(Deed::GoesOn(number, told)) => self.shows_how_far(*number, told),
            Message::Do(Deed::IsDone(number, _)) => self.forgets(|one| one.number == *number),

            Message::Admin(Asking::Said(_, answer)) => match &**answer {
                Answer::GoesOn(number, told) => self.shows_how_far(*number, told),
                Answer::IsDone(number, _) => self.forgets(|one| one.number == *number),
                Answer::IsGone => self.forgets(|one| one.is_by_the_helper && one.line.is(line)),
                Answer::IsReady | Answer::Read(..) => {}
            },

            _ => {}
        }
    }

    fn shows_how_far(&self, number: u64, told: &Told) {
        let mut shown = self.shown.lock();

        if let Some(one) = shown.iter_mut().find(|one| one.number == number) {
            one.goes_on(told);
            tell_all(&shown);
        }
    }

    fn forgets(&self, is_one: impl Fn(&Shown) -> bool) {
        let mut shown = self.shown.lock();

        let before = shown.len();

        shown.retain(|one| !is_one(one));

        if shown.len() < before {
            tell_all(&shown);
        }
    }

    fn heeds(&self, asked: AskedOfOngoing) {
        let lines = |is_meant: &dyn Fn(u64) -> bool| -> Vec<(u64, Line)> {
            self.shown
                .lock()
                .iter()
                .filter(|one| is_meant(one.number))
                .map(|one| (one.number, one.line.clone()))
                .collect()
        };
        let stopped = match asked {
            AskedOfOngoing::Stop(number) => lines(&|one| one == number),
            AskedOfOngoing::StopAll => lines(&|_| true),

            AskedOfOngoing::Show => {
                let first = self.left.lock().first().and_then(|left| {
                    let running = left.running.first()?;

                    Some((left.door.clone()?, folder_of(&running.work)))
                });

                if let Some((door, folder)) = first {
                    door.opens(as_said(&folder), None);
                }

                return;
            }
        };

        for (number, line) in stopped {
            line.send(Message::Do(Deed::Stop(number)));
        }
    }
}

struct Ended {
    of: u64,
    tidings: Option<Tidings>,
    is_unsettled: bool,
    folder: PathBuf,
    door: Option<Door>,
    stay: Option<Arc<Stay>>,
}

impl Ended {
    fn tells(self) {
        let Some(tidings) = self.tidings else {
            return;
        };

        announce(tidings, move |heeded| {
            match heeded {
                Heeded::Pressed { token } => {
                    if let Some(door) = &self.door {
                        door.opens(as_said(&self.folder), token);
                    }
                }

                Heeded::PutAway if self.is_unsettled => {
                    BEHIND
                        .left
                        .lock()
                        .retain(|left| left.number != self.of || !left.running.is_empty());
                }

                Heeded::Answered { .. } | Heeded::PutAway => {}
            }

            drop(self.stay);
        });
    }
}

impl Shown {
    fn goes_on(&mut self, told: &Told) {
        const KNOWN_AFTER: Duration = Duration::from_secs(4);

        self.ongoing.share =
            (told.whole > 0).then(|| (told.done as f64 / told.whole as f64).clamp(0.0, 1.0) as f32);

        if told.done == 0 || told.whole == 0 {
            self.begun = Instant::now();
            self.had = told.done;
        }

        let gone = self.begun.elapsed();
        let since = told.done.saturating_sub(self.had);

        let left = (gone >= KNOWN_AFTER && since > 0 && told.whole > told.done)
            .then(|| gone.mul_f64((told.whole - told.done) as f64 / since as f64));

        self.ongoing.about = [self.tells.how_much(told), left.map(told_left)]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" \u{b7} ");
    }
}

impl Files {
    pub fn goes_on_behind(&mut self, desk: &mut Desk<Message>) {
        let running = std::mem::take(&mut self.doing.running);
        let is_helped = running.iter().any(Running::is_by_the_helper);
        let helper = self.admin.given_away().filter(|_| is_helped);
        let lines: Vec<Line> = running
            .iter()
            .map(|running| running.line.clone())
            .chain(self.doing.line.clone())
            .chain(self.admin.line.clone())
            .collect();
        let door = desk.door().cloned();
        let stay = door
            .as_ref()
            .and_then(Door::stays_without_a_window)
            .map(Arc::new);

        BEHIND.left.lock().push(Left {
            number: next_number(),
            running,
            unsettled: Vec::new(),
            helper,
            door,
            stay,
        });

        for line in lines {
            line.turns_behind();
        }

        while let Some(message) = desk.next_posted(Duration::ZERO) {
            BEHIND.hears(message);
        }

        desk.close();
    }

    pub fn takes_up_what_goes_on_behind(&mut self, desk: &Desk<Message>) {
        BEHIND.windows.lock().push(desk.post());

        let ended = std::mem::take(&mut *BEHIND.ended.lock());

        for one in &ended {
            self.doing.remembers(Some(&one.work), one.done.clone());
        }

        let lines: Vec<(u64, Vec<Line>)> = BEHIND
            .left
            .lock()
            .iter()
            .map(|left| {
                let lines = left
                    .running
                    .iter()
                    .map(|running| running.line.clone())
                    .collect();

                (left.number, lines)
            })
            .collect();

        for line in lines.iter().flat_map(|(_, lines)| lines) {
            line.turns_to(desk.post());
        }

        let taken: Vec<Left> = BEHIND
            .left
            .lock()
            .extract_if(.., |left| {
                lines.iter().any(|(number, _)| *number == left.number)
            })
            .collect();

        for left in taken {
            for mut running in left.running {
                running.goes_on_alone = true;
                self.doing.running.push(running);
            }

            if let Some(helper) = left.helper {
                self.admin.is_given(helper);
            }

            for (mut running, outcome) in left.unsettled {
                let number = running.number;

                running.is_remembered = ended.iter().any(|one| one.number == number);

                self.doing.running.push(running);
                desk.post().send(Message::Do(Deed::IsDone(number, outcome)));
            }
        }
    }
}

pub fn the_cut_is_brought(paths: &[PathBuf]) {
    let paths = Arc::new(paths.to_vec());

    BEHIND
        .windows
        .lock()
        .retain(|window| window.send(Message::Do(Deed::CutIsBrought(Arc::clone(&paths)))));
}

pub fn next_number() -> u64 {
    NUMBERS.fetch_add(1, Ordering::Relaxed)
}

pub fn is_begun(running: &Running) {
    let mut shown = BEHIND.shown.lock();

    shown.push(Shown {
        number: running.number,
        line: running.line.clone(),
        ongoing: Ongoing {
            number: running.number,
            program: ITSELF.to_owned(),
            what: running.work.going_on(&called(&running.work)),
            can_be_stopped: true,
            ..Ongoing::default()
        },
        is_by_the_helper: running.is_by_the_helper(),
        tells: Tells::of(&running.work),
        since: Instant::now(),
        begun: Instant::now(),
        had: 0,
    });
    drop(shown);
    shows_it_once_worth_it(running.number);
}

fn shows_it_once_worth_it(number: u64) {
    if cfg!(test) {
        return;
    }

    thread::spawn(move || {
        thread::sleep(WORTH_SHOWING);

        let shown = BEHIND.shown.lock();

        if shown.iter().any(|one| one.number == number) {
            tell_all(&shown);
        }
    });
}

fn tell_all(shown: &[Shown]) {
    static TELLS: LazyLock<TellsOngoing> =
        LazyLock::new(|| TellsOngoing::heeding(|asked| BEHIND.heeds(asked)));

    if cfg!(test) {
        return;
    }

    TELLS.goes_on(
        shown
            .iter()
            .filter(|one| one.since.elapsed() >= WORTH_SHOWING)
            .map(|one| one.ongoing.clone())
            .collect(),
    );
}

fn announce(tidings: Tidings, heeded: impl FnOnce(Heeded) + Send + 'static) {
    #[cfg(test)]
    tests::TOLD.lock().push((tidings, Box::new(heeded)));
    #[cfg(not(test))]
    tidings.told(ITSELF, heeded);
}

fn is_about(message: &Message, left: &Left) -> bool {
    let is_one = |number: u64| left.running.iter().any(|running| running.number == number);

    match message {
        Message::Do(Deed::GoesOn(number, _) | Deed::IsDone(number, _) | Deed::Stop(number)) => {
            is_one(*number)
        }

        Message::Admin(Asking::Said(helper, _)) => left.is_helped_by(*helper),
        _ => false,
    }
}

fn is_unsettled(running: &Running, outcome: &Outcome) -> bool {
    !running.was_stopped() && !outcome.failed.is_empty()
}

fn tidings_of(running: &Running, outcome: &Outcome) -> Option<Tidings> {
    if running.was_stopped() {
        return None;
    }

    let tidings = Tidings {
        program: common::files().to_owned(),
        icon: "system-file-manager".to_owned(),
        ..Tidings::default()
    };

    if outcome.failed.is_empty() {
        let (title, body) = match &running.work {
            Work::Delete(_) => (
                words::behind_deleted(outcome.deleted),
                title_of(&folder_of(&running.work)),
            ),
            work => (finished(work), words::behind_items(items_of(work) as u64)),
        };

        return Some(Tidings {
            title,
            body,
            does: common::open().to_owned(),
            ..tidings
        });
    }

    let needs_an_answer = outcome.failed.iter().any(|trouble| {
        matches!(
            trouble.why,
            Why::Denied
                | Why::NotBinned(_)
                | Why::NotReplaced { .. }
                | Why::Locked(_)
                | Why::WrongPassword(_)
        )
    });
    let title = if needs_an_answer {
        words::behind_needs_an_answer()
    } else {
        words::behind_failed()
    };
    let body = outcome
        .failed
        .iter()
        .map(|trouble| trouble.told.as_str())
        .find(|told| !told.is_empty())
        .map_or_else(|| running.work.going_on(""), str::to_owned);

    Some(Tidings {
        title: title.to_owned(),
        body,
        does: words::behind_look().to_owned(),
        ..tidings
    })
}

fn finished(work: &Work) -> String {
    let folder = || name_of(&folder_of(work));

    match work {
        Work::Bring { way: Way::Copy, .. } => words::behind_copied(folder()),
        Work::Bring { way: Way::Move, .. } => words::behind_moved(folder()),
        Work::Unpack { .. } => words::behind_unpacked(folder()),
        Work::Pack { .. } => words::behind_packed(folder()),
        Work::Bin(_) => words::behind_binned().to_owned(),
        Work::PutBack(_) => words::behind_put_back().to_owned(),
        _ => words::behind_done().to_owned(),
    }
}

fn items_of(work: &Work) -> usize {
    match work {
        Work::Bring { paths, .. }
        | Work::Bin(paths)
        | Work::PutBack(paths)
        | Work::Delete(paths)
        | Work::Allow { paths, .. }
        | Work::Pack { paths, .. } => paths.len(),

        Work::RenameAll(all) => all.len(),
        Work::Undo(done) | Work::DoAgain(done) => done.len(),

        Work::Rename { .. }
        | Work::MakeAFolder(_)
        | Work::MakeAFile(_)
        | Work::Keep { .. }
        | Work::Unpack { .. } => 1,
    }
}

fn folder_of(work: &Work) -> PathBuf {
    let above = |path: Option<&PathBuf>| {
        path.and_then(|path| path.parent())
            .map_or_else(|| PathBuf::from("/"), Path::to_path_buf)
    };

    match work {
        Work::Bring { into, .. }
        | Work::Unpack { into, .. }
        | Work::Pack { into, .. }
        | Work::Keep { into, .. } => into.clone(),

        Work::Bin(paths)
        | Work::PutBack(paths)
        | Work::Delete(paths)
        | Work::Allow { paths, .. } => above(paths.first()),

        Work::Rename { path, .. } | Work::MakeAFolder(path) | Work::MakeAFile(path) => {
            above(Some(path))
        }

        Work::RenameAll(all) => above(all.first().map(|one| &one.path)),
        Work::Undo(_) | Work::DoAgain(_) => std::env::home_dir().unwrap_or_else(|| above(None)),
    }
}

pub(crate) fn called(work: &Work) -> String {
    match work {
        Work::Bring { paths, .. }
        | Work::Bin(paths)
        | Work::PutBack(paths)
        | Work::Delete(paths)
        | Work::Allow { paths, .. }
        | Work::Pack { paths, .. }
            if let [path] = paths.as_slice() =>
        {
            name_of(path)
        }

        Work::Rename { path, .. } | Work::MakeAFolder(path) | Work::MakeAFile(path) => {
            name_of(path)
        }

        Work::Unpack { archive, .. } => name_of(archive),
        Work::Keep { name, .. } => name.to_string_lossy().into_owned(),
        work => words::behind_items(items_of(work) as u64),
    }
}

fn as_said(folder: &Path) -> String {
    format!("\n{}", vde_toolkit::paths_as_said(&[folder.to_path_buf()]))
}

fn told_left(left: Duration) -> String {
    const MINUTE: u64 = 60;
    const LONGEST_IN_MINUTES: u64 = 90;

    match left.as_secs().div_ceil(MINUTE) {
        0 | 1 => words::behind_left_a_moment().to_owned(),
        minutes if minutes > LONGEST_IN_MINUTES => words::behind_left_hours(minutes.div_ceil(60)),
        minutes => words::behind_left_minutes(minutes),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        path::{Path, PathBuf},
        process,
        sync::Arc,
        time::{Duration, Instant},
    };

    use parking_lot::Mutex;
    use vde_status::{Heeded, Tidings};
    use vde_toolkit::{App, Desk, Wish, wayland};
    use vde_work::{Done, Going, Outcome, Told, Trouble, Way, Why, Work, name_of};

    use super::{BEHIND, Line, is_begun, next_number};
    use crate::{
        doing::{Deed, Running},
        files::{Files, Message},
    };

    type Waiting = (Tidings, Box<dyn FnOnce(Heeded) + Send>);

    pub static TOLD: Mutex<Vec<Waiting>> = Mutex::new(Vec::new());

    struct Window {
        files: Files,
        desk: Desk<Message>,
    }

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-behind-{name}-{}", process::id()));

            fs::create_dir_all(folder.join("into")).unwrap();
            fs::write(folder.join("film"), "film").unwrap();
            Self(folder)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    impl Window {
        fn at(folder: &Path) -> Self {
            let mut window = Self {
                files: Files::new(folder.to_path_buf()),
                desk: Desk::default(),
            };

            window.files.takes_up_what_goes_on_behind(&window.desk);
            window
        }

        fn copies(&mut self, from: &Path, into: &Path) -> (u64, Line, Arc<Going>) {
            let number = next_number();
            let line = self
                .files
                .doing
                .line
                .get_or_insert_with(|| Line::to(self.desk.post()))
                .clone();
            let going = Arc::new(Going::new(|_| {}));

            let running = Running::of(
                number,
                Work::Bring {
                    paths: vec![from.to_path_buf()],
                    into: into.to_path_buf(),
                    way: Way::Copy,
                    clash: vde_work::Clash::KeepBoth,
                },
                Some(Arc::clone(&going)),
                line.clone(),
            );

            is_begun(&running);
            self.files.doing.running.push(running);
            (number, line, going)
        }

        fn hears(&mut self) {
            while let Some(message) = self.desk.next_posted(Duration::ZERO) {
                self.files.update(message, &mut self.desk);
            }
        }

        fn is_closed(&self) -> bool {
            self.desk.wishes().contains(&Wish::Close)
        }
    }

    fn far(done: u64) -> Told {
        Told {
            done,
            whole: 100,
            name: "film".to_owned(),
            gone: Vec::new(),
        }
    }

    fn goes_on(number: u64, done: u64) -> Message {
        Message::Do(Deed::GoesOn(number, far(done)))
    }

    fn is_done(number: u64, outcome: Outcome) -> Message {
        Message::Do(Deed::IsDone(number, Arc::new(outcome)))
    }

    fn denied() -> Outcome {
        Outcome {
            failed: vec![Trouble {
                told: "It may not be written".to_owned(),
                why: Why::Denied,
            }],
            ..Outcome::default()
        }
    }

    #[test]
    fn what_goes_on_outlives_its_window_and_the_next_one_shows_it() {
        let scratch = Scratch::new("outlives");
        let mut first = Window::at(&scratch.0);

        let (number, line, _) = first.copies(&scratch.0.join("film"), &scratch.0.join("into"));

        first.files.leave(&mut first.desk);

        assert!(!first.is_closed());

        line.send(goes_on(number, 10));
        first.files.does(Deed::GoOnBehind, &mut first.desk);

        assert!(first.is_closed());

        drop(first);
        line.send(goes_on(number, 40));

        let mut second = Window::at(&scratch.0);

        let taken_up = &second.files.doing.running[0];

        assert_eq!(taken_up.number, number);
        assert_eq!(taken_up.told, Some(far(40)));
        assert!(BEHIND.left.lock().is_empty());

        line.send(goes_on(number, 70));
        second.hears();

        assert_eq!(second.files.doing.running[0].told, Some(far(70)));

        second.files.leave(&mut second.desk);

        assert!(second.is_closed());

        line.send(is_done(number, Outcome::default()));

        assert!(BEHIND.left.lock().is_empty());
        assert!(BEHIND.shown.lock().is_empty());

        let (tidings, _) = TOLD.lock().remove(0);

        assert!(tidings.title.contains("into"), "{tidings:?}");
        assert!(!tidings.does.is_empty());
    }

    #[test]
    fn what_was_said_while_the_window_closed_is_not_lost() {
        let scratch = Scratch::new("closing");
        let mut window = Window::at(&scratch.0);

        let (number, line, _) = window.copies(&scratch.0.join("film"), &scratch.0.join("into"));

        line.send(is_done(number, Outcome::default()));
        window.files.does(Deed::GoOnBehind, &mut window.desk);

        assert!(BEHIND.left.lock().is_empty());
        assert_eq!(TOLD.lock().len(), 1);
    }

    #[test]
    fn what_needs_an_answer_waits_for_a_window_that_asks_or_until_it_is_put_away() {
        let scratch = Scratch::new("answer");

        for is_answered in [true, false] {
            let mut window = Window::at(&scratch.0);

            let (number, line, _) = window.copies(&scratch.0.join("film"), &scratch.0.join("into"));

            window.files.does(Deed::GoOnBehind, &mut window.desk);
            line.send(is_done(number, denied()));

            let (tidings, heeded) = TOLD.lock().remove(0);

            assert_eq!(tidings.body, "It may not be written");
            assert_eq!(BEHIND.left.lock().len(), 1);

            if is_answered {
                let mut other = Window::at(&scratch.0);

                other.hears();

                assert!(other.files.doing.running.is_empty());
                assert!(other.desk.is_asking());
            } else {
                heeded(Heeded::PutAway);
            }

            assert!(BEHIND.left.lock().is_empty());
        }
    }

    #[test]
    fn it_is_stopped_from_outside_with_or_without_a_window_and_nobody_is_told_of_it() {
        let scratch = Scratch::new("stopped");

        for is_behind in [false, true] {
            let mut window = Window::at(&scratch.0);

            let (number, line, going) =
                window.copies(&scratch.0.join("film"), &scratch.0.join("into"));

            if is_behind {
                window.files.does(Deed::GoOnBehind, &mut window.desk);
            }

            BEHIND.heeds(vde_status::AskedOfOngoing::StopAll);
            window.hears();

            assert!(going.is_stopped());

            line.send(is_done(number, denied()));
            window.hears();

            assert!(BEHIND.left.lock().is_empty());
            assert!(BEHIND.shown.lock().is_empty());
            assert!(TOLD.lock().is_empty());
        }
    }

    #[test]
    fn how_far_it_is_and_how_long_it_takes_is_told_once_it_is_known() {
        let scratch = Scratch::new("far");
        let mut window = Window::at(&scratch.0);

        let (number, line, _) = window.copies(&scratch.0.join("film"), &scratch.0.join("into"));
        let shown = || BEHIND.shown.lock()[0].ongoing.clone();

        line.send(goes_on(number, 25));

        assert_eq!(shown().share, Some(0.25));
        assert!(shown().what.contains("film"));
        assert!(!shown().about.contains('\u{b7}'));

        BEHIND.shown.lock()[0].begun = Instant::now().checked_sub(Duration::from_secs(60)).unwrap();
        line.send(goes_on(number, 25));

        assert!(shown().about.contains("3 min left"), "{}", shown().about);
    }

    fn wait_for_tidings() {
        const PATIENCE: Duration = Duration::from_secs(10);

        let until = Instant::now() + PATIENCE;

        while TOLD.lock().is_empty() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn what_was_moved_behind_a_closed_window_is_let_go_of_and_undone_in_the_next() {
        let scratch = Scratch::new("undone-later");
        let (film, into) = (scratch.0.join("film"), scratch.0.join("into"));
        let mut owner = Window::at(&scratch.0);
        let mut brings = Window::at(&into);

        owner
            .files
            .take_paths(vec![film.clone()], true, &mut owner.desk);
        owner.desk.take_wishes();

        brings.files.bring(
            wayland::Files {
                paths: vec![film.clone()],
                are_cut: true,
            },
            &mut brings.desk,
        );
        brings.files.does(Deed::GoOnBehind, &mut brings.desk);

        while !brings.is_closed() {
            let message = brings
                .desk
                .next_posted(Duration::from_secs(10))
                .expect("an answer");

            brings.files.update(message, &mut brings.desk);
        }

        drop(brings);
        wait_for_tidings();

        assert!(into.join("film").exists());

        owner.hears();

        assert!(owner.files.doing.cut.is_empty());
        assert!(owner.desk.wishes().contains(&Wish::ForgetTheCut));

        let mut next = Window::at(&into);

        next.files.does(Deed::Undo, &mut next.desk);

        let until = Instant::now() + Duration::from_secs(10);

        while !film.exists() && Instant::now() < until {
            next.hears();
            std::thread::sleep(Duration::from_millis(5));
        }

        assert_eq!(fs::read_to_string(film).unwrap(), "film");
        assert!(!into.join("film").exists());
    }

    #[test]
    fn what_could_partly_not_be_done_behind_is_remembered_once() {
        let scratch = Scratch::new("remembered-once");

        for is_put_away in [false, true] {
            let mut window = Window::at(&scratch.0);

            let (number, line, _) = window.copies(&scratch.0.join("film"), &scratch.0.join("into"));

            window.files.does(Deed::GoOnBehind, &mut window.desk);
            line.send(is_done(
                number,
                Outcome {
                    done: vec![Done::Made(scratch.0.join("into/film"))],
                    ..denied()
                },
            ));

            let (_, heeded) = TOLD.lock().remove(0);

            if is_put_away {
                heeded(Heeded::PutAway);
            }

            let mut next = Window::at(&scratch.0);

            next.hears();

            assert_eq!(next.files.doing.remembered(), 1, "{is_put_away}");
        }
    }

    #[test]
    fn a_real_copy_ends_without_its_window() {
        const PATIENCE: Duration = Duration::from_secs(10);

        let scratch = Scratch::new("real");
        let mut window = Window::at(&scratch.0);

        window.files.start_now(
            Work::Bring {
                paths: vec![scratch.0.join("film")],
                into: scratch.0.join("into"),
                way: Way::Copy,
                clash: vde_work::Clash::KeepBoth,
            },
            &window.desk,
        );
        window.files.does(Deed::GoOnBehind, &mut window.desk);
        drop(window);

        let until = Instant::now() + PATIENCE;

        while TOLD.lock().is_empty() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }

        assert_eq!(TOLD.lock().len(), 1);
        assert_eq!(
            fs::read_to_string(scratch.0.join("into/film")).unwrap(),
            "film"
        );
        assert_eq!(name_of(&scratch.0.join("into")), "into");
    }
}
