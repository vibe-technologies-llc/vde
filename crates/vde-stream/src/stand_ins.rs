use std::{
    collections::HashMap,
    env,
    fs::{self, File},
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::net::UnixStream,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    rc::Rc,
    sync::atomic::{AtomicU32, Ordering},
    thread,
    time::{Duration, Instant},
};

use vde_core::Rect;

use crate::{
    graph::{Graph, Peer, Target, Transport},
    look::{Colours, Pixel},
    memory::Region,
    pod::{Field, How, Pod, Reader},
    said::{self, Agreed, calls, events},
    source::Picture,
    wire::{Connection, Heard},
};

const PATIENCE: Duration = Duration::from_secs(10);
const REGISTRY: u32 = 3;
const AFTER_THE_REGISTRY: u32 = 4;
const MEMORY_NAMED: u32 = 4;

pub(crate) const TILED: u64 = 0x0100_0000_0000_0002;
pub(crate) const LINEAR: u64 = 0;

const CONFIG: &str = r#"
context.properties = {
    core.daemon = true
    core.name = pipewire-0
    support.dbus = false
}
context.spa-libs = {
    support.* = support/libspa-support
}
context.modules = [
    { name = libpipewire-module-protocol-native
      args = { sockets = [ { name = "pipewire-0" } ] } }
    { name = libpipewire-module-access }
    { name = libpipewire-module-metadata }
    { name = libpipewire-module-client-node }
    { name = libpipewire-module-link-factory }
]
"#;

pub mod lens;

pub struct Daemon {
    folder: PathBuf,
    child: Child,
}

#[derive(Clone, Copy)]
pub struct Wanted {
    pub pixel: Pixel,
    pub colours: Option<Colours>,
    pub takes_it_from_the_gpu: bool,
}

pub(crate) struct Block {
    pub(crate) memory: u32,
    pub(crate) offset: u32,
    pub(crate) length: u32,
    pub(crate) chunk: Region,
}

pub(crate) struct Buffer {
    pub(crate) chunk: Region,
    pub(crate) data: Region,
    pub(crate) blocks: Vec<Block>,
    header: Option<Region>,
    pub(crate) damage: Option<(Region, u64)>,
}

#[derive(Clone, Copy, Debug)]
pub struct Stamp {
    pub number: u64,
    pub time: u64,
}

pub struct Consumer {
    pub(crate) connection: Connection,
    pub(crate) memory: HashMap<u32, Rc<File>>,
    pub(crate) kinds: HashMap<u32, u32>,
    pub(crate) graph: Graph,
    wanted: Vec<Pod>,
    asks_beside: Vec<(u32, i32)>,
    pub(crate) format: Option<Pod>,
    pub(crate) formats_told: usize,
    pub(crate) buffers: Vec<Buffer>,
    pub(crate) node: Option<u32>,
    ports: Vec<(u32, u32)>,
    pub(crate) props: HashMap<String, String>,
    pub(crate) link_failure: Option<String>,
    watched: Option<u32>,
    link: Option<u32>,
    next_object: u32,
}

impl Daemon {
    #[must_use]
    pub fn started() -> Self {
        Self::configured(CONFIG)
    }

    #[must_use]
    pub fn driving(group: &str) -> Self {
        let factory = "    { name = libpipewire-module-spa-node-factory }\n]\n";
        let driver = format!(
            "context.objects = [\n    {{ factory = spa-node-factory args = {{ \
             factory.name = support.node.driver node.name = driver node.group = {group} \
             priority.driver = 200000 }} }}\n]\n"
        );

        Self::configured(&CONFIG.replacen("\n]\n", &format!("\n{factory}{driver}"), 1))
    }

    fn configured(configuration: &str) -> Self {
        static NUMBERED: AtomicU32 = AtomicU32::new(0);

        let number = NUMBERED.fetch_add(1, Ordering::Relaxed);
        let folder = env::temp_dir().join(format!("vde-stream-{}-{number}", std::process::id()));
        let config = folder.join("daemon.conf");

        fs::create_dir_all(&folder).unwrap();
        fs::write(&config, configuration).unwrap();

        let child = Command::new("pipewire")
            .arg("-c")
            .arg(&config)
            .env("PIPEWIRE_RUNTIME_DIR", &folder)
            .env("XDG_RUNTIME_DIR", &folder)
            .env("XDG_CONFIG_HOME", &folder)
            .env_remove("PIPEWIRE_REMOTE")
            .env_remove("DBUS_SESSION_BUS_ADDRESS")
            .stdin(Stdio::null())
            .spawn()
            .inspect_err(|_| {
                let _ = fs::remove_dir_all(&folder);
            })
            .unwrap();
        let daemon = Self { folder, child };

        let _ = daemon.reached();
        daemon
    }

    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub(crate) fn reached(&self) -> Connection {
        Connection::over(self.socket())
    }

    #[must_use]
    pub fn socket(&self) -> UnixStream {
        socket_in(&self.folder)
    }
}

#[must_use]
pub fn socket_in(folder: &Path) -> UnixStream {
    let at = folder.join("pipewire-0");
    let asked = Instant::now();

    loop {
        match UnixStream::connect(&at) {
            Ok(socket) => return socket,
            Err(error) => assert!(asked.elapsed() < PATIENCE, "no daemon: {error}"),
        }

        thread::sleep(Duration::from_millis(10));
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

pub(crate) fn wanted_format(wanted: Wanted) -> Pod {
    let modifiers = wanted
        .takes_it_from_the_gpu
        .then_some([TILED, TILED, LINEAR].as_slice());

    format_in(wanted, modifiers)
}

fn format_in(wanted: Wanted, modifiers: Option<&[u64]>) -> Pod {
    const MEDIUM: u32 = 1;
    const KIND: u32 = 2;
    const PIXEL: u32 = 0x20001;
    const MODIFIER: u32 = 0x20002;
    const RANGE: u32 = 0x2000c;
    const MATRIX: u32 = 0x2000d;
    const CURVE: u32 = 0x2000e;
    const CORNERS: u32 = 0x2000f;
    const MANDATORY_AND_LEFT_OPEN: u32 = 24;

    let mut fields = vec![
        Field::new(MEDIUM, Pod::Id(2)),
        Field::new(KIND, Pod::Id(1)),
        Field::new(PIXEL, Pod::Id(wanted.pixel.number())),
    ];

    if let Some(colours) = wanted.colours {
        fields.push(Field::new(CURVE, Pod::Id(colours.curve.number())));
        fields.push(Field::new(CORNERS, Pod::Id(colours.corners.number())));
        fields.push(Field::new(MATRIX, Pod::Id(colours.matrix.number())));
        fields.push(Field::new(RANGE, Pod::Id(colours.range.number())));
    }

    if let Some(modifiers) = modifiers {
        let modifiers = modifiers
            .iter()
            .map(|modifier| Pod::Long(modifier.cast_signed()));

        fields.push(Field {
            key: MODIFIER,
            flags: MANDATORY_AND_LEFT_OPEN,
            pod: Pod::Choice(How::Any, modifiers.collect()),
        });
    }

    Pod::Object {
        kind: 0x40003,
        id: said::ENUM_FORMAT,
        fields,
    }
}

impl Consumer {
    #[must_use]
    pub fn looking(daemon: &Daemon, wanted: Wanted) -> Self {
        const HEADER_BYTES: i32 = 32;

        Self::greeted_asking(
            daemon.reached(),
            vec![wanted_format(wanted)],
            vec![(said::HEADER, HEADER_BYTES)],
        )
    }

    #[must_use]
    pub fn taking_from_the_gpu(folder: &Path, wanted: Wanted, modifiers: &[u64]) -> Self {
        const HEADER_BYTES: i32 = 32;

        let preferred_first: Vec<u64> =
            modifiers.iter().take(1).chain(modifiers).copied().collect();

        Self::greeted_asking(
            Connection::over(socket_in(folder)),
            vec![format_in(wanted, Some(&preferred_first))],
            vec![(said::HEADER, HEADER_BYTES)],
        )
    }

    #[must_use]
    pub fn grouped(daemon: &Daemon, wanted: Wanted, group: &str) -> Self {
        const HEADER_BYTES: i32 = 32;

        Self::greeted_with(
            daemon.reached(),
            vec![wanted_format(wanted)],
            vec![(said::HEADER, HEADER_BYTES)],
            &[("node.group", group)],
        )
    }

    #[cfg(test)]
    pub(crate) fn greeted(connection: Connection, wanted: Vec<Wanted>) -> Self {
        let wanted = wanted.into_iter().map(wanted_format).collect();

        Self::greeted_asking(connection, wanted, Vec::new())
    }

    pub(crate) fn greeted_asking(
        connection: Connection,
        wanted: Vec<Pod>,
        asks_beside: Vec<(u32, i32)>,
    ) -> Self {
        Self::greeted_with(connection, wanted, asks_beside, &[])
    }

    fn greeted_with(
        connection: Connection,
        wanted: Vec<Pod>,
        asks_beside: Vec<(u32, i32)>,
        said_of_the_node: &[(&str, &str)],
    ) -> Self {
        let mut consumer = Self {
            connection,
            memory: HashMap::new(),
            kinds: HashMap::new(),
            graph: Graph::default(),
            wanted,
            asks_beside,
            format: None,
            formats_told: 0,
            buffers: Vec::new(),
            node: None,
            ports: Vec::new(),
            props: HashMap::new(),
            link_failure: None,
            watched: None,
            link: None,
            next_object: AFTER_THE_REGISTRY,
        };
        let ourselves = Pod::dictionary(&[("application.name", "VDE")]);
        let node: Vec<(&str, &str)> = [("node.name", "looks"), ("node.want-driver", "true")]
            .into_iter()
            .chain(said_of_the_node.iter().copied())
            .collect();
        let node = Pod::dictionary(&node);

        consumer.say(said::CORE, calls::HELLO, vec![Pod::Int(4)]);
        consumer.say(
            said::CLIENT,
            calls::UPDATE_OURSELVES,
            vec![Pod::Struct(ourselves)],
        );
        consumer.say(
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
        consumer.say(
            said::CORE,
            calls::GET_REGISTRY,
            vec![Pod::Int(3), Pod::Int(REGISTRY.cast_signed())],
        );
        consumer.say(
            said::NODE,
            calls::UPDATE,
            vec![
                Pod::Int(3),
                Pod::Int(0),
                Pod::Struct(vec![
                    Pod::Int(1),
                    Pod::Int(0),
                    Pod::Long(5),
                    Pod::Long(1),
                    Pod::Int(0),
                    Pod::Int(0),
                ]),
            ],
        );
        consumer.tell_of_the_port();
        consumer.say(said::NODE, calls::ACTIVATE, vec![Pod::Bool(true)]);
        consumer
    }

    pub(crate) fn say(&mut self, to: u32, what: u8, said: Vec<Pod>) {
        self.connection.say(to, what, said, &[]).unwrap();
    }

    pub(crate) fn agreed(&self) -> Option<Agreed> {
        self.format.as_ref().and_then(Agreed::of)
    }

    #[must_use]
    pub fn told(&self) -> Option<Picture> {
        self.agreed().map(|agreed| Picture {
            size: agreed.size,
            pixel: agreed.pixel,
            colours: agreed.colours,
            modifier: agreed.modifiers.first().copied(),
            at_most_a_second: agreed.at_most_a_second,
        })
    }

    fn tell_of_the_port(&mut self) {
        const INPUT: i32 = 0;

        let mut params = self.wanted.clone();

        params.push(said::exchanges());
        params.extend(self.asks_beside.iter().map(|&(kind, length)| Pod::Object {
            kind: 0x40005,
            id: said::META,
            fields: vec![
                Field::new(1, Pod::Id(kind)),
                Field::new(2, Pod::Int(length)),
            ],
        }));

        if let Some(agreed) = self.agreed() {
            params.extend(self.format.clone());
            params.push(said::buffers(
                !agreed.modifiers.is_empty(),
                agreed.size,
                agreed.pixel,
            ));
        }

        let has_a_format = self.format.is_some();
        let kinds = [
            (said::ENUM_FORMAT, 2),
            (said::META, 2),
            (said::EXCHANGE, 2),
            (said::FORMAT, if has_a_format { 6 } else { 4 }),
            (said::BUFFERS, if has_a_format { 2 } else { 0 }),
        ];
        let info = [
            Pod::Long(15),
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
            Pod::Int(3),
            Pod::Int(params.len() as i32),
        ];

        let info = Pod::Struct(info.into_iter().chain(kinds).collect());

        self.say(
            said::NODE,
            calls::UPDATE_A_PORT,
            head.into_iter().chain(params).chain([info]).collect(),
        );
    }

    #[must_use]
    pub fn numbers_told(&self) -> Option<[u32; 5]> {
        const PIXEL: u32 = 0x20001;
        const RANGE: u32 = 0x2000c;
        const MATRIX: u32 = 0x2000d;
        const CURVE: u32 = 0x2000e;
        const CORNERS: u32 = 0x2000f;

        let format = self.format.as_ref()?;
        let number_of = |key| match format.field(key)?.pod.values().first()? {
            Pod::Id(number) => Some(*number),
            _ => None,
        };

        Some([
            number_of(PIXEL)?,
            number_of(CORNERS)?,
            number_of(CURVE)?,
            number_of(MATRIX)?,
            number_of(RANGE)?,
        ])
    }

    #[must_use]
    pub fn finds_both_ends(&self, node: u32) -> bool {
        self.node
            .is_some_and(|own| self.port_of(node).is_some() && self.port_of(own).is_some())
    }

    pub fn is_linked_to(&mut self, node: u32) {
        let (from, to) = (
            self.port_of(node).unwrap(),
            self.port_of(self.node.unwrap()).unwrap(),
        );

        let ends = [node, from, self.node.unwrap(), to].map(|end| end.to_string());
        let props = Pod::dictionary(&[
            ("link.output.node", &ends[0]),
            ("link.output.port", &ends[1]),
            ("link.input.node", &ends[2]),
            ("link.input.port", &ends[3]),
        ]);

        let link = self.numbered_anew();

        self.link = Some(link);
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

    pub fn watches(&mut self, node: u32) {
        let watched = self.numbered_anew();

        self.watched = Some(watched);
        self.say(
            REGISTRY,
            calls::BIND,
            vec![
                Pod::Int(node.cast_signed()),
                Pod::text("PipeWire:Interface:Node"),
                Pod::Int(3),
                Pod::Int(watched.cast_signed()),
            ],
        );
    }

    const fn numbered_anew(&mut self) -> u32 {
        let number = self.next_object;

        self.next_object += 1;
        number
    }

    #[must_use]
    pub fn prop(&self, name: &str) -> Option<&str> {
        self.props.get(name).map(String::as_str)
    }

    #[must_use]
    pub fn refusal(&self) -> Option<&str> {
        self.link_failure.as_deref()
    }

    pub(crate) fn port_of(&self, node: u32) -> Option<u32> {
        self.ports
            .iter()
            .find(|(of, _)| *of == node)
            .map(|(_, port)| *port)
    }

    pub fn waits_on(&self) -> impl Iterator<Item = BorrowedFd<'_>> {
        let woken = self
            .graph
            .transport
            .as_ref()
            .map(|transport| transport.woken.as_fd());

        [self.connection.as_fd()].into_iter().chain(woken)
    }

    pub fn look(&mut self) {
        for heard in self.connection.hear().unwrap() {
            self.take(heard);
        }
    }

    fn take(&mut self, heard: Heard) {
        let Heard {
            by,
            what,
            said,
            mut fds,
        } = heard;
        let mut said = said.into_reader().unwrap();

        match by {
            said::CORE => self.take_from_the_core(what, &mut said, &mut fds),
            said::NODE => self.take_of_the_node(what, &mut said, &mut fds),
            REGISTRY if what == 0 => self.take_a_global(&mut said),
            by if what == 0 && self.watched == Some(by) => self.take_of_the_watched(&mut said),
            by if what == 0 && self.link == Some(by) => self.take_of_the_link(&mut said),
            _ => {}
        }
    }

    fn take_from_the_core(&mut self, what: u8, said: &mut Reader, fds: &mut [Option<OwnedFd>]) {
        match what {
            events::PING => {
                let (id, number) = (said.pod().unwrap(), said.pod().unwrap());

                self.say(said::CORE, calls::PONG, vec![id, number]);
            }

            events::ERROR => {
                let (of, _, _) = (said.number(), said.number(), said.number());
                let why = said.text().unwrap_or_default();

                if of.is_some() && of == self.link {
                    self.link_failure = Some(why);
                }
            }

            events::MEMORY => {
                let (id, kind) = (said.number().unwrap(), said.number().unwrap());
                let fd = fds[said.fd().unwrap()].take().unwrap();

                self.memory.insert(id, Rc::new(File::from(fd)));
                self.kinds.insert(id, kind);
            }

            events::NAMED => {
                let (of, node) = (said.number(), said.number());

                if of == Some(said::NODE) {
                    self.node = node;
                }
            }

            _ => {}
        }
    }

    fn take_a_global(&mut self, said: &mut Reader) {
        let (Some(id), Some(_), Some(interface), Some(_)) =
            (said.number(), said.number(), said.text(), said.number())
        else {
            return;
        };

        if interface == "PipeWire:Interface:Port" {
            let props = said.dictionary().unwrap_or_default();
            let node = props
                .iter()
                .find(|(key, _)| key == "node.id")
                .and_then(|(_, node)| node.parse().ok());

            self.ports.extend(node.map(|node| (node, id)));
        }
    }

    fn take_of_the_watched(&mut self, said: &mut Reader) {
        self.props.extend(props_told_of_a_node(said));
    }

    fn take_of_the_link(&mut self, said: &mut Reader) {
        let parts: Vec<Pod> = std::iter::from_fn(|| said.pod()).collect();

        if let [_, _, _, _, _, _, Pod::Int(state), Pod::Text(why), ..] = parts.as_slice()
            && *state < 0
        {
            self.link_failure = Some(why.clone());
        }
    }

    fn take_of_the_node(&mut self, what: u8, said: &mut Reader, fds: &mut [Option<OwnedFd>]) {
        const CLOCK: u32 = 3;
        const POSITION: u32 = 7;
        const OF_BUFFERS: u32 = 1;
        const START: u32 = 2;

        let mut fd = |at: Option<usize>| fds.get_mut(at?)?.take();

        match what {
            events::TRANSPORT => {
                let (woken, tells) = (fd(said.fd()), fd(said.fd()));
                let record = self.region(said).unwrap();

                self.graph
                    .is_taken_over(Transport {
                        record,
                        woken: woken.unwrap(),
                        tells: tells.unwrap(),
                    })
                    .unwrap();
            }

            events::EXCHANGE => match said.number() {
                Some(CLOCK) => self.graph.clock = self.region(said),

                Some(POSITION) => {
                    self.graph.position = self.region(said);
                    self.graph.follows_its_driver().unwrap();
                }

                _ => {}
            },

            events::COMMAND => {
                if let Some(Pod::Object { id, .. }) = said.pod() {
                    self.graph.runs(id == START).unwrap();
                }
            }

            events::PORT_PARAM => {
                let (_, _) = (said.number(), said.number());

                if said.number() == Some(said::FORMAT) {
                    let _ = said.number();

                    self.format = said.pod().filter(|format| !matches!(format, Pod::None));
                    self.formats_told += usize::from(self.format.is_some());
                    self.buffers.clear();
                    self.tell_of_the_port();
                }
            }

            events::PORT_BUFFERS => self.uses_buffers(said),

            events::PORT_EXCHANGE => {
                let (_, _) = (said.number(), said.number());
                let (mix, kind) = (said.number().unwrap(), said.number());

                if kind == Some(OF_BUFFERS) {
                    let exchange = self.region(said);

                    self.graph.peers.retain(|peer| peer.mix != mix);
                    self.graph.peers.push(Peer { mix, exchange });
                }
            }

            events::TARGET => {
                let id = said.number().unwrap();
                let wakes = fd(said.fd());
                let record = self.region(said);

                self.graph.targets.retain(|target| target.id != id);

                if let (Some(record), Some(wakes)) = (record, wakes) {
                    self.graph.targets.push(Target { id, record, wakes });
                }
            }

            _ => {}
        }
    }

    fn region(&self, said: &mut Reader) -> Option<Region> {
        let (memory, offset, length) = (said.number()?, said.number()?, said.number()?);

        Some(Region::new(
            Rc::clone(self.memory.get(&memory)?),
            offset,
            length,
        ))
    }

    fn uses_buffers(&mut self, said: &mut Reader) {
        let (_, _, _, _) = (said.number(), said.number(), said.number(), said.number());
        let count = said.number().unwrap();

        self.buffers = (0..count)
            .map(|_| {
                let beside = self.region(said).unwrap();
                let (mut at, mut header, mut damage) = (0, None, None);

                for _ in 0..said.number().unwrap() {
                    let (kind, length) = (said.number().unwrap(), said.number().unwrap());

                    if kind == said::HEADER {
                        header = Some(beside.part(at));
                    }

                    if kind == said::DAMAGE {
                        damage = Some((beside.part(at), u64::from(length)));
                    }

                    at += u64::from(length.next_multiple_of(8));
                }

                let blocks: Vec<Block> = (0..u64::from(said.number().unwrap()))
                    .map(|block| {
                        let (kind, memory) = (said.number().unwrap(), said.number().unwrap());
                        let _ = said.number();
                        let (offset, length) = (said.number().unwrap(), said.number().unwrap());

                        assert_eq!(kind, MEMORY_NAMED);

                        Block {
                            memory,
                            offset,
                            length,
                            chunk: beside.part(at + block * 16),
                        }
                    })
                    .collect();
                let Block {
                    memory,
                    offset,
                    length,
                    ..
                } = blocks[0];

                Buffer {
                    chunk: beside.part(at),
                    data: Region::new(Rc::clone(&self.memory[&memory]), offset, length),
                    blocks,
                    header,
                    damage,
                }
            })
            .collect();
    }

    pub fn shown(&mut self) -> Option<usize> {
        self.handed().first().copied()
    }

    pub fn handed(&mut self) -> Vec<usize> {
        let found = self.holds();

        self.graph.was_woken().unwrap();
        found
    }

    #[must_use]
    pub fn holds(&self) -> Vec<usize> {
        const HAS_DATA: u32 = 2;

        self.graph
            .peers
            .iter()
            .filter_map(|peer| peer.exchange.as_ref())
            .flat_map(|exchange| {
                [0, 8]
                    .into_iter()
                    .filter(|at| *at < exchange.length())
                    .filter_map(|at| {
                        let (status, buffer) =
                            (exchange.word(at).unwrap(), exchange.word(at + 4).unwrap());

                        (status == HAS_DATA && (buffer as usize) < self.buffers.len())
                            .then_some(buffer as usize)
                    })
            })
            .collect()
    }

    #[must_use]
    pub fn has_pictures(&self) -> bool {
        !self.buffers.is_empty()
    }

    #[must_use]
    pub fn bytes_of(&self, at: usize) -> Vec<u8> {
        let data = &self.buffers[at].data;

        (0..data.length())
            .step_by(4)
            .flat_map(|at| data.word(at).unwrap().to_ne_bytes())
            .collect()
    }

    #[must_use]
    pub fn stride_of(&self, at: usize) -> u32 {
        const STRIDE: u64 = 8;

        self.buffers[at].chunk.word(STRIDE).unwrap()
    }

    #[must_use]
    pub fn dma_bufs_of(&self, at: usize) -> Vec<OwnedFd> {
        self.buffers[at]
            .blocks
            .iter()
            .map(|block| {
                assert_eq!(self.kinds.get(&block.memory), Some(&said::DMA_BUF));
                assert_eq!(block.offset, 0);

                self.memory[&block.memory].try_clone().unwrap().into()
            })
            .collect()
    }

    #[must_use]
    pub fn planes_of(&self, at: usize) -> Vec<[u32; 3]> {
        self.buffers[at]
            .blocks
            .iter()
            .map(|block| [0, 4, 8].map(|word| block.chunk.word(word).unwrap()))
            .collect()
    }

    #[must_use]
    pub fn number_of(&self, at: usize) -> u64 {
        self.stamp(at).number
    }

    #[must_use]
    pub fn handed_over(&self) -> u64 {
        (0..self.buffers.len())
            .map(|at| self.number_of(at))
            .max()
            .unwrap_or_default()
    }

    #[must_use]
    pub fn damage(&self, at: usize) -> Option<Vec<Rect>> {
        let (region, length) = self.buffers[at].damage.as_ref()?;

        let areas = (0..length / 16)
            .map(|area| {
                let [x, y, width, height] = [0, 4, 8, 12]
                    .map(|number| region.word(area * 16 + number).unwrap().cast_signed());

                Rect::new(x, y, width, height)
            })
            .take_while(|area| !area.is_empty())
            .collect();

        Some(areas)
    }

    #[must_use]
    pub fn stamp(&self, at: usize) -> Stamp {
        const TIME: u64 = 8;
        const NUMBER: u64 = 24;

        let header = self.buffers[at].header.as_ref().unwrap();

        Stamp {
            number: header.long(NUMBER).unwrap(),
            time: header.long(TIME).unwrap(),
        }
    }
}

fn props_told_of_a_node(said: &mut Reader) -> Vec<(String, String)> {
    let (_, _, _) = (said.number(), said.number(), said.number());
    let _ = said.pod();
    let (_, _, _) = (said.number(), said.number(), said.number());
    let _ = said.pod();

    said.dictionary().unwrap_or_default()
}
