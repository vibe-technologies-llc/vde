use std::io::Read;

use ruzstd::decoding::{FrameDecoder, StreamingDecoder};
use vde_packing::{Level, zstd_compressed};

use crate::{
    bounds::{LEAST_OBJECT, MOST_IN_AN_OBJECT, rounded_up},
    error::{Fault, Object, Result},
    ids::{ClaimId, IndexId, RetireId, SnapshotId, StoreId},
    keys::{Keys, SEAL_LEN},
    store::{ObjectPath, Store},
    wire::{Reader, Writer},
};

pub const FORMAT_VERSION: u16 = 1;
pub const PREAMBLE_LEN: usize = 26;

const MAGIC_CONFIG: [u8; 8] = *b"VDEKCFG\0";
const CONFIG_LEN: usize = 34;

pub trait Sealed: Sized {
    type Id: Copy;

    const MAGIC: [u8; 8];
    const TAG: u8;
    const OBJECT: Object;

    fn path(id: Self::Id) -> ObjectPath;

    fn bytes_of(id: &Self::Id) -> &[u8; 16];

    fn written(&self, writer: &mut Writer);

    fn read(reader: &mut Reader<'_>) -> Result<Self>;

    fn sealed(&self, keys: &Keys, id: Self::Id) -> Result<Vec<u8>> {
        const SQUEEZED: u8 = 1;
        const PLAIN: u8 = 0;
        const LENGTH_LEN: usize = 5;

        let mut writer = Writer::default();

        self.written(&mut writer);

        let plain = writer.into_bytes();
        let (how, body) = match squeezed(&plain, Level::Normal) {
            Some(body) => (SQUEEZED, body),
            None => (PLAIN, plain),
        };
        let mut framed = Writer::default();

        framed.u8(how);
        framed.bytes(&body);

        let mut framed = framed.into_bytes();
        let around = PREAMBLE_LEN + SEAL_LEN;

        debug_assert_eq!(framed.len(), body.len() + LENGTH_LEN);

        framed.resize(rounded_up(framed.len() + around, LEAST_OBJECT) - around, 0);

        let id = Self::bytes_of(&id);
        let mut whole = preamble(Self::MAGIC, id);

        keys.seal_onto(
            &mut whole,
            &framed,
            &bound_to(keys.store_id(), Self::TAG, id),
        )?;
        Ok(whole)
    }

    fn opened(bytes: &[u8], keys: &Keys, id: Self::Id) -> Result<Self> {
        let id = Self::bytes_of(&id);
        let sealed = after_the_preamble(bytes, Self::MAGIC, id, Self::OBJECT)?;

        let framed = keys.open(
            sealed.to_vec(),
            &bound_to(keys.store_id(), Self::TAG, id),
            Self::OBJECT,
        )?;
        let mut frame = Reader::new(&framed, Self::OBJECT);

        let is_squeezed = frame.flag()?;
        let body = frame.bytes(MOST_IN_AN_OBJECT)?;

        let plain = if is_squeezed {
            unsqueezed(body, MOST_IN_AN_OBJECT).ok_or_else(|| Self::OBJECT.is(Fault::Squeezed))?
        } else {
            body.to_vec()
        };
        let mut reader = Reader::new(&plain, Self::OBJECT);

        let read = Self::read(&mut reader)?;

        reader.ends()?;
        Ok(read)
    }

    fn put<S: Store + ?Sized>(&self, store: &S, keys: &Keys, id: Self::Id) -> Result<()> {
        store.put(&Self::path(id), &self.sealed(keys, id)?)
    }

    fn got<S: Store + ?Sized>(store: &S, keys: &Keys, id: Self::Id) -> Result<Self> {
        Self::opened(
            &store.get_at_most(&Self::path(id), 2 * MOST_IN_AN_OBJECT)?,
            keys,
            id,
        )
    }
}

macro_rules! listed {
    ($id:ident, $folder:literal) => {
        impl $id {
            pub(crate) fn listed<S: Store + ?Sized>(store: &S) -> Result<Vec<Self>> {
                let mut ids: Vec<Self> = store
                    .list($folder)?
                    .iter()
                    .filter_map(|info| info.path.as_str().strip_prefix($folder))
                    .filter_map(Self::from_hex)
                    .collect();

                ids.sort_unstable();
                Ok(ids)
            }
        }
    };
}

listed!(IndexId, "indexes/");
listed!(SnapshotId, "snapshots/");
listed!(ClaimId, "claims/");
listed!(RetireId, "retiring/");

pub fn preamble(magic: [u8; 8], id: &[u8; 16]) -> Vec<u8> {
    let mut writer = Writer::default();

    writer.raw(&magic);
    writer.u16(FORMAT_VERSION);
    writer.raw(id);
    writer.into_bytes()
}

pub fn after_the_preamble<'a>(
    bytes: &'a [u8],
    magic: [u8; 8],
    id: &[u8; 16],
    object: Object,
) -> Result<&'a [u8]> {
    let mut reader = Reader::new(bytes, object);

    if reader.fixed::<8>()? != magic {
        return Err(object.is(Fault::Magic));
    }

    let version = reader.u16()?;

    if version != FORMAT_VERSION {
        return Err(object.is(Fault::Version { found: version }));
    }

    if reader.fixed::<16>()? != *id {
        return Err(object.is(Fault::OtherId));
    }

    Ok(reader.rest())
}

pub fn bound_to(store_id: StoreId, tag: u8, id: &[u8; 16]) -> Vec<u8> {
    let mut writer = Writer::default();

    writer.u16(FORMAT_VERSION);
    writer.raw(store_id.as_bytes());
    writer.u8(tag);
    writer.raw(id);
    writer.into_bytes()
}

pub fn squeezed(plain: &[u8], level: Level) -> Option<Vec<u8>> {
    const TOO_SHORT: usize = 64;

    if plain.len() < TOO_SHORT {
        return None;
    }

    Some(zstd_compressed(plain, level)).filter(|squeezed| squeezed.len() < plain.len())
}

pub fn unsqueezed(bytes: &[u8], most: usize) -> Option<Vec<u8>> {
    const AT_FIRST: usize = 64 << 10;
    const LEAST_WINDOW: usize = 1 << 20;

    let mut plain = Vec::with_capacity(most.min(AT_FIRST));
    let window = most.max(LEAST_WINDOW) as u64;

    StreamingDecoder::<_, FrameDecoder>::new_with_max_window_size(bytes, window)
        .ok()?
        .take(most as u64 + 1)
        .read_to_end(&mut plain)
        .ok()?;
    (plain.len() <= most).then_some(plain)
}

pub fn encoded_config(store_id: StoreId) -> Vec<u8> {
    let mut config = preamble(MAGIC_CONFIG, store_id.as_bytes());

    let sum = checksum(&config);

    config.extend_from_slice(&sum);
    config
}

pub fn decoded_config(bytes: &[u8]) -> Result<StoreId> {
    let mut reader = Reader::new(bytes, Object::Config);

    if reader.fixed::<8>()? != MAGIC_CONFIG {
        return Err(reader.is(Fault::Magic));
    }

    let version = reader.u16()?;
    let store_id = StoreId::from_bytes(reader.fixed()?);

    if version != FORMAT_VERSION {
        return Err(reader.is(Fault::Version { found: version }));
    }

    if reader.fixed::<8>()? != checksum(&bytes[..PREAMBLE_LEN]) {
        return Err(reader.is(Fault::Checksum));
    }

    reader.ends()?;
    Ok(store_id)
}

pub fn read_config<S: Store + ?Sized>(store: &S) -> Result<StoreId> {
    decoded_config(&store.get_at_most(&ObjectPath::config(), CONFIG_LEN)?)
}

pub fn is_a_config(bytes: &[u8]) -> bool {
    bytes.starts_with(&MAGIC_CONFIG)
}

fn checksum(bytes: &[u8]) -> [u8; 8] {
    let mut sum = [0; 8];

    sum.copy_from_slice(&blake3::hash(bytes).as_bytes()[..8]);
    sum
}
