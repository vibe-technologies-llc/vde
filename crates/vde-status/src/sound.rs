use std::{
    ffi::{CStr, CString},
    fs,
    io::BufReader,
    net::Shutdown,
    os::unix::net::UnixStream,
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    thread,
    time::{Duration, Instant},
};

use pulseaudio::protocol::{
    AuthParams, AuthReply, CardInfo, ChannelMap, ChannelPosition, ChannelVolume, Command,
    CommandReply, MAX_VERSION, MoveStreamParams, Prop, Props, ProtocolError, PulseError,
    ServerInfo, SetCardProfileParams, SetClientNameReply, SetDeviceMuteParams,
    SetDeviceVolumeParams, SetPortParams, SetStreamMuteParams, SetStreamVolumeParams, SinkInfo,
    SinkInputInfo, SourceInfo, SourceOutputInfo, SubscriptionMask, Volume,
    port_info::{PortAvailable, PortInfo},
    read_ack_message, read_command_message, read_reply_message, write_command_message,
};

use crate::{listening::LEVEL_METER, patience::Patience};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    Output(u32),
    Input(u32),
    Player(u32),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Way {
    pub id: String,
    pub name: String,
    pub is_taken: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Card {
    pub index: u32,
    pub id: String,
    pub name: String,
    pub ways: Vec<Way>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub index: u32,
    pub id: String,
    pub name: String,
    pub form: String,
    pub card: Option<u32>,
    pub wireless_at: Option<String>,
    pub share: f32,
    pub is_muted: bool,
    pub is_chosen: bool,
    pub ways: Vec<Way>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Player {
    pub index: u32,
    pub program: String,
    pub about: String,
    pub icon: Option<String>,
    pub output: u32,
    pub share: f32,
    pub is_muted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Behind {
    App(String),
    Process(u32),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listener {
    pub program: String,
    pub behind: Option<Behind>,
    pub icon: Option<String>,
    pub input: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sound {
    pub outputs: Vec<Device>,
    pub inputs: Vec<Device>,
    pub players: Vec<Player>,
    pub listeners: Vec<Listener>,
    pub cards: Vec<Card>,
}

#[derive(Clone, Debug, PartialEq)]
enum Asked {
    Put(Of, f32),
    Raise(f32),
    Balance(i8),
    MuteOrNot(Of),
    MuteOrNotTheOutput,
    Choose(Of),
    Move { player: u32, output: u32 },
    Lead(Of, String),
    Set(u32, String),
    Changed(u32),
    Lost(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Left,
    Right,
    Middle,
}

#[derive(Debug, Default)]
struct Known {
    sinks: Vec<SinkInfo>,
    sources: Vec<SourceInfo>,
    players: Vec<SinkInputInfo>,
    recordings: Vec<SourceOutputInfo>,
    cards: Vec<CardInfo>,
    sink: Option<CString>,
    source: Option<CString>,
}

#[derive(Clone, Debug)]
pub struct Mixer {
    asks: Sender<Asked>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no sound server is running")]
    NoServer,
    #[error("the sound server could not be reached")]
    NotReached(#[from] std::io::Error),
    #[error("the sound server was not understood")]
    NotUnderstood(#[from] ProtocolError),
    #[error("the sound server would not play it: {why:?}")]
    NotPlayed { why: PulseError },
    #[error("a sound of {channels} channels cannot be played")]
    Channels { channels: u8 },
}

#[derive(Debug)]
pub(crate) struct Line {
    pub(crate) stream: BufReader<UnixStream>,
    pub(crate) version: u16,
    pub(crate) said: u32,
}

struct Server {
    asks: Line,
    hears: UnixStream,
}

impl Mixer {
    pub fn watched(told: impl Fn(Option<Sound>) -> bool + Send + 'static) -> Self {
        let (asks, asked) = channel();
        let mixer = Self { asks: asks.clone() };

        thread::spawn(move || keep_up(&asks, &asked, told));
        mixer
    }

    pub fn put(&self, of: Of, share: f32) {
        let _ = self.asks.send(Asked::Put(of, share));
    }

    pub fn choose(&self, of: Of) {
        let _ = self.asks.send(Asked::Choose(of));
    }

    pub fn move_the_player(&self, player: u32, output: u32) {
        let _ = self.asks.send(Asked::Move { player, output });
    }

    pub fn lead(&self, of: Of, way: String) {
        let _ = self.asks.send(Asked::Lead(of, way));
    }

    pub fn set_the_card(&self, card: u32, way: String) {
        let _ = self.asks.send(Asked::Set(card, way));
    }

    pub fn raise(&self, by: f32) {
        let _ = self.asks.send(Asked::Raise(by));
    }

    pub fn balance(&self, balance: i8) {
        let _ = self.asks.send(Asked::Balance(balance));
    }

    pub fn mute_or_not(&self, of: Of) {
        let _ = self.asks.send(Asked::MuteOrNot(of));
    }

    pub fn mute_or_not_the_output(&self) {
        let _ = self.asks.send(Asked::MuteOrNotTheOutput);
    }
}

impl Line {
    pub(crate) fn reached() -> Result<Self, Error> {
        const LENGTH_OF_A_COOKIE: usize = 256;

        let path = pulseaudio::socket_path_from_env().ok_or(Error::NoServer)?;
        let cookie = pulseaudio::cookie_path_from_env()
            .and_then(|path| fs::read(path).ok())
            .filter(|cookie| cookie.len() == LENGTH_OF_A_COOKIE)
            .unwrap_or_else(|| vec![0; LENGTH_OF_A_COOKIE]);

        Self::greeted(UnixStream::connect(path)?, cookie)
    }

    pub(crate) fn greeted(stream: UnixStream, cookie: Vec<u8>) -> Result<Self, Error> {
        const PATIENCE: Duration = Duration::from_secs(5);

        stream.set_read_timeout(Some(PATIENCE))?;
        stream.set_write_timeout(Some(PATIENCE))?;

        let mut line = Self {
            stream: BufReader::new(stream),
            version: MAX_VERSION,
            said: 0,
        };

        let greeting = line.asked::<AuthReply>(&Command::Auth(AuthParams {
            version: MAX_VERSION,
            supports_shm: false,
            supports_memfd: false,
            cookie,
        }))?;
        let mut called = Props::new();

        line.version = MAX_VERSION.min(greeting.version);
        called.set(Prop::ApplicationName, c"VDE");
        line.asked::<SetClientNameReply>(&Command::SetClientName(called))?;
        Ok(line)
    }

    pub(crate) fn say(&mut self, command: &Command) -> Result<(), ProtocolError> {
        self.said = self.said.wrapping_add(1);
        write_command_message(self.stream.get_mut(), self.said, command, self.version)
    }

    pub(crate) fn asked<R: CommandReply>(&mut self, command: &Command) -> Result<R, ProtocolError> {
        self.say(command)?;
        read_reply_message(&mut self.stream, self.version).map(|(_, reply)| reply)
    }

    fn told(&mut self, command: &Command) -> Result<(), ProtocolError> {
        self.say(command)?;
        read_ack_message(&mut self.stream).map(|_| ())
    }

    fn known(&mut self) -> Result<Known, ProtocolError> {
        let server: ServerInfo = self.asked(&Command::GetServerInfo)?;

        Ok(Known {
            sinks: self.asked(&Command::GetSinkInfoList)?,
            sources: self.asked(&Command::GetSourceInfoList)?,
            players: self.asked(&Command::GetSinkInputInfoList)?,
            recordings: self.asked(&Command::GetSourceOutputInfoList)?,
            cards: self.asked(&Command::GetCardInfoList)?,
            sink: server.default_sink_name,
            source: server.default_source_name,
        })
    }

    fn do_what_is(&mut self, asked: Asked, balance: &mut i8) -> Result<(), ProtocolError> {
        let known = self.known()?;
        let output = known.output().map(|sink| Of::Output(sink.index));

        match asked {
            Asked::Put(of, share) => self.put(&known, of, share, *balance),
            Asked::MuteOrNot(of) => self.mute(&known, of, |is_muted| !is_muted),
            Asked::Choose(of) => self.choose(&known, of),
            Asked::Move { player, output } => self.move_to(player, output),
            Asked::Lead(of, way) => self.lead(of, &way),
            Asked::Set(card, way) => self.set(card, &way),

            Asked::Balance(wanted) => {
                let wanted = wanted.clamp(-100, 100);
                let was = *balance;

                *balance = wanted;

                if wanted != 0 || was != 0 {
                    self.hold_balance(&known, wanted)?;
                }

                Ok(())
            }

            Asked::Raise(by) => {
                let loudest = known.output().map_or(0.0, |sink| share_of(&sink.cvolume));

                output.map_or(Ok(()), |of| {
                    self.put(&known, of, (loudest + by).min(loudest.max(1.0)), *balance)
                })
            }

            Asked::MuteOrNotTheOutput => {
                output.map_or(Ok(()), |of| self.mute(&known, of, |is_muted| !is_muted))
            }

            Asked::Changed(_) | Asked::Lost(_) => Ok(()),
        }
    }

    fn hold_balance(&mut self, known: &Known, balance: i8) -> Result<(), ProtocolError> {
        let Some(sink) = known.output() else {
            return Ok(());
        };
        let Some(wanted) = balanced_sink(sink, balance) else {
            return Ok(());
        };

        heeded(self.told(&Command::SetSinkVolume(SetDeviceVolumeParams {
            device_index: Some(sink.index),
            device_name: None,
            volume: wanted,
        })))
    }

    fn put(&mut self, known: &Known, of: Of, share: f32, balance: i8) -> Result<(), ProtocolError> {
        let Some((volume, is_muted)) = known.volume_of(of) else {
            return Ok(());
        };
        let louder = match known.output() {
            Some(sink) if balance != 0 && Of::Output(sink.index) == of => {
                as_loud_as_balanced(sink, share, balance)
            }

            _ => as_loud_as(volume, share),
        };
        let command = match of {
            Of::Output(index) => Command::SetSinkVolume(SetDeviceVolumeParams {
                device_index: Some(index),
                device_name: None,
                volume: louder,
            }),
            Of::Input(index) => Command::SetSourceVolume(SetDeviceVolumeParams {
                device_index: Some(index),
                device_name: None,
                volume: louder,
            }),
            Of::Player(index) => Command::SetSinkInputVolume(SetStreamVolumeParams {
                index,
                volume: louder,
            }),
        };

        heeded(self.told(&command))?;

        if is_muted && share > share_of(volume) {
            self.mute(known, of, |_| false)?;
        }

        Ok(())
    }

    fn mute(
        &mut self,
        known: &Known,
        of: Of,
        turned: impl FnOnce(bool) -> bool,
    ) -> Result<(), ProtocolError> {
        let Some((_, is_muted)) = known.volume_of(of) else {
            return Ok(());
        };
        let mute = turned(is_muted);
        let of_a_device = |index| SetDeviceMuteParams {
            device_index: Some(index),
            device_name: None,
            mute,
        };

        heeded(self.told(&match of {
            Of::Output(index) => Command::SetSinkMute(of_a_device(index)),
            Of::Input(index) => Command::SetSourceMute(of_a_device(index)),
            Of::Player(index) => Command::SetSinkInputMute(SetStreamMuteParams { index, mute }),
        }))
    }

    fn choose(&mut self, known: &Known, of: Of) -> Result<(), ProtocolError> {
        match of {
            Of::Output(index) => {
                let Some(sink) = known.sinks.iter().find(|sink| sink.index == index) else {
                    return Ok(());
                };

                heeded(self.told(&Command::SetDefaultSink(sink.name.clone())))?;

                for player in &known.players {
                    self.move_to(player.index, index)?;
                }

                Ok(())
            }

            Of::Input(index) => {
                let Some(source) = known.sources.iter().find(|source| source.index == index) else {
                    return Ok(());
                };

                heeded(self.told(&Command::SetDefaultSource(source.name.clone())))
            }

            Of::Player(_) => Ok(()),
        }
    }

    fn move_to(&mut self, player: u32, output: u32) -> Result<(), ProtocolError> {
        heeded(self.told(&Command::MoveSinkInput(MoveStreamParams {
            index: Some(player),
            device_index: Some(output),
            device_name: None,
        })))
    }

    fn lead(&mut self, of: Of, way: &str) -> Result<(), ProtocolError> {
        let Ok(port_name) = CString::new(way) else {
            return Ok(());
        };
        let of_a_device = |index| SetPortParams {
            index: Some(index),
            name: None,
            port_name,
        };

        match of {
            Of::Output(index) => heeded(self.told(&Command::SetSinkPort(of_a_device(index)))),
            Of::Input(index) => heeded(self.told(&Command::SetSourcePort(of_a_device(index)))),
            Of::Player(_) => Ok(()),
        }
    }

    fn set(&mut self, card: u32, way: &str) -> Result<(), ProtocolError> {
        let Ok(profile_name) = CString::new(way) else {
            return Ok(());
        };

        heeded(self.told(&Command::SetCardProfile(SetCardProfileParams {
            card_index: Some(card),
            card_name: None,
            profile_name,
        })))
    }

    fn hear(mut self, told: impl Fn() -> bool) -> Result<(), Error> {
        self.told(&Command::Subscribe(
            SubscriptionMask::SINK
                | SubscriptionMask::SOURCE
                | SubscriptionMask::SINK_INPUT
                | SubscriptionMask::SOURCE_OUTPUT
                | SubscriptionMask::CARD
                | SubscriptionMask::SERVER,
        ))?;
        self.stream.get_ref().set_read_timeout(None)?;

        while told() {
            read_command_message(&mut self.stream, self.version)?;
        }

        Ok(())
    }
}

impl Sound {
    pub fn output(&self) -> Option<&Device> {
        self.outputs.iter().find(|device| device.is_chosen)
    }

    pub fn input(&self) -> Option<&Device> {
        self.inputs.iter().find(|device| device.is_chosen)
    }
}

impl Known {
    fn output(&self) -> Option<&SinkInfo> {
        self.sinks
            .iter()
            .find(|sink| Some(&sink.name) == self.sink.as_ref())
            .or_else(|| self.sinks.first())
    }

    fn inputs(&self) -> impl Iterator<Item = &SourceInfo> {
        self.sources
            .iter()
            .filter(|source| source.monitor_of_sink_index.is_none())
    }

    fn input(&self) -> Option<&SourceInfo> {
        self.inputs()
            .find(|source| Some(&source.name) == self.source.as_ref())
            .or_else(|| self.inputs().next())
    }

    fn listeners(&self) -> Vec<Listener> {
        const OF_VOLUME_METERS: [&str; 4] = [
            LEVEL_METER,
            "org.PulseAudio.pavucontrol",
            "org.kde.plasmawindowed",
            "org.gnome.VolumeControl",
        ];

        let mut listeners: Vec<Listener> = Vec::new();

        for recording in &self.recordings {
            let said = |prop| said(&recording.props, prop);

            let hears_a_microphone = self
                .inputs()
                .any(|source| source.index == recording.source_index);
            let is_a_meter =
                said(Prop::ApplicationId).is_some_and(|id| OF_VOLUME_METERS.contains(&id.as_str()));

            if recording.corked || !hears_a_microphone || is_a_meter {
                continue;
            }

            let program = said(Prop::ApplicationName)
                .or_else(|| said(Prop::ApplicationProcessBinary))
                .unwrap_or_else(|| recording.name.to_string_lossy().into_owned());

            if listeners.iter().all(|known| known.program != program) {
                listeners.push(Listener {
                    behind: behind(&recording.props),
                    icon: icon_of(&recording.props, &program),
                    program,
                    input: recording.source_index,
                });
            }
        }

        listeners
    }

    fn volume_of(&self, of: Of) -> Option<(&ChannelVolume, bool)> {
        match of {
            Of::Output(index) => self
                .sinks
                .iter()
                .find(|sink| sink.index == index)
                .map(|sink| (&sink.cvolume, sink.muted)),
            Of::Input(index) => self
                .sources
                .iter()
                .find(|source| source.index == index)
                .map(|source| (&source.cvolume, source.muted)),
            Of::Player(index) => self
                .players
                .iter()
                .find(|player| player.index == index)
                .map(|player| (&player.cvolume, player.muted)),
        }
    }
}

impl From<&Known> for Sound {
    fn from(known: &Known) -> Self {
        let output = known.output().map(|sink| sink.index);
        let input = known.input().map(|source| source.index);

        Self {
            outputs: known
                .sinks
                .iter()
                .map(|sink| Device {
                    index: sink.index,
                    id: sink.name.to_string_lossy().into_owned(),
                    name: called(sink.description.as_ref(), &sink.name),
                    form: form_of(&sink.props),
                    card: sink.card_index,
                    wireless_at: wireless_at(&sink.props),
                    share: share_of(&sink.cvolume),
                    is_muted: sink.muted,
                    is_chosen: Some(sink.index) == output,
                    ways: ways_of(&sink.ports, sink.active_port),
                })
                .collect(),
            inputs: known
                .inputs()
                .map(|source| Device {
                    index: source.index,
                    id: source.name.to_string_lossy().into_owned(),
                    name: called(source.description.as_ref(), &source.name),
                    form: form_of(&source.props),
                    card: source.card_index,
                    wireless_at: wireless_at(&source.props),
                    share: share_of(&source.cvolume),
                    is_muted: source.muted,
                    is_chosen: Some(source.index) == input,
                    ways: ways_of(&source.ports, source.active_port),
                })
                .collect(),
            players: known
                .players
                .iter()
                .filter(|player| player.has_volume)
                .map(player_of)
                .collect(),
            listeners: known.listeners(),
            cards: known.cards.iter().map(card_of).collect(),
        }
    }
}

impl Server {
    fn reached(asks: &Sender<Asked>, round: u32) -> Result<Self, Error> {
        let (line, listener) = (Line::reached()?, Line::reached()?);
        let hears = listener.stream.get_ref().try_clone()?;
        let asks = asks.clone();

        thread::spawn(move || {
            let _ = listener.hear(|| asks.send(Asked::Changed(round)).is_ok());
            let _ = asks.send(Asked::Lost(round));
        });

        Ok(Self { asks: line, hears })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.hears.shutdown(Shutdown::Both);
    }
}

fn keep_up(asks: &Sender<Asked>, asked: &Receiver<Asked>, told: impl Fn(Option<Sound>) -> bool) {
    const LONGEST_WAIT: Duration = Duration::from_secs(4);

    let mut patience = Patience::up_to(LONGEST_WAIT);
    let mut balance = 0;

    for round in 0.. {
        if let Ok(mut server) = Server::reached(asks, round) {
            patience = Patience::up_to(LONGEST_WAIT);

            if matches!(
                follow(&mut server.asks, asked, round, &mut balance, &told),
                Ok(())
            ) {
                return;
            }
        }

        if !told(None) || !pass(asked, patience.waits(), &mut balance) {
            return;
        }
    }
}

fn pass(asked: &Receiver<Asked>, time: Duration, balance: &mut i8) -> bool {
    let until = Instant::now() + time;

    loop {
        match asked.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(Asked::Balance(wanted)) => *balance = wanted.clamp(-100, 100),
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) => return true,
            Err(RecvTimeoutError::Disconnected) => return false,
        }
    }
}

fn follow(
    line: &mut Line,
    asked: &Receiver<Asked>,
    round: u32,
    balance: &mut i8,
    told: &impl Fn(Option<Sound>) -> bool,
) -> Result<(), Error> {
    let mut left_at = None;

    loop {
        let mut known = line.known()?;

        if *balance != 0
            && let Some(sink) = known.output()
            && left_at != Some((sink.index, *balance, sink.cvolume))
            && let Some(wanted) = balanced_sink(sink, *balance)
        {
            heeded(line.told(&Command::SetSinkVolume(SetDeviceVolumeParams {
                device_index: Some(sink.index),
                device_name: None,
                volume: wanted,
            })))?;
            known = line.known()?;
            left_at = known
                .output()
                .map(|sink| (sink.index, *balance, sink.cvolume));
        }

        let sound = Sound::from(&known);

        if !told((!sound.outputs.is_empty() || !sound.cards.is_empty()).then_some(sound)) {
            return Ok(());
        }

        let Ok(first) = asked.recv() else {
            return Ok(());
        };

        let mut waiting: Vec<Asked> = std::iter::once(first).chain(asked.try_iter()).collect();

        waiting.dedup_by(|later, earlier| match (&*later, &*earlier) {
            (Asked::Put(of, _), Asked::Put(before, _)) if of == before => {
                earlier.clone_from(later);
                true
            }

            (Asked::Balance(_), Asked::Balance(_)) => {
                earlier.clone_from(later);
                true
            }

            _ => false,
        });

        for asked in waiting {
            match asked {
                Asked::Lost(of) if of == round => return Err(Error::NoServer),
                Asked::Lost(_) | Asked::Changed(_) => {}
                asked => line.do_what_is(asked, balance)?,
            }
        }
    }
}

fn ways_of(ports: &[PortInfo], taken: usize) -> Vec<Way> {
    ports
        .iter()
        .enumerate()
        .filter(|(at, port)| *at == taken || port.available != PortAvailable::No)
        .map(|(at, port)| Way {
            id: port.name.to_string_lossy().into_owned(),
            name: called(port.description.as_ref(), &port.name),
            is_taken: at == taken,
        })
        .collect()
}

fn card_of(card: &CardInfo) -> Card {
    Card {
        index: card.index,
        id: card.name.to_string_lossy().into_owned(),
        name: said(&card.props, Prop::DeviceDescription)
            .unwrap_or_else(|| card.name.to_string_lossy().into_owned()),
        ways: card
            .profiles
            .iter()
            .map(|profile| {
                let is_taken = Some(&profile.name) == card.active_profile.as_ref();

                (profile, is_taken)
            })
            .filter(|(profile, is_taken)| *is_taken || profile.available != 0)
            .map(|(profile, is_taken)| {
                let name = called(profile.description.as_ref(), &profile.name);
                let end = card
                    .ports
                    .iter()
                    .filter(|port| port.profiles.contains(&profile.name))
                    .find_map(|port| said(&port.props, Prop::DeviceProductName));

                Way {
                    id: profile.name.to_string_lossy().into_owned(),
                    name: end.map_or_else(|| name.clone(), |end| format!("{name}, {end}")),
                    is_taken,
                }
            })
            .collect(),
    }
}

fn called(about: Option<&CString>, name: &CString) -> String {
    about.unwrap_or(name).to_string_lossy().into_owned()
}

fn said(props: &Props, prop: Prop) -> Option<String> {
    text_of(props.get(prop)?)
}

fn text_of(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_end_matches('\0').trim();

    (!text.is_empty()).then(|| text.to_owned())
}

fn form_of(props: &Props) -> String {
    const OF_PIPEWIRE: &CStr = c"device.form-factor";

    said(props, Prop::DeviceFormFactor)
        .or_else(|| text_of(props.get_bytes(OF_PIPEWIRE)?))
        .unwrap_or_default()
}

fn wireless_at(props: &Props) -> Option<String> {
    const ADDRESS: &CStr = c"api.bluez5.address";

    text_of(props.get_bytes(ADDRESS)?)
}

fn behind(props: &Props) -> Option<Behind> {
    const TOLD_BY_THE_KERNEL: &CStr = c"pipewire.sec.pid";
    const TOLD_BY_THE_PORTAL: &CStr = c"pipewire.access.portal.app_id";
    const CARRIERS: [&str; 2] = ["pipewire", "pipewire-pulse"];

    let written = |key: &CStr| text_of(props.get_bytes(key)?);

    let by_the_kernel = written(TOLD_BY_THE_KERNEL)
        .and_then(|process| process.parse().ok())
        .filter(|process| {
            file_behind(*process)
                .is_some_and(|file| CARRIERS.iter().all(|carrier| file != *carrier))
        });

    by_the_kernel
        .map(Behind::Process)
        .or_else(|| written(TOLD_BY_THE_PORTAL).map(Behind::App))
        .or_else(|| {
            let process = said(props, Prop::ApplicationProcessId)?.parse().ok()?;
            let file = said(props, Prop::ApplicationProcessBinary)?;

            (file_behind(process)? == file).then_some(Behind::Process(process))
        })
}

fn file_behind(process: u32) -> Option<String> {
    const IS_GONE: &str = " (deleted)";

    let program = fs::read_link(format!("/proc/{process}/exe")).ok()?;
    let file = program.file_name()?.to_str()?;

    Some(file.strip_suffix(IS_GONE).unwrap_or(file).to_owned())
}

fn icon_of(props: &Props, program: &str) -> Option<String> {
    said(props, Prop::ApplicationId)
        .or_else(|| said(props, Prop::ApplicationIconName))
        .or_else(|| said(props, Prop::ApplicationProcessBinary))
        .or_else(|| Some(program.to_lowercase()))
}

fn player_of(player: &SinkInputInfo) -> Player {
    let said = |prop| said(&player.props, prop);
    let name = player.name.to_string_lossy().into_owned();
    let binary = said(Prop::ApplicationProcessBinary);

    let program = said(Prop::ApplicationName)
        .or(binary)
        .unwrap_or_else(|| name.clone());

    Player {
        index: player.index,
        about: said(Prop::MediaName)
            .unwrap_or(name)
            .trim_matches(|letter: char| letter.is_control())
            .to_owned(),
        icon: icon_of(&player.props, &program),
        program,
        output: player.sink_index,
        share: share_of(&player.cvolume),
        is_muted: player.muted,
    }
}

fn heeded(done: Result<(), ProtocolError>) -> Result<(), ProtocolError> {
    match done {
        Err(ProtocolError::ServerError(_)) => Ok(()),
        done => done,
    }
}

const fn side_of(position: ChannelPosition) -> Side {
    match position {
        ChannelPosition::FrontLeft
        | ChannelPosition::RearLeft
        | ChannelPosition::FrontLeftOfCenter
        | ChannelPosition::SideLeft
        | ChannelPosition::TopFrontLeft
        | ChannelPosition::TopRearLeft => Side::Left,

        ChannelPosition::FrontRight
        | ChannelPosition::RearRight
        | ChannelPosition::FrontRightOfCenter
        | ChannelPosition::SideRight
        | ChannelPosition::TopFrontRight
        | ChannelPosition::TopRearRight => Side::Right,

        _ => Side::Middle,
    }
}

fn factor_for(side: Side, balance: i8) -> f64 {
    let balance = f64::from(balance.clamp(-100, 100)) / 100.0;

    match side {
        Side::Left => (1.0 - balance).clamp(0.0, 1.0),
        Side::Right => (1.0 + balance).clamp(0.0, 1.0),
        Side::Middle => 1.0,
    }
}

fn sides_of(channels: usize, map: &ChannelMap) -> Vec<Side> {
    if usize::from(map.num_channels()) == channels {
        map.into_iter().map(side_of).collect()
    } else if channels == 2 {
        vec![Side::Left, Side::Right]
    } else {
        vec![Side::Middle; channels]
    }
}

fn balanced_channels(
    loudest: u32,
    channels: usize,
    map: &ChannelMap,
    balance: i8,
) -> ChannelVolume {
    let mut result = ChannelVolume::empty();

    for side in sides_of(channels, map) {
        let raw = (f64::from(loudest) * factor_for(side, balance)).round() as u32;

        result.push(Volume::from_u32_clamped(raw));
    }

    result
}

fn balanced_sink(sink: &SinkInfo, balance: i8) -> Option<ChannelVolume> {
    let channels = sink.cvolume.channels().len();

    if channels <= 1 {
        return None;
    }

    let loudest = sink
        .cvolume
        .channels()
        .iter()
        .map(Volume::as_u32)
        .max()
        .unwrap_or(0);
    let wanted = balanced_channels(loudest, channels, &sink.channel_map, balance);

    (wanted != sink.cvolume).then_some(wanted)
}

fn as_loud_as_balanced(sink: &SinkInfo, share: f32, balance: i8) -> ChannelVolume {
    let channels = sink.cvolume.channels().len();

    if channels <= 1 {
        return as_loud_as(&sink.cvolume, share);
    }

    let loudest = (f64::from(Volume::NORM.as_u32()) * f64::from(share.max(0.0))).round() as u32;

    balanced_channels(loudest, channels, &sink.channel_map, balance)
}

fn share_of(volume: &ChannelVolume) -> f32 {
    let loudest = volume.channels().iter().map(Volume::as_u32).max();

    loudest.unwrap_or(0) as f32 / Volume::NORM.as_u32() as f32
}

fn as_loud_as(volume: &ChannelVolume, share: f32) -> ChannelVolume {
    let (now, share) = (share_of(volume), share.max(0.0));
    let mut louder = ChannelVolume::empty();

    for channel in volume.channels() {
        let raw = if now > 0.0 {
            channel.as_u32() as f32 * share / now
        } else {
            Volume::NORM.as_u32() as f32 * share
        };

        louder.push(Volume::from_u32_clamped(raw.round() as u32));
    }

    louder
}

#[cfg(test)]
mod tests {
    use std::{
        ffi::CStr,
        io::BufReader,
        os::unix::net::UnixStream,
        process,
        sync::mpsc::{Receiver, channel},
        thread::{self, JoinHandle},
        time::Duration,
    };

    use pulseaudio::protocol::{
        AuthReply, CardInfo, CardProfileInfo, ChannelMap, ChannelPosition, ChannelVolume, Command,
        MAX_VERSION, Prop, Props, ServerInfo, SetClientNameReply, SinkInfo, SinkInputInfo,
        SourceInfo, SourceOutputInfo, Volume,
        port_info::{PortAvailable, PortDirection, PortInfo, PortType},
        read_command_message, write_ack_message, write_reply_message,
    };

    use super::{
        Asked, Behind, Line, Of, Sound, Way, as_loud_as, as_loud_as_balanced, balanced_sink,
        behind, file_behind, follow, share_of,
    };

    const PATIENCE: Duration = Duration::from_secs(5);
    const HALF: u32 = 0x8000;
    const QUARTER: u32 = 0x4000;

    fn volume(raw: &[u32]) -> ChannelVolume {
        let mut volume = ChannelVolume::empty();

        for raw in raw {
            volume.push(Volume::from_u32_clamped(*raw));
        }

        volume
    }

    fn port(name: &CStr, available: PortAvailable) -> PortInfo {
        PortInfo {
            name: name.into(),
            port_type: PortType::Unknown,
            description: None,
            dir: PortDirection::Output,
            priority: 0,
            available,
            availability_group: None,
        }
    }

    fn profile(name: &CStr, available: u32) -> CardProfileInfo {
        CardProfileInfo {
            name: name.into(),
            description: None,
            priority: 0,
            available,
            num_sinks: 1,
            num_sources: 0,
        }
    }

    fn recording(program: &CStr, source: u32, corked: bool) -> SourceOutputInfo {
        let mut recording = SourceOutputInfo {
            source_index: source,
            cvolume: volume(&[HALF]),
            corked,
            ..SourceOutputInfo::default()
        };

        recording.props.set(Prop::ApplicationName, program);
        recording
    }

    fn serve(stream: UnixStream) -> JoinHandle<SinkInfo> {
        serve_with(stream, |asked| asked)
    }

    fn serve_with(
        stream: UnixStream,
        mut kept_as: impl FnMut(ChannelVolume) -> ChannelVolume + Send + 'static,
    ) -> JoinHandle<SinkInfo> {
        thread::spawn(move || {
            let mut stream = BufReader::new(stream);
            let mut sink = SinkInfo {
                index: 7,
                name: c"speakers".into(),
                description: Some(c"Speakers".into()),
                cvolume: volume(&[HALF, QUARTER]),
                ports: vec![
                    port(c"back", PortAvailable::Unknown),
                    port(c"headphones", PortAvailable::Yes),
                    port(c"digital", PortAvailable::No),
                ],
                ..SinkInfo::default()
            };
            let mut player = SinkInputInfo {
                index: 3,
                sink_index: 7,
                cvolume: volume(&[HALF]),
                has_volume: true,
                ..SinkInputInfo::default()
            };

            let mut card = CardInfo {
                index: 5,
                name: c"card".into(),
                props: Props::new(),
                owner_module_index: None,
                driver: None,
                ports: Vec::new(),
                profiles: vec![
                    profile(c"off", 1),
                    profile(c"stereo", 1),
                    profile(c"many", 0),
                ],
                active_profile: Some(c"off".into()),
            };

            player.props.set(Prop::ApplicationName, c"Music");

            while let Ok((said, command)) = read_command_message(&mut stream, MAX_VERSION) {
                let to = stream.get_mut();

                match command {
                    Command::Auth(_) => {
                        let greeting = AuthReply {
                            version: MAX_VERSION,
                            ..AuthReply::default()
                        };

                        write_reply_message(to, said, &greeting, MAX_VERSION).unwrap();
                    }

                    Command::SetClientName(_) => {
                        let known = SetClientNameReply { client_id: 1 };

                        write_reply_message(to, said, &known, MAX_VERSION).unwrap();
                    }

                    Command::GetServerInfo => {
                        let server = ServerInfo {
                            default_sink_name: Some(c"speakers".into()),
                            ..ServerInfo::default()
                        };

                        write_reply_message(to, said, &server, MAX_VERSION).unwrap();
                    }

                    Command::GetSinkInfoList => {
                        write_reply_message(to, said, &vec![sink.clone()], MAX_VERSION).unwrap();
                    }

                    Command::GetSourceInfoList => {
                        let sources = vec![
                            SourceInfo {
                                index: 2,
                                monitor_of_sink_index: Some(7),
                                ..SourceInfo::default()
                            },
                            SourceInfo {
                                index: 1,
                                name: c"microphone".into(),
                                cvolume: volume(&[HALF]),
                                ..SourceInfo::default()
                            },
                        ];

                        write_reply_message(to, said, &sources, MAX_VERSION).unwrap();
                    }

                    Command::GetSinkInputInfoList => {
                        write_reply_message(to, said, &vec![player.clone()], MAX_VERSION).unwrap();
                    }

                    Command::GetSourceOutputInfoList => {
                        let recordings = vec![
                            recording(c"Chat", 1, false),
                            recording(c"Chat", 1, false),
                            recording(c"Asleep", 1, true),
                            recording(c"Recorder", 2, false),
                        ];

                        write_reply_message(to, said, &recordings, MAX_VERSION).unwrap();
                    }

                    Command::GetCardInfoList => {
                        write_reply_message(to, said, &vec![card.clone()], MAX_VERSION).unwrap();
                    }

                    Command::SetCardProfile(asked) => {
                        assert_eq!(asked.card_index, Some(5));

                        card.active_profile = Some(asked.profile_name);
                        write_ack_message(to, said).unwrap();
                    }

                    Command::SetSinkPort(asked) => {
                        sink.active_port = sink
                            .ports
                            .iter()
                            .position(|port| port.name == asked.port_name)
                            .unwrap();
                        write_ack_message(to, said).unwrap();
                    }

                    Command::SetSinkInputVolume(asked) => {
                        assert_eq!(asked.index, 3);

                        player.cvolume = asked.volume;
                        write_ack_message(to, said).unwrap();
                    }

                    Command::SetSinkVolume(asked) => {
                        assert_eq!(asked.device_index, Some(7));

                        sink.cvolume = kept_as(asked.volume);
                        write_ack_message(to, said).unwrap();
                    }

                    Command::SetSinkMute(asked) => {
                        sink.muted = asked.mute;
                        write_ack_message(to, said).unwrap();
                    }

                    other => panic!("{other:?}"),
                }
            }

            sink
        })
    }

    fn heard(told: &Receiver<Option<Sound>>) -> Sound {
        told.recv_timeout(PATIENCE).unwrap().unwrap()
    }

    #[test]
    fn who_records_is_told_by_the_kernel_or_the_portal_and_by_itself_only_where_its_file_agrees() {
        let ourselves = process::id();
        let file = file_behind(ourselves).unwrap();
        let told = |said: &[(&CStr, &str)]| {
            let mut props = Props::new();

            for (key, value) in said {
                props.set_bytes(*key, format!("{value}\0").as_bytes());
            }

            behind(&props)
        };
        let number = ourselves.to_string();
        let (process, binary) = (c"application.process.id", c"application.process.binary");
        let app = c"pipewire.access.portal.app_id";

        assert_eq!(
            told(&[(c"pipewire.sec.pid", &number)]),
            Some(Behind::Process(ourselves))
        );
        assert_eq!(
            told(&[(process, &number), (binary, &file)]),
            Some(Behind::Process(ourselves))
        );
        assert_eq!(
            told(&[
                (app, "org.example.Talk"),
                (process, &number),
                (binary, &file)
            ]),
            Some(Behind::App("org.example.Talk".to_owned()))
        );
        assert_eq!(told(&[(process, &number), (binary, "talk")]), None);
        assert_eq!(told(&[]), None);
    }

    #[test]
    fn sound_is_raised_muted_and_heard_again_once_it_is_raised() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let server = serve(theirs);
        let (asks, asked) = channel();
        let (says, told) = channel();

        let follower = thread::spawn(move || {
            let mut line = Line::greeted(ours, Vec::new()).unwrap();
            let mut balance = 0;

            follow(&mut line, &asked, 0, &mut balance, &|sound| {
                says.send(sound).is_ok()
            })
        });

        let out = |sound: &Sound| {
            let device = sound.output().unwrap();

            (device.name.clone(), device.share, device.is_muted)
        };
        let speakers = |share, is_muted| ("Speakers".to_owned(), share, is_muted);
        let first = heard(&told);

        assert_eq!(out(&first), speakers(0.5, false));
        assert_eq!(first.inputs.len(), 1);
        assert_eq!(first.players[0].program, "Music");

        let listening: Vec<(&str, u32)> = first
            .listeners
            .iter()
            .map(|listener| (listener.program.as_str(), listener.input))
            .collect();

        assert_eq!(listening, [("Chat", 1)]);

        let ways = |ways: &[Way]| {
            ways.iter()
                .map(|way| (way.id.clone(), way.is_taken))
                .collect::<Vec<_>>()
        };
        let known = |id: &str, is_taken| (id.to_owned(), is_taken);

        assert_eq!(
            ways(&first.outputs[0].ways),
            [known("back", true), known("headphones", false)]
        );
        assert_eq!(
            ways(&first.cards[0].ways),
            [known("off", true), known("stereo", false)]
        );

        asks.send(Asked::Lead(Of::Output(7), "headphones".to_owned()))
            .unwrap();

        assert!(heard(&told).outputs[0].ways[1].is_taken);

        asks.send(Asked::Set(5, "stereo".to_owned())).unwrap();

        assert!(heard(&told).cards[0].ways[1].is_taken);

        asks.send(Asked::MuteOrNotTheOutput).unwrap();

        assert_eq!(out(&heard(&told)), speakers(0.5, true));

        asks.send(Asked::Raise(0.25)).unwrap();

        assert_eq!(out(&heard(&told)), speakers(0.75, false));

        asks.send(Asked::Raise(0.5)).unwrap();

        assert_eq!(out(&heard(&told)), speakers(1.0, false));

        asks.send(Asked::Put(Of::Player(3), 0.25)).unwrap();

        assert_eq!(heard(&told).players[0].share, 0.25);

        asks.send(Asked::Lost(4)).unwrap();

        assert_eq!(out(&heard(&told)).1, 1.0);

        asks.send(Asked::Lost(0)).unwrap();

        assert!(follower.join().unwrap().is_err());

        let sink = server.join().unwrap();

        assert_eq!(sink.cvolume, volume(&[2 * HALF, HALF]));
    }

    #[test]
    fn one_side_stays_louder_than_the_other_and_silence_is_left_alike() {
        let uneven = volume(&[HALF, QUARTER]);

        assert_eq!(share_of(&uneven), 0.5);
        assert_eq!(as_loud_as(&uneven, 0.25), volume(&[QUARTER, QUARTER / 2]));
        assert_eq!(as_loud_as(&uneven, -1.0), volume(&[0, 0]));
        assert_eq!(as_loud_as(&volume(&[0, 0]), 0.5), volume(&[HALF, HALF]));
    }

    #[test]
    fn balance_scales_the_quieter_side_across_one_two_and_six_channels_and_survives_zero() {
        let sink = |channels: &[u32], map: &[ChannelPosition]| SinkInfo {
            cvolume: volume(channels),
            channel_map: ChannelMap::new(map.iter().copied()),
            ..SinkInfo::default()
        };

        let mono = sink(&[HALF], &[ChannelPosition::Mono]);

        assert_eq!(balanced_sink(&mono, -50), None);
        assert_eq!(as_loud_as_balanced(&mono, 0.25, -50), volume(&[QUARTER]));

        let stereo = sink(
            &[HALF, HALF],
            &[ChannelPosition::FrontLeft, ChannelPosition::FrontRight],
        );

        assert_eq!(balanced_sink(&stereo, -50), Some(volume(&[HALF, QUARTER])));
        assert_eq!(balanced_sink(&stereo, 50), Some(volume(&[QUARTER, HALF])));
        assert_eq!(balanced_sink(&stereo, -100), Some(volume(&[HALF, 0])));
        assert_eq!(balanced_sink(&stereo, 100), Some(volume(&[0, HALF])));

        let at_zero = sink(
            &[0, 0],
            &[ChannelPosition::FrontLeft, ChannelPosition::FrontRight],
        );

        assert_eq!(
            as_loud_as_balanced(&at_zero, 0.5, -50),
            volume(&[HALF, QUARTER])
        );

        let surround = sink(
            &[HALF; 6],
            &[
                ChannelPosition::FrontLeft,
                ChannelPosition::FrontRight,
                ChannelPosition::FrontCenter,
                ChannelPosition::Lfe,
                ChannelPosition::RearLeft,
                ChannelPosition::RearRight,
            ],
        );

        assert_eq!(
            balanced_sink(&surround, -50),
            Some(volume(&[HALF, QUARTER, HALF, HALF, HALF, QUARTER]))
        );
        assert_eq!(
            balanced_sink(&surround, 50),
            Some(volume(&[QUARTER, HALF, HALF, HALF, QUARTER, HALF]))
        );
        assert_eq!(as_loud_as_balanced(&surround, 0.0, -50), volume(&[0; 6]));

        let silent_surround = sink(
            &[0; 6],
            &[
                ChannelPosition::FrontLeft,
                ChannelPosition::FrontRight,
                ChannelPosition::FrontCenter,
                ChannelPosition::Lfe,
                ChannelPosition::RearLeft,
                ChannelPosition::RearRight,
            ],
        );

        assert_eq!(
            as_loud_as_balanced(&silent_surround, 0.5, -50),
            volume(&[HALF, QUARTER, HALF, HALF, HALF, QUARTER])
        );
    }

    #[test]
    fn balance_in_the_middle_sends_nothing_and_non_zero_balance_is_held_and_put_back() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let server = serve(theirs);
        let (asks, asked) = channel();
        let (says, told) = channel();

        let follower = thread::spawn(move || {
            let mut line = Line::greeted(ours, Vec::new()).unwrap();
            let mut balance = 0;

            follow(&mut line, &asked, 0, &mut balance, &|sound| {
                says.send(sound).is_ok()
            })
        });

        let _ = heard(&told);

        asks.send(Asked::Balance(0)).unwrap();

        let _ = heard(&told);

        asks.send(Asked::Balance(50)).unwrap();

        let _ = heard(&told);

        asks.send(Asked::Put(Of::Output(7), 0.0)).unwrap();

        let _ = heard(&told);

        asks.send(Asked::Put(Of::Output(7), 0.5)).unwrap();

        let _ = heard(&told);

        asks.send(Asked::Balance(0)).unwrap();

        let _ = heard(&told);

        asks.send(Asked::Lost(0)).unwrap();

        assert!(follower.join().unwrap().is_err());

        let sink = server.join().unwrap();

        assert_eq!(sink.cvolume, volume(&[HALF, HALF]));
    }

    #[test]
    fn a_device_that_rounds_its_volume_is_asked_once_for_the_balance() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let (sets, set) = channel();

        let server = serve_with(theirs, move |asked| {
            sets.send(()).unwrap();

            let rounded: Vec<u32> = asked
                .channels()
                .iter()
                .map(|channel| channel.as_u32() / 0x3000 * 0x3000)
                .collect();

            volume(&rounded)
        });
        let (asks, asked) = channel();
        let (says, told) = channel();

        let follower = thread::spawn(move || {
            let mut line = Line::greeted(ours, Vec::new()).unwrap();
            let mut balance = 30;

            follow(&mut line, &asked, 0, &mut balance, &|sound| {
                says.send(sound).is_ok()
            })
        });

        let _ = heard(&told);

        for _ in 0..5 {
            asks.send(Asked::Changed(0)).unwrap();

            let _ = heard(&told);
        }

        asks.send(Asked::Lost(0)).unwrap();

        assert!(follower.join().unwrap().is_err());

        server.join().unwrap();

        assert_eq!(set.try_iter().count(), 1);
    }

    #[test]
    fn balance_in_the_middle_leaves_what_another_program_set_untouched() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let server = serve(theirs);
        let (asks, asked) = channel();
        let (says, told) = channel();

        let follower = thread::spawn(move || {
            let mut line = Line::greeted(ours, Vec::new()).unwrap();
            let mut balance = 0;

            follow(&mut line, &asked, 0, &mut balance, &|sound| {
                says.send(sound).is_ok()
            })
        });

        let _ = heard(&told);

        asks.send(Asked::Balance(0)).unwrap();

        let _ = heard(&told);

        asks.send(Asked::Changed(0)).unwrap();

        let _ = heard(&told);

        asks.send(Asked::Lost(0)).unwrap();

        assert!(follower.join().unwrap().is_err());

        let sink = server.join().unwrap();

        assert_eq!(sink.cvolume, volume(&[HALF, QUARTER]));
    }
}
