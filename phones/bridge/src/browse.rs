use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::errors::HookError;

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct BrowseRoot {
    pub name: String,
    pub path: String,
    pub hide: Vec<String>,
}

#[uniffi::export(with_foreign)]
pub trait BrowseHost: Send + Sync {
    fn roots(&self) -> Result<Vec<BrowseRoot>, HookError>;

    fn changed(&self, path: String) -> Result<(), HookError>;
}

pub(crate) struct HostedBrowse(pub(crate) Arc<dyn BrowseHost>);

impl vde_tether::BrowseProvider for HostedBrowse {
    fn roots(&self) -> Vec<vde_tether::BrowseRoot> {
        self.0
            .roots()
            .unwrap_or_default()
            .into_iter()
            .map(|root| {
                vde_tether::BrowseRoot::new(root.name, PathBuf::from(root.path))
                    .hiding(root.hide.into_iter().map(PathBuf::from))
            })
            .collect()
    }

    fn changed(&self, path: &Path) {
        let _ = self.0.changed(path.to_string_lossy().into_owned());
    }
}
