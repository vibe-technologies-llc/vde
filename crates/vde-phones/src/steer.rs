use std::{
    collections::{HashSet, VecDeque},
    fs,
    io::{Read, Write},
    os::fd::{AsFd, OwnedFd},
    sync::Arc,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{OFlags, fcntl_getfl, fcntl_setfl},
    pipe::{PipeFlags, pipe_with},
};
use vde_phones_client::DeviceKey;
use vde_tether::words::Word;
use vde_wayland::{FromTheDesktop, Remote, RemoteInput};

pub const STEER_SILENCE: Duration = Duration::from_secs(3);
pub const STEER_HANDOFF: Duration = Duration::from_millis(500);
pub const FOR_NOW_MOTION_MAX_AGE: Duration = Duration::from_millis(100);
pub const FOR_NOW_DISCRETE_MAX_AGE: Duration = Duration::from_secs(1);

const KEYBOARD: u32 = 1;
const POINTER: u32 = 2;
const STEER_DEVICES: u32 = KEYBOARD | POINTER;
const FIXED_SCALE: f64 = 256.0;
const MAX_MOVE: f64 = 16_384.0;
const MAX_SCROLL: f64 = 2_000.0;
const MAX_QUEUED_ENTRIES: usize = 512;
const MAX_QUEUED_TEXT_BYTES: usize = 16 * 1024;
const MOST_HELD_BUTTONS: usize = 8;
const MOST_HELD_KEYS: usize = 32;
const FIRST_POINTER_BUTTON: u32 = 0x110;
const LAST_POINTER_BUTTON: u32 = 0x117;
const LAST_KEYCODE: u32 = 255;
const KEY_TAB: u32 = 15;
const KEY_ENTER: u32 = 28;
const UNICODE_KEYSYM_BASE: u32 = 0x0100_0000;

pub type RemoteOpener = Arc<dyn Fn(u32) -> vde_wayland::Result<Remote> + Send + Sync>;
pub type OnEndedByPerson = Arc<dyn Fn(DeviceKey) + Send + Sync>;

pub fn default_remote_opener() -> RemoteOpener {
    Arc::new(Remote::taken)
}

pub fn is_steering_word(word: &Word) -> bool {
    matches!(
        word,
        Word::PointerMove(_)
            | Word::PointerButton(_)
            | Word::Scroll(_)
            | Word::KeyPress(_)
            | Word::Typed(_)
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueuedKind {
    Move {
        right: i64,
        down: i64,
    },
    Scroll {
        right: i64,
        down: i64,
        is_over: bool,
    },
    Button {
        button: u32,
        is_down: bool,
    },
    Key {
        code: u32,
        is_down: bool,
    },
    KeyTap {
        code: u32,
        count: u16,
    },
    Typed {
        text: String,
    },
}

#[derive(Clone, Debug)]
struct QueuedItem {
    at: Instant,
    kind: QueuedKind,
}

#[derive(Default)]
struct SteerQueue {
    items: VecDeque<QueuedItem>,
    text_bytes: usize,
}

impl SteerQueue {
    fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    fn clear(&mut self) {
        self.items.clear();
        self.text_bytes = 0;
    }

    fn remove_at(&mut self, index: usize) {
        if let Some(removed) = self.items.remove(index)
            && let QueuedKind::Typed { text } = removed.kind
        {
            self.text_bytes = self.text_bytes.saturating_sub(text.len());
        }
    }

    fn push(
        &mut self,
        word: Word,
        at: Instant,
        motion_max_age: Duration,
        discrete_max_age: Duration,
    ) -> bool {
        let kind = match word {
            Word::PointerMove(moved) => {
                if moved.right == 0 && moved.down == 0 {
                    return false;
                }

                if let Some(back) = self.items.back_mut()
                    && let QueuedKind::Move { right, down } = &mut back.kind
                {
                    if at.saturating_duration_since(back.at) > motion_max_age {
                        *right = i64::from(moved.right);
                        *down = i64::from(moved.down);
                        back.at = at;
                    } else {
                        *right = right.saturating_add(i64::from(moved.right));
                        *down = down.saturating_add(i64::from(moved.down));
                    }

                    return true;
                }

                QueuedKind::Move {
                    right: i64::from(moved.right),
                    down: i64::from(moved.down),
                }
            }

            Word::Scroll(scrolled) => {
                if scrolled.right == 0 && scrolled.down == 0 && !scrolled.is_over {
                    return false;
                }

                if let Some(back) = self.items.back_mut()
                    && let QueuedKind::Scroll {
                        right,
                        down,
                        is_over,
                    } = &mut back.kind
                    && !*is_over
                {
                    if at.saturating_duration_since(back.at) > motion_max_age {
                        *right = i64::from(scrolled.right);
                        *down = i64::from(scrolled.down);
                        *is_over = scrolled.is_over;
                        back.at = at;
                    } else {
                        *right = right.saturating_add(i64::from(scrolled.right));
                        *down = down.saturating_add(i64::from(scrolled.down));
                        *is_over = scrolled.is_over;
                    }

                    return true;
                }

                QueuedKind::Scroll {
                    right: i64::from(scrolled.right),
                    down: i64::from(scrolled.down),
                    is_over: scrolled.is_over,
                }
            }

            Word::PointerButton(pressed) => {
                if !(FIRST_POINTER_BUTTON..=LAST_POINTER_BUTTON).contains(&pressed.button) {
                    return false;
                }

                QueuedKind::Button {
                    button: pressed.button,
                    is_down: pressed.is_down,
                }
            }

            Word::KeyPress(pressed) => {
                if !(1..=LAST_KEYCODE).contains(&pressed.key) {
                    return false;
                }

                if !pressed.is_down
                    && let Some(back) = self.items.back()
                    && matches!(
                        back.kind,
                        QueuedKind::Key {
                            code,
                            is_down: true
                        } if code == pressed.key
                    )
                {
                    let press_at = back.at;

                    self.items.pop_back();

                    if let Some(prev) = self.items.back_mut()
                        && let QueuedKind::KeyTap { code, count } = &mut prev.kind
                        && *code == pressed.key
                        && *count < u16::MAX
                        && at.saturating_duration_since(prev.at) <= discrete_max_age
                    {
                        *count += 1;
                        return true;
                    }

                    self.items.push_back(QueuedItem {
                        at: press_at,
                        kind: QueuedKind::KeyTap {
                            code: pressed.key,
                            count: 1,
                        },
                    });
                    return true;
                }

                QueuedKind::Key {
                    code: pressed.key,
                    is_down: pressed.is_down,
                }
            }

            Word::Typed(typed) => {
                let text = typed.text.into_string();

                if text.is_empty() {
                    return false;
                }

                QueuedKind::Typed { text }
            }

            _ => return false,
        };

        if let QueuedKind::Typed { text } = &kind
            && self.text_bytes.saturating_add(text.len()) > MAX_QUEUED_TEXT_BYTES
        {
            return false;
        }

        if self.items.len() >= MAX_QUEUED_ENTRIES {
            match &kind {
                QueuedKind::Button {
                    button,
                    is_down: false,
                } => {
                    if let Some(pos) = self.items.iter().rposition(|item| {
                        matches!(
                            item.kind,
                            QueuedKind::Button {
                                button: held,
                                is_down: true
                            } if held == *button
                        )
                    }) {
                        self.remove_at(pos);
                        return true;
                    }

                    if !self.evict_oldest_non_release() {
                        return false;
                    }
                }

                QueuedKind::Key {
                    code,
                    is_down: false,
                } => {
                    if let Some(pos) = self.items.iter().rposition(|item| {
                        matches!(
                            item.kind,
                            QueuedKind::Key {
                                code: held,
                                is_down: true
                            } if held == *code
                        )
                    }) {
                        self.remove_at(pos);
                        return true;
                    }

                    if !self.evict_oldest_non_release() {
                        return false;
                    }
                }

                QueuedKind::Scroll { is_over: true, .. } => {
                    if !self.evict_oldest_non_release() {
                        return false;
                    }
                }

                QueuedKind::Move { .. }
                | QueuedKind::Scroll { is_over: false, .. }
                | QueuedKind::Button { is_down: true, .. }
                | QueuedKind::Key { is_down: true, .. }
                | QueuedKind::KeyTap { .. }
                | QueuedKind::Typed { .. } => {
                    if !self.evict_oldest_motion() {
                        return false;
                    }
                }
            }
        }

        if let QueuedKind::Typed { text } = &kind {
            self.text_bytes = self.text_bytes.saturating_add(text.len());
        }

        self.items.push_back(QueuedItem { at, kind });
        true
    }

    fn evict_oldest_motion(&mut self) -> bool {
        if let Some(pos) = self.items.iter().position(|item| {
            matches!(
                item.kind,
                QueuedKind::Move { .. } | QueuedKind::Scroll { is_over: false, .. }
            )
        }) {
            self.remove_at(pos);
            return true;
        }

        false
    }

    fn evict_oldest_non_release(&mut self) -> bool {
        if self.evict_oldest_motion() {
            return true;
        }

        if let Some(pos) = self.items.iter().position(|item| {
            !matches!(
                item.kind,
                QueuedKind::Button { is_down: false, .. }
                    | QueuedKind::Key { is_down: false, .. }
                    | QueuedKind::Scroll { is_over: true, .. }
            )
        }) {
            self.remove_at(pos);
            return true;
        }

        false
    }

    fn drain_batch(
        &mut self,
        now: Instant,
        motion_max_age: Duration,
        discrete_max_age: Duration,
        held: &mut HeldState,
    ) -> Vec<RemoteInput> {
        let mut out = Vec::new();

        while let Some(item) = self.items.pop_front() {
            let age = now.saturating_duration_since(item.at);

            match item.kind {
                QueuedKind::Move { right, down } => {
                    if age > motion_max_age {
                        continue;
                    }

                    let dx = (right as f64 / FIXED_SCALE).clamp(-MAX_MOVE, MAX_MOVE);
                    let dy = (down as f64 / FIXED_SCALE).clamp(-MAX_MOVE, MAX_MOVE);

                    if dx != 0.0 || dy != 0.0 {
                        out.push(RemoteInput::MoveBy { dx, dy });
                    }
                }

                QueuedKind::Scroll {
                    right,
                    down,
                    is_over,
                } => {
                    let is_stale = age > motion_max_age;

                    if !is_stale {
                        let dx = (right as f64 / FIXED_SCALE).clamp(-MAX_SCROLL, MAX_SCROLL);
                        let dy = (down as f64 / FIXED_SCALE).clamp(-MAX_SCROLL, MAX_SCROLL);

                        if dx != 0.0 || dy != 0.0 {
                            held.is_scrolling = true;
                            out.push(RemoteInput::Scroll { dx, dy });
                        }
                    }

                    if is_over && (held.is_scrolling || !is_stale) {
                        held.is_scrolling = false;
                        out.push(RemoteInput::ScrollEnds);
                    }
                }

                QueuedKind::Button { button, is_down } => {
                    if is_down {
                        if age > discrete_max_age {
                            continue;
                        }

                        if !held.buttons.contains(&button) && held.buttons.len() < MOST_HELD_BUTTONS
                        {
                            held.buttons.push(button);
                            out.push(RemoteInput::Button {
                                code: button,
                                is_pressed: true,
                            });
                        }
                    } else if let Some(pos) = held.buttons.iter().position(|code| *code == button) {
                        held.buttons.remove(pos);
                        out.push(RemoteInput::Button {
                            code: button,
                            is_pressed: false,
                        });
                    }
                }

                QueuedKind::Key { code, is_down } => {
                    if is_down {
                        if age > discrete_max_age {
                            continue;
                        }

                        if !held.keys.contains(&code) && held.keys.len() < MOST_HELD_KEYS {
                            held.keys.push(code);
                            out.push(RemoteInput::Key {
                                code,
                                is_pressed: true,
                            });
                        }
                    } else if let Some(pos) = held.keys.iter().position(|held| *held == code) {
                        held.keys.remove(pos);
                        out.push(RemoteInput::Key {
                            code,
                            is_pressed: false,
                        });
                    }
                }

                QueuedKind::KeyTap { code, count } => {
                    if age > discrete_max_age {
                        continue;
                    }

                    if held.keys.contains(&code) {
                        continue;
                    }

                    for _ in 0..count {
                        out.push(RemoteInput::Key {
                            code,
                            is_pressed: true,
                        });
                        out.push(RemoteInput::Key {
                            code,
                            is_pressed: false,
                        });
                    }
                }

                QueuedKind::Typed { text } => {
                    self.text_bytes = self.text_bytes.saturating_sub(text.len());

                    if age > discrete_max_age {
                        continue;
                    }

                    encode_typed(&text, &mut out);
                }
            }
        }

        out
    }
}

#[derive(Default)]
struct HeldState {
    buttons: Vec<u32>,
    keys: Vec<u32>,
    is_scrolling: bool,
}

impl HeldState {
    fn is_empty(&self) -> bool {
        self.buttons.is_empty() && self.keys.is_empty() && !self.is_scrolling
    }

    fn clear(&mut self) {
        self.buttons.clear();
        self.keys.clear();
        self.is_scrolling = false;
    }
}

struct ActiveSteerer {
    device: DeviceKey,
    last_word_at: Instant,
}

struct SteerShared {
    allowed: HashSet<DeviceKey>,
    active: Option<ActiveSteerer>,
    queue: SteerQueue,
    held: HeldState,
    close_requested: bool,
    closing: u32,
    wake_pending: bool,
    wake_write: Option<fs::File>,
    worker_running: bool,
}

impl SteerShared {
    fn new() -> Self {
        Self {
            allowed: HashSet::new(),
            active: None,
            queue: SteerQueue::default(),
            held: HeldState::default(),
            close_requested: false,
            closing: 0,
            wake_pending: false,
            wake_write: None,
            worker_running: false,
        }
    }

    fn wake(&mut self) {
        if self.wake_pending {
            return;
        }

        if let Some(file) = self.wake_write.as_mut() {
            self.wake_pending = true;

            let _ = file.write_all(&[1]);
        }
    }
}

pub struct SteerHub {
    shared: Arc<Mutex<SteerShared>>,
    worker_thread: Mutex<Option<JoinHandle<()>>>,
    opener: RemoteOpener,
    on_ended_by_person: OnEndedByPerson,
    silence: Duration,
    handoff: Duration,
    motion_max_age: Duration,
    discrete_max_age: Duration,
}

impl SteerHub {
    pub fn new(
        opener: RemoteOpener,
        on_ended_by_person: OnEndedByPerson,
        silence: Duration,
        handoff: Duration,
        motion_max_age: Duration,
        discrete_max_age: Duration,
    ) -> Arc<Self> {
        Arc::new(Self {
            shared: Arc::new(Mutex::new(SteerShared::new())),
            worker_thread: Mutex::new(None),
            opener,
            on_ended_by_person,
            silence,
            handoff,
            motion_max_age,
            discrete_max_age,
        })
    }

    pub fn set_allowed(&self, device: DeviceKey, allowed: bool) {
        let should_stop = {
            let mut guard = self.shared.lock();

            if allowed {
                guard.allowed.insert(device);
                false
            } else {
                guard.allowed.remove(&device);
                guard
                    .active
                    .as_ref()
                    .is_some_and(|active| active.device == device)
            }
        };

        if should_stop {
            self.close_door_and_wait();
        }
    }

    pub fn device_away(&self, device: DeviceKey) {
        let should_stop = {
            let guard = self.shared.lock();

            guard
                .active
                .as_ref()
                .is_some_and(|active| active.device == device)
        };

        if should_stop {
            self.close_door_and_wait();
        }
    }

    pub fn forget_device(&self, device: DeviceKey) {
        self.set_allowed(device, false);
    }

    pub fn stop_all(&self) {
        {
            let mut guard = self.shared.lock();

            guard.allowed.clear();
        }

        self.close_door_and_wait();
    }

    pub fn hear(self: &Arc<Self>, device: DeviceKey, word: Word, at: Instant) {
        let is_keepalive = matches!(
            word,
            Word::PointerMove(vde_tether::words::PointerMove { right: 0, down: 0 })
        );
        let needs_spawn = {
            let mut guard = self.shared.lock();

            if guard.closing > 0 || guard.close_requested || !guard.allowed.contains(&device) {
                return;
            }

            let is_busy = !guard.held.is_empty() || !guard.queue.is_empty();

            if let Some(current) = &mut guard.active {
                if current.device != device {
                    if is_busy || at.saturating_duration_since(current.last_word_at) < self.handoff
                    {
                        return;
                    }

                    current.device = device;
                }

                current.last_word_at = at;
            } else if is_keepalive {
                return;
            } else {
                guard.active = Some(ActiveSteerer {
                    device,
                    last_word_at: at,
                });
            }

            let pushed = guard
                .queue
                .push(word, at, self.motion_max_age, self.discrete_max_age);

            if !pushed {
                if !guard.worker_running {
                    guard.active = None;
                }

                return;
            }

            if guard.worker_running {
                guard.wake();
                false
            } else {
                guard.worker_running = true;
                true
            }
        };

        if needs_spawn {
            self.spawn_worker();
        }
    }

    #[cfg(test)]
    pub fn has_nothing_held(&self) -> bool {
        let guard = self.shared.lock();

        guard.held.is_empty()
    }

    #[cfg(test)]
    pub fn is_door_open(&self) -> bool {
        let guard = self.shared.lock();

        guard.worker_running
    }

    fn spawn_worker(self: &Arc<Self>) {
        let mut thread_slot = self.worker_thread.lock();

        if let Some(previous) = thread_slot.take() {
            let _ = previous.join();
        }

        let should_open = {
            let guard = self.shared.lock();

            !guard.close_requested
                && guard.closing == 0
                && guard
                    .active
                    .as_ref()
                    .is_some_and(|active| guard.allowed.contains(&active.device))
        };

        if !should_open {
            cleanup_shared(&self.shared, None);
            return;
        }

        let Ok((wake_read, wake_write)) = pipe_with(PipeFlags::CLOEXEC) else {
            cleanup_shared(&self.shared, None);
            return;
        };

        let _ = set_nonblocking(wake_read.as_fd());
        let _ = set_nonblocking(wake_write.as_fd());

        {
            let mut guard = self.shared.lock();

            guard.wake_write = Some(fs::File::from(wake_write));
            guard.wake_pending = false;
        }

        let shared = Arc::clone(&self.shared);
        let opener = Arc::clone(&self.opener);
        let on_ended_by_person = Arc::clone(&self.on_ended_by_person);
        let silence = self.silence;
        let motion_max_age = self.motion_max_age;
        let discrete_max_age = self.discrete_max_age;

        match thread::Builder::new()
            .name("vde-phones-steer".to_owned())
            .spawn(move || {
                steer_loop(
                    shared,
                    wake_read,
                    opener,
                    on_ended_by_person,
                    silence,
                    motion_max_age,
                    discrete_max_age,
                );
            }) {
            Ok(handle) => *thread_slot = Some(handle),
            Err(_) => cleanup_shared(&self.shared, None),
        }
    }

    fn close_door_and_wait(&self) {
        {
            let mut guard = self.shared.lock();

            guard.closing += 1;
            guard.active = None;
            guard.queue.clear();
            guard.close_requested = true;
            guard.wake();
        }

        let handle = self.worker_thread.lock().take();

        if let Some(handle) = handle {
            let _ = handle.join();
        }

        let mut guard = self.shared.lock();

        guard.held.clear();
        guard.closing = guard.closing.saturating_sub(1);

        if guard.closing == 0 {
            guard.close_requested = false;
        }
    }
}

impl Drop for SteerHub {
    fn drop(&mut self) {
        self.stop_all();
    }
}

fn steer_loop(
    shared: Arc<Mutex<SteerShared>>,
    wake_read: OwnedFd,
    opener: RemoteOpener,
    on_ended_by_person: OnEndedByPerson,
    silence: Duration,
    motion_max_age: Duration,
    discrete_max_age: Duration,
) {
    let mut wake_file = fs::File::from(wake_read);
    let still_wanted = {
        let guard = shared.lock();

        !guard.close_requested
            && guard.closing == 0
            && guard
                .active
                .as_ref()
                .is_some_and(|active| guard.allowed.contains(&active.device))
    };

    if !still_wanted {
        cleanup_shared(&shared, None);
        return;
    }

    let Ok(mut remote) = opener(STEER_DEVICES) else {
        cleanup_shared(&shared, None);
        return;
    };

    let mut in_flight = false;
    let mut ended_by_person: Option<DeviceKey> = None;

    loop {
        let now = Instant::now();
        let (should_close, batch, wait_until) = {
            let mut guard = shared.lock();

            if guard.close_requested || guard.closing > 0 {
                (true, Vec::new(), None)
            } else if let Some(active) = &guard.active {
                let deadline = active.last_word_at + silence;

                if now >= deadline {
                    (true, Vec::new(), None)
                } else if !in_flight && !guard.queue.is_empty() {
                    let SteerShared { queue, held, .. } = &mut *guard;

                    let batch = queue.drain_batch(now, motion_max_age, discrete_max_age, held);

                    (false, batch, Some(deadline))
                } else {
                    (false, Vec::new(), Some(deadline))
                }
            } else {
                (true, Vec::new(), None)
            }
        };

        if should_close {
            let _ = remote.asks(&[RemoteInput::LetGo]);

            break;
        }

        if !batch.is_empty() {
            if remote.asks(&batch).is_err() {
                break;
            }

            in_flight = true;
            continue;
        }

        if remote.flush().is_err() {
            break;
        }

        let timeout = wait_until.map(|deadline| {
            let left = deadline.saturating_duration_since(Instant::now());

            Timespec {
                tv_sec: left.as_secs() as i64,
                tv_nsec: i64::from(left.subsec_nanos()),
            }
        });

        let (has_remote, has_wake) = {
            let mut fds = [
                PollFd::new(&remote, PollFlags::IN),
                PollFd::new(&wake_file, PollFlags::IN),
            ];

            if poll(&mut fds, timeout.as_ref()).is_err() {
                continue;
            }

            (!fds[0].revents().is_empty(), !fds[1].revents().is_empty())
        };

        if has_wake {
            let mut drain = [0_u8; 64];

            while wake_file.read(&mut drain).is_ok_and(|n| n > 0) {}

            shared.lock().wake_pending = false;
        }

        if has_remote {
            let Ok(events) = remote.hears() else {
                break;
            };

            for event in events {
                match event {
                    FromTheDesktop::CaughtUp => in_flight = false,

                    FromTheDesktop::Ended => {
                        let guard = shared.lock();

                        ended_by_person = guard.active.as_ref().map(|active| active.device);
                        break;
                    }

                    FromTheDesktop::Desk { .. } => {}
                }
            }

            if ended_by_person.is_some() {
                break;
            }
        }
    }

    drop(remote);
    cleanup_shared(&shared, ended_by_person);

    if let Some(device) = ended_by_person {
        on_ended_by_person(device);
    }
}

fn cleanup_shared(shared: &Arc<Mutex<SteerShared>>, revoke: Option<DeviceKey>) {
    let mut guard = shared.lock();

    if let Some(device) = revoke {
        guard.allowed.remove(&device);
    }

    guard.worker_running = false;
    guard.active = None;
    guard.queue.clear();
    guard.held.clear();
    guard.wake_write = None;
    guard.wake_pending = false;
}

fn encode_typed(text: &str, out: &mut Vec<RemoteInput>) {
    for letter in text.chars() {
        match letter {
            '\n' => {
                out.push(RemoteInput::Key {
                    code: KEY_ENTER,
                    is_pressed: true,
                });
                out.push(RemoteInput::Key {
                    code: KEY_ENTER,
                    is_pressed: false,
                });
            }

            '\t' => {
                out.push(RemoteInput::Key {
                    code: KEY_TAB,
                    is_pressed: true,
                });
                out.push(RemoteInput::Key {
                    code: KEY_TAB,
                    is_pressed: false,
                });
            }

            letter if !letter.is_control() => {
                let code = u32::from(letter);
                let keysym = if code < 0x80 {
                    code
                } else {
                    UNICODE_KEYSYM_BASE | code
                };

                out.push(RemoteInput::Symbol {
                    keysym,
                    is_pressed: true,
                });
                out.push(RemoteInput::Symbol {
                    keysym,
                    is_pressed: false,
                });
            }

            _ => {}
        }
    }
}

fn set_nonblocking(fd: rustix::fd::BorrowedFd<'_>) -> rustix::io::Result<()> {
    let flags = fcntl_getfl(fd)?;

    fcntl_setfl(fd, flags | OFlags::NONBLOCK)
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        time::{Duration, Instant},
    };

    use vde_phones_client::DeviceKey;
    use vde_tether::{
        Text,
        words::{KeyPress, PointerButton, PointerMove, Scroll, Typed, Word},
    };
    use vde_wayland::RemoteInput;

    use super::{
        FOR_NOW_DISCRETE_MAX_AGE, FOR_NOW_MOTION_MAX_AGE, HeldState, MAX_QUEUED_ENTRIES,
        MAX_QUEUED_TEXT_BYTES, STEER_HANDOFF, STEER_SILENCE, SteerHub, SteerQueue,
    };

    #[test]
    fn consecutive_moves_and_scrolls_coalesce_while_buttons_and_keys_keep_order() {
        let now = Instant::now();
        let motion = FOR_NOW_MOTION_MAX_AGE;
        let discrete = FOR_NOW_DISCRETE_MAX_AGE;
        let mut queue = SteerQueue::default();
        let mut held = HeldState::default();

        queue.push(
            Word::from(PointerMove {
                right: 256,
                down: 0,
            }),
            now,
            motion,
            discrete,
        );
        queue.push(
            Word::from(PointerMove {
                right: 512,
                down: -128,
            }),
            now,
            motion,
            discrete,
        );
        queue.push(
            Word::from(PointerButton {
                button: 0x110,
                is_down: true,
            }),
            now,
            motion,
            discrete,
        );
        queue.push(
            Word::from(PointerMove {
                right: 128,
                down: 256,
            }),
            now,
            motion,
            discrete,
        );
        queue.push(
            Word::from(PointerMove {
                right: 128,
                down: 256,
            }),
            now,
            motion,
            discrete,
        );
        queue.push(
            Word::from(PointerButton {
                button: 0x110,
                is_down: false,
            }),
            now,
            motion,
            discrete,
        );
        queue.push(
            Word::from(Scroll {
                right: 0,
                down: 256,
                is_over: false,
            }),
            now,
            motion,
            discrete,
        );
        queue.push(
            Word::from(Scroll {
                right: 128,
                down: 256,
                is_over: true,
            }),
            now,
            motion,
            discrete,
        );
        queue.push(
            Word::from(KeyPress {
                key: 30,
                is_down: true,
            }),
            now,
            motion,
            discrete,
        );
        queue.push(
            Word::from(KeyPress {
                key: 30,
                is_down: false,
            }),
            now,
            motion,
            discrete,
        );
        queue.push(
            Word::from(Typed {
                text: Text::new("a€\n").unwrap(),
            }),
            now,
            motion,
            discrete,
        );

        let batch = queue.drain_batch(now, motion, discrete, &mut held);

        assert_eq!(
            batch,
            vec![
                RemoteInput::MoveBy { dx: 3.0, dy: -0.5 },
                RemoteInput::Button {
                    code: 0x110,
                    is_pressed: true,
                },
                RemoteInput::MoveBy { dx: 1.0, dy: 2.0 },
                RemoteInput::Button {
                    code: 0x110,
                    is_pressed: false,
                },
                RemoteInput::Scroll { dx: 0.5, dy: 2.0 },
                RemoteInput::ScrollEnds,
                RemoteInput::Key {
                    code: 30,
                    is_pressed: true,
                },
                RemoteInput::Key {
                    code: 30,
                    is_pressed: false,
                },
                RemoteInput::Symbol {
                    keysym: 0x61,
                    is_pressed: true,
                },
                RemoteInput::Symbol {
                    keysym: 0x61,
                    is_pressed: false,
                },
                RemoteInput::Symbol {
                    keysym: 0x0100_20ac,
                    is_pressed: true,
                },
                RemoteInput::Symbol {
                    keysym: 0x0100_20ac,
                    is_pressed: false,
                },
                RemoteInput::Key {
                    code: 28,
                    is_pressed: true,
                },
                RemoteInput::Key {
                    code: 28,
                    is_pressed: false,
                },
            ]
        );
        assert!(held.is_empty());
    }

    #[test]
    fn stale_motion_drops_at_100ms_while_discrete_typing_survives_300ms_and_drops_past_1s() {
        let old = Instant::now();
        let at_300ms = old + Duration::from_millis(300);
        let at_1200ms = old + Duration::from_millis(1200);
        let motion = FOR_NOW_MOTION_MAX_AGE;
        let discrete = FOR_NOW_DISCRETE_MAX_AGE;
        let mut queue = SteerQueue::default();
        let mut held = HeldState::default();

        queue.push(
            Word::from(PointerMove {
                right: 512,
                down: 512,
            }),
            old,
            motion,
            discrete,
        );
        queue.push(
            Word::from(Typed {
                text: Text::new("ok").unwrap(),
            }),
            old,
            motion,
            discrete,
        );

        let after_300 = queue.drain_batch(at_300ms, motion, discrete, &mut held);

        assert_eq!(
            after_300,
            vec![
                RemoteInput::Symbol {
                    keysym: u32::from('o'),
                    is_pressed: true,
                },
                RemoteInput::Symbol {
                    keysym: u32::from('o'),
                    is_pressed: false,
                },
                RemoteInput::Symbol {
                    keysym: u32::from('k'),
                    is_pressed: true,
                },
                RemoteInput::Symbol {
                    keysym: u32::from('k'),
                    is_pressed: false,
                },
            ]
        );

        let mut held_late = HeldState {
            buttons: vec![0x110],
            keys: vec![42],
            is_scrolling: true,
        };

        queue.push(
            Word::from(PointerButton {
                button: 0x111,
                is_down: true,
            }),
            old,
            motion,
            discrete,
        );
        queue.push(
            Word::from(KeyPress {
                key: 30,
                is_down: true,
            }),
            old,
            motion,
            discrete,
        );
        queue.push(
            Word::from(KeyPress {
                key: 30,
                is_down: false,
            }),
            old,
            motion,
            discrete,
        );
        queue.push(
            Word::from(PointerButton {
                button: 0x110,
                is_down: false,
            }),
            old,
            motion,
            discrete,
        );
        queue.push(
            Word::from(KeyPress {
                key: 42,
                is_down: false,
            }),
            old,
            motion,
            discrete,
        );
        queue.push(
            Word::from(Scroll {
                right: 256,
                down: 256,
                is_over: true,
            }),
            old,
            motion,
            discrete,
        );

        let after_1200 = queue.drain_batch(at_1200ms, motion, discrete, &mut held_late);

        assert_eq!(
            after_1200,
            vec![
                RemoteInput::Button {
                    code: 0x110,
                    is_pressed: false,
                },
                RemoteInput::Key {
                    code: 42,
                    is_pressed: false,
                },
                RemoteInput::ScrollEnds,
            ]
        );
        assert!(held_late.is_empty());
    }

    #[test]
    fn one_hundred_twenty_eight_backspaces_and_replacement_coalesce_and_never_drop_for_moves() {
        let now = Instant::now();
        let motion = FOR_NOW_MOTION_MAX_AGE;
        let discrete = FOR_NOW_DISCRETE_MAX_AGE;
        let mut queue = SteerQueue::default();
        let mut held = HeldState::default();

        for _ in 0..128 {
            queue.push(
                Word::from(KeyPress {
                    key: 14,
                    is_down: true,
                }),
                now,
                motion,
                discrete,
            );
            queue.push(
                Word::from(KeyPress {
                    key: 14,
                    is_down: false,
                }),
                now,
                motion,
                discrete,
            );
        }

        queue.push(
            Word::from(Typed {
                text: Text::new("corrected").unwrap(),
            }),
            now,
            motion,
            discrete,
        );

        assert_eq!(queue.items.len(), 2);

        for _ in 0..1000 {
            queue.push(
                Word::from(PointerMove { right: 16, down: 0 }),
                now,
                motion,
                discrete,
            );
        }

        let batch = queue.drain_batch(now, motion, discrete, &mut held);
        let backspaces = batch
            .iter()
            .filter(|input| {
                matches!(
                    input,
                    RemoteInput::Key {
                        code: 14,
                        is_pressed: true,
                    }
                )
            })
            .count();
        let releases = batch
            .iter()
            .filter(|input| {
                matches!(
                    input,
                    RemoteInput::Key {
                        code: 14,
                        is_pressed: false,
                    }
                )
            })
            .count();
        let typed_symbols = batch
            .iter()
            .filter(|input| {
                matches!(
                    input,
                    RemoteInput::Symbol {
                        is_pressed: true,
                        ..
                    }
                )
            })
            .count();

        assert_eq!(backspaces, 128);
        assert_eq!(releases, 128);
        assert_eq!(typed_symbols, "corrected".len());
        assert!(held.is_empty());
    }

    #[test]
    fn a_flood_respects_entry_and_byte_bounds_and_never_drops_a_release() {
        let now = Instant::now();
        let motion = FOR_NOW_MOTION_MAX_AGE;
        let discrete = FOR_NOW_DISCRETE_MAX_AGE;
        let mut queue = SteerQueue::default();
        let mut held = HeldState {
            buttons: vec![0x110],
            keys: Vec::new(),
            is_scrolling: false,
        };
        let chunk = "a".repeat(200);

        for step in 0..700_u32 {
            queue.push(
                Word::from(PointerMove { right: 16, down: 0 }),
                now,
                motion,
                discrete,
            );
            queue.push(
                Word::from(Typed {
                    text: Text::new(chunk.clone()).unwrap(),
                }),
                now,
                motion,
                discrete,
            );

            assert!(queue.items.len() <= MAX_QUEUED_ENTRIES, "at step {step}");
            assert!(queue.text_bytes <= MAX_QUEUED_TEXT_BYTES, "at step {step}");
        }

        queue.push(
            Word::from(PointerButton {
                button: 0x110,
                is_down: false,
            }),
            now,
            motion,
            discrete,
        );

        assert!(queue.items.len() <= MAX_QUEUED_ENTRIES);

        let batch = queue.drain_batch(now, motion, discrete, &mut held);

        assert!(batch.contains(&RemoteInput::Button {
            code: 0x110,
            is_pressed: false,
        }));
        assert!(held.is_empty());
        assert_eq!(queue.text_bytes, 0);
    }

    #[test]
    fn worker_does_not_open_door_if_right_was_revoked_before_open() {
        let open_calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&open_calls);
        let hub = SteerHub::new(
            Arc::new(move |_| {
                counter.fetch_add(1, Ordering::SeqCst);
                panic!("opener must not be called after revocation")
            }),
            Arc::new(|_| {}),
            STEER_SILENCE,
            STEER_HANDOFF,
            FOR_NOW_MOTION_MAX_AGE,
            FOR_NOW_DISCRETE_MAX_AGE,
        );
        let device = DeviceKey([7; 32]);

        {
            let mut guard = hub.shared.lock();

            guard.worker_running = true;
            guard.active = Some(super::ActiveSteerer {
                device,
                last_word_at: Instant::now(),
            });
        }

        hub.spawn_worker();

        assert_eq!(open_calls.load(Ordering::SeqCst), 0);
        assert!(!hub.is_door_open());
    }
}
