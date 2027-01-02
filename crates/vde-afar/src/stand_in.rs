use std::path::{Path, PathBuf};

use vde_sftp::Sftp;
pub use vde_sftp::stand_in::{Folder, Says, Server, made_up};
use vde_shares::Unreached;

use crate::{
    link::{Dials, Link},
    tree::Tree,
};

pub struct Never;

impl Dials for Never {
    fn dials(&self) -> Result<Sftp, crate::link::DialFailure> {
        Err(crate::link::DialFailure::GiveUp(Unreached::NotReached {
            host: "box".to_owned(),
        }))
    }
}

pub fn tree_of(sftp: Sftp, root: &Path) -> Tree {
    Tree::new(
        Link::new(sftp, Never),
        root.to_path_buf(),
        PathBuf::from("/run/mounted"),
    )
}
