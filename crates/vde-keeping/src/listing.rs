use crate::{
    bounds::{
        LONGEST_ATTRIBUTE, LONGEST_NAME, LONGEST_PATH, MOST_ATTRIBUTES, MOST_IN_A_LISTING,
        MOST_IN_A_PIECE,
    },
    error::{Fault, Object, Result},
    ids::PieceId,
    pack::PieceRef,
    wire::{Reader, Writer},
};

const REF_LEN: usize = 36;
const SPAN_LEN: usize = 9;
const ATTRIBUTE_LEN: usize = 8;

pub type Attributes = Vec<(Vec<u8>, Vec<u8>)>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Time {
    pub sec: i64,
    pub nsec: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Span {
    Piece(PieceRef),
    Hole { len: u64 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sort {
    File {
        size: u64,
        link: u64,
        spans: Vec<Span>,
    },
    Folder {
        listing: Vec<PieceRef>,
    },
    Symlink {
        target: Vec<u8>,
    },
    Fifo,
    CharDevice {
        major: u32,
        minor: u32,
    },
    BlockDevice {
        major: u32,
        minor: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub name: Vec<u8>,
    pub sort: Sort,
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
    pub mtime: Time,
    pub atime: Time,
    pub ctime: Time,
    pub inode: u64,
    pub flags: u32,
    pub attributes: Attributes,
}

impl Span {
    pub const fn len(&self) -> u64 {
        match self {
            Self::Piece(piece) => piece.len as u64,
            Self::Hole { len } => *len,
        }
    }
}

impl Node {
    pub const CHANGED_WHILE_READ: u32 = 1;
    pub const TOO_FRESH_TO_TELL: u32 = 2;

    pub const fn is_settled(&self) -> bool {
        self.flags & (Self::CHANGED_WHILE_READ | Self::TOO_FRESH_TO_TELL) == 0
    }

    pub const fn has_changed_while_read(&self) -> bool {
        self.flags & Self::CHANGED_WHILE_READ != 0
    }

    pub fn written(&self, writer: &mut Writer) {
        writer.bytes(&self.name);

        match &self.sort {
            Sort::File { size, link, spans } => {
                writer.u8(0);
                writer.u64(*size);
                writer.u64(*link);
                writer.count(spans.len());

                for span in spans {
                    match span {
                        Span::Piece(piece) => {
                            writer.u8(0);
                            written_ref(writer, piece);
                        }

                        Span::Hole { len } => {
                            writer.u8(1);
                            writer.u64(*len);
                        }
                    }
                }
            }

            Sort::Folder { listing } => {
                writer.u8(1);
                writer.count(listing.len());

                for piece in listing {
                    written_ref(writer, piece);
                }
            }

            Sort::Symlink { target } => {
                writer.u8(2);
                writer.bytes(target);
            }

            Sort::Fifo => writer.u8(3),

            Sort::CharDevice { major, minor } => {
                writer.u8(4);
                writer.u32(*major);
                writer.u32(*minor);
            }

            Sort::BlockDevice { major, minor } => {
                writer.u8(5);
                writer.u32(*major);
                writer.u32(*minor);
            }
        }

        writer.u32(self.mode);
        writer.u32(self.uid);
        writer.u32(self.gid);

        for time in [self.mtime, self.ctime, self.atime] {
            writer.i64(time.sec);
            writer.u32(time.nsec);
        }

        writer.u64(self.inode);
        writer.u32(self.flags);
        writer.count(self.attributes.len());

        for (name, value) in &self.attributes {
            writer.bytes(name);
            writer.bytes(value);
        }
    }

    pub fn read(reader: &mut Reader<'_>) -> Result<Self> {
        let name = reader.bytes(LONGEST_NAME)?.to_vec();

        if !is_a_name(&name) {
            return Err(reader.is(Fault::Name));
        }

        Ok(Self {
            name,
            sort: read_sort(reader)?,
            mode: reader.u32()?,
            uid: reader.u32()?,
            gid: reader.u32()?,
            mtime: read_time(reader)?,
            ctime: read_time(reader)?,
            atime: read_time(reader)?,
            inode: reader.u64()?,
            flags: reader.u32()?,
            attributes: read_attributes(reader)?,
        })
    }
}

pub fn is_a_name(name: &[u8]) -> bool {
    !name.is_empty()
        && name.len() <= LONGEST_NAME
        && name != b"."
        && name != b".."
        && !name.contains(&b'/')
        && !name.contains(&0)
}

pub fn decoded(bytes: &[u8]) -> Result<Vec<Node>> {
    let mut reader = Reader::new(bytes, Object::Listing);
    let mut nodes: Vec<Node> = Vec::new();

    while !reader.is_at_the_end() {
        let node = Node::read(&mut reader)?;

        if nodes.last().is_some_and(|before| before.name >= node.name) {
            return Err(reader.is(Fault::Order));
        }

        nodes.push(node);
    }

    Ok(nodes)
}

pub fn found<'a>(nodes: &'a [Node], name: &[u8]) -> Option<&'a Node> {
    nodes
        .binary_search_by(|node| node.name.as_slice().cmp(name))
        .ok()
        .map(|at| &nodes[at])
}

fn written_ref(writer: &mut Writer, piece: &PieceRef) {
    writer.raw(piece.id.as_bytes());
    writer.u32(piece.len);
}

fn read_ref(reader: &mut Reader<'_>) -> Result<PieceRef> {
    let piece = PieceRef {
        id: PieceId::from_bytes(reader.fixed()?),
        len: reader.u32()?,
    };

    if piece.len == 0 || piece.len as usize > MOST_IN_A_PIECE {
        return Err(reader.is(Fault::Spans));
    }

    Ok(piece)
}

fn read_sort(reader: &mut Reader<'_>) -> Result<Sort> {
    Ok(match reader.u8()? {
        0 => {
            let size = reader.u64()?;
            let link = reader.u64()?;
            let count = reader.count(SPAN_LEN, MOST_IN_A_LISTING as usize)?;
            let mut spans = Vec::new();
            let mut sum = 0_u64;

            for _ in 0..count {
                let span = match reader.u8()? {
                    0 => Span::Piece(read_ref(reader)?),
                    1 => Span::Hole { len: reader.u64()? },
                    found => return Err(reader.is(Fault::Tag { found })),
                };

                sum = sum
                    .checked_add(span.len())
                    .filter(|_| span.len() > 0)
                    .ok_or_else(|| reader.is(Fault::Spans))?;
                spans.push(span);
            }

            if sum != size {
                return Err(reader.is(Fault::Spans));
            }

            Sort::File { size, link, spans }
        }

        1 => {
            let count = reader.count(REF_LEN, MOST_IN_A_LISTING as usize)?;
            let listing: Vec<PieceRef> = (0..count)
                .map(|_| read_ref(reader))
                .collect::<Result<_>>()?;
            let length: u64 = listing.iter().map(|piece| u64::from(piece.len)).sum();

            if length > MOST_IN_A_LISTING {
                return Err(reader.is(Fault::Limit {
                    found: length,
                    limit: MOST_IN_A_LISTING,
                }));
            }

            Sort::Folder { listing }
        }

        2 => Sort::Symlink {
            target: reader.bytes(LONGEST_PATH)?.to_vec(),
        },

        3 => Sort::Fifo,

        4 => Sort::CharDevice {
            major: reader.u32()?,
            minor: reader.u32()?,
        },

        5 => Sort::BlockDevice {
            major: reader.u32()?,
            minor: reader.u32()?,
        },

        found => return Err(reader.is(Fault::Tag { found })),
    })
}

fn read_time(reader: &mut Reader<'_>) -> Result<Time> {
    const A_SECOND: u32 = 1_000_000_000;

    let time = Time {
        sec: reader.i64()?,
        nsec: reader.u32()?,
    };

    if time.nsec >= A_SECOND {
        return Err(reader.is(Fault::Time));
    }

    Ok(time)
}

fn read_attributes(reader: &mut Reader<'_>) -> Result<Attributes> {
    let count = reader.count(ATTRIBUTE_LEN, MOST_ATTRIBUTES)?;
    let mut attributes = Attributes::new();

    for _ in 0..count {
        let name = reader.bytes(LONGEST_NAME)?.to_vec();
        let value = reader.bytes(LONGEST_ATTRIBUTE)?.to_vec();

        if name.is_empty() || name.contains(&0) {
            return Err(reader.is(Fault::Name));
        }

        attributes.push((name, value));
    }

    Ok(attributes)
}
