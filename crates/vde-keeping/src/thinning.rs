use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use vde_packing::Level;

use crate::{
    bounds::{LEAST_PACK, rounded_up},
    catalogue::{Catalogue, Entry, HeldPack},
    claims::Claims,
    clock::Clock,
    error::Result,
    ids::{IndexId, PackId, RetireId},
    keys::Keys,
    live::Live,
    packer::{Packer, index_written},
    pieces::Pieces,
    records::{Retirement, Retirements},
    sealed::Sealed,
    store::{ObjectPath, Store},
};

#[derive(Clone, Debug)]
pub struct PruneOptions {
    pub grace_period_secs: u64,
    pub repack_threshold_percent: u8,
    pub compression: Level,
    #[doc(hidden)]
    pub clock: Clock,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RetireReport {
    pub retire_id: Option<RetireId>,
    pub repacked_pieces: usize,
    pub new_packs: usize,
    pub retired_packs: Vec<PackId>,
    pub superseded_indexes: Vec<IndexId>,
    pub expired_claims_cleaned: usize,
    pub active_claims_seen: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SweepReport {
    pub deleted_packs: Vec<PackId>,
    pub deleted_indexes: Vec<IndexId>,
    pub rescued_pieces: usize,
    pub stuck_packs: Vec<PackId>,
    pub completed_retirements: Vec<RetireId>,
    pub deferred_retirements: Vec<RetireId>,
    pub expired_claims_cleaned: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PruneReport {
    pub retire: RetireReport,
    pub sweep: SweepReport,
    pub unfinished_files_cleared: usize,
}

#[derive(Clone, Copy, Default)]
struct Use {
    filled: u64,
    wanted: u64,
    pieces: usize,
}

impl Default for PruneOptions {
    fn default() -> Self {
        Self {
            grace_period_secs: 24 * 3600,
            repack_threshold_percent: 25,
            compression: Level::Normal,
            clock: Clock::default(),
        }
    }
}

pub fn thins<S: Store + ?Sized>(
    store: &S,
    keys: &Keys,
    options: &PruneOptions,
) -> Result<PruneReport> {
    Ok(PruneReport {
        retire: marks(store, keys, options)?,
        sweep: sweeps(store, keys, options)?,
        unfinished_files_cleared: store.clear_unfinished()?,
    })
}

pub fn marks<S: Store + ?Sized>(
    store: &S,
    keys: &Keys,
    options: &PruneOptions,
) -> Result<RetireReport> {
    let (claims, expired_claims_cleaned) = Claims::that_stand(store, keys, &options.clock)?;
    let active_claims_seen = claims.active.len() + claims.stale.len();

    let mut report = RetireReport {
        expired_claims_cleaned,
        active_claims_seen,
        ..RetireReport::default()
    };

    if active_claims_seen > 0 || claims.let_go_unseen {
        return Ok(report);
    }

    let retirements = Retirements::read(store, keys)?;
    let catalogue = Arc::new(Catalogue::load(store, keys, &retirements)?);
    let pieces = Pieces::of(store, keys, Arc::clone(&catalogue));
    let live = Live::of_all(store, keys, &pieces)?;

    let wanted = wanted_entries(&catalogue, &live);
    let uses = uses(&catalogue, &wanted);

    let (empty, wasteful) = worth_taking_apart(&catalogue, &uses, options);
    let packer = Packer::new(store, keys, options.compression, Arc::default(), None)?;
    let mut unreadable = HashSet::new();

    for entry in wanted.iter().filter(|entry| wasteful.contains(&entry.pack)) {
        let kind = catalogue.frame_of(entry).kind;
        let held = pieces.held_by(&catalogue, entry, kind).or_else(|error| {
            match error.is_of_the_contents() {
                true => pieces.piece(kind, entry.piece()),
                false => Err(error),
            }
        });

        match held {
            Ok(plain) => {
                packer.carries(kind, entry.piece(), &plain)?;
                report.repacked_pieces += 1;
            }

            Err(error) if error.is_of_the_contents() => {
                unreadable.insert(entry.pack);
            }

            Err(error) => return Err(error),
        }
    }

    report.new_packs = packer.finishes()?.packs.len();

    let retired: HashSet<u32> = empty
        .into_iter()
        .chain(
            wasteful
                .into_iter()
                .filter(|pack| !unreadable.contains(pack)),
        )
        .collect();

    report.retired_packs = retired
        .iter()
        .map(|&pack| catalogue.packs[pack as usize].id)
        .collect();
    report.retired_packs.sort_unstable();
    report.superseded_indexes = indexes_anew(store, keys, &catalogue, &report.retired_packs)?;

    if report.retired_packs.is_empty() && report.superseded_indexes.is_empty() {
        return Ok(report);
    }

    report.retire_id = Some(retires(
        store,
        keys,
        options,
        report.retired_packs.clone(),
        report.superseded_indexes.clone(),
    )?);
    Ok(report)
}

pub fn retires<S: Store + ?Sized>(
    store: &S,
    keys: &Keys,
    options: &PruneOptions,
    packs: Vec<PackId>,
    indexes: Vec<IndexId>,
) -> Result<RetireId> {
    const A_SECOND: i64 = 1_000_000_000;

    let now = options.clock.now();
    let grace = i64::try_from(options.grace_period_secs)
        .unwrap_or(i64::MAX)
        .saturating_mul(A_SECOND);
    let id = RetireId::random()?;

    Retirement {
        marked_at_ns: now,
        not_before_ns: now.saturating_add(grace),
        packs,
        indexes,
    }
    .put(store, keys, id)?;
    Ok(id)
}

fn wanted_entries(catalogue: &Catalogue, live: &Live) -> Vec<Entry> {
    let mut wanted: Vec<Entry> = catalogue
        .entries()
        .chunk_by(|one, other| one.id == other.id)
        .filter(|held| live.pieces.contains(&held[0].id))
        .filter_map(|held| {
            held.iter()
                .filter(|entry| !catalogue.pack_of(entry).is_doomed)
                .max_by_key(|entry| catalogue.pack_of(entry).size)
        })
        .copied()
        .collect();

    wanted.sort_unstable_by_key(|entry| (entry.pack, entry.frame, entry.start));
    wanted
}

fn uses(catalogue: &Catalogue, wanted: &[Entry]) -> Vec<Use> {
    let mut uses: Vec<Use> = catalogue
        .packs
        .iter()
        .map(|pack| Use {
            filled: pack
                .frames
                .iter()
                .map(|frame| u64::from(frame.sealed_len))
                .sum(),
            ..Use::default()
        })
        .collect();

    for entry in wanted {
        let used = &mut uses[entry.pack as usize];

        used.pieces += 1;
        used.wanted += catalogue.stored_bytes_of(entry);
    }

    uses
}

fn worth_taking_apart(
    catalogue: &Catalogue,
    uses: &[Use],
    options: &PruneOptions,
) -> (HashSet<u32>, HashSet<u32>) {
    const SMALL: u32 = 1 << 20;
    const SMALL_ONES_TO_JOIN: usize = 16;
    const LEAST_SAVED_PERCENT: u64 = 25;
    const LEN_OF_A_PIECE_IN_A_HEADER: u64 = 46;

    let held = |wanted: &dyn Fn(&HeldPack, &Use) -> bool| -> HashSet<u32> {
        (0..)
            .zip(catalogue.packs.iter().zip(uses))
            .filter(|(_, (pack, used))| !pack.is_doomed && wanted(pack, used))
            .map(|(number, _)| number)
            .collect()
    };

    let empty = held(&|_, used| used.wanted == 0);
    let mut wasteful = held(&|_, used| {
        let wasted = (used.filled - used.wanted.min(used.filled)) * 100;

        used.wanted > 0 && wasted > used.filled * u64::from(options.repack_threshold_percent)
    });
    let small = held(&|pack, used| used.wanted > 0 && pack.size < SMALL);

    let sum = |of: &dyn Fn(u32) -> u64| -> u64 { wasteful.iter().map(|&pack| of(pack)).sum() };
    let before = sum(&|pack| u64::from(catalogue.packs[pack as usize].size));
    let after = sum(&|pack| {
        let used = uses[pack as usize];

        used.wanted + used.pieces as u64 * LEN_OF_A_PIECE_IN_A_HEADER
    });
    let after = rounded_up(after as usize, LEAST_PACK) as u64;

    if before.saturating_sub(after) * 100 < before * LEAST_SAVED_PERCENT {
        wasteful.clear();
    }

    if small.len() >= SMALL_ONES_TO_JOIN {
        wasteful.extend(small);
    }

    (empty, wasteful)
}

fn indexes_anew<S: Store + ?Sized>(
    store: &S,
    keys: &Keys,
    catalogue: &Catalogue,
    retired: &[PackId],
) -> Result<Vec<IndexId>> {
    const MANY: usize = 16;
    const ENOUGH_TO_MATTER: usize = 64;

    let stays = |pack: &HeldPack| !pack.is_doomed && retired.binary_search(&pack.id).is_err();
    let named: usize = catalogue.indexes.iter().map(|(_, packs)| packs).sum();
    let staying = catalogue
        .packs
        .iter()
        .filter(|pack| pack.is_indexed && stays(pack))
        .count();

    let is_mostly_old = named >= ENOUGH_TO_MATTER && (named - staying.min(named)) * 4 > named;
    let is_worth_it = is_mostly_old
        || catalogue.indexes.len() >= MANY
        || !catalogue.unreadable_indexes.is_empty();

    if !is_worth_it {
        let unindexed = catalogue.records(|pack| !pack.is_indexed && stays(pack));

        index_written(store, keys, unindexed)?;
        return Ok(Vec::new());
    }

    index_written(store, keys, catalogue.records(stays))?;
    Ok(catalogue
        .indexes
        .iter()
        .map(|(id, _)| *id)
        .chain(catalogue.unreadable_indexes.iter().copied())
        .collect())
}

pub fn sweeps<S: Store + ?Sized>(
    store: &S,
    keys: &Keys,
    options: &PruneOptions,
) -> Result<SweepReport> {
    let now = options.clock.now();
    let retirements = Retirements::read(store, keys)?;
    let (claims, expired_claims_cleaned) = Claims::that_stand(store, keys, &options.clock)?;
    let mut report = SweepReport {
        expired_claims_cleaned,
        ..SweepReport::default()
    };

    let (ready, deferred): (Vec<_>, Vec<_>) =
        retirements.all.iter().partition(|(id, retirement)| {
            now >= retirement.not_before_ns && claims.are_settled() && claims.all_have_seen(*id)
        });

    report.deferred_retirements = deferred.iter().map(|(id, _)| *id).collect();

    if ready.is_empty() {
        return Ok(report);
    }

    let catalogue = Arc::new(Catalogue::load(store, keys, &retirements)?);
    let pieces = Pieces::of(store, keys, Arc::clone(&catalogue));
    let live = Live::of_all(store, keys, &pieces)?;
    let going: HashSet<PackId> = ready
        .iter()
        .flat_map(|(_, retirement)| &retirement.packs)
        .copied()
        .collect();

    let stuck = rescues(
        store,
        keys,
        options,
        &pieces,
        &live,
        &going,
        &mut report.rescued_pieces,
    )?;
    let there: HashMap<PackId, ObjectPath> = store
        .list("packs/")?
        .into_iter()
        .filter_map(|info| Some((info.path.as_a_pack()?, info.path)))
        .collect();

    for (id, retirement) in ready {
        for pack in retirement.packs.iter().filter(|pack| !stuck.contains(pack)) {
            if let Some(path) = there.get(pack) {
                store.delete(path)?;
                report.deleted_packs.push(*pack);
            }
        }

        for index in &retirement.indexes {
            store.delete(&ObjectPath::index(*index))?;
            report.deleted_indexes.push(*index);
        }

        if retirement.packs.iter().any(|pack| stuck.contains(pack)) {
            report.deferred_retirements.push(*id);
        } else {
            store.delete(&ObjectPath::retirement(*id))?;
            report.completed_retirements.push(*id);
        }
    }

    report.stuck_packs = stuck.into_iter().collect();
    report.stuck_packs.sort_unstable();
    Ok(report)
}

fn rescues<S: Store + ?Sized>(
    store: &S,
    keys: &Keys,
    options: &PruneOptions,
    pieces: &Pieces<'_, S>,
    live: &Live,
    going: &HashSet<PackId>,
    rescued: &mut usize,
) -> Result<HashSet<PackId>> {
    let catalogue = pieces.catalogue();
    let packer = Packer::new(store, keys, options.compression, Arc::default(), None)?;
    let mut stuck = HashSet::new();
    let mut found = 0;

    for held in catalogue
        .entries()
        .chunk_by(|one, other| one.piece() == other.piece())
    {
        let is_going = |entry: &&Entry| going.contains(&catalogue.pack_of(entry).id);

        if !live.pieces.contains(&held[0].id) {
            continue;
        }

        found += 1;

        if !held.iter().any(|entry| is_going(&entry)) {
            continue;
        }

        let kind = catalogue.frame_of(&held[0]).kind;
        let (doomed, lasting): (Vec<&Entry>, Vec<&Entry>) = held
            .iter()
            .partition(|entry| catalogue.pack_of(entry).is_doomed);
        let mut is_kept = false;

        for entry in lasting.into_iter().chain(doomed) {
            match pieces.held_by(&catalogue, entry, kind) {
                Ok(plain) => {
                    if catalogue.pack_of(entry).is_doomed {
                        packer.carries(kind, entry.piece(), &plain)?;
                        *rescued += 1;
                    }

                    is_kept = true;
                    break;
                }

                Err(error) if error.is_of_the_contents() => {}
                Err(error) => return Err(error),
            }
        }

        if !is_kept {
            stuck.extend(
                held.iter()
                    .filter(is_going)
                    .map(|entry| catalogue.pack_of(entry).id),
            );
        }
    }

    if found < live.pieces.len() {
        stuck.extend(
            catalogue
                .unreadable_packs
                .iter()
                .filter(|pack| going.contains(pack)),
        );
    }

    packer.finishes()?;
    Ok(stuck)
}
