use std::{
    fs::File,
    os::unix::fs::{FileExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::Arc,
};

use rustix::fs::OFlags;
use vde_packing::Level;

use crate::{
    check::{CheckReport, DamagedPiece, StructureIssue},
    error::Result,
    ids::{PackId, PieceId, SlotId, SnapshotId},
    keys::{Keys, PieceKind},
    pack::PieceRef,
    packer::Packer,
    sealed::encoded_config,
    store::{ObjectPath, Store},
    thinning::{PruneOptions, retires},
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RepairReport {
    pub repaired_pieces: Vec<PieceId>,
    pub unrepairable_pieces: Vec<DamagedPiece>,
    pub replaced_packs: Vec<PackId>,
    pub removed_key_slots: Vec<SlotId>,
}

pub fn repair<S: Store + ?Sized>(
    store: &S,
    keys: &Keys,
    checked: &CheckReport,
    originals: &[(SnapshotId, PathBuf)],
) -> Result<RepairReport> {
    let packer = Packer::new(store, keys, Level::Normal, Arc::default(), None)?;
    let mut report = RepairReport::default();

    for damaged in &checked.damaged_pieces {
        if let Some(plain) = found_again(keys, damaged, originals) {
            let piece = PieceRef {
                id: damaged.piece_id,
                len: damaged.len,
            };

            packer.carries(damaged.kind, piece, &plain)?;
            report.repaired_pieces.push(damaged.piece_id);
        } else {
            report.unrepairable_pieces.push(damaged.clone());
        }
    }

    packer.finishes()?;

    let mut indexes = Vec::new();

    for issue in &checked.structure_issues {
        match *issue {
            StructureIssue::UnreadableConfig => {
                store.delete(&ObjectPath::config())?;
                store.put(&ObjectPath::config(), &encoded_config(keys.store_id()))?;
            }

            StructureIssue::UnreadableClaim { claim_id } => {
                store.delete(&ObjectPath::claim(claim_id))?;
            }

            StructureIssue::UnreadableRetirement { retire_id } => {
                store.delete(&ObjectPath::retirement(retire_id))?;
            }

            StructureIssue::UnreadableIndex { index_id } => indexes.push(index_id),

            StructureIssue::UnreadablePack { pack_id }
            | StructureIssue::DamagedPack { pack_id } => report.replaced_packs.push(pack_id),

            StructureIssue::UnreadableSnapshot { .. }
            | StructureIssue::UnreadableKeySlot { .. } => {}
        }
    }

    if !(report.replaced_packs.is_empty() && indexes.is_empty()) {
        retires(
            store,
            keys,
            &PruneOptions::default(),
            report.replaced_packs.clone(),
            indexes,
        )?;
    }

    Ok(report)
}

fn found_again(
    keys: &Keys,
    damaged: &DamagedPiece,
    originals: &[(SnapshotId, PathBuf)],
) -> Option<Vec<u8>> {
    if damaged.kind == PieceKind::Listing {
        return None;
    }

    damaged
        .affected_files
        .iter()
        .flat_map(|file| {
            originals
                .iter()
                .filter(|(snapshot, _)| *snapshot == file.snapshot_id)
                .map(move |(_, root)| (root.join(&file.path), file.file_offset))
        })
        .filter_map(|(path, offset)| part_of(&path, offset, damaged.len as usize))
        .find(|plain| keys.piece_id(PieceKind::Data, plain) == damaged.piece_id)
}

fn part_of(path: &Path, offset: u64, len: usize) -> Option<Vec<u8>> {
    let careful = OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::NOCTTY;
    let file = File::options()
        .read(true)
        .custom_flags(careful.bits() as i32)
        .open(path)
        .ok()?;
    let mut plain = vec![0; len];

    if !file.metadata().ok()?.is_file() {
        return None;
    }

    file.read_exact_at(&mut plain, offset).ok()?;
    Some(plain)
}
