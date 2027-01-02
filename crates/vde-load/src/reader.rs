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
        Drive, Flow, Graphics, Link, Machine, Moved, Ticks, Worked, memory_in, moved_by_networks,
        share, ticks_in, worked_by_disks,
    },
    network::{Counting, Network},
    past::Moment,
    process::{Process, Stat, Who, command_in},
    room::free_by_drive,
    sockets::holders_of_sockets,
};

const LOOKS_EVERY: u32 = 16;
const LOOKS_FOR_ROOM_EVERY: u32 = 10;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Load {
    pub machine: Machine,
    pub processes: Vec<Process>,
    pub is_measured: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wants {
    pub processes: bool,
    pub memory: bool,
    pub disk: bool,
    pub graphics: bool,
    pub chip: bool,
    pub room: bool,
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
    disks: HashMap<String, Option<Disk>>,
    networks: HashMap<String, bool>,
    links: HashMap<String, Link>,
    free: HashMap<String, u64>,
    wanted: Wants,
    has_read_the_processes: bool,
    chip: Option<Chip>,
    warmth: Option<f32>,
    clock: Option<u64>,
    cards: Vec<Card>,
    engines: HashMap<(String, Engine), f32>,
    network: Option<Network>,
}

#[derive(Debug)]
struct Before {
    at: Instant,
    whole: Ticks,
    cores: Vec<Ticks>,
    drives: HashMap<String, Worked>,
    links: HashMap<String, Moved>,
}

#[derive(Clone, Debug)]
struct Disk {
    name: Arc<str>,
    size: u64,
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
    memory: u64,
    disk: Option<Flow>,
    graphics: Option<Drawn>,
    is_looked_for_cards: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct Since {
    gone: Duration,
    ticks: u64,
}

impl Wants {
    pub const EVERYTHING: Self = Self {
        processes: true,
        memory: true,
        disk: true,
        graphics: true,
        chip: true,
        room: true,
    };

    #[must_use]
    pub const fn known_of(self, moment: Moment) -> Moment {
        const UNKNOWN: Moment = Moment::UNKNOWN;

        Moment {
            memory: if self.memory {
                moment.memory
            } else {
                UNKNOWN.memory
            },
            graphics: if self.graphics {
                moment.graphics
            } else {
                UNKNOWN.graphics
            },
            disk: if self.disk { moment.disk } else { UNKNOWN.disk },
            written: if self.disk {
                moment.written
            } else {
                UNKNOWN.written
            },
            ..moment
        }
    }

    pub const fn asks_for_more_than(self, other: Self) -> bool {
        self.processes && !other.processes
            || self.memory && !other.memory
            || self.disk && !other.disk
            || self.graphics && !other.graphics
            || self.room && !other.room
    }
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
            links: HashMap::new(),
            free: HashMap::new(),
            wanted: Wants::default(),
            has_read_the_processes: false,
            chip: None,
            warmth: None,
            clock: None,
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

    pub fn read(&mut self, now: Instant, wants: Wants) -> Load {
        let before = std::mem::replace(&mut self.wanted, wants);
        let is_measured = self.before.is_some() && !wants.asks_for_more_than(before);
        let (mut machine, since) = self.read_the_machine(now);

        let reads_the_processes =
            wants.processes || self.cards.iter().any(Card::is_told_by_what_draws);
        let has_read_them =
            std::mem::replace(&mut self.has_read_the_processes, reads_the_processes);

        let processes = if reads_the_processes {
            self.read_the_processes(if has_read_them {
                since
            } else {
                Since::default()
            })
        } else {
            self.engines.clear();
            Vec::new()
        };

        machine.graphics = self.read_the_graphics();

        self.readings = self.readings.wrapping_add(1);

        Load {
            machine,
            processes: if wants.processes {
                processes
            } else {
                Vec::new()
            },
            is_measured,
        }
    }

    fn read_the_machine(&mut self, now: Instant) -> (Machine, Since) {
        let (whole, cores) = ticks_in(&self.told("stat"));
        let memory = memory_in(&self.told("meminfo"));

        self.is_swapped = memory.swapped > 0;

        let before = self.before.take();
        let gone = before.as_ref().map_or(Duration::ZERO, |before| {
            now.saturating_duration_since(before.at)
        });

        let (drives, worked) = self.read_the_drives(before.as_ref(), gone);
        let (links, moved) = self.read_the_links(before.as_ref(), gone);

        let mut machine = Machine {
            memory,
            cores: vec![0.0; cores.len()],
            disk: drives
                .iter()
                .map(|drive| drive.flow)
                .fold(Flow::default(), Flow::joined),
            network: links
                .iter()
                .map(|link| link.flow)
                .fold(Flow::default(), Flow::joined),
            drives,
            links,
            ..Machine::default()
        };

        if self.wanted.chip || self.chip.is_none() {
            let (sys, text) = (&self.sys, &mut self.text);

            let chip = self
                .chip
                .get_or_insert_with(|| Chip::of(&self.proc, sys, text));

            self.warmth = chip.warmth(text);
            self.clock = clock_of(sys, cores.len(), text);
        }

        if let Some(chip) = &self.chip {
            machine.warmth = self.warmth;
            machine.clock = self.clock;
            machine.processor_name = Arc::clone(&chip.name);
        }

        let since = before.map(|before| {
            machine.processor = whole.share_since(before.whole);

            if cores.len() == before.cores.len() {
                machine.cores = cores
                    .iter()
                    .zip(before.cores)
                    .map(|(now, before)| now.share_since(before))
                    .collect();
            }

            Since {
                gone,
                ticks: whole.all.saturating_sub(before.whole.all),
            }
        });

        self.before = Some(Before {
            at: now,
            whole,
            cores,
            drives: worked,
            links: moved,
        });
        (machine, since.unwrap_or_default())
    }

    fn read_the_drives(
        &mut self,
        before: Option<&Before>,
        gone: Duration,
    ) -> (Vec<Drive>, HashMap<String, Worked>) {
        if self.wanted.room && self.readings.is_multiple_of(LOOKS_FOR_ROOM_EVERY)
            || self.wanted.room && self.free.is_empty()
        {
            self.free = free_by_drive(&self.proc, &self.sys);
        }

        let told = self.told("diskstats");
        let blocks = self.sys.join("block");
        let (known, text) = (&mut self.disks, &mut self.text);

        let worked = worked_by_disks(&told, |name| {
            if !known.contains_key(name) {
                known.insert(name.to_owned(), Disk::among(&blocks, name, text));
            }

            known.get(name).is_some_and(Option::is_some)
        });

        let drives = worked
            .iter()
            .filter_map(|(id, now)| {
                let Disk { name, size } = self.disks.get(*id)?.clone()?;
                let then = before
                    .and_then(|before| before.drives.get(*id))
                    .unwrap_or(now);

                Some(Drive {
                    id: Arc::from(*id),
                    name,
                    size,
                    flow: now.moved.since(then.moved, gone),
                    busy: now.share_since(*then, gone),
                    free: self.free.get(*id).copied(),
                })
            })
            .collect();
        let worked = worked
            .into_iter()
            .map(|(id, worked)| (id.to_owned(), worked))
            .collect();

        (drives, worked)
    }

    fn read_the_links(
        &mut self,
        before: Option<&Before>,
        gone: Duration,
    ) -> (Vec<Link>, HashMap<String, Moved>) {
        let told = self.told("net/dev");
        let among = self.sys.join("class/net");

        let moved = moved_by_networks(&told, |name| is_a_device(&mut self.networks, &among, name));
        let is_due = self.readings.is_multiple_of(LOOKS_EVERY);

        let links = moved
            .iter()
            .map(|(id, now)| {
                if is_due || !self.links.contains_key(*id) {
                    let link = link_called(id, &among, &mut self.text);

                    self.links.insert((*id).to_owned(), link);
                }

                let then = before
                    .and_then(|before| before.links.get(*id))
                    .unwrap_or(now);

                Link {
                    flow: now.since(*then, gone),
                    ..self.links.get(*id).cloned().unwrap_or_default()
                }
            })
            .collect();
        let moved = moved
            .into_iter()
            .map(|(id, moved)| (id.to_owned(), moved))
            .collect();

        (links, moved)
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
            memory: 0,
            disk: None,
            graphics: None,
            is_looked_for_cards: false,
        });
        let age = self.readings.wrapping_sub(known.first);

        known.last = self.readings;

        if is_new || age == 1 || *known.name != *stat.name {
            known.learns_who_it_is(&folder, &self.sys, &stat.name, &mut self.text);
        }

        let is_own = known.person == self.person;
        let ticks = std::mem::replace(&mut known.ticks, stat.ticks);
        let wants = self.wanted;

        if !is_own {
            (known.disk, known.graphics) = (None, None);
        } else if wants.disk {
            known.disk = short_text_of(&folder.join("io"), &mut self.text)
                .and_then(|told| moved_in(&told))
                .map(|moved| moved.since(known.moved.replace(moved).unwrap_or(moved), since.gone));
        } else {
            known.moved = None;
        }

        if is_own && (wants.graphics || self.cards.iter().any(Card::is_told_by_what_draws)) {
            known.graphics = known.draws(
                &folder,
                (age, turn),
                since,
                &mut self.engines,
                &mut self.text,
            );
        } else {
            known.is_looked_for_cards = false;
            known.clients.clear();
        }

        if wants.memory {
            known.memory =
                memory_of(&folder, self.is_swapped, self.page, &mut self.text).unwrap_or_default();
        }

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
            memory: known.memory,
            disk: known.disk,
            network: None,
            graphics: known.graphics,
        })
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

        let is_asked_for_anew = !std::mem::replace(&mut self.is_looked_for_cards, true);

        if LOOKS_AT.contains(&age)
            || age > 0 && (is_asked_for_anew || turn.is_multiple_of(LOOKS_EVERY))
        {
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

impl Disk {
    fn among(blocks: &Path, name: &str, text: &mut Vec<u8>) -> Option<Self> {
        const SECTOR: u64 = 512;

        let folder = blocks.join(name);

        if !folder.join("device").exists() {
            return None;
        }

        let sectors: u64 = short_text_of(&folder.join("size"), text)
            .and_then(|told| told.trim().parse().ok())
            .unwrap_or_default();
        let called = short_text_of(&folder.join("device/model"), text)
            .map(|told| told.trim().to_owned())
            .filter(|called| !called.is_empty())
            .unwrap_or_else(|| name.to_owned());

        Some(Self {
            name: called.into(),
            size: sectors.saturating_mul(SECTOR),
        })
    }
}

fn link_called(id: &str, among: &Path, text: &mut Vec<u8>) -> Link {
    let folder = among.join(id);

    Link {
        id: Arc::from(id),
        is_wireless: folder.join("wireless").exists(),
        megabits: short_text_of(&folder.join("speed"), text)
            .and_then(|told| told.trim().parse().ok())
            .filter(|megabits| *megabits > 0),
        flow: Flow::default(),
    }
}

fn memory_of(folder: &Path, is_swapped: bool, page: u64, text: &mut Vec<u8>) -> Option<u64> {
    if is_swapped {
        return own_and_swapped_in(&short_text_of(&folder.join("status"), text)?);
    }

    let told = short_text_of(&folder.join("statm"), text)?;

    Some(own_pages_in(&told)?.saturating_mul(page))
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
