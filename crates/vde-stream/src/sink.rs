use std::{
    collections::{HashMap, VecDeque},
    fs::File,
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::{fs::FileExt, net::UnixStream},
    },
    rc::Rc,
};

use vde_core::{Copies, Maps};

use crate::{
    camera::{Form, Mode, form_of, offered},
    error::{Error, Result},
    graph::{Graph, Peer, Target, Transport},
    memory::Region,
    pod::{Field, How, Pod, Reader},
    said::{self, calls, events},
    wire::{Connection, Heard},
};

const INPUT: i32 = 0;
const PARAMS: i32 = 1;
const INFO: i32 = 2;
const LARGEST_PICTURE: usize = 1 << 26;

#[derive(Debug)]
pub enum Came<'a> {
    Named {
        node: u32,
    },
    Agreed(Form),
    Runs(bool),
    Picture {
        form: Form,
        stride: u32,
        bytes: &'a [u8],
    },
    Refused,
}

#[derive(Debug)]
enum Held {
    Beside { at: u64 },
    Apart { memory: u32, offset: u32 },
}

#[derive(Debug)]
struct Taken {
    region: Region,
    chunk: u64,
    held: Held,
    room: u32,
}

struct Picked {
    bytes: Vec<u8>,
    mapped: HashMap<u32, Box<dyn Copies>>,
    maps: &'static dyn Maps,
}

pub struct Sink {
    connection: Connection,
    unread: VecDeque<Heard>,
    memory: HashMap<u32, Rc<File>>,
    graph: Graph,
    modes: Vec<Mode>,
    format: Option<Pod>,
    buffers: Vec<Taken>,
    picked: Picked,
    changes: u32,
}

impl Picked {
    fn take(
        &mut self,
        taken: &Taken,
        memory: &HashMap<u32, Rc<File>>,
    ) -> Result<Option<(u32, usize)>> {
        const CORRUPTED: u32 = 1;

        let [offset, size, stride, flags] =
            [0, 4, 8, 12].map(|at| taken.region.word(taken.chunk + at));

        let (offset, size, stride, flags) = (offset?, size?, stride?, flags?);

        let room = taken.room as usize;
        let from = (offset as usize).checked_rem(room).unwrap_or_default();

        let length = (size as usize).min(room - from).min(LARGEST_PICTURE);

        if length == 0 || flags & CORRUPTED != 0 {
            return Ok(None);
        }

        self.bytes.resize(length, 0);

        match taken.held {
            Held::Beside { at } => taken.region.take(at + from as u64, &mut self.bytes)?,

            Held::Apart {
                memory: id,
                offset: starts,
            } => {
                let Some(file) = memory.get(&id) else {
                    return Ok(None);
                };
                let at = starts as usize + from;

                if !self.mapped.contains_key(&id)
                    && let Ok(mapped) = self.maps.watched(file, starts as usize + room)
                {
                    self.mapped.insert(id, mapped);
                }

                let is_copied = self
                    .mapped
                    .get(&id)
                    .is_some_and(|mapped| mapped.copy_out(at, &mut self.bytes));

                if !is_copied {
                    file.read_exact_at(&mut self.bytes, at as u64)
                        .map_err(|source| Error::NoMemory { source })?;
                }
            }
        }

        Ok(Some((stride, length)))
    }
}

impl Sink {
    pub fn over(
        socket: UnixStream,
        name: &str,
        target: u64,
        modes: Vec<Mode>,
        maps: &'static dyn Maps,
    ) -> Result<Self> {
        let mut sink = Self {
            connection: Connection::over(socket),
            unread: VecDeque::new(),
            memory: HashMap::new(),
            graph: Graph::default(),
            modes,
            format: None,
            buffers: Vec::new(),
            picked: Picked {
                bytes: Vec::new(),
                mapped: HashMap::new(),
                maps,
            },
            changes: 0,
        };

        sink.greet(name, target)?;
        sink.tell_of_the_port()?;
        sink.say(said::NODE, calls::ACTIVATE, vec![Pod::Bool(true)])?;
        Ok(sink)
    }

    pub fn waits_on(&self) -> impl Iterator<Item = BorrowedFd<'_>> {
        let woken = self
            .graph
            .transport
            .as_ref()
            .map(|transport| transport.woken.as_fd());

        [self.connection.as_fd()].into_iter().chain(woken)
    }

    pub fn look(&mut self, told: &mut dyn FnMut(Came<'_>)) -> Result<()> {
        self.unread.extend(self.connection.hear()?);

        while let Some(heard) = self.unread.pop_front() {
            self.take(heard, told)?;
        }

        self.take_what_was_shown(told)
    }

    fn take_what_was_shown(&mut self, told: &mut dyn FnMut(Came<'_>)) -> Result<()> {
        const NEEDS_DATA: u32 = 1;
        const HAS_DATA: u32 = 2;
        const OF_ONE: u64 = 8;

        let form = self.format.as_ref().and_then(form_of);
        let (buffers, memory, picked) = (&self.buffers, &self.memory, &mut self.picked);

        self.graph.was_woken_taking(|exchange, cycle| {
            let at = if exchange.length() >= 2 * OF_ONE {
                u64::from(cycle & 1) * OF_ONE
            } else {
                0
            };

            if exchange.word(at)? != HAS_DATA {
                return Ok(());
            }

            let buffer = buffers.get(exchange.word(at + 4)? as usize);

            if let (Some(form), Some(buffer)) = (form, buffer)
                && let Some((stride, _)) = picked.take(buffer, memory)?
            {
                told(Came::Picture {
                    form,
                    stride,
                    bytes: &picked.bytes,
                });
            }

            exchange.put(at, NEEDS_DATA)
        })
    }

    fn say(&mut self, to: u32, what: u8, said: Vec<Pod>) -> Result<()> {
        self.connection.say(to, what, said, &[])
    }

    fn greet(&mut self, name: &str, target: u64) -> Result<()> {
        const OF_THE_PROTOCOL: i32 = 4;
        const OF_THE_NODE: i32 = 6;
        const FLAGS_AND_PARAMS: i64 = 5;
        const IS_QUICK: i64 = 1;

        let target = target.to_string();
        let ourselves = Pod::dictionary(&[("application.name", "VDE")]);
        let node = Pod::dictionary(&[
            ("node.name", name),
            ("node.description", "VDE"),
            ("media.class", "Stream/Input/Video"),
            ("media.type", "Video"),
            ("media.category", "Capture"),
            ("media.role", "Camera"),
            ("node.autoconnect", "true"),
            ("node.want-driver", "true"),
            ("node.dont-reconnect", "true"),
            ("target.object", &target),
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
                    Pod::Int(1),
                    Pod::Int(0),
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
        const ALL_OF_A_PORT: i64 = 15;

        let mut params = offered(&self.modes);
        let [header, ..] = said::told_beside();

        params.push(header);
        params.push(said::exchanges());

        if self.format.is_some() {
            params.extend(self.format.clone());
            params.push(buffers_wanted());
        }

        self.changes ^= 1;

        let changes = self.changes.cast_signed();
        let has_a_format = self.format.is_some();

        let kinds = [
            (said::ENUM_FORMAT, CAN_BE_READ),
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
            Pod::Long(0),
            Pod::Int(0),
            Pod::Int(1),
            Pod::Int(0),
            Pod::Int(kinds.len() as i32),
        ];
        let kinds = kinds
            .into_iter()
            .flat_map(|(kind, flags)| [Pod::Id(kind), Pod::Int(flags)]);
        let head = [
            Pod::Int(INPUT),
            Pod::Int(0),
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

    fn take(&mut self, heard: Heard, told: &mut dyn FnMut(Came<'_>)) -> Result<()> {
        let Heard {
            by,
            what,
            said,
            mut fds,
        } = heard;
        let mut said = said.into_reader().ok_or(Error::NotUnderstood)?;

        let understood = match by {
            said::CORE => self.take_from_the_core(what, &mut said, &mut fds, told)?,
            said::NODE => self.take_of_the_node(what, &mut said, &mut fds, told)?,
            _ => Some(()),
        };

        understood.ok_or(Error::NotUnderstood)
    }

    fn take_from_the_core(
        &mut self,
        what: u8,
        said: &mut Reader,
        fds: &mut [Option<OwnedFd>],
        told: &mut dyn FnMut(Came<'_>),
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

                self.picked.mapped.remove(&id);
                self.memory.insert(id, Rc::new(File::from(fd)));
            }

            events::MEMORY_GONE => {
                if let Some(id) = said.number() {
                    self.picked.mapped.remove(&id);
                    self.memory.remove(&id);
                }
            }

            events::NAMED => {
                let (Some(of), Some(node)) = (said.number(), said.number()) else {
                    return Ok(None);
                };

                if of == said::NODE {
                    told(Came::Named { node });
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
        told: &mut dyn FnMut(Came<'_>),
    ) -> Result<Option<()>> {
        const CLOCK: u32 = 3;
        const POSITION: u32 = 7;
        const PAUSE: u32 = 1;
        const START: u32 = 2;
        const SUSPEND: u32 = 0;
        const OF_BUFFERS: u32 = 1;
        const OF_LATER_BUFFERS: u32 = 10;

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

            events::EXCHANGE => match said.number() {
                Some(CLOCK) => self.graph.clock = self.region(said),

                Some(POSITION) => {
                    self.graph.position = self.region(said);
                    self.graph.follows_its_driver()?;
                }

                _ => {}
            },

            events::COMMAND => {
                if let Some(Pod::Object { id, .. }) = said.pod() {
                    let runs = match id {
                        SUSPEND | PAUSE => Some(false),
                        START => Some(true),
                        _ => None,
                    };

                    if let Some(runs) = runs {
                        self.graph.runs(runs)?;
                        told(Came::Runs(runs));
                    }
                }
            }

            events::PORT_PARAM => {
                let (_, _) = (said.number(), said.number());
                let (kind, _) = (said.number(), said.number());

                if kind == Some(said::FORMAT) {
                    self.is_agreed_on(said.pod(), told)?;
                }
            }

            events::PORT_BUFFERS => return Ok(self.uses_buffers(said)),

            events::PORT_EXCHANGE => {
                let (_, _) = (said.number(), said.number());
                let (Some(mix), Some(kind)) = (said.number(), said.number()) else {
                    return Ok(None);
                };

                if matches!(kind, OF_BUFFERS | OF_LATER_BUFFERS) {
                    let exchange = self.region(said);

                    self.graph.peers.retain(|peer| peer.mix != mix);
                    self.graph.peers.push(Peer { mix, exchange });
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

    fn is_agreed_on(&mut self, format: Option<Pod>, told: &mut dyn FnMut(Came<'_>)) -> Result<()> {
        let format = format.filter(|format| *format != Pod::None);
        let was_told = format.is_some();

        self.buffers.clear();
        self.format = format.filter(|format| form_of(format).is_some());

        match self.format.as_ref().and_then(form_of) {
            Some(form) => told(Came::Agreed(form)),
            None if was_told => told(Came::Refused),
            None => {}
        }

        self.tell_of_the_port()
    }

    fn uses_buffers(&mut self, said: &mut Reader) -> Option<()> {
        let (_, _, _, _) = (said.number(), said.number(), said.number(), said.number());
        let count = said.number()?;
        let buffers = (0..count)
            .map(|_| self.buffer(said))
            .collect::<Option<Vec<_>>>()?;

        self.buffers = buffers;
        Some(())
    }

    fn buffer(&self, said: &mut Reader) -> Option<Taken> {
        const IN_THE_SAME_PLACE: u32 = 1;

        let region = self.region(said)?;
        let mut chunk = 0;

        for _ in 0..said.number()? {
            let (_, length) = (said.number()?, said.number()?);

            chunk += u64::from(length).next_multiple_of(8);
        }

        let blocks = said.number()?;
        let mut first = None;

        for _ in 0..blocks {
            let (kind, data, _) = (said.number()?, said.number()?, said.number()?);
            let (offset, room) = (said.number()?, said.number()?);

            let held = if kind == IN_THE_SAME_PLACE {
                Held::Beside { at: data.into() }
            } else {
                Held::Apart {
                    memory: data,
                    offset,
                }
            };

            first.get_or_insert((held, room));
        }

        let (held, room) = first?;

        Some(Taken {
            region,
            chunk,
            held,
            room,
        })
    }
}

fn buffers_wanted() -> Pod {
    const BUFFERS_OBJECT: u32 = 0x40004;
    const COUNT: u32 = 1;
    const BLOCKS: u32 = 2;
    const MEMORY: u32 = 6;
    const BESIDE: i32 = 1 << 1;
    const FILE: i32 = 1 << 2;
    const OF_THE_CARD: i32 = 1 << 3;

    Pod::Object {
        kind: BUFFERS_OBJECT,
        id: said::BUFFERS,
        fields: vec![
            Field::new(
                COUNT,
                Pod::Choice(How::Range, [4, 2, 16].map(Pod::Int).to_vec()),
            ),
            Field::new(BLOCKS, Pod::Int(1)),
            Field::new(
                MEMORY,
                Pod::Choice(How::Flags, vec![Pod::Int(BESIDE | FILE | OF_THE_CARD)]),
            ),
        ],
    }
}

#[cfg(test)]
mod tests;
