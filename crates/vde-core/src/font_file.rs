use std::{path::Path, sync::Arc};

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct FontFile {
    pub path: Arc<Path>,
    pub index: u32,
    pub size: u64,
    pub modified_sec: i64,
}
