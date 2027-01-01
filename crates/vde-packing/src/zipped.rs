use std::{
    cell::{Cell, RefCell},
    io::{self, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    rc::Rc,
};

use aes::{
    Aes128, Aes192, Aes256,
    cipher::{BlockCipherEncrypt, KeyInit},
};
use hmac::{Hmac, Mac};
use jiff::{civil, tz::TimeZone};
use sha1::Sha1;
use vde_core::Secret;
use zeroize::{Zeroize, Zeroizing};
use zip::{CompressionMethod, ExtraField, ZipArchive, result::ZipError};

use crate::{
    apart::Teller,
    error::{Error, Result},
    names::{Splits, decoded, placed},
    streams::{Squeeze, squeezed},
    tree::{MOST_MEMORY, PIECE, Why},
    twice::StandIns,
    unpacking::{Listed, Reading, Sort},
    watching::Followed,
    whole::Whole,
};

const KIND_OF_MODE: u32 = 0o170_000;
const LINK_MODE: u32 = 0o120_000;
const FOLDER_MODE: u32 = 0o040_000;
const FILE_MODE: u32 = 0o100_000;
const RUNS: u32 = 0o111;
const LONGEST_TARGET: u64 = 4096;
const AES_EXTRA_ID: u16 = 0x9901;
const AES_AUTH_LEN: usize = 10;
const AES_VERIFY_LEN: usize = 2;
const AES_ITERATIONS: u32 = 1000;
const ZIP_CRYPTO_HEADER_LEN: usize = 12;

pub(crate) type Zipped<'a> = ZipArchive<Tallied<BufReader<Followed<'a, Whole>>>>;
type HmacSha1 = Hmac<Sha1>;

pub(crate) struct Tallied<R> {
    inner: R,
    tally: Rc<Tally>,
}

struct Tally {
    entries: Cell<u64>,
    most: Cell<u64>,
    name_ahead: Cell<usize>,
    stand_ins: Option<RefCell<StandIns>>,
}

pub(crate) enum Unopened {
    TooMany,
    Faulty(ZipError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AesStrength {
    Aes128,
    Aes192,
    Aes256,
}

enum AesCtrCipher {
    Aes128(Box<Aes128>),
    Aes192(Box<Aes192>),
    Aes256(Box<Aes256>),
}

struct AesCtr {
    cipher: AesCtrCipher,
    counter: u128,
    keystream: [u8; 16],
    used: usize,
}

struct AesZipReader<R> {
    raw: R,
    left: u64,
    ctr: AesCtr,
    mac: Option<HmacSha1>,
    verified: bool,
}

struct SharedAes<R>(Rc<RefCell<AesZipReader<R>>>);

struct VerifiedAes<R, D> {
    decoder: D,
    aes: Rc<RefCell<AesZipReader<R>>>,
}

struct ZipCryptoReader<R> {
    raw: R,
    keys: [u32; 3],
}

struct About {
    name: String,
    size: u64,
    packed_size: u64,
    changed: Option<i64>,
    runs: bool,
    sort: Sort,
    method: CompressionMethod,
    crc: u32,
    dos_time: u16,
    has_data_descriptor: bool,
    is_locked: bool,
    aes: Option<(u16, AesStrength)>,
}

struct Checked<R> {
    inner: R,
    seen: crc32fast::Hasher,
    wanted: u32,
}

#[derive(Debug, thiserror::Error)]
#[error("what came out of the ZIP archive is not what went in")]
struct Changed;

#[derive(Debug, thiserror::Error)]
#[error("the ZIP archive lists more than {most} files and folders")]
struct ListsTooMany {
    most: u64,
}

impl Tally {
    fn is_over(&self) -> bool {
        self.entries.get() > self.most.get()
    }

    fn knows_the_names(&self, buffer: &mut [u8]) {
        let is_a_name = self.name_ahead.take() == buffer.len() && !buffer.is_empty();

        if let Some(stand_ins) = self.stand_ins.as_ref().filter(|_| is_a_name) {
            stand_ins.borrow_mut().listed(buffer);
        }
    }
}

impl<R: Read> Read for Tallied<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.inner.read(buffer)
    }

    fn read_exact(&mut self, buffer: &mut [u8]) -> io::Result<()> {
        const ENTRY: &[u8] = b"PK\x01\x02";
        const ENTRY_LENGTH: usize = 46;

        self.inner.read_exact(buffer)?;
        self.tally.knows_the_names(buffer);

        if buffer.len() == ENTRY_LENGTH && buffer.starts_with(ENTRY) {
            let name_length = u16::from_le_bytes([buffer[28], buffer[29]]);

            self.tally.name_ahead.set(usize::from(name_length));
            self.tally.entries.update(|entries| entries + 1);

            if self.tally.is_over() {
                let most = self.tally.most.get();

                return Err(io::Error::other(ListsTooMany { most }));
            }
        }

        Ok(())
    }
}

impl<R: Seek> Seek for Tallied<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.inner.seek(to)
    }

    fn stream_position(&mut self) -> io::Result<u64> {
        self.inner.stream_position()
    }

    fn seek_relative(&mut self, by: i64) -> io::Result<()> {
        self.inner.seek_relative(by)
    }
}

impl AesStrength {
    const fn salt_len(self) -> usize {
        match self {
            Self::Aes128 => 8,
            Self::Aes192 => 12,
            Self::Aes256 => 16,
        }
    }

    const fn key_len(self) -> usize {
        match self {
            Self::Aes128 => 16,
            Self::Aes192 => 24,
            Self::Aes256 => 32,
        }
    }
}

impl AesCtr {
    fn new(strength: AesStrength, key: &[u8]) -> Option<Self> {
        let cipher = match strength {
            AesStrength::Aes128 => {
                AesCtrCipher::Aes128(Box::new(Aes128::new_from_slice(key).ok()?))
            }

            AesStrength::Aes192 => {
                AesCtrCipher::Aes192(Box::new(Aes192::new_from_slice(key).ok()?))
            }

            AesStrength::Aes256 => {
                AesCtrCipher::Aes256(Box::new(Aes256::new_from_slice(key).ok()?))
            }
        };

        Some(Self {
            cipher,
            counter: 1,
            keystream: [0; 16],
            used: 16,
        })
    }

    fn apply(&mut self, data: &mut [u8]) {
        for byte in data {
            if self.used == 16 {
                let mut block = aes::Block::from(self.counter.to_le_bytes());

                match &self.cipher {
                    AesCtrCipher::Aes128(cipher) => cipher.encrypt_block(&mut block),
                    AesCtrCipher::Aes192(cipher) => cipher.encrypt_block(&mut block),
                    AesCtrCipher::Aes256(cipher) => cipher.encrypt_block(&mut block),
                }

                self.keystream.copy_from_slice(&block);
                self.counter = self.counter.wrapping_add(1);
                self.used = 0;
            }

            *byte ^= self.keystream[self.used];
            self.used += 1;
        }
    }
}

impl Drop for AesCtr {
    fn drop(&mut self) {
        self.keystream.zeroize();
    }
}

impl<R> Drop for ZipCryptoReader<R> {
    fn drop(&mut self) {
        self.keys.zeroize();
    }
}

impl<R: Read> AesZipReader<R> {
    fn open(
        path: &Path,
        mut raw: R,
        compressed_size: u64,
        strength: AesStrength,
        password: &[u8],
    ) -> Result<Self> {
        let salt_len = strength.salt_len();
        let overhead = (salt_len + AES_VERIFY_LEN + AES_AUTH_LEN) as u64;
        let damaged = |source| Error::damaged(path, source);

        if compressed_size < overhead {
            return Err(damaged(io::Error::from(io::ErrorKind::UnexpectedEof)));
        }

        let mut salt = vec![0; salt_len];
        let mut verify = [0; AES_VERIFY_LEN];

        raw.read_exact(&mut salt).map_err(damaged)?;
        raw.read_exact(&mut verify).map_err(damaged)?;

        let key_len = strength.key_len();
        let mut derived = Zeroizing::new(vec![0; key_len * 2 + AES_VERIFY_LEN]);

        pbkdf2_hmac_sha1(password, &salt, AES_ITERATIONS, &mut derived);

        if !constant_time_eq(&derived[key_len * 2..], &verify) {
            return Err(Error::WrongPassword {
                path: path.to_path_buf(),
            });
        }

        let ctr = AesCtr::new(strength, &derived[..key_len])
            .ok_or_else(|| damaged(io::Error::from(io::ErrorKind::InvalidData)))?;
        let mac = HmacSha1::new_from_slice(&derived[key_len..key_len * 2])
            .map_err(|_| damaged(io::Error::from(io::ErrorKind::InvalidData)))?;

        Ok(Self {
            raw,
            left: compressed_size - overhead,
            ctr,
            mac: Some(mac),
            verified: false,
        })
    }

    fn finish_auth(&mut self) -> io::Result<()> {
        if self.verified {
            return Ok(());
        }

        let mut tail = [0; 1024];

        while self.left > 0 {
            let wanted = usize::try_from(self.left)
                .unwrap_or(usize::MAX)
                .min(tail.len());
            let read = self.raw.read(&mut tail[..wanted])?;

            if read == 0 {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
            }

            if let Some(mac) = &mut self.mac {
                mac.update(&tail[..read]);
            }

            self.left -= read as u64;
        }

        let mut auth = [0; AES_AUTH_LEN];

        self.raw.read_exact(&mut auth)?;

        let expected = self
            .mac
            .take()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, Changed))?
            .finalize()
            .into_bytes();

        self.verified = true;

        if !constant_time_eq(&expected[..AES_AUTH_LEN], &auth) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, Changed));
        }

        Ok(())
    }
}

impl<R: Read> Read for AesZipReader<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }

        if self.left == 0 {
            self.finish_auth()?;
            return Ok(0);
        }

        let wanted = usize::try_from(self.left)
            .unwrap_or(usize::MAX)
            .min(buffer.len());
        let read = self.raw.read(&mut buffer[..wanted])?;

        if read == 0 {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
        }

        if let Some(mac) = &mut self.mac {
            mac.update(&buffer[..read]);
        }

        self.ctr.apply(&mut buffer[..read]);
        self.left -= read as u64;

        if self.left == 0 {
            self.finish_auth()?;
        }

        Ok(read)
    }
}

impl<R: Read> Read for SharedAes<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.borrow_mut().read(buffer)
    }
}

impl<R: Read, D: Read> Read for VerifiedAes<R, D> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.decoder.read(buffer)?;

        if read == 0 && !buffer.is_empty() {
            self.aes.borrow_mut().finish_auth()?;
        }

        Ok(read)
    }
}

impl<R: Read> ZipCryptoReader<R> {
    fn open(path: &Path, mut raw: R, password: &[u8], check_byte: u8) -> Result<Self> {
        let mut keys = [0x1234_5678_u32, 0x2345_6789, 0x3456_7890];

        for byte in password {
            zip_crypto_update(&mut keys, *byte);
        }

        let mut header = [0; ZIP_CRYPTO_HEADER_LEN];

        raw.read_exact(&mut header)
            .map_err(|source| Error::damaged(path, source))?;

        for byte in &mut header {
            let plain = *byte ^ zip_crypto_byte(&keys);

            zip_crypto_update(&mut keys, plain);
            *byte = plain;
        }

        if header[ZIP_CRYPTO_HEADER_LEN - 1] != check_byte {
            return Err(Error::WrongPassword {
                path: path.to_path_buf(),
            });
        }

        Ok(Self { raw, keys })
    }
}

impl<R: Read> Read for ZipCryptoReader<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.raw.read(buffer)?;

        for byte in &mut buffer[..read] {
            let plain = *byte ^ zip_crypto_byte(&self.keys);

            zip_crypto_update(&mut self.keys, plain);
            *byte = plain;
        }

        Ok(read)
    }
}

impl<R: Read> Read for Checked<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buffer)?;

        self.seen.update(&buffer[..read]);

        if read == 0 && !buffer.is_empty() && self.seen.clone().finalize() != self.wanted {
            return Err(io::Error::new(io::ErrorKind::InvalidData, Changed));
        }

        Ok(read)
    }
}

pub(crate) fn end_of_the_directory(file: &mut (impl Read + Seek)) -> io::Result<Option<u64>> {
    const END: &[u8] = b"PK\x05\x06";
    const END_LENGTH: u64 = 22;
    const LONGEST_COMMENT: u64 = 65_535;
    const LOCATOR: &[u8] = b"PK\x06\x07";
    const LOCATOR_LENGTH: usize = 20;

    let length = file.seek(SeekFrom::End(0))?;
    let from = length.saturating_sub(END_LENGTH + LONGEST_COMMENT + LOCATOR_LENGTH as u64);
    let mut tail = Vec::new();

    file.seek(SeekFrom::Start(from))?;
    Read::by_ref(file)
        .take(length - from)
        .read_to_end(&mut tail)?;

    let Some(at) = (0..=tail.len().saturating_sub(END_LENGTH as usize))
        .rev()
        .find(|at| tail[*at..].starts_with(END) && tail.len() - at >= END_LENGTH as usize)
    else {
        return Ok(None);
    };
    let entries = u64::from(u16::from_le_bytes([tail[at + 10], tail[at + 11]]));

    let locator = at
        .checked_sub(LOCATOR_LENGTH)
        .filter(|locator| tail[*locator..].starts_with(LOCATOR));

    let Some(locator) = locator else {
        return Ok(Some(entries));
    };
    let mut held = [0; 8];

    held.copy_from_slice(&tail[locator + 8..locator + 16]);

    let mut record = [0; 40];

    file.seek(SeekFrom::Start(u64::from_le_bytes(held)))?;

    if file.read_exact(&mut record).is_err() {
        return Ok(Some(entries));
    }

    held.copy_from_slice(&record[32..40]);
    Ok(Some(entries.max(u64::from_le_bytes(held))))
}

pub(crate) fn list_each(
    path: &Path,
    file: Whole,
    reading: &Reading,
    each: &mut dyn FnMut(Listed) -> bool,
) -> Result<()> {
    let mut zip = opened(path, file, reading)?;

    for at in 0..zip.len() {
        if reading.watching.is_stopped() {
            return Err(Error::Stopped);
        }

        let about = about(path, &mut zip, at)?;

        let keep_going = each(Listed {
            name: PathBuf::from(about.name),
            size: about.size,
            packed_size: Some(about.packed_size),
            changed: about.changed,
            sort: about.sort,
            runs: about.runs,
            is_locked: about.is_locked,
        });

        if !keep_going {
            break;
        }
    }

    Ok(())
}

pub(crate) fn unpack(
    tree: &mut Teller,
    path: &Path,
    file: Whole,
    reading: &Reading,
    wanted: Option<&dyn Fn(&Path) -> bool>,
) -> Result<()> {
    let mut zip = opened(path, file, reading)?;

    let all: Vec<About> = (0..zip.len())
        .map(|at| about(path, &mut zip, at))
        .collect::<Result<_>>()?;

    let mut chosen = Vec::with_capacity(all.len());

    for (at, about) in all.iter().enumerate() {
        let unsafe_name = || Error::UnsafeName {
            path: path.to_path_buf(),
            name: about.name.clone(),
        };
        let Some(place) =
            placed(about.name.as_bytes(), Splits::AtBothSlashes).map_err(|_| unsafe_name())?
        else {
            if about.sort == Sort::Folder {
                continue;
            }

            return Err(unsafe_name());
        };

        if wanted.is_none_or(|pred| pred(&place)) {
            chosen.push((at, about, place));
        }
    }

    if reading.password.is_none() && chosen.iter().any(|(_, about, _)| about.is_locked) {
        return Err(Error::NeedsPassword {
            path: path.to_path_buf(),
        });
    }

    let whole = chosen
        .iter()
        .filter(|(_, about, _)| about.sort == Sort::File)
        .fold(0_u64, |whole, (_, about, _)| {
            whole.saturating_add(about.size)
        });

    reading.watching.expect(whole);

    for (at, about, place) in chosen {
        match about.sort {
            Sort::Folder => tree.folder(&place, about.changed)?,
            Sort::Other => tree.leave_out(&place, Why::Device)?,

            Sort::Link => {
                let is_zip_crypto = about.is_locked && about.aes.is_none();
                let mut target = Vec::new();

                entry_reader(path, &mut zip, at, about, reading)?
                    .take(LONGEST_TARGET)
                    .read_to_end(&mut target)
                    .map_err(|source| failed_to_read(path, is_zip_crypto, source))?;
                tree.link(place, target, about.changed)?;
            }

            Sort::File => {
                let is_zip_crypto = about.is_locked && about.aes.is_none();
                let source = entry_reader(path, &mut zip, at, about, reading)?;
                let mut source = Followed::counting(source, reading.watching);

                tree.file(&place, about.changed, about.runs, &mut source, &|source| {
                    failed_to_read(path, is_zip_crypto, source)
                })?;
            }
        }
    }

    Ok(())
}

pub(crate) fn read_entries(
    path: &Path,
    file: Whole,
    wanted: &dyn Fn(&Path) -> bool,
    reading: &Reading,
    most_per_file: u64,
    most_total: u64,
) -> Result<Vec<(PathBuf, Vec<u8>)>> {
    let mut zip = opened(path, file, reading)?;
    let mut left_total = most_total;
    let mut found = Vec::new();

    for at in 0..zip.len() {
        if reading.watching.is_stopped() {
            return Err(Error::Stopped);
        }

        let about = about(path, &mut zip, at)?;

        if about.sort != Sort::File {
            continue;
        }

        let Ok(Some(place)) = placed(about.name.as_bytes(), Splits::AtBothSlashes) else {
            continue;
        };

        if !wanted(&place) {
            continue;
        }

        let cap = most_per_file.min(left_total);

        if cap == 0 {
            break;
        }

        let is_zip_crypto = about.is_locked && about.aes.is_none();

        prove_untouched(path, &mut zip, at, &about, reading)?;

        let reader = entry_reader(path, &mut zip, at, &about, reading)?;
        let mut bytes = Vec::new();

        reader
            .take(cap)
            .read_to_end(&mut bytes)
            .map_err(|source| failed_to_read(path, is_zip_crypto, source))?;

        left_total = left_total.saturating_sub(bytes.len() as u64);
        found.push((place, bytes));
    }

    Ok(found)
}

pub(crate) fn test(path: &Path, file: Whole, reading: &Reading) -> Result<u64> {
    let mut zip = opened(path, file, reading)?;

    let all: Vec<About> = (0..zip.len())
        .map(|at| about(path, &mut zip, at))
        .collect::<Result<_>>()?;

    if reading.password.is_none() && all.iter().any(|about| about.is_locked) {
        return Err(Error::NeedsPassword {
            path: path.to_path_buf(),
        });
    }

    let whole = all
        .iter()
        .filter(|about| about.sort == Sort::File)
        .fold(0_u64, |whole, about| whole.saturating_add(about.size));

    reading.watching.expect(whole);

    let mut files = 0_u64;
    let mut scratch = vec![0; PIECE];

    for (at, about) in all.iter().enumerate() {
        if reading.watching.is_stopped() {
            return Err(Error::Stopped);
        }

        let unsafe_name = || Error::UnsafeName {
            path: path.to_path_buf(),
            name: about.name.clone(),
        };
        let place =
            placed(about.name.as_bytes(), Splits::AtBothSlashes).map_err(|_| unsafe_name())?;

        if place.is_none() && about.sort != Sort::Folder {
            return Err(unsafe_name());
        }

        if matches!(about.sort, Sort::File | Sort::Link) {
            let is_zip_crypto = about.is_locked && about.aes.is_none();
            let mut source = Followed::counting(
                entry_reader(path, &mut zip, at, about, reading)?,
                reading.watching,
            );

            loop {
                if reading.watching.is_stopped() {
                    return Err(Error::Stopped);
                }

                let read = source
                    .read(&mut scratch)
                    .map_err(|source| failed_to_read(path, is_zip_crypto, source))?;

                if read == 0 {
                    break;
                }
            }

            if about.sort == Sort::File {
                files += 1;
            }
        }
    }

    Ok(files)
}

pub(crate) fn prove_the_password<'a>(
    path: &Path,
    zip: &mut Zipped,
    reading: &Reading<'a>,
) -> Result<&'a Secret> {
    let password = reading.password.ok_or_else(|| Error::NeedsPassword {
        path: path.to_path_buf(),
    })?;
    let mut smallest: Option<(usize, About)> = None;

    for at in 0..zip.len() {
        let about = about(path, zip, at)?;
        let is_smaller = smallest
            .as_ref()
            .is_none_or(|(_, smallest)| about.packed_size < smallest.packed_size);

        if about.is_locked && matches!(about.sort, Sort::File | Sort::Link) && is_smaller {
            smallest = Some((at, about));
        }
    }

    if let Some((at, about)) = smallest {
        let is_zip_crypto = about.aes.is_none();

        io::copy(
            &mut entry_reader(path, zip, at, &about, reading)?,
            &mut io::sink(),
        )
        .map_err(|source| failed_to_read(path, is_zip_crypto, source))?;
    }

    Ok(password)
}

fn prove_untouched(
    path: &Path,
    zip: &mut Zipped,
    at: usize,
    about: &About,
    reading: &Reading,
) -> Result<()> {
    let (Some((_, strength)), Some(password)) = (about.aes, reading.password) else {
        return Ok(());
    };

    let raw = zip
        .by_index_raw(at)
        .map_err(|source| zip_fault(path, source))?;
    let mut sealed = AesZipReader::open(
        path,
        raw,
        about.packed_size,
        strength,
        password.reveal().as_bytes(),
    )?;

    io::copy(&mut sealed, &mut io::sink()).map_err(|source| Error::damaged(path, source))?;
    Ok(())
}

pub(crate) fn zip_fault(path: &Path, source: ZipError) -> Error {
    let path = path.to_path_buf();

    match source {
        ZipError::InvalidPassword => Error::WrongPassword { path },
        ZipError::CompressionMethodNotSupported(_) => Error::UnknownMethod { path },
        ZipError::UnsupportedArchive(ZipError::PASSWORD_REQUIRED) => Error::NeedsPassword { path },
        ZipError::UnsupportedArchive(_) => Error::UnknownMethod { path },
        source => Error::DamagedZip { path, source },
    }
}

pub(crate) fn with_at_most<R: Read + Seek>(
    most: u64,
    inner: R,
) -> std::result::Result<ZipArchive<Tallied<R>>, Unopened> {
    tallied(most, inner, None).map(|(zip, _)| zip)
}

fn tallied<R: Read + Seek>(
    most: u64,
    inner: R,
    stand_ins: Option<StandIns>,
) -> std::result::Result<(ZipArchive<Tallied<R>>, StandIns), Unopened> {
    let tally = Rc::new(Tally {
        entries: Cell::new(0),
        most: Cell::new(most),
        name_ahead: Cell::new(0),
        stand_ins: stand_ins.map(RefCell::new),
    });
    let tallied = Tallied {
        inner,
        tally: Rc::clone(&tally),
    };

    let zip = ZipArchive::new(tallied);

    if tally.is_over() {
        return Err(Unopened::TooMany);
    }

    tally.most.set(u64::MAX);

    let stand_ins = tally
        .stand_ins
        .as_ref()
        .map(RefCell::take)
        .unwrap_or_default();

    zip.map(|zip| (zip, stand_ins)).map_err(Unopened::Faulty)
}

pub(crate) fn opened<'a>(path: &Path, file: Whole, reading: &Reading<'a>) -> Result<Zipped<'a>> {
    opened_by(path, file, reading, None).map(|(zip, _)| zip)
}

pub(crate) fn opened_with_all_of_a_name<'a>(
    path: &Path,
    file: Whole,
    reading: &Reading<'a>,
) -> Result<(Zipped<'a>, StandIns)> {
    opened_by(path, file, reading, Some(StandIns::default()))
}

fn opened_by<'a>(
    path: &Path,
    mut file: Whole,
    reading: &Reading<'a>,
    stand_ins: Option<StandIns>,
) -> Result<(Zipped<'a>, StandIns)> {
    let entries = end_of_the_directory(&mut file)
        .and_then(|entries| file.seek(SeekFrom::Start(0)).map(|_| entries))
        .map_err(|source| Error::read(path, source))?;
    let most = reading.limits.most_entries;
    let too_many = || Error::TooMany {
        path: path.to_path_buf(),
        most,
    };

    if entries.is_some_and(|entries| entries > most) {
        return Err(too_many());
    }

    let followed = Followed::stoppable(file, reading.watching);

    tallied(most, BufReader::new(followed), stand_ins).map_err(|unopened| match unopened {
        Unopened::TooMany => too_many(),
        Unopened::Faulty(source) => zip_fault(path, source),
    })
}

fn about(path: &Path, zip: &mut Zipped, at: usize) -> Result<About> {
    const MARKED_AS_UTF8: u16 = 1 << 11;
    const DATA_DESCRIPTOR: u16 = 1 << 3;

    let entry = zip
        .by_index_raw(at)
        .map_err(|source| zip_fault(path, source))?;

    let flags = entry.flags().as_u16();
    let is_marked = flags & MARKED_AS_UTF8 != 0;
    let name = decoded(entry.name_raw(), is_marked);
    let mode = entry.unix_mode();
    let is_folder = name.ends_with(['/', '\\']);

    let sort = match mode.map_or(0, |mode| mode & KIND_OF_MODE) {
        _ if is_folder => Sort::Folder,
        FOLDER_MODE => Sort::Folder,
        LINK_MODE => Sort::Link,
        0 | FILE_MODE => Sort::File,
        _ => Sort::Other,
    };
    let kept = entry.extra_data_fields().find_map(|field| match field {
        ExtraField::ExtendedTimestamp(times) => times
            .mod_time()
            .map(|seconds| i64::from(seconds.cast_signed())),
        _ => None,
    });
    let modified = entry.last_modified();

    let changed = kept.or_else(|| modified.and_then(seconds_of));
    let dos_time = modified.as_ref().map_or(0, zip::DateTime::timepart);
    let aes = entry.extra_data().and_then(|extra| aes_extra(&extra));

    Ok(About {
        name,
        size: entry.size(),
        packed_size: entry.compressed_size(),
        changed,
        runs: mode.is_some_and(|mode| mode & RUNS != 0),
        sort,
        method: entry.compression(),
        crc: entry.crc32(),
        dos_time,
        has_data_descriptor: flags & DATA_DESCRIPTOR != 0,
        is_locked: entry.encrypted(),
        aes,
    })
}

fn aes_extra(mut extra: &[u8]) -> Option<(u16, AesStrength)> {
    while extra.len() >= 4 {
        let id = u16::from_le_bytes([extra[0], extra[1]]);
        let len = usize::from(u16::from_le_bytes([extra[2], extra[3]]));

        extra = &extra[4..];

        if extra.len() < len {
            return None;
        }

        let body = &extra[..len];

        extra = &extra[len..];

        if id == AES_EXTRA_ID && body.len() >= 7 && &body[2..4] == b"AE" {
            let version = u16::from_le_bytes([body[0], body[1]]);
            let strength = match body[4] {
                1 => AesStrength::Aes128,
                2 => AesStrength::Aes192,
                3 => AesStrength::Aes256,
                _ => return None,
            };

            return Some((version, strength));
        }
    }

    None
}

fn seconds_of(local: zip::DateTime) -> Option<i64> {
    let time = civil::DateTime::new(
        i16::try_from(local.year()).ok()?,
        i8::try_from(local.month()).ok()?,
        i8::try_from(local.day()).ok()?,
        i8::try_from(local.hour()).ok()?,
        i8::try_from(local.minute()).ok()?,
        i8::try_from(local.second()).ok()?,
        0,
    )
    .ok()?;

    Some(
        time.to_zoned_datetime(TimeZone::system())
            .ok()?
            .timestamp()
            .as_second(),
    )
}

fn failed_to_read(path: &Path, is_zip_crypto: bool, source: io::Error) -> Error {
    if is_zip_crypto && source.kind() != io::ErrorKind::OutOfMemory {
        return Error::WrongPassword {
            path: path.to_path_buf(),
        };
    }

    Error::damaged(path, source)
}

fn entry_reader<'z>(
    path: &'z Path,
    zip: &'z mut Zipped,
    at: usize,
    about: &About,
    reading: &Reading,
) -> Result<Box<dyn Read + 'z>> {
    let fault = |source| zip_fault(path, source);
    let method = about.method;
    let is_read_here = [
        CompressionMethod::LZMA,
        CompressionMethod::XZ,
        CompressionMethod::ZSTD,
    ]
    .contains(&method);

    if about.is_locked {
        let password = reading.password.ok_or_else(|| Error::NeedsPassword {
            path: path.to_path_buf(),
        })?;

        if !is_read_here {
            let entry = zip
                .by_index_decrypt(at, password.reveal().as_bytes())
                .map_err(fault)?;

            return Ok(Box::new(entry));
        }

        let raw = zip.by_index_raw(at).map_err(fault)?;

        if let Some((version, strength)) = about.aes {
            let aes = Rc::new(RefCell::new(AesZipReader::open(
                path,
                raw,
                about.packed_size,
                strength,
                password.reveal().as_bytes(),
            )?));
            let decoded = decode_here(path, method, SharedAes(Rc::clone(&aes)), about.size)?;

            let verified = VerifiedAes {
                decoder: decoded,
                aes,
            };

            if version == 2 {
                return Ok(Box::new(verified));
            }

            return Ok(Box::new(Checked {
                inner: verified,
                seen: crc32fast::Hasher::new(),
                wanted: about.crc,
            }));
        }

        let check_byte = if about.has_data_descriptor {
            (about.dos_time >> 8) as u8
        } else {
            (about.crc >> 24) as u8
        };
        let decrypted = ZipCryptoReader::open(path, raw, password.reveal().as_bytes(), check_byte)?;
        let decoded = decode_here(path, method, decrypted, about.size)?;

        return Ok(Box::new(Checked {
            inner: decoded,
            seen: crc32fast::Hasher::new(),
            wanted: about.crc,
        }));
    }

    if !is_read_here {
        return Ok(Box::new(zip.by_index(at).map_err(fault)?));
    }

    let raw = zip.by_index_raw(at).map_err(fault)?;
    let decoded = decode_here(path, method, raw, about.size)?;

    Ok(Box::new(Checked {
        inner: decoded,
        seen: crc32fast::Hasher::new(),
        wanted: about.crc,
    }))
}

fn decode_here<'z, R: Read + 'z>(
    path: &Path,
    method: CompressionMethod,
    raw: R,
    size: u64,
) -> Result<Box<dyn Read + 'z>> {
    let damaged = |source| Error::damaged(path, source);

    if method == CompressionMethod::LZMA {
        Ok(Box::new(lzma(path, raw, size)?))
    } else if method == CompressionMethod::XZ {
        squeezed(Squeeze::Xz, raw).map_err(damaged)
    } else {
        squeezed(Squeeze::Zstd, raw).map_err(damaged)
    }
}

fn lzma<R: Read>(path: &Path, mut raw: R, size: u64) -> Result<lzma_rust2::LzmaReader<R>> {
    let damaged = |source| Error::damaged(path, source);
    let mut header = [0; 9];

    raw.read_exact(&mut header).map_err(damaged)?;

    let [_, _, _, _, properties, dictionary @ ..] = header;
    let dictionary = u32::from_le_bytes(dictionary);

    let needed =
        lzma_rust2::lzma_get_memory_usage_by_props(dictionary, properties).map_err(damaged)?;

    if u64::from(needed) > MOST_MEMORY / 1024 {
        return Err(Error::TooMuchMemory {
            path: path.to_path_buf(),
        });
    }

    lzma_rust2::LzmaReader::new_with_props(raw, size, properties, dictionary, None).map_err(damaged)
}

fn pbkdf2_hmac_sha1(password: &[u8], salt: &[u8], iterations: u32, output: &mut [u8]) {
    const HASH_LEN: usize = 20;

    let Ok(base) = HmacSha1::new_from_slice(password) else {
        return;
    };

    for (block_index, chunk) in output.chunks_mut(HASH_LEN).enumerate() {
        let mut mac = base.clone();

        mac.update(salt);
        mac.update(&((block_index + 1) as u32).to_be_bytes());

        let mut u = Zeroizing::new([0; HASH_LEN]);

        u.copy_from_slice(&mac.finalize().into_bytes());

        let mut acc = u.clone();

        for _ in 1..iterations {
            let mut mac = base.clone();

            mac.update(&u[..]);
            u.copy_from_slice(&mac.finalize().into_bytes());

            for (dst, src) in acc.iter_mut().zip(u.iter()) {
                *dst ^= *src;
            }
        }

        chunk.copy_from_slice(&acc[..chunk.len()]);
    }
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }

    left.iter()
        .zip(right.iter())
        .fold(0_u8, |diff, (a, b)| diff | (a ^ b))
        == 0
}

fn zip_crypto_update(keys: &mut [u32; 3], byte: u8) {
    let crc = |state: u32, input: u8| {
        (0..8).fold(state ^ u32::from(input), |state, _| {
            (state >> 1) ^ (0xedb8_8320 * (state & 1))
        })
    };

    keys[0] = crc(keys[0], byte);
    keys[1] = keys[1]
        .wrapping_add(keys[0] & 0xff)
        .wrapping_mul(134_775_813)
        .wrapping_add(1);
    keys[2] = crc(keys[2], (keys[1] >> 24) as u8);
}

fn zip_crypto_byte(keys: &[u32; 3]) -> u8 {
    let mixed = (keys[2] | 2) & 0xffff;

    ((mixed * (mixed ^ 1)) >> 8) as u8
}
