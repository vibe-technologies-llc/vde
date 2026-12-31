use std::{
    io,
    os::fd::OwnedFd,
    time::{Duration, Instant},
};

use rustix::{io::Errno, time::ClockId};

use crate::{
    error::{Error, Result},
    memory::Region,
};

const STATUS: u64 = 0;
const ANSWERED: u64 = 8;
const REQUIRED: u64 = 12;
const PENDING: u64 = 16;
const SIGNALLED_AT: u64 = 32;
const AWOKE_AT: u64 = 40;
const FINISHED_AT: u64 = 48;
const SIGNALLED_BEFORE: u64 = 56;
const AWOKE_BEFORE: u64 = 496;
const FINISHED_BEFORE: u64 = 504;
const OUR_VERSION: u64 = 540;
const DRIVER_WE_FOLLOW: u64 = 548;
const DRIVER: u64 = 552;
const FLAGS: u64 = 556;
const CLOCK: u64 = 560;
const OFFSET: u64 = 760;

const CLOCK_ID: u64 = 4;
const CLOCK_NOW: u64 = 72;
const CLOCK_RATE: u64 = 80;
const CLOCK_POSITION: u64 = 88;
const CLOCK_DURATION: u64 = 96;
const CLOCK_NEXT: u64 = 120;
const CLOCK_WANTED_RATE: u64 = 128;
const CLOCK_WANTED_DURATION: u64 = 136;
const CLOCK_CYCLE: u64 = 148;

const IS_WATCHED: u32 = 1;
const IS_ASYNC: u32 = 2;

const NEEDS_DATA: u32 = 1;
const HAS_DATA: u32 = 2;
const NO_BUFFER: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
enum Status {
    Waits = 0,
    Triggered = 1,
    Awake = 2,
    Finished = 3,
    Inactive = 4,
}

#[derive(Debug)]
pub struct Target {
    pub id: u32,
    pub record: Region,
    pub wakes: OwnedFd,
}

#[derive(Debug)]
pub struct Transport {
    pub record: Region,
    pub woken: OwnedFd,
    pub tells: OwnedFd,
}

#[derive(Debug)]
pub struct Peer {
    pub mix: u32,
    pub exchange: Option<Region>,
}

#[derive(Debug, Default)]
pub struct Graph {
    pub transport: Option<Transport>,
    pub clock: Option<Region>,
    pub position: Option<Region>,
    pub targets: Vec<Target>,
    pub peers: Vec<Peer>,
    is_running: bool,
    next: Option<u32>,
}

impl Status {
    const fn of(number: u32) -> Self {
        match number {
            0 => Self::Waits,
            1 => Self::Triggered,
            2 => Self::Awake,
            3 => Self::Finished,
            _ => Self::Inactive,
        }
    }
}

impl Target {
    fn trigger(&self, now: u64) -> Result<()> {
        let pending = self.record.word(PENDING)?.wrapping_sub(1);

        self.record.put(PENDING, pending)?;

        if pending == 0 && Status::of(self.record.word(STATUS)?) == Status::Waits {
            self.record.put(STATUS, Status::Triggered as u32)?;
            self.record.put_long(SIGNALLED_AT, now)?;
            signal(&self.wakes)?;
        }

        Ok(())
    }

    fn is_made_ready(&self, driver: u32) -> Result<bool> {
        self.record.put(DRIVER, driver)?;
        self.record.put(PENDING, self.record.word(REQUIRED)?)?;

        if self.record.word(DRIVER_WE_FOLLOW)? != driver
            || Status::of(self.record.word(STATUS)?) == Status::Inactive
        {
            return Ok(false);
        }

        self.record.put(STATUS, Status::Waits as u32)?;

        for (from, to) in [
            (SIGNALLED_AT, SIGNALLED_BEFORE),
            (AWOKE_AT, AWOKE_BEFORE),
            (FINISHED_AT, FINISHED_BEFORE),
        ] {
            self.record.put_long(to, self.record.long(from)?)?;
        }

        Ok(self.record.word(FLAGS)? & IS_ASYNC == 0)
    }
}

impl Peer {
    fn give(&self, buffer: Option<u32>, cycle: u32) -> Result<()> {
        const ONE_OF_TWO: u64 = 8;

        let Some(exchange) = &self.exchange else {
            return Ok(());
        };
        let at = if exchange.length() >= 2 * ONE_OF_TWO {
            u64::from(cycle.wrapping_add(1) & 1) * ONE_OF_TWO
        } else {
            0
        };
        let status = if buffer.is_some() {
            HAS_DATA
        } else {
            NEEDS_DATA
        };
        let [first, second] = [status, buffer.unwrap_or(NO_BUFFER)].map(u32::to_ne_bytes);

        exchange.put_all(at, &[first, second].concat())
    }
}

impl Graph {
    pub fn is_taken_over(&mut self, transport: Transport) -> Result<()> {
        const VERSION: u32 = 1;

        transport.record.put(OUR_VERSION, VERSION)?;
        self.targets.clear();
        self.clock = Some(transport.record.part(CLOCK));
        self.position = self.clock.clone();
        self.transport = Some(transport);
        Ok(())
    }

    pub fn follows_its_driver(&self) -> Result<()> {
        if let (Some(transport), Some(position)) = (&self.transport, &self.position) {
            transport
                .record
                .put(DRIVER_WE_FOLLOW, position.word(CLOCK_ID)?)?;
        }

        Ok(())
    }

    pub fn runs(&mut self, is_running: bool) -> Result<()> {
        if let Some(transport) = &self.transport
            && self.is_running != is_running
        {
            let status = if is_running {
                drain(&transport.woken)?;
                Status::Finished
            } else {
                Status::Inactive
            };

            transport.record.put(STATUS, status as u32)?;
        }

        self.is_running = is_running;
        self.next = None;
        Ok(())
    }

    pub const fn is_running(&self) -> bool {
        self.is_running
    }

    pub fn has_one_unseen(&self) -> Result<bool> {
        Ok(self.next.is_some() || self.is_anyone_at_it()?)
    }

    pub fn is_done(&self) -> Result<bool> {
        Ok(self.transport.is_some() && !self.is_anyone_at_it()?)
    }

    fn is_anyone_at_it(&self) -> Result<bool> {
        let Some(position) = &self.position else {
            return Ok(false);
        };
        let driver = position.word(CLOCK_ID)?;
        let are_others_there = self.targets.iter().any(|target| target.id != driver);

        for target in &self.targets {
            if are_others_there && target.id == driver {
                continue;
            }

            let status = Status::of(target.record.word(STATUS)?);
            let is_at_it = matches!(status, Status::Waits | Status::Triggered | Status::Awake);

            if is_at_it && target.record.word(DRIVER_WE_FOLLOW)? == driver {
                return Ok(true);
            }
        }

        Ok(false)
    }

    pub fn show(&mut self, buffer: u32) -> Result<()> {
        if !self.is_running {
            return Ok(());
        }

        if self.drives()? {
            self.drive(buffer)
        } else {
            self.next = Some(buffer);
            Ok(())
        }
    }

    pub fn was_woken(&mut self) -> Result<()> {
        let Some(transport) = &self.transport else {
            return Ok(());
        };
        let record = &transport.record;

        drain(&transport.woken)?;

        if Status::of(record.word(STATUS)?) != Status::Triggered {
            return Ok(());
        }

        let drives = self.drives()?;
        let now = nanoseconds();

        record.put(STATUS, Status::Awake as u32)?;
        record.put_long(AWOKE_AT, now)?;

        let next = self.next.take();

        if !drives {
            self.give_to_all(next)?;
        }

        record.put(ANSWERED, HAS_DATA)?;
        record.put(STATUS, Status::Finished as u32)?;
        record.put_long(FINISHED_AT, nanoseconds())?;

        if !drives {
            for target in &self.targets {
                target.trigger(now)?;
            }
        } else if record.word(FLAGS)? & IS_WATCHED != 0 {
            signal(&transport.tells)?;
        }

        Ok(())
    }

    pub fn was_woken_taking(
        &mut self,
        mut takes: impl FnMut(&Region, u32) -> Result<()>,
    ) -> Result<()> {
        let Some(transport) = &self.transport else {
            return Ok(());
        };
        let record = &transport.record;

        drain(&transport.woken)?;

        if Status::of(record.word(STATUS)?) != Status::Triggered {
            return Ok(());
        }

        let now = nanoseconds();
        let cycle = match &self.position {
            Some(position) => position.word(CLOCK_CYCLE)?,
            None => 0,
        };

        record.put(STATUS, Status::Awake as u32)?;
        record.put_long(AWOKE_AT, now)?;

        for exchange in self.peers.iter().filter_map(|peer| peer.exchange.as_ref()) {
            takes(exchange, cycle)?;
        }

        record.put(ANSWERED, NEEDS_DATA)?;
        record.put(STATUS, Status::Finished as u32)?;
        record.put_long(FINISHED_AT, nanoseconds())?;

        if !self.drives()? {
            for target in &self.targets {
                target.trigger(now)?;
            }
        }

        Ok(())
    }

    fn drives(&self) -> Result<bool> {
        match (&self.clock, &self.position) {
            (Some(clock), Some(position)) => Ok(clock.word(CLOCK_ID)? == position.word(CLOCK_ID)?),
            _ => Ok(false),
        }
    }

    fn give_to_all(&self, buffer: Option<u32>) -> Result<()> {
        let cycle = match &self.position {
            Some(position) => position.word(CLOCK_CYCLE)?,
            None => 0,
        };

        for peer in &self.peers {
            peer.give(buffer, cycle)?;
        }

        Ok(())
    }

    fn drive(&self, buffer: u32) -> Result<()> {
        const NOWHERE: u64 = i64::MIN.cast_unsigned();

        let (Some(transport), Some(clock)) = (&self.transport, &self.clock) else {
            return Ok(());
        };

        let (record, own) = (&transport.record, clock.word(CLOCK_ID)?);
        let now = nanoseconds();

        if record.long(OFFSET)? == NOWHERE {
            record.put_long(OFFSET, clock.long(CLOCK_POSITION)?)?;
        }

        tick(clock, now)?;

        let mut waits_for = 0;

        for target in &self.targets {
            waits_for += u32::from(target.is_made_ready(own)?);
        }

        record.put(PENDING, waits_for)?;
        self.give_to_all(Some(buffer))?;
        clock.put(CLOCK_CYCLE, clock.word(CLOCK_CYCLE)?.wrapping_add(1))?;

        for target in &self.targets {
            target.trigger(now)?;
        }

        Ok(())
    }
}

fn tick(clock: &Region, now: u64) -> Result<()> {
    let duration = clock.long(CLOCK_WANTED_DURATION)?;
    let rate = clock.long(CLOCK_WANTED_RATE)?;
    let position = clock.long(CLOCK_POSITION)?;

    clock.put_long(CLOCK_NOW, now)?;
    clock.put_long(CLOCK_NEXT, now)?;
    clock.put_long(CLOCK_RATE, rate)?;
    clock.put_long(CLOCK_DURATION, duration)?;
    clock.put_long(CLOCK_POSITION, position.wrapping_add(duration))
}

pub fn nanoseconds() -> u64 {
    let now = rustix::time::clock_gettime(ClockId::Monotonic);
    let now = Duration::new(now.tv_sec.cast_unsigned(), now.tv_nsec as u32);

    now.as_nanos() as u64
}

pub fn nanoseconds_at(when: Instant) -> u64 {
    let now = Instant::now();
    let ago = now.saturating_duration_since(when).as_nanos() as u64;
    let ahead = when.saturating_duration_since(now).as_nanos() as u64;

    nanoseconds().saturating_sub(ago) + ahead
}

fn signal(event: &OwnedFd) -> Result<()> {
    match rustix::io::write(event, &1_u64.to_ne_bytes()) {
        Ok(_) | Err(Errno::AGAIN) => Ok(()),
        Err(errno) => Err(Error::Lost {
            source: io::Error::from(errno),
        }),
    }
}

fn drain(event: &OwnedFd) -> Result<()> {
    match rustix::io::read(event, &mut [0; 8]) {
        Ok(_) | Err(Errno::AGAIN | Errno::INTR) => Ok(()),
        Err(errno) => Err(Error::Lost {
            source: io::Error::from(errno),
        }),
    }
}

#[cfg(test)]
mod tests {
    use std::{fs::File, os::fd::OwnedFd, rc::Rc};

    use rustix::{
        event::{EventfdFlags, eventfd},
        fs::{MemfdFlags, memfd_create},
        io::dup,
    };

    use super::{
        CLOCK, CLOCK_CYCLE, CLOCK_ID, DRIVER_WE_FOLLOW, Graph, HAS_DATA, PENDING, Peer, REQUIRED,
        STATUS, Status, Target, Transport,
    };
    use crate::memory::Region;

    const OURS: u32 = 40;
    const THEIRS: u32 = 41;
    const RECORD: u32 = 2312;

    fn record() -> Region {
        let memory = File::from(memfd_create("test", MemfdFlags::CLOEXEC).unwrap());

        memory.set_len(RECORD.into()).unwrap();
        Region::new(Rc::new(memory), 0, RECORD)
    }

    fn event() -> OwnedFd {
        eventfd(0, EventfdFlags::NONBLOCK).unwrap()
    }

    fn is_signalled(event: &OwnedFd) -> bool {
        rustix::io::read(event, &mut [0; 8]).is_ok()
    }

    struct Two {
        graph: Graph,
        own: Region,
        follower: Region,
        wakes: OwnedFd,
        exchange: Region,
    }

    fn two(driver: u32) -> Two {
        let (own, follower, exchange) = (record(), record(), record());
        let (woken, wakes) = (event(), event());
        let mut graph = Graph::default();

        graph
            .is_taken_over(Transport {
                record: own.clone(),
                woken: dup(&woken).unwrap(),
                tells: event(),
            })
            .unwrap();
        own.put(CLOCK + CLOCK_ID, OURS).unwrap();

        let position = record();

        position.put(CLOCK_ID, driver).unwrap();

        if driver != OURS {
            graph.position = Some(position);
        }

        graph.follows_its_driver().unwrap();
        graph.peers.push(Peer {
            mix: 0,
            exchange: Some(Region::new(exchange.memory(), 0, 8)),
        });

        for (id, record, wakes) in [(OURS, &own, &woken), (THEIRS, &follower, &wakes)] {
            record.put(DRIVER_WE_FOLLOW, driver).unwrap();
            graph.targets.push(Target {
                id,
                record: record.clone(),
                wakes: dup(wakes).unwrap(),
            });
        }

        own.put(REQUIRED, 1).unwrap();
        follower.put(REQUIRED, 1).unwrap();
        follower.put(STATUS, Status::Finished as u32).unwrap();
        graph.runs(true).unwrap();

        Two {
            graph,
            own,
            follower,
            wakes,
            exchange,
        }
    }

    #[test]
    fn a_driver_wakes_who_looks_and_is_done_once_they_are() {
        let mut two = two(OURS);

        assert!(two.graph.is_done().unwrap());

        two.graph.show(3).unwrap();

        assert!(is_signalled(&two.wakes));
        assert!(!two.graph.is_done().unwrap());
        assert_eq!(two.exchange.word(0).unwrap(), HAS_DATA);
        assert_eq!(two.exchange.word(4).unwrap(), 3);
        assert_eq!(two.own.word(CLOCK + CLOCK_CYCLE).unwrap(), 1);
        assert_eq!(two.own.word(PENDING).unwrap(), 1);
        assert_eq!(
            Status::of(two.follower.word(STATUS).unwrap()),
            Status::Triggered
        );

        two.graph.targets[0].trigger(0).unwrap();
        two.graph.was_woken().unwrap();

        assert!(!two.graph.is_done().unwrap());

        two.follower.put(STATUS, Status::Awake as u32).unwrap();

        assert!(!two.graph.is_done().unwrap());

        two.follower.put(STATUS, Status::Finished as u32).unwrap();

        assert!(two.graph.is_done().unwrap());
    }

    #[test]
    fn who_is_not_there_is_not_waited_for() {
        let mut two = two(OURS);

        two.follower.put(STATUS, Status::Inactive as u32).unwrap();
        two.graph.show(0).unwrap();

        assert!(!is_signalled(&two.wakes));

        two.graph.was_woken().unwrap();

        assert!(two.graph.is_done().unwrap());
    }

    #[test]
    fn a_picture_waits_for_the_driver_where_that_is_another() {
        let mut two = two(THEIRS);

        two.graph.show(2).unwrap();

        assert_eq!(two.exchange.word(0).unwrap(), 0);

        two.graph.targets.remove(0);
        two.own.put(STATUS, Status::Triggered as u32).unwrap();
        two.follower.put(STATUS, Status::Waits as u32).unwrap();
        two.follower.put(PENDING, 1).unwrap();
        two.graph.was_woken().unwrap();

        assert_eq!(two.exchange.word(0).unwrap(), HAS_DATA);
        assert_eq!(two.exchange.word(4).unwrap(), 2);
        assert!(is_signalled(&two.wakes));
    }

    #[test]
    fn a_picture_who_looks_has_not_finished_with_counts_as_unseen() {
        let mut two = two(OURS);

        two.graph.targets.remove(0);

        assert!(!two.graph.has_one_unseen().unwrap());

        two.graph.show(1).unwrap();

        assert!(two.graph.has_one_unseen().unwrap());

        two.follower.put(STATUS, Status::Finished as u32).unwrap();

        assert!(!two.graph.has_one_unseen().unwrap());
    }

    #[test]
    fn a_picture_that_waits_for_the_driver_counts_as_unseen() {
        let mut two = two(THEIRS);

        two.graph.targets.clear();

        assert!(!two.graph.has_one_unseen().unwrap());

        two.graph.show(2).unwrap();

        assert!(two.graph.has_one_unseen().unwrap());
    }

    #[test]
    fn who_drives_is_not_waited_for_beside_who_looks() {
        let mut two = two(THEIRS);

        two.graph.targets[0].id = THEIRS;
        two.graph.targets[1].id = THEIRS + 1;
        two.own.put(STATUS, Status::Waits as u32).unwrap();
        two.follower.put(STATUS, Status::Finished as u32).unwrap();

        assert!(two.graph.is_done().unwrap());

        two.follower.put(STATUS, Status::Awake as u32).unwrap();

        assert!(!two.graph.is_done().unwrap());

        two.graph.targets.remove(1);

        assert!(!two.graph.is_done().unwrap());
    }

    #[test]
    fn a_node_that_stopped_is_told_from_one_that_waits() {
        let mut two = two(OURS);

        two.graph.runs(false).unwrap();

        assert_eq!(Status::of(two.own.word(STATUS).unwrap()), Status::Inactive);

        two.graph.show(1).unwrap();

        assert!(!is_signalled(&two.wakes));
    }
}
