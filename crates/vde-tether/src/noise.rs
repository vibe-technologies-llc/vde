use chacha20poly1305::{
    ChaCha20Poly1305, KeyInit as _,
    aead::{AeadInOut as _, Nonce},
};
use curve25519_dalek::MontgomeryPoint;
use snow::{
    Error,
    params::{CipherChoice, DHChoice, HashChoice},
    resolvers::{BoxedCryptoResolver, CryptoResolver, DefaultResolver},
    types::{Cipher, Dh, Hash, Random},
};
use zeroize::{Zeroize as _, Zeroizing};

use crate::keys::KEY;

const TAG: usize = 16;

struct Wiped(DefaultResolver);

#[derive(Default)]
struct Curve {
    private: Zeroizing<[u8; KEY]>,
    public: [u8; KEY],
}

#[derive(Default)]
struct Seal {
    key: Zeroizing<[u8; KEY]>,
}

pub(crate) fn wiped() -> BoxedCryptoResolver {
    Box::new(Wiped(DefaultResolver))
}

impl CryptoResolver for Wiped {
    fn resolve_rng(&self) -> Option<Box<dyn Random>> {
        self.0.resolve_rng()
    }

    fn resolve_dh(&self, choice: &DHChoice) -> Option<Box<dyn Dh>> {
        match choice {
            DHChoice::Curve25519 => Some(Box::new(Curve::default())),
            _ => None,
        }
    }

    fn resolve_hash(&self, choice: &HashChoice) -> Option<Box<dyn Hash>> {
        self.0.resolve_hash(choice)
    }

    fn resolve_cipher(&self, choice: &CipherChoice) -> Option<Box<dyn Cipher>> {
        match choice {
            CipherChoice::ChaChaPoly => Some(Box::new(Seal::default())),
            _ => None,
        }
    }
}

impl Curve {
    fn take_up(&mut self) {
        self.public = MontgomeryPoint::mul_base_clamped(*self.private).to_bytes();
    }
}

impl Dh for Curve {
    fn name(&self) -> &'static str {
        "25519"
    }

    fn pub_len(&self) -> usize {
        KEY
    }

    fn priv_len(&self) -> usize {
        KEY
    }

    fn set(&mut self, private: &[u8]) {
        self.private.copy_from_slice(private);
        self.take_up();
    }

    fn generate(&mut self, chance: &mut dyn Random) -> Result<(), Error> {
        chance.try_fill_bytes(self.private.as_mut_slice())?;
        self.take_up();
        Ok(())
    }

    fn pubkey(&self) -> &[u8] {
        &self.public
    }

    fn privkey(&self) -> &[u8] {
        self.private.as_slice()
    }

    fn dh(&self, public: &[u8], out: &mut [u8]) -> Result<(), Error> {
        let public = public.first_chunk::<KEY>().ok_or(Error::Dh)?;
        let mut shared = MontgomeryPoint(*public)
            .mul_clamped(*self.private)
            .to_bytes();

        let leads_nowhere = shared.iter().fold(0, |all, byte| all | byte) == 0;

        out.get_mut(..KEY)
            .ok_or(Error::Dh)?
            .copy_from_slice(&shared);
        shared.zeroize();

        if leads_nowhere {
            return Err(Error::Dh);
        }

        Ok(())
    }
}

impl Seal {
    fn cipher(&self) -> ChaCha20Poly1305 {
        ChaCha20Poly1305::new((&*self.key).into())
    }

    fn nonce(count: u64) -> Nonce<ChaCha20Poly1305> {
        let mut nonce = [0; 12];

        nonce[4..].copy_from_slice(&count.to_le_bytes());
        nonce.into()
    }
}

impl Cipher for Seal {
    fn name(&self) -> &'static str {
        "ChaChaPoly"
    }

    fn set(&mut self, key: &[u8; KEY]) {
        self.key.copy_from_slice(key);
    }

    fn encrypt(&self, count: u64, beside: &[u8], plain: &[u8], out: &mut [u8]) -> usize {
        let (body, rest) = out.split_at_mut(plain.len());

        body.copy_from_slice(plain);

        let tag = self
            .cipher()
            .encrypt_inout_detached(&Self::nonce(count), beside, body.into())
            .expect("a record is far shorter than the cipher allows");

        rest[..TAG].copy_from_slice(&tag);
        plain.len() + TAG
    }

    fn decrypt(
        &self,
        count: u64,
        beside: &[u8],
        sealed: &[u8],
        out: &mut [u8],
    ) -> Result<usize, Error> {
        let (body, tag) = sealed.split_last_chunk::<TAG>().ok_or(Error::Decrypt)?;
        let plain = out.get_mut(..body.len()).ok_or(Error::Decrypt)?;

        plain.copy_from_slice(body);
        self.cipher()
            .decrypt_inout_detached(&Self::nonce(count), beside, plain.into(), tag.into())
            .map_err(|_| Error::Decrypt)?;
        Ok(body.len())
    }
}
