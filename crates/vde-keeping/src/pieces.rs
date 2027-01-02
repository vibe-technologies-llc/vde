use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use parking_lot::{Mutex, RwLock};

use crate::{
    bounds::{DEEPEST, MOST_IN_A_LISTING, MOST_LISTED_AT_ONCE},
    catalogue::{Catalogue, Entry, FramePlace},
    error::{Error, Fault, Object, Result},
    ids::PackId,
    keys::{Keys, PieceKind, SEAL_LEN},
    listing::{Node, decoded},
    pack::{FrameSeal, PieceRef},
    records::Retirements,
    sealed::unsqueezed,
    store::{ObjectPath, Store},
};

const FRAMES_KEPT: usize = 16;
const MOST_LOOKS_IN_VAIN: usize = 3;

type KeptFrame = ((PackId, u32), Arc<Vec<u8>>);

pub struct Pieces<'a, S: ?Sized> {
    store: &'a S,
    keys: &'a Keys,
    catalogue: RwLock<Arc<Catalogue>>,
    frames: Mutex<VecDeque<KeptFrame>>,
    looked_in_vain: AtomicUsize,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Depth {
    levels: usize,
    held: u64,
}

impl Depth {
    pub fn below(self, listing: &[PieceRef]) -> Result<Self> {
        let length: u64 = listing.iter().map(|piece| u64::from(piece.len)).sum();
        let below = Self {
            levels: self.levels + 1,
            held: self.held + length,
        };

        if below.levels > DEEPEST + 1 {
            return Err(Object::Listing.is(Fault::Limit {
                found: below.levels as u64,
                limit: DEEPEST as u64,
            }));
        }

        if length > MOST_IN_A_LISTING || below.held > MOST_LISTED_AT_ONCE {
            return Err(Object::Listing.is(Fault::Limit {
                found: below.held,
                limit: MOST_LISTED_AT_ONCE,
            }));
        }

        Ok(below)
    }
}

impl<'a, S: Store + ?Sized> Pieces<'a, S> {
    pub fn load(store: &'a S, keys: &'a Keys) -> Result<Self> {
        let retirements = Retirements::read(store, keys)?;

        Catalogue::load(store, keys, &retirements)
            .map(|catalogue| Self::of(store, keys, Arc::new(catalogue)))
    }

    pub fn of(store: &'a S, keys: &'a Keys, catalogue: Arc<Catalogue>) -> Self {
        Self {
            store,
            keys,
            catalogue: RwLock::new(catalogue),
            frames: Mutex::default(),
            looked_in_vain: AtomicUsize::new(0),
        }
    }

    pub fn catalogue(&self) -> Arc<Catalogue> {
        Arc::clone(&self.catalogue.read())
    }

    pub fn piece(&self, kind: PieceKind, piece: PieceRef) -> Result<Vec<u8>> {
        let catalogue = self.catalogue();

        match self.out_of(&catalogue, kind, piece) {
            Err(error) if error.is_of_the_contents() && self.may_look_again() => {
                let anew = self.loaded_anew(&catalogue)?;

                self.out_of(&anew, kind, piece).map_err(|_| error)
            }

            settled => settled,
        }
    }

    fn may_look_again(&self) -> bool {
        self.looked_in_vain.load(Ordering::Relaxed) < MOST_LOOKS_IN_VAIN
    }

    fn loaded_anew(&self, old: &Arc<Catalogue>) -> Result<Arc<Catalogue>> {
        let mut held = self.catalogue.write();

        if Arc::ptr_eq(&held, old) {
            let retirements = Retirements::read(self.store, self.keys)?;
            let anew = Catalogue::load(self.store, self.keys, &retirements)?;
            let same = |one: &Catalogue, other: &Catalogue| {
                one.packs.len() == other.packs.len()
                    && one
                        .packs
                        .iter()
                        .zip(&other.packs)
                        .all(|(one, other)| one.id == other.id)
            };

            if same(&anew, old) {
                self.looked_in_vain.fetch_add(1, Ordering::Relaxed);
            } else {
                *held = Arc::new(anew);
            }
        }

        Ok(Arc::clone(&held))
    }

    fn out_of(&self, catalogue: &Catalogue, kind: PieceKind, piece: PieceRef) -> Result<Vec<u8>> {
        let mut fault = Error::MissingPiece { piece_id: piece.id };

        for entry in catalogue.holders(piece) {
            match self.held_by(catalogue, entry, kind) {
                Ok(bytes) => return Ok(bytes),
                Err(error) if error.is_gone() => {}
                Err(error) if error.is_of_the_contents() => fault = error,
                Err(error) => return Err(error),
            }
        }

        Err(fault)
    }

    pub fn held_by(
        &self,
        catalogue: &Catalogue,
        entry: &Entry,
        kind: PieceKind,
    ) -> Result<Vec<u8>> {
        let object = Object::Piece { piece_id: entry.id };
        let frame = catalogue.frame_of(entry);
        let plain = self.frame(catalogue.pack_of(entry).id, entry.frame, frame)?;
        let start = entry.start as usize;

        let bytes = plain
            .get(start..start + entry.len as usize)
            .ok_or_else(|| object.is(Fault::CutShort))?;

        if frame.kind != kind || self.keys.piece_id(kind, bytes) != entry.id {
            return Err(object.is(Fault::OtherContents));
        }

        Ok(bytes.to_vec())
    }

    fn frame(&self, pack: PackId, number: u32, place: &FramePlace) -> Result<Arc<Vec<u8>>> {
        let named = (pack, number);
        let kept = self
            .frames
            .lock()
            .iter()
            .find(|(name, _)| *name == named)
            .map(|(_, plain)| Arc::clone(plain));

        if let Some(plain) = kept {
            return Ok(plain);
        }

        let sealed = self.store.get_range(
            &ObjectPath::pack(pack),
            u64::from(place.offset),
            place.sealed_len as usize,
        )?;
        let plain = Arc::new(opened_frame(self.keys, pack, number, place, sealed)?);
        let mut frames = self.frames.lock();

        if frames.len() == FRAMES_KEPT {
            frames.pop_front();
        }

        frames.push_back((named, Arc::clone(&plain)));
        Ok(plain)
    }

    pub fn listing(&self, pieces: &[PieceRef]) -> Result<Vec<Node>> {
        let mut bytes = Vec::new();

        for &piece in pieces {
            bytes.extend(self.piece(PieceKind::Listing, piece)?);
        }

        decoded(&bytes)
    }
}

pub fn opened_frame(
    keys: &Keys,
    pack: PackId,
    number: u32,
    place: &FramePlace,
    sealed: Vec<u8>,
) -> Result<Vec<u8>> {
    let object = Object::Pack { pack_id: pack };

    if sealed.len() != place.sealed_len as usize || sealed.len() < SEAL_LEN {
        return Err(object.is(Fault::CutShort));
    }

    let seal = FrameSeal {
        pack,
        number,
        kind: place.kind,
        is_squeezed: place.is_squeezed,
        raw_len: place.raw_len,
    };
    let payload = keys.open(sealed, &seal.bound_to(keys.store_id()), object)?;
    let most = place.raw_len as usize;

    let plain = if place.is_squeezed {
        unsqueezed(&payload, most).ok_or_else(|| object.is(Fault::Squeezed))?
    } else {
        payload
    };

    if plain.len() != most {
        return Err(object.is(Fault::Size {
            said: most as u64,
            was: plain.len() as u64,
        }));
    }

    Ok(plain)
}
