use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_packing::Watching;
use vde_status::{AskedOfOngoing, Ongoing, TellsOngoing, Tidings};
use vde_toolkit::Post;
use vde_words::sized;
use vde_work::name_of;

use super::{PROGRAM_ID, WorkOutcome, WorkProgress};
use crate::{app::Message, words};

pub(super) static ONGOING_BUS: LazyLock<OngoingHub> = LazyLock::new(OngoingHub::default);

pub(super) struct ActiveJob {
    number: u64,
    stop: Arc<AtomicBool>,
    ongoing: Ongoing,
}

#[derive(Default)]
pub(super) struct OngoingHub {
    jobs: Mutex<Vec<ActiveJob>>,
}

pub(super) struct ProgressWatcher {
    number: u64,
    stop: Arc<AtomicBool>,
    expected: AtomicU64,
    done: AtomicU64,
    current: Mutex<String>,
    written: Mutex<Vec<(PathBuf, u64)>>,
    last_sent: Mutex<Instant>,
    post: Post<Message>,
    behind: Arc<AtomicBool>,
}

impl OngoingHub {
    pub(super) fn register(&self, number: u64, stop: Arc<AtomicBool>, title: String) {
        let mut jobs = self.jobs.lock();

        jobs.push(ActiveJob {
            number,
            stop,
            ongoing: Ongoing {
                number,
                program: PROGRAM_ID.to_owned(),
                what: title,
                can_be_stopped: true,
                ..Ongoing::default()
            },
        });
        self.publish(&jobs);
    }

    pub(super) fn update(&self, number: u64, share: Option<f32>, about: String) {
        let mut jobs = self.jobs.lock();

        if let Some(job) = jobs.iter_mut().find(|job| job.number == number) {
            job.ongoing.share = share;
            job.ongoing.about = about;
            self.publish(&jobs);
        }
    }

    pub(super) fn finish(&self, number: u64) {
        let mut jobs = self.jobs.lock();

        let before = jobs.len();

        jobs.retain(|job| job.number != number);

        if jobs.len() < before {
            self.publish(&jobs);
        }
    }

    pub(super) fn handle(&self, asked: AskedOfOngoing) {
        let jobs = self.jobs.lock();

        match asked {
            AskedOfOngoing::Stop(number) => {
                if let Some(job) = jobs.iter().find(|job| job.number == number) {
                    job.stop.store(true, Ordering::Relaxed);
                }
            }

            AskedOfOngoing::StopAll => {
                for job in jobs.iter() {
                    job.stop.store(true, Ordering::Relaxed);
                }
            }

            AskedOfOngoing::Show => {}
        }
    }

    pub(super) fn publish(&self, jobs: &[ActiveJob]) {
        static TELLS: LazyLock<TellsOngoing> =
            LazyLock::new(|| TellsOngoing::heeding(|asked| ONGOING_BUS.handle(asked)));

        if cfg!(test) {
            return;
        }

        TELLS.goes_on(jobs.iter().map(|job| job.ongoing.clone()).collect());
    }
}

impl ProgressWatcher {
    pub(super) fn new(
        number: u64,
        stop: Arc<AtomicBool>,
        post: Post<Message>,
        behind: Arc<AtomicBool>,
    ) -> Self {
        let now = Instant::now();

        Self {
            number,
            stop,
            expected: AtomicU64::new(0),
            done: AtomicU64::new(0),
            current: Mutex::new(String::new()),
            written: Mutex::default(),
            last_sent: Mutex::new(now - Duration::from_secs(1)),
            post,
            behind,
        }
    }

    pub(super) fn notify(&self, force: bool) {
        let mut last = self.last_sent.lock();

        if !force && last.elapsed() < Duration::from_millis(80) {
            return;
        }

        *last = Instant::now();
        drop(last);

        let done = self.done.load(Ordering::Relaxed);
        let whole = self.expected.load(Ordering::Relaxed);
        let current = self.current.lock().clone();

        let share = (whole > 0).then(|| (done as f64 / whole as f64).clamp(0.0, 1.0) as f32);
        let about = if whole > 0 {
            words::progress_of(sized(done), sized(whole))
        } else {
            String::new()
        };

        ONGOING_BUS.update(self.number, share, about);

        if self.behind.load(Ordering::Relaxed) {
            self.written.lock().clear();
        } else {
            self.post.send(Message::WorkProgress(
                self.number,
                WorkProgress {
                    done,
                    whole,
                    current,
                    heard: Instant::now(),
                    written: std::mem::take(&mut *self.written.lock()),
                },
            ));
        }
    }
}

impl Watching for ProgressWatcher {
    fn expect(&self, bytes: u64) {
        self.expected.store(bytes, Ordering::Relaxed);
        self.notify(true);
    }

    fn advance(&self, bytes: u64) {
        self.done.fetch_add(bytes, Ordering::Relaxed);
        self.notify(false);
    }

    fn at(&self, name: &OsStr) {
        *self.current.lock() = name.to_string_lossy().into_owned();
        self.notify(false);
    }

    fn wrote(&self, place: &Path, bytes: u64) {
        let mut written = self.written.lock();

        match written.last_mut() {
            Some((last, sum)) if last == place => *sum += bytes,
            _ => written.push((place.to_path_buf(), bytes)),
        }
    }

    fn is_stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

pub(super) fn notify_behind(outcome: &WorkOutcome, archive: &Path) {
    if cfg!(test) {
        return;
    }

    let told = |title: String, body: String| Tidings {
        program: words::app_name().to_owned(),
        icon: PROGRAM_ID.to_owned(),
        title,
        body,
        ..Tidings::default()
    };
    let about_the_archive = |title: &str| told(title.to_owned(), name_of(archive));

    let tidings = match outcome {
        WorkOutcome::Unpacked { into, files, .. } => told(
            words::unpacked_to(name_of(into)),
            words::unpacked_summary(*files, name_of(archive)),
        ),

        WorkOutcome::Packed {
            archive,
            into,
            size,
            ..
        } => told(
            words::packed_title().to_owned(),
            words::packed_summary(name_of(into), name_of(archive), sized(*size)),
        ),

        WorkOutcome::Tested { files } => told(
            words::tested_title().to_owned(),
            words::tested_about(*files),
        ),

        WorkOutcome::Edited { summary, .. } => about_the_archive(summary),
        WorkOutcome::Stopped => return,
        WorkOutcome::WrongPassword => about_the_archive(words::password_wrong()),
        WorkOutcome::NeedsPassword => about_the_archive(words::locked_title()),
        WorkOutcome::NoRoom { .. } => about_the_archive(words::no_room_title()),
        WorkOutcome::Damaged => about_the_archive(words::damaged_title()),
        WorkOutcome::UnsafeNames => about_the_archive(words::unsafe_title()),
        WorkOutcome::NameTaken(name) => about_the_archive(&words::status_name_taken(name.clone())),
        WorkOutcome::Failed(failure) => told(
            name_of(archive),
            vde_words::as_a_sentence(failure.to_string()),
        ),
    };

    if let Err(error) = tidings.left(PROGRAM_ID, 0) {
        eprintln!("{PROGRAM_ID}: nobody was told: {error}");
    }
}
