use std::{sync::Arc, time::Duration};

use crate::graphics::Engine;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Flow {
    pub inward: f64,
    pub outward: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Memory {
    pub used: u64,
    pub total: u64,
    pub swapped: u64,
    pub swap: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Graphics {
    pub name: Arc<str>,
    pub is_asleep: bool,
    pub busy: Option<f32>,
    pub used: Option<u64>,
    pub total: Option<u64>,
    pub warmth: Option<f32>,
    pub clock: Option<u64>,
    pub power: Option<f32>,
    pub engines: Vec<(Engine, f32)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Machine {
    pub processor: f32,
    pub processor_name: Arc<str>,
    pub cores: Vec<f32>,
    pub clock: Option<u64>,
    pub warmth: Option<f32>,
    pub memory: Memory,
    pub graphics: Vec<Graphics>,
    pub disk: Flow,
    pub network: Flow,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Ticks {
    pub busy: u64,
    pub all: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Moved {
    pub inward: u64,
    pub outward: u64,
}

impl Ticks {
    fn told_by(fields: &str) -> Self {
        const OF_GUESTS: usize = 8;
        const RESTS: [usize; 2] = [3, 4];

        let mut ticks = Self::default();

        for (at, count) in fields
            .split_ascii_whitespace()
            .take(OF_GUESTS)
            .map(|field| field.parse::<u64>().unwrap_or_default())
            .enumerate()
        {
            ticks.all = ticks.all.saturating_add(count);

            if !RESTS.contains(&at) {
                ticks.busy = ticks.busy.saturating_add(count);
            }
        }

        ticks
    }

    pub fn share_since(self, before: Self) -> f32 {
        let all = self.all.saturating_sub(before.all);

        share(self.busy.saturating_sub(before.busy), all)
    }
}

impl Moved {
    pub fn since(self, before: Self, gone: Duration) -> Flow {
        let each_second = |now: u64, before: u64| {
            let gone = gone.as_secs_f64();

            if gone > 0.0 {
                now.saturating_sub(before) as f64 / gone
            } else {
                0.0
            }
        };

        Flow {
            inward: each_second(self.inward, before.inward),
            outward: each_second(self.outward, before.outward),
        }
    }

    pub fn beyond(self, before: Self) -> Self {
        let beyond = |now: u64, before: u64| now.checked_sub(before).unwrap_or(now);

        Self {
            inward: beyond(self.inward, before.inward),
            outward: beyond(self.outward, before.outward),
        }
    }

    pub fn joined(self, other: Self) -> Self {
        Self {
            inward: self.inward.saturating_add(other.inward),
            outward: self.outward.saturating_add(other.outward),
        }
    }
}

pub(crate) fn share(part: u64, whole: u64) -> f32 {
    if whole == 0 {
        0.0
    } else {
        (part as f64 / whole as f64).min(1.0) as f32
    }
}

pub(crate) fn ticks_in(stat: &str) -> (Ticks, Vec<Ticks>) {
    let mut whole = Ticks::default();
    let mut cores = Vec::new();

    for line in stat.lines() {
        let Some((name, fields)) = line.split_once(' ') else {
            continue;
        };

        match name.strip_prefix("cpu") {
            Some("") => whole = Ticks::told_by(fields),
            Some(_) => cores.push(Ticks::told_by(fields)),
            None => break,
        }
    }

    (whole, cores)
}

pub(crate) fn memory_in(meminfo: &str) -> Memory {
    let bytes = |sought: &str| {
        meminfo
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;

                (name == sought).then(|| kibibytes_in(value))?
            })
            .unwrap_or_default()
    };
    let (total, swap) = (bytes("MemTotal"), bytes("SwapTotal"));

    Memory {
        used: total.saturating_sub(bytes("MemAvailable")),
        total,
        swapped: swap.saturating_sub(bytes("SwapFree")),
        swap,
    }
}

pub(crate) fn kibibytes_in(value: &str) -> Option<u64> {
    let mut words = value.split_ascii_whitespace();

    let number: u64 = words.next()?.parse().ok()?;

    Some(match words.next() {
        Some("KiB" | "kB") => number.saturating_mul(1 << 10),
        Some("MiB") => number.saturating_mul(1 << 20),
        _ => number,
    })
}

pub(crate) fn moved_by_disks(diskstats: &str, mut is_a_disk: impl FnMut(&str) -> bool) -> Moved {
    const SECTOR: u64 = 512;

    diskstats
        .lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_ascii_whitespace().collect();
            let sectors = |at: usize| fields.get(at)?.parse::<u64>().ok();

            Some((
                *fields.get(2)?,
                Moved {
                    inward: sectors(5)?.saturating_mul(SECTOR),
                    outward: sectors(9)?.saturating_mul(SECTOR),
                },
            ))
        })
        .filter(|(name, _)| is_a_disk(name))
        .map(|(_, moved)| moved)
        .fold(Moved::default(), Moved::joined)
}

pub(crate) fn moved_by_networks(told: &str, mut is_a_card: impl FnMut(&str) -> bool) -> Moved {
    let all: Vec<(&str, Moved)> = told
        .lines()
        .filter_map(|line| {
            let (name, counts) = line.split_once(':')?;
            let counts: Vec<&str> = counts.split_ascii_whitespace().collect();
            let bytes = |at: usize| counts.get(at)?.parse::<u64>().ok();

            Some((
                name.trim(),
                Moved {
                    inward: bytes(0)?,
                    outward: bytes(8)?,
                },
            ))
        })
        .filter(|(name, _)| *name != "lo")
        .collect();
    let (cards, others): (Vec<_>, Vec<_>) = all.into_iter().partition(|(name, _)| is_a_card(name));

    let counted = if cards.is_empty() { others } else { cards };

    counted
        .into_iter()
        .map(|(_, moved)| moved)
        .fold(Moved::default(), Moved::joined)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{
        Flow, Memory, Moved, Ticks, kibibytes_in, memory_in, moved_by_disks, moved_by_networks,
        ticks_in,
    };

    #[test]
    fn waiting_and_resting_is_not_work_and_what_guests_did_is_counted_once() {
        let (whole, cores) = ticks_in(
            "cpu  10 5 5 70 10 0 0 0 10 0\ncpu0 10 0 0 40 0 0 0 0 10 0\ncpu1 0 5 5 30 10 0 0 0 0 0\nintr 5\n",
        );

        assert_eq!(whole, Ticks { busy: 20, all: 100 });
        assert_eq!(
            cores,
            [Ticks { busy: 10, all: 50 }, Ticks { busy: 10, all: 50 }]
        );
        assert_eq!(whole.share_since(Ticks { busy: 10, all: 80 }), 0.5);
        assert_eq!(whole.share_since(whole), 0.0);
    }

    #[test]
    fn memory_that_can_be_had_again_counts_as_free() {
        let told = "MemTotal:       1000 kB\nMemFree:         100 kB\nMemAvailable:    600 kB\nSwapTotal:  200 kB\nSwapFree:   150 kB\n";

        assert_eq!(
            memory_in(told),
            Memory {
                used: 400 << 10,
                total: 1000 << 10,
                swapped: 50 << 10,
                swap: 200 << 10,
            }
        );
        assert_eq!(kibibytes_in("\t3 MiB"), Some(3 << 20));
        assert_eq!(kibibytes_in("0"), Some(0));
        assert_eq!(kibibytes_in(""), None);
    }

    #[test]
    fn only_real_disks_are_counted_so_that_nothing_is_counted_twice() {
        let told = " 259 0 nvme0n1 10 0 100 0 5 0 50 0 0 0 0\n 259 1 nvme0n1p1 10 0 100 0 5 0 50 0 0 0 0\n 253 0 dm-0 9 0 90 0 0 0 0 0 0 0 0\n   7 0 loop0\n";

        assert_eq!(
            moved_by_disks(told, |name| name == "nvme0n1"),
            Moved {
                inward: 51_200,
                outward: 25_600,
            }
        );
    }

    #[test]
    fn a_tunnel_goes_through_a_card_and_counts_only_where_there_is_none() {
        let told = "Inter-|   Receive\n face |bytes\n    lo: 9 0 0 0 0 0 0 0 9 0 0 0 0 0 0 0\n  eth0: 100 1 0 0 0 0 0 0 20 1 0 0 0 0 0 0\n  tun0:90 1 0 0 0 0 0 0 10 1 0 0 0 0 0 0\n";

        assert_eq!(
            moved_by_networks(told, |name| name == "eth0"),
            Moved {
                inward: 100,
                outward: 20,
            }
        );
        assert_eq!(
            moved_by_networks(told, |_| false),
            Moved {
                inward: 190,
                outward: 30,
            }
        );
    }

    #[test]
    fn what_was_moved_is_told_for_each_second_and_never_backwards() {
        let before = Moved {
            inward: 1_000,
            outward: 500,
        };
        let now = Moved {
            inward: 5_000,
            outward: 100,
        };

        assert_eq!(
            now.since(before, Duration::from_secs(2)),
            Flow {
                inward: 2_000.0,
                outward: 0.0,
            }
        );
        assert_eq!(now.since(before, Duration::ZERO), Flow::default());
    }
}
