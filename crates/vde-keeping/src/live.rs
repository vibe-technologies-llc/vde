use std::collections::HashSet;

use crate::{
    error::{Error, Result},
    ids::{PieceId, SnapshotId},
    keys::Keys,
    listing::{Node, Sort, Span},
    pack::PieceRef,
    pieces::{Depth, Pieces},
    records::SnapshotData,
    sealed::Sealed,
    store::Store,
};

#[derive(Default)]
pub struct Live {
    pub pieces: HashSet<PieceId>,
    folders: HashSet<[u8; 32]>,
}

impl Live {
    pub fn of_all<S: Store + ?Sized>(
        store: &S,
        keys: &Keys,
        pieces: &Pieces<'_, S>,
    ) -> Result<Self> {
        let mut live = Self::default();

        for id in SnapshotId::listed(store)? {
            let unreadable = |error: Error| {
                if error.is_of_the_contents() {
                    Error::UnreadableSnapshot { snapshot_id: id }
                } else {
                    error
                }
            };

            match SnapshotData::got(store, keys, id) {
                Ok(snapshot) => live
                    .takes(pieces, &snapshot.top, |_| {}, |_, error| Err(error))
                    .map_err(unreadable)?,
                Err(error) if error.is_gone() => {}
                Err(error) => return Err(unreadable(error)),
            }
        }

        Ok(live)
    }

    pub fn takes<S: Store + ?Sized>(
        &mut self,
        pieces: &Pieces<'_, S>,
        top: &Node,
        mut is_new: impl FnMut(PieceRef),
        mut is_unreadable: impl FnMut(&[PieceRef], Error) -> Result<()>,
    ) -> Result<()> {
        let mut waiting = vec![(Depth::default(), top.clone())];

        while let Some((depth, node)) = waiting.pop() {
            match &node.sort {
                Sort::Folder { listing } => {
                    if !self.folders.insert(name_of(listing)) {
                        continue;
                    }

                    for piece in listing {
                        if self.pieces.insert(piece.id) {
                            is_new(*piece);
                        }
                    }

                    let read = depth
                        .below(listing)
                        .and_then(|below| Ok((below, pieces.listing(listing)?)));
                    let (below, nodes) = match read {
                        Ok(read) => read,

                        Err(error) => {
                            is_unreadable(listing, error)?;
                            continue;
                        }
                    };

                    waiting.extend(
                        nodes
                            .into_iter()
                            .filter(|node| {
                                matches!(node.sort, Sort::Folder { .. } | Sort::File { .. })
                            })
                            .map(|node| (below, node)),
                    );
                }

                Sort::File { spans, .. } => {
                    for span in spans {
                        if let Span::Piece(piece) = span
                            && self.pieces.insert(piece.id)
                        {
                            is_new(*piece);
                        }
                    }
                }

                _ => {}
            }
        }

        Ok(())
    }
}

pub fn name_of(listing: &[PieceRef]) -> [u8; 32] {
    let mut name = blake3::Hasher::new();

    for piece in listing {
        name.update(piece.id.as_bytes());
    }

    *name.finalize().as_bytes()
}
