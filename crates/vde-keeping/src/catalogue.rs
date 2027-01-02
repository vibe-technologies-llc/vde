use std::collections::{HashMap, HashSet};

use crate::{
    error::Result,
    ids::{IndexId, PackId, PieceId},
    keys::{Keys, PieceKind},
    pack::{FrameRecord, PackRecord, PieceRef, read_header},
    records::{Index, Retirements},
    sealed::{PREAMBLE_LEN, Sealed},
    store::Store,
};

#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub id: PieceId,
    pub len: u32,
    pub pack: u32,
    pub frame: u32,
    pub start: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct FramePlace {
    pub kind: PieceKind,
    pub is_squeezed: bool,
    pub offset: u32,
    pub sealed_len: u32,
    pub raw_len: u32,
}

#[derive(Clone, Debug)]
pub struct HeldPack {
    pub id: PackId,
    pub size: u32,
    pub frames: Vec<FramePlace>,
    pub is_doomed: bool,
    pub is_indexed: bool,
}

#[derive(Default)]
pub struct Catalogue {
    pub packs: Vec<HeldPack>,
    pub indexes: Vec<(IndexId, usize)>,
    pub unreadable_indexes: Vec<IndexId>,
    pub unreadable_packs: Vec<PackId>,
    pub missing_packs: Vec<PackId>,
    entries: Vec<Entry>,
}

impl Catalogue {
    pub fn load<S: Store + ?Sized>(
        store: &S,
        keys: &Keys,
        retirements: &Retirements,
    ) -> Result<Self> {
        let held: HashMap<PackId, u64> = store
            .list("packs/")?
            .into_iter()
            .filter_map(|info| Some((info.path.as_a_pack()?, info.size)))
            .collect();
        let mut catalogue = Self::default();
        let mut known = HashSet::with_capacity(held.len());
        let mut missing = HashSet::new();

        let mut indexes = IndexId::listed(store)?;

        indexes.sort_by_key(|id| retirements.superseded.contains(id));

        for id in indexes {
            let lasts = !retirements.superseded.contains(&id);
            let index = match Index::got(store, keys, id) {
                Ok(index) => index,
                Err(error) if error.is_gone() => continue,

                Err(error) if error.is_of_the_contents() => {
                    if lasts {
                        catalogue.unreadable_indexes.push(id);
                    }

                    continue;
                }

                Err(error) => return Err(error),
            };

            if lasts {
                catalogue.indexes.push((id, index.packs.len()));
            }

            for pack in &index.packs {
                if held.get(&pack.id) != Some(&u64::from(pack.size)) {
                    missing.insert(pack.id);
                } else if known.insert(pack.id) {
                    catalogue.holds(pack, retirements, lasts);
                }
            }
        }

        let mut unindexed: Vec<(&PackId, &u64)> =
            held.iter().filter(|(id, _)| !known.contains(id)).collect();

        unindexed.sort_unstable();

        for (&id, &size) in unindexed {
            match read_header(store, keys, id, size) {
                Ok(pack) => catalogue.holds(&pack, retirements, false),
                Err(error) if error.is_gone() => {}
                Err(error) if error.is_of_the_contents() => catalogue.unreadable_packs.push(id),
                Err(error) => return Err(error),
            }
        }

        catalogue.missing_packs = missing
            .into_iter()
            .filter(|id| !known.contains(id) && !retirements.doomed.contains(id))
            .collect();
        catalogue.missing_packs.sort_unstable();
        catalogue
            .entries
            .sort_unstable_by_key(|entry| (entry.id, entry.pack, entry.frame, entry.start));
        Ok(catalogue)
    }

    fn holds(&mut self, pack: &PackRecord, retirements: &Retirements, is_indexed: bool) {
        let number = self.packs.len() as u32;
        let mut frames = Vec::with_capacity(pack.frames.len());
        let mut pieces = pack.pieces.iter();
        let mut offset = PREAMBLE_LEN as u32;

        self.entries.reserve(pack.pieces.len());

        for (at, frame) in pack.frames.iter().enumerate() {
            let mut start = 0;

            for piece in pieces.by_ref().take(frame.pieces as usize) {
                self.entries.push(Entry {
                    id: piece.id,
                    len: piece.len,
                    pack: number,
                    frame: at as u32,
                    start,
                });
                start += piece.len;
            }

            frames.push(FramePlace {
                kind: frame.kind,
                is_squeezed: frame.is_squeezed,
                offset,
                sealed_len: frame.sealed_len,
                raw_len: start,
            });
            offset += frame.sealed_len;
        }

        self.packs.push(HeldPack {
            id: pack.id,
            size: pack.size,
            frames,
            is_doomed: retirements.doomed.contains(&pack.id),
            is_indexed,
        });
    }

    pub fn holders(&self, piece: PieceRef) -> impl Iterator<Item = &Entry> {
        let first = self.entries.partition_point(|entry| entry.id < piece.id);

        self.entries[first..]
            .iter()
            .take_while(move |entry| entry.id == piece.id)
            .filter(move |entry| entry.len == piece.len)
    }

    pub fn lasting_holder(&self, piece: PieceRef) -> Option<&Entry> {
        self.holders(piece)
            .find(|entry| !self.pack_of(entry).is_doomed)
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn pack_of(&self, entry: &Entry) -> &HeldPack {
        &self.packs[entry.pack as usize]
    }

    pub fn frame_of(&self, entry: &Entry) -> &FramePlace {
        &self.pack_of(entry).frames[entry.frame as usize]
    }

    pub fn stored_bytes_of(&self, entry: &Entry) -> u64 {
        let frame = self.frame_of(entry);

        (u64::from(frame.sealed_len) * u64::from(entry.len)).div_ceil(u64::from(frame.raw_len))
    }

    pub fn records(&self, wanted: impl Fn(&HeldPack) -> bool) -> Vec<PackRecord> {
        let mut records: Vec<Option<PackRecord>> = self
            .packs
            .iter()
            .map(|pack| {
                wanted(pack).then(|| PackRecord {
                    id: pack.id,
                    size: pack.size,
                    frames: pack
                        .frames
                        .iter()
                        .map(|frame| FrameRecord {
                            kind: frame.kind,
                            is_squeezed: frame.is_squeezed,
                            sealed_len: frame.sealed_len,
                            pieces: 0,
                        })
                        .collect(),
                    pieces: Vec::new(),
                })
            })
            .collect();

        let mut entries: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|entry| records[entry.pack as usize].is_some())
            .collect();

        entries.sort_unstable_by_key(|entry| (entry.pack, entry.frame, entry.start));

        for entry in entries {
            if let Some(record) = &mut records[entry.pack as usize] {
                record.frames[entry.frame as usize].pieces += 1;
                record.pieces.push(entry.piece());
            }
        }

        records.into_iter().flatten().collect()
    }
}

impl Entry {
    pub const fn piece(&self) -> PieceRef {
        PieceRef {
            id: self.id,
            len: self.len,
        }
    }
}
