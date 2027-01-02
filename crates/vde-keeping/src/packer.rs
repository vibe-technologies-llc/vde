use std::{
    collections::HashSet,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use parking_lot::Mutex;
use vde_packing::Level;

use crate::{
    bounds::{FRAME_IS_FULL_AT, LARGE_PIECE},
    catalogue::Catalogue,
    claims::Standing,
    error::Result,
    ids::{IndexId, PackId, PieceId},
    keys::{Keys, PieceKind},
    pack::{Frame, PackBuilder, PackRecord, PieceRef},
    records::Index,
    sealed::Sealed,
    store::{ObjectPath, Store},
};

pub struct Packer<'a, S: ?Sized> {
    store: &'a S,
    keys: &'a Keys,
    level: Level,
    standing: Option<&'a Standing<'a, S>>,
    held: Arc<Catalogue>,
    relied_on: Vec<AtomicBool>,
    taken: Mutex<HashSet<PieceId>>,
    data: Mutex<Frame>,
    listings: Mutex<Frame>,
    pack: Mutex<PackBuilder>,
    records: Mutex<Vec<PackRecord>>,
    packs: Mutex<Vec<PackId>>,
    stored: AtomicU64,
}

pub struct Packed {
    pub packs: Vec<PackId>,
    pub stored_bytes: u64,
    pub relied_on: HashSet<PackId>,
}

impl<'a, S: Store + ?Sized> Packer<'a, S> {
    pub fn new(
        store: &'a S,
        keys: &'a Keys,
        level: Level,
        held: Arc<Catalogue>,
        standing: Option<&'a Standing<'a, S>>,
    ) -> Result<Self> {
        Ok(Self {
            store,
            keys,
            level,
            standing,
            relied_on: held.packs.iter().map(|_| AtomicBool::new(false)).collect(),
            held,
            taken: Mutex::default(),
            data: Mutex::new(Frame::empty(PieceKind::Data)),
            listings: Mutex::new(Frame::empty(PieceKind::Listing)),
            pack: Mutex::new(PackBuilder::new()?),
            records: Mutex::default(),
            packs: Mutex::default(),
            stored: AtomicU64::new(0),
        })
    }

    pub fn keeps(&self, kind: PieceKind, plain: &[u8]) -> Result<PieceRef> {
        let piece = PieceRef {
            id: self.keys.piece_id(kind, plain),
            len: plain.len() as u32,
        };

        if !self.has(piece) {
            self.carries(kind, piece, plain)?;
        }

        Ok(piece)
    }

    pub fn has(&self, piece: PieceRef) -> bool {
        if let Some(entry) = self.held.lasting_holder(piece) {
            self.relied_on[entry.pack as usize].store(true, Ordering::Relaxed);
            return true;
        }

        self.taken.lock().contains(&piece.id)
    }

    pub fn carries(&self, kind: PieceKind, piece: PieceRef, plain: &[u8]) -> Result<()> {
        if !self.taken.lock().insert(piece.id) {
            return Ok(());
        }

        if plain.len() >= LARGE_PIECE {
            return self.packs(Frame {
                kind,
                plain: plain.to_vec(),
                pieces: vec![piece],
            });
        }

        let open = match kind {
            PieceKind::Data => &self.data,
            PieceKind::Listing => &self.listings,
        };
        let full = {
            let mut frame = open.lock();

            frame.plain.extend_from_slice(plain);
            frame.pieces.push(piece);

            (frame.plain.len() >= FRAME_IS_FULL_AT)
                .then(|| std::mem::replace(&mut *frame, Frame::empty(kind)))
        };

        full.map_or(Ok(()), |frame| self.packs(frame))
    }

    fn packs(&self, frame: Frame) -> Result<()> {
        let frame = frame.squeezed(self.level);
        let full = {
            let mut pack = self.pack.lock();

            let full = if pack.fits(&frame) {
                None
            } else {
                Some(std::mem::replace(&mut *pack, PackBuilder::new()?))
            };

            pack.adds(self.keys, frame)?;
            full
        };

        full.map_or(Ok(()), |pack| self.puts(pack))
    }

    fn puts(&self, pack: PackBuilder) -> Result<()> {
        const MOST_PACKS_UNINDEXED: usize = 1000;
        const MOST_PIECES_UNINDEXED: usize = 100_000;

        let (record, bytes) = pack.finished(self.keys)?;

        self.store.put(&ObjectPath::pack(record.id), &bytes)?;
        self.stored.fetch_add(bytes.len() as u64, Ordering::Relaxed);
        self.packs.lock().push(record.id);

        let full = {
            let mut records = self.records.lock();

            records.push(record);

            let pieces: usize = records.iter().map(|record| record.pieces.len()).sum();

            (records.len() >= MOST_PACKS_UNINDEXED || pieces >= MOST_PIECES_UNINDEXED)
                .then(|| std::mem::take(&mut *records))
        };

        self.indexes(full.unwrap_or_default())?;
        self.standing.map_or(Ok(()), Standing::beats)
    }

    fn indexes(&self, records: Vec<PackRecord>) -> Result<()> {
        index_written(self.store, self.keys, records).map(|_| ())
    }

    pub fn finishes(self) -> Result<Packed> {
        for frame in [&self.data, &self.listings] {
            let kind = frame.lock().kind;
            let frame = std::mem::replace(&mut *frame.lock(), Frame::empty(kind));

            if !frame.pieces.is_empty() {
                self.packs(frame)?;
            }
        }

        let last = std::mem::replace(&mut *self.pack.lock(), PackBuilder::new()?);

        if !last.is_empty() {
            self.puts(last)?;
        }

        let records = std::mem::take(&mut *self.records.lock());

        self.indexes(records)?;

        let relied_on = self
            .relied_on
            .iter()
            .zip(&self.held.packs)
            .filter(|(is_relied_on, _)| is_relied_on.load(Ordering::Relaxed))
            .map(|(_, pack)| pack.id)
            .chain(self.packs.lock().iter().copied())
            .collect();

        Ok(Packed {
            packs: self.packs.into_inner(),
            stored_bytes: self.stored.into_inner(),
            relied_on,
        })
    }
}

pub fn index_written<S: Store + ?Sized>(
    store: &S,
    keys: &Keys,
    records: Vec<PackRecord>,
) -> Result<Vec<IndexId>> {
    Index::parts(records)
        .into_iter()
        .map(|index| {
            let id = IndexId::random()?;

            index.put(store, keys, id)?;
            Ok(id)
        })
        .collect()
}
