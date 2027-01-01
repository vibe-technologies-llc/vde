use std::{
    collections::{HashMap, VecDeque},
    fs::File,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    rc::Rc,
    time::Instant,
};

use vde_core::{Rect, Size};

use crate::{
    damage::{BYTES_OF_AN_AREA, Damage},
    error::{Error, Result},
    graph::{Graph, Peer, Target, Transport, nanoseconds_at},
    look::{Colours, Nits, Offer, Pixel},
    memory::Region,
    pod::{Pod, Reader},
    said::{self, Agreed, Settled, calls, events},
    wire::{Connection, Heard},
};

const PARAMS: i32 = 1;
const INFO: i32 = 2;
const FLAGS_AND_PARAMS: i64 = 5;
const ALL_OF_A_PORT: i64 = 15;
const IS_QUICK: i64 = 1;

#[derive(Debug)]
pub struct Memory {
    pub fd: OwnedFd,
    pub planes: Vec<Plane>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Plane {
    pub offset: u32,
    pub stride: u32,
    pub length: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub size: Size,
    pub pixel: Pixel,
    pub colours: Colours,
    pub modifier: Option<u64>,
    pub at_most_a_second: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    Named {
        node: u32,
        serial: Option<u64>,
    },
    Choose {
        pixel: Pixel,
        modifiers: Vec<u64>,
        size: Size,
    },
    Needs {
        count: usize,
        of: Picture,
    },
    Runs(bool),
    Joined,
    Refused,
    Dropped,
}

#[derive(Debug)]
struct Buffer {
    region: Region,
    header: Option<u64>,
    busy: Option<u64>,
    damage: Option<(u64, u32)>,
    chunks: u64,
    blocks: usize,
    planes: Vec<Plane>,
}

#[derive(Debug)]
pub struct Source {
    connection: Connection,
    unread: VecDeque<Heard>,
    memory: HashMap<u32, Rc<File>>,
    graph: Graph,
    offer: Offer,
    settled: Option<Settled>,
    format: Option<Pod>,
    buffers: Vec<Buffer>,
    shown: Option<usize>,
    offers: u32,
    changes: u32,
    numbered: u64,
    changed: Damage,
    handed_over: Damage,
    is_next_whole: bool,
}

impl Source {
    pub fn offered(name: &str, offer: Offer) -> Result<Self> {
        Self::over(Connection::reached()?, name, offer)
    }

    fn over(connection: Connection, name: &str, offer: Offer) -> Result<Self> {
        let mut source = Self {
            connection,
            unread: VecDeque::new(),
            memory: HashMap::new(),
            graph: Graph::default(),
            offer,
            settled: None,
            format: None,
            buffers: Vec::new(),
            shown: None,
            offers: 0,
            changes: 0,
            numbered: 0,
            changed: Damage::default(),
            handed_over: Damage::default(),
            is_next_whole: true,
        };

        source.greet(name)?;
        source.tell_of_the_port()?;
        source.say(said::NODE, calls::ACTIVATE, vec![Pod::Bool(true)])?;
        Ok(source)
    }

    pub fn waits_on(&self) -> impl Iterator<Item = BorrowedFd<'_>> {
        let woken = self
            .graph
            .transport
            .as_ref()
            .map(|transport| transport.woken.as_fd());

        [self.connection.as_fd()].into_iter().chain(woken)
    }

    pub fn look(&mut self) -> Result<Vec<News>> {
        let mut news = Vec::new();

        self.unread.extend(self.connection.hear()?);
        self.graph.was_woken()?;

        while news.is_empty()
            && let Some(heard) = self.unread.pop_front()
        {
            self.take(heard, &mut news)?;
        }

        Ok(news)
    }

    pub fn offer(&mut self, offer: Offer) -> Result<()> {
        self.offer = offer;
        self.settled = None;
        self.offers ^= 1;
        self.tell_of_the_port()
    }

    pub fn settles_on(&mut self, modifier: u64) -> Result<()> {
        self.settled = self.agreed().map(|picture| Settled {
            pixel: picture.pixel,
            colours: picture.colours,
            modifier,
        });
        self.offers ^= 1;
        self.tell_of_the_port()
    }

    pub fn tells_of_the_light(&mut self, nits: Nits) -> Result<()> {
        const PROPS_CHANGED: i64 = 2;

        let (white, brightest) = (nits.white.to_string(), nits.brightest.to_string());

        let told = Pod::dictionary(&[
            ("vde.white-nits", &white),
            ("vde.brightest-nits", &brightest),
        ]);
        let before = [
            Pod::Int(0),
            Pod::Int(1),
            Pod::Long(PROPS_CHANGED),
            Pod::Long(0),
        ];

        let info = before.into_iter().chain(told).chain([Pod::Int(0)]);

        self.say(
            said::NODE,
            calls::UPDATE,
            vec![Pod::Int(INFO), Pod::Int(0), Pod::Struct(info.collect())],
        )
    }

    pub fn give(&mut self, memory: &[Memory]) -> Result<()> {
        let is_shared_by_the_gpu = self
            .agreed()
            .is_some_and(|picture| picture.modifier.is_some());
        let mut told = vec![
            Pod::Int(said::OUTPUT),
            Pod::Int(said::OUR_PORT),
            Pod::Int(said::NOWHERE.cast_signed()),
            Pod::Int(memory.len() as i32),
        ];
        let mut fds: Vec<BorrowedFd<'_>> = Vec::new();

        for (memory, buffer) in memory.iter().zip(&mut self.buffers) {
            const READABLE: i32 = 1;
            const WRITABLE: i32 = 2;
            const MAPPABLE: i32 = 8;

            let (kind, flags) = if is_shared_by_the_gpu {
                (said::DMA_BUF, READABLE)
            } else {
                (said::MEMORY_FILE, READABLE | WRITABLE | MAPPABLE)
            };

            buffer.planes.clone_from(&memory.planes);
            told.push(Pod::Int(memory.planes.len() as i32));

            for plane in &memory.planes {
                let end = plane.offset.saturating_add(plane.length);

                told.extend([
                    Pod::Id(kind),
                    Pod::Fd(fds.len() as i64),
                    Pod::Int(flags),
                    Pod::Int(0),
                    Pod::Int(end.cast_signed()),
                ]);
                fds.push(memory.fd.as_fd());
            }
        }

        self.connection.say(said::NODE, calls::BUFFERS, told, &fds)
    }

    pub fn free_one(&self) -> Result<Option<usize>> {
        for (at, buffer) in self.buffers.iter().enumerate() {
            const COUNT: u64 = 4;

            let is_held = match buffer.busy {
                Some(busy) => buffer.region.word(busy + COUNT)?.cast_signed() > 0,
                None => false,
            };

            if !is_held && self.shown != Some(at) {
                return Ok(Some(at));
            }
        }

        Ok(None)
    }

    pub const fn runs(&self) -> bool {
        self.graph.is_running()
    }

    pub fn can_show(&self) -> Result<bool> {
        Ok(self.runs() && self.graph.is_done()?)
    }

    pub fn changed(&mut self, areas: &[Rect]) {
        match self.agreed() {
            Some(picture) if picture.pixel.is_in_yuv() => {
                self.changed.add_in_yuv(areas, picture.size);
            }

            Some(picture) => self.changed.add(areas, picture.size),
            None => {}
        }
    }

    pub fn show(&mut self, at: usize, seen: Instant) -> Result<()> {
        let Some(picture) = self.agreed() else {
            return Ok(());
        };

        if at >= self.buffers.len() {
            return Ok(());
        }

        let was_never_seen = self.graph.has_one_unseen()?;
        let mut told = std::mem::take(&mut self.changed);

        if was_never_seen {
            told.join(&self.handed_over, picture.size);
        }

        if std::mem::take(&mut self.is_next_whole) {
            told = Damage::whole(picture.size);
        }

        self.hand_over(at, seen, told)
    }

    pub fn show_again(&mut self) -> Result<()> {
        let (Some(at), Some(picture)) = (self.shown, self.agreed()) else {
            return Ok(());
        };

        self.is_next_whole = false;
        self.hand_over(at, Instant::now(), Damage::whole(picture.size))
    }

    fn hand_over(&mut self, at: usize, seen: Instant, told: Damage) -> Result<()> {
        if let Some(buffer) = self.buffers.get(at) {
            self.numbered += 1;
            buffer.describe(self.numbered, seen, &told)?;
            self.shown = Some(at);
            self.handed_over = told;
            self.graph.show(at as u32)?;
        }

        Ok(())
    }

    pub fn agreed(&self) -> Option<Picture> {
        self.format
            .as_ref()
            .and_then(Agreed::of)
            .map(|agreed| Picture {
                size: agreed.size,
                pixel: agreed.pixel,
                colours: agreed.colours,
                modifier: agreed.modifiers.first().copied(),
                at_most_a_second: agreed.at_most_a_second,
            })
    }

    fn say(&mut self, to: u32, what: u8, said: Vec<Pod>) -> Result<()> {
        self.connection.say(to, what, said, &[])
    }

    fn greet(&mut self, name: &str) -> Result<()> {
        const OF_THE_PROTOCOL: i32 = 4;
        const OF_THE_NODE: i32 = 6;

        let ourselves = Pod::dictionary(&[("application.name", "VDE")]);
        let node = Pod::dictionary(&[
            ("node.name", name),
            ("node.description", "VDE"),
            ("media.name", name),
            ("media.class", "Video/Source"),
            ("node.driver", "true"),
            ("node.want-driver", "true"),
        ]);

        self.say(said::CORE, calls::HELLO, vec![Pod::Int(OF_THE_PROTOCOL)])?;
        self.say(
            said::CLIENT,
            calls::UPDATE_OURSELVES,
            vec![Pod::Struct(ourselves)],
        )?;
        self.say(
            said::CORE,
            calls::CREATE,
            vec![
                Pod::text("client-node"),
                Pod::text("PipeWire:Interface:ClientNode"),
                Pod::Int(OF_THE_NODE),
                Pod::Struct(node),
                Pod::Int(said::NODE.cast_signed()),
            ],
        )?;
        self.say(
            said::NODE,
            calls::UPDATE,
            vec![
                Pod::Int(PARAMS | INFO),
                Pod::Int(0),
                Pod::Struct(vec![
                    Pod::Int(0),
                    Pod::Int(1),
                    Pod::Long(FLAGS_AND_PARAMS),
                    Pod::Long(IS_QUICK),
                    Pod::Int(0),
                    Pod::Int(0),
                ]),
            ],
        )
    }

    fn tell_of_the_port(&mut self) -> Result<()> {
        const CAN_BE_READ: i32 = 2;
        const CAN_BE_WRITTEN: i32 = 4;
        const WE_BRING_THE_MEMORY: i64 = 4;

        let mut params = said::formats(&self.offer, self.settled);

        params.extend(said::told_beside());
        params.push(said::exchanges());

        if let Some(picture) = self.agreed() {
            params.extend(self.format.clone());
            params.push(said::buffers(
                picture.modifier.is_some(),
                picture.size,
                picture.pixel,
            ));
        }

        self.changes ^= 1;

        let (offers, changes) = (self.offers.cast_signed(), self.changes.cast_signed());
        let has_a_format = self.format.is_some();

        let kinds = [
            (said::ENUM_FORMAT, CAN_BE_READ | offers),
            (said::META, CAN_BE_READ),
            (said::EXCHANGE, CAN_BE_READ),
            (
                said::FORMAT,
                if has_a_format {
                    CAN_BE_READ | CAN_BE_WRITTEN | changes
                } else {
                    CAN_BE_WRITTEN
                },
            ),
            (
                said::BUFFERS,
                if has_a_format {
                    CAN_BE_READ | changes
                } else {
                    0
                },
            ),
        ];
        let info = [
            Pod::Long(ALL_OF_A_PORT),
            Pod::Long(WE_BRING_THE_MEMORY),
            Pod::Int(0),
            Pod::Int(1),
            Pod::Int(0),
            Pod::Int(kinds.len() as i32),
        ];
        let kinds = kinds
            .into_iter()
            .flat_map(|(kind, flags)| [Pod::Id(kind), Pod::Int(flags)]);
        let head = [
            Pod::Int(said::OUTPUT),
            Pod::Int(said::OUR_PORT),
            Pod::Int(PARAMS | INFO),
            Pod::Int(params.len() as i32),
        ];

        let info = Pod::Struct(info.into_iter().chain(kinds).collect());

        self.say(
            said::NODE,
            calls::UPDATE_A_PORT,
            head.into_iter().chain(params).chain([info]).collect(),
        )
    }

    fn take(&mut self, heard: Heard, news: &mut Vec<News>) -> Result<()> {
        let Heard {
            by,
            what,
            said,
            mut fds,
        } = heard;
        let mut said = said.into_reader().ok_or(Error::NotUnderstood)?;

        let understood = match by {
            said::CORE => self.take_from_the_core(what, &mut said, &mut fds, news)?,
            said::NODE => self.take_of_the_node(what, &mut said, &mut fds, news)?,
            _ => Some(()),
        };

        understood.ok_or(Error::NotUnderstood)
    }

    fn take_from_the_core(
        &mut self,
        what: u8,
        said: &mut Reader,
        fds: &mut [Option<OwnedFd>],
        news: &mut Vec<News>,
    ) -> Result<Option<()>> {
        match what {
            events::PING => {
                let (Some(id), Some(number)) = (said.pod(), said.pod()) else {
                    return Ok(None);
                };

                self.say(said::CORE, calls::PONG, vec![id, number])?;
            }

            events::ERROR => {
                let (_, _, _) = (said.number(), said.number(), said.number());

                return Err(Error::Refused {
                    why: said.text().unwrap_or_default(),
                });
            }

            events::MEMORY => {
                let (id, _) = (said.number(), said.number());
                let fd = said
                    .fd()
                    .and_then(|at| fds.get_mut(at))
                    .and_then(Option::take);

                let (Some(id), Some(fd)) = (id, fd) else {
                    return Ok(None);
                };

                self.memory.insert(id, Rc::new(File::from(fd)));
            }

            events::MEMORY_GONE => {
                if let Some(id) = said.number() {
                    self.memory.remove(&id);
                }
            }

            events::NAMED => {
                let (Some(of), Some(node)) = (said.number(), said.number()) else {
                    return Ok(None);
                };
                let named = said.dictionary().unwrap_or_default();
                let serial = named
                    .iter()
                    .find(|(key, _)| key == "object.serial")
                    .and_then(|(_, serial)| serial.parse().ok());

                if of == said::NODE {
                    news.push(News::Named { node, serial });
                }
            }

            _ => {}
        }

        Ok(Some(()))
    }

    fn take_of_the_node(
        &mut self,
        what: u8,
        said: &mut Reader,
        fds: &mut [Option<OwnedFd>],
        news: &mut Vec<News>,
    ) -> Result<Option<()>> {
        let mut fd = |at: Option<usize>| fds.get_mut(at?)?.take();

        match what {
            events::TRANSPORT => {
                let (woken, tells) = (fd(said.fd()), fd(said.fd()));
                let record = self.region(said);

                let (Some(woken), Some(tells), Some(record)) = (woken, tells, record) else {
                    return Ok(None);
                };

                self.graph.is_taken_over(Transport {
                    record,
                    woken,
                    tells,
                })?;
            }

            events::EXCHANGE => {
                const CLOCK: u32 = 3;
                const POSITION: u32 = 7;

                match said.number() {
                    Some(CLOCK) => self.graph.clock = self.region(said),

                    Some(POSITION) => {
                        self.graph.position = self.region(said);
                        self.graph.follows_its_driver()?;
                    }

                    _ => {}
                }
            }

            events::COMMAND => {
                const SUSPEND: u32 = 0;
                const PAUSE: u32 = 1;
                const START: u32 = 2;

                if let Some(Pod::Object { id, .. }) = said.pod() {
                    let runs = match id {
                        SUSPEND | PAUSE => Some(false),
                        START => Some(true),
                        _ => None,
                    };

                    if let Some(runs) = runs {
                        self.is_next_whole |= runs;
                        self.graph.runs(runs)?;
                        news.push(News::Runs(runs));
                    }
                }
            }

            events::PORT_PARAM => {
                let (_, _) = (said.number(), said.number());
                let (kind, _) = (said.number(), said.number());

                if kind == Some(said::FORMAT) {
                    self.is_agreed_on(said.pod(), news)?;
                }
            }

            events::PORT_BUFFERS => return self.uses_buffers(said, news),

            events::PORT_EXCHANGE => {
                const OF_BUFFERS: u32 = 1;
                const OF_LATER_BUFFERS: u32 = 10;

                let (_, _) = (said.number(), said.number());
                let (Some(mix), Some(kind)) = (said.number(), said.number()) else {
                    return Ok(None);
                };

                if matches!(kind, OF_BUFFERS | OF_LATER_BUFFERS) {
                    let exchange = self.region(said);
                    let is_new = exchange.is_some();

                    match self.graph.peers.iter_mut().find(|peer| peer.mix == mix) {
                        Some(peer) => peer.exchange = exchange,
                        None => self.graph.peers.push(Peer { mix, exchange }),
                    }

                    if is_new {
                        self.is_next_whole = true;
                        news.push(News::Joined);
                    }
                }
            }

            events::TARGET => {
                let id = said.number();
                let wakes = fd(said.fd());
                let record = self.region(said);

                if let Some(id) = id {
                    self.graph.targets.retain(|target| target.id != id);

                    if let (Some(record), Some(wakes)) = (record, wakes) {
                        self.graph.targets.push(Target { id, record, wakes });
                    }
                }
            }

            events::PEER => {
                let (_, _) = (said.number(), said.number());

                if let (Some(mix), Some(said::NOWHERE)) = (said.number(), said.number()) {
                    self.graph.peers.retain(|peer| peer.mix != mix);
                }
            }

            _ => {}
        }

        Ok(Some(()))
    }

    fn region(&self, said: &mut Reader) -> Option<Region> {
        let (memory, offset, length) = (said.number()?, said.number()?, said.number()?);

        Some(Region::new(
            Rc::clone(self.memory.get(&memory)?),
            offset,
            length,
        ))
    }

    fn is_agreed_on(&mut self, format: Option<Pod>, news: &mut Vec<News>) -> Result<()> {
        let format = format.filter(|format| *format != Pod::None);
        let is_told = format.is_some();

        self.buffers.clear();
        self.shown = None;
        self.format = format.filter(|format| {
            Agreed::of(format).is_some_and(|agreed| {
                self.offer
                    .look(agreed.pixel, agreed.colours)
                    .is_some_and(|look| look.is_in_memory || !agreed.modifiers.is_empty())
            })
        });

        let agreed = self.format.as_ref().and_then(Agreed::of);

        match agreed {
            Some(Agreed {
                pixel,
                modifiers,
                size,
                ..
            }) if modifiers.len() > 1 => {
                news.push(News::Choose {
                    pixel,
                    modifiers,
                    size,
                });
                Ok(())
            }

            Some(Agreed {
                modifiers,
                is_open: true,
                ..
            }) => match modifiers.first() {
                Some(modifier) => self.settles_on(*modifier),
                None => Ok(()),
            },

            Some(_) => self.tell_of_the_port(),

            None => {
                news.push(if is_told {
                    News::Refused
                } else {
                    News::Dropped
                });
                self.tell_of_the_port()
            }
        }
    }

    fn uses_buffers(&mut self, said: &mut Reader, news: &mut Vec<News>) -> Result<Option<()>> {
        const WE_BRING_THE_MEMORY: u32 = 1;

        let (_, _, _) = (said.number(), said.number(), said.number());
        let (Some(flags), Some(count)) = (said.number(), said.number()) else {
            return Ok(None);
        };
        let mut buffers = Vec::new();

        for _ in 0..count {
            match self.buffer(said) {
                Some(buffer) => buffers.push(buffer),
                None => return Ok(None),
            }
        }

        self.buffers = buffers;
        self.shown = None;
        self.is_next_whole = true;

        if let Some(picture) = self.agreed()
            && count > 0
            && flags & WE_BRING_THE_MEMORY != 0
        {
            news.push(News::Needs {
                count: count as usize,
                of: picture,
            });
        }

        Ok(Some(()))
    }

    fn buffer(&self, said: &mut Reader) -> Option<Buffer> {
        let region = self.region(said)?;
        let (mut at, mut header, mut busy, mut damage) = (0, None, None, None);

        for _ in 0..said.number()? {
            let (kind, length) = (said.number()?, said.number()?);

            match kind {
                said::HEADER => header = Some(at),
                said::BUSY => busy = Some(at),
                said::DAMAGE => damage = Some((at, length)),
                _ => {}
            }

            at += u64::from(length).next_multiple_of(8);
        }

        let blocks = said.number()?;

        for _ in 0..blocks {
            for _ in 0..5 {
                said.pod()?;
            }
        }

        Some(Buffer {
            region,
            header,
            busy,
            damage,
            chunks: at,
            blocks: blocks as usize,
            planes: Vec::new(),
        })
    }
}

impl Buffer {
    fn describe(&self, number: u64, seen: Instant, changed: &Damage) -> Result<()> {
        const TIME: u64 = 8;
        const NUMBER: u64 = 24;

        if let Some(header) = self.header {
            self.region.put_long(header, 0)?;
            self.region.put_long(header + TIME, nanoseconds_at(seen))?;
            self.region.put_long(header + NUMBER, number)?;
        }

        if let Some((damage, length)) = self.damage {
            let room = length as usize / BYTES_OF_AN_AREA;

            self.region.put_all(damage, &changed.written(room))?;
        }

        let chunks: Vec<u8> = self
            .planes
            .iter()
            .take(self.blocks)
            .flat_map(|plane| [plane.offset, plane.length, plane.stride, 0])
            .flat_map(u32::to_ne_bytes)
            .collect();

        self.region.put_all(self.chunks, &chunks)
    }
}

#[cfg(test)]
mod tests;
