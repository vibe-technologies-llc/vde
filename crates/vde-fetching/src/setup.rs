use std::{fmt, path::PathBuf, sync::Arc};

use thiserror::Error;

use crate::{Event, Limits};

pub(crate) type Tell = Arc<dyn Fn(Event) + Send + Sync>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Proxies {
    #[default]
    FromEnvironment,
    None,
    These {
        http: Option<String>,
        https: Option<String>,
        except: Vec<String>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Trust {
    #[default]
    System,
    These(Vec<Vec<u8>>),
}

#[derive(Clone)]
pub struct Setup {
    pub state_folder: PathBuf,
    pub limits: Limits,
    pub proxies: Proxies,
    pub trust: Trust,
    pub attempts: u32,
    pub share_with_strangers: bool,
    pub find_local_peers: bool,
    pub meeting_points: Vec<String>,
    pub port: Option<u16>,
    #[doc(hidden)]
    pub local_peers_loopback: Option<u16>,
    #[doc(hidden)]
    pub disable_ipv6: bool,
    #[doc(hidden)]
    pub disable_tcp_peers: bool,
    #[doc(hidden)]
    pub disable_utp: bool,
    #[doc(hidden)]
    pub disable_peer_encryption: bool,
    #[doc(hidden)]
    pub sftp_ssh: Option<vde_sftp::Ssh>,
    #[doc(hidden)]
    pub sftp_dial: Option<crate::sftp::SftpDial>,
    pub tell: Tell,
}

#[derive(Debug, Error)]
pub enum CannotStart {
    #[error("the folder {folder} for the list cannot be used: {why}")]
    StateFolder {
        folder: PathBuf,
        #[source]
        why: std::io::Error,
    },
    #[error("another program uses the list in {folder}")]
    InUse { folder: PathBuf },
    #[error("no thread could be started: {0}")]
    Thread(#[source] std::io::Error),
}

impl Setup {
    pub fn new(
        state_folder: impl Into<PathBuf>,
        tell: impl Fn(Event) + Send + Sync + 'static,
    ) -> Self {
        Self {
            state_folder: state_folder.into(),
            limits: Limits::default(),
            proxies: Proxies::default(),
            trust: Trust::default(),
            attempts: 8,
            share_with_strangers: true,
            find_local_peers: true,
            meeting_points: [
                "router.bittorrent.com:6881",
                "dht.transmissionbt.com:6881",
                "router.utorrent.com:6881",
            ]
            .map(str::to_owned)
            .to_vec(),
            port: None,
            local_peers_loopback: None,
            disable_ipv6: false,
            disable_tcp_peers: false,
            disable_utp: false,
            disable_peer_encryption: false,
            sftp_ssh: None,
            sftp_dial: None,
            tell: Arc::new(tell),
        }
    }
}

impl fmt::Debug for Setup {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Setup")
            .field("state_folder", &self.state_folder)
            .field("limits", &self.limits)
            .field("proxies", &self.proxies)
            .field("attempts", &self.attempts)
            .finish_non_exhaustive()
    }
}
