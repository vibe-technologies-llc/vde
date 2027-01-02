use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ffi::OsStr,
    os::unix::ffi::OsStrExt,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

use parking_lot::Mutex;

use crate::{
    catalogue::{Catalogue, Entry, HeldPack},
    claims::Claims,
    clock::now_ns,
    error::{Error, Fault, Object, Result},
    ids::{ClaimId, IndexId, PackId, PieceId, RetireId, SlotId, SnapshotId},
    keys::{KeySlot, Keys, PieceKind},
    listing::{Node, Sort, Span},
    live::{Live, name_of},
    pack::{PieceRef, read_header},
    pieces::{Depth, Pieces, opened_frame},
    records::{Claim, Retirements, SnapshotData},
    sample::{SampleCheck, SampleOutcome, SampleResult, samples},
    sealed::{Sealed, read_config},
    store::{ObjectPath, Store},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContentCheck {
    #[default]
    None,
    All,
    Rotation {
        slot: u32,
        total_slots: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RotationSchedule {
    pub cycle_days: u32,
    pub interval_days: u32,
}

#[derive(Clone, Debug, Default)]
pub struct CheckOptions {
    pub content: ContentCheck,
    pub sample: Option<SampleCheck>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PieceFault {
    Missing,
    Damaged { fault: Fault },
    NotRead,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AffectedFile {
    pub snapshot_id: SnapshotId,
    pub path: PathBuf,
    pub file_offset: u64,
    pub len: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DamagedPiece {
    pub piece_id: PieceId,
    pub kind: PieceKind,
    pub len: u32,
    pub pack_id: Option<PackId>,
    pub fault: PieceFault,
    pub affected_files: Vec<AffectedFile>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StructureIssue {
    UnreadableConfig,
    UnreadableKeySlot { slot_id: SlotId },
    UnreadableIndex { index_id: IndexId },
    UnreadableSnapshot { snapshot_id: SnapshotId },
    UnreadableClaim { claim_id: ClaimId },
    UnreadableRetirement { retire_id: RetireId },
    UnreadablePack { pack_id: PackId },
    DamagedPack { pack_id: PackId },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CheckReport {
    pub snapshots_checked: usize,
    pub indexes_checked: usize,
    pub packs_checked: usize,
    pub pieces_verified: usize,
    pub unindexed_packs: usize,
    pub cut_off_objects: usize,
    pub structure_issues: Vec<StructureIssue>,
    pub damaged_pieces: Vec<DamagedPiece>,
    pub sample_results: Vec<SampleResult>,
}

struct Checked {
    pieces: usize,
    is_damaged: bool,
    broken: Vec<(Entry, PieceFault)>,
}

impl RotationSchedule {
    pub const fn total_slots(self) -> u32 {
        let interval = if self.interval_days == 0 {
            1
        } else {
            self.interval_days
        };

        if self.cycle_days <= interval {
            1
        } else {
            self.cycle_days.div_ceil(interval)
        }
    }

    pub fn for_epoch_days(self, epoch_days: u64) -> ContentCheck {
        let total_slots = self.total_slots();
        let interval = u64::from(self.interval_days.max(1));

        let slot = ((epoch_days / interval) % u64::from(total_slots)) as u32;

        ContentCheck::Rotation { slot, total_slots }
    }
}

impl ContentCheck {
    fn takes(self, pack: PackId) -> bool {
        match self {
            Self::None => false,
            Self::All => true,

            Self::Rotation { slot, total_slots } => {
                let [.., a, b, c, d] = *pack.as_bytes();

                u32::from_le_bytes([a, b, c, d]) % total_slots.max(1) == slot
            }
        }
    }
}

impl StructureIssue {
    fn place(self) -> ObjectPath {
        match self {
            Self::UnreadableConfig => ObjectPath::config(),
            Self::UnreadableKeySlot { slot_id } => ObjectPath::key_slot(slot_id),
            Self::UnreadableIndex { index_id } => ObjectPath::index(index_id),
            Self::UnreadableSnapshot { snapshot_id } => ObjectPath::snapshot(snapshot_id),
            Self::UnreadableClaim { claim_id } => ObjectPath::claim(claim_id),
            Self::UnreadableRetirement { retire_id } => ObjectPath::retirement(retire_id),

            Self::UnreadablePack { pack_id } | Self::DamagedPack { pack_id } => {
                ObjectPath::pack(pack_id)
            }
        }
    }
}

impl CheckReport {
    pub fn is_ok(&self) -> bool {
        let is_bad = |sample: &SampleResult| {
            matches!(
                sample.outcome,
                SampleOutcome::ContentMismatch { .. } | SampleOutcome::DamagedInStore
            )
        };

        self.structure_issues.is_empty()
            && self.damaged_pieces.is_empty()
            && !self.sample_results.iter().any(is_bad)
    }
}

pub fn check<S: Store + ?Sized>(
    store: &S,
    keys: &Keys,
    options: &CheckOptions,
) -> Result<CheckReport> {
    let mut report = CheckReport::default();

    checks_keys(store, keys, &mut report)?;

    let retirements = Retirements::read(store, keys)?;
    let catalogue = Arc::new(Catalogue::load(store, keys, &retirements)?);
    let pieces = Pieces::of(store, keys, Arc::clone(&catalogue));

    checks_records(store, keys, &retirements, &catalogue, &mut report)?;

    let mut live = Live::default();
    let mut unreadable = HashMap::new();

    let snapshots = reaches(
        store,
        keys,
        &pieces,
        &mut live,
        &mut unreadable,
        &mut report,
    )?;
    let checked = checks_packs(store, keys, &catalogue, options.content)?;

    for (pack, checked) in checked {
        let pack_id = catalogue.packs[pack].id;

        report.packs_checked += 1;
        report.pieces_verified += checked.pieces;

        if checked.is_damaged {
            report
                .structure_issues
                .push(StructureIssue::DamagedPack { pack_id });
        }

        for (entry, fault) in checked.broken {
            let kind = catalogue.frame_of(&entry).kind;

            if live.pieces.contains(&entry.id) && pieces.piece(kind, entry.piece()).is_err() {
                unreadable
                    .entry(entry.id)
                    .or_insert((kind, entry.piece(), fault));
            }
        }
    }

    sets_apart_what_was_cut_off(store, &mut report)?;
    report.damaged_pieces = named(&pieces, &snapshots, &catalogue, &unreadable)?;

    if let Some(sample) = &options.sample {
        report.sample_results = samples(store, keys, &pieces, sample)?;
    }

    Ok(report)
}

fn sets_apart_what_was_cut_off<S: Store + ?Sized>(
    store: &S,
    report: &mut CheckReport,
) -> Result<()> {
    if report.structure_issues.is_empty() {
        return Ok(());
    }

    let empty: HashSet<ObjectPath> = store
        .list("")?
        .into_iter()
        .filter(|info| info.size == 0 && info.path.holds_nothing_when_empty())
        .map(|info| info.path)
        .collect();

    report
        .structure_issues
        .retain(|issue| !empty.contains(&issue.place()));
    report.cut_off_objects = empty.len();
    Ok(())
}

fn checks_keys<S: Store + ?Sized>(store: &S, keys: &Keys, report: &mut CheckReport) -> Result<()> {
    match read_config(store) {
        Ok(store_id) if store_id == keys.store_id() => {}
        Err(error) if !error.is_of_the_contents() => return Err(error),
        _ => report
            .structure_issues
            .push(StructureIssue::UnreadableConfig),
    }

    for info in store.list("keys/")? {
        let Some(slot_id) = info.path.as_a_key_slot() else {
            continue;
        };
        let slot = store
            .get_at_most(&info.path, KeySlot::LEN)
            .and_then(|bytes| KeySlot::decoded(&bytes, slot_id));

        match slot {
            Ok(slot) if slot.is_whole(keys) => {}
            Err(error) if error.is_gone() => {}
            Err(error) if !error.is_of_the_contents() => return Err(error),

            _ => report
                .structure_issues
                .push(StructureIssue::UnreadableKeySlot { slot_id }),
        }
    }

    Ok(())
}

fn checks_records<S: Store + ?Sized>(
    store: &S,
    keys: &Keys,
    retirements: &Retirements,
    catalogue: &Catalogue,
    report: &mut CheckReport,
) -> Result<()> {
    let claims = Claims::read(store, keys, now_ns())?;
    let mut unreadable_claims = Vec::new();

    for claim_id in claims.stale {
        match Claim::got(store, keys, claim_id) {
            Err(error) if error.is_gone() => {}
            Err(_) => unreadable_claims.push(StructureIssue::UnreadableClaim { claim_id }),
            Ok(_) => {}
        }
    }

    report.indexes_checked = catalogue.indexes.len() + catalogue.unreadable_indexes.len();
    report.unindexed_packs = catalogue
        .packs
        .iter()
        .filter(|pack| !pack.is_indexed)
        .count();
    report.structure_issues.extend(
        unreadable_claims
            .into_iter()
            .chain(
                retirements
                    .unreadable
                    .iter()
                    .map(|&retire_id| StructureIssue::UnreadableRetirement { retire_id }),
            )
            .chain(
                catalogue
                    .unreadable_indexes
                    .iter()
                    .map(|&index_id| StructureIssue::UnreadableIndex { index_id }),
            )
            .chain(
                catalogue
                    .unreadable_packs
                    .iter()
                    .map(|&pack_id| StructureIssue::UnreadablePack { pack_id }),
            ),
    );
    Ok(())
}

type Unreadable = HashMap<PieceId, (PieceKind, PieceRef, PieceFault)>;

fn reaches<S: Store + ?Sized>(
    store: &S,
    keys: &Keys,
    pieces: &Pieces<'_, S>,
    live: &mut Live,
    unreadable: &mut Unreadable,
    report: &mut CheckReport,
) -> Result<Vec<(SnapshotId, SnapshotData)>> {
    let mut snapshots = Vec::new();

    for snapshot_id in SnapshotId::listed(store)? {
        let snapshot = match SnapshotData::got(store, keys, snapshot_id) {
            Ok(snapshot) => snapshot,
            Err(error) if error.is_gone() => continue,

            Err(error) if error.is_of_the_contents() => {
                report
                    .structure_issues
                    .push(StructureIssue::UnreadableSnapshot { snapshot_id });
                continue;
            }

            Err(error) => return Err(error),
        };
        let mut is_odd = false;

        live.takes(
            pieces,
            &snapshot.top,
            |_| {},
            |listing, error| {
                if !error.is_of_the_contents() {
                    return Err(error);
                }

                let mut is_a_piece = false;

                for &piece in listing {
                    if let Err(error) = pieces.piece(PieceKind::Listing, piece) {
                        is_a_piece = true;
                        unreadable.insert(
                            piece.id,
                            (PieceKind::Listing, piece, PieceFault::of(&error)),
                        );
                    }
                }

                is_odd |= !is_a_piece;
                Ok(())
            },
        )?;

        if is_odd {
            report
                .structure_issues
                .push(StructureIssue::UnreadableSnapshot { snapshot_id });
        }

        report.snapshots_checked += 1;
        snapshots.push((snapshot_id, snapshot));
    }

    missing(pieces, &snapshots, unreadable)?;
    Ok(snapshots)
}

fn missing<S: Store + ?Sized>(
    pieces: &Pieces<'_, S>,
    snapshots: &[(SnapshotId, SnapshotData)],
    unreadable: &mut Unreadable,
) -> Result<()> {
    let catalogue = pieces.catalogue();
    let mut seen = HashSet::new();

    for (_, snapshot) in snapshots {
        visits_files(pieces, &snapshot.top, &mut seen, &mut |_, node| {
            let Sort::File { spans, .. } = &node.sort else {
                return;
            };

            for span in spans {
                if let Span::Piece(piece) = span
                    && catalogue.holders(*piece).next().is_none()
                {
                    unreadable.insert(piece.id, (PieceKind::Data, *piece, PieceFault::Missing));
                }
            }
        })?;
    }

    Ok(())
}

fn visits_files<S: Store + ?Sized>(
    pieces: &Pieces<'_, S>,
    top: &Node,
    seen: &mut HashSet<[u8; 32]>,
    visits: &mut impl FnMut(&PathBuf, &Node),
) -> Result<()> {
    let mut waiting = vec![(Depth::default(), PathBuf::new(), top.clone())];

    while let Some((depth, path, node)) = waiting.pop() {
        visits(&path, &node);

        let Sort::Folder { listing } = &node.sort else {
            continue;
        };

        if !seen.insert(name_of(listing)) {
            continue;
        }

        let read = depth
            .below(listing)
            .and_then(|below| Ok((below, pieces.listing(listing)?)));

        match read {
            Ok((below, nodes)) => waiting.extend(nodes.into_iter().map(|node| {
                let path = path.join(OsStr::from_bytes(&node.name));

                (below, path, node)
            })),

            Err(error) if error.is_of_the_contents() => {}
            Err(error) => return Err(error),
        }
    }

    Ok(())
}

fn named<S: Store + ?Sized>(
    pieces: &Pieces<'_, S>,
    snapshots: &[(SnapshotId, SnapshotData)],
    catalogue: &Catalogue,
    unreadable: &Unreadable,
) -> Result<Vec<DamagedPiece>> {
    let mut affected: BTreeMap<PieceId, Vec<AffectedFile>> =
        unreadable.keys().map(|&id| (id, Vec::new())).collect();

    if unreadable.is_empty() {
        return Ok(Vec::new());
    }

    for (snapshot_id, snapshot) in snapshots {
        visits_files(
            pieces,
            &snapshot.top,
            &mut HashSet::new(),
            &mut |path, node| {
                let mut at = 0;
                let mut hears = |piece: &PieceRef, file_offset| {
                    if let Some(files) = affected.get_mut(&piece.id) {
                        files.push(AffectedFile {
                            snapshot_id: *snapshot_id,
                            path: path.clone(),
                            file_offset,
                            len: piece.len,
                        });
                    }
                };

                match &node.sort {
                    Sort::Folder { listing } => listing.iter().for_each(|piece| hears(piece, 0)),

                    Sort::File { spans, .. } => {
                        for span in spans {
                            if let Span::Piece(piece) = span {
                                hears(piece, at);
                            }

                            at += span.len();
                        }
                    }

                    _ => {}
                }
            },
        )?;
    }

    Ok(affected
        .into_iter()
        .map(|(piece_id, affected_files)| {
            let (kind, piece, fault) = unreadable[&piece_id];

            DamagedPiece {
                piece_id,
                kind,
                len: piece.len,
                pack_id: catalogue
                    .holders(piece)
                    .next()
                    .map(|entry| catalogue.pack_of(entry).id),
                fault,
                affected_files,
            }
        })
        .collect())
}

fn checks_packs<S: Store + ?Sized>(
    store: &S,
    keys: &Keys,
    catalogue: &Catalogue,
    content: ContentCheck,
) -> Result<Vec<(usize, Checked)>> {
    const MOST_THREADS: usize = 4;

    let mut entries: Vec<Vec<Entry>> = vec![Vec::new(); catalogue.packs.len()];
    let chosen: Vec<usize> = (0..catalogue.packs.len())
        .filter(|&pack| content.takes(catalogue.packs[pack].id))
        .collect();

    if chosen.is_empty() {
        return Ok(Vec::new());
    }

    for entry in catalogue.entries() {
        entries[entry.pack as usize].push(*entry);
    }

    let next = AtomicUsize::new(0);
    let done = Mutex::new(Vec::new());

    let works = || -> Result<()> {
        while let Some(&pack) = chosen.get(next.fetch_add(1, Ordering::Relaxed)) {
            let checked = checks_pack(store, keys, &catalogue.packs[pack], &entries[pack])?;

            done.lock().push((pack, checked));
        }

        Ok(())
    };
    let threads =
        thread::available_parallelism().map_or(1, |threads| threads.get().min(MOST_THREADS));

    thread::scope(|scope| {
        let workers: Vec<_> = (0..threads).map(|_| scope.spawn(works)).collect();

        workers
            .into_iter()
            .try_for_each(|worker| worker.join().map_err(|_| Error::WorkerGone)?)
    })?;

    let mut done = done.into_inner();

    done.sort_unstable_by_key(|(pack, _)| *pack);
    Ok(done)
}

fn checks_pack<S: Store + ?Sized>(
    store: &S,
    keys: &Keys,
    pack: &HeldPack,
    entries: &[Entry],
) -> Result<Checked> {
    let object = Object::Pack { pack_id: pack.id };
    let mut checked = Checked {
        pieces: 0,
        is_damaged: false,
        broken: Vec::new(),
    };

    let bytes = match store.get_range(&ObjectPath::pack(pack.id), 0, pack.size as usize + 1) {
        Ok(bytes) => bytes,
        Err(error) if error.is_gone() => return Ok(checked),
        Err(error) if error.is_of_the_contents() => Vec::new(),
        Err(error) => return Err(error),
    };
    let header = read_header(store, keys, pack.id, u64::from(pack.size));

    checked.is_damaged = bytes.len() != pack.size as usize || header.is_err();

    let mut frames: Vec<Result<Vec<u8>>> = Vec::with_capacity(pack.frames.len());

    for (number, place) in (0..).zip(&pack.frames) {
        let begun = place.offset as usize;
        let frame = bytes
            .get(begun..begun + place.sealed_len as usize)
            .ok_or_else(|| object.is(Fault::CutShort))
            .and_then(|sealed| opened_frame(keys, pack.id, number, place, sealed.to_vec()));

        checked.is_damaged |= frame.is_err();
        frames.push(frame);
    }

    for entry in entries {
        let kind = pack.frames[entry.frame as usize].kind;
        let begun = entry.start as usize;

        let fault = match &frames[entry.frame as usize] {
            Err(error) => Some(PieceFault::of(error)),

            Ok(plain) => plain
                .get(begun..begun + entry.len as usize)
                .is_none_or(|plain| keys.piece_id(kind, plain) != entry.id)
                .then_some(PieceFault::Damaged {
                    fault: Fault::OtherContents,
                }),
        };

        if let Some(fault) = fault {
            checked.is_damaged = true;
            checked.broken.push((*entry, fault));
        } else {
            checked.pieces += 1;
        }
    }

    Ok(checked)
}

impl PieceFault {
    const fn of(error: &Error) -> Self {
        match error {
            Error::MissingPiece { .. } | Error::ObjectNotFound { .. } => Self::Missing,
            Error::Malformed { fault, .. } => Self::Damaged { fault: *fault },
            _ => Self::NotRead,
        }
    }
}
