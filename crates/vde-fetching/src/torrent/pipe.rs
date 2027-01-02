use std::{
    io,
    net::{SocketAddr, TcpStream},
    sync::Arc,
};

use crypto_bigint::{
    NonZero, Odd, U768,
    modular::{FixedMontyForm, FixedMontyParams},
};
use sha1::{Digest, Sha1};
use smol::{
    Async,
    io::{AsyncReadExt, AsyncWriteExt},
};

use super::{
    metainfo::{InfoHash, Name},
    utp::UtpStream,
};

const PRIME: U768 = U768::from_be_hex(
    "ffffffffffffffffc90fdaa22168c234c4c6628b80dc1cd129024e088a67cc74020bbea63b139b22514a08798e3404ddef9519b3cd3a431b302b0a6df25f14374fe1356d6d51c245e485b576625e7ec6f44c42e9a63a36210000000000090563",
);
const KEY: usize = 96;
const SECRET_BITS: u32 = 160;
const LONGEST_PADDING: usize = 512;
const PROTOCOL: &[u8; 20] = b"\x13BitTorrent protocol";
const HELLO: usize = 68;
const EXTENSIONS: usize = 25;
const VERSIONS: usize = 27;
const KNOWS_EXTENSIONS: u8 = 0x10;
const KNOWS_THE_NEWER_NAME: u8 = 0x10;
const ROOM: usize = 128 * 1024;
const PLAIN: u32 = 1;
const RC4: u32 = 2;

pub(crate) struct Rc4 {
    table: [u8; 256],
    i: u8,
    j: u8,
}

#[derive(Clone)]
pub(crate) enum Line {
    Tcp(Arc<Async<TcpStream>>),
    Utp(UtpStream),
}

impl Line {
    pub(crate) fn tcp(socket: Async<TcpStream>) -> Self {
        let _ = socket.get_ref().set_nodelay(true);

        Self::Tcp(Arc::new(socket))
    }

    pub(crate) const fn utp(stream: UtpStream) -> Self {
        Self::Utp(stream)
    }

    async fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Tcp(socket) => (&**socket).read(buf).await,
            Self::Utp(stream) => stream.read(buf).await,
        }
    }

    async fn write_all(&self, buf: &[u8]) -> io::Result<()> {
        match self {
            Self::Tcp(socket) => (&**socket).write_all(buf).await,
            Self::Utp(stream) => stream.write_all(buf).await,
        }
    }
}

pub(crate) struct Reader {
    line: Line,
    cipher: Option<Rc4>,
    room: Vec<u8>,
    start: usize,
    end: usize,
}

pub(crate) struct Writer {
    line: Line,
    cipher: Option<Rc4>,
}

pub(crate) struct Met {
    pub(crate) reader: Reader,
    pub(crate) writer: Writer,
    pub(crate) info_hash: InfoHash,
    pub(crate) their_id: [u8; 20],
    pub(crate) speaks_extensions: bool,
    pub(crate) is_encrypted: bool,
    knows_the_newer_name: bool,
}

struct Keys {
    secret: U768,
    public: [u8; KEY],
}

impl Rc4 {
    fn new(key: &[u8]) -> Self {
        let mut table: [u8; 256] = std::array::from_fn(|place| place as u8);
        let mut j = 0_u8;

        for i in 0..256 {
            j = j.wrapping_add(table[i]).wrapping_add(key[i % key.len()]);
            table.swap(i, usize::from(j));
        }

        Self { table, i: 0, j: 0 }
    }

    fn for_sharing(name: &[u8], secret: &[u8], info_hash: &InfoHash) -> Self {
        let mut cipher = Self::new(&hash(&[name, secret, info_hash]));

        cipher.apply(&mut [0; 1024]);
        cipher
    }

    fn apply(&mut self, bytes: &mut [u8]) {
        for byte in bytes {
            self.i = self.i.wrapping_add(1);

            let one = self.table[usize::from(self.i)];

            self.j = self.j.wrapping_add(one);

            let other = self.table[usize::from(self.j)];

            self.table[usize::from(self.i)] = other;
            self.table[usize::from(self.j)] = one;
            *byte ^= self.table[usize::from(one.wrapping_add(other))];
        }
    }
}

impl Keys {
    fn new() -> Option<Self> {
        let mut wide = [0; KEY];

        getrandom::fill(&mut wide[KEY - 20..]).ok()?;

        let secret = U768::from_be_slice(&wide);

        Some(Self {
            public: raised(&U768::from_u8(2), &secret)?,
            secret,
        })
    }

    fn shared(&self, theirs: &[u8; KEY]) -> Option<[u8; KEY]> {
        let prime = NonZero::new(PRIME).into_option()?;
        let theirs = U768::from_be_slice(theirs).rem(&prime);

        if theirs <= U768::from_u8(1) {
            return None;
        }

        raised(&theirs, &self.secret)
    }
}

impl Reader {
    pub(crate) async fn need(&mut self, count: usize) -> io::Result<&[u8]> {
        if count > self.room.len() {
            self.room.resize(count, 0);
        }

        while self.end - self.start < count {
            if self.start > 0 && self.room.len() - self.start < count.max(ROOM / 2) {
                self.room.copy_within(self.start..self.end, 0);
                self.end -= self.start;
                self.start = 0;
            }

            let read = self.line.read(&mut self.room[self.end..]).await?;

            if read == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }

            if let Some(cipher) = &mut self.cipher {
                cipher.apply(&mut self.room[self.end..self.end + read]);
            }

            self.end += read;
        }

        Ok(&self.room[self.start..self.start + count])
    }

    pub(crate) fn used(&mut self, count: usize) {
        self.start += count;

        if self.start >= self.end {
            self.start = 0;
            self.end = 0;
        }
    }

    async fn take<const COUNT: usize>(&mut self) -> io::Result<[u8; COUNT]> {
        let mut taken = [0; COUNT];

        taken.copy_from_slice(self.need(COUNT).await?);
        self.used(COUNT);

        Ok(taken)
    }

    async fn find(&mut self, mark: &[u8], within: usize) -> io::Result<()> {
        for _ in 0..=within {
            if self.need(mark.len()).await? == mark {
                self.used(mark.len());

                return Ok(());
            }

            self.used(1);
        }

        Err(io::ErrorKind::InvalidData.into())
    }

    fn decipher(&mut self, mut cipher: Rc4) {
        cipher.apply(&mut self.room[self.start..self.end]);
        self.cipher = Some(cipher);
    }
}

impl Writer {
    pub(crate) async fn write(&mut self, bytes: &mut [u8]) -> io::Result<()> {
        if let Some(cipher) = &mut self.cipher {
            cipher.apply(bytes);
        }

        self.line.write_all(bytes).await
    }
}

pub(crate) async fn connect(address: SocketAddr) -> io::Result<Async<TcpStream>> {
    Async::<TcpStream>::connect(address).await
}

pub(crate) async fn meet(
    line: Line,
    name: &Name,
    own_id: &[u8; 20],
    encrypted: bool,
) -> io::Result<Met> {
    let (mut reader, mut writer) = halves(line);
    let mut own = hello(name, own_id);

    if encrypted {
        greet(&mut reader, &mut writer, &name.hash, &own).await?;
    } else {
        writer.write(&mut own).await?;
    }

    let met = known(reader, writer).await?;

    if met.info_hash == name.hash || Some(met.info_hash) == name.newer {
        Ok(met)
    } else {
        Err(io::ErrorKind::InvalidData.into())
    }
}

pub(crate) async fn welcome(line: Line, shared: &[Name], own_id: &[u8; 20]) -> io::Result<Met> {
    let (mut reader, mut writer) = halves(line);

    if reader.need(PROTOCOL.len()).await? != PROTOCOL {
        answer(&mut reader, &mut writer, shared).await?;
    }

    let mut met = known(reader, writer).await?;

    let name = shared
        .iter()
        .find(|name| name.hash == met.info_hash)
        .ok_or(io::ErrorKind::NotFound)?;
    let agreed = match name.newer {
        Some(hash) if met.knows_the_newer_name => Name { hash, newer: None },
        _ => *name,
    };

    met.info_hash = agreed.hash;
    met.writer.write(&mut hello(&agreed, own_id)).await?;

    Ok(met)
}

fn hello(name: &Name, own_id: &[u8; 20]) -> [u8; HELLO] {
    let mut hello = [0; HELLO];

    hello[..20].copy_from_slice(PROTOCOL);
    hello[EXTENSIONS] = KNOWS_EXTENSIONS;

    if name.newer.is_some() {
        hello[VERSIONS] = KNOWS_THE_NEWER_NAME;
    }

    hello[28..48].copy_from_slice(&name.hash);
    hello[48..].copy_from_slice(own_id);
    hello
}

fn halves(line: Line) -> (Reader, Writer) {
    (
        Reader {
            line: line.clone(),
            cipher: None,
            room: vec![0; ROOM],
            start: 0,
            end: 0,
        },
        Writer { line, cipher: None },
    )
}

async fn known(mut reader: Reader, writer: Writer) -> io::Result<Met> {
    let hello = reader.take::<HELLO>().await?;

    if &hello[..20] != PROTOCOL {
        return Err(io::ErrorKind::InvalidData.into());
    }

    let twenty = |from: usize| std::array::from_fn(|place| hello[from + place]);

    Ok(Met {
        is_encrypted: writer.cipher.is_some(),
        info_hash: twenty(28),
        their_id: twenty(48),
        speaks_extensions: hello[EXTENSIONS] & KNOWS_EXTENSIONS != 0,
        knows_the_newer_name: hello[VERSIONS] & KNOWS_THE_NEWER_NAME != 0,
        reader,
        writer,
    })
}

async fn greet(
    reader: &mut Reader,
    writer: &mut Writer,
    info_hash: &InfoHash,
    first: &[u8],
) -> io::Result<()> {
    let keys = Keys::new().ok_or_else(broken)?;

    writer.write(&mut padded(&keys.public)).await?;

    let secret = keys
        .shared(&reader.take::<KEY>().await?)
        .ok_or_else(broken)?;
    let mut message = hash(&[b"req1", &secret]).to_vec();

    message.extend_from_slice(&masked(&secret, info_hash));

    let mut outward = Rc4::for_sharing(b"keyA", &secret, info_hash);
    let mut offer = vec![0; 8];

    offer.extend_from_slice(&RC4.to_be_bytes());
    offer.extend_from_slice(&[0, 0]);
    offer.extend_from_slice(&(first.len() as u16).to_be_bytes());
    offer.extend_from_slice(first);
    outward.apply(&mut offer);
    message.extend_from_slice(&offer);
    writer.write(&mut message).await?;

    let mut mark = [0; 8];

    Rc4::for_sharing(b"keyB", &secret, info_hash).apply(&mut mark);

    for passed in 0..=LONGEST_PADDING {
        if reader.need(mark.len()).await? == mark {
            break;
        }

        if passed == LONGEST_PADDING {
            return Err(broken());
        }

        reader.used(1);
    }

    reader.decipher(Rc4::for_sharing(b"keyB", &secret, info_hash));
    reader.take::<8>().await?;

    let chosen = u32::from_be_bytes(reader.take().await?);
    let padding = usize::from(u16::from_be_bytes(reader.take().await?));

    if chosen != RC4 || padding > LONGEST_PADDING {
        return Err(broken());
    }

    reader.need(padding).await?;
    reader.used(padding);
    writer.cipher = Some(outward);

    Ok(())
}

async fn answer(reader: &mut Reader, writer: &mut Writer, shared: &[Name]) -> io::Result<()> {
    let theirs = reader.take::<KEY>().await?;
    let keys = Keys::new().ok_or_else(broken)?;

    let secret = keys.shared(&theirs).ok_or_else(broken)?;

    writer.write(&mut padded(&keys.public)).await?;
    reader
        .find(&hash(&[b"req1", &secret]), LONGEST_PADDING)
        .await?;

    let asked = reader.take::<20>().await?;
    let info_hash = shared
        .iter()
        .map(|name| &name.hash)
        .find(|info_hash| masked(&secret, info_hash) == asked)
        .ok_or_else(broken)?;

    reader.decipher(Rc4::for_sharing(b"keyA", &secret, info_hash));

    if reader.take::<8>().await? != [0; 8] {
        return Err(broken());
    }

    let offered = u32::from_be_bytes(reader.take().await?);
    let padding = usize::from(u16::from_be_bytes(reader.take().await?));

    if padding > LONGEST_PADDING || offered & (RC4 | PLAIN) == 0 {
        return Err(broken());
    }

    reader.need(padding).await?;
    reader.used(padding);

    let first = usize::from(u16::from_be_bytes(reader.take().await?));
    let chosen = if offered & RC4 == 0 { PLAIN } else { RC4 };
    let mut reply = vec![0; 8];

    reply.extend_from_slice(&chosen.to_be_bytes());
    reply.extend_from_slice(&[0, 0]);
    writer.cipher = Some(Rc4::for_sharing(b"keyB", &secret, info_hash));
    writer.write(&mut reply).await?;

    if chosen == PLAIN {
        reader.need(first).await?;

        if reader.end - reader.start > first {
            return Err(broken());
        }

        reader.cipher = None;
        writer.cipher = None;
    }

    Ok(())
}

fn broken() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn masked(secret: &[u8], info_hash: &InfoHash) -> [u8; 20] {
    let one = hash(&[b"req2", info_hash]);
    let other = hash(&[b"req3", secret]);

    std::array::from_fn(|place| one[place] ^ other[place])
}

fn padded(key: &[u8; KEY]) -> Vec<u8> {
    let mut length = [0; 2];

    let _ = getrandom::fill(&mut length);
    let length = usize::from(u16::from_be_bytes(length)) % LONGEST_PADDING;
    let mut message = key.to_vec();

    message.resize(KEY + length, 0);

    let _ = getrandom::fill(&mut message[KEY..]);

    message
}

fn raised(base: &U768, by: &U768) -> Option<[u8; KEY]> {
    let field = FixedMontyParams::new(Odd::new(PRIME).into_option()?);
    let raised = FixedMontyForm::new(base, &field)
        .pow_bounded_exp(by, SECRET_BITS)
        .retrieve();
    let mut bytes = [0; KEY];

    bytes.copy_from_slice(raised.to_be_bytes().as_ref());

    Some(bytes)
}

fn hash(parts: &[&[u8]]) -> [u8; 20] {
    let mut hasher = Sha1::new();

    for part in parts {
        hasher.update(part);
    }

    hasher.finalize().into()
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn the_cipher_gives_what_the_standard_shows() {
        let mut bytes = *b"Plaintext";

        Rc4::new(b"Key").apply(&mut bytes);

        assert_eq!(
            bytes,
            [0xbb, 0xf3, 0x16, 0xe8, 0xd9, 0x40, 0xaf, 0x0a, 0xd3]
        );
    }

    const OLD: Name = Name {
        hash: [1; 20],
        newer: None,
    };
    const BOTH: Name = Name {
        hash: [2; 20],
        newer: Some([3; 20]),
    };
    const NEW: Name = Name {
        hash: [3; 20],
        newer: None,
    };

    fn listening(shared: &'static [Name]) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let address = listener.local_addr().expect("an address");

        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                smol::block_on(async {
                    let socket = Async::new(stream).expect("a socket");

                    if let Ok(mut met) = welcome(Line::tcp(socket), shared, &[9; 20]).await
                        && let Ok(mut said) = met.reader.take::<5>().await
                    {
                        met.writer.write(&mut said).await.expect("sent");
                    }
                });
            }
        });

        address
    }

    async fn met_as(address: SocketAddr, name: Name, encrypted: bool) -> io::Result<Met> {
        meet(
            Line::tcp(connect(address).await?),
            &name,
            &[8; 20],
            encrypted,
        )
        .await
    }

    #[test]
    fn two_people_meet_encrypted_or_open_and_only_for_what_both_share() {
        let address = listening(&[OLD, NEW]);

        for encrypted in [true, false] {
            smol::block_on(async {
                let mut met = met_as(address, NEW, encrypted).await.expect("a meeting");

                assert_eq!(met.is_encrypted, encrypted);
                assert_eq!(met.their_id, [9; 20]);

                met.writer
                    .write(&mut b"hello".to_vec())
                    .await
                    .expect("sent");

                assert_eq!(&met.reader.take::<5>().await.expect("an echo"), b"hello");

                let unknown = Name {
                    hash: [4; 20],
                    newer: None,
                };

                assert!(met_as(address, unknown, encrypted).await.is_err());
            });
        }
    }

    #[test]
    fn who_knows_both_names_of_a_torrent_goes_over_to_the_newer_one() {
        const ONLY_THE_OLDER: Name = Name {
            hash: BOTH.hash,
            newer: None,
        };

        let knows_both = listening(&[BOTH, NEW]);
        let knows_the_older = listening(&[ONLY_THE_OLDER]);

        for encrypted in [true, false] {
            smol::block_on(async {
                let agreed = |address, name| async move {
                    met_as(address, name, encrypted)
                        .await
                        .expect("a meeting")
                        .info_hash
                };

                assert_eq!(agreed(knows_both, BOTH).await, NEW.hash);
                assert_eq!(agreed(knows_both, ONLY_THE_OLDER).await, BOTH.hash);
                assert_eq!(agreed(knows_both, NEW).await, NEW.hash);
                assert_eq!(agreed(knows_the_older, BOTH).await, BOTH.hash);
            });
        }
    }
}
