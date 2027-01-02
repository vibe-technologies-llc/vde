#[cfg(unix)]
mod confined;
#[cfg(unix)]
mod server;
#[cfg(all(test, unix))]
mod tests;
pub(crate) mod wire;

use std::path::{Path, PathBuf};

#[cfg(unix)]
pub use self::{
    confined::Strategy,
    server::{ProtocolError, SftpServer, serve},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowseRoot {
    pub name: String,
    pub path: PathBuf,
    pub hide: Vec<PathBuf>,
}

pub trait BrowseProvider: Send + Sync + 'static {
    fn roots(&self) -> Vec<BrowseRoot>;

    fn changed(&self, _path: &Path) {}
}

impl BrowseRoot {
    pub fn new(name: impl Into<String>, path: impl Into<PathBuf>) -> Self {
        Self {
            name: name.into(),
            path: path.into(),
            hide: Vec::new(),
        }
    }

    #[must_use]
    pub fn hiding(mut self, hidden: impl IntoIterator<Item = impl Into<PathBuf>>) -> Self {
        self.hide = hidden.into_iter().map(Into::into).collect();
        self
    }
}
