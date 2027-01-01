use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread::JoinHandle,
};

use parking_lot::Mutex;
use smol::channel::{Receiver, Sender};

use crate::{
    CannotStart, ClashAnswer, Details, DownloadLimits, Id, Inquiry, Leftover, Limits, Order,
    Priority, Setup, SignIn, Snapshot, Source,
};

pub(crate) enum Command {
    Add(Id, Box<Order>),
    Inspect(Inquiry, Box<Source>, Option<SignIn>),
    Forget(Inquiry),
    Pause(Vec<Id>),
    Resume(Vec<Id>),
    PauseAll,
    ResumeAll,
    Remove(Vec<Id>, Leftover),
    MoveBefore(Vec<Id>, Option<Id>),
    SignIn(Id, SignIn),
    AnswerClash(Id, ClashAnswer),
    AllowWithoutEncryption(Id),
    ChooseFiles(Id, Vec<Priority>),
    Limit(Id, DownloadLimits),
    SetLimits(Box<Limits>),
    Stop,
}

pub(crate) struct Shared {
    last_id: AtomicU64,
    limits: Mutex<Limits>,
    snapshot: Mutex<Arc<Snapshot>>,
    commands: Sender<Command>,
}

impl Shared {
    pub(crate) fn next_id(&self) -> Id {
        Id(self.last_id.fetch_add(1, Ordering::Relaxed) + 1)
    }

    pub(crate) fn command(&self, command: Command) {
        let _ = self.commands.try_send(command);
    }

    pub(crate) fn set_limits(&self, limits: Limits) {
        *self.limits.lock() = limits;
    }

    pub(crate) fn limits(&self) -> Limits {
        self.limits.lock().clone()
    }

    pub(crate) fn snapshot(&self) -> Arc<Snapshot> {
        self.snapshot.lock().clone()
    }

    pub(crate) fn details(&self, _id: Id) -> Option<Details> {
        None
    }
}

pub(crate) fn start(setup: Setup) -> Result<(Arc<Shared>, JoinHandle<()>), CannotStart> {
    let (commands, heard) = smol::channel::unbounded();
    let shared = Arc::new(Shared {
        last_id: AtomicU64::new(0),
        limits: Mutex::new(setup.limits.clone()),
        snapshot: Mutex::default(),
        commands,
    });
    let thread = std::thread::Builder::new()
        .name("fetching".to_owned())
        .spawn(move || smol::block_on(listen(heard)))
        .map_err(CannotStart::Thread)?;

    Ok((shared, thread))
}

async fn listen(heard: Receiver<Command>) {
    while let Ok(command) = heard.recv().await {
        if matches!(command, Command::Stop) {
            break;
        }
    }
}
