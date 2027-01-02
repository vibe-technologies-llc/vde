use std::collections::HashSet;

use crate::{
    bounds::{LONGEST_NAME, LONGEST_PATH, MOST_IN_AN_OBJECT, MOST_PIECES_IN_AN_INDEX, MOST_TAGS},
    error::{Error, Fault, Object, Result},
    ids::{ClaimId, IndexId, PackId, RetireId, SnapshotId},
    keys::Keys,
    listing::Node,
    pack::PackRecord,
    sealed::Sealed,
    store::{ObjectPath, Store},
    wire::{Reader, Writer},
};

const ID_LEN: usize = 16;

pub struct Index {
    pub packs: Vec<PackRecord>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SnapshotSummary {
    pub files_count: u64,
    pub dirs_count: u64,
    pub others_count: u64,
    pub logical_bytes: u64,
    pub new_stored_bytes: u64,
    pub changed_while_reading_count: u64,
    pub unreadable_count: u64,
    pub used_btrfs_snapshot: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotData {
    pub created_at_ns: i64,
    pub finished_at_ns: i64,
    pub computer: [u8; 16],
    pub hostname: Vec<u8>,
    pub root: Vec<u8>,
    pub parent: Option<SnapshotId>,
    pub tags: Vec<String>,
    pub summary: SnapshotSummary,
    pub(crate) top: Node,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claim {
    pub started_at_ns: i64,
    pub beat_at_ns: i64,
    pub seen: Vec<RetireId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Retirement {
    pub marked_at_ns: i64,
    pub not_before_ns: i64,
    pub packs: Vec<PackId>,
    pub indexes: Vec<IndexId>,
}

pub struct Retirements {
    pub all: Vec<(RetireId, Retirement)>,
    pub doomed: HashSet<PackId>,
    pub superseded: HashSet<IndexId>,
    pub unreadable: Vec<RetireId>,
}

impl SnapshotSummary {
    pub const fn entries(&self) -> u64 {
        self.files_count
            .saturating_add(self.dirs_count)
            .saturating_add(self.others_count)
    }
}

impl SnapshotData {
    pub(crate) fn is_of_the_same_series(&self, other: &Self) -> bool {
        (self.computer, &self.hostname, &self.root)
            == (other.computer, &other.hostname, &other.root)
    }
}

impl Index {
    pub fn parts(packs: Vec<PackRecord>) -> Vec<Self> {
        let mut parts = Vec::new();
        let mut part = Vec::new();
        let (mut pieces, mut length) = (0, 0);

        for pack in packs {
            let after = pieces + pack.pieces.len();
            let longer = length + pack.wire_len();

            if !part.is_empty()
                && (after > MOST_PIECES_IN_AN_INDEX || longer > MOST_IN_AN_OBJECT / 2)
            {
                parts.push(Self {
                    packs: std::mem::take(&mut part),
                });
                (pieces, length) = (0, 0);
            }

            pieces += pack.pieces.len();
            length += pack.wire_len();
            part.push(pack);
        }

        if !part.is_empty() {
            parts.push(Self { packs: part });
        }

        parts
    }
}

impl Sealed for Index {
    type Id = IndexId;

    const MAGIC: [u8; 8] = *b"VDEKIDX\0";
    const TAG: u8 = 3;
    const OBJECT: Object = Object::Index;

    fn path(id: IndexId) -> ObjectPath {
        ObjectPath::index(id)
    }

    fn bytes_of(id: &IndexId) -> &[u8; 16] {
        id.as_bytes()
    }

    fn written(&self, writer: &mut Writer) {
        writer.count(self.packs.len());

        for pack in &self.packs {
            writer.raw(pack.id.as_bytes());
            writer.u32(pack.size);
            pack.written(writer);
        }
    }

    fn read(reader: &mut Reader<'_>) -> Result<Self> {
        const LEAST_OF_A_PACK: usize = ID_LEN + 12;

        let count = reader.count(LEAST_OF_A_PACK, MOST_IN_AN_OBJECT)?;
        let packs = (0..count)
            .map(|_| {
                let id = PackId::from_bytes(reader.fixed()?);
                let size = reader.u32()?;

                PackRecord::read(reader, id, size)
            })
            .collect::<Result<_>>()?;

        Ok(Self { packs })
    }
}

impl Sealed for SnapshotData {
    type Id = SnapshotId;

    const MAGIC: [u8; 8] = *b"VDEKSNP\0";
    const TAG: u8 = 4;
    const OBJECT: Object = Object::Snapshot;

    fn path(id: SnapshotId) -> ObjectPath {
        ObjectPath::snapshot(id)
    }

    fn bytes_of(id: &SnapshotId) -> &[u8; 16] {
        id.as_bytes()
    }

    fn written(&self, writer: &mut Writer) {
        writer.i64(self.created_at_ns);
        writer.i64(self.finished_at_ns);
        writer.raw(&self.computer);
        writer.bytes(&self.hostname);
        writer.bytes(&self.root);
        writer.u8(u8::from(self.parent.is_some()));

        if let Some(parent) = self.parent {
            writer.raw(parent.as_bytes());
        }

        writer.count(self.tags.len());

        for tag in &self.tags {
            writer.bytes(tag.as_bytes());
        }

        for count in [
            self.summary.files_count,
            self.summary.dirs_count,
            self.summary.others_count,
            self.summary.logical_bytes,
            self.summary.new_stored_bytes,
            self.summary.changed_while_reading_count,
            self.summary.unreadable_count,
        ] {
            writer.u64(count);
        }

        writer.u8(u8::from(self.summary.used_btrfs_snapshot));
        self.top.written(writer);
    }

    fn read(reader: &mut Reader<'_>) -> Result<Self> {
        let created_at_ns = reader.i64()?;
        let finished_at_ns = reader.i64()?;
        let computer = reader.fixed()?;
        let hostname = reader.bytes(LONGEST_NAME)?.to_vec();
        let root = reader.bytes(LONGEST_PATH)?.to_vec();
        let parent = if reader.flag()? {
            Some(SnapshotId::from_bytes(reader.fixed()?))
        } else {
            None
        };
        let tag_count = reader.count(4, MOST_TAGS)?;
        let tags = (0..tag_count)
            .map(|_| {
                let tag = reader.bytes(LONGEST_NAME)?;

                String::from_utf8(tag.to_vec()).map_err(|_| reader.is(Fault::Text))
            })
            .collect::<Result<_>>()?;
        let summary = SnapshotSummary {
            files_count: reader.u64()?,
            dirs_count: reader.u64()?,
            others_count: reader.u64()?,
            logical_bytes: reader.u64()?,
            new_stored_bytes: reader.u64()?,
            changed_while_reading_count: reader.u64()?,
            unreadable_count: reader.u64()?,
            used_btrfs_snapshot: reader.flag()?,
        };

        Ok(Self {
            created_at_ns,
            finished_at_ns,
            computer,
            hostname,
            root,
            parent,
            tags,
            summary,
            top: Node::read(reader)?,
        })
    }
}

impl Sealed for Claim {
    type Id = ClaimId;

    const MAGIC: [u8; 8] = *b"VDEKCLM\0";
    const TAG: u8 = 5;
    const OBJECT: Object = Object::Claim;

    fn path(id: ClaimId) -> ObjectPath {
        ObjectPath::claim(id)
    }

    fn bytes_of(id: &ClaimId) -> &[u8; 16] {
        id.as_bytes()
    }

    fn written(&self, writer: &mut Writer) {
        writer.i64(self.started_at_ns);
        writer.i64(self.beat_at_ns);
        writer.count(self.seen.len());

        for id in &self.seen {
            writer.raw(id.as_bytes());
        }
    }

    fn read(reader: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            started_at_ns: reader.i64()?,
            beat_at_ns: reader.i64()?,
            seen: read_ids(reader)?
                .into_iter()
                .map(RetireId::from_bytes)
                .collect(),
        })
    }
}

impl Sealed for Retirement {
    type Id = RetireId;

    const MAGIC: [u8; 8] = *b"VDEKRET\0";
    const TAG: u8 = 6;
    const OBJECT: Object = Object::Retirement;

    fn path(id: RetireId) -> ObjectPath {
        ObjectPath::retirement(id)
    }

    fn bytes_of(id: &RetireId) -> &[u8; 16] {
        id.as_bytes()
    }

    fn written(&self, writer: &mut Writer) {
        writer.i64(self.marked_at_ns);
        writer.i64(self.not_before_ns);
        writer.count(self.packs.len());

        for id in &self.packs {
            writer.raw(id.as_bytes());
        }

        writer.count(self.indexes.len());

        for id in &self.indexes {
            writer.raw(id.as_bytes());
        }
    }

    fn read(reader: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            marked_at_ns: reader.i64()?,
            not_before_ns: reader.i64()?,
            packs: read_ids(reader)?
                .into_iter()
                .map(PackId::from_bytes)
                .collect(),
            indexes: read_ids(reader)?
                .into_iter()
                .map(IndexId::from_bytes)
                .collect(),
        })
    }
}

impl Retirements {
    pub fn read<S: Store + ?Sized>(store: &S, keys: &Keys) -> Result<Self> {
        let mut read = Self {
            all: Vec::new(),
            doomed: HashSet::new(),
            superseded: HashSet::new(),
            unreadable: Vec::new(),
        };

        for id in RetireId::listed(store)? {
            match Retirement::got(store, keys, id) {
                Ok(retirement) => {
                    read.doomed.extend(&retirement.packs);
                    read.superseded.extend(&retirement.indexes);
                    read.all.push((id, retirement));
                }

                Err(Error::ObjectNotFound { .. }) => {}
                Err(error) if error.is_of_the_contents() => read.unreadable.push(id),
                Err(error) => return Err(error),
            }
        }

        Ok(read)
    }

    pub fn ids(&self) -> Vec<RetireId> {
        self.all.iter().map(|(id, _)| *id).collect()
    }
}

fn read_ids(reader: &mut Reader<'_>) -> Result<Vec<[u8; ID_LEN]>> {
    let count = reader.count(ID_LEN, MOST_IN_AN_OBJECT)?;

    (0..count).map(|_| reader.fixed()).collect()
}
