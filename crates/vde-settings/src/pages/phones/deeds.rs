use std::{
    env, io,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use vde_phones_client::{
    Client, DeviceKey, Error as ClientError, Powers, Refusal, Reply, Request, State, TransferId,
    Watching,
};
use vde_work::{Asked, Choosing, Wanted};

use crate::words;

type ReadState = dyn Fn() -> Result<State, ClientError> + Send + Sync;
type WatchState = dyn Fn(Box<dyn Fn(State) + Send + 'static>) -> Option<Watching> + Send + Sync;
type AskService = dyn Fn(Request) -> Result<Reply, ClientError> + Send + Sync;
type PickFiles = dyn Fn(Option<String>) -> io::Result<Vec<PathBuf>> + Send + Sync;

#[derive(Clone)]
pub struct Door {
    read: Arc<ReadState>,
    watch: Arc<WatchState>,
    ask: Arc<AskService>,
    pick_files: Arc<PickFiles>,
    order: Arc<AtomicU64>,
}

#[derive(Clone, Debug)]
pub struct Seen {
    pub number: u64,
    pub state: Result<State, Trouble>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    NotRunning,
    Refused(Refusal),
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Deed {
    ShowCode,
    EndCode,
    Forget(DeviceKey),
    SetPowers {
        device: DeviceKey,
        may: Powers,
        sends_clipboard: bool,
    },
    Rename {
        device: DeviceKey,
        name: String,
    },
    Ring(DeviceKey),
    SendFiles {
        device: DeviceKey,
        paths: Vec<PathBuf>,
    },
    Accept(TransferId),
    Refuse(TransferId),
    Stop(TransferId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Concern {
    Code,
    Removing(DeviceKey),
    Powers(DeviceKey),
    Naming(DeviceKey),
    Ringing(DeviceKey),
    Sending(DeviceKey),
    Transfer(TransferId),
}

impl Door {
    pub fn of_this_computer() -> Self {
        let client = Client::here();
        let read_client = client.clone();
        let watch_client = client.clone();
        let ask_client = client;

        Self::through(
            move || read_client.state(),
            move |on_state| watch_client.watch(on_state).ok(),
            move |request| ask_client.ask(&request),
            |parent| {
                let choosing = Choosing {
                    title: words::phones_choose_files().to_owned(),
                    accept: Some(words::phones_send_file().to_owned()),
                    wanted: Wanted::Files { several: true },
                    folder: env::home_dir(),
                    parent,
                    ..Choosing::default()
                };

                Ok(choosing
                    .put(&Asked::default())?
                    .map(|chosen| chosen.paths)
                    .unwrap_or_default())
            },
        )
    }

    pub fn through(
        read: impl Fn() -> Result<State, ClientError> + Send + Sync + 'static,
        watch: impl Fn(Box<dyn Fn(State) + Send + 'static>) -> Option<Watching> + Send + Sync + 'static,
        ask: impl Fn(Request) -> Result<Reply, ClientError> + Send + Sync + 'static,
        pick_files: impl Fn(Option<String>) -> io::Result<Vec<PathBuf>> + Send + Sync + 'static,
    ) -> Self {
        Self {
            read: Arc::new(read),
            watch: Arc::new(watch),
            ask: Arc::new(ask),
            pick_files: Arc::new(pick_files),
            order: Arc::default(),
        }
    }

    pub fn next_number(&self) -> u64 {
        self.order.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub fn sees(&self) -> Seen {
        let number = self.next_number();
        let state = (self.read)().map_err(Trouble::from);

        Seen { number, state }
    }

    pub fn watch(&self, on_state: impl Fn(State) + Send + 'static) -> Option<Watching> {
        (self.watch)(Box::new(on_state))
    }

    pub fn pick_files(&self, parent: Option<String>) -> io::Result<Vec<PathBuf>> {
        (self.pick_files)(parent)
    }

    pub fn does(&self, deed: &Deed) -> Result<(), Trouble> {
        let request = match deed {
            Deed::ShowCode => Request::ShowCode,
            Deed::EndCode => Request::EndCode,
            Deed::Forget(device) => Request::Forget { device: *device },

            Deed::SetPowers {
                device,
                may,
                sends_clipboard,
            } => Request::SetPowers {
                device: *device,
                may: *may,
                sends_clipboard: *sends_clipboard,
            },

            Deed::Rename { device, name } => Request::Rename {
                device: *device,
                name: name.clone(),
            },

            Deed::Ring(device) => Request::Ring { device: *device },

            Deed::SendFiles { device, paths } => Request::SendFiles {
                device: *device,
                paths: paths.clone(),
            },

            Deed::Accept(transfer) => Request::Accept {
                transfer: *transfer,
            },

            Deed::Refuse(transfer) => Request::Refuse {
                transfer: *transfer,
            },

            Deed::Stop(transfer) => Request::Stop {
                transfer: *transfer,
            },
        };

        (self.ask)(request).map(drop).map_err(Trouble::from)
    }
}

impl From<ClientError> for Trouble {
    fn from(error: ClientError) -> Self {
        match error {
            ClientError::NobodyHome { .. } => Self::NotRunning,
            ClientError::Refused(refusal) => Self::Refused(refusal),
            _ => Self::Failed,
        }
    }
}

impl Deed {
    pub const fn concern(&self) -> Concern {
        match self {
            Self::ShowCode | Self::EndCode => Concern::Code,
            Self::Forget(device) => Concern::Removing(*device),
            Self::SetPowers { device, .. } => Concern::Powers(*device),
            Self::Rename { device, .. } => Concern::Naming(*device),
            Self::Ring(device) => Concern::Ringing(*device),
            Self::SendFiles { device, .. } => Concern::Sending(*device),

            Self::Accept(transfer) | Self::Refuse(transfer) | Self::Stop(transfer) => {
                Concern::Transfer(*transfer)
            }
        }
    }
}
