use std::{
    mem,
    os::unix::process::ExitStatusExt,
    path::{Path, PathBuf},
    process::ExitStatus,
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use parking_lot::{Mutex, MutexGuard};
use rustix::system::uname;
use vde_core::{Key, KeyEvent, Modifiers, Stroke};
use vde_pty::{InFront, PaneOrigin, Program, Session};
use vde_status::Heeded;
use vde_toolkit::widgets::Host;
use vde_vt::{CellSize, Colours, Event, GridSize, LinkSeen, Read, Settings, Terminal, View};

use crate::{
    asked::{Environment, Start},
    elsewhere::host_in,
    flood::{Flood, Rush},
    transfer::{Transfer, folder_in_a_title},
    waiting::Waiting,
};

const LONGEST_UPDATE: Duration = Duration::from_millis(150);
const LOOKS_AGAIN_AFTER: Duration = Duration::from_millis(500);

static ALL: Mutex<Vec<Weak<Shell>>> = Mutex::new(Vec::new());

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    Touched,
    Said(Event),
    Answered(Answered),
    Away,
    Ended,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    pub heeded: Heeded,
    pub when_pressed: Option<String>,
    pub when_closed: Option<String>,
}

pub type Tell = Arc<dyn Fn(News) + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Back,
    On,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Away {
    pub host: Host,
    pub is_by_ssh: bool,
}

#[derive(Default)]
struct Looked {
    in_front: Option<InFront>,
    leading: Option<InFront>,
    when: Option<Instant>,
    away: Option<Away>,
    title: Option<String>,
}

#[derive(Debug, Default)]
pub struct Before {
    pub written: String,
    pub is_a_command: bool,
    pub reaches: Option<Start>,
}

pub struct Shell {
    pub program: String,
    pub is_a_command: bool,
    pub reaches: Option<Start>,
    is_lost: AtomicBool,
    pieces: AtomicU64,
    pub waiting: Waiting,
    terminal: Mutex<Terminal>,
    session: Session,
    tell: Mutex<Tell>,
    deletes_words_as: Option<Program>,
    awaits_a_look: AtomicBool,
    unfinished_since: Mutex<Option<Instant>>,
    has_ended: AtomicBool,
    looked: Mutex<Looked>,
}

impl Way {
    fn deleted_by(event: &KeyEvent) -> Option<Self> {
        if event.stroke == Stroke::Release || event.modifiers.without_locks() != Modifiers::CONTROL
        {
            return None;
        }

        match event.key {
            Key::Backspace => Some(Self::Back),
            Key::Delete => Some(Self::On),
            _ => None,
        }
    }
}

impl Shell {
    #[cfg(test)]
    pub fn start(
        program: &Program,
        surroundings: (Option<&Path>, Option<&Environment>),
        settings: Settings,
        colours: Colours,
        tell: Tell,
    ) -> vde_pty::Result<Arc<Self>> {
        Self::start_after(
            Before::default(),
            program,
            surroundings,
            settings,
            colours,
            tell,
        )
    }

    pub fn start_after(
        before: Before,
        program: &Program,
        (folder, environment): (Option<&Path>, Option<&Environment>),
        settings: Settings,
        colours: Colours,
        tell: Tell,
    ) -> vde_pty::Result<Arc<Self>> {
        const LATEST_END: Duration = Duration::from_millis(200);

        let session = Session::start(program, folder, environment, settings.size, settings.cell)?;
        let mut terminal = Terminal::new(settings, colours);

        shows_again(&before.written, &mut terminal);

        let shell = Arc::new(Self {
            program: program
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            is_a_command: before.is_a_command,
            reaches: before.reaches,
            is_lost: AtomicBool::new(false),
            waiting: Waiting::default(),
            pieces: AtomicU64::new(0),
            terminal: Mutex::new(terminal),
            session,
            tell: Mutex::new(tell),
            deletes_words_as: Some(program)
                .filter(|program| program.knows_how_to_delete_words())
                .cloned(),
            awaits_a_look: AtomicBool::new(false),
            unfinished_since: Mutex::new(None),
            has_ended: AtomicBool::new(false),
            looked: Mutex::default(),
        });
        let read = Arc::clone(&shell);

        {
            let mut all = ALL.lock();

            all.retain(|shell| shell.strong_count() > 0);
            all.push(Arc::downgrade(&shell));
        }

        thread::spawn(move || {
            read.read_all();

            let status = read.session.status_it_ended_with(LATEST_END);
            let code = status.and_then(|status| status.code());
            let is_lost = read.reaches.is_some()
                && !read.session.is_hung_up()
                && status.is_some_and(|status| match read.transfer() {
                    Some(_) => !status.success(),
                    None => has_failed(status),
                });

            read.is_lost.store(is_lost, Ordering::Release);
            read.has_ended.store(true, Ordering::Release);
            read.waiting.has_ended(code);
            read.session.bury();
            read.tell(News::Ended);
        });
        Ok(shell)
    }

    pub fn origins() -> Vec<PaneOrigin> {
        ALL.lock()
            .iter()
            .filter_map(Weak::upgrade)
            .map(|shell| shell.session.origin())
            .collect()
    }

    pub fn tells(&self, tell: Tell) {
        *self.tell.lock() = tell;
        self.awaits_a_look.store(false, Ordering::Release);
    }

    pub fn tell(&self, news: News) {
        let tell = Arc::clone(&self.tell.lock());

        tell(news);
    }

    pub fn is_looked_at(&self) {
        self.awaits_a_look.store(false, Ordering::Release);
    }

    pub fn terminal(&self) -> MutexGuard<'_, Terminal> {
        self.terminal.lock()
    }

    pub fn look(&self, view: &mut View, pointed: Option<&LinkSeen>) -> bool {
        let mut terminal = self.terminal.lock();

        self.awaits_a_look.store(false, Ordering::Release);

        let is_in_the_middle_of_it = terminal
            .synchronized_since()
            .is_some_and(|since| since.elapsed() < LONGEST_UPDATE);

        if is_in_the_middle_of_it {
            return false;
        }

        terminal.look(view, pointed);
        true
    }

    pub fn write(&self, bytes: &[u8]) {
        if !bytes.is_empty() && !self.has_ended() {
            tell_if_unwritten(self.session.write(bytes));
        }
    }

    fn answer(&self, replies: &[u8]) {
        if !replies.is_empty() {
            tell_if_unwritten(self.session.answer(replies));
        }
    }

    pub fn resize(&self, size: GridSize, cell: CellSize) {
        let mut terminal = self.terminal.lock();

        if terminal.size() == size && terminal.cell() == cell {
            return;
        }

        terminal.resize(size, cell);

        let replies = terminal.take_replies();

        drop(terminal);

        if !self.has_ended()
            && let Err(error) = self.session.resize(size, cell)
        {
            eprintln!("vde-terminal: the size was not told: {error}");
        }

        self.answer(&replies);
    }

    pub fn wear(&self, colours: Colours) {
        let mut terminal = self.terminal.lock();

        terminal.wear(colours);

        let replies = terminal.take_replies();

        drop(terminal);
        self.answer(&replies);
    }

    pub fn tell_focus(&self, is_focused: bool) {
        const FOCUSED: &[u8] = b"\x1b[I";
        const UNFOCUSED: &[u8] = b"\x1b[O";

        if self.terminal.lock().modes().focus_told {
            self.write(if is_focused { FOCUSED } else { UNFOCUSED });
        }
    }

    pub fn running(&self) -> Option<String> {
        (!self.has_ended()).then(|| self.session.running())?
    }

    pub fn waits_at_a_prompt(&self) -> bool {
        self.session.waits_at_a_prompt()
    }

    pub fn asks_for_what_is_hidden(&self) -> bool {
        self.session.takes_whole_lines() && self.session.hides_what_is_typed()
            || self.session.who_may_ask_for_a_password().is_some()
    }

    pub fn ends_what_was_under_way(&self) {
        let events = {
            let mut terminal = self.terminal.lock();

            terminal.end_what_was_under_way();
            terminal.take_events()
        };

        for event in events {
            self.tell(News::Said(event));
        }
    }

    pub fn lost(&self) -> Option<&str> {
        let start = self
            .reaches
            .as_ref()
            .filter(|_| self.is_lost.load(Ordering::Acquire))?;

        start.reaches.as_deref()
    }

    pub fn transfer(&self) -> Option<&Transfer> {
        self.reaches.as_ref()?.transfer.as_deref()
    }

    pub fn is_connected_by_ssh(&self) -> bool {
        !self.has_ended() && self.away().is_some_and(|away| away.is_by_ssh)
    }

    pub fn away(&self) -> Option<Away> {
        self.looked.lock().away.clone()
    }

    pub fn leads_to_another(&self) -> bool {
        self.reaches
            .as_ref()
            .is_some_and(|start| start.reaches.is_some())
            || self.looked.lock().away.is_some()
    }

    pub fn title(&self) -> Option<String> {
        self.looked.lock().title.clone()
    }

    pub fn leading_elsewhere(&self) -> Option<InFront> {
        self.session.led_by().filter(InFront::is_typed_into)
    }

    fn notices_who_is_in_front(&self) {
        let in_front = self.session.in_front();

        {
            let mut looked = self.looked.lock();

            let is_known = looked.in_front == in_front
                && looked.leading.as_ref().is_none_or(InFront::is_still_there)
                && looked
                    .when
                    .is_some_and(|when| when.elapsed() < LOOKS_AGAIN_AFTER);

            if is_known {
                return;
            }

            looked.in_front = in_front;
            looked.when = Some(Instant::now());
        }

        let leading = self.leading_elsewhere();
        let away = leading.as_ref().and_then(|process| {
            let host = host_in(&process.name, &process.arguments()?)?;

            Some(Away {
                host,
                is_by_ssh: process.name == "ssh",
            })
        });
        let mut looked = self.looked.lock();

        let has_changed = looked.away != away;

        looked.leading = leading;
        looked.away = away;
        drop(looked);

        if has_changed {
            self.tell(News::Away);
        }
    }

    pub fn folder(&self) -> Option<PathBuf> {
        if self.has_ended() {
            return None;
        }

        let told = self.terminal.lock().folder().cloned();

        told.filter(|folder| is_here(&folder.host) && folder.path.is_dir())
            .filter(|_| !self.session.leads_elsewhere())
            .map(|folder| folder.path)
            .or_else(|| self.session.folder())
    }

    pub fn folder_here(&self) -> Option<PathBuf> {
        (!self.session.leads_elsewhere()).then(|| self.folder())?
    }

    pub fn folder_there(&self) -> Option<String> {
        let terminal = self.terminal.lock();
        let told = terminal
            .folder()
            .filter(|folder| !is_here(&folder.host))
            .and_then(|folder| folder.path.to_str());

        told.or_else(|| folder_in_a_title(terminal.title()))
            .map(str::to_owned)
    }

    pub fn last_line(&self) -> String {
        self.terminal.lock().line_of_the_cursor()
    }

    pub fn pieces(&self) -> u64 {
        self.pieces.load(Ordering::Relaxed)
    }

    pub fn hides_what_is_typed(&self) -> bool {
        self.session.takes_whole_lines() && self.session.hides_what_is_typed()
    }

    pub fn written(&self, most: u64) -> Option<String> {
        const LINES_AT_ONCE: u64 = 200;

        let is_at_a_prompt = self.session.has_a_shell_in_front();

        let written = self.terminal.lock().written(most, is_at_a_prompt)?;
        let mut text = String::new();
        let mut from = written.lines.start;

        while from < written.lines.end {
            let to = (from + LINES_AT_ONCE).min(written.lines.end);
            let terminal = self.terminal.lock();

            let piece = terminal.written_with_its_colours(&written, from..to);

            MutexGuard::unlock_fair(terminal);
            text.push_str(&piece?);
            from = to;
        }

        Some(text)
    }

    pub fn hang_up(&self) {
        if self.lost().is_none() {
            self.session.hang_up();
        }
    }

    pub fn has_ended(&self) -> bool {
        self.has_ended.load(Ordering::Acquire)
    }

    pub fn deletes_a_word_by(&self, event: &KeyEvent) -> Option<&'static [u8]> {
        let way = Way::deleted_by(event)?;
        let has_keys_of_its_own = {
            let terminal = self.terminal.lock();

            if terminal.is_alternate() || way == Way::On && terminal.is_at_the_end_of_the_line() {
                return None;
            }

            terminal.keyboard_flags() != 0 || terminal.other_keys() != 0
        };

        if self.session.takes_whole_lines() {
            return (way == Way::Back).then_some(b"\x17");
        }

        let is_ours = self
            .deletes_words_as
            .as_ref()
            .is_some_and(|program| self.session.is_still(program));

        if is_ours {
            return Some(match way {
                Way::Back => b"\x1b[127;5u",
                Way::On => b"\x1b[3;5u",
            });
        }

        let takes_keys_itself =
            has_keys_of_its_own || self.session.who_may_ask_for_a_password().is_some();

        if takes_keys_itself && !self.session.has_a_shell_in_front() {
            return None;
        }

        Some(match way {
            Way::Back => b"\x1b\x7f",
            Way::On => b"\x1bd",
        })
    }

    fn read_all(&self) {
        const PIECE: usize = 1 << 16;
        const LONGEST_HOLD: usize = 1 << 15;

        let mut bytes = vec![0; PIECE];
        let mut rush = Rush::default();
        let mut has_help = false;
        let flood = Flood::default();

        thread::scope(|scope| {
            while let Some(length) = self.read_a_piece(&mut bytes) {
                let piece = &bytes[..length];

                if !rush.is_on_after(length) && flood.has_run_dry() {
                    self.take(piece);
                    continue;
                }

                if !mem::replace(&mut has_help, true) {
                    scope.spawn(|| {
                        flood.take_each(|bytes| {
                            for piece in bytes.chunks(LONGEST_HOLD) {
                                if self.session.is_hung_up() {
                                    break;
                                }

                                self.take(piece);
                            }
                        });
                    });
                }

                flood.give(piece);
            }

            if self.session.is_hung_up() {
                flood.cut_short();
            } else {
                flood.end();
            }
        });
    }

    fn read_a_piece(&self, into: &mut [u8]) -> Option<usize> {
        loop {
            let within = self
                .unfinished_since
                .lock()
                .map(|since| LONGEST_UPDATE.saturating_sub(since.elapsed()))
                .filter(|left| !left.is_zero());

            match self.session.read_within(into, within) {
                Ok(Some(0)) => return None,
                Ok(Some(length)) => return Some(length),

                Ok(None) => self.asks_for_a_look(),

                Err(error) => {
                    eprintln!("vde-terminal: a session broke: {error}");
                    return None;
                }
            }
        }
    }

    fn asks_for_a_look(&self) {
        if !self.awaits_a_look.swap(true, Ordering::AcqRel) {
            self.tell(News::Touched);
        }
    }

    fn take(&self, bytes: &[u8]) {
        let mut left = bytes;

        self.pieces.fetch_add(1, Ordering::Relaxed);

        while !left.is_empty() && !self.session.is_hung_up() {
            let mut terminal = self.terminal.lock();

            let Read { length, job } = terminal.read(left);

            left = &left[length..];

            if let Some(job) = job {
                let done = MutexGuard::unlocked_fair(&mut terminal, || {
                    if job.names_a_file() && self.session.may_lead_elsewhere() {
                        job.refused_from_elsewhere()
                    } else {
                        job.done()
                    }
                });

                terminal.take_picture(done);
            }

            let replies = terminal.take_replies();
            let events = terminal.take_events();
            let unfinished_since = terminal.synchronized_since();

            MutexGuard::unlock_fair(terminal);
            self.answer(&replies);
            self.notices_who_is_in_front();

            *self.unfinished_since.lock() = unfinished_since;

            if unfinished_since.is_none() {
                self.asks_for_a_look();
            }

            for event in events {
                if let Event::Titled(title) = &event {
                    self.looked.lock().title = Some(title.clone());
                }

                if let Event::CommandEnded { code, .. } = &event {
                    self.waiting.has_ended_a_command(*code);
                }

                self.tell(News::Said(event));
            }
        }
    }
}

fn shows_again(written: &str, terminal: &mut Terminal) {
    let mut left = written.as_bytes();

    while !left.is_empty() {
        let Read { length, .. } = terminal.read(left);

        left = &left[length..];
    }

    terminal.take_events();
    terminal.take_replies();
}

fn has_failed(status: ExitStatus) -> bool {
    const OF_SSH_ITSELF: i32 = 255;

    status.signal().is_some() || status.code() == Some(OF_SSH_ITSELF)
}

fn tell_if_unwritten(written: vde_pty::Result<()>) {
    if let Err(error) = written {
        eprintln!("vde-terminal: nothing was written: {error}");
    }
}

pub fn is_here(told: &str) -> bool {
    told.is_empty() || told == "localhost" || told.as_bytes() == uname().nodename().to_bytes()
}

#[cfg(test)]
pub mod tests {
    use std::{
        num::NonZeroU32,
        path::PathBuf,
        sync::{
            Arc,
            mpsc::{Receiver, channel},
        },
        time::{Duration, Instant},
    };

    use vde_core::{Key, KeyEvent, Modifiers};
    use vde_pty::Program;
    use vde_vt::{CellSize, Colours, CursorShape, Event, GridSize, Settings, View};

    use super::{LONGEST_UPDATE, News, Shell};

    const DEADLINE: Duration = Duration::from_secs(5);
    const CELL: CellSize = CellSize {
        width: NonZeroU32::new(9).unwrap(),
        height: NonZeroU32::new(20).unwrap(),
    };

    fn started(script: &str) -> (Arc<Shell>, Receiver<News>) {
        let (sender, heard) = channel();
        let program = Program {
            path: PathBuf::from("/bin/sh"),
            args: vec!["-c".into(), script.into()],
            environment: Vec::new(),
        };
        let settings = Settings {
            size: GridSize::CLASSIC,
            cell: CELL,
            scrollback_lines: 1_000,
            cursor: CursorShape::Block,
            cursor_blinks: false,
        };

        let shell = Shell::start(
            &program,
            (None, None),
            settings,
            Colours::default(),
            Arc::new(move |news| drop(sender.send(news))),
        )
        .unwrap();

        (shell, heard)
    }

    fn heard_until(heard: &Receiver<News>, last: &News) -> Vec<News> {
        let begun = Instant::now();
        let mut all = Vec::new();

        while all.last() != Some(last) {
            let left = DEADLINE.checked_sub(begun.elapsed()).unwrap();

            all.push(heard.recv_timeout(left).unwrap());
        }

        all
    }

    fn first_row(shell: &Shell) -> String {
        let mut view = View::new(GridSize::CLASSIC, CELL);

        assert!(shell.look(&mut view, None));

        view.rows[0]
            .row
            .written()
            .iter()
            .map(|cell| cell.letter)
            .collect()
    }

    #[test]
    fn what_a_program_writes_is_there_when_its_end_is_told() {
        let (shell, heard) = started("printf '\\033]2;Mail\\007final words'");
        let news = heard_until(&heard, &News::Ended);

        assert!(news.contains(&News::Said(Event::Titled("Mail".to_owned()))));
        assert!(news.contains(&News::Touched));
        assert!(shell.has_ended());
        assert_eq!(shell.running(), None);
        assert_eq!(first_row(&shell), "final words");
    }

    #[test]
    fn a_window_is_woken_once_and_again_only_after_it_looked() {
        let (shell, heard) = started(
            "stty -echo; for n in 1 2 3; do echo $n; sleep 0.02; done; read word; echo $word",
        );

        heard_until(&heard, &News::Touched);

        assert!(heard.recv_timeout(Duration::from_millis(200)).is_err());

        first_row(&shell);
        shell.write(b"\n");

        assert!(heard_until(&heard, &News::Ended).contains(&News::Touched));
    }

    #[test]
    fn a_picture_half_drawn_is_shown_only_if_its_end_never_comes() {
        let (shell, heard) = started("printf 'half\\033[?2026hdone'; read word");

        heard_until(&heard, &News::Touched);

        let begun = Instant::now();
        let mut view = View::new(GridSize::CLASSIC, CELL);

        if !shell.look(&mut view, None) {
            heard_until(&heard, &News::Touched);

            assert!(begun.elapsed() < LONGEST_UPDATE + DEADLINE);
            assert!(shell.look(&mut view, None));
        }

        shell.hang_up();
        heard_until(&heard, &News::Ended);
    }

    #[test]
    fn a_word_is_deleted_in_a_line_the_terminal_itself_edits() {
        let (shell, heard) = started("echo; read word");
        let backspace = KeyEvent::pressed(Key::Backspace, Modifiers::CONTROL);

        heard_until(&heard, &News::Touched);

        assert_eq!(shell.deletes_a_word_by(&backspace), Some(&b"\x17"[..]));
        assert_eq!(
            shell.deletes_a_word_by(&KeyEvent::pressed(Key::Backspace, Modifiers::NONE)),
            None
        );

        shell.hang_up();
        heard_until(&heard, &News::Ended);
    }

    #[test]
    fn a_shell_hung_up_lets_go_of_its_thread() {
        let (shell, heard) = started("trap '' HUP; exec sleep 3");

        shell.hang_up();
        heard_until(&heard, &News::Ended);

        let weak = Arc::downgrade(&shell);

        drop(shell);

        let begun = Instant::now();

        while weak.upgrade().is_some() && begun.elapsed() < DEADLINE {
            std::thread::yield_now();
        }

        assert!(weak.upgrade().is_none());
    }
}
