use std::{fs, os::unix::fs::PermissionsExt, path::Path, sync::Arc};

use vde_packing::Level;

use crate::{
    bounds::{MOST_IN_A_PACK, MOST_IN_A_PIECE},
    catalogue::Catalogue,
    check::{CheckOptions, ContentCheck, check},
    glob::Glob,
    ids::{ClaimId, IndexId, PackId, RetireId, SlotId, SnapshotId, StoreId},
    keys::{KeySlot, Keys, MainKey, PieceKind},
    listing::{Node, Sort, Time, decoded},
    looking::range_of,
    memory::MemoryStore,
    pack::{PieceRef, read_header},
    packer::Packer,
    pieces::Pieces,
    records::{Claim, Index, Retirement, Retirements, SnapshotData, SnapshotSummary},
    recovery::RecoveryKey,
    restore::{OverwritePolicy, RestoreOptions, restore_tree},
    sealed::{Sealed, decoded_config, encoded_config, unsqueezed},
    store::{ObjectPath, Store},
    wire::{Reader, Writer},
};

const STORE: StoreId = StoreId::from_bytes([1; 16]);
const NAMED: [u8; 16] = [2; 16];
const AFTER_THE_VERSION: usize = 10;
const PIECE_OF_DATA: &[u8] = b"a piece that is there";

fn keys() -> Keys {
    MainKey::of_bytes([3; 32]).derive(STORE)
}

pub fn anything_is_read_without_harm(bytes: &[u8], scratch: &Path) -> bool {
    let Some((&first, bytes)) = bytes.split_first() else {
        return false;
    };
    let keys = keys();

    match first % 14 {
        0 => decoded_config(bytes).is_ok(),

        1 => KeySlot::decoded(bytes, SlotId::from_bytes(named_at(26, bytes))).is_ok_and(|slot| {
            assert_eq!(slot.encoded(), bytes);
            slot.is_whole(&keys)
        }),

        2 => std::str::from_utf8(bytes)
            .ok()
            .and_then(|text| RecoveryKey::parse(text).ok())
            .is_some_and(|key| RecoveryKey::parse(&key.printable()).is_ok_and(|same| same == key)),

        3 => is_matched(bytes),
        4 => is_unsqueezed(bytes),
        5 => is_read::<Index>(bytes, &keys, IndexId::from_bytes(NAMED)),
        6 => is_read::<SnapshotData>(bytes, &keys, SnapshotId::from_bytes(NAMED)),
        7 => is_read::<Claim>(bytes, &keys, ClaimId::from_bytes(NAMED)),
        8 => is_read::<Retirement>(bytes, &keys, RetireId::from_bytes(NAMED)),
        9 => is_a_listing(bytes),
        10 => is_a_pack(bytes, &keys),
        11 => is_an_index_of_what_is_there(bytes, &keys),
        12 => is_a_tree(bytes, &keys, scratch),
        _ => is_a_store(bytes, &keys),
    }
}

fn named_at(at: usize, bytes: &[u8]) -> [u8; 16] {
    bytes
        .get(at..)
        .and_then(|bytes| bytes.first_chunk())
        .copied()
        .unwrap_or(NAMED)
}

fn is_matched(bytes: &[u8]) -> bool {
    const LONGEST: usize = 300;

    let mut parts = bytes.splitn(2, |&byte| byte == 0);

    let pattern = parts.next().unwrap_or_default();
    let text = parts.next().unwrap_or_default();

    Glob::parse(&pattern[..pattern.len().min(LONGEST)])
        .is_some_and(|glob| glob.matches(&text[..text.len().min(LONGEST)]))
}

fn is_unsqueezed(bytes: &[u8]) -> bool {
    const MOST: usize = 64 << 10;

    unsqueezed(bytes, MOST).is_some_and(|plain| {
        assert!(plain.len() <= MOST);
        true
    })
}

fn is_read<T: Sealed>(bytes: &[u8], keys: &Keys, id: T::Id) -> bool {
    let mut reader = Reader::new(bytes, T::OBJECT);

    let Ok(read) = T::read(&mut reader) else {
        return false;
    };

    if reader.ends().is_err() {
        return false;
    }

    assert_eq!(written(&read), bytes);

    let sealed = read.sealed(keys, id).expect("what was read can be sealed");
    let again = T::opened(&sealed, keys, id).expect("what was sealed can be opened");

    assert_eq!(written(&again), bytes);
    true
}

fn written<T: Sealed>(value: &T) -> Vec<u8> {
    let mut writer = Writer::default();

    value.written(&mut writer);
    writer.into_bytes()
}

fn is_a_listing(bytes: &[u8]) -> bool {
    let Ok(nodes) = decoded(bytes) else {
        return false;
    };
    let mut writer = Writer::default();

    for node in &nodes {
        node.written(&mut writer);
    }

    assert_eq!(writer.into_bytes(), bytes);
    !nodes.is_empty()
}

fn is_a_pack(bytes: &[u8], keys: &Keys) -> bool {
    let store = MemoryStore::new();
    let id = PackId::from_bytes(named_at(AFTER_THE_VERSION, bytes));

    store.replace(&ObjectPath::pack(id), bytes.to_vec());

    let pieces = Pieces::load(&store, keys).expect("a spoilt pack is passed over");

    reads_all(&pieces);
    read_header(&store, keys, id, bytes.len() as u64).is_ok()
}

fn is_an_index_of_what_is_there(bytes: &[u8], keys: &Keys) -> bool {
    let Ok(index) = Index::read(&mut Reader::new(bytes, Index::OBJECT)) else {
        return false;
    };
    let sizes: usize = index.packs.iter().map(|pack| pack.size as usize).sum();

    if sizes > MOST_IN_A_PACK {
        return false;
    }

    let store = MemoryStore::new();

    for pack in &index.packs {
        store.replace(&ObjectPath::pack(pack.id), vec![0; pack.size as usize]);
    }

    index
        .put(&store, keys, IndexId::from_bytes(NAMED))
        .expect("an index that was read can be put");

    let pieces = Pieces::load(&store, keys).expect("an index that was put can be read");
    let catalogue = pieces.catalogue();

    reads_all(&pieces);
    Index::parts(catalogue.records(|_| true));
    catalogue
        .entries()
        .iter()
        .for_each(|entry| _ = catalogue.stored_bytes_of(entry));
    !index.packs.is_empty()
}

fn reads_all<S: Store + ?Sized>(pieces: &Pieces<'_, S>) {
    const ENOUGH: usize = 64;

    let catalogue: Arc<Catalogue> = pieces.catalogue();

    for entry in catalogue.entries().iter().take(ENOUGH) {
        let _ = pieces.held_by(&catalogue, entry, catalogue.frame_of(entry).kind);
    }
}

fn is_a_tree(bytes: &[u8], keys: &Keys, scratch: &Path) -> bool {
    const SAID: u64 = 2000;

    let listing = &bytes[..bytes.len().min(MOST_IN_A_PIECE)];

    if listing.is_empty() {
        return false;
    }

    let store = MemoryStore::new();
    let packer = Packer::new(&store, keys, Level::Fast, Arc::default(), None)
        .expect("random bytes are there");
    let put = |kind, plain: &[u8]| -> PieceRef {
        packer
            .keeps(kind, plain)
            .expect("a store in memory takes everything")
    };

    put(PieceKind::Data, PIECE_OF_DATA);

    let top = Node {
        name: b"top".to_vec(),
        sort: Sort::Folder {
            listing: vec![put(PieceKind::Listing, listing)],
        },
        mode: 0o700,
        uid: 0,
        gid: 0,
        mtime: Time::default(),
        atime: Time::default(),
        ctime: Time::default(),
        inode: 0,
        flags: 0,
        attributes: Vec::new(),
    };

    packer
        .finishes()
        .expect("a store in memory takes everything");

    let snapshot = SnapshotData {
        created_at_ns: 0,
        finished_at_ns: 0,
        computer: [0; 16],
        hostname: Vec::new(),
        root: b"/".to_vec(),
        parent: None,
        tags: Vec::new(),
        summary: SnapshotSummary {
            files_count: SAID,
            ..SnapshotSummary::default()
        },
        top: top.clone(),
    };

    store.replace(&ObjectPath::config(), encoded_config(STORE));
    snapshot
        .put(&store, keys, SnapshotId::from_bytes(NAMED))
        .expect("a store in memory takes everything");
    is_checked(&store, keys);

    let pieces = Pieces::load(&store, keys).expect("the store was just made");

    for node in decoded(listing).unwrap_or_default() {
        if let Sort::File { size, .. } = node.sort {
            for offset in [0, size / 2, size.saturating_sub(1), u64::MAX] {
                let _ = range_of(&pieces, &node, Path::new("a"), offset, 1000);
            }
        }
    }

    comes_back_beneath(&pieces, &snapshot, scratch)
}

fn comes_back_beneath<S: Store + ?Sized>(
    pieces: &Pieces<'_, S>,
    snapshot: &SnapshotData,
    scratch: &Path,
) -> bool {
    let within = scratch.join("within");
    let back = within.join("back");

    fs::create_dir_all(&back).expect("the scratch folder can be written to");

    let report = restore_tree(
        pieces,
        snapshot,
        &back,
        &RestoreOptions {
            overwrite: OverwritePolicy::Overwrite,
            ..RestoreOptions::default()
        },
    );

    let names: Vec<_> = fs::read_dir(&within)
        .expect("the scratch folder is still there")
        .map(|entry| entry.expect("it can be listed").file_name())
        .collect();

    assert_eq!(names, ["back"]);

    clears(&within);
    report.is_ok_and(|report| report.is_whole())
}

fn clears(folder: &Path) {
    let _ = fs::set_permissions(folder, fs::Permissions::from_mode(0o700));

    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_type().is_ok_and(|sort| sort.is_dir()) {
            clears(&entry.path());
        } else {
            let _ = fs::remove_file(entry.path());
        }
    }

    let _ = fs::remove_dir(folder);
}

fn is_checked(store: &MemoryStore, keys: &Keys) -> bool {
    let options = CheckOptions {
        content: ContentCheck::All,
        sample: None,
    };

    check(store, keys, &options)
        .expect("a spoilt store is reported and not failed over")
        .is_ok()
}

fn is_a_store(bytes: &[u8], keys: &Keys) -> bool {
    const KINDS: usize = 5;

    let store = MemoryStore::new();
    let mut reader = Reader::new(bytes, Index::OBJECT);

    store.replace(&ObjectPath::config(), encoded_config(STORE));

    while let Ok(kind) = reader.u8()
        && let Ok(bytes) = reader.bytes(MOST_IN_A_PACK)
    {
        let name = named_at(AFTER_THE_VERSION, bytes);

        let path = match usize::from(kind) % KINDS {
            0 => ObjectPath::pack(PackId::from_bytes(name)),
            1 => ObjectPath::index(IndexId::from_bytes(name)),
            2 => ObjectPath::snapshot(SnapshotId::from_bytes(name)),
            3 => ObjectPath::claim(ClaimId::from_bytes(name)),
            _ => ObjectPath::retirement(RetireId::from_bytes(name)),
        };

        store.replace(&path, bytes.to_vec());
    }

    Retirements::read(&store, keys).expect("spoilt retirements are passed over");
    is_checked(&store, keys)
}

#[cfg(test)]
mod tests {
    use std::{env, path::PathBuf};

    use vde_packing::zstd_compressed;

    use super::*;
    use crate::{
        backup::{self, BackupOptions},
        listing::Span,
    };

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("vde-keeping-{name}-{}", std::process::id()));

            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            clears(&self.0);
        }
    }

    fn seeds(folder: &Path) -> Vec<(String, Vec<u8>)> {
        let keys = keys();
        let store = MemoryStore::new();
        let src = folder.join("src");

        fs::create_dir_all(src.join("letters/old")).unwrap();
        fs::write(src.join("letters/one.txt"), "dear reader\n".repeat(300)).unwrap();
        fs::write(src.join("letters/old/two.txt"), "yours\n").unwrap();
        fs::write(src.join("empty"), "").unwrap();
        fs::hard_link(src.join("letters/one.txt"), src.join("same")).unwrap();
        std::os::unix::fs::symlink("letters/one.txt", src.join("link")).unwrap();

        let report = backup::run(
            &store,
            &keys,
            &src,
            &BackupOptions {
                threads: 1,
                use_btrfs_snapshot: false,
                hostname: Some(b"a-computer".to_vec()),
                recorded_root: Some(b"/home".to_vec()),
                ..BackupOptions::default()
            },
        )
        .unwrap();
        let snapshot = SnapshotData {
            computer: NAMED,
            ..SnapshotData::got(&store, &keys, report.snapshot_id).unwrap()
        };

        store
            .delete(&ObjectPath::snapshot(report.snapshot_id))
            .unwrap();
        snapshot.put(&store, &keys, report.snapshot_id).unwrap();

        let index = Index::got(&store, &keys, IndexId::listed(&store).unwrap()[0]).unwrap();
        let pieces = Pieces::load(&store, &keys).unwrap();

        let Sort::Folder { listing } = &snapshot.top.sort else {
            panic!("the top is a folder");
        };

        let listing = pieces.piece(PieceKind::Listing, listing[0]).unwrap();
        let there = PieceRef {
            id: keys.piece_id(PieceKind::Data, PIECE_OF_DATA),
            len: PIECE_OF_DATA.len() as u32,
        };
        let mut tree = Writer::default();

        for mut node in decoded(&listing).unwrap() {
            node.sort = match node.sort {
                Sort::Folder { .. } => Sort::Folder {
                    listing: Vec::new(),
                },
                Sort::File { link, .. } => Sort::File {
                    size: 4_000_000_000 + u64::from(there.len),
                    link,
                    spans: vec![Span::Hole { len: 4_000_000_000 }, Span::Piece(there)],
                },
                other => other,
            };
            node.written(&mut tree);
        }

        let claim = Claim {
            started_at_ns: 1,
            beat_at_ns: 2,
            seen: vec![RetireId::from_bytes(NAMED)],
        };
        let retirement = Retirement {
            marked_at_ns: 1,
            not_before_ns: 2,
            packs: vec![index.packs[0].id],
            indexes: vec![IndexId::from_bytes(NAMED)],
        };
        let slot = KeySlot::of_a_recovery_key(
            STORE,
            &MainKey::of_bytes([3; 32]),
            &RecoveryKey::random().unwrap(),
        )
        .unwrap();
        let recovery = RecoveryKey::random().unwrap().printable();
        let objects = store.objects();
        let mut whole = Writer::default();

        for (path, bytes) in &objects {
            let kind = ["packs/", "indexes/", "snapshots/"]
                .iter()
                .position(|folder| path.as_str().starts_with(folder))
                .unwrap();

            whole.u8(kind as u8);
            whole.bytes(bytes);
        }

        let pack = objects
            .iter()
            .find(|(path, _)| path.as_str().starts_with("packs/"))
            .map(|(_, bytes)| bytes.clone())
            .unwrap();
        let glob = b"**/[a-z]*.t?t\0letters/one.txt".to_vec();
        let squeezed = zstd_compressed(&[7; 3000], Level::Normal);

        [
            ("config", encoded_config(STORE)),
            ("key-slot", slot.encoded()),
            ("recovery-key", recovery.as_bytes().to_vec()),
            ("glob", glob),
            ("squeezed", squeezed),
            ("index", written(&index)),
            ("snapshot", written(&snapshot)),
            ("claim", written(&claim)),
            ("retirement", written(&retirement)),
            ("listing", listing),
            ("pack", pack),
            ("index-of-packs", written(&index)),
            ("tree", tree.into_bytes()),
            ("store", whole.into_bytes()),
        ]
        .into_iter()
        .zip(0..)
        .map(|((name, bytes), first)| (name.to_owned(), [vec![first], bytes].concat()))
        .collect()
    }

    #[test]
    fn what_a_real_store_holds_is_read_at_every_place() {
        let folder = Folder::new("seeds");

        for (name, seed) in seeds(&folder.0) {
            assert!(anything_is_read_without_harm(&seed, &folder.0), "{name}");

            if let Ok(into) = env::var("VDE_KEEPING_SEEDS") {
                fs::write(Path::new(&into).join(&name), &seed).unwrap();
            }

            for at in 0..seed.len().min(300) {
                let mut spoilt = seed.clone();

                spoilt[at] ^= 1 << (at % 8);
                anything_is_read_without_harm(&spoilt, &folder.0);
                anything_is_read_without_harm(&seed[..at], &folder.0);
            }
        }
    }

    #[test]
    fn the_seeds_kept_for_fuzzing_are_still_read() {
        let folder = Folder::new("kept-seeds");
        let seeds = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fuzz/seeds/keeping");

        for seed in fs::read_dir(seeds).unwrap() {
            let seed = seed.unwrap().path();

            assert!(
                anything_is_read_without_harm(&fs::read(&seed).unwrap(), &folder.0),
                "{}",
                seed.display()
            );
        }
    }
}
