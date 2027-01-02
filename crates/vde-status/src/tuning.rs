use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Read, Write},
    os::unix::net::UnixStream,
    sync::mpsc::{Receiver, Sender, channel},
    thread,
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
};
use vde_config::{Codec, Depth, ProgramSound, Sound};
use vde_stream::{
    Dictionary, ENUM_FORMAT, Event, FORMAT, Field, How, Kind, Metadata, PROP_INFO, PROPS, Pod,
    Server, State,
};

use crate::patience::Patience;

const EVERYTHING: u32 = 0;
const USUAL_RATE: u32 = 48_000;
const NOT_CHOSEN: &str = "UNKNOWN";

const ALLOWED_RATES: &str = "clock.allowed-rates";
const CLOCK_RATE: &str = "clock.rate";
const FORCED_RATE: &str = "clock.force-rate";
const FORCED_BUFFER: &str = "clock.force-quantum";
const OFFERS: &str = "vde.offers";
const ASKED_CODEC: &str = "vde.codec";
const CODEC_BEFORE: &str = "vde.was.codec";
const MONO: &str = "node.features.audio.mono";
const MONO_BEFORE: &str = "vde.was.node.features.audio.mono";
const JSON: &str = "Spa:String:JSON";

const BLUETOOTH: &str = "bluez5";
const PROPS_OBJECT: u32 = 0x40002;
const CODEC_PROP: u32 = 0x10E;

const VENDOR: &str = "device.vendor.id";
const APPLE: [&str; 2] = ["bluetooth:004c", "usb:05ac"];
const FALLBACKS: [Codec; 2] = [Codec::Sbc, Codec::SbcXq];
const TRIES_AT_MOST: usize = 3;
const TRIES_WITHIN: Duration = Duration::from_secs(60);

#[derive(Clone, Copy)]
struct Knob {
    asked: &'static str,
    was: &'static str,
    keys: &'static [&'static str],
}

impl Knob {
    const RESAMPLING: Self = Self {
        asked: "vde.resampling",
        was: "vde.was.resampling",
        keys: &["resample.quality"],
    };
    const FORMAT: Self = Self {
        asked: "vde.format",
        was: "vde.was.format",
        keys: &["audio.format", "audio.rate"],
    };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shape {
    pub depth: Option<Depth>,
    pub rate: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Jack {
    pub name: String,
    pub title: String,
    pub is_input: bool,
    pub depths: Vec<Depth>,
    pub rates: Vec<u32>,
    pub now: Option<Shape>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wireless {
    pub name: String,
    pub title: String,
    pub codecs: Vec<Codec>,
    pub now: Option<Codec>,
    pub usual: Option<Codec>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sounding {
    pub id: u32,
    pub program: String,
    pub called: Vec<String>,
    pub now: Option<Shape>,
    pub played_at: Option<u32>,
    pub is_recording: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tuned {
    pub rate: u32,
    pub usual_rates: Vec<u32>,
    pub rates: Vec<u32>,
    pub jacks: Vec<Jack>,
    pub wireless: Vec<Wireless>,
    pub sounding: Vec<Sounding>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Asked {
    sound: Sound,
    is_mono: bool,
    are_apple_headphones_here: bool,
}

#[derive(Debug)]
pub struct Tuner {
    wishes: Sender<Asked>,
    wakes: UnixStream,
}

type Told = Box<dyn Fn(Option<Tuned>) -> bool + Send>;

#[derive(Debug, Default)]
struct Object {
    props: Dictionary,
    state: Option<State>,
    params: BTreeMap<u32, Vec<Pod>>,
}

#[derive(Debug, Default)]
struct Graph {
    is_ready: bool,
    nodes: BTreeMap<u32, Object>,
    devices: BTreeMap<u32, Object>,
    clients: BTreeMap<u32, Dictionary>,
    links: BTreeMap<u32, (u32, u32)>,
    metadata: BTreeMap<(Metadata, u32, String), String>,
    sm_settings: Option<u32>,
    running: BTreeMap<u32, Option<Instant>>,
    usual: BTreeMap<u32, Usual>,
}

#[derive(Debug, Default)]
struct Usual {
    offer: Vec<u32>,
    tried_at: Vec<Instant>,
    is_awaited: bool,
    is_let_be: bool,
}

#[derive(Debug, PartialEq)]
enum Deed {
    Property {
        metadata: Metadata,
        subject: u32,
        key: String,
        kind: Option<&'static str>,
        value: Option<String>,
    },
    Param {
        id: u32,
        of: u32,
        param: Pod,
    },
}

#[derive(Debug, PartialEq, Eq)]
enum Followed {
    NobodyAsks,
    NothingIsChosen,
}

struct Wishes {
    wanted: Option<Asked>,
    asked: Receiver<Asked>,
    woken: UnixStream,
}

impl Object {
    fn said(&self, key: &str) -> Option<&str> {
        self.props
            .get(key)
            .map(String::as_str)
            .filter(|value| !value.is_empty())
    }

    fn class(&self) -> &str {
        self.said("media.class").unwrap_or_default()
    }

    fn is_a_device(&self) -> bool {
        matches!(self.class(), "Audio/Sink" | "Audio/Source" | "Audio/Duplex")
    }

    fn is_of_a_driver(&self, driver: &str) -> bool {
        self.is_a_device()
            && self
                .said("factory.name")
                .is_some_and(|factory| factory.starts_with(driver))
    }

    fn plays(&self) -> bool {
        self.class() == "Stream/Output/Audio" && self.said("node.link-group").is_none()
    }

    fn records(&self) -> bool {
        self.class() == "Stream/Input/Audio"
            && self.said("node.link-group").is_none()
            && !self.only_meters()
    }

    fn only_meters(&self) -> bool {
        ["stream.monitor", "resample.peaks"]
            .into_iter()
            .any(|key| matches!(self.said(key), Some("true" | "1")))
    }

    fn is_of_a_program(&self) -> bool {
        self.plays() || self.records()
    }

    fn serial(&self) -> &str {
        self.said("object.serial").unwrap_or_default()
    }

    fn set(&self, key: &str) -> Option<String> {
        const PARAMS: u32 = 0x80001;

        self.params.get(&PROPS)?.iter().find_map(|props| {
            let Pod::Struct(pairs) = &props.field(PARAMS)?.pod else {
                return None;
            };

            pairs.as_chunks::<2>().0.iter().find_map(|pair| match pair {
                [Pod::Text(name), value] if name == key => match value {
                    Pod::Text(text) => Some(text.clone()),
                    Pod::Int(number) => Some(number.to_string()),
                    _ => None,
                },

                _ => None,
            })
        })
    }

    fn now(&self) -> Option<Shape> {
        const SAMPLES: u32 = 0x10001;
        const RATE: u32 = 0x10003;

        let format = self.params.get(&FORMAT)?.first()?;
        let Pod::Int(rate) = format.field(RATE)?.pod.values().first()? else {
            return None;
        };
        let depth = match format
            .field(SAMPLES)
            .and_then(|field| field.pod.values().first())
        {
            Some(Pod::Id(samples)) => depth_of(*samples),
            _ => None,
        };

        Some(Shape {
            depth,
            rate: u32::try_from(*rate).ok()?,
        })
    }

    fn offers(&self) -> (Vec<&'static str>, Vec<u32>) {
        const KIND: u32 = 2;
        const SAMPLES: u32 = 0x10001;
        const RATE: u32 = 0x10003;
        const RAW: u32 = 1;

        let mut samples = BTreeSet::new();
        let mut rates = BTreeSet::new();
        let raw = self
            .params
            .get(&ENUM_FORMAT)
            .into_iter()
            .flatten()
            .filter(|format| {
                format
                    .field(KIND)
                    .is_some_and(|field| field.pod.values().first() == Some(&Pod::Id(RAW)))
            });

        for format in raw {
            if let Some(field) = format.field(SAMPLES) {
                samples.extend(field.pod.values().iter().filter_map(|value| match value {
                    Pod::Id(id) => written_of(*id),
                    _ => None,
                }));
            }

            if let Some(field) = format.field(RATE) {
                rates.extend(
                    Sound::RATES
                        .into_iter()
                        .filter(|rate| holds(&field.pod, *rate)),
                );
            }
        }

        (samples.into_iter().collect(), rates.into_iter().collect())
    }

    fn codecs(&self) -> Option<Vec<u32>> {
        const OF_WHICH: u32 = 1;
        const TYPE: u32 = 3;

        let told = self.params.get(&PROP_INFO)?;
        let mut codecs = Vec::new();

        let of_the_codec = told.iter().filter(|info| {
            info.field(OF_WHICH)
                .is_some_and(|field| field.pod == Pod::Id(CODEC_PROP))
        });

        for info in of_the_codec {
            let values = info.field(TYPE).map(|field| field.pod.values());

            for value in values.into_iter().flatten() {
                if let Pod::Int(number) = value
                    && !codecs.contains(&number.cast_unsigned())
                {
                    codecs.push(number.cast_unsigned());
                }
            }
        }

        Some(codecs)
    }

    fn usual_codec(&self, offered: &[u32]) -> Option<u32> {
        let is_of_apple = self
            .said(VENDOR)
            .is_some_and(|vendor| APPLE.iter().any(|of| vendor.eq_ignore_ascii_case(of)));
        let aac = number_of_a_codec(Codec::Aac);

        (is_of_apple && offered.contains(&aac)).then_some(aac)
    }

    fn codec_now(&self) -> Option<u32> {
        self.params
            .get(&PROPS)?
            .iter()
            .find_map(|props| match props.field(CODEC_PROP)?.pod {
                Pod::Id(codec) => Some(codec),
                _ => None,
            })
    }
}

impl Graph {
    fn take(&mut self, event: Event) {
        match event {
            Event::Came {
                id,
                kind: Kind::Node,
                props,
            } => {
                self.nodes.entry(id).or_default().props.extend(props);
            }

            Event::Came {
                id,
                kind: Kind::Device,
                props,
            } => {
                if props.get("device.api").is_some_and(|api| api == BLUETOOTH) {
                    self.devices.entry(id).or_default().props.extend(props);
                }
            }

            Event::Came {
                id,
                kind: Kind::Link,
                props,
            } => {
                let end = |key: &str| props.get(key)?.parse().ok();

                if let Some(ends) = end("link.output.node").zip(end("link.input.node")) {
                    self.links.insert(id, ends);
                }
            }

            Event::Came {
                id,
                kind: Kind::Client,
                props,
            } => {
                self.clients.insert(id, props);
            }

            Event::Client { id, props } => self.clients.entry(id).or_default().extend(props),

            Event::Gone { id } => {
                self.nodes.remove(&id);
                self.devices.remove(&id);
                self.usual.remove(&id);
                self.clients.remove(&id);
                self.links.remove(&id);
                self.metadata.retain(|(_, subject, _), _| *subject != id);

                if self.sm_settings == Some(id) {
                    self.sm_settings = None;
                    self.metadata
                        .retain(|(metadata, _, _), _| *metadata != Metadata::SessionManager);
                }
            }

            Event::Node {
                id,
                state,
                props,
                unset,
            } => {
                let node = self.nodes.entry(id).or_default();

                node.state = state.or(node.state);
                node.props.extend(props.into_iter().flatten());

                for of in unset {
                    node.params.remove(&of);
                }
            }

            Event::Device { id, props, unset } => {
                if let Some(device) = self.devices.get_mut(&id) {
                    device.props.extend(props.into_iter().flatten());

                    for of in unset {
                        device.params.remove(&of);
                    }
                }
            }

            Event::Param { id, of, at, param } => {
                if let Some(usual) = self.usual.get_mut(&id).filter(|_| of == PROPS) {
                    usual.is_awaited = false;
                }

                let object = match self.devices.get_mut(&id) {
                    Some(device) => device,
                    None => self.nodes.entry(id).or_default(),
                };
                let params = object.params.entry(of).or_default();

                if at == 0 {
                    params.clear();
                }

                params.push(param);
            }

            Event::Property {
                metadata,
                subject,
                key: Some(key),
                value,
            } => self.keep(metadata, subject, key, value),

            Event::Property {
                metadata,
                subject,
                key: None,
                ..
            } => self
                .metadata
                .retain(|(kept_in, kept, _), _| *kept_in != metadata || *kept != subject),

            Event::Ready => self.is_ready = true,

            Event::Refused { why } => eprintln!("vde: PipeWire refuses to tune sound: {why}"),

            Event::Came {
                id,
                kind: Kind::Metadata,
                props,
            } => {
                if props
                    .get("metadata.name")
                    .is_some_and(|name| name == "sm-settings")
                {
                    self.sm_settings = Some(id);
                }
            }
        }
    }

    fn keep(&mut self, metadata: Metadata, subject: u32, key: String, value: Option<String>) {
        match value {
            Some(value) => {
                self.metadata.insert((metadata, subject, key), value);
            }

            None => {
                self.metadata.remove(&(metadata, subject, key));
            }
        }
    }

    fn kept(&self, subject: u32, key: &str) -> Option<&str> {
        self.kept_in(Metadata::Settings, subject, key)
    }

    fn kept_in(&self, metadata: Metadata, subject: u32, key: &str) -> Option<&str> {
        self.metadata
            .get(&(metadata, subject, key.to_owned()))
            .map(String::as_str)
    }

    fn kept_for(&self, id: u32, node: &Object, key: &str) -> Option<&str> {
        let (serial, value) = self.kept(id, key)?.split_once(' ')?;

        (serial == node.serial()).then_some(value)
    }

    fn called(&self, node: &Object) -> Vec<String> {
        let client = node
            .said("client.id")
            .and_then(|id| self.clients.get(&id.parse().ok()?));
        let mut called = Vec::new();

        for key in [
            "application.id",
            "pipewire.access.portal.app_id",
            "application.process.binary",
            "application.name",
            "application.icon-name",
            "application.icon_name",
            "node.name",
        ] {
            let said = [
                node.said(key),
                client.and_then(|client| client.get(key).map(String::as_str)),
            ];

            for name in said.into_iter().flatten() {
                if !name.is_empty() && called.iter().all(|known| known != name) {
                    called.push(name.to_owned());
                }
            }
        }

        called
    }

    fn apart<'a>(&self, node: &Object, wanted: &'a Sound) -> Option<&'a ProgramSound> {
        if wanted.programs.is_empty() || !node.is_of_a_program() {
            return None;
        }

        let called = self.called(node);

        wanted
            .programs
            .iter()
            .find(|(id, program)| is_called(id, program, &called))
            .map(|(_, program)| program)
    }

    fn mark_who_runs(&mut self, now: Instant) -> Option<Duration> {
        const QUIET_FOR: Duration = Duration::from_secs(3);

        for (&id, node) in &self.nodes {
            if node.is_of_a_program() && node.state == Some(State::Running) {
                self.running.insert(id, None);
            } else if let Some(quiet @ None) = self.running.get_mut(&id) {
                *quiet = Some(now + QUIET_FOR);
            }
        }

        self.running.retain(|id, quiet| {
            self.nodes.contains_key(id) && quiet.is_none_or(|until| until > now)
        });
        self.running
            .values()
            .flatten()
            .map(|until| until.duration_since(now))
            .min()
    }

    fn deeds(&self, wanted: &Sound, is_mono: bool) -> Vec<Deed> {
        let mut deeds = Vec::new();

        let running: Vec<&ProgramSound> = self
            .running
            .keys()
            .filter_map(|id| self.apart(self.nodes.get(id)?, wanted))
            .collect();
        let rates = (!wanted.rates.is_empty()).then(|| listed(&wanted.rates));
        let rate = wanted
            .rates
            .iter()
            .find(|rate| **rate == USUAL_RATE)
            .or_else(|| wanted.rates.first());
        let forced_rate = running.iter().filter_map(|program| program.rate).max();
        let buffer = running
            .iter()
            .filter_map(|program| program.buffer)
            .min()
            .or(wanted.buffer);

        self.hold(ALLOWED_RATES, rates, &mut deeds);
        self.hold(CLOCK_RATE, rate.map(u32::to_string), &mut deeds);
        self.hold(
            FORCED_RATE,
            forced_rate.map(|rate| rate.to_string()),
            &mut deeds,
        );
        self.hold(
            FORCED_BUFFER,
            buffer.map(|buffer| buffer.to_string()),
            &mut deeds,
        );
        self.hold_mono(is_mono, &mut deeds);

        for (&id, node) in &self.nodes {
            let quality = self
                .apart(node, wanted)
                .and_then(|program| program.resampling)
                .or(wanted.resampling)
                .map(|resampling| quality_of(resampling).to_string());

            self.turn(id, node, Knob::RESAMPLING, quality, &mut deeds);

            if node.is_of_a_driver("api.alsa.") {
                self.shape(id, node, wanted, &mut deeds);
            }
        }

        for (&id, device) in &self.devices {
            self.choose_a_codec(id, device, wanted, &mut deeds);
        }

        deeds
    }

    fn choose_a_codec(&self, id: u32, device: &Object, wanted: &Sound, deeds: &mut Vec<Deed>) {
        let Some(offered) = device.codecs() else {
            return;
        };
        let chosen = device
            .said("device.name")
            .and_then(|name| wanted.devices.get(name)?.codec)
            .map(number_of_a_codec);
        let asked = self.kept_for(id, device, ASKED_CODEC);
        let was = self.kept_for(id, device, CODEC_BEFORE);

        let property = |key: &str, value: Option<String>| Deed::Property {
            metadata: Metadata::Settings,
            subject: id,
            key: key.to_owned(),
            kind: None,
            value: value.map(|value| format!("{} {value}", device.serial())),
        };
        let param = |codec: u32| Deed::Param {
            id,
            of: PROPS,
            param: codec_props(codec),
        };

        if chosen.is_none() && device.usual_codec(&offered).is_some() {
            if asked.is_some() {
                deeds.push(property(ASKED_CODEC, None));
            }

            return;
        }

        let Some(chosen) = chosen else {
            if asked.is_some() {
                deeds.push(property(ASKED_CODEC, None));
            }

            let was = was
                .and_then(|was| was.parse().ok())
                .filter(|was| offered.contains(was));

            if let Some(was) = was {
                deeds.push(param(was));
                deeds.push(property(CODEC_BEFORE, None));
            }

            return;
        };

        if !offered.contains(&chosen) {
            if asked.is_some() {
                deeds.push(property(ASKED_CODEC, None));
            }

            return;
        }

        let mut offer = offered.clone();

        offer.sort_unstable();

        let request = format!("{chosen} {}", comma_separated(&offer));

        if asked == Some(request.as_str()) {
            return;
        }

        let Some(now) = device.codec_now().filter(|now| offered.contains(now)) else {
            return;
        };

        if now != chosen {
            if was.is_none() {
                deeds.push(property(CODEC_BEFORE, Some(now.to_string())));
            }

            deeds.push(param(chosen));
        }

        deeds.push(property(ASKED_CODEC, Some(request)));
    }

    fn keep_the_usual_codecs(&mut self, wanted: &Sound, now: Instant) -> Vec<Deed> {
        let devices: Vec<u32> = self.devices.keys().copied().collect();

        devices
            .into_iter()
            .flat_map(|id| self.keep_the_usual_codec(id, wanted, now))
            .collect()
    }

    fn keep_the_usual_codec(&mut self, id: u32, wanted: &Sound, now: Instant) -> Vec<Deed> {
        let Some(device) = self.devices.get(&id) else {
            return Vec::new();
        };
        let Some(mut offer) = device.codecs() else {
            return Vec::new();
        };

        offer.sort_unstable();

        let is_chosen = device.said("device.name").is_some_and(|name| {
            wanted
                .devices
                .get(name)
                .is_some_and(|of| of.codec.is_some())
        });
        let is_noted = self.kept_for(id, device, CODEC_BEFORE).is_some();
        let serial = device.serial().to_owned();
        let usual = self.usual.entry(id).or_default();

        if usual.offer != offer || is_chosen {
            *usual = Usual {
                offer,
                ..Usual::default()
            };
        }

        let Some(preferred) = device.usual_codec(&usual.offer).filter(|_| !is_chosen) else {
            return Vec::new();
        };
        let fallen_to = device.codec_now().filter(|now| {
            FALLBACKS
                .into_iter()
                .any(|codec| number_of_a_codec(codec) == *now)
        });
        let Some(fallen_to) = fallen_to else {
            usual.is_awaited = false;
            return Vec::new();
        };

        if usual.is_awaited || usual.is_let_be {
            return Vec::new();
        }

        usual
            .tried_at
            .retain(|tried| now.duration_since(*tried) < TRIES_WITHIN);

        if usual.tried_at.len() == TRIES_AT_MOST {
            usual.is_let_be = true;
            return Vec::new();
        }

        usual.tried_at.push(now);
        usual.is_awaited = true;

        let noted = (!is_noted).then(|| Deed::Property {
            metadata: Metadata::Settings,
            subject: id,
            key: CODEC_BEFORE.to_owned(),
            kind: None,
            value: Some(format!("{serial} {fallen_to}")),
        });
        let set = Deed::Param {
            id,
            of: PROPS,
            param: codec_props(preferred),
        };

        noted.into_iter().chain([set]).collect()
    }

    fn wireless(&self) -> Vec<Wireless> {
        let mut wireless: Vec<Wireless> = self
            .devices
            .values()
            .filter_map(|device| {
                let name = device.said("device.name")?;
                let offered = device.codecs()?;
                let usual = device.usual_codec(&offered).and_then(codec_of);
                let codecs: Vec<Codec> = offered.into_iter().filter_map(codec_of).collect();

                (!codecs.is_empty()).then(|| Wireless {
                    name: name.to_owned(),
                    title: device
                        .said("device.description")
                        .or_else(|| device.said("device.alias"))
                        .unwrap_or(name)
                        .to_owned(),
                    codecs,
                    now: device.codec_now().and_then(codec_of),
                    usual,
                })
            })
            .collect();

        wireless.sort_by(|one, other| one.title.cmp(&other.title));
        wireless
    }

    fn hold_mono(&self, is_mono: bool, deeds: &mut Vec<Deed>) {
        if self.sm_settings.is_none() {
            return;
        }

        let was = self.kept(EVERYTHING, MONO_BEFORE);
        let now = self.kept_in(Metadata::SessionManager, EVERYTHING, MONO);
        let remember = |value: Option<&str>| Deed::Property {
            metadata: Metadata::Settings,
            subject: EVERYTHING,
            key: MONO_BEFORE.to_owned(),
            kind: None,
            value: value.map(str::to_owned),
        };
        let set = |value: Option<&str>| Deed::Property {
            metadata: Metadata::SessionManager,
            subject: EVERYTHING,
            key: MONO.to_owned(),
            kind: value.map(|_| JSON),
            value: value.map(str::to_owned),
        };

        if is_mono {
            if now != Some("true") {
                if was.is_none() {
                    deeds.push(remember(Some(now.unwrap_or_default())));
                }

                deeds.push(set(Some("true")));
            }
        } else if let Some(before) = was {
            deeds.push(set((!before.is_empty()).then_some(before)));
            deeds.push(remember(None));
        }
    }

    fn hold(&self, key: &str, wanted: Option<String>, deeds: &mut Vec<Deed>) {
        let was_key = format!("vde.was.{key}");
        let was = self.kept(EVERYTHING, &was_key);
        let property = |key: &str, value: Option<&str>| Deed::Property {
            metadata: Metadata::Settings,
            subject: EVERYTHING,
            key: key.to_owned(),
            kind: None,
            value: value.map(str::to_owned),
        };

        match wanted {
            Some(wanted) => {
                let Some(now) = self.kept(EVERYTHING, key) else {
                    return;
                };

                if now != wanted {
                    if was.is_none() {
                        deeds.push(property(&was_key, Some(now)));
                    }

                    deeds.push(property(key, Some(&wanted)));
                }
            }

            None => {
                if let Some(was) = was {
                    deeds.push(property(key, Some(was)));
                    deeds.push(property(&was_key, None));
                }
            }
        }
    }

    fn turn(
        &self,
        id: u32,
        node: &Object,
        knob: Knob,
        wanted: Option<String>,
        deeds: &mut Vec<Deed>,
    ) {
        let was = self.kept_for(id, node, knob.was);
        let property = |key: &str, value: Option<&str>| Deed::Property {
            metadata: Metadata::Settings,
            subject: id,
            key: key.to_owned(),
            kind: None,
            value: value.map(|value| format!("{} {value}", node.serial())),
        };
        let param = |value: &str| Deed::Param {
            id,
            of: PROPS,
            param: props_of(knob.keys, value),
        };

        match wanted {
            Some(wanted) => {
                if self.kept_for(id, node, knob.asked) == Some(wanted.as_str()) {
                    return;
                }

                let now: Option<Vec<String>> = knob.keys.iter().map(|key| node.set(key)).collect();
                let Some(now) = now else {
                    return;
                };

                if was.is_none() {
                    deeds.push(property(knob.was, Some(&now.join(" "))));
                }

                deeds.push(param(&wanted));
                deeds.push(property(knob.asked, Some(&wanted)));
            }

            None => {
                if let Some(was) = was {
                    deeds.push(param(was));
                    deeds.push(property(knob.was, None));
                    deeds.push(property(knob.asked, None));
                }
            }
        }
    }

    fn offers(&self, id: u32, node: &Object) -> (Vec<String>, Vec<u32>) {
        let noted = self
            .kept_for(id, node, OFFERS)
            .and_then(|noted| noted.split_once('/'));
        let Some((samples, rates)) = noted else {
            let (samples, rates) = node.offers();

            return (samples.into_iter().map(str::to_owned).collect(), rates);
        };

        (
            samples.split_terminator(',').map(str::to_owned).collect(),
            rates
                .split_terminator(',')
                .filter_map(|rate| rate.parse().ok())
                .collect(),
        )
    }

    fn shape(&self, id: u32, node: &Object, wanted: &Sound, deeds: &mut Vec<Deed>) {
        let chosen = node
            .said("node.name")
            .and_then(|name| wanted.devices.get(name))
            .copied()
            .unwrap_or_default();
        let (samples, rates) = self.offers(id, node);

        let format = chosen.bits.and_then(|bits| {
            samples_of(bits)
                .iter()
                .find(|written| samples.iter().any(|offered| offered == *written))
        });
        let rate = chosen.rate.filter(|rate| rates.contains(rate));

        let shape = (format.is_some() || rate.is_some()).then(|| {
            format!(
                "{} {}",
                format.copied().unwrap_or(NOT_CHOSEN),
                rate.unwrap_or(0)
            )
        });

        if shape.is_some() && self.kept_for(id, node, OFFERS).is_none() {
            deeds.push(Deed::Property {
                metadata: Metadata::Settings,
                subject: id,
                key: OFFERS.to_owned(),
                kind: None,
                value: Some(format!(
                    "{} {}/{}",
                    node.serial(),
                    samples.join(","),
                    comma_separated(&rates)
                )),
            });
        }

        self.turn(id, node, Knob::FORMAT, shape, deeds);
    }

    fn did(&mut self, deed: Deed) {
        if let Deed::Property {
            metadata,
            subject,
            key,
            value,
            ..
        } = deed
        {
            self.keep(metadata, subject, key, value);
        }
    }

    fn rate(&self) -> u32 {
        let number = |key: &str| {
            self.kept(EVERYTHING, key)
                .and_then(|rate| rate.parse::<u32>().ok())
                .filter(|rate| *rate > 0)
        };
        let running = || {
            self.nodes
                .values()
                .filter(|node| node.is_a_device() && node.state == Some(State::Running))
                .filter(|node| node.set("audio.rate").is_none_or(|rate| rate == "0"))
                .find_map(Object::now)
                .map(|shape| shape.rate)
        };

        number(FORCED_RATE)
            .or_else(running)
            .or_else(|| number(CLOCK_RATE))
            .unwrap_or(USUAL_RATE)
    }

    fn rate_across(&self, id: u32, node: &Object) -> Option<u32> {
        self.links
            .values()
            .filter_map(|&(from, into)| {
                let (near, far) = if node.records() {
                    (into, from)
                } else {
                    (from, into)
                };

                (near == id).then_some(far)
            })
            .find_map(|far| self.nodes.get(&far)?.now())
            .map(|shape| shape.rate)
    }

    fn tuned(&self) -> Tuned {
        let usual = self
            .kept(EVERYTHING, &format!("vde.was.{ALLOWED_RATES}"))
            .or_else(|| self.kept(EVERYTHING, ALLOWED_RATES))
            .unwrap_or_default();
        let mut rates = BTreeSet::new();
        let mut jacks = Vec::new();

        for (&id, node) in &self.nodes {
            if !node.is_of_a_driver("api.") {
                continue;
            }

            let (samples, offered) = self.offers(id, node);

            rates.extend(offered.iter().copied());

            if !node.is_of_a_driver("api.alsa.") {
                continue;
            }

            let depths = [
                Depth::Sixteen,
                Depth::TwentyFour,
                Depth::ThirtyTwo,
                Depth::Float,
            ]
            .into_iter()
            .filter(|depth| {
                samples_of(*depth)
                    .iter()
                    .any(|written| samples.iter().any(|offered| offered == written))
            })
            .collect();
            let name = node.said("node.name").unwrap_or_default();

            jacks.push(Jack {
                name: name.to_owned(),
                title: node.said("node.description").unwrap_or(name).to_owned(),
                is_input: node.class() == "Audio/Source",
                depths,
                rates: offered,
                now: node.now(),
            });
        }

        jacks.sort_by(|one, other| (one.is_input, &one.title).cmp(&(other.is_input, &other.title)));

        let sounding = self
            .nodes
            .iter()
            .filter(|(_, node)| node.is_of_a_program())
            .map(|(&id, node)| Sounding {
                id,
                program: node
                    .said("application.name")
                    .or_else(|| node.said("node.name"))
                    .unwrap_or_default()
                    .to_owned(),
                called: self.called(node),
                now: node.now(),
                played_at: self.rate_across(id, node),
                is_recording: node.records(),
            })
            .collect();

        Tuned {
            rate: self.rate(),
            usual_rates: usual
                .split(|letter: char| !letter.is_ascii_digit())
                .filter_map(|rate| rate.parse().ok())
                .collect(),
            rates: rates.into_iter().collect(),
            jacks,
            wireless: self.wireless(),
            sounding,
        }
    }
}

impl Tuner {
    pub fn keeping(sound: Sound, is_mono: bool) -> std::io::Result<Self> {
        let asked = Asked {
            sound,
            is_mono,
            are_apple_headphones_here: false,
        };

        Self::begun(Some(asked), None)
    }

    pub fn watching(
        told: impl Fn(Option<Tuned>) -> bool + Send + 'static,
    ) -> std::io::Result<Self> {
        Self::begun(None, Some(Box::new(told)))
    }

    pub fn wants(&self, sound: Sound, is_mono: bool, are_apple_headphones_here: bool) {
        let asked = Asked {
            sound,
            is_mono,
            are_apple_headphones_here,
        };

        if self.wishes.send(asked).is_ok() {
            let _ = (&self.wakes).write(&[0]);
        }
    }

    fn begun(wanted: Option<Asked>, told: Option<Told>) -> std::io::Result<Self> {
        let (wishes, asked) = channel();
        let (wakes, woken) = UnixStream::pair()?;

        wakes.set_nonblocking(true)?;

        let wished = Wishes {
            wanted,
            asked,
            woken,
        };

        thread::spawn(move || keep_up(wished, told.as_ref()));
        Ok(Self { wishes, wakes })
    }
}

impl Wishes {
    fn heed(&mut self) -> bool {
        const AT_ONCE: usize = 64;

        let is_still_asked = self
            .woken
            .read(&mut [0; AT_ONCE])
            .is_ok_and(|read| read > 0);

        if let Some(wanted) = self.asked.try_iter().last() {
            self.wanted = Some(wanted);
        }

        is_still_asked
    }

    fn wants_nothing(&self) -> bool {
        self.wanted.as_ref().is_some_and(|wanted| {
            wanted.sound == Sound::default() && !wanted.is_mono && !wanted.are_apple_headphones_here
        })
    }

    fn rest(&mut self) -> bool {
        while self.wants_nothing() {
            if !self.heed() {
                return false;
            }
        }

        true
    }

    fn pass(&mut self, time: Duration) -> bool {
        let time = timespec(time);
        let mut waited = [PollFd::new(&self.woken, PollFlags::IN)];

        match poll(&mut waited, Some(&time)) {
            Ok(0) | Err(Errno::INTR) => true,
            Ok(_) => self.heed(),
            Err(_) => false,
        }
    }
}

pub fn is_called(id: &str, program: &ProgramSound, called: &[String]) -> bool {
    let end = id.rsplit('.').next().unwrap_or(id);

    [id, end]
        .into_iter()
        .chain(program.heard_as.iter().map(String::as_str))
        .any(|name| {
            called
                .iter()
                .any(|called| called.eq_ignore_ascii_case(name))
        })
}

fn keep_up(mut wishes: Wishes, told: Option<&Told>) {
    const LONGEST_WAIT: Duration = Duration::from_secs(4);

    let mut patience = Patience::up_to(LONGEST_WAIT);

    loop {
        match Server::reached() {
            Ok(mut server) => {
                patience = Patience::up_to(LONGEST_WAIT);

                match follow(&mut server, &mut wishes, told) {
                    Ok(Followed::NobodyAsks) => return,

                    Ok(Followed::NothingIsChosen) => {
                        drop(server);

                        if !wishes.rest() {
                            return;
                        }

                        continue;
                    }

                    Err(error) => eprintln!("vde: sound is not tuned for a moment: {error}"),
                }
            }

            Err(vde_stream::Error::NotReached { .. }) => {}
            Err(error) => eprintln!("vde: PipeWire is not reached to tune sound: {error}"),
        }

        if told.is_some_and(|told| !told(None)) || !wishes.pass(patience.waits()) {
            return;
        }
    }
}

fn follow(
    server: &mut Server,
    wishes: &mut Wishes,
    told: Option<&Told>,
) -> vde_stream::Result<Followed> {
    const UNTIL_ALL_IS_TAKEN_BACK: Duration = Duration::from_secs(2);

    let mut graph = Graph::default();
    let mut last = None;

    loop {
        for event in server.hear()? {
            graph.take(event);
        }

        let quiet_in = graph.mark_who_runs(Instant::now());

        if graph.is_ready {
            let deeds = wishes.wanted.as_ref().map_or_else(Vec::new, |wanted| {
                let mut deeds = graph.deeds(&wanted.sound, wanted.is_mono);

                deeds.extend(graph.keep_the_usual_codecs(&wanted.sound, Instant::now()));
                deeds
            });

            for deed in deeds {
                match &deed {
                    Deed::Property {
                        metadata,
                        subject,
                        key,
                        kind,
                        value,
                    } => server.set_property(*metadata, *subject, key, *kind, value.as_deref())?,

                    Deed::Param { id, of, param } => {
                        server.set_param(*id, *of, param.clone())?;
                    }
                }

                graph.did(deed);
            }

            if let Some(told) = told {
                let tuned = graph.tuned();

                if last.as_ref() != Some(&tuned) {
                    last = Some(tuned.clone());

                    if !told(Some(tuned)) {
                        return Ok(Followed::NobodyAsks);
                    }
                }
            }
        }

        let may_rest = graph.is_ready && wishes.wants_nothing();
        let mut waited = [
            PollFd::new(server, PollFlags::IN),
            PollFd::new(&wishes.woken, PollFlags::IN),
        ];

        let wakes_in = if may_rest {
            Some(UNTIL_ALL_IS_TAKEN_BACK)
        } else {
            quiet_in
        };

        match poll(&mut waited, wakes_in.map(timespec).as_ref()) {
            Ok(0) if may_rest => return Ok(Followed::NothingIsChosen),
            Ok(_) | Err(Errno::INTR) => {}

            Err(errno) => {
                return Err(vde_stream::Error::Lost {
                    source: errno.into(),
                });
            }
        }

        let is_asked = !waited[1].revents().is_empty();

        if is_asked && !wishes.heed() {
            return Ok(Followed::NobodyAsks);
        }
    }
}

const fn timespec(time: Duration) -> Timespec {
    Timespec {
        tv_sec: time.as_secs().cast_signed(),
        tv_nsec: time.subsec_nanos() as _,
    }
}

const fn quality_of(resampling: vde_config::Resampling) -> u32 {
    match resampling {
        vde_config::Resampling::Light => 1,
        vde_config::Resampling::Fine => 10,
        vde_config::Resampling::Best => 14,
    }
}

const fn samples_of(depth: Depth) -> &'static [&'static str] {
    match depth {
        Depth::Sixteen => &["S16LE"],
        Depth::TwentyFour => &["S24_32LE", "S24LE"],
        Depth::ThirtyTwo => &["S32LE"],
        Depth::Float => &["F32LE"],
    }
}

const fn written_of(samples: u32) -> Option<&'static str> {
    match samples {
        0x103 => Some("S16LE"),
        0x107 => Some("S24_32LE"),
        0x10B => Some("S32LE"),
        0x10F => Some("S24LE"),
        0x11B => Some("F32LE"),
        _ => None,
    }
}

const fn depth_of(samples: u32) -> Option<Depth> {
    match samples {
        0x103..=0x106 | 0x202 => Some(Depth::Sixteen),
        0x107..=0x10A | 0x10F..=0x112 | 0x203 | 0x205 => Some(Depth::TwentyFour),
        0x10B..=0x10E | 0x204 => Some(Depth::ThirtyTwo),
        0x11B | 0x11C | 0x206 => Some(Depth::Float),
        _ => None,
    }
}

const fn number_of_a_codec(codec: Codec) -> u32 {
    match codec {
        Codec::Sbc => 0x001,
        Codec::SbcXq => 0x002,
        Codec::Mpeg => 0x003,
        Codec::Aac => 0x004,
        Codec::AacEld => 0x005,
        Codec::Aptx => 0x006,
        Codec::AptxHd => 0x007,
        Codec::Ldac => 0x008,
        Codec::AptxLl => 0x009,
        Codec::AptxLlDuplex => 0x00A,
        Codec::Faststream => 0x00B,
        Codec::FaststreamDuplex => 0x00C,
        Codec::Lc3plusHr => 0x00D,
        Codec::Opus05 => 0x00E,
        Codec::Opus0551 => 0x00F,
        Codec::Opus0571 => 0x010,
        Codec::Opus05Duplex => 0x011,
        Codec::Opus05Pro => 0x012,
        Codec::OpusG => 0x013,
        Codec::Cvsd => 0x100,
        Codec::Msbc => 0x101,
        Codec::Lc3Swb => 0x102,
        Codec::Lc3A127 => 0x103,
        Codec::Lc3 => 0x200,
        Codec::G722 => 0x300,
    }
}

fn codec_of(number: u32) -> Option<Codec> {
    Codec::ALL
        .into_iter()
        .find(|codec| number_of_a_codec(*codec) == number)
}

fn codec_props(codec: u32) -> Pod {
    Pod::Object {
        kind: PROPS_OBJECT,
        id: PROPS,
        fields: vec![Field::new(CODEC_PROP, Pod::Id(codec))],
    }
}

fn comma_separated(numbers: &[u32]) -> String {
    let numbers: Vec<String> = numbers.iter().map(u32::to_string).collect();

    numbers.join(",")
}

fn holds(rates: &Pod, rate: u32) -> bool {
    let is = |pod: &Pod| matches!(pod, Pod::Int(one) if one.cast_unsigned() == rate);

    match rates {
        Pod::Choice(How::Range | How::Step, values) => match values.as_slice() {
            [_, Pod::Int(least), Pod::Int(most), ..] => {
                (least.cast_unsigned()..=most.cast_unsigned()).contains(&rate)
            }

            _ => false,
        },

        rates => rates.values().iter().any(is),
    }
}

fn listed(rates: &[u32]) -> String {
    let rates: Vec<String> = rates.iter().map(u32::to_string).collect();

    format!("[ {} ]", rates.join(", "))
}

fn props_of(keys: &[&str], value: &str) -> Pod {
    const PARAMS: u32 = 0x80001;

    let pairs = keys
        .iter()
        .zip(value.split(' '))
        .flat_map(|(key, value)| {
            let value = value.parse().map_or_else(|_| Pod::text(value), Pod::Int);

            [Pod::text(key), value]
        })
        .collect();

    Pod::Object {
        kind: PROPS_OBJECT,
        id: PROPS,
        fields: vec![Field::new(PARAMS, Pod::Struct(pairs))],
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use vde_config::{Codec, Depth, DeviceSound, ProgramSound, Resampling, Sound};
    use vde_stream::{
        Dictionary, ENUM_FORMAT, Event, FORMAT, Field, How, Kind, Metadata, PROP_INFO, PROPS, Pod,
        State,
    };

    use super::{
        Deed, Graph, JSON, MONO, MONO_BEFORE, Shape, Wireless, codec_props, is_called, props_of,
    };

    fn said(of: &[(&str, &str)]) -> Dictionary {
        of.iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    fn property(subject: u32, key: &str, value: &str) -> Event {
        Event::Property {
            metadata: Metadata::Settings,
            subject,
            key: Some(key.to_owned()),
            value: Some(value.to_owned()),
        }
    }

    fn node(id: u32, props: &[(&str, &str)]) -> Event {
        Event::Came {
            id,
            kind: Kind::Node,
            props: said(props),
        }
    }

    fn state(id: u32, state: State) -> Event {
        Event::Node {
            id,
            state: Some(state),
            props: None,
            unset: Vec::new(),
        }
    }

    fn param(id: u32, of: u32, param: Pod) -> Event {
        Event::Param {
            id,
            of,
            at: 0,
            param,
        }
    }

    fn format_of(samples: Pod, rate: Pod) -> Pod {
        Pod::Object {
            kind: 0x40003,
            id: ENUM_FORMAT,
            fields: vec![
                Field::new(2, Pod::Id(1)),
                Field::new(0x10001, samples),
                Field::new(0x10003, rate),
            ],
        }
    }

    fn server() -> Graph {
        let mut graph = Graph::default();
        let samples = [0x103, 0x103, 0x10B, 0x206].map(Pod::Id).to_vec();
        let rates = [48_000, 44_100, 96_000].map(Pod::Int).to_vec();

        for event in [
            property(0, "clock.rate", "48000"),
            property(0, "clock.allowed-rates", "[ 48000 ]"),
            property(0, "clock.force-rate", "0"),
            property(0, "clock.force-quantum", "0"),
            node(
                30,
                &[
                    ("media.class", "Audio/Sink"),
                    ("factory.name", "api.alsa.pcm.sink"),
                    ("node.name", "speakers"),
                    ("node.description", "Speakers"),
                    ("object.serial", "40"),
                ],
            ),
            param(30, PROPS, props_of(&["resample.quality"], "4")),
            param(
                30,
                ENUM_FORMAT,
                format_of(
                    Pod::Choice(How::Any, samples),
                    Pod::Choice(How::Range, rates),
                ),
            ),
            node(
                50,
                &[
                    ("media.class", "Stream/Output/Audio"),
                    ("node.name", "Player"),
                    ("application.process.binary", "player-bin"),
                    ("application.name", "Player"),
                    ("object.serial", "60"),
                ],
            ),
            param(50, PROPS, props_of(&["resample.quality"], "4")),
            Event::Ready,
        ] {
            graph.take(event);
        }

        let format = Pod::Object {
            kind: 0x40003,
            id: FORMAT,
            fields: vec![
                Field::new(0x10001, Pod::Id(0x103)),
                Field::new(0x10003, Pod::Int(44_100)),
            ],
        };

        graph.take(param(50, FORMAT, format));
        graph
    }

    fn player() -> Sound {
        let program = ProgramSound {
            heard_as: vec!["player-bin".to_owned()],
            rate: Some(96_000),
            resampling: Some(Resampling::Best),
            buffer: Some(128),
        };

        Sound {
            programs: [("org.example.Music".to_owned(), program)].into(),
            ..Sound::default()
        }
    }

    fn told(graph: &mut Graph, wanted: &Sound) -> Vec<(u32, String, Option<String>)> {
        let deeds = graph.deeds(wanted, false);

        deeds
            .into_iter()
            .filter_map(|deed| match deed {
                Deed::Property {
                    metadata,
                    subject,
                    key,
                    value,
                    ..
                } => {
                    graph.keep(metadata, subject, key.clone(), value.clone());
                    Some((subject, key, value))
                }

                Deed::Param { .. } => None,
            })
            .collect()
    }

    fn set(subject: u32, key: &str, value: &str) -> (u32, String, Option<String>) {
        (subject, key.to_owned(), Some(value.to_owned()))
    }

    fn forgotten(subject: u32, key: &str) -> (u32, String, Option<String>) {
        (subject, key.to_owned(), None)
    }

    #[test]
    fn nothing_is_touched_while_all_is_as_usual() {
        assert_eq!(server().deeds(&Sound::default(), false), []);
    }

    #[test]
    fn chosen_rates_and_buffer_are_set_once_and_what_was_before_comes_back() {
        let mut graph = server();
        let wanted = Sound {
            rates: vec![44_100, 96_000],
            buffer: Some(256),
            ..Sound::default()
        };

        assert_eq!(
            told(&mut graph, &wanted),
            [
                set(0, "vde.was.clock.allowed-rates", "[ 48000 ]"),
                set(0, "clock.allowed-rates", "[ 44100, 96000 ]"),
                set(0, "vde.was.clock.rate", "48000"),
                set(0, "clock.rate", "44100"),
                set(0, "vde.was.clock.force-quantum", "0"),
                set(0, "clock.force-quantum", "256"),
            ]
        );
        assert_eq!(told(&mut graph, &wanted), []);
        assert_eq!(graph.tuned().usual_rates, [48_000]);

        assert_eq!(
            told(&mut graph, &Sound::default()),
            [
                set(0, "clock.allowed-rates", "[ 48000 ]"),
                forgotten(0, "vde.was.clock.allowed-rates"),
                set(0, "clock.rate", "48000"),
                forgotten(0, "vde.was.clock.rate"),
                set(0, "clock.force-quantum", "0"),
                forgotten(0, "vde.was.clock.force-quantum"),
            ]
        );
    }

    #[test]
    fn a_program_has_its_rate_and_buffer_while_it_plays_and_a_moment_after() {
        let mut graph = server();
        let mut wanted = player();

        wanted.buffer = Some(1024);
        wanted
            .programs
            .get_mut("org.example.Music")
            .unwrap()
            .resampling = None;

        let start = Instant::now();
        let forced = |graph: &mut Graph, wanted: &Sound| {
            told(graph, wanted);

            (
                graph.kept(0, "clock.force-rate").unwrap().to_owned(),
                graph.kept(0, "clock.force-quantum").unwrap().to_owned(),
            )
        };
        let both = |rate: &str, buffer: &str| (rate.to_owned(), buffer.to_owned());

        assert_eq!(graph.mark_who_runs(start), None);
        assert_eq!(forced(&mut graph, &wanted), both("0", "1024"));

        graph.take(state(50, State::Running));

        assert_eq!(graph.mark_who_runs(start), None);
        assert_eq!(forced(&mut graph, &wanted), both("96000", "128"));

        graph.take(state(50, State::Suspended));

        let quiet_for = graph.mark_who_runs(start).unwrap();

        assert_eq!(forced(&mut graph, &wanted), both("96000", "128"));
        assert_eq!(graph.mark_who_runs(start + quiet_for), None);
        assert_eq!(forced(&mut graph, &wanted), both("0", "1024"));
    }

    #[test]
    fn a_program_resamples_its_own_way_and_a_new_node_under_an_old_number_is_set_anew() {
        let mut graph = server();
        let mut wanted = player();

        wanted.resampling = Some(Resampling::Fine);

        let asked = |deeds: Vec<Deed>| -> Vec<(u32, Pod)> {
            deeds
                .into_iter()
                .filter_map(|deed| match deed {
                    Deed::Param { id, of, param } => {
                        assert_eq!(of, PROPS);
                        Some((id, param))
                    }

                    Deed::Property { .. } => None,
                })
                .collect()
        };
        let quality = |quality: &str| props_of(&["resample.quality"], quality);

        assert_eq!(
            asked(graph.deeds(&wanted, false)),
            [(30, quality("10")), (50, quality("14"))]
        );

        told(&mut graph, &wanted);

        assert_eq!(asked(graph.deeds(&wanted, false)), []);
        assert_eq!(
            asked(graph.deeds(&Sound::default(), false)),
            [(30, quality("4")), (50, quality("4"))]
        );

        graph.take(Event::Node {
            id: 30,
            state: None,
            props: Some(said(&[("object.serial", "41")])),
            unset: Vec::new(),
        });

        assert_eq!(asked(graph.deeds(&wanted, false)), [(30, quality("10"))]);
    }

    #[test]
    fn a_device_is_given_only_a_form_it_offers_and_it_is_remembered_what_it_offered() {
        let mut graph = server();
        let chosen = |bits, rate| Sound {
            devices: [(
                "speakers".to_owned(),
                DeviceSound {
                    bits,
                    rate,
                    codec: None,
                    pause_when_taken_out: None,
                },
            )]
            .into(),
            ..Sound::default()
        };

        assert_eq!(
            graph.deeds(&chosen(Some(Depth::TwentyFour), Some(192_000)), false),
            []
        );

        let wanted = chosen(Some(Depth::ThirtyTwo), Some(96_000));
        let form = |value: &str| Deed::Param {
            id: 30,
            of: PROPS,
            param: props_of(&["audio.format", "audio.rate"], value),
        };

        graph.take(Event::Param {
            id: 30,
            of: PROPS,
            at: 1,
            param: props_of(&["audio.format", "audio.rate"], "UNKNOWN 0"),
        });

        let deeds = graph.deeds(&wanted, false);

        assert!(deeds.contains(&form("S32LE 96000")), "{deeds:?}");

        told(&mut graph, &wanted);
        graph.take(param(
            30,
            ENUM_FORMAT,
            format_of(Pod::Id(0x10B), Pod::Int(96_000)),
        ));

        let jack = &graph.tuned().jacks[0];

        assert_eq!(
            (jack.depths.clone(), jack.rates.clone()),
            (
                vec![Depth::Sixteen, Depth::ThirtyTwo],
                vec![44_100, 48_000, 88_200, 96_000]
            )
        );
        assert!(
            graph
                .deeds(&Sound::default(), false)
                .contains(&form("UNKNOWN 0"))
        );
    }

    #[test]
    fn what_plays_is_told_with_the_rate_it_is_played_at() {
        let mut graph = server();

        graph.take(Event::Came {
            id: 70,
            kind: Kind::Link,
            props: said(&[("link.output.node", "50"), ("link.input.node", "30")]),
        });
        graph.take(param(
            30,
            FORMAT,
            format_of(Pod::Id(0x10B), Pod::Int(48_000)),
        ));

        let tuned = graph.tuned();
        let sounding = &tuned.sounding[0];

        assert_eq!(sounding.program, "Player");
        assert_eq!(
            sounding.now,
            Some(Shape {
                depth: Some(Depth::Sixteen),
                rate: 44_100
            })
        );
        assert_eq!(sounding.played_at, Some(48_000));
        assert_eq!(tuned.rates, [44_100, 48_000, 88_200, 96_000]);
        assert_eq!(tuned.jacks[0].title, "Speakers");
        assert!(is_called(
            "org.example.Music",
            &player().programs["org.example.Music"],
            &sounding.called
        ));
    }

    #[test]
    fn a_program_is_known_by_its_entry_and_by_what_it_is_heard_as() {
        let program = ProgramSound {
            heard_as: vec!["spotify".to_owned()],
            ..ProgramSound::default()
        };
        let called = |name: &str| [name.to_owned()];

        for name in ["com.spotify.Client", "client", "Spotify"] {
            assert!(
                is_called("com.spotify.Client", &program, &called(name)),
                "{name}"
            );
        }

        assert!(!is_called("com.spotify.Client", &program, &called("mpv")));
        assert!(!is_called("com.spotify.Client", &program, &[]));
    }

    fn recorder(graph: &mut Graph, props: &[(&str, &str)]) {
        graph.take(Event::Gone { id: 50 });
        graph.take(node(
            50,
            &[
                &[
                    ("media.class", "Stream/Input/Audio"),
                    ("application.process.binary", "player-bin"),
                    ("application.name", "Player"),
                    ("object.serial", "60"),
                ],
                props,
            ]
            .concat(),
        ));
        graph.take(param(50, PROPS, props_of(&["resample.quality"], "4")));
        graph.take(state(50, State::Running));
    }

    #[test]
    fn a_program_that_only_records_is_set_apart_and_let_go_once_no_longer_wished() {
        let mut graph = server();
        let wanted = player();
        let start = Instant::now();
        let quality = |quality: &str| Deed::Param {
            id: 50,
            of: PROPS,
            param: props_of(&["resample.quality"], quality),
        };
        let held = |graph: &Graph| {
            ["clock.force-rate", "clock.force-quantum"]
                .map(|key| graph.kept(0, key).unwrap().to_owned())
        };

        recorder(&mut graph, &[]);
        graph.mark_who_runs(start);

        assert!(graph.deeds(&wanted, false).contains(&quality("14")));

        told(&mut graph, &wanted);

        assert_eq!(held(&graph), ["96000", "128"]);
        assert!(
            graph
                .deeds(&Sound::default(), false)
                .contains(&quality("4"))
        );

        told(&mut graph, &Sound::default());

        assert_eq!(held(&graph), ["0", "0"]);
    }

    #[test]
    fn a_level_meter_is_left_alone() {
        for key in ["stream.monitor", "resample.peaks"] {
            let mut graph = server();

            recorder(&mut graph, &[(key, "true")]);

            assert_eq!(graph.mark_who_runs(Instant::now()), None);
            assert!(graph.running.is_empty(), "{key}");
            assert_eq!(graph.deeds(&player(), false), [], "{key}");
            assert_eq!(graph.tuned().sounding, [], "{key}");
        }
    }

    #[test]
    fn what_records_is_told_with_the_rate_it_is_resampled_from() {
        let mut graph = server();

        recorder(&mut graph, &[]);
        graph.take(Event::Came {
            id: 70,
            kind: Kind::Link,
            props: said(&[("link.output.node", "30"), ("link.input.node", "50")]),
        });
        graph.take(param(
            30,
            FORMAT,
            format_of(Pod::Id(0x10B), Pod::Int(48_000)),
        ));

        let sounding = &graph.tuned().sounding[0];

        assert!(sounding.is_recording);
        assert_eq!(sounding.played_at, Some(48_000));
    }

    #[test]
    fn a_program_that_is_gone_is_no_longer_waited_for() {
        let mut graph = server();
        let start = Instant::now();

        graph.take(state(50, State::Running));
        graph.mark_who_runs(start);
        graph.take(Event::Gone { id: 50 });

        assert_eq!(graph.mark_who_runs(start + Duration::from_secs(1)), None);
        assert!(graph.running.is_empty());
    }

    fn codec_offered(codecs: &[i32]) -> Pod {
        let values: Vec<Pod> = codecs
            .first()
            .into_iter()
            .chain(codecs)
            .map(|codec| Pod::Int(*codec))
            .collect();
        let how = if codecs.is_empty() {
            How::One
        } else {
            How::Any
        };

        Pod::Object {
            kind: 0x40001,
            id: PROP_INFO,
            fields: vec![
                Field::new(1, Pod::Id(0x10E)),
                Field::new(3, Pod::Choice(how, values)),
            ],
        }
    }

    fn offering(graph: &mut Graph, codecs: &[i32], now: u32) {
        graph.take(param(80, PROP_INFO, codec_offered(codecs)));
        graph.take(Event::Param {
            id: 80,
            of: PROP_INFO,
            at: 1,
            param: Pod::Object {
                kind: 0x40001,
                id: PROP_INFO,
                fields: vec![Field::new(1, Pod::Id(0x10F))],
            },
        });
        graph.take(param(80, PROPS, codec_props(now)));
    }

    fn headset() -> Graph {
        let mut graph = server();

        graph.take(Event::Came {
            id: 80,
            kind: Kind::Device,
            props: said(&[
                ("device.api", "bluez5"),
                ("device.name", "bluez_card.00"),
                ("device.description", "Headphones"),
                ("object.serial", "90"),
            ]),
        });
        offering(&mut graph, &[1, 4, 8], 4);
        graph
    }

    fn with_codec(codec: Codec) -> Sound {
        let device = DeviceSound {
            codec: Some(codec),
            ..DeviceSound::default()
        };

        Sound {
            devices: [("bluez_card.00".to_owned(), device)].into(),
            ..Sound::default()
        }
    }

    fn switched(graph: &mut Graph, wanted: &Sound) -> Vec<u32> {
        let deeds = graph.deeds(wanted, false);

        codecs_set(graph, deeds)
    }

    fn codecs_set(graph: &mut Graph, deeds: Vec<Deed>) -> Vec<u32> {
        let mut codecs = Vec::new();

        for deed in deeds {
            match deed {
                Deed::Property {
                    metadata,
                    subject,
                    key,
                    value,
                    ..
                } => graph.keep(metadata, subject, key, value),

                Deed::Param { id, of, param } => {
                    let Some(&Pod::Id(codec)) = param.field(0x10E).map(|field| &field.pod) else {
                        continue;
                    };

                    assert_eq!((id, of), (80, PROPS));
                    assert_eq!(param, codec_props(codec));

                    codecs.push(codec);
                }
            }
        }

        codecs
    }

    #[test]
    fn a_bluetooth_device_is_told_with_the_codecs_it_offers_and_no_other_device() {
        let mut graph = headset();

        graph.take(Event::Came {
            id: 81,
            kind: Kind::Device,
            props: said(&[("device.api", "alsa"), ("device.name", "alsa_card.0")]),
        });

        assert_eq!(
            graph.tuned().wireless,
            [Wireless {
                name: "bluez_card.00".to_owned(),
                title: "Headphones".to_owned(),
                codecs: vec![Codec::Sbc, Codec::Aac, Codec::Ldac],
                now: Some(Codec::Aac),
                usual: None,
            }]
        );

        offering(&mut graph, &[], 0);

        assert_eq!(graph.tuned().wireless, []);

        graph.take(Event::Gone { id: 80 });

        assert!(graph.devices.is_empty());
    }

    #[test]
    fn a_chosen_codec_is_set_once_even_when_refused_and_what_was_before_comes_back() {
        let mut graph = headset();
        let wanted = with_codec(Codec::Ldac);

        assert_eq!(switched(&mut graph, &wanted), [8]);
        assert_eq!(switched(&mut graph, &wanted), []);

        offering(&mut graph, &[1, 4, 8], 1);

        assert_eq!(switched(&mut graph, &wanted), []);
        assert_eq!(switched(&mut graph, &with_codec(Codec::Sbc)), []);
        assert_eq!(switched(&mut graph, &wanted), [8]);
        assert_eq!(switched(&mut graph, &Sound::default()), [4]);
        assert_eq!(switched(&mut graph, &Sound::default()), []);
        assert!(graph.metadata.keys().all(|(_, subject, _)| *subject != 80));
    }

    const SBC: u32 = 1;
    const SBC_XQ: u32 = 2;
    const AAC: u32 = 4;

    fn of_apple() -> Graph {
        let mut graph = headset();

        graph.take(Event::Device {
            id: 80,
            props: Some(said(&[("device.vendor.id", "bluetooth:004c")])),
            unset: Vec::new(),
        });
        offering(&mut graph, &[1, 2, 4], 2);
        graph
    }

    fn kept_up(graph: &mut Graph, wanted: &Sound, now: Instant) -> Vec<u32> {
        let mut deeds = graph.deeds(wanted, false);

        deeds.extend(graph.keep_the_usual_codecs(wanted, now));
        codecs_set(graph, deeds)
    }

    #[test]
    fn apple_headphones_are_given_aac_where_no_codec_was_chosen() {
        let mut graph = of_apple();
        let start = Instant::now();

        assert_eq!(graph.tuned().wireless[0].usual, Some(Codec::Aac));
        assert_eq!(kept_up(&mut graph, &Sound::default(), start), [AAC]);
        assert_eq!(kept_up(&mut graph, &Sound::default(), start), []);
        assert_eq!(graph.kept(80, "vde.was.codec"), Some("90 2"));

        offering(&mut graph, &[1, 2, 4], AAC);

        assert_eq!(kept_up(&mut graph, &Sound::default(), start), []);
    }

    #[test]
    fn headphones_that_fall_back_are_given_aac_again() {
        let mut graph = of_apple();
        let start = Instant::now();
        let later = start + Duration::from_secs(600);

        assert_eq!(kept_up(&mut graph, &Sound::default(), start), [AAC]);

        offering(&mut graph, &[1, 2, 4], AAC);
        kept_up(&mut graph, &Sound::default(), start);
        offering(&mut graph, &[1, 2, 4], SBC_XQ);

        assert_eq!(kept_up(&mut graph, &Sound::default(), later), [AAC]);

        offering(&mut graph, &[1, 2, 4], AAC);
        kept_up(&mut graph, &Sound::default(), later);
        offering(&mut graph, &[1, 2, 4], SBC);

        assert_eq!(kept_up(&mut graph, &Sound::default(), later), [AAC]);
    }

    #[test]
    fn a_call_and_a_card_that_is_off_are_left_alone_and_aac_is_set_after_them() {
        let mut graph = of_apple();
        let start = Instant::now();

        kept_up(&mut graph, &Sound::default(), start);
        offering(&mut graph, &[1, 2, 4], AAC);
        kept_up(&mut graph, &Sound::default(), start);

        for (offer, now) in [(&[0x101, 0x102][..], 0x102), (&[][..], 0)] {
            offering(&mut graph, offer, now);

            assert_eq!(kept_up(&mut graph, &Sound::default(), start), []);
        }

        offering(&mut graph, &[1, 2, 4], SBC_XQ);

        assert_eq!(kept_up(&mut graph, &Sound::default(), start), [AAC]);
    }

    #[test]
    fn headphones_that_refuse_three_times_within_a_minute_are_let_be() {
        let mut graph = of_apple();
        let start = Instant::now();
        let soon = |seconds| start + Duration::from_secs(seconds);

        for seconds in 0..3 {
            assert_eq!(
                kept_up(&mut graph, &Sound::default(), soon(seconds)),
                [AAC],
                "{seconds}"
            );

            offering(&mut graph, &[1, 2, 4], SBC_XQ);
        }

        assert_eq!(kept_up(&mut graph, &Sound::default(), soon(3)), []);

        offering(&mut graph, &[1, 2, 4], SBC_XQ);

        assert_eq!(kept_up(&mut graph, &Sound::default(), soon(3600)), []);

        offering(&mut graph, &[1, 2, 4, 8], SBC_XQ);

        assert_eq!(kept_up(&mut graph, &Sound::default(), soon(3601)), [AAC]);
    }

    #[test]
    fn headphones_that_connect_anew_are_tried_anew() {
        let mut graph = of_apple();
        let start = Instant::now();

        for _ in 0..4 {
            kept_up(&mut graph, &Sound::default(), start);
            offering(&mut graph, &[1, 2, 4], SBC_XQ);
        }

        graph.take(Event::Gone { id: 80 });

        assert!(graph.usual.is_empty());
    }

    #[test]
    fn a_codec_the_person_chose_is_never_overridden() {
        let mut graph = of_apple();
        let start = Instant::now();
        let chosen = with_codec(Codec::Sbc);

        assert_eq!(kept_up(&mut graph, &chosen, start), [SBC]);

        offering(&mut graph, &[1, 2, 4], SBC);

        assert_eq!(kept_up(&mut graph, &chosen, start), []);

        offering(&mut graph, &[1, 2, 4], SBC_XQ);

        assert_eq!(kept_up(&mut graph, &chosen, start), []);
        assert_eq!(kept_up(&mut graph, &Sound::default(), start), [AAC]);
    }

    #[test]
    fn headphones_of_others_keep_the_codec_they_have() {
        let mut graph = headset();
        let start = Instant::now();

        offering(&mut graph, &[1, 2, 4], SBC_XQ);

        assert_eq!(kept_up(&mut graph, &Sound::default(), start), []);
    }

    #[test]
    fn a_codec_that_is_not_offered_is_never_set() {
        let mut graph = headset();

        assert_eq!(switched(&mut graph, &with_codec(Codec::Aptx)), []);
        assert!(graph.kept(80, "vde.codec").is_none());
        assert!(graph.kept(80, "vde.was.codec").is_none());
    }

    #[test]
    fn a_codec_is_set_again_once_when_what_is_offered_changes() {
        let mut graph = headset();
        let wanted = with_codec(Codec::Ldac);

        assert_eq!(switched(&mut graph, &wanted), [8]);

        offering(&mut graph, &[0x100, 0x101], 0x101);

        assert_eq!(switched(&mut graph, &wanted), []);
        assert_eq!(switched(&mut graph, &wanted), []);
        assert_eq!(switched(&mut graph, &Sound::default()), []);

        offering(&mut graph, &[1, 4, 8], 1);

        assert_eq!(switched(&mut graph, &wanted), [8]);
        assert_eq!(switched(&mut graph, &wanted), []);
        assert_eq!(switched(&mut graph, &Sound::default()), [4]);
    }

    #[test]
    fn what_was_before_waits_until_it_is_offered_again() {
        let mut graph = headset();

        assert_eq!(switched(&mut graph, &with_codec(Codec::Ldac)), [8]);

        offering(&mut graph, &[0x101], 0x101);

        assert_eq!(switched(&mut graph, &Sound::default()), []);

        offering(&mut graph, &[1, 4, 8], 8);

        assert_eq!(switched(&mut graph, &Sound::default()), [4]);
    }

    #[test]
    fn mono_is_asked_for_held_when_changed_elsewhere_and_put_back_once_off() {
        let mut graph = server();

        graph.take(Event::Came {
            id: 43,
            kind: Kind::Metadata,
            props: said(&[("metadata.name", "sm-settings")]),
        });
        graph.take(Event::Property {
            metadata: Metadata::SessionManager,
            subject: 0,
            key: Some(MONO.to_owned()),
            value: Some("false".to_owned()),
        });

        assert_eq!(graph.deeds(&Sound::default(), false), []);

        let turned_on = graph.deeds(&Sound::default(), true);

        assert_eq!(
            turned_on,
            [
                Deed::Property {
                    metadata: Metadata::Settings,
                    subject: 0,
                    key: MONO_BEFORE.to_owned(),
                    kind: None,
                    value: Some("false".to_owned()),
                },
                Deed::Property {
                    metadata: Metadata::SessionManager,
                    subject: 0,
                    key: MONO.to_owned(),
                    kind: Some(JSON),
                    value: Some("true".to_owned()),
                },
            ]
        );

        for deed in turned_on {
            graph.did(deed);
        }

        assert_eq!(graph.deeds(&Sound::default(), true), []);

        graph.take(Event::Property {
            metadata: Metadata::SessionManager,
            subject: 0,
            key: Some(MONO.to_owned()),
            value: Some("false".to_owned()),
        });

        let held = graph.deeds(&Sound::default(), true);

        assert_eq!(
            held,
            [Deed::Property {
                metadata: Metadata::SessionManager,
                subject: 0,
                key: MONO.to_owned(),
                kind: Some(JSON),
                value: Some("true".to_owned()),
            }]
        );

        for deed in held {
            graph.did(deed);
        }

        let put_back = graph.deeds(&Sound::default(), false);

        assert_eq!(
            put_back,
            [
                Deed::Property {
                    metadata: Metadata::SessionManager,
                    subject: 0,
                    key: MONO.to_owned(),
                    kind: Some(JSON),
                    value: Some("false".to_owned()),
                },
                Deed::Property {
                    metadata: Metadata::Settings,
                    subject: 0,
                    key: MONO_BEFORE.to_owned(),
                    kind: None,
                    value: None,
                },
            ]
        );

        for deed in put_back {
            graph.did(deed);
        }

        assert_eq!(graph.deeds(&Sound::default(), false), []);
    }

    #[test]
    fn mono_that_was_unset_is_cleared_when_off_and_missing_metadata_does_nothing() {
        let without_wireplumber = server();

        assert_eq!(without_wireplumber.deeds(&Sound::default(), true), []);
        assert_eq!(without_wireplumber.deeds(&Sound::default(), false), []);

        let mut graph = server();

        graph.take(Event::Came {
            id: 43,
            kind: Kind::Metadata,
            props: said(&[("metadata.name", "sm-settings")]),
        });

        let turned_on = graph.deeds(&Sound::default(), true);

        for deed in turned_on {
            graph.did(deed);
        }

        let put_back = graph.deeds(&Sound::default(), false);

        assert_eq!(
            put_back,
            [
                Deed::Property {
                    metadata: Metadata::SessionManager,
                    subject: 0,
                    key: MONO.to_owned(),
                    kind: None,
                    value: None,
                },
                Deed::Property {
                    metadata: Metadata::Settings,
                    subject: 0,
                    key: MONO_BEFORE.to_owned(),
                    kind: None,
                    value: None,
                },
            ]
        );
    }
}
