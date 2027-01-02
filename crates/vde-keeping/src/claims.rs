use std::{collections::HashSet, time::Duration};

use parking_lot::Mutex;

use crate::{
    clock::Clock,
    error::{Error, Result},
    ids::{ClaimId, PackId, RetireId, SnapshotId},
    keys::Keys,
    records::{Claim, Retirements, SnapshotData},
    sealed::Sealed,
    store::{ObjectPath, Store},
};

pub const HOUR: i64 = 3600 * 1_000_000_000;
const STALE_AFTER: i64 = 72 * HOUR;
const BEATS_EVERY: i64 = HOUR;
const PAUSE: Duration = Duration::from_secs(1);

pub struct Standing<'a, S: ?Sized> {
    store: &'a S,
    keys: &'a Keys,
    clock: &'a Clock,
    held: Mutex<Held>,
}

struct Held {
    id: ClaimId,
    claim: Claim,
    was_taken_away: bool,
}

pub struct Claims {
    pub active: Vec<(ClaimId, Claim)>,
    pub stale: Vec<ClaimId>,
    pub let_go_unseen: bool,
}

impl Claims {
    pub fn read<S: Store + ?Sized>(store: &S, keys: &Keys, now: i64) -> Result<Self> {
        let mut claims = Self {
            active: Vec::new(),
            stale: Vec::new(),
            let_go_unseen: false,
        };

        for id in ClaimId::listed(store)? {
            match Claim::got(store, keys, id) {
                Ok(claim) if claim.is_stale(now) => claims.stale.push(id),
                Ok(claim) => claims.active.push((id, claim)),
                Err(error) if error.is_gone() => claims.let_go_unseen = true,
                Err(error) if error.is_of_the_contents() => claims.stale.push(id),
                Err(error) => return Err(error),
            }
        }

        Ok(claims)
    }

    pub fn that_stand<S: Store + ?Sized>(
        store: &S,
        keys: &Keys,
        clock: &Clock,
    ) -> Result<(Self, usize)> {
        const ROUNDS: usize = 30;

        let mut claims = Self::read(store, keys, clock.now())?;
        let mut taken_away = HashSet::new();

        for _ in 0..ROUNDS {
            if claims.are_settled() {
                break;
            }

            if claims.stale.iter().all(|id| taken_away.contains(id)) {
                clock.rests(PAUSE);
            }

            claims.takes_away_the_stale(store)?;
            taken_away.extend(claims.stale.iter().copied());
            claims = Self::read(store, keys, clock.now())?;
        }

        Ok((claims, taken_away.len()))
    }

    pub const fn are_settled(&self) -> bool {
        self.stale.is_empty() && !self.let_go_unseen
    }

    fn takes_away_the_stale<S: Store + ?Sized>(&self, store: &S) -> Result<()> {
        self.stale
            .iter()
            .try_for_each(|&id| store.delete(&ObjectPath::claim(id)))
    }

    pub fn all_have_seen(&self, id: RetireId) -> bool {
        self.active
            .iter()
            .all(|(_, claim)| claim.seen.contains(&id))
    }
}

impl Claim {
    fn is_stale(&self, now: i64) -> bool {
        now.saturating_sub(self.beat_at_ns).saturating_abs() > STALE_AFTER
    }
}

impl<'a, S: Store + ?Sized> Standing<'a, S> {
    pub fn takes(store: &'a S, keys: &'a Keys, clock: &'a Clock) -> Result<(Self, Retirements)> {
        let seen = Retirements::read(store, keys)?.ids();
        let now = clock.now();

        let claim = Claim {
            started_at_ns: now,
            beat_at_ns: now,
            seen,
        };
        let id = ClaimId::random()?;

        claim.put(store, keys, id)?;

        let standing = Self {
            store,
            keys,
            clock,
            held: Mutex::new(Held {
                id,
                claim,
                was_taken_away: false,
            }),
        };

        match standing.retirements_before(id) {
            Ok(retirements) => Ok((standing, retirements)),

            Err(error) => {
                standing.lets_go();
                Err(error)
            }
        }
    }

    pub fn beats(&self) -> Result<()> {
        let now = self.clock.now();
        let mut held = self.held.lock();

        if now.saturating_sub(held.claim.beat_at_ns).saturating_abs() < BEATS_EVERY {
            return Ok(());
        }

        let old = held.id;
        let id = ClaimId::random()?;
        let claim = Claim {
            beat_at_ns: now,
            ..held.claim.clone()
        };

        claim.put(self.store, self.keys, id)?;
        held.id = id;
        held.claim = claim;
        held.was_taken_away |= !self.store.holds(&ObjectPath::claim(old))?;
        self.store.delete(&ObjectPath::claim(old))
    }

    pub fn is_taken_away(&self) -> Result<bool> {
        let held = self.held.lock();

        Ok(held.was_taken_away || !self.store.holds(&ObjectPath::claim(held.id))?)
    }

    pub fn stands_anew(&self) -> Result<Retirements> {
        let now = self.clock.now();
        let id = ClaimId::random()?;
        let claim = Claim {
            started_at_ns: now,
            beat_at_ns: now,
            seen: Retirements::read(self.store, self.keys)?.ids(),
        };

        claim.put(self.store, self.keys, id)?;

        let old = {
            let mut held = self.held.lock();

            let old = held.id;

            *held = Held {
                id,
                claim,
                was_taken_away: false,
            };
            old
        };

        self.store.delete(&ObjectPath::claim(old))?;
        self.retirements_before(id)
    }

    fn retirements_before(&self, id: ClaimId) -> Result<Retirements> {
        const TRIES: usize = 600;

        if !self.sees(TRIES, || Ok(ClaimId::listed(self.store)?.contains(&id)))? {
            return Err(Error::ClaimNotListed);
        }

        Retirements::read(self.store, self.keys)
    }

    pub fn lets_go(&self) {
        let _ = self.store.delete(&ObjectPath::claim(self.held.lock().id));
    }

    pub fn keeps(
        &self,
        id: SnapshotId,
        snapshot: &SnapshotData,
        relied_on: &HashSet<PackId>,
    ) -> Result<Settled> {
        if !self.can_rely_on(relied_on)? {
            return Ok(Settled::OverrunByAThinning);
        }

        const TRIES: usize = 30;

        snapshot.put(self.store, self.keys, id)?;

        let is_listed = self.sees(TRIES, || Ok(SnapshotId::listed(self.store)?.contains(&id)))?;

        if self.can_rely_on(relied_on)? {
            return Ok(if is_listed {
                Settled::Kept
            } else {
                Settled::KeptButNotListed
            });
        }

        self.store.delete(&ObjectPath::snapshot(id))?;
        Ok(Settled::OverrunByAThinning)
    }

    fn can_rely_on(&self, relied_on: &HashSet<PackId>) -> Result<bool> {
        if self.is_taken_away()? {
            let retirements = self.stands_anew()?;

            if !retirements.doomed.is_disjoint(relied_on) {
                return Ok(false);
            }
        }

        if relied_on.is_empty() {
            return Ok(true);
        }

        let there: HashSet<PackId> = self
            .store
            .list("packs/")?
            .iter()
            .filter_map(|info| info.path.as_a_pack())
            .collect();

        Ok(relied_on.is_subset(&there))
    }

    fn sees(&self, tries: usize, is_listed: impl Fn() -> Result<bool>) -> Result<bool> {
        for _ in 0..tries {
            if is_listed()? {
                return Ok(true);
            }

            self.clock.rests(PAUSE);
        }

        Ok(false)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Settled {
    Kept,
    KeptButNotListed,
    OverrunByAThinning,
}
