use std::fmt;

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    KeyInit, Tag, XChaCha20Poly1305, XNonce,
    aead::{AeadInOut, inout::InOutBuf},
};
use vde_core::Secret;
use zeroize::Zeroizing;

use crate::{
    error::{Error, Fault, Object, Result},
    ids::{PieceId, SlotId, StoreId},
    recovery::RecoveryKey,
    sealed::FORMAT_VERSION,
    wire::{Reader, Writer},
};

pub const KEY_LEN: usize = 32;
pub const SEAL_LEN: usize = NONCE_LEN + TAG_LEN;

const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;
const SLOT_HEADER_LEN: usize = 71;
const WITNESS_LEN: usize = 32;
const MAGIC_KEY_SLOT: [u8; 8] = *b"VDEKKEY\0";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KdfParams {
    pub memory_kib: u32,
    pub passes: u32,
    pub lanes: u32,
}

#[derive(Clone)]
pub struct MainKey(Zeroizing<[u8; KEY_LEN]>);

#[derive(Clone)]
pub struct Keys {
    store_id: StoreId,
    data: Zeroizing<[u8; KEY_LEN]>,
    listing: Zeroizing<[u8; KEY_LEN]>,
    seal: Zeroizing<[u8; KEY_LEN]>,
    witness: Zeroizing<[u8; KEY_LEN]>,
    cuts: Zeroizing<u64>,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub enum PieceKind {
    Data,
    Listing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotKind {
    Password,
    Recovery,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SlotHeader {
    store_id: StoreId,
    slot_id: SlotId,
    kind: SlotKind,
    salt: [u8; 16],
    kdf: KdfParams,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeySlot {
    header: SlotHeader,
    sealed: [u8; KEY_LEN + SEAL_LEN],
    witness: [u8; WITNESS_LEN],
}

impl Default for KdfParams {
    fn default() -> Self {
        Self {
            memory_kib: 256 << 10,
            passes: 4,
            lanes: 1,
        }
    }
}

impl KdfParams {
    pub const LEAST: Self = Self {
        memory_kib: 64 << 10,
        passes: 3,
        lanes: 1,
    };

    const NONE: Self = Self {
        memory_kib: 0,
        passes: 0,
        lanes: 0,
    };

    fn checked(self) -> Result<Self> {
        const MOST_MEMORY_KIB: u32 = 1 << 20;
        const MOST_LANES: u32 = 8;
        const MOST_KIB_PASSED_OVER: u64 = 4 << 20;

        let passed_over = u64::from(self.memory_kib) * u64::from(self.passes);

        let is_enough = self.memory_kib >= Self::LEAST.memory_kib
            && self.passes >= Self::LEAST.passes
            && self.lanes >= Self::LEAST.lanes;
        let is_bearable = self.memory_kib <= MOST_MEMORY_KIB
            && self.lanes <= MOST_LANES
            && passed_over <= MOST_KIB_PASSED_OVER;

        if is_enough && is_bearable {
            Ok(self)
        } else {
            Err(Error::InvalidKdfParams {
                memory_kib: self.memory_kib,
                passes: self.passes,
                lanes: self.lanes,
            })
        }
    }
}

impl fmt::Debug for MainKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MainKey")
    }
}

impl fmt::Debug for Keys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Keys({})", self.store_id)
    }
}

impl MainKey {
    pub fn random() -> Result<Self> {
        random().map(Self::of_bytes)
    }

    pub fn of_bytes(bytes: [u8; KEY_LEN]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    pub fn derive(&self, store_id: StoreId) -> Keys {
        let mut seed = Zeroizing::new([0; KEY_LEN + 16]);

        seed[..KEY_LEN].copy_from_slice(self.0.as_slice());
        seed[KEY_LEN..].copy_from_slice(store_id.as_bytes());

        let key = |context| Zeroizing::new(blake3::derive_key(context, seed.as_slice()));
        let cuts = key("vde-keeping v1 cuts");
        let (first, _) = cuts
            .split_first_chunk::<8>()
            .expect("a key is longer than a number");

        Keys {
            store_id,
            data: key("vde-keeping v1 data piece"),
            listing: key("vde-keeping v1 listing piece"),
            seal: key("vde-keeping v1 seal"),
            witness: key("vde-keeping v1 key slot witness"),
            cuts: Zeroizing::new(u64::from_le_bytes(*first)),
        }
    }
}

impl Keys {
    pub const fn store_id(&self) -> StoreId {
        self.store_id
    }

    pub fn cuts(&self) -> u64 {
        *self.cuts
    }

    pub fn piece_id(&self, kind: PieceKind, plain: &[u8]) -> PieceId {
        let key = match kind {
            PieceKind::Data => &self.data,
            PieceKind::Listing => &self.listing,
        };

        PieceId::from_bytes(*blake3::keyed_hash(key, plain).as_bytes())
    }

    pub fn seal_onto(&self, into: &mut Vec<u8>, plain: &[u8], bound_to: &[u8]) -> Result<()> {
        seal_onto(&self.seal, into, plain, bound_to)
    }

    pub fn open(&self, sealed: Vec<u8>, bound_to: &[u8], object: Object) -> Result<Vec<u8>> {
        opened(&self.seal, sealed, bound_to).ok_or_else(|| object.is(Fault::Seal))
    }

    fn witness(&self, slot: &[u8]) -> [u8; WITNESS_LEN] {
        *blake3::keyed_hash(&self.witness, slot).as_bytes()
    }
}

impl SlotHeader {
    fn encoded(&self) -> Vec<u8> {
        let mut writer = Writer::default();

        writer.raw(&MAGIC_KEY_SLOT);
        writer.u16(FORMAT_VERSION);
        writer.raw(self.store_id.as_bytes());
        writer.raw(self.slot_id.as_bytes());
        writer.u8(match self.kind {
            SlotKind::Password => 1,
            SlotKind::Recovery => 2,
        });
        writer.raw(&self.salt);
        writer.u32(self.kdf.memory_kib);
        writer.u32(self.kdf.passes);
        writer.u32(self.kdf.lanes);
        writer.into_bytes()
    }

    fn of_a_password(&self, password: &Secret) -> Result<Zeroizing<[u8; KEY_LEN]>> {
        let mut key = Zeroizing::new([0; KEY_LEN]);
        let KdfParams {
            memory_kib,
            passes,
            lanes,
        } = self.kdf.checked()?;

        let params = Params::new(memory_kib, passes, lanes, Some(KEY_LEN))
            .map_err(|source| Error::KeyDerivation { source })?;

        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_into(password.reveal().as_bytes(), &self.salt, key.as_mut_slice())
            .map_err(|source| Error::KeyDerivation { source })?;
        Ok(key)
    }

    fn of_a_recovery_key(&self, recovery: &RecoveryKey) -> Zeroizing<[u8; KEY_LEN]> {
        let mut input = b"vde-keeping v1 recovery".to_vec();

        input.extend_from_slice(self.store_id.as_bytes());
        input.extend_from_slice(self.slot_id.as_bytes());
        input.extend_from_slice(&self.salt);
        Zeroizing::new(*blake3::keyed_hash(recovery.as_bytes(), &input).as_bytes())
    }
}

impl KeySlot {
    pub const LEN: usize = SLOT_HEADER_LEN + KEY_LEN + SEAL_LEN + WITNESS_LEN;

    pub fn of_a_password(
        store_id: StoreId,
        main: &MainKey,
        password: &Secret,
        kdf: KdfParams,
    ) -> Result<Self> {
        let header = SlotHeader {
            store_id,
            slot_id: SlotId::random()?,
            kind: SlotKind::Password,
            salt: random()?,
            kdf,
        };

        Self::wrapping(main, header, &*header.of_a_password(password)?)
    }

    pub fn of_a_recovery_key(
        store_id: StoreId,
        main: &MainKey,
        recovery: &RecoveryKey,
    ) -> Result<Self> {
        let header = SlotHeader {
            store_id,
            slot_id: SlotId::random()?,
            kind: SlotKind::Recovery,
            salt: random()?,
            kdf: KdfParams::NONE,
        };

        Self::wrapping(main, header, &header.of_a_recovery_key(recovery))
    }

    pub const fn id(&self) -> SlotId {
        self.header.slot_id
    }

    pub const fn kind(&self) -> SlotKind {
        self.header.kind
    }

    pub const fn store_id(&self) -> StoreId {
        self.header.store_id
    }

    pub fn encoded(&self) -> Vec<u8> {
        let mut bytes = self.witnessed();

        bytes.extend_from_slice(&self.witness);
        bytes
    }

    pub fn decoded(bytes: &[u8], named: SlotId) -> Result<Self> {
        let mut reader = Reader::new(bytes, Object::KeySlot);

        if reader.fixed::<8>()? != MAGIC_KEY_SLOT {
            return Err(reader.is(Fault::Magic));
        }

        let version = reader.u16()?;

        if version != FORMAT_VERSION {
            return Err(reader.is(Fault::Version { found: version }));
        }

        let store_id = StoreId::from_bytes(reader.fixed()?);
        let slot_id = SlotId::from_bytes(reader.fixed()?);

        if slot_id != named {
            return Err(reader.is(Fault::OtherId));
        }

        let kind = match reader.u8()? {
            1 => SlotKind::Password,
            2 => SlotKind::Recovery,
            found => return Err(reader.is(Fault::Tag { found })),
        };
        let header = SlotHeader {
            store_id,
            slot_id,
            kind,
            salt: reader.fixed()?,
            kdf: KdfParams {
                memory_kib: reader.u32()?,
                passes: reader.u32()?,
                lanes: reader.u32()?,
            },
        };
        let slot = Self {
            header,
            sealed: reader.fixed()?,
            witness: reader.fixed()?,
        };

        reader.ends()?;
        Ok(slot)
    }

    pub fn is_whole(&self, keys: &Keys) -> bool {
        self.header.store_id == keys.store_id && self.witness == keys.witness(&self.witnessed())
    }

    pub fn opened_by_password(&self, password: &Secret) -> Result<Option<MainKey>> {
        if self.header.kind != SlotKind::Password {
            return Ok(None);
        }

        Ok(self.unwrapped(&*self.header.of_a_password(password)?))
    }

    pub fn opened_by_recovery_key(&self, recovery: &RecoveryKey) -> Option<MainKey> {
        if self.header.kind != SlotKind::Recovery {
            return None;
        }

        self.unwrapped(&self.header.of_a_recovery_key(recovery))
    }

    fn wrapping(main: &MainKey, header: SlotHeader, key: &[u8; KEY_LEN]) -> Result<Self> {
        let mut sealed = Vec::with_capacity(KEY_LEN + SEAL_LEN);

        seal_onto(key, &mut sealed, main.0.as_slice(), &header.encoded())?;

        let mut slot = Self {
            header,
            sealed: sealed.try_into().map_err(|_| Error::EncryptionFailed)?,
            witness: [0; WITNESS_LEN],
        };

        slot.witness = main.derive(header.store_id).witness(&slot.witnessed());
        Ok(slot)
    }

    fn witnessed(&self) -> Vec<u8> {
        let mut bytes = self.header.encoded();

        bytes.extend_from_slice(&self.sealed);
        bytes
    }

    fn unwrapped(&self, key: &[u8; KEY_LEN]) -> Option<MainKey> {
        let plain = Zeroizing::new(opened(key, self.sealed.to_vec(), &self.header.encoded())?);
        let mut main = Zeroizing::new([0; KEY_LEN]);

        main.copy_from_slice(&plain);
        Some(MainKey(main))
    }
}

pub fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];

    getrandom::fill(&mut bytes).map_err(|source| Error::Randomness { source })?;
    Ok(bytes)
}

fn seal_onto(key: &[u8; KEY_LEN], into: &mut Vec<u8>, plain: &[u8], bound_to: &[u8]) -> Result<()> {
    let nonce = random::<NONCE_LEN>()?;

    into.extend_from_slice(&nonce);

    let begun = into.len();

    into.extend_from_slice(plain);

    let tag = XChaCha20Poly1305::new(key.into())
        .encrypt_inout_detached(
            &XNonce::from(nonce),
            bound_to,
            InOutBuf::from(&mut into[begun..]),
        )
        .map_err(|_| Error::EncryptionFailed)?;

    into.extend_from_slice(&tag);
    Ok(())
}

fn opened(key: &[u8; KEY_LEN], mut sealed: Vec<u8>, bound_to: &[u8]) -> Option<Vec<u8>> {
    let (nonce, rest) = sealed.split_first_chunk_mut::<NONCE_LEN>()?;
    let (held, tag) = rest.split_last_chunk_mut::<TAG_LEN>()?;
    let length = held.len();

    XChaCha20Poly1305::new(key.into())
        .decrypt_inout_detached(
            &XNonce::from(*nonce),
            bound_to,
            InOutBuf::from(held),
            &Tag::from(*tag),
        )
        .ok()?;
    sealed.copy_within(NONCE_LEN..NONCE_LEN + length, 0);
    sealed.truncate(length);
    Some(sealed)
}
