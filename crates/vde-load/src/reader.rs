use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::Read,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use rustix::{
    fs::{Mode, OFlags, open},
    io::read,
    param::page_size,
    process::getuid,
};

use crate::{
    belongs::Belongs,
    cards::Card,
    chip::{Chip, clock_of},
    graphics::{Client, Drawn, Engine, drawn_by, engines_of},
    machine::{
        Graphics, Machine, Moved, Ticks, memory_in, moved_by_disks, moved_by_networks, share,
        ticks_in,
    },
    network::{Counting, Network},
    process::{Process, Stat, Who, command_in},
    sockets::holders_of_sockets,
};

const LOOKS_EVERY: u32 = 16;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Load {
    pub machine: Machine,
    pub processes: Vec<Process>,
}

#[derive(Debug)]
pub struct Reader {
    proc: PathBuf,
    sys: PathBuf,
    shared: PathBuf,
    text: Vec<u8>,
    page: u64,
    person: u32,
    readings: u32,
    before: Option<Before>,
    known: HashMap<Who, Known>,
    of_the_kernel: HashSet<u32>,
    is_swapped: bool,
    disks: HashMap<String, bool>,
    networks: HashMap<String, bool>,
    chip: Option<Chip>,
    cards: Vec<Card>,
    engines: HashMap<(String, Engine), f32>,
    network: Option<Network>,
}

#[derive(Debug)]
struct Before {
    at: Instant,
    whole: Ticks,
    cores: Vec<Ticks>,
    disk: Moved,
    network: Moved,
}

#[derive(Debug)]
struct Known {
    first: u32,
    last: u32,
    ticks: u64,
    moved: Option<Moved>,
    name: Arc<str>,
    person: u32,
    command: Arc<[String]>,
    belongs: Arc<Belongs>,
    group: Option<u64>,
    draws_by: Vec<String>,
    clients: Vec<Client>,
}

#[derive(Clone, Copy, Debug, Default)]
struct Since {
    gone: Duration,
    ticks: u64,
}

impl Reader {
    pub fn of_this_machine() -> Self {
        Self::below(["/proc", "/sys", "/usr/share"].map(PathBuf::from))
    }

    fn below([proc, sys, shared]: [PathBuf; 3]) -> Self {
        Self {
            proc,
            sys,
            shared,
            text: Vec::new(),
            page: page_size() as u64,
            person: getuid().as_raw(),
            readings: 0,
            before: None,
            known: HashMap::new(),
            of_the_kernel: HashSet::new(),
            is_swapped: false,
            disks: HashMap::new(),
            networks: HashMap::new(),
            chip: None,
            cards: Vec::new(),
            engines: HashMap::new(),
            network: None,
        }
    }

    pub fn hears_of_the_network(&mut self, counting: Counting) {
        self.network.get_or_insert_default().hears(counting);
    }

    pub fn forgets_the_network(&mut self) {
        self.network = None;
    }

    pub fn read(&mut self, now: Instant) -> Load {
        let (mut machine, since) = self.read_the_machine(now);
        let processes = self.read_the_processes(since);

        machine.graphics = self.read_the_graphics();

        self.readings = self.readings.wrapping_add(1);

        Load { machine, processes }
    }

    fn read_the_machine(&mut self, now: Instant) -> (Machine, Since) {
        let (whole, cores) = ticks_in(&self.told("stat"));
        let memory = memory_in(&self.told("meminfo"));

        self.is_swapped = memory.swapped > 0;

        let (disks, networks) = (self.told("diskstats"), self.told("net/dev"));

        let sys = &self.sys;
        let disk = moved_by_disks(&disks, |name| {
            is_a_device(&mut self.disks, &sys.join("block"), name)
        });
        let network = moved_by_networks(&networks, |name| {
            is_a_device(&mut self.networks, &sys.join("class/net"), name)
        });

        let sys = &self.sys;
        let text = &mut self.text;

        let chip = self
            .chip
            .get_or_insert_with(|| Chip::of(&self.proc, sys, text));
        let warmth = chip.warmth(text);
        let clock = clock_of(sys, cores.len(), text);
        let processor_name = Arc::clone(&chip.name);

        let before = self.before.replace(Before {
            at: now,
            whole,
            cores: cores.clone(),
            disk,
            network,
        });
        let mut machine = Machine {
            memory,
            warmth,
            clock,
            processor_name,
            cores: vec![0.0; cores.len()],
            ..Machine::default()
        };
        let Some(before) = before else {
            return (machine, Since::default());
        };
        let gone = now.saturating_duration_since(before.at);

        machine.processor = whole.share_since(before.whole);
        machine.disk = disk.since(before.disk, gone);
        machine.network = network.since(before.network, gone);

        if cores.len() == before.cores.len() {
            machine.cores = cores
                .iter()
                .zip(before.cores)
                .map(|(now, before)| now.share_since(before))
                .collect();
        }

        let since = Since {
            gone,
            ticks: whole.all.saturating_sub(before.whole.all),
        };

        (machine, since)
    }

    fn read_the_graphics(&mut self) -> Vec<Graphics> {
        const LOOKS_FOR_NEW_ONES_EVERY: u32 = 60;

        if self.readings.is_multiple_of(LOOKS_FOR_NEW_ONES_EVERY) {
            self.cards = Card::all_in(&self.sys, &self.shared, &mut self.text);
        }

        let mut all: Vec<Graphics> = self
            .cards
            .iter()
            .map(|card| card.read(&self.engines, &mut self.text))
            .collect();

        all.sort_by_key(|graphics| Reverse(graphics.total));
        all
    }

    fn read_the_processes(&mut self, since: Since) -> Vec<Process> {
        self.engines.clear();

        let Ok(entries) = fs::read_dir(&self.proc) else {
            return Vec::new();
        };
        let mut processes: Vec<Process> = entries
            .flatten()
            .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
            .filter_map(|pid| self.read_a_process(pid, since))
            .collect();
        let readings = self.readings;

        self.known.retain(|_, known| known.last == readings);
        processes.sort_unstable_by_key(|process| process.who);
        self.shares_out_the_network(&mut processes);
        processes
    }

    fn shares_out_the_network(&mut self, processes: &mut [Process]) {
        let Some(network) = &mut self.network else {
            return;
        };
        let own: Vec<(u32, Option<u64>)> = processes
            .iter()
            .filter(|process| process.person == self.person)
            .map(|process| {
                let known = self.known.get(&process.who);

                (process.who.pid, known.and_then(|known| known.group))
            })
            .collect();
        let proc = &self.proc;

        network.is_shared_out(&own, |among| holders_of_sockets(proc, among));

        for process in processes {
            if process.person == self.person {
                process.network = network.of(process.who.pid);
            }
        }
    }

    fn read_a_process(&mut self, pid: u32, since: Since) -> Option<Process> {
        let turn = self.readings.wrapping_add(pid);

        if self.of_the_kernel.contains(&pid) && !turn.is_multiple_of(LOOKS_EVERY) {
            return None;
        }

        let folder = self.proc.join(pid.to_string());
        let stat = Stat::told_by(&short_text_of(&folder.join("stat"), &mut self.text)?)?;

        if stat.is_of_the_kernel {
            self.of_the_kernel.insert(pid);
            return None;
        }

        self.of_the_kernel.remove(&pid);

        let who = Who {
            pid,
            began: stat.began,
        };
        let is_new = !self.known.contains_key(&who);
        let known = self.known.entry(who).or_insert_with(|| Known {
            first: self.readings,
            last: self.readings,
            ticks: if since.ticks == 0 { stat.ticks } else { 0 },
            moved: None,
            name: Arc::from(""),
            person: u32::MAX,
            command: Arc::from([]),
            belongs: Arc::default(),
            group: None,
            draws_by: Vec::new(),
            clients: Vec::new(),
        });
        let age = self.readings.wrapping_sub(known.first);

        known.last = self.readings;

        if is_new || age == 1 || *known.name != *stat.name {
            known.learns_who_it_is(&folder, &self.sys, &stat.name, &mut self.text);
        }

        let is_own = known.person == self.person;
        let ticks = std::mem::replace(&mut known.ticks, stat.ticks);
        let disk = is_own
            .then(|| short_text_of(&folder.join("io"), &mut self.text))
            .flatten()
            .and_then(|told| moved_in(&told))
            .map(|moved| moved.since(known.moved.replace(moved).unwrap_or(moved), since.gone));
        let graphics = is_own
            .then(|| {
                known.draws(
                    &folder,
                    (age, turn),
                    since,
                    &mut self.engines,
                    &mut self.text,
                )
            })
            .flatten();

        Some(Process {
            who,
            parent: stat.parent,
            person: known.person,
            name: Arc::clone(&known.name),
            command: Arc::clone(&known.command),
            belongs: Arc::clone(&known.belongs),
            state: stat.state,
            nice: stat.nice,
            is_real_time: stat.is_real_time,
            threads: stat.threads,
            processor: share(stat.ticks.saturating_sub(ticks), since.ticks),
            memory: self.memory_of(&folder).unwrap_or_default(),
            disk,
            network: None,
            graphics,
        })
    }

    fn memory_of(&mut self, folder: &Path) -> Option<u64> {
        if self.is_swapped {
            let told = short_text_of(&folder.join("status"), &mut self.text)?;

            return own_and_swapped_in(&told);
        }

        let told = short_text_of(&folder.join("statm"), &mut self.text)?;

        Some(own_pages_in(&told)?.saturating_mul(self.page))
    }

    fn told(&mut self, name: &str) -> String {
        text_of(&self.proc.join(name), &mut self.text).unwrap_or_default()
    }
}

impl Known {
    fn learns_who_it_is(&mut self, folder: &Path, sys: &Path, name: &str, text: &mut Vec<u8>) {
        self.name = Arc::from(name);
        self.person = fs::metadata(folder).map_or(self.person, |folder| folder.uid());
        self.command = bytes_of(&folder.join("cmdline"), text)
            .map(command_in)
            .unwrap_or_default()
            .into();

        if let Some(groups) = text_of(&folder.join("cgroup"), text) {
            let belongs = Belongs::told_by(&groups);

            self.group = group_told_by(&groups, &sys.join("fs/cgroup"));

            if *self.belongs != belongs {
                self.belongs = Arc::new(belongs);
            }
        }
    }

    fn draws(
        &mut self,
        folder: &Path,
        (age, turn): (u32, u32),
        since: Since,
        engines: &mut HashMap<(String, Engine), f32>,
        text: &mut Vec<u8>,
    ) -> Option<Drawn> {
        const LOOKS_AT: [u32; 2] = [1, 3];

        if LOOKS_AT.contains(&age) || age > 0 && turn.is_multiple_of(LOOKS_EVERY) {
            self.draws_by = cards_held_in(&folder.join("fd"));
        }

        let mut clients: Vec<Client> = Vec::new();

        for held in &self.draws_by {
            let client = short_text_of(&folder.join("fdinfo").join(held), text)
                .and_then(|told| Client::told_by(&told));

            if let Some(client) = client
                && !clients.iter().any(|known| known.is(&client))
            {
                clients.push(client);
            }
        }

        for (engine, share) in engines_of(&clients, &self.clients, since.gone) {
            *engines.entry(engine).or_default() += share;
        }

        let drawn = drawn_by(&clients, &self.clients, since.gone);

        self.clients = clients;
        drawn
    }
}

fn group_told_by(groups: &str, among: &Path) -> Option<u64> {
    let path = groups.lines().find_map(|line| line.strip_prefix("0::/"))?;
    let group = fs::metadata(among.join(path)).ok()?;

    Some(group.ino())
}

fn is_a_device(known: &mut HashMap<String, bool>, among: &Path, name: &str) -> bool {
    if let Some(is_one) = known.get(name) {
        return *is_one;
    }

    let is_one = among.join(name).join("device").exists();

    known.insert(name.to_owned(), is_one);
    is_one
}

fn cards_held_in(folder: &Path) -> Vec<String> {
    let Ok(held) = fs::read_dir(folder) else {
        return Vec::new();
    };

    held.flatten()
        .filter(|held| fs::read_link(held.path()).is_ok_and(|to| to.starts_with("/dev/dri")))
        .filter_map(|held| held.file_name().into_string().ok())
        .collect()
}

fn moved_in(io: &str) -> Option<Moved> {
    let bytes = |sought: &str| {
        io.lines().find_map(|line| {
            let (name, count) = line.split_once(':')?;

            (name == sought).then(|| count.trim().parse().ok())?
        })
    };

    Some(Moved {
        inward: bytes("read_bytes")?,
        outward: bytes("write_bytes")?,
    })
}

fn own_pages_in(statm: &str) -> Option<u64> {
    let mut pages = statm.split_ascii_whitespace().skip(1);

    let resident: u64 = pages.next()?.parse().ok()?;
    let shared: u64 = pages.next()?.parse().ok()?;

    Some(resident.saturating_sub(shared))
}

fn own_and_swapped_in(status: &str) -> Option<u64> {
    let bytes = |sought: &str| -> Option<u64> {
        let told = status.lines().find_map(|line| line.strip_prefix(sought))?;
        let kibibytes: u64 = told.split_ascii_whitespace().next()?.parse().ok()?;

        Some(kibibytes << 10)
    };

    Some(bytes("RssAnon:")?.saturating_add(bytes("VmSwap:").unwrap_or_default()))
}

fn bytes_of<'a>(path: &Path, text: &'a mut Vec<u8>) -> Option<&'a [u8]> {
    text.clear();
    File::open(path).ok()?.read_to_end(text).ok()?;
    Some(text)
}

pub(crate) fn short_text_of(path: &Path, text: &mut Vec<u8>) -> Option<String> {
    const LONGEST: usize = 8192;

    text.resize(LONGEST, 0);

    let file = open(path, OFlags::RDONLY | OFlags::CLOEXEC, Mode::empty()).ok()?;
    let length = read(&file, text.as_mut_slice()).ok()?;

    Some(String::from_utf8_lossy(&text[..length]).into_owned())
}

fn text_of(path: &Path, text: &mut Vec<u8>) -> Option<String> {
    bytes_of(path, text).map(|told| String::from_utf8_lossy(told).into_owned())
}

#[cfg(test)]
#[path = "reader/tests.rs"]
mod tests;
