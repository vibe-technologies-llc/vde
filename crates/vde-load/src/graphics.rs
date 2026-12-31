use std::{collections::HashMap, time::Duration};

use crate::machine::kibibytes_in;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drawn {
    pub busy: f32,
    pub memory: u64,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Engine {
    Drawing,
    Video,
    Computing,
    Copying,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Client {
    card: String,
    number: u64,
    engines: HashMap<String, Spent>,
    memory: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Spent {
    nanoseconds: Option<u64>,
    cycles: Option<u64>,
    all_cycles: Option<u64>,
    alike: Option<u64>,
}

impl Engine {
    pub const ALL: [Self; 4] = [Self::Drawing, Self::Video, Self::Computing, Self::Copying];

    fn called(name: &str) -> Option<Self> {
        match name {
            "gfx" | "render" | "rcs" => Some(Self::Drawing),
            "compute" | "ccs" => Some(Self::Computing),
            "dma" | "copy" | "bcs" => Some(Self::Copying),
            "dec" | "jpeg" | "video" | "video-enhance" | "vcs" | "vecs" => Some(Self::Video),
            name if name.starts_with("enc") => Some(Self::Video),
            _ => None,
        }
    }
}

impl Client {
    pub fn told_by(fdinfo: &str) -> Option<Self> {
        let told: Vec<(&str, &str)> = fdinfo
            .lines()
            .filter_map(|line| {
                let (name, value) = line.split_once(':')?;

                Some((name.strip_prefix("drm-")?, value.trim()))
            })
            .collect();
        let of = |sought: &str| {
            told.iter()
                .find(|(name, _)| *name == sought)
                .map(|(_, value)| *value)
        };
        let number = of("client-id")?.parse().ok()?;
        let mut engines: HashMap<String, Spent> = HashMap::new();

        for (name, value) in &told {
            let value = value
                .split_ascii_whitespace()
                .next()
                .and_then(|number| number.parse::<u64>().ok());

            if let Some(engine) = name.strip_prefix("engine-capacity-") {
                engines.entry(engine.to_owned()).or_default().alike = value;
            } else if let Some(engine) = name.strip_prefix("engine-") {
                engines.entry(engine.to_owned()).or_default().nanoseconds = value;
            } else if let Some(engine) = name.strip_prefix("total-cycles-") {
                engines.entry(engine.to_owned()).or_default().all_cycles = value;
            } else if let Some(engine) = name.strip_prefix("cycles-") {
                engines.entry(engine.to_owned()).or_default().cycles = value;
            }
        }

        Some(Self {
            card: of("pdev").unwrap_or_default().to_owned(),
            number,
            engines,
            memory: memory_among(&told),
        })
    }

    pub fn is(&self, other: &Self) -> bool {
        (&self.card, self.number) == (&other.card, other.number)
    }
}

impl Spent {
    fn share_since(self, before: Self, gone: Duration) -> f32 {
        let more = |now: Option<u64>, before: Option<u64>| {
            Some(now?.saturating_sub(before.unwrap_or_default()) as f64)
        };
        let share = match (
            more(self.nanoseconds, before.nanoseconds),
            more(self.cycles, before.cycles),
            more(self.all_cycles, before.all_cycles),
        ) {
            (Some(spent), ..) if !gone.is_zero() => spent / gone.as_nanos() as f64,
            (None, Some(cycles), Some(all)) if all > 0.0 => cycles / all,
            _ => 0.0,
        };

        (share / self.alike.unwrap_or(1).max(1) as f64) as f32
    }
}

fn shares_of<'a>(
    now: &'a [Client],
    before: &[Client],
    gone: Duration,
) -> HashMap<(&'a str, &'a str), f32> {
    let mut shares: HashMap<(&str, &str), f32> = HashMap::new();

    for client in now {
        let Some(known) = before.iter().find(|known| known.is(client)) else {
            continue;
        };

        for (engine, spent) in &client.engines {
            let before = known.engines.get(engine).copied().unwrap_or_default();

            *shares.entry((&client.card, engine)).or_default() += spent.share_since(before, gone);
        }
    }

    shares
}

pub(crate) fn engines_of(
    now: &[Client],
    before: &[Client],
    gone: Duration,
) -> Vec<((String, Engine), f32)> {
    let shares = shares_of(now, before, gone);
    let known = |engine| {
        now.iter()
            .map(move |client| ((client.card.clone(), engine), 0.0))
    };

    shares
        .into_iter()
        .filter_map(|((card, name), share)| Some(((card.to_owned(), Engine::called(name)?), share)))
        .chain(Engine::ALL.into_iter().flat_map(known))
        .collect()
}

pub(crate) fn drawn_by(now: &[Client], before: &[Client], gone: Duration) -> Option<Drawn> {
    if now.is_empty() {
        return None;
    }

    Some(Drawn {
        busy: shares_of(now, before, gone)
            .into_values()
            .fold(0.0, f32::max)
            .min(1.0),
        memory: now.iter().map(|client| client.memory).sum(),
    })
}

fn memory_among(told: &[(&str, &str)]) -> u64 {
    const KINDS: [&str; 2] = ["resident-", "memory-"];
    const OF_THE_CARD: [&str; 2] = ["vram", "local"];

    KINDS
        .into_iter()
        .find_map(|kind| {
            let regions: Vec<(&str, u64)> = told
                .iter()
                .filter_map(|(name, value)| Some((name.strip_prefix(kind)?, kibibytes_in(value)?)))
                .collect();
            let is_of_the_card =
                |region: &str| OF_THE_CARD.iter().any(|name| region.starts_with(name));

            let has_its_own = regions.iter().any(|(region, _)| is_of_the_card(region));

            (!regions.is_empty()).then(|| {
                regions
                    .iter()
                    .filter(|(region, _)| !has_its_own || is_of_the_card(region))
                    .map(|(_, bytes)| bytes)
                    .sum()
            })
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Client, Drawn, drawn_by};

    const SECOND: Duration = Duration::from_secs(1);

    fn client(told: &str) -> Client {
        Client::told_by(told).unwrap()
    }

    fn of_amd(number: u32, gfx: u64, compute: u64) -> Client {
        client(&format!(
            "pos:\t0\ndrm-driver:\tamdgpu\ndrm-client-id:\t{number}\ndrm-pdev:\t0000:03:00.0\ndrm-resident-vram:\t1024 KiB\ndrm-resident-gtt:\t64 KiB\ndrm-memory-vram:\t9 KiB\ndrm-engine-gfx:\t{gfx} ns\ndrm-engine-compute:\t{compute} ns\n"
        ))
    }

    #[test]
    fn the_busiest_engine_counts_and_what_several_clients_do_on_it_is_added() {
        let before = [of_amd(1, 0, 0), of_amd(2, 100, 0)];
        let now = [
            of_amd(1, 200_000_000, 400_000_000),
            of_amd(2, 300_000_100, 0),
        ];

        let drawn = drawn_by(&now, &before, SECOND).unwrap();

        assert!((drawn.busy - 0.5).abs() < 0.001, "{}", drawn.busy);
        assert_eq!(drawn.memory, 2 << 20);
    }

    #[test]
    fn a_client_that_was_not_there_before_only_tells_its_memory() {
        let drawn = drawn_by(&[of_amd(7, u64::MAX, 0)], &[of_amd(1, 0, 0)], SECOND);

        assert_eq!(
            drawn,
            Some(Drawn {
                busy: 0.0,
                memory: 1 << 20,
            })
        );
        assert_eq!(drawn_by(&[], &[], SECOND), None);
    }

    #[test]
    fn cards_that_count_in_cycles_and_those_with_several_engines_alike_are_understood() {
        let told = |cycles: u64, all: u64| {
            client(&format!(
                "drm-client-id:\t3\ndrm-pdev:\t0000:00:02.0\ndrm-resident-system:\t2048 KiB\ndrm-cycles-ccs:\t{cycles}\ndrm-total-cycles-ccs:\t{all}\ndrm-engine-capacity-ccs:\t4\n"
            ))
        };
        let drawn = drawn_by(&[told(300, 1_100)], &[told(100, 100)], SECOND).unwrap();

        assert!((drawn.busy - 0.05).abs() < 0.001, "{}", drawn.busy);
        assert_eq!(drawn.memory, 2 << 20);
    }

    #[test]
    fn what_is_no_client_of_a_card_is_none() {
        assert_eq!(Client::told_by("pos:\t0\nflags:\t02\n"), None);
        assert_eq!(Client::told_by("drm-driver:\tnvidia-drm\n"), None);
    }
}
