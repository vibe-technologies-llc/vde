use std::{
    collections::{HashMap, HashSet},
    fs::File,
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::{fs::FileExt, net::UnixStream},
    },
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{MemfdFlags, memfd_create},
};

use super::{Daemon, props_told_of_a_node};
use crate::{
    camera::{Mode, Packing, form_of, format_of, offered, values_of},
    graph::{Graph, Peer, Target, Transport},
    memory::Region,
    pod::{Field, How, Pod, Reader},
    said::{self, calls, events},
    wire::{Connection, Heard},
};

const REGISTRY: u32 = 2;
const SET_PARAM: u8 = 1;
const APART: Duration = Duration::from_millis(5);

pub type Pictures = Box<dyn Fn(Mode, u64) -> Vec<u8> + Send>;

pub struct Shape {
    pub name: &'static str,
    pub modes: Vec<Mode>,
    pub knobs: Vec<Pod>,
    pub values: Vec<(u32, i32)>,
    pub brings_memory: bool,
    pub pictures: Pictures,
}

pub struct Lens {
    stops: Arc<AtomicBool>,
    turned: Receiver<(u32, i32)>,
    runs: Option<JoinHandle<()>>,
}

pub struct Matchmaker {
    stops: Arc<AtomicBool>,
    runs: Option<JoinHandle<()>>,
}

struct Buffer {
    region: Region,
    chunk: u64,
    block: Option<Region>,
    own: Option<File>,
}

struct Seen {
    connection: Connection,
    memory: HashMap<u32, Rc<File>>,
    graph: Graph,
    shape: Shape,
    format: Option<Pod>,
    buffers: Vec<Buffer>,
    next: usize,
    shown: u64,
    changes: u32,
    turned: Sender<(u32, i32)>,
}

struct Looked {
    connection: Connection,
    sources: HashMap<u32, Option<String>>,
    sinks: HashMap<u32, Option<String>>,
    asked: HashMap<u32, u32>,
    ports: Vec<(u32, u32, bool)>,
    linked: HashSet<(u32, u32)>,
    next: u32,
}

impl Lens {
    #[must_use]
    pub fn running(daemon: &Daemon, shape: Shape) -> Self {
        let socket = daemon.socket();
        let stops = Arc::new(AtomicBool::new(false));
        let (turned, heard) = channel();
        let of_the_thread = Arc::clone(&stops);

        let runs = thread::spawn(move || {
            let mut seen = Seen::greeted(socket, shape, turned);

            seen.runs(&of_the_thread);
        });

        Self {
            stops,
            turned: heard,
            runs: Some(runs),
        }
    }

    #[must_use]
    pub fn turned(&self) -> Vec<(u32, i32)> {
        self.turned.try_iter().collect()
    }
}

impl Drop for Lens {
    fn drop(&mut self) {
        self.stops.store(true, Ordering::Relaxed);

        if let Some(runs) = self.runs.take() {
            let _ = runs.join();
        }
    }
}

impl Matchmaker {
    #[must_use]
    pub fn running(daemon: &Daemon) -> Self {
        let socket = daemon.socket();
        let stops = Arc::new(AtomicBool::new(false));
        let of_the_thread = Arc::clone(&stops);

        let runs = thread::spawn(move || {
            let mut looked = Looked::greeted(socket);

            looked.runs(&of_the_thread);
        });

        Self {
            stops,
            runs: Some(runs),
        }
    }
}

impl Drop for Matchmaker {
    fn drop(&mut self) {
        self.stops.store(true, Ordering::Relaxed);

        if let Some(runs) = self.runs.take() {
            let _ = runs.join();
        }
    }
}

impl Seen {
    fn greeted(socket: UnixStream, shape: Shape, turned: Sender<(u32, i32)>) -> Self {
        let mut seen = Self {
            connection: Connection::over(socket),
            memory: HashMap::new(),
            graph: Graph::default(),
            shape,
            format: None,
            buffers: Vec::new(),
            next: 0,
            shown: 0,
            changes: 0,
            turned,
        };
        let ourselves = Pod::dictionary(&[("application.name", "VDE")]);
        let node = Pod::dictionary(&[
            ("node.name", seen.shape.name),
            ("node.description", seen.shape.name),
            ("media.class", "Video/Source"),
            ("media.role", "Camera"),
            ("node.driver", "true"),
            ("node.want-driver", "true"),
        ]);

        seen.say(said::CORE, calls::HELLO, vec![Pod::Int(4)]);
        seen.say(
            said::CLIENT,
            calls::UPDATE_OURSELVES,
            vec![Pod::Struct(ourselves)],
        );
        seen.say(
            said::CORE,
            calls::CREATE,
            vec![
                Pod::text("client-node"),
                Pod::text("PipeWire:Interface:ClientNode"),
                Pod::Int(6),
                Pod::Struct(node),
                Pod::Int(said::NODE.cast_signed()),
            ],
        );
        seen.tell_of_the_node(true);
        seen.tell_of_the_port();
        seen.say(said::NODE, calls::ACTIVATE, vec![Pod::Bool(true)]);
        seen
    }

    fn say(&mut self, to: u32, what: u8, said: Vec<Pod>) {
        let _ = self.connection.say(to, what, said, &[]);
    }

    fn props(&self) -> Pod {
        Pod::Object {
            kind: 0x40002,
            id: crate::server::PROPS,
            fields: self
                .shape
                .values
                .iter()
                .map(|&(id, value)| Field::new(id, Pod::Int(value)))
                .collect(),
        }
    }

    fn tell_of_the_node(&mut self, is_first: bool) {
        let mut params: Vec<Pod> = self.shape.knobs.clone();

        params.push(self.props());
        params.extend(offered(&self.shape.modes));

        self.changes ^= 1;

        let serial = self.changes.cast_signed();
        let kinds = [
            (crate::server::PROP_INFO, 2),
            (crate::server::PROPS, 6 | serial),
            (said::ENUM_FORMAT, 2),
        ];
        let mut info = vec![
            Pod::Int(0),
            Pod::Int(1),
            Pod::Long(if is_first { 5 } else { 4 }),
            Pod::Long(1),
            Pod::Int(0),
            Pod::Int(kinds.len() as i32),
        ];

        info.extend(
            kinds
                .into_iter()
                .flat_map(|(kind, flags)| [Pod::Id(kind), Pod::Int(flags)]),
        );

        let head = [Pod::Int(3), Pod::Int(params.len() as i32)];
        let said = head
            .into_iter()
            .chain(params)
            .chain([Pod::Struct(info)])
            .collect();

        self.say(said::NODE, calls::UPDATE, said);
    }

    fn bytes_of_a_picture(&self) -> (i32, i32) {
        let Some(form) = self.format.as_ref().and_then(form_of) else {
            return (0, 0);
        };
        let [width, height] = [form.mode.size.width, form.mode.size.height];

        match form.mode.packing {
            Packing::Yuy2 => (width * height * 2, width * 2),
            Packing::Nv12 => (width * height * 3 / 2, width),
            Packing::Mjpeg => (width * height * 2, 0),
        }
    }

    fn tell_of_the_port(&mut self) {
        let mut params = offered(&self.shape.modes);
        let [header, ..] = said::told_beside();
        let has_a_format = self.format.is_some();

        params.push(header);
        params.push(said::exchanges());

        if let Some(form) = self.format.as_ref().and_then(form_of) {
            let (size, stride) = self.bytes_of_a_picture();
            let memory = if self.shape.brings_memory {
                1 << 2
            } else {
                1 << 1
            };

            params.push(format_of(&form.mode, None));

            if let Some(Pod::Object { id, .. }) = params.last_mut() {
                *id = said::FORMAT;
            }

            params.push(Pod::Object {
                kind: 0x40004,
                id: said::BUFFERS,
                fields: vec![
                    Field::new(1, Pod::Choice(How::Range, [4, 2, 8].map(Pod::Int).to_vec())),
                    Field::new(2, Pod::Int(1)),
                    Field::new(3, Pod::Int(size)),
                    Field::new(4, Pod::Int(stride)),
                    Field::new(6, Pod::Choice(How::Flags, vec![Pod::Int(memory)])),
                ],
            });
        }

        self.changes ^= 1;

        let serial = self.changes.cast_signed();
        let kinds = [
            (said::ENUM_FORMAT, 2),
            (said::META, 2),
            (said::EXCHANGE, 2),
            (said::FORMAT, if has_a_format { 6 | serial } else { 4 }),
            (said::BUFFERS, if has_a_format { 2 | serial } else { 0 }),
        ];
        let mut info = vec![
            Pod::Long(15),
            Pod::Long(if self.shape.brings_memory { 4 } else { 0 }),
            Pod::Int(0),
            Pod::Int(1),
            Pod::Int(0),
            Pod::Int(kinds.len() as i32),
        ];

        info.extend(
            kinds
                .into_iter()
                .flat_map(|(kind, flags)| [Pod::Id(kind), Pod::Int(flags)]),
        );

        let head = [
            Pod::Int(said::OUTPUT),
            Pod::Int(said::OUR_PORT),
            Pod::Int(3),
            Pod::Int(params.len() as i32),
        ];
        let said = head
            .into_iter()
            .chain(params)
            .chain([Pod::Struct(info)])
            .collect();

        self.say(said::NODE, calls::UPDATE_A_PORT, said);
    }

    fn runs(&mut self, stops: &AtomicBool) {
        let mut shown_at = Instant::now();

        while !stops.load(Ordering::Relaxed) {
            self.waits();

            let Ok(heard) = self.connection.hear() else {
                return;
            };

            for heard in heard {
                self.take(heard);
            }

            if self.graph.was_woken().is_err() {
                return;
            }

            if shown_at.elapsed() >= APART && self.show() {
                shown_at = Instant::now();
            }
        }
    }

    fn waits(&self) {
        let woken = self
            .graph
            .transport
            .as_ref()
            .map(|transport| transport.woken.as_fd());
        let fds: Vec<BorrowedFd<'_>> = [self.connection.as_fd()].into_iter().chain(woken).collect();
        let mut polled: Vec<PollFd<'_>> = fds
            .iter()
            .map(|fd| PollFd::from_borrowed_fd(*fd, PollFlags::IN))
            .collect();
        let soon = Timespec {
            tv_sec: 0,
            tv_nsec: APART.subsec_nanos().into(),
        };

        let _ = poll(&mut polled, Some(&soon));
    }

    fn show(&mut self) -> bool {
        let Some(form) = self.format.as_ref().and_then(form_of) else {
            return false;
        };

        if self.buffers.is_empty()
            || !self.graph.is_running()
            || !matches!(self.graph.is_done(), Ok(true))
        {
            return false;
        }

        let at = self.next % self.buffers.len();
        let bytes = (self.shape.pictures)(form.mode, self.shown);
        let (_, stride) = self.bytes_of_a_picture();
        let buffer = &self.buffers[at];

        let is_written = match (&buffer.own, &buffer.block) {
            (Some(file), _) => file.write_all_at(&bytes, 0).is_ok(),
            (None, Some(block)) => block.put_all(0, &bytes).is_ok(),
            (None, None) => false,
        };

        let chunk: Vec<u8> = [0, bytes.len() as u32, stride.cast_unsigned(), 0]
            .into_iter()
            .flat_map(u32::to_ne_bytes)
            .collect();

        if !is_written || buffer.region.put_all(buffer.chunk, &chunk).is_err() {
            return false;
        }

        self.next += 1;
        self.shown += 1;
        self.graph.show(at as u32).is_ok()
    }

    fn region(&self, said: &mut Reader) -> Option<Region> {
        let (memory, offset, length) = (said.number()?, said.number()?, said.number()?);

        Some(Region::new(
            Rc::clone(self.memory.get(&memory)?),
            offset,
            length,
        ))
    }

    fn uses_buffers(&mut self, said: &mut Reader) -> Option<()> {
        let (_, _, _) = (said.number()?, said.number()?, said.number()?);
        let (flags, count) = (said.number()?, said.number()?);
        let mut buffers = Vec::new();

        for _ in 0..count {
            let region = self.region(said)?;
            let mut chunk = 0;

            for _ in 0..said.number()? {
                let (_, length) = (said.number()?, said.number()?);

                chunk += u64::from(length.next_multiple_of(8));
            }

            let mut block = None;

            for _ in 0..said.number()? {
                let (kind, data, _) = (said.number()?, said.number()?, said.number()?);
                let (offset, room) = (said.number()?, said.number()?);

                block = match kind {
                    1 => Some(region.part(data.into())),
                    4 => self
                        .memory
                        .get(&data)
                        .map(|file| Region::new(Rc::clone(file), offset, room)),
                    _ => None,
                };
            }

            buffers.push(Buffer {
                region,
                chunk,
                block,
                own: None,
            });
        }

        self.buffers = buffers;
        self.next = 0;

        if count > 0 && flags & 1 != 0 && self.shape.brings_memory {
            self.bring_memory();
        }

        Some(())
    }

    fn bring_memory(&mut self) {
        let (size, _) = self.bytes_of_a_picture();
        let mut told = vec![
            Pod::Int(said::OUTPUT),
            Pod::Int(said::OUR_PORT),
            Pod::Int(said::NOWHERE.cast_signed()),
            Pod::Int(self.buffers.len() as i32),
        ];
        let mut made = Vec::new();

        for _ in 0..self.buffers.len() {
            let Ok(memory) = memfd_create("a lens", MemfdFlags::CLOEXEC) else {
                return;
            };
            let file = File::from(memory);

            if file.set_len(size.max(0) as u64).is_err() {
                return;
            }

            made.push(file);
        }

        for at in 0..made.len() {
            told.extend([
                Pod::Int(1),
                Pod::Id(said::MEMORY_FILE),
                Pod::Fd(at as i64),
                Pod::Int(1 | 2 | 8),
                Pod::Int(0),
                Pod::Int(size),
            ]);
        }

        let fds: Vec<BorrowedFd<'_>> = made.iter().map(AsFd::as_fd).collect();
        let _ = self.connection.say(said::NODE, calls::BUFFERS, told, &fds);

        for (buffer, file) in self.buffers.iter_mut().zip(made) {
            buffer.own = Some(file);
        }
    }

    fn take(&mut self, heard: Heard) {
        let Heard {
            by,
            what,
            said,
            mut fds,
        } = heard;
        let Some(mut said) = said.into_reader() else {
            return;
        };

        match by {
            said::CORE => self.take_from_the_core(what, &mut said, &mut fds),

            said::NODE => {
                let _ = self.take_of_the_node(what, &mut said, &mut fds);
            }

            _ => {}
        }
    }

    fn take_from_the_core(&mut self, what: u8, said: &mut Reader, fds: &mut [Option<OwnedFd>]) {
        match what {
            events::PING => {
                if let (Some(id), Some(number)) = (said.pod(), said.pod()) {
                    self.say(said::CORE, calls::PONG, vec![id, number]);
                }
            }

            events::MEMORY => {
                let (id, _) = (said.number(), said.number());
                let fd = said
                    .fd()
                    .and_then(|at| fds.get_mut(at))
                    .and_then(Option::take);

                if let (Some(id), Some(fd)) = (id, fd) {
                    self.memory.insert(id, Rc::new(File::from(fd)));
                }
            }

            _ => {}
        }
    }

    fn take_of_the_node(
        &mut self,
        what: u8,
        said: &mut Reader,
        fds: &mut [Option<OwnedFd>],
    ) -> Option<()> {
        let mut fd = |at: Option<usize>| fds.get_mut(at?)?.take();

        match what {
            events::TRANSPORT => {
                let (woken, tells) = (fd(said.fd())?, fd(said.fd())?);
                let record = self.region(said)?;

                self.graph
                    .is_taken_over(Transport {
                        record,
                        woken,
                        tells,
                    })
                    .ok()?;
            }

            SET_PARAM => {
                let (_, _) = (said.number()?, said.number()?);

                for (id, value) in values_of(&said.pod()?) {
                    self.shape.values.retain(|(known, _)| *known != id);
                    self.shape.values.push((id, value));

                    let _ = self.turned.send((id, value));
                }

                self.tell_of_the_node(false);
            }

            events::EXCHANGE => match said.number()? {
                3 => self.graph.clock = self.region(said),

                7 => {
                    self.graph.position = self.region(said);
                    self.graph.follows_its_driver().ok()?;
                }

                _ => {}
            },

            events::COMMAND => {
                if let Some(Pod::Object { id, .. }) = said.pod() {
                    self.graph.runs(id == 2).ok()?;
                }
            }

            events::PORT_PARAM => {
                let (_, _) = (said.number()?, said.number()?);

                if said.number()? == said::FORMAT {
                    let _ = said.number()?;

                    self.format = said.pod().filter(|format| *format != Pod::None);
                    self.buffers.clear();
                    self.tell_of_the_port();
                }
            }

            events::PORT_BUFFERS => self.uses_buffers(said)?,

            events::PORT_EXCHANGE => {
                let (_, _) = (said.number()?, said.number()?);
                let (mix, kind) = (said.number()?, said.number()?);

                if kind == 1 {
                    let exchange = self.region(said);

                    self.graph.peers.retain(|peer| peer.mix != mix);
                    self.graph.peers.push(Peer { mix, exchange });
                }
            }

            events::TARGET => {
                let id = said.number()?;
                let wakes = fd(said.fd());
                let record = self.region(said);

                self.graph.targets.retain(|target| target.id != id);

                if let (Some(record), Some(wakes)) = (record, wakes) {
                    self.graph.targets.push(Target { id, record, wakes });
                }
            }

            _ => {}
        }

        Some(())
    }
}

impl Looked {
    fn greeted(socket: UnixStream) -> Self {
        let mut looked = Self {
            connection: Connection::over(socket),
            sources: HashMap::new(),
            sinks: HashMap::new(),
            asked: HashMap::new(),
            ports: Vec::new(),
            linked: HashSet::new(),
            next: REGISTRY + 1,
        };
        let ourselves = Pod::dictionary(&[("application.name", "VDE")]);

        looked.say(said::CORE, calls::HELLO, vec![Pod::Int(4)]);
        looked.say(
            said::CLIENT,
            calls::UPDATE_OURSELVES,
            vec![Pod::Struct(ourselves)],
        );
        looked.say(
            said::CORE,
            calls::GET_REGISTRY,
            vec![Pod::Int(3), Pod::Int(REGISTRY.cast_signed())],
        );
        looked
    }

    fn say(&mut self, to: u32, what: u8, said: Vec<Pod>) {
        let _ = self.connection.say(to, what, said, &[]);
    }

    fn runs(&mut self, stops: &AtomicBool) {
        while !stops.load(Ordering::Relaxed) {
            thread::sleep(APART);

            let Ok(heard) = self.connection.hear() else {
                return;
            };

            for heard in heard {
                self.take(heard);
            }

            self.link();
        }
    }

    fn take(&mut self, heard: Heard) {
        let Heard { by, what, said, .. } = heard;
        let Some(mut said) = said.into_reader() else {
            return;
        };

        match (by, what) {
            (said::CORE, events::PING) => {
                if let (Some(id), Some(number)) = (said.pod(), said.pod()) {
                    self.say(said::CORE, calls::PONG, vec![id, number]);
                }
            }

            (REGISTRY, 0) => {
                let (Some(id), Some(_), Some(interface), Some(_)) =
                    (said.number(), said.number(), said.text(), said.number())
                else {
                    return;
                };
                let props: HashMap<String, String> =
                    said.dictionary().unwrap_or_default().into_iter().collect();
                let is =
                    |name: &str, value: &str| props.get(name).is_some_and(|said| said == value);

                if interface == "PipeWire:Interface:Node" {
                    if is("media.class", "Video/Source") {
                        self.sources.insert(id, props.get("object.serial").cloned());
                    } else if is("media.class", "Stream/Input/Video") {
                        self.ask_what_it_wishes(id);
                    }
                } else if interface == "PipeWire:Interface:Port"
                    && let Some(node) = props.get("node.id").and_then(|node| node.parse().ok())
                {
                    self.ports.push((node, id, is("port.direction", "out")));
                }
            }

            (REGISTRY, 1) => {
                if let Some(gone) = said.number() {
                    self.sources.remove(&gone);
                    self.sinks.remove(&gone);
                    self.asked.retain(|_, node| *node != gone);
                    self.ports
                        .retain(|(node, port, _)| *node != gone && *port != gone);
                    self.linked
                        .retain(|(from, to)| *from != gone && *to != gone);
                }
            }

            (by, 0) => {
                let Some(&node) = self.asked.get(&by) else {
                    return;
                };
                let props = props_told_of_a_node(&mut said);

                if !props.is_empty() {
                    let wished = props.into_iter().find(|(name, _)| name == "target.object");

                    self.sinks.insert(node, wished.map(|(_, serial)| serial));
                }
            }

            _ => {}
        }
    }

    fn ask_what_it_wishes(&mut self, node: u32) {
        let asked = self.next;

        self.next += 1;
        self.asked.insert(asked, node);
        self.say(
            REGISTRY,
            calls::BIND,
            vec![
                Pod::Int(node.cast_signed()),
                Pod::text("PipeWire:Interface:Node"),
                Pod::Int(3),
                Pod::Int(asked.cast_signed()),
            ],
        );
    }

    fn link(&mut self) {
        let port_of = |node: u32, is_out: bool| {
            self.ports
                .iter()
                .find(|(of, _, out)| *of == node && *out == is_out)
                .map(|(_, port, _)| *port)
        };
        let mut wanted = Vec::new();

        for (&sink, target) in &self.sinks {
            if self.linked.iter().any(|(_, to)| *to == sink) {
                continue;
            }

            let source = match target {
                Some(target) => self
                    .sources
                    .iter()
                    .find(|(_, serial)| serial.as_ref() == Some(target))
                    .map(|(id, _)| *id),

                None => self.sources.keys().min().copied(),
            };

            if let Some(source) = source
                && let (Some(from), Some(to)) = (port_of(source, true), port_of(sink, false))
            {
                wanted.push((source, from, sink, to));
            }
        }

        for (source, from, sink, to) in wanted {
            let ends = [source, from, sink, to].map(|end| end.to_string());
            let props = Pod::dictionary(&[
                ("link.output.node", &ends[0]),
                ("link.output.port", &ends[1]),
                ("link.input.node", &ends[2]),
                ("link.input.port", &ends[3]),
            ]);
            let link = self.next;

            self.next += 1;
            self.linked.insert((source, sink));
            self.say(
                said::CORE,
                calls::CREATE,
                vec![
                    Pod::text("link-factory"),
                    Pod::text("PipeWire:Interface:Link"),
                    Pod::Int(3),
                    Pod::Struct(props),
                    Pod::Int(link.cast_signed()),
                ],
            );
        }
    }
}
