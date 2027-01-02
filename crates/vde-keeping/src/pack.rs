use vde_packing::Level;

use crate::{
    bounds::{
        LEAST_PACK, MOST_IN_A_FRAME, MOST_IN_A_PACK, MOST_IN_A_PIECE, is_a_size_of_a_pack,
        rounded_up,
    },
    error::{Fault, Object, Result},
    ids::{PackId, PieceId, StoreId},
    keys::{Keys, PieceKind, SEAL_LEN},
    sealed::{PREAMBLE_LEN, after_the_preamble, bound_to, preamble, squeezed},
    store::{ObjectPath, Store},
    wire::{Reader, Writer},
};

const MAGIC_PACK: [u8; 8] = *b"VDEKPCK\0";
const END_LEN: usize = 8 + SEAL_LEN;
const TAG_FRAME: u8 = 1;
const TAG_HEADER: u8 = 2;
const TAG_END: u8 = 7;
const COUNTS_LEN: usize = 8;
const FRAME_LEN: usize = 10;
const PIECE_LEN: usize = 36;

pub const MOST_IN_ONE_FRAME: usize = if MOST_IN_A_FRAME > MOST_IN_A_PIECE {
    MOST_IN_A_FRAME
} else {
    MOST_IN_A_PIECE
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PieceRef {
    pub id: PieceId,
    pub len: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameRecord {
    pub kind: PieceKind,
    pub is_squeezed: bool,
    pub sealed_len: u32,
    pub pieces: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackRecord {
    pub id: PackId,
    pub size: u32,
    pub frames: Vec<FrameRecord>,
    pub pieces: Vec<PieceRef>,
}

pub struct Frame {
    pub kind: PieceKind,
    pub plain: Vec<u8>,
    pub pieces: Vec<PieceRef>,
}

pub struct SqueezedFrame {
    kind: PieceKind,
    is_squeezed: bool,
    raw_len: u32,
    payload: Vec<u8>,
    pieces: Vec<PieceRef>,
}

pub struct PackBuilder {
    id: PackId,
    bytes: Vec<u8>,
    frames: Vec<FrameRecord>,
    pieces: Vec<PieceRef>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameSeal {
    pub pack: PackId,
    pub number: u32,
    pub kind: PieceKind,
    pub is_squeezed: bool,
    pub raw_len: u32,
}

impl PieceKind {
    const fn tag(self) -> u8 {
        match self {
            Self::Data => 0,
            Self::Listing => 1,
        }
    }
}

impl FrameSeal {
    pub fn bound_to(&self, store_id: StoreId) -> Vec<u8> {
        let mut bound = bound_to(store_id, TAG_FRAME, self.pack.as_bytes());

        bound.extend(self.number.to_le_bytes());
        bound.push(self.kind.tag());
        bound.push(u8::from(self.is_squeezed));
        bound.extend(self.raw_len.to_le_bytes());
        bound
    }
}

impl Frame {
    pub const fn empty(kind: PieceKind) -> Self {
        Self {
            kind,
            plain: Vec::new(),
            pieces: Vec::new(),
        }
    }

    pub fn squeezed(self, level: Level) -> SqueezedFrame {
        let raw_len = self.plain.len() as u32;
        let (is_squeezed, payload) =
            squeezed(&self.plain, level).map_or((false, self.plain), |payload| (true, payload));

        SqueezedFrame {
            kind: self.kind,
            is_squeezed,
            raw_len,
            payload,
            pieces: self.pieces,
        }
    }
}

impl PackRecord {
    pub fn written(&self, writer: &mut Writer) {
        writer.count(self.frames.len());
        writer.count(self.pieces.len());

        for frame in &self.frames {
            writer.u8(frame.kind.tag());
            writer.u8(u8::from(frame.is_squeezed));
            writer.u32(frame.sealed_len);
            writer.u32(frame.pieces);
        }

        for piece in &self.pieces {
            writer.raw(piece.id.as_bytes());
            writer.u32(piece.len);
        }
    }

    pub fn read(reader: &mut Reader<'_>, id: PackId, size: u32) -> Result<Self> {
        if !is_a_size_of_a_pack(u64::from(size)) {
            return Err(reader.is(Fault::Limit {
                found: u64::from(size),
                limit: MOST_IN_A_PACK as u64,
            }));
        }

        let frame_count = reader.count(FRAME_LEN, MOST_IN_A_PACK)?;
        let piece_count = reader.count(PIECE_LEN, MOST_IN_A_PACK)?;
        let mut frames = Vec::with_capacity(frame_count.min(reader.rest().len() / FRAME_LEN));

        for _ in 0..frame_count {
            frames.push(FrameRecord {
                kind: match reader.u8()? {
                    0 => PieceKind::Data,
                    1 => PieceKind::Listing,
                    found => return Err(reader.is(Fault::Tag { found })),
                },
                is_squeezed: reader.flag()?,
                sealed_len: reader.u32()?,
                pieces: reader.u32()?,
            });
        }

        let mut pieces = Vec::with_capacity(piece_count.min(reader.rest().len() / PIECE_LEN));

        for _ in 0..piece_count {
            pieces.push(PieceRef {
                id: PieceId::from_bytes(reader.fixed()?),
                len: reader.u32()?,
            });
        }

        let record = Self {
            id,
            size,
            frames,
            pieces,
        };

        record.is_possible(reader)?;
        Ok(record)
    }

    fn is_possible(&self, reader: &Reader<'_>) -> Result<()> {
        let mut left = self.pieces.as_slice();
        let mut end = PREAMBLE_LEN as u64;

        for frame in &self.frames {
            let (own, rest) = left
                .split_at_checked(frame.pieces as usize)
                .ok_or_else(|| reader.is(Fault::CutShort))?;
            let raw: u64 = own.iter().map(|piece| u64::from(piece.len)).sum();

            if own.is_empty() || own.iter().any(|piece| piece.len == 0) {
                return Err(reader.is(Fault::Spans));
            }

            if raw > MOST_IN_ONE_FRAME as u64 {
                return Err(reader.is(Fault::Limit {
                    found: raw,
                    limit: MOST_IN_ONE_FRAME as u64,
                }));
            }

            left = rest;
            end += u64::from(frame.sealed_len);
        }

        if !left.is_empty() {
            return Err(reader.is(Fault::Trailing {
                bytes: left.len() * PIECE_LEN,
            }));
        }

        if self
            .frames
            .iter()
            .any(|frame| (frame.sealed_len as usize) < SEAL_LEN)
            || end > u64::from(self.size)
        {
            return Err(reader.is(Fault::Size {
                said: end,
                was: u64::from(self.size),
            }));
        }

        Ok(())
    }

    pub fn wire_len(&self) -> usize {
        COUNTS_LEN + self.frames.len() * FRAME_LEN + self.pieces.len() * PIECE_LEN
    }
}

impl PackBuilder {
    pub fn new() -> Result<Self> {
        let id = PackId::random()?;

        Ok(Self {
            id,
            bytes: preamble(MAGIC_PACK, id.as_bytes()),
            frames: Vec::new(),
            pieces: Vec::new(),
        })
    }

    pub const fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    pub fn fits(&self, frame: &SqueezedFrame) -> bool {
        let frames = frame.payload.len() + SEAL_LEN;

        self.len_with(
            self.frames.len() + 1,
            self.pieces.len() + frame.pieces.len(),
        ) + frames
            <= MOST_IN_A_PACK
    }

    const fn len_with(&self, frames: usize, pieces: usize) -> usize {
        self.bytes.len() + COUNTS_LEN + frames * FRAME_LEN + pieces * PIECE_LEN + SEAL_LEN + END_LEN
    }

    pub fn adds(&mut self, keys: &Keys, frame: SqueezedFrame) -> Result<()> {
        let seal = FrameSeal {
            pack: self.id,
            number: self.frames.len() as u32,
            kind: frame.kind,
            is_squeezed: frame.is_squeezed,
            raw_len: frame.raw_len,
        };

        keys.seal_onto(
            &mut self.bytes,
            &frame.payload,
            &seal.bound_to(keys.store_id()),
        )?;
        self.frames.push(FrameRecord {
            kind: frame.kind,
            is_squeezed: frame.is_squeezed,
            sealed_len: (frame.payload.len() + SEAL_LEN) as u32,
            pieces: frame.pieces.len() as u32,
        });
        self.pieces.extend(frame.pieces);
        Ok(())
    }

    pub fn finished(self, keys: &Keys) -> Result<(PackRecord, Vec<u8>)> {
        let size = rounded_up(
            self.len_with(self.frames.len(), self.pieces.len()),
            LEAST_PACK,
        );
        let mut bytes = self.bytes;
        let record = PackRecord {
            id: self.id,
            size: size as u32,
            frames: self.frames,
            pieces: self.pieces,
        };

        let header_len = size - END_LEN - bytes.len();
        let mut header = Writer::default();

        record.written(&mut header);

        let mut header = header.into_bytes();

        header.resize(header_len - SEAL_LEN, 0);
        keys.seal_onto(
            &mut bytes,
            &header,
            &header_is_bound_to(keys.store_id(), record.id, size as u64, header_len as u64),
        )?;
        keys.seal_onto(
            &mut bytes,
            &(header_len as u64).to_le_bytes(),
            &end_is_bound_to(keys.store_id(), record.id, size as u64),
        )?;
        Ok((record, bytes))
    }
}

fn end_is_bound_to(store_id: StoreId, pack: PackId, size: u64) -> Vec<u8> {
    let mut bound = bound_to(store_id, TAG_END, pack.as_bytes());

    bound.extend(size.to_le_bytes());
    bound
}

fn header_is_bound_to(store_id: StoreId, pack: PackId, size: u64, header_len: u64) -> Vec<u8> {
    let mut bound = bound_to(store_id, TAG_HEADER, pack.as_bytes());

    bound.extend(size.to_le_bytes());
    bound.extend(header_len.to_le_bytes());
    bound
}

pub fn read_header<S: Store + ?Sized>(
    store: &S,
    keys: &Keys,
    pack_id: PackId,
    size: u64,
) -> Result<PackRecord> {
    const READ_AT_ONCE: u64 = 64 << 10;

    let object = Object::Pack { pack_id };
    let path = ObjectPath::pack(pack_id);

    if !is_a_size_of_a_pack(size) {
        return Err(object.is(Fault::Limit {
            found: size,
            limit: MOST_IN_A_PACK as u64,
        }));
    }

    after_the_preamble(
        &store.get_range(&path, 0, PREAMBLE_LEN)?,
        MAGIC_PACK,
        pack_id.as_bytes(),
        object,
    )?;

    let mut tail = store.get_range(&path, size - READ_AT_ONCE, READ_AT_ONCE as usize)?;

    let (body, end) = tail
        .split_last_chunk::<END_LEN>()
        .ok_or_else(|| object.is(Fault::CutShort))?;
    let end = keys.open(
        end.to_vec(),
        &end_is_bound_to(keys.store_id(), pack_id, size),
        object,
    )?;
    let header_len = Reader::new(&end, object).u64()?;

    let most = size - (PREAMBLE_LEN + END_LEN) as u64;

    if header_len > most {
        return Err(object.is(Fault::Size {
            said: header_len,
            was: most,
        }));
    }

    let held = body.len() as u64;
    let sealed = if header_len <= held {
        tail.drain((held - header_len) as usize..held as usize)
            .collect()
    } else {
        store.get_range(
            &path,
            size - END_LEN as u64 - header_len,
            header_len as usize,
        )?
    };
    let header = keys.open(
        sealed,
        &header_is_bound_to(keys.store_id(), pack_id, size, header_len),
        object,
    )?;

    PackRecord::read(&mut Reader::new(&header, object), pack_id, size as u32)
}
