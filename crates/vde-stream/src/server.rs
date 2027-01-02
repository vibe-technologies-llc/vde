use std::{
    collections::{BTreeMap, HashMap},
    os::{
        fd::{AsFd, BorrowedFd},
        unix::net::UnixStream,
    },
};

use crate::{
    error::{Error, Result},
    pod::{Pod, Reader},
    said::{CLIENT, CORE, calls, events},
    wire::{Connection, Heard},
};

pub const PROP_INFO: u32 = 1;
pub const PROPS: u32 = 2;
pub const ENUM_FORMAT: u32 = 3;
pub const FORMAT: u32 = 4;

const REGISTRY: u32 = 2;
const LISTED: i32 = 1;
const TOLD: i32 = 2;

pub type Dictionary = BTreeMap<String, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Node,
    Device,
    Client,
    Link,
    Metadata,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Suspended,
    Idle,
    Running,
    Failed,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub enum Metadata {
    Settings,
    SessionManager,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Watching {
    Sound,
    Cameras,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Came {
        id: u32,
        kind: Kind,
        props: Dictionary,
    },
    Gone {
        id: u32,
    },
    Node {
        id: u32,
        state: Option<State>,
        props: Option<Dictionary>,
        unset: Vec<u32>,
    },
    Device {
        id: u32,
        props: Option<Dictionary>,
        unset: Vec<u32>,
    },
    Client {
        id: u32,
        props: Dictionary,
    },
    Param {
        id: u32,
        of: u32,
        at: u32,
        param: Pod,
    },
    Property {
        metadata: Metadata,
        subject: u32,
        key: Option<String>,
        value: Option<String>,
    },
    Ready,
    Refused {
        why: String,
    },
}

#[derive(Debug)]
pub struct Server {
    connection: Connection,
    watching: Watching,
    numbered: u32,
    bound: HashMap<u32, (u32, Kind)>,
    metadata: HashMap<Metadata, u32>,
}

impl Kind {
    const fn interface(self) -> &'static str {
        match self {
            Self::Node => "PipeWire:Interface:Node",
            Self::Device => "PipeWire:Interface:Device",
            Self::Client => "PipeWire:Interface:Client",
            Self::Link => "PipeWire:Interface:Link",
            Self::Metadata => "PipeWire:Interface:Metadata",
        }
    }

    fn of(interface: &str) -> Option<Self> {
        [
            Self::Node,
            Self::Device,
            Self::Client,
            Self::Link,
            Self::Metadata,
        ]
        .into_iter()
        .find(|kind| kind.interface() == interface)
    }

    fn is_wanted(self, watching: Watching, props: &Dictionary) -> bool {
        let is_a_camera = || {
            props
                .get("media.class")
                .is_some_and(|class| class == "Video/Source")
        };

        match (watching, self) {
            (Watching::Sound, Self::Node) => props
                .get("media.class")
                .is_some_and(|class| class.split('/').any(|part| part == "Audio")),

            (Watching::Sound, Self::Device) => {
                props.get("device.api").is_some_and(|api| api == "bluez5")
            }

            (Watching::Sound, Self::Metadata) => metadata_of(props).is_some(),
            (Watching::Sound, Self::Client) => true,
            (Watching::Cameras, Self::Node) => is_a_camera(),
            (Watching::Sound, Self::Link) | (Watching::Cameras, _) => false,
        }
    }
}

impl AsFd for Server {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.connection.as_fd()
    }
}

impl Server {
    pub fn reached() -> Result<Self> {
        Self::greeted(Connection::reached()?, Watching::Sound)
    }

    pub fn watching_cameras(socket: UnixStream) -> Result<Self> {
        Self::greeted(Connection::over(socket), Watching::Cameras)
    }

    fn greeted(connection: Connection, watching: Watching) -> Result<Self> {
        const OF_THE_PROTOCOL: i32 = 4;
        const OF_THE_REGISTRY: i32 = 3;

        let mut server = Self {
            connection,
            watching,
            numbered: REGISTRY,
            bound: HashMap::new(),
            metadata: HashMap::new(),
        };
        let ourselves = Pod::dictionary(&[("application.name", "VDE")]);

        server.say(CORE, calls::HELLO, vec![Pod::Int(OF_THE_PROTOCOL)])?;
        server.say(
            CLIENT,
            calls::UPDATE_OURSELVES,
            vec![Pod::Struct(ourselves)],
        )?;
        server.say(
            CORE,
            calls::GET_REGISTRY,
            vec![Pod::Int(OF_THE_REGISTRY), Pod::Int(REGISTRY.cast_signed())],
        )?;
        server.sync(LISTED)?;
        Ok(server)
    }

    pub fn hear(&mut self) -> Result<Vec<Event>> {
        let mut all = Vec::new();

        for heard in self.connection.hear()? {
            self.take(heard, &mut all)?;
        }

        Ok(all)
    }

    pub fn set_param(&mut self, node: u32, of: u32, param: Pod) -> Result<()> {
        let Some(proxy) = self.proxy_of(node) else {
            return Ok(());
        };

        self.say(
            proxy,
            calls::SET_PARAM,
            vec![Pod::Id(of), Pod::Int(0), param],
        )
    }

    pub fn set_property(
        &mut self,
        metadata: Metadata,
        subject: u32,
        key: &str,
        kind: Option<&str>,
        value: Option<&str>,
    ) -> Result<()> {
        let Some(&proxy) = self.metadata.get(&metadata) else {
            return Ok(());
        };
        let kind = kind.map_or(Pod::None, Pod::text);
        let value = value.map_or(Pod::None, Pod::text);

        self.say(
            proxy,
            calls::SET_PROPERTY,
            vec![Pod::Int(subject.cast_signed()), Pod::text(key), kind, value],
        )
    }

    fn say(&mut self, to: u32, what: u8, said: Vec<Pod>) -> Result<()> {
        self.connection.say(to, what, said, &[])
    }

    fn sync(&mut self, number: i32) -> Result<()> {
        self.say(
            CORE,
            calls::SYNC,
            vec![Pod::Int(CORE.cast_signed()), Pod::Int(number)],
        )
    }

    fn proxy_of(&self, global: u32) -> Option<u32> {
        self.bound
            .iter()
            .find(|(_, (bound, _))| *bound == global)
            .map(|(proxy, _)| *proxy)
    }

    fn take(&mut self, heard: Heard, all: &mut Vec<Event>) -> Result<()> {
        let Heard { by, what, said, .. } = heard;
        let mut said = said.into_reader().ok_or(Error::NotUnderstood)?;

        let understood = match by {
            CORE => self.take_from_the_core(what, &mut said, all)?,
            CLIENT => Some(()),
            REGISTRY => self.take_from_the_registry(what, &mut said, all)?,
            proxy => self.take_from_an_object(proxy, what, &mut said, all),
        };

        understood.ok_or(Error::NotUnderstood)
    }

    fn take_from_the_core(
        &mut self,
        what: u8,
        said: &mut Reader,
        all: &mut Vec<Event>,
    ) -> Result<Option<()>> {
        match what {
            events::PING => {
                let (Some(id), Some(number)) = (said.pod(), said.pod()) else {
                    return Ok(None);
                };

                self.say(CORE, calls::PONG, vec![id, number])?;
            }

            events::DONE => {
                let (_, number) = (said.number(), said.number());

                match number.map(u32::cast_signed) {
                    Some(LISTED) => self.sync(TOLD)?,
                    Some(TOLD) => all.push(Event::Ready),
                    _ => {}
                }
            }

            events::ERROR => {
                const OF_A_PARAM_THAT_IS_NOT_SET: &str = "enum params";

                let (_, _, _) = (said.number(), said.number(), said.number());
                let why = said.text().unwrap_or_default();

                if !why.starts_with(OF_A_PARAM_THAT_IS_NOT_SET) {
                    all.push(Event::Refused { why });
                }
            }

            events::REMOVED => {
                if let Some(proxy) = said.number() {
                    self.bound.remove(&proxy);
                    self.metadata.retain(|_, kept| *kept != proxy);
                }
            }

            _ => {}
        }

        Ok(Some(()))
    }

    fn take_from_the_registry(
        &mut self,
        what: u8,
        said: &mut Reader,
        all: &mut Vec<Event>,
    ) -> Result<Option<()>> {
        const APPEARED: u8 = 0;
        const DISAPPEARED: u8 = 1;
        const OF_AN_OBJECT: i32 = 3;

        match what {
            APPEARED => {
                let (Some(id), Some(_), Some(interface), Some(_)) =
                    (said.number(), said.number(), said.text(), said.number())
                else {
                    return Ok(None);
                };

                let Some(kind) = Kind::of(&interface) else {
                    return Ok(Some(()));
                };
                let props = dictionary(said).unwrap_or_default();

                let is_wanted = kind.is_wanted(self.watching, &props);

                if !is_wanted && self.watching == Watching::Cameras {
                    return Ok(Some(()));
                }

                if is_wanted {
                    self.numbered += 1;

                    let proxy = self.numbered;

                    self.say(
                        REGISTRY,
                        calls::BIND,
                        vec![
                            Pod::Int(id.cast_signed()),
                            Pod::text(&interface),
                            Pod::Int(OF_AN_OBJECT),
                            Pod::Int(proxy.cast_signed()),
                        ],
                    )?;
                    self.bound.insert(proxy, (id, kind));

                    match kind {
                        Kind::Node if self.watching == Watching::Cameras => {
                            self.subscribe(proxy, [PROP_INFO, PROPS, ENUM_FORMAT])?;
                        }

                        Kind::Node => self.subscribe(proxy, [PROPS, ENUM_FORMAT, FORMAT])?,
                        Kind::Device => self.subscribe(proxy, [PROP_INFO, PROPS])?,

                        Kind::Metadata => {
                            if let Some(metadata) = metadata_of(&props) {
                                self.metadata.insert(metadata, proxy);
                            }
                        }

                        Kind::Client | Kind::Link => {}
                    }
                }

                all.push(Event::Came { id, kind, props });
            }

            DISAPPEARED => {
                let Some(id) = said.number() else {
                    return Ok(None);
                };

                all.push(Event::Gone { id });
            }

            _ => {}
        }

        Ok(Some(()))
    }

    fn subscribe<const COUNT: usize>(&mut self, proxy: u32, of: [u32; COUNT]) -> Result<()> {
        const ARRAY: u32 = 13;
        const ID: u32 = 3;

        let body = [size_of::<u32>() as u32, ID]
            .into_iter()
            .chain(of)
            .flat_map(u32::to_ne_bytes)
            .collect();

        self.say(
            proxy,
            calls::SUBSCRIBE_PARAMS,
            vec![Pod::Other(ARRAY, body)],
        )
    }

    fn take_from_an_object(
        &self,
        proxy: u32,
        what: u8,
        said: &mut Reader,
        all: &mut Vec<Event>,
    ) -> Option<()> {
        const INFO: u8 = 0;
        const PARAM: u8 = 1;
        const PROPERTY: u8 = 0;

        let Some((id, kind)) = self.bound.get(&proxy).copied() else {
            return Some(());
        };

        match (kind, what) {
            (Kind::Node, INFO) => all.push(node(id, said)?),

            (Kind::Device, INFO) => all.push(device(id, said)?),

            (Kind::Node | Kind::Device, PARAM) => {
                let _ = said.number()?;

                let (of, at) = (said.number()?, said.number()?);
                let _ = said.number()?;

                all.push(Event::Param {
                    id,
                    of,
                    at,
                    param: said.pod()?,
                });
            }

            (Kind::Client, INFO) => {
                let (_, _) = (said.number()?, said.pod()?);

                all.push(Event::Client {
                    id,
                    props: dictionary(said)?,
                });
            }

            (Kind::Metadata, PROPERTY) => {
                let subject = said.number()?;
                let key = said.text();
                let _ = said.pod()?;
                let metadata = self
                    .metadata
                    .iter()
                    .find(|(_, kept)| **kept == proxy)
                    .map(|(metadata, _)| *metadata)?;

                all.push(Event::Property {
                    metadata,
                    subject,
                    key,
                    value: said.text(),
                });
            }

            _ => {}
        }

        Some(())
    }
}

fn metadata_of(props: &Dictionary) -> Option<Metadata> {
    match props.get("metadata.name").map(String::as_str) {
        Some("settings") => Some(Metadata::Settings),
        Some("sm-settings") => Some(Metadata::SessionManager),
        _ => None,
    }
}

fn dictionary(said: &mut Reader) -> Option<Dictionary> {
    Some(said.dictionary()?.into_iter().collect())
}

fn unreadable(params: Pod, have_changed: bool) -> Option<Vec<u32>> {
    const CAN_BE_READ: u32 = 2;

    let mut params = params.into_reader()?;

    let all = (0..params.number()?)
        .map(|_| params.number().zip(params.number()))
        .collect::<Option<Vec<_>>>()?;

    Some(
        all.into_iter()
            .filter(|(_, flags)| have_changed && flags & CAN_BE_READ == 0)
            .map(|(of, _)| of)
            .collect(),
    )
}

fn device(id: u32, said: &mut Reader) -> Option<Event> {
    const PROPS_CHANGED: i64 = 1;
    const PARAMS_CHANGED: i64 = 2;

    let _ = said.number()?;
    let Pod::Long(changed) = said.pod()? else {
        return None;
    };
    let props = dictionary(said)?;
    let unset = unreadable(said.pod()?, changed & PARAMS_CHANGED != 0)?;

    Some(Event::Device {
        id,
        props: (changed & PROPS_CHANGED != 0).then_some(props),
        unset,
    })
}

fn node(id: u32, said: &mut Reader) -> Option<Event> {
    const STATE_CHANGED: i64 = 4;
    const PROPS_CHANGED: i64 = 8;
    const PARAMS_CHANGED: i64 = 16;

    let (_, _, _) = (said.number()?, said.number()?, said.number()?);
    let Pod::Long(changed) = said.pod()? else {
        return None;
    };
    let (_, _) = (said.number()?, said.number()?);
    let state = said.number()?.cast_signed();
    let _ = said.pod()?;
    let props = dictionary(said)?;
    let unset = unreadable(said.pod()?, changed & PARAMS_CHANGED != 0)?;

    let state = (changed & STATE_CHANGED != 0).then_some(match state {
        3 => State::Running,
        2 => State::Idle,
        -1 => State::Failed,
        _ => State::Suspended,
    });

    Some(Event::Node {
        id,
        state,
        props: (changed & PROPS_CHANGED != 0).then_some(props),
        unset,
    })
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixStream;

    use super::{
        Dictionary, ENUM_FORMAT, Event, Kind, Metadata, PROP_INFO, PROPS, Server, State, Watching,
    };
    use crate::{pod::Pod, wire::Connection};

    fn said(of: &[(&str, &str)]) -> Dictionary {
        of.iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    fn appeared(id: i32, interface: &str, props: &[(&str, &str)]) -> Vec<Pod> {
        vec![
            Pod::Int(id),
            Pod::Int(0),
            Pod::text(interface),
            Pod::Int(3),
            Pod::Struct(Pod::dictionary(props)),
        ]
    }

    fn asked(peer: &mut Connection) -> Vec<(u32, u8, Pod)> {
        peer.hear()
            .unwrap()
            .into_iter()
            .map(|heard| (heard.by, heard.what, heard.said))
            .collect()
    }

    #[test]
    fn what_has_to_do_with_sound_is_bound_and_told_of_and_the_rest_is_left_alone() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let mut peer = Connection::over(theirs);
        let mut server = Server::greeted(Connection::over(ours), Watching::Sound).unwrap();

        let greeting: Vec<(u32, u8)> = asked(&mut peer)
            .iter()
            .map(|(to, what, _)| (*to, *what))
            .collect();

        assert_eq!(greeting, [(0, 1), (1, 2), (0, 5), (0, 2)]);

        let speakers = [("media.class", "Audio/Sink"), ("node.name", "speakers")];
        let camera = [("media.class", "Video/Source")];

        for said in [
            appeared(40, "PipeWire:Interface:Node", &speakers),
            appeared(41, "PipeWire:Interface:Node", &camera),
            appeared(
                42,
                "PipeWire:Interface:Metadata",
                &[("metadata.name", "settings")],
            ),
        ] {
            peer.say(2, 0, said, &[]).unwrap();
        }

        peer.say(0, 1, vec![Pod::Int(0), Pod::Int(1)], &[]).unwrap();

        let came = server.hear().unwrap();

        assert_eq!(came.len(), 3);
        assert_eq!(
            came[0],
            Event::Came {
                id: 40,
                kind: Kind::Node,
                props: said(&speakers),
            }
        );

        let bound: Vec<(u32, u8)> = asked(&mut peer)
            .iter()
            .map(|(to, what, _)| (*to, *what))
            .collect();

        assert_eq!(bound, [(2, 1), (3, 1), (2, 1), (0, 2)]);

        let info = vec![
            Pod::Int(40),
            Pod::Int(1),
            Pod::Int(1),
            Pod::Long(31),
            Pod::Int(1),
            Pod::Int(1),
            Pod::Id(3),
            Pod::None,
            Pod::Struct(Pod::dictionary(&speakers)),
            Pod::Struct(vec![
                Pod::Int(2),
                Pod::Id(PROPS),
                Pod::Int(6),
                Pod::Id(4),
                Pod::Int(4),
            ]),
        ];
        let param = vec![
            Pod::Int(0),
            Pod::Id(PROPS),
            Pod::Int(0),
            Pod::Int(1),
            Pod::Bool(true),
        ];
        let property = vec![
            Pod::Int(0),
            Pod::text("clock.rate"),
            Pod::None,
            Pod::text("48000"),
        ];

        peer.say(3, 0, info, &[]).unwrap();
        peer.say(3, 1, param, &[]).unwrap();
        peer.say(4, 0, property, &[]).unwrap();
        peer.say(0, 1, vec![Pod::Int(0), Pod::Int(2)], &[]).unwrap();

        assert_eq!(
            server.hear().unwrap(),
            [
                Event::Node {
                    id: 40,
                    state: Some(State::Running),
                    props: Some(said(&speakers)),
                    unset: vec![4],
                },
                Event::Param {
                    id: 40,
                    of: PROPS,
                    at: 0,
                    param: Pod::Bool(true),
                },
                Event::Property {
                    metadata: Metadata::Settings,
                    subject: 0,
                    key: Some("clock.rate".to_owned()),
                    value: Some("48000".to_owned()),
                },
                Event::Ready,
            ]
        );

        server
            .set_property(Metadata::Settings, 0, "clock.force-rate", None, None)
            .unwrap();
        server.set_param(40, PROPS, Pod::Int(1)).unwrap();
        server.set_param(41, PROPS, Pod::Int(1)).unwrap();

        let set: Vec<(u32, u8)> = asked(&mut peer)
            .iter()
            .map(|(to, what, _)| (*to, *what))
            .collect();

        assert_eq!(set, [(4, 1), (3, 3)]);
    }

    #[test]
    fn wireplumber_settings_metadata_is_bound_read_and_written_with_its_type() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let mut peer = Connection::over(theirs);
        let mut server = Server::greeted(Connection::over(ours), Watching::Sound).unwrap();

        asked(&mut peer);

        peer.say(
            2,
            0,
            appeared(
                42,
                "PipeWire:Interface:Metadata",
                &[("metadata.name", "settings")],
            ),
            &[],
        )
        .unwrap();
        peer.say(
            2,
            0,
            appeared(
                43,
                "PipeWire:Interface:Metadata",
                &[("metadata.name", "sm-settings")],
            ),
            &[],
        )
        .unwrap();

        assert_eq!(server.hear().unwrap().len(), 2);

        let bound: Vec<(u32, u8)> = asked(&mut peer)
            .iter()
            .map(|(to, what, _)| (*to, *what))
            .collect();

        assert_eq!(bound, [(2, 1), (2, 1)]);

        peer.say(
            4,
            0,
            vec![
                Pod::Int(0),
                Pod::text("node.features.audio.mono"),
                Pod::text("Spa:String:JSON"),
                Pod::text("false"),
            ],
            &[],
        )
        .unwrap();

        assert_eq!(
            server.hear().unwrap(),
            [Event::Property {
                metadata: Metadata::SessionManager,
                subject: 0,
                key: Some("node.features.audio.mono".to_owned()),
                value: Some("false".to_owned()),
            }]
        );

        server
            .set_property(
                Metadata::SessionManager,
                0,
                "node.features.audio.mono",
                Some("Spa:String:JSON"),
                Some("true"),
            )
            .unwrap();

        let sent = asked(&mut peer);

        assert_eq!(sent.len(), 1);
        assert_eq!((sent[0].0, sent[0].1), (4, 1));
        assert_eq!(
            sent[0].2,
            Pod::Struct(vec![
                Pod::Int(0),
                Pod::text("node.features.audio.mono"),
                Pod::text("Spa:String:JSON"),
                Pod::text("true"),
            ])
        );
    }

    #[test]
    fn who_looks_for_cameras_binds_them_alone_and_asks_what_they_can_do() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let mut peer = Connection::over(theirs);
        let mut server = Server::watching_cameras(ours).unwrap();

        asked(&mut peer);

        let camera = [("media.class", "Video/Source")];
        let speakers = [("media.class", "Audio/Sink")];
        let settings = [("metadata.name", "settings")];

        for said in [
            appeared(40, "PipeWire:Interface:Node", &speakers),
            appeared(41, "PipeWire:Interface:Node", &camera),
            appeared(42, "PipeWire:Interface:Metadata", &settings),
        ] {
            peer.say(2, 0, said, &[]).unwrap();
        }

        let came = server.hear().unwrap();

        assert!(matches!(came.as_slice(), [Event::Came { id: 41, .. }]));

        let bound = asked(&mut peer);
        let methods: Vec<(u32, u8)> = bound.iter().map(|(to, what, _)| (*to, *what)).collect();
        let subscribed: Vec<u8> = [4, 3, PROP_INFO, PROPS, ENUM_FORMAT]
            .into_iter()
            .flat_map(u32::to_ne_bytes)
            .collect();

        assert_eq!(methods, [(2, 1), (3, 1)]);
        assert_eq!(bound[1].2, Pod::Struct(vec![Pod::Other(13, subscribed)]));
    }

    #[test]
    fn a_bluetooth_device_is_bound_and_told_of_and_no_other_device() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let mut peer = Connection::over(theirs);
        let mut server = Server::greeted(Connection::over(ours), Watching::Sound).unwrap();

        asked(&mut peer);

        let headset = [("device.api", "bluez5"), ("device.name", "bluez_card.0")];
        let card = [("device.api", "alsa"), ("media.class", "Audio/Device")];

        peer.say(
            2,
            0,
            appeared(70, "PipeWire:Interface:Device", &headset),
            &[],
        )
        .unwrap();
        peer.say(2, 0, appeared(71, "PipeWire:Interface:Device", &card), &[])
            .unwrap();

        assert_eq!(server.hear().unwrap().len(), 2);

        let bound = asked(&mut peer);
        let methods: Vec<(u32, u8)> = bound.iter().map(|(to, what, _)| (*to, *what)).collect();
        let subscribed: Vec<u8> = [4, 3, PROP_INFO, PROPS]
            .into_iter()
            .flat_map(u32::to_ne_bytes)
            .collect();

        assert_eq!(methods, [(2, 1), (3, 1)]);
        assert_eq!(
            bound[0].2,
            Pod::Struct(vec![
                Pod::Int(70),
                Pod::text("PipeWire:Interface:Device"),
                Pod::Int(3),
                Pod::Int(3)
            ])
        );
        assert_eq!(bound[1].2, Pod::Struct(vec![Pod::Other(13, subscribed)]));

        let info = vec![
            Pod::Int(70),
            Pod::Long(3),
            Pod::Struct(Pod::dictionary(&headset)),
            Pod::Struct(vec![
                Pod::Int(2),
                Pod::Id(PROP_INFO),
                Pod::Int(2),
                Pod::Id(PROPS),
                Pod::Int(4),
            ]),
        ];
        let param = vec![
            Pod::Int(0),
            Pod::Id(PROP_INFO),
            Pod::Int(0),
            Pod::Int(1),
            Pod::Bool(true),
        ];

        peer.say(3, 0, info, &[]).unwrap();
        peer.say(3, 1, param, &[]).unwrap();

        assert_eq!(
            server.hear().unwrap(),
            [
                Event::Device {
                    id: 70,
                    props: Some(said(&headset)),
                    unset: vec![PROPS],
                },
                Event::Param {
                    id: 70,
                    of: PROP_INFO,
                    at: 0,
                    param: Pod::Bool(true),
                },
            ]
        );

        server.set_param(70, PROPS, Pod::Int(1)).unwrap();
        server.set_param(71, PROPS, Pod::Int(1)).unwrap();

        let set: Vec<(u32, u8)> = asked(&mut peer)
            .iter()
            .map(|(to, what, _)| (*to, *what))
            .collect();

        assert_eq!(set, [(3, 3)]);
    }
}
