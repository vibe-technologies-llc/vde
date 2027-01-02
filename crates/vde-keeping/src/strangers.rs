use std::{fs, path::PathBuf, sync::Arc, time::Instant};

use vde_packing::{Level, zstd_compressed};

use crate::{
    Error, MemoryStore, Store,
    bounds::{DEEPEST, MOST_PIECES_IN_AN_INDEX},
    catalogue::Catalogue,
    check::{CheckOptions, ContentCheck, check},
    error::Fault,
    ids::{PackId, PieceId, SnapshotId, StoreId},
    keys::{Keys, MainKey, PieceKind},
    listing::{Node, Sort, Span, Time},
    pack::{FrameRecord, PackRecord, PieceRef},
    packer::{Packer, index_written},
    pieces::Pieces,
    records::{Index, Retirements, SnapshotData, SnapshotSummary},
    restore::{OverwritePolicy, RestoreFault, RestoreOptions, RestoreReport, restore_tree},
    sealed::{Sealed, encoded_config, unsqueezed},
    store::ObjectPath,
    wire::Writer,
};

const A_LISTING_PIECE: usize = 200_000;

struct Stranger {
    store: MemoryStore,
    keys: Keys,
    folder: PathBuf,
}

impl Drop for Stranger {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Stranger {
    fn new() -> Self {
        let store_id = StoreId::random().unwrap();
        let store = MemoryStore::new();

        store
            .put(&ObjectPath::config(), &encoded_config(store_id))
            .unwrap();

        Self {
            store,
            keys: MainKey::random().unwrap().derive(store_id),
            folder: std::env::temp_dir().join(format!("vde-keeping-stranger-{store_id}")),
        }
    }

    fn puts(&self, kind: PieceKind, plain: &[u8]) -> PieceRef {
        let piece = PieceRef {
            id: self.keys.piece_id(kind, plain),
            len: plain.len() as u32,
        };

        self.puts_as(kind, piece, plain);
        piece
    }

    fn puts_as(&self, kind: PieceKind, piece: PieceRef, plain: &[u8]) {
        let packer =
            Packer::new(&self.store, &self.keys, Level::Fast, Arc::default(), None).unwrap();

        packer.carries(kind, piece, plain).unwrap();
        packer.finishes().unwrap();
    }

    fn folder(&self, name: &[u8], nodes: &[Node]) -> Node {
        let mut writer = Writer::default();

        for node in nodes {
            node.written(&mut writer);
        }

        let listing = writer
            .into_bytes()
            .chunks(A_LISTING_PIECE)
            .map(|plain| self.puts(PieceKind::Listing, plain))
            .collect();

        node(name, Sort::Folder { listing })
    }

    fn file(&self, name: &[u8], plain: &[u8]) -> Node {
        let spans = match plain {
            [] => Vec::new(),
            plain => vec![Span::Piece(self.puts(PieceKind::Data, plain))],
        };

        node(
            name,
            Sort::File {
                size: plain.len() as u64,
                link: 0,
                spans,
            },
        )
    }

    fn restores(&self, top: Node, entries: u64) -> crate::Result<RestoreReport> {
        let snapshot = snapshot(top, entries);
        let pieces = Pieces::load(&self.store, &self.keys).unwrap();

        fs::create_dir_all(&self.folder).unwrap();
        restore_tree(
            &pieces,
            &snapshot,
            &self.folder.join("back"),
            &RestoreOptions {
                overwrite: OverwritePolicy::Overwrite,
                ..RestoreOptions::default()
            },
        )
    }

    fn read(&self, name: &str) -> Vec<u8> {
        fs::read(self.folder.join("back").join(name)).unwrap()
    }
}

fn node(name: &[u8], sort: Sort) -> Node {
    Node {
        name: name.to_vec(),
        sort,
        mode: 0o755,
        uid: rustix::process::getuid().as_raw(),
        gid: rustix::process::getgid().as_raw(),
        mtime: Time::default(),
        atime: Time::default(),
        ctime: Time::default(),
        inode: 0,
        flags: 0,
        attributes: Vec::new(),
    }
}

fn link(name: &[u8], target: &[u8]) -> Node {
    node(
        name,
        Sort::Symlink {
            target: target.to_vec(),
        },
    )
}

fn snapshot(top: Node, entries: u64) -> SnapshotData {
    SnapshotData {
        created_at_ns: 0,
        finished_at_ns: 0,
        computer: [0; 16],
        hostname: b"a-stranger".to_vec(),
        root: b"/home".to_vec(),
        parent: None,
        tags: Vec::new(),
        summary: SnapshotSummary {
            files_count: entries,
            ..SnapshotSummary::default()
        },
        top,
    }
}

fn whole() -> CheckOptions {
    CheckOptions {
        content: ContentCheck::All,
        sample: None,
    }
}

fn names_in(folder: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();

    names.sort_unstable();
    names
}

#[test]
fn names_that_lead_out_of_the_folder_are_refused() {
    for name in [
        b"..".as_slice(),
        b".",
        b"",
        b"/etc/passwd",
        b"../../outside",
        b"a/b",
        b"a\0b",
        &[b'n'; 256],
    ] {
        let stranger = Stranger::new();

        let evil = stranger.file(name, b"evil");
        let top = stranger.folder(
            b"top",
            &[
                stranger.file(b"a", b"good"),
                stranger.folder(b"b", &[evil]),
                stranger.file(b"c", b"good too"),
            ],
        );
        let report = stranger.restores(top, 10).unwrap();

        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.failed[0].path, PathBuf::from("b"));
        assert_eq!(report.failed[0].fault, RestoreFault::DamagedInStore);
        assert_eq!(stranger.read("c"), b"good too");
        assert_eq!(names_in(&stranger.folder), ["back"]);
        assert_eq!(names_in(&stranger.folder.join("back")), ["a", "c"]);
    }
}

#[test]
fn a_link_out_followed_by_a_folder_of_its_name_is_refused() {
    let stranger = Stranger::new();
    let outside = stranger.folder.join("outside");

    fs::create_dir_all(&outside).unwrap();

    let out = outside.as_os_str().as_encoded_bytes();
    let evil = stranger.folder(b"x", &[stranger.file(b"evil", b"evil")]);

    for nodes in [[link(b"x", out), evil.clone()], [link(b"y", out), evil]] {
        let top = stranger.folder(b"top", &nodes);

        assert!(matches!(
            stranger.restores(top, 10),
            Err(Error::Malformed {
                fault: Fault::Order,
                ..
            })
        ));
    }

    assert!(names_in(&outside).is_empty());
}

#[test]
fn sizes_that_do_not_add_up_are_refused() {
    let stranger = Stranger::new();
    let piece = stranger.puts(PieceKind::Data, b"four");
    let sized = |size, spans| {
        node(
            b"lying",
            Sort::File {
                size,
                link: 0,
                spans,
            },
        )
    };

    for lying in [
        sized(5, vec![Span::Piece(piece)]),
        sized(0, vec![Span::Piece(piece)]),
        sized(4, Vec::new()),
        sized(4, vec![Span::Piece(piece), Span::Hole { len: 0 }]),
        sized(3, vec![Span::Piece(piece), Span::Hole { len: u64::MAX }]),
    ] {
        let top = stranger.folder(b"top", &[lying]);

        assert!(matches!(
            stranger.restores(top, 10),
            Err(Error::Malformed {
                fault: Fault::Spans,
                ..
            })
        ));
    }
}

#[test]
fn a_file_larger_than_any_disk_can_say_does_not_stop_the_others() {
    let stranger = Stranger::new();
    let endless = node(
        b"endless",
        Sort::File {
            size: u64::MAX,
            link: 0,
            spans: vec![Span::Hole { len: u64::MAX }],
        },
    );

    let top = stranger.folder(b"top", &[endless, stranger.file(b"other", b"kept")]);
    let report = stranger.restores(top, 10).unwrap();

    assert_eq!(report.failed.len(), 1);
    assert_eq!(stranger.read("other"), b"kept");
    assert_eq!(names_in(&stranger.folder.join("back")), ["other"]);
}

#[test]
fn folders_that_hold_themselves_many_times_over_stop_at_what_the_backup_said_it_holds() {
    const WIDTH: usize = 200;
    const LEVELS: usize = 8;

    let stranger = Stranger::new();
    let mut inner = stranger.folder(b"f", &[stranger.file(b"a", b"a")]);

    for _ in 0..LEVELS {
        let many: Vec<Node> = (0..WIDTH)
            .map(|at| Node {
                name: format!("{at:03}").into_bytes(),
                ..inner.clone()
            })
            .collect();

        inner = stranger.folder(b"f", &many);
    }

    let begun = Instant::now();

    assert!(matches!(
        stranger.restores(inner.clone(), 3000),
        Err(Error::MoreThanSaid { said: 3000 })
    ));

    let id = SnapshotId::random().unwrap();

    snapshot(inner, 3000)
        .put(&stranger.store, &stranger.keys, id)
        .unwrap();

    let report = check(&stranger.store, &stranger.keys, &whole()).unwrap();

    assert!(report.damaged_pieces.is_empty());
    assert!(begun.elapsed().as_secs() < 60);
}

#[test]
fn folders_deeper_than_the_limit_are_named_and_nothing_overflows() {
    let stranger = Stranger::new();
    let mut inner = stranger.folder(b"d", &[stranger.file(b"a", b"a")]);

    for _ in 0..DEEPEST + 100 {
        inner = stranger.folder(b"d", &[inner]);
    }

    let report = stranger.restores(inner, 10_000).unwrap();

    assert_eq!(report.failed.len(), 1);
    assert_eq!(report.failed[0].path.components().count(), DEEPEST + 1);
    assert_eq!(report.failed[0].fault, RestoreFault::DamagedInStore);
}

#[test]
fn a_few_bytes_that_swell_into_very_many_are_cut_off() {
    let swelling = zstd_compressed(&vec![0; 200 << 20], Level::Fast);

    assert!(swelling.len() < 100 << 10);
    assert_eq!(unsqueezed(&swelling, 1000), None);
    assert_eq!(unsqueezed(&swelling, 32 << 20), None);
}

#[test]
fn a_piece_that_is_not_what_its_name_says_is_not_given_out() {
    let stranger = Stranger::new();
    let piece = PieceRef {
        id: stranger.keys.piece_id(PieceKind::Data, b"what was kept"),
        len: 13,
    };

    stranger.puts_as(PieceKind::Data, piece, b"what was put!");

    let listing = stranger.puts(PieceKind::Listing, b"a folder");
    let pieces = Pieces::load(&stranger.store, &stranger.keys).unwrap();

    assert!(matches!(
        pieces.piece(PieceKind::Data, piece),
        Err(Error::Malformed {
            fault: Fault::OtherContents,
            ..
        })
    ));
    assert!(pieces.piece(PieceKind::Data, listing).is_err());
    assert!(pieces.piece(PieceKind::Listing, listing).is_ok());
}

#[test]
fn files_said_to_be_one_that_are_not_come_back_each_as_it_is() {
    let stranger = Stranger::new();
    let linked = |name: &[u8], plain: &[u8]| {
        let mut node = stranger.file(name, plain);

        if let Sort::File { link, .. } = &mut node.sort {
            *link = 7;
        }

        node
    };

    let top = stranger.folder(
        b"top",
        &[
            linked(b"a", b"one"),
            linked(b"b", b"one"),
            linked(b"c", b"two"),
        ],
    );
    let report = stranger.restores(top, 10).unwrap();

    assert_eq!((report.files_restored, report.hardlinks_restored), (2, 1));
    assert_eq!(
        ["a", "b", "c"].map(|name| stranger.read(name)),
        [b"one", b"one", b"two"]
    );
}

#[test]
fn an_object_under_the_name_of_another_is_refused() {
    let stranger = Stranger::new();

    for _ in 0..2 {
        let plain = SnapshotId::random().unwrap();
        let top = stranger.folder(b"top", &[stranger.file(b"a", plain.as_bytes())]);

        snapshot(top, 1)
            .put(
                &stranger.store,
                &stranger.keys,
                SnapshotId::random().unwrap(),
            )
            .unwrap();
    }

    let objects = stranger.store.objects();

    for folder in ["packs/", "indexes/", "snapshots/"] {
        let of_the_folder: Vec<_> = objects
            .iter()
            .filter(|(path, _)| path.as_str().starts_with(folder))
            .collect();
        let [(one, _), .., (_, other)] = of_the_folder.as_slice() else {
            panic!("there are two in {folder}");
        };
        let store = stranger.store.copy();

        store.replace(one, (*other).clone());

        let report = check(&store, &stranger.keys, &whole()).unwrap();

        assert!(!report.is_ok(), "{folder}");
    }

    for (path, bytes) in &objects {
        let renamed = path.as_str().replace("snapshots/", "claims/");

        if let Some(path) = ObjectPath::parse(&renamed)
            .ok()
            .filter(|_| renamed != path.as_str())
        {
            let store = MemoryStore::new();

            store.replace(&path, bytes.clone());

            let claims = crate::claims::Claims::read(&store, &stranger.keys, 0).unwrap();

            assert!(claims.active.is_empty());
        }
    }
}

#[test]
fn an_index_too_long_for_one_object_is_split_and_none_of_it_is_lost() {
    const PACKS: usize = 5;
    const EACH: usize = MOST_PIECES_IN_AN_INDEX / 2 - 1;

    let stranger = Stranger::new();
    let pack = |number: usize| PackRecord {
        id: PackId::random().unwrap(),
        size: 16 << 20,
        frames: (0..EACH)
            .map(|_| FrameRecord {
                kind: PieceKind::Data,
                is_squeezed: false,
                sealed_len: 40,
                pieces: 1,
            })
            .collect(),
        pieces: (0..EACH)
            .map(|at| {
                let name = ((number * EACH + at) as u64).to_le_bytes();

                PieceRef {
                    id: PieceId::from_bytes(*blake3::hash(&name).as_bytes()),
                    len: 1,
                }
            })
            .collect(),
    };
    let packs: Vec<PackRecord> = (0..PACKS).map(pack).collect();

    let ids = index_written(&stranger.store, &stranger.keys, packs.clone()).unwrap();
    let read: Vec<PackRecord> = ids
        .iter()
        .flat_map(|&id| {
            Index::got(&stranger.store, &stranger.keys, id)
                .unwrap()
                .packs
        })
        .collect();

    assert!(ids.len() > 2);
    assert!(read == packs);

    for pack in &packs {
        stranger
            .store
            .replace(&ObjectPath::pack(pack.id), vec![0; pack.size as usize]);
    }

    let retirements = Retirements::read(&stranger.store, &stranger.keys).unwrap();
    let catalogue = Catalogue::load(&stranger.store, &stranger.keys, &retirements).unwrap();

    assert_eq!(catalogue.entries().len(), PACKS * EACH);
    assert!(
        packs
            .iter()
            .flat_map(|pack| &pack.pieces)
            .all(|&piece| catalogue.lasting_holder(piece).is_some())
    );
}
