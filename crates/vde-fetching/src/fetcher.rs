use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread::JoinHandle,
    time::Duration,
};

use parking_lot::Mutex;
use thiserror::Error;

use crate::{
    Address, CannotStart, ClashAnswer, Details, DownloadLimits, Id, Inquiry, Leftover, Limits,
    Order, Pace, Priority, Setup, SignIn, Snapshot, Source,
    engine::{self, Command, Shared},
};

#[derive(Clone)]
pub struct Fetcher {
    inner: Arc<Inner>,
}

struct Inner {
    shared: Arc<Shared>,
    last_inquiry: AtomicU64,
    thread: Mutex<Option<JoinHandle<()>>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum Refused {
    #[error("the folder has to be a whole path")]
    FolderNotWhole,
    #[error("{name:?} cannot be the name of a file")]
    Name { name: String },
}

impl Fetcher {
    pub fn start(setup: Setup) -> Result<Self, CannotStart> {
        let (shared, thread) = engine::start(setup)?;

        Ok(Self {
            inner: Arc::new(Inner {
                shared,
                last_inquiry: AtomicU64::new(0),
                thread: Mutex::new(Some(thread)),
            }),
        })
    }

    pub fn add(&self, order: Order) -> Result<Id, Refused> {
        if !order.folder.is_absolute() {
            return Err(Refused::FolderNotWhole);
        }

        if let Some(name) = &order.name
            && crate::names::safe_name(name).as_ref() != Some(name)
        {
            return Err(Refused::Name { name: name.clone() });
        }

        let id = self.inner.shared.next_id();

        self.tell(Command::Add(id, Box::new(order)));

        Ok(id)
    }

    pub fn inspect(&self, source: Source, sign_in: Option<SignIn>) -> Inquiry {
        let inquiry = Inquiry(self.inner.last_inquiry.fetch_add(1, Ordering::Relaxed) + 1);

        self.tell(Command::Inspect(inquiry, Box::new(source), sign_in));

        inquiry
    }

    pub fn forget(&self, inquiry: Inquiry) {
        self.tell(Command::Forget(inquiry));
    }

    pub fn pause(&self, ids: &[Id]) {
        self.tell(Command::Pause(ids.to_vec()));
    }

    pub fn resume(&self, ids: &[Id]) {
        self.tell(Command::Resume(ids.to_vec()));
    }

    pub fn retry(&self, ids: &[Id]) {
        self.resume(ids);
    }

    pub fn pause_all(&self) {
        self.tell(Command::PauseAll);
    }

    pub fn resume_all(&self) {
        self.tell(Command::ResumeAll);
    }

    pub fn remove(&self, ids: &[Id], leftover: Leftover) {
        self.tell(Command::Remove(ids.to_vec(), leftover));
    }

    pub fn move_before(&self, ids: &[Id], before: Option<Id>) {
        self.tell(Command::MoveBefore(ids.to_vec(), before));
    }

    pub fn move_to_top(&self, ids: &[Id]) {
        let first = self
            .snapshot()
            .downloads
            .iter()
            .map(|download| download.id)
            .find(|id| !ids.contains(id));

        self.move_before(ids, first);
    }

    pub fn sign_in(&self, id: Id, sign_in: SignIn) {
        self.tell(Command::SignIn(id, sign_in));
    }

    pub fn lead_to(&self, id: Id, address: Address) {
        self.tell(Command::LeadTo(id, Box::new(address)));
    }

    pub fn answer_clash(&self, id: Id, answer: ClashAnswer) -> Result<(), Refused> {
        if let ClashAnswer::Rename(name) = &answer
            && crate::names::safe_name(name).as_ref() != Some(name)
        {
            return Err(Refused::Name { name: name.clone() });
        }

        self.tell(Command::AnswerClash(id, answer));

        Ok(())
    }

    pub fn allow_without_encryption(&self, id: Id) {
        self.tell(Command::AllowWithoutEncryption(id));
    }

    pub fn choose_files(&self, id: Id, priorities: Vec<Priority>) {
        self.tell(Command::ChooseFiles(id, priorities));
    }

    pub fn limit(&self, id: Id, limits: DownloadLimits) {
        self.tell(Command::Limit(id, limits));
    }

    pub fn set_limits(&self, limits: Limits) {
        self.inner.shared.set_limits(limits.clone());
        self.tell(Command::SetLimits(Box::new(limits)));
    }

    pub fn limits(&self) -> Limits {
        self.inner.shared.limits()
    }

    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.inner.shared.snapshot()
    }

    pub fn details(&self, id: Id) -> Option<Details> {
        self.inner.shared.details(id)
    }

    pub fn paces(&self, long: Duration, count: usize) -> Vec<Pace> {
        self.inner.shared.paces(long, count)
    }

    pub fn stop(self) {
        self.inner.stop();
    }

    fn tell(&self, command: Command) {
        self.inner.shared.command(command);
    }
}

impl Inner {
    fn stop(&self) {
        if let Some(thread) = self.thread.lock().take() {
            self.shared.command(Command::Stop);

            if thread.join().is_err() {
                tracing::error!("the thread that downloads had stopped by itself");
            }
        }
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.stop();
    }
}
