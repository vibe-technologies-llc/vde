use std::{cmp::Reverse, collections::HashSet};

use jiff::{Timestamp, tz::TimeZone};

use crate::ids::SnapshotId;

const A_DAY: i64 = 24 * 3600 * 1_000_000_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RetentionPolicy {
    pub keep_last: usize,
    pub keep_hourly: usize,
    pub keep_daily: usize,
    pub keep_weekly: usize,
    pub keep_monthly: usize,
    pub keep_yearly: usize,
    pub max_total_bytes: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeepReason {
    Latest { rank: usize },
    Hourly { bucket: String },
    Daily { bucket: String },
    Weekly { bucket: String },
    Monthly { bucket: String },
    Yearly { bucket: String },
    NoLimitOfTime,
    NewestOfItsSeries,
    DatedInTheFuture,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropReason {
    OutsidePolicy,
    ExceedsSizeLimit { limit: u64, projected_bytes: u64 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RetentionAction {
    Keep(Vec<KeepReason>),
    Drop(DropReason),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetentionDecision {
    pub snapshot_id: SnapshotId,
    pub action: RetentionAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dated {
    pub id: SnapshotId,
    pub series: usize,
    pub created_at_ns: i64,
}

impl RetentionPolicy {
    const fn has_no_limit_of_time(&self) -> bool {
        self.keep_last == 0
            && self.keep_hourly == 0
            && self.keep_daily == 0
            && self.keep_weekly == 0
            && self.keep_monthly == 0
            && self.keep_yearly == 0
    }
}

struct Calendar<'a> {
    policy: &'a RetentionPolicy,
    hours: HashSet<String>,
    days: HashSet<String>,
    weeks: HashSet<String>,
    months: HashSet<String>,
    years: HashSet<String>,
}

impl<'a> Calendar<'a> {
    fn new(policy: &'a RetentionPolicy) -> Self {
        Self {
            policy,
            hours: HashSet::new(),
            days: HashSet::new(),
            weeks: HashSet::new(),
            months: HashSet::new(),
            years: HashSet::new(),
        }
    }

    fn reasons(&mut self, rank: usize, created_at_ns: i64, zone: &TimeZone) -> Vec<KeepReason> {
        let at = Timestamp::from_nanosecond(i128::from(created_at_ns))
            .unwrap_or(Timestamp::UNIX_EPOCH)
            .to_zoned_datetime(zone.clone());
        let week = at.date().iso_week_date();
        let (year, month, day) = (at.year(), at.month(), at.day());

        let hour = format!("{year:04}-{month:02}-{day:02} {:02}:00", at.hour());
        let turn = format!("{hour}{}", at.offset());
        let day = format!("{year:04}-{month:02}-{day:02}");
        let week = format!("{:04}-W{:02}", week.year(), week.week());
        let month = format!("{year:04}-{month:02}");
        let year = format!("{year:04}");

        let is_first = |seen: &mut HashSet<String>, most: usize, named: &String| {
            seen.len() < most && seen.insert(named.clone())
        };
        let policy = self.policy;
        let mut reasons = Vec::new();

        if rank < policy.keep_last {
            reasons.push(KeepReason::Latest { rank: rank + 1 });
        }

        if is_first(&mut self.hours, policy.keep_hourly, &turn) {
            reasons.push(KeepReason::Hourly { bucket: hour });
        }

        if is_first(&mut self.days, policy.keep_daily, &day) {
            reasons.push(KeepReason::Daily { bucket: day });
        }

        if is_first(&mut self.weeks, policy.keep_weekly, &week) {
            reasons.push(KeepReason::Weekly { bucket: week });
        }

        if is_first(&mut self.months, policy.keep_monthly, &month) {
            reasons.push(KeepReason::Monthly { bucket: month });
        }

        if is_first(&mut self.years, policy.keep_yearly, &year) {
            reasons.push(KeepReason::Yearly { bucket: year });
        }

        reasons
    }
}

pub fn decided<E>(
    snapshots: &[Dated],
    policy: &RetentionPolicy,
    zone: &TimeZone,
    now: i64,
    bytes_added_by_each: impl FnOnce(&[SnapshotId]) -> Result<Vec<u64>, E>,
) -> Result<Vec<RetentionDecision>, E> {
    let mut reasons: Vec<Vec<KeepReason>> = vec![Vec::new(); snapshots.len()];
    let mut series: Vec<usize> = snapshots.iter().map(|snapshot| snapshot.series).collect();

    series.sort_unstable();
    series.dedup();

    for series in series {
        let (from_the_future, mut past): (Vec<usize>, Vec<usize>) = (0..snapshots.len())
            .filter(|&at| snapshots[at].series == series)
            .partition(|&at| snapshots[at].created_at_ns > now.saturating_add(A_DAY));
        let mut calendar = Calendar::new(policy);

        for at in from_the_future {
            reasons[at].push(KeepReason::DatedInTheFuture);
        }

        past.sort_by_key(|&at| Reverse((snapshots[at].created_at_ns, snapshots[at].id)));

        for (rank, &at) in past.iter().enumerate() {
            reasons[at] = calendar.reasons(rank, snapshots[at].created_at_ns, zone);

            if policy.has_no_limit_of_time() {
                reasons[at].push(KeepReason::NoLimitOfTime);
            }

            if rank == 0 {
                reasons[at].push(KeepReason::NewestOfItsSeries);
            }
        }
    }

    let too_much = match policy.max_total_bytes {
        Some(limit) => too_much(snapshots, &reasons, limit, bytes_added_by_each)?,
        None => Vec::new(),
    };

    Ok(snapshots
        .iter()
        .zip(reasons)
        .map(|(snapshot, reasons)| {
            let exceeding = too_much.iter().find(|(id, _)| *id == snapshot.id);

            RetentionDecision {
                snapshot_id: snapshot.id,
                action: match exceeding {
                    Some((_, reason)) => RetentionAction::Drop(*reason),
                    None if reasons.is_empty() => RetentionAction::Drop(DropReason::OutsidePolicy),
                    None => RetentionAction::Keep(reasons),
                },
            }
        })
        .collect())
}

fn too_much<E>(
    snapshots: &[Dated],
    reasons: &[Vec<KeepReason>],
    limit: u64,
    bytes_added_by_each: impl FnOnce(&[SnapshotId]) -> Result<Vec<u64>, E>,
) -> Result<Vec<(SnapshotId, DropReason)>, E> {
    let stays = |at: usize| {
        reasons[at].iter().any(|reason| {
            matches!(
                reason,
                KeepReason::NewestOfItsSeries | KeepReason::DatedInTheFuture
            )
        })
    };
    let mut kept: Vec<usize> = (0..snapshots.len())
        .filter(|&at| !reasons[at].is_empty())
        .collect();

    kept.sort_by_key(|&at| {
        (
            !stays(at),
            Reverse((snapshots[at].created_at_ns, snapshots[at].id)),
        )
    });

    let ids: Vec<SnapshotId> = kept.iter().map(|&at| snapshots[at].id).collect();
    let added = bytes_added_by_each(&ids)?;
    let mut projected_bytes: u64 = added.iter().sum();
    let mut dropped = Vec::new();

    for (&at, added) in kept.iter().zip(added).rev() {
        if projected_bytes <= limit || stays(at) {
            break;
        }

        dropped.push((
            snapshots[at].id,
            DropReason::ExceedsSizeLimit {
                limit,
                projected_bytes,
            },
        ));
        projected_bytes -= added;
    }

    Ok(dropped)
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use jiff::tz::TimeZone;

    use super::{
        A_DAY, Dated, DropReason, KeepReason, RetentionAction, RetentionDecision, RetentionPolicy,
        decided,
    };
    use crate::ids::SnapshotId;

    const NOON: i64 = 1_767_441_600_000_000_000;
    const AN_HOUR: i64 = A_DAY / 24;

    fn dated(number: u8, series: usize, hours_ago: i64) -> Dated {
        Dated {
            id: SnapshotId::from_bytes([number; 16]),
            series,
            created_at_ns: NOON - hours_ago * AN_HOUR,
        }
    }

    fn plan(
        snapshots: &[Dated],
        policy: RetentionPolicy,
        bytes: impl Fn(SnapshotId) -> u64,
    ) -> Vec<RetentionDecision> {
        decided::<Infallible>(snapshots, &policy, &TimeZone::UTC, NOON, |ids| {
            Ok(ids.iter().map(|&id| bytes(id)).collect())
        })
        .expect("nothing can go wrong")
    }

    fn kept(plan: &[RetentionDecision]) -> Vec<bool> {
        plan.iter()
            .map(|decision| matches!(decision.action, RetentionAction::Keep(_)))
            .collect()
    }

    #[test]
    fn every_kind_of_time_keeps_its_own_and_says_why() {
        let snapshots = [
            dated(1, 0, 0),
            dated(2, 0, 1),
            dated(3, 0, 2),
            dated(4, 0, 25),
            dated(5, 0, 24 * 8),
            dated(6, 0, 24 * 40),
            dated(7, 0, 24 * 400),
            dated(8, 0, 24 * 401),
        ];

        let plan = plan(
            &snapshots,
            RetentionPolicy {
                keep_last: 1,
                keep_hourly: 2,
                keep_daily: 2,
                keep_weekly: 2,
                keep_monthly: 2,
                keep_yearly: 3,
                max_total_bytes: None,
            },
            |_| 0,
        );

        assert_eq!(
            kept(&plan),
            [true, true, false, true, true, false, true, false]
        );
        assert_eq!(
            plan[2].action,
            RetentionAction::Drop(DropReason::OutsidePolicy)
        );
        assert!(matches!(
            &plan[1].action,
            RetentionAction::Keep(reasons)
                if reasons.as_slice()
                    == [KeepReason::Hourly { bucket: "2026-01-03 11:00".to_owned() }]
        ));
    }

    #[test]
    fn each_computer_and_folder_is_counted_by_itself() {
        let snapshots = [
            dated(1, 0, 0),
            dated(2, 1, 5),
            dated(3, 0, 26),
            dated(4, 1, 30),
        ];

        let plan = plan(
            &snapshots,
            RetentionPolicy {
                keep_last: 1,
                ..RetentionPolicy::default()
            },
            |_| 0,
        );

        assert_eq!(kept(&plan), [true, true, false, false]);
    }

    #[test]
    fn a_backup_from_the_future_stays_and_pushes_none_out() {
        let snapshots = [dated(1, 0, -24 * 365), dated(2, 0, 1), dated(3, 0, 2)];

        let plan = plan(
            &snapshots,
            RetentionPolicy {
                keep_last: 1,
                ..RetentionPolicy::default()
            },
            |_| 0,
        );

        assert_eq!(kept(&plan), [true, true, false]);
    }

    #[test]
    fn too_large_a_store_loses_the_oldest_first_and_never_the_newest() {
        let snapshots = [
            dated(1, 0, 0),
            dated(2, 0, 30),
            dated(3, 0, 60),
            dated(4, 1, 90),
        ];
        let limited = |limit| {
            kept(&plan(
                &snapshots,
                RetentionPolicy {
                    max_total_bytes: Some(limit),
                    ..RetentionPolicy::default()
                },
                |_| 100,
            ))
        };

        assert_eq!(limited(400), [true, true, true, true]);
        assert_eq!(limited(399), [true, true, false, true]);
        assert_eq!(limited(299), [true, false, false, true]);
        assert_eq!(limited(1), [true, false, false, true]);
    }

    #[test]
    fn an_hour_that_comes_twice_in_autumn_is_two_hours() {
        let zone = TimeZone::get("Europe/Warsaw").expect("the zone is known");
        let before_the_change = 1_792_884_600_000_000_000;
        let snapshots = [0, AN_HOUR].map(|later| Dated {
            id: SnapshotId::from_bytes([later as u8; 16]),
            series: 0,
            created_at_ns: before_the_change + later,
        });

        let plan = decided::<Infallible>(
            &snapshots,
            &RetentionPolicy {
                keep_hourly: 2,
                ..RetentionPolicy::default()
            },
            &zone,
            before_the_change + A_DAY,
            |_| Ok(Vec::new()),
        )
        .expect("nothing can go wrong");

        assert_eq!(kept(&plan), [true, true]);
    }
}
