use std::{collections::BTreeMap, sync::Arc};

use parking_lot::RwLock;

use crate::{
    error::{Error, Result},
    store::{ObjectInfo, ObjectPath, Store},
};

#[derive(Clone, Default)]
pub struct MemoryStore(Arc<RwLock<BTreeMap<ObjectPath, Vec<u8>>>>);

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn objects(&self) -> BTreeMap<ObjectPath, Vec<u8>> {
        self.0.read().clone()
    }

    pub fn replace(&self, path: &ObjectPath, bytes: Vec<u8>) {
        self.0.write().insert(path.clone(), bytes);
    }

    pub fn copy(&self) -> Self {
        Self(Arc::new(RwLock::new(self.objects())))
    }
}

impl Store for MemoryStore {
    fn put(&self, path: &ObjectPath, data: &[u8]) -> Result<()> {
        let mut held = self.0.write();

        if held.contains_key(path) {
            return Err(Error::ObjectExists {
                path: path.to_string(),
            });
        }

        held.insert(path.clone(), data.to_vec());
        Ok(())
    }

    fn get_range(&self, path: &ObjectPath, offset: u64, len: usize) -> Result<Vec<u8>> {
        let held = self.0.read();
        let bytes = held.get(path).ok_or_else(|| Error::ObjectNotFound {
            path: path.to_string(),
        })?;
        let start = usize::try_from(offset)
            .unwrap_or(usize::MAX)
            .min(bytes.len());

        let end = start.saturating_add(len).min(bytes.len());

        Ok(bytes[start..end].to_vec())
    }

    fn list(&self, prefix: &str) -> Result<Vec<ObjectInfo>> {
        Ok(self
            .0
            .read()
            .iter()
            .filter(|(path, _)| path.as_str().starts_with(prefix))
            .map(|(path, bytes)| ObjectInfo {
                path: path.clone(),
                size: bytes.len() as u64,
            })
            .collect())
    }

    fn delete(&self, path: &ObjectPath) -> Result<()> {
        self.0.write().remove(path);
        Ok(())
    }
}
