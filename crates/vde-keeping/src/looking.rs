use std::{
    os::unix::ffi::OsStrExt,
    path::{Component, Path},
};

use crate::{
    error::{Error, Result},
    keys::PieceKind,
    listing::{Node, Sort, Span, Time, found},
    pieces::Pieces,
    store::Store,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeKindInfo {
    File { size: u64 },
    Directory,
    Symlink { target: Vec<u8> },
    Fifo,
    CharDevice { major: u32, minor: u32 },
    BlockDevice { major: u32, minor: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeInfo {
    pub name: Vec<u8>,
    pub kind: NodeKindInfo,
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
    pub mtime_sec: i64,
    pub mtime_nsec: u32,
    pub atime_sec: i64,
    pub atime_nsec: u32,
    pub ctime_sec: i64,
    pub ctime_nsec: u32,
    pub changed_while_reading: bool,
}

impl From<&Node> for NodeInfo {
    fn from(node: &Node) -> Self {
        let Time {
            sec: mtime_sec,
            nsec: mtime_nsec,
        } = node.mtime;
        let Time {
            sec: atime_sec,
            nsec: atime_nsec,
        } = node.atime;
        let Time {
            sec: ctime_sec,
            nsec: ctime_nsec,
        } = node.ctime;

        Self {
            name: node.name.clone(),
            kind: match &node.sort {
                Sort::File { size, .. } => NodeKindInfo::File { size: *size },
                Sort::Folder { .. } => NodeKindInfo::Directory,
                Sort::Symlink { target } => NodeKindInfo::Symlink {
                    target: target.clone(),
                },
                Sort::Fifo => NodeKindInfo::Fifo,
                &Sort::CharDevice { major, minor } => NodeKindInfo::CharDevice { major, minor },
                &Sort::BlockDevice { major, minor } => NodeKindInfo::BlockDevice { major, minor },
            },
            mode: node.mode,
            uid: node.uid,
            gid: node.gid,
            mtime_sec,
            mtime_nsec,
            atime_sec,
            atime_nsec,
            ctime_sec,
            ctime_nsec,
            changed_while_reading: node.has_changed_while_read(),
        }
    }
}

pub fn node_at<S: Store + ?Sized>(pieces: &Pieces<'_, S>, top: &Node, path: &Path) -> Result<Node> {
    let mut node = top.clone();

    for part in path.components() {
        let name = match part {
            Component::Normal(name) => name.as_bytes(),
            Component::CurDir => continue,
            _ => return Err(Error::PathEscape),
        };
        let Sort::Folder { listing } = &node.sort else {
            return Err(Error::NotADirectory {
                path: path.to_path_buf(),
            });
        };

        node = found(&pieces.listing(listing)?, name)
            .cloned()
            .ok_or_else(|| Error::EntryNotFound {
                path: path.to_path_buf(),
            })?;
    }

    Ok(node)
}

pub fn nodes_in<S: Store + ?Sized>(
    pieces: &Pieces<'_, S>,
    top: &Node,
    path: &Path,
) -> Result<Vec<Node>> {
    match node_at(pieces, top, path)?.sort {
        Sort::Folder { listing } => pieces.listing(&listing),
        _ => Err(Error::NotADirectory {
            path: path.to_path_buf(),
        }),
    }
}

pub fn range_of<S: Store + ?Sized>(
    pieces: &Pieces<'_, S>,
    node: &Node,
    path: &Path,
    offset: u64,
    len: usize,
) -> Result<Vec<u8>> {
    let Sort::File { size, spans, .. } = &node.sort else {
        return Err(Error::NotAFile {
            path: path.to_path_buf(),
        });
    };

    let end = offset.saturating_add(len as u64).min(*size);
    let mut bytes = Vec::new();
    let mut at = 0;

    for span in spans {
        let (begun, over) = (at, at + span.len());

        at = over;

        if over <= offset || begun >= end {
            continue;
        }

        let from = (offset.max(begun) - begun) as usize;
        let to = (end.min(over) - begun) as usize;

        match span {
            Span::Hole { .. } => bytes.resize(bytes.len() + (to - from), 0),

            Span::Piece(piece) => {
                bytes.extend_from_slice(&pieces.piece(PieceKind::Data, *piece)?[from..to]);
            }
        }
    }

    Ok(bytes)
}
