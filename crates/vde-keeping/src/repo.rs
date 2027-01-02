use std::path::{Path, PathBuf};

use jiff::tz::TimeZone;
use vde_core::Secret;

use crate::{
    backup::{self, BackupOptions, BackupReport},
    bounds::MOST_KEY_SLOTS,
    check::{self, CheckOptions, CheckReport, StructureIssue},
    clock::now_ns,
    error::{Error, Fault, Result},
    ids::{SlotId, SnapshotId, StoreId},
    keys::{KdfParams, KeySlot, Keys, MainKey, SlotKind},
    live::Live,
    looking::{NodeInfo, node_at, nodes_in, range_of},
    pieces::Pieces,
    records::SnapshotData,
    recovery::RecoveryKey,
    repair::{self, RepairReport},
    restore::{self, RestoreOptions, RestoreReport},
    retention::{Dated, RetentionDecision, RetentionPolicy, decided},
    sealed::{Sealed, encoded_config, read_config},
    store::{ObjectPath, Store},
    thinning::{self, PruneOptions, PruneReport, RetireReport, SweepReport},
};

pub struct Repository<S> {
    store: S,
    main_key: MainKey,
    keys: Keys,
}

struct Slots {
    readable: Vec<KeySlot>,
    unreadable: usize,
}

impl Slots {
    fn read<S: Store + ?Sized>(store: &S) -> Result<Self> {
        let mut slots = Self {
            readable: Vec::new(),
            unreadable: 0,
        };

        for info in store.list("keys/")?.into_iter().take(MOST_KEY_SLOTS) {
            let Some(id) = info.path.as_a_key_slot() else {
                continue;
            };
            let slot = store
                .get_at_most(&info.path, KeySlot::LEN)
                .and_then(|bytes| KeySlot::decoded(&bytes, id));

            match slot {
                Ok(slot) => slots.readable.push(slot),
                Err(error) if error.is_gone() => {}
                Err(error) if error.is_of_the_contents() => slots.unreadable += 1,
                Err(error) => return Err(error),
            }
        }

        Ok(slots)
    }
}

impl<S: Store> Repository<S> {
    pub fn init(store: S, password: &Secret) -> Result<(Self, RecoveryKey)> {
        Self::init_with_kdf(store, password, KdfParams::default())
    }

    pub fn init_with_kdf(
        store: S,
        password: &Secret,
        kdf: KdfParams,
    ) -> Result<(Self, RecoveryKey)> {
        if store.holds(&ObjectPath::config())? {
            return Err(Error::AlreadyInitialized);
        }

        if !(store.list("snapshots/")?.is_empty() && store.list("packs/")?.is_empty()) {
            return Err(Error::BackupsWithoutConfig);
        }

        let store_id = StoreId::random()?;
        let main_key = MainKey::random()?;
        let recovery_key = RecoveryKey::random()?;

        let slots = [
            KeySlot::of_a_password(store_id, &main_key, password, kdf)?,
            KeySlot::of_a_recovery_key(store_id, &main_key, &recovery_key)?,
        ];

        for slot in &slots {
            slot_written(&store, slot)?;
        }

        match store.put(&ObjectPath::config(), &encoded_config(store_id)) {
            Err(Error::ObjectExists { .. }) => {
                for slot in &slots {
                    store.delete(&ObjectPath::key_slot(slot.id()))?;
                }

                return Err(Error::AlreadyInitialized);
            }

            settled => settled?,
        }

        let own = slots.map(|slot| ObjectPath::key_slot(slot.id()));

        for left in store.list("keys/")? {
            if !own.contains(&left.path) {
                store.delete(&left.path)?;
            }
        }

        let keys = main_key.derive(store_id);
        let repository = Self {
            store,
            main_key,
            keys,
        };

        Ok((repository, recovery_key))
    }

    pub fn open_with_password(store: S, password: &Secret) -> Result<Self> {
        Self::opened(store, SlotKind::Password, |slot| {
            slot.opened_by_password(password)
        })
    }

    pub fn open_with_recovery_key(store: S, recovery: &RecoveryKey) -> Result<Self> {
        Self::opened(store, SlotKind::Recovery, |slot| {
            Ok(slot.opened_by_recovery_key(recovery))
        })
    }

    fn opened(
        store: S,
        kind: SlotKind,
        opens: impl Fn(&KeySlot) -> Result<Option<MainKey>>,
    ) -> Result<Self> {
        let named = match read_config(&store) {
            Ok(store_id) => Some(store_id),

            Err(
                error @ Error::Malformed {
                    fault: Fault::Version { .. },
                    ..
                },
            ) => return Err(error),

            Err(error) if error.is_of_the_contents() => None,
            Err(error) => return Err(error),
        };
        let mut slots = Slots::read(&store)?;

        if named.is_none() && slots.readable.is_empty() && slots.unreadable == 0 {
            return Err(Error::NotInitialized);
        }

        slots.readable.retain(|slot| slot.kind() == kind);
        slots
            .readable
            .sort_by_key(|slot| Some(slot.store_id()) != named);

        let mut could_try = false;

        for slot in slots.readable {
            match opens(&slot) {
                Ok(Some(main_key)) => {
                    let keys = main_key.derive(slot.store_id());

                    return Ok(Self {
                        store,
                        main_key,
                        keys,
                    });
                }

                Ok(None) => could_try = true,
                Err(Error::InvalidKdfParams { .. }) => {}
                Err(error) => return Err(error),
            }
        }

        Err(if could_try {
            Error::WrongCredentials
        } else {
            Error::NoReadableKeySlot
        })
    }

    pub const fn store(&self) -> &S {
        &self.store
    }

    pub fn change_password(&self, new_password: &Secret, kdf: KdfParams) -> Result<SlotId> {
        let old = Slots::read(&self.store)?.readable;
        let slot = KeySlot::of_a_password(self.keys.store_id(), &self.main_key, new_password, kdf)?;

        slot_written(&self.store, &slot)?;

        for old in old {
            if old.kind() == SlotKind::Password {
                self.store.delete(&ObjectPath::key_slot(old.id()))?;
            }
        }

        Ok(slot.id())
    }

    pub fn add_recovery_key(&self) -> Result<(SlotId, RecoveryKey)> {
        let recovery = RecoveryKey::random()?;
        let slot = KeySlot::of_a_recovery_key(self.keys.store_id(), &self.main_key, &recovery)?;

        slot_written(&self.store, &slot)?;
        Ok((slot.id(), recovery))
    }

    pub fn remove_key_slot(&self, slot_id: SlotId) -> Result<()> {
        let path = ObjectPath::key_slot(slot_id);
        let others = || -> Result<usize> {
            Ok(Slots::read(&self.store)?
                .readable
                .iter()
                .filter(|slot| slot.id() != slot_id && slot.is_whole(&self.keys))
                .count())
        };

        if others()? == 0 {
            return Err(Error::CannotRemoveLastKeySlot);
        }

        let removed = match self.store.get_at_most(&path, KeySlot::LEN) {
            Ok(bytes) => bytes,
            Err(error) if error.is_gone() => return Ok(()),
            Err(error) => return Err(error),
        };

        self.store.delete(&path)?;

        if others()? == 0 {
            self.store.put(&path, &removed)?;
            return Err(Error::CannotRemoveLastKeySlot);
        }

        Ok(())
    }

    pub fn backup(&self, source_root: &Path, options: &BackupOptions) -> Result<BackupReport> {
        backup::run(&self.store, &self.keys, source_root, options)
    }

    pub fn list_snapshots(&self) -> Result<Vec<(SnapshotId, SnapshotData)>> {
        let mut snapshots = Vec::new();

        for id in SnapshotId::listed(&self.store)? {
            match SnapshotData::got(&self.store, &self.keys, id) {
                Ok(snapshot) => snapshots.push((id, snapshot)),
                Err(error) if error.is_of_the_contents() => {}
                Err(error) => return Err(error),
            }
        }

        snapshots.sort_by(|(one, first), (other, second)| {
            (second.created_at_ns, other).cmp(&(first.created_at_ns, one))
        });
        Ok(snapshots)
    }

    pub fn get_snapshot(&self, id: SnapshotId) -> Result<SnapshotData> {
        SnapshotData::got(&self.store, &self.keys, id).map_err(|error| {
            if error.is_gone() {
                Error::MissingSnapshot { snapshot_id: id }
            } else {
                error
            }
        })
    }

    pub fn forget_snapshot(&self, id: SnapshotId) -> Result<()> {
        self.store.delete(&ObjectPath::snapshot(id))
    }

    pub fn list_dir(&self, snapshot_id: SnapshotId, rel_path: &Path) -> Result<Vec<NodeInfo>> {
        let snapshot = self.get_snapshot(snapshot_id)?;
        let nodes = nodes_in(&self.pieces()?, &snapshot.top, rel_path)?;

        Ok(nodes.iter().map(NodeInfo::from).collect())
    }

    pub fn stat_entry(&self, snapshot_id: SnapshotId, rel_path: &Path) -> Result<NodeInfo> {
        let snapshot = self.get_snapshot(snapshot_id)?;

        node_at(&self.pieces()?, &snapshot.top, rel_path).map(|node| NodeInfo::from(&node))
    }

    pub fn read_file_range(
        &self,
        snapshot_id: SnapshotId,
        rel_path: &Path,
        offset: u64,
        len: usize,
    ) -> Result<Vec<u8>> {
        let snapshot = self.get_snapshot(snapshot_id)?;
        let pieces = self.pieces()?;

        let node = node_at(&pieces, &snapshot.top, rel_path)?;

        range_of(&pieces, &node, rel_path, offset, len)
    }

    pub fn restore_tree(
        &self,
        snapshot_id: SnapshotId,
        target_dir: &Path,
        options: &RestoreOptions,
    ) -> Result<RestoreReport> {
        let snapshot = self.get_snapshot(snapshot_id)?;

        restore::restore_tree(&self.pieces()?, &snapshot, target_dir, options)
    }

    pub fn restore_file(
        &self,
        snapshot_id: SnapshotId,
        rel_path: &Path,
        target_path: &Path,
        options: &RestoreOptions,
    ) -> Result<RestoreReport> {
        let snapshot = self.get_snapshot(snapshot_id)?;

        restore::restore_file(&self.pieces()?, &snapshot, rel_path, target_path, options)
    }

    pub fn check(&self, options: &CheckOptions) -> Result<CheckReport> {
        check::check(&self.store, &self.keys, options)
    }

    pub fn repair(
        &self,
        report: &CheckReport,
        local_roots: &[(SnapshotId, PathBuf)],
    ) -> Result<RepairReport> {
        let mut repaired = repair::repair(&self.store, &self.keys, report, local_roots)?;

        for issue in &report.structure_issues {
            if let StructureIssue::UnreadableKeySlot { slot_id } = *issue {
                match self.remove_key_slot(slot_id) {
                    Ok(()) => repaired.removed_key_slots.push(slot_id),
                    Err(Error::CannotRemoveLastKeySlot) => {}
                    Err(error) => return Err(error),
                }
            }
        }

        Ok(repaired)
    }

    pub fn plan_retention(
        &self,
        policy: &RetentionPolicy,
        tz: &TimeZone,
    ) -> Result<Vec<RetentionDecision>> {
        self.plan_retention_at(policy, tz, now_ns())
    }

    #[doc(hidden)]
    pub fn plan_retention_at(
        &self,
        policy: &RetentionPolicy,
        tz: &TimeZone,
        now: i64,
    ) -> Result<Vec<RetentionDecision>> {
        let snapshots = self.list_snapshots()?;
        let dated: Vec<Dated> = snapshots
            .iter()
            .map(|(id, snapshot)| Dated {
                id: *id,
                series: snapshots
                    .iter()
                    .position(|(_, first)| first.is_of_the_same_series(snapshot))
                    .unwrap_or_default(),
                created_at_ns: snapshot.created_at_ns,
            })
            .collect();

        decided(&dated, policy, tz, now, |ids| {
            self.bytes_added_by_each(&snapshots, ids)
        })
    }

    fn bytes_added_by_each(
        &self,
        snapshots: &[(SnapshotId, SnapshotData)],
        ids: &[SnapshotId],
    ) -> Result<Vec<u64>> {
        let pieces = self.pieces()?;
        let catalogue = pieces.catalogue();
        let mut live = Live::default();

        ids.iter()
            .map(|id| {
                let mut added = 0;
                let Some((_, snapshot)) = snapshots.iter().find(|(held, _)| held == id) else {
                    return Ok(0);
                };

                live.takes(
                    &pieces,
                    &snapshot.top,
                    |piece| {
                        added += catalogue
                            .holders(piece)
                            .next()
                            .map_or(0, |entry| catalogue.stored_bytes_of(entry));
                    },
                    |_, error| {
                        if error.is_of_the_contents() {
                            Ok(())
                        } else {
                            Err(error)
                        }
                    },
                )?;
                Ok(added)
            })
            .collect()
    }

    pub fn mark_retiring(&self, options: &PruneOptions) -> Result<RetireReport> {
        thinning::marks(&self.store, &self.keys, options)
    }

    pub fn sweep_retired(&self, options: &PruneOptions) -> Result<SweepReport> {
        thinning::sweeps(&self.store, &self.keys, options)
    }

    pub fn prune(&self, options: &PruneOptions) -> Result<PruneReport> {
        thinning::thins(&self.store, &self.keys, options)
    }

    fn pieces(&self) -> Result<Pieces<'_, S>> {
        Pieces::load(&self.store, &self.keys)
    }
}

fn slot_written<S: Store + ?Sized>(store: &S, slot: &KeySlot) -> Result<()> {
    let path = ObjectPath::key_slot(slot.id());
    let bytes = slot.encoded();

    store.put(&path, &bytes)?;

    if store.get_at_most(&path, KeySlot::LEN)? == bytes {
        Ok(())
    } else {
        Err(Error::KeySlotNotWritten)
    }
}
