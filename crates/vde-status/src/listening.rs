use std::{
    ffi::{CStr, CString},
    io::{BufRead, ErrorKind, Read},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use pulseaudio::protocol::{
    ChannelMap, Command, CreateRecordStreamReply, DEFAULT_SOURCE, Prop, Props, RecordStreamParams,
    SampleFormat, SampleSpec, read_descriptor,
    stream::{BufferAttr, StreamFlags},
};

use crate::{
    patience::Patience,
    sound::{Error, Line},
};

pub(crate) const LEVEL_METER: &str = "vde.level-meter";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ear {
    Computer,
    Microphone,
    Source(u32),
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum Measured {
    Output(String),
    Input(String),
}

#[derive(Debug)]
pub struct Meter {
    of: Measured,
    is_wanted: Arc<AtomicBool>,
}

impl Ear {
    pub const RATE: u32 = 48_000;
    pub const CHANNELS: u8 = 2;

    const fn source(self) -> (Option<u32>, Option<&'static CStr>) {
        match self {
            Self::Computer => (None, Some(c"@DEFAULT_MONITOR@")),
            Self::Microphone => (None, Some(DEFAULT_SOURCE)),
            Self::Source(index) => (Some(index), None),
        }
    }

    const fn heard_for(self) -> &'static CStr {
        match self {
            Self::Computer | Self::Microphone => c"Recording of the screen",
            Self::Source(_) => c"Recording of the camera",
        }
    }

    pub fn listens(self, hears: impl FnMut(&[f32]) -> bool) -> Result<(), Error> {
        Line::reached()?.listens(self, hears)
    }

    fn stream(self) -> RecordStreamParams {
        const AT_ONCE: Duration = Duration::from_millis(20);

        let samples = Self::RATE as usize * AT_ONCE.as_millis() as usize / 1000;
        let (source_index, source_name) = self.source();
        let mut props = Props::new();

        props.set(Prop::MediaName, self.heard_for());

        RecordStreamParams {
            sample_spec: SampleSpec {
                format: SampleFormat::Float32Le,
                channels: Self::CHANNELS,
                sample_rate: Self::RATE,
            },
            channel_map: ChannelMap::stereo(),
            source_index,
            source_name: source_name.map(CStr::to_owned),
            buffer_attr: in_pieces_of(samples * usize::from(Self::CHANNELS)),
            flags: StreamFlags {
                adjust_latency: true,
                ..StreamFlags::default()
            },
            props,
            ..RecordStreamParams::default()
        }
    }
}

impl Measured {
    pub fn the_microphone() -> Self {
        Self::Input(DEFAULT_SOURCE.to_string_lossy().into_owned())
    }

    fn stream(&self) -> RecordStreamParams {
        const PEAKS_A_SECOND: u32 = 20;

        let (source, is_an_output) = match self {
            Self::Output(id) => (format!("{id}.monitor"), true),
            Self::Input(id) => (id.clone(), false),
        };
        let mut props = Props::new();

        props.set(Prop::MediaName, c"Level meter");
        props.set_bytes(
            Prop::ApplicationId.to_c_str(),
            format!("{LEVEL_METER}\0").as_bytes(),
        );

        RecordStreamParams {
            sample_spec: SampleSpec {
                format: SampleFormat::Float32Le,
                channels: 1,
                sample_rate: PEAKS_A_SECOND,
            },
            channel_map: ChannelMap::mono(),
            source_name: CString::new(source).ok(),
            buffer_attr: in_pieces_of(1),
            flags: StreamFlags {
                peak_detect: true,
                adjust_latency: true,
                no_move: true,
                no_inhibit_auto_suspend: is_an_output,
                ..StreamFlags::default()
            },
            props,
            ..RecordStreamParams::default()
        }
    }
}

impl Meter {
    pub fn watching(of: Measured, told: impl Fn(f32) -> bool + Send + 'static) -> Self {
        let is_wanted = Arc::new(AtomicBool::new(true));
        let (wanted, source) = (Arc::clone(&is_wanted), of.clone());

        thread::spawn(move || keep_up(&source, &wanted, &told));

        Self { of, is_wanted }
    }

    pub const fn of(&self) -> &Measured {
        &self.of
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        self.is_wanted.store(false, Ordering::Relaxed);
    }
}

impl Line {
    fn listens(&mut self, ear: Ear, hears: impl FnMut(&[f32]) -> bool) -> Result<(), Error> {
        self.hears_a_stream(ear.stream(), hears)
    }

    fn meters(
        &mut self,
        of: &Measured,
        is_wanted: &AtomicBool,
        told: &impl Fn(f32) -> bool,
    ) -> Result<(), Error> {
        self.hears_a_stream(of.stream(), |peaks| {
            let goes_on = is_wanted.load(Ordering::Relaxed);
            let loudest = peaks.iter().map(|peak| peak.abs()).reduce(f32::max);

            goes_on && loudest.is_none_or(told)
        })
    }

    fn hears_a_stream(
        &mut self,
        stream: RecordStreamParams,
        mut hears: impl FnMut(&[f32]) -> bool,
    ) -> Result<(), Error> {
        const ASKS_WHETHER_TO_GO_ON: Duration = Duration::from_millis(200);
        const BYTES: usize = size_of::<f32>();

        let stream = self.asked::<CreateRecordStreamReply>(&Command::CreateRecordStream(stream))?;

        self.stream
            .get_ref()
            .set_read_timeout(Some(ASKS_WHETHER_TO_GO_ON))?;

        let mut payload = Vec::new();
        let mut heard = Vec::new();

        loop {
            match self.stream.fill_buf() {
                Ok([]) => return Err(Error::NoServer),
                Ok(_) => {}

                Err(error)
                    if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
                {
                    if !hears(&[]) {
                        return Ok(());
                    }

                    continue;
                }

                Err(error) => return Err(error.into()),
            }

            let head = read_descriptor(&mut self.stream)?;

            payload.resize(head.length as usize, 0);
            self.stream.read_exact(&mut payload)?;

            if head.channel != stream.channel {
                continue;
            }

            heard.clear();
            heard.extend(
                payload
                    .as_chunks::<BYTES>()
                    .0
                    .iter()
                    .map(|bytes| f32::from_le_bytes(*bytes)),
            );

            if !hears(&heard) {
                return Ok(());
            }
        }
    }
}

fn in_pieces_of(samples: usize) -> BufferAttr {
    BufferAttr {
        max_length: u32::MAX,
        fragment_size: (samples * size_of::<f32>()) as u32,
        ..BufferAttr::default()
    }
}

fn keep_up(of: &Measured, is_wanted: &AtomicBool, told: &impl Fn(f32) -> bool) {
    const LONGEST_WAIT: Duration = Duration::from_secs(4);

    let mut patience = Patience::up_to(LONGEST_WAIT);

    while is_wanted.load(Ordering::Relaxed) {
        let metered = Line::reached().and_then(|mut line| line.meters(of, is_wanted, told));

        if metered.is_ok() {
            return;
        }

        thread::sleep(patience.waits());
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Cursor, Read},
        os::unix::net::UnixStream,
        sync::{
            atomic::{AtomicBool, Ordering},
            mpsc::{Sender, channel},
        },
        thread,
    };

    use pulseaudio::protocol::{
        AuthReply, Command, CreateRecordStreamReply, MAX_VERSION, Prop, RecordStreamParams,
        SetClientNameReply, read_command_message, read_descriptor, write_memblock,
        write_reply_message,
    };

    use super::{Ear, LEVEL_METER, Measured};
    use crate::sound::Line;

    const CHANNEL: u32 = 6;

    fn serve(mut stream: UnixStream, says: &Sender<RecordStreamParams>) {
        const HEADER: usize = 20;

        loop {
            let mut header = [0; HEADER];

            if stream.read_exact(&mut header).is_err() {
                return;
            }

            let descriptor = read_descriptor(&mut header.as_slice()).unwrap();
            let mut payload = vec![0; descriptor.length as usize];

            stream.read_exact(&mut payload).unwrap();

            let mut whole = Cursor::new([header.as_slice(), &payload].concat());

            let (said, command) = read_command_message(&mut whole, MAX_VERSION).unwrap();

            match command {
                Command::Auth(_) => {
                    let greeting = AuthReply {
                        version: MAX_VERSION,
                        ..AuthReply::default()
                    };

                    write_reply_message(&mut stream, said, &greeting, MAX_VERSION).unwrap();
                }

                Command::SetClientName(_) => {
                    let known = SetClientNameReply { client_id: 1 };

                    write_reply_message(&mut stream, said, &known, MAX_VERSION).unwrap();
                }

                Command::CreateRecordStream(asked) => {
                    says.send(asked.clone()).unwrap();

                    let made = CreateRecordStreamReply {
                        channel: CHANNEL,
                        sample_spec: asked.sample_spec,
                        channel_map: asked.channel_map,
                        ..CreateRecordStreamReply::default()
                    };

                    write_reply_message(&mut stream, said, &made, MAX_VERSION).unwrap();

                    for value in [0.5_f32, -0.25] {
                        let block = [value.to_le_bytes(), value.to_le_bytes()].concat();

                        write_memblock(&mut stream, CHANNEL, &block, 0).unwrap();
                    }
                }

                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn what_the_computer_plays_is_heard_until_nobody_wants_to_hear_more() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let (says, asked) = channel();
        let mut heard = Vec::new();

        thread::spawn(move || serve(theirs, &says));
        Line::greeted(ours, Vec::new())
            .unwrap()
            .listens(Ear::Computer, |samples| {
                heard.extend_from_slice(samples);
                heard.len() < 4
            })
            .unwrap();

        assert_eq!(heard, [0.5, 0.5, -0.25, -0.25]);
        assert_eq!(
            asked.recv().unwrap().source_name.as_deref(),
            Some(c"@DEFAULT_MONITOR@")
        );
    }

    #[test]
    fn a_meter_reads_few_peaks_of_one_device_and_ends_once_it_is_not_wanted() {
        for (of, source, lets_it_sleep) in [
            (
                Measured::Output("speakers".to_owned()),
                c"speakers.monitor",
                true,
            ),
            (Measured::Input("desk".to_owned()), c"desk", false),
        ] {
            let (ours, theirs) = UnixStream::pair().unwrap();
            let (says, asked) = channel();
            let (tells, told) = channel();
            let is_wanted = AtomicBool::new(true);

            thread::spawn(move || serve(theirs, &says));
            Line::greeted(ours, Vec::new())
                .unwrap()
                .meters(&of, &is_wanted, &|peak| {
                    is_wanted.store(false, Ordering::Relaxed);
                    tells.send(peak).is_ok()
                })
                .unwrap();

            let asked = asked.recv().unwrap();

            assert_eq!(told.try_iter().collect::<Vec<_>>(), [0.5]);
            assert_eq!(asked.source_name.as_deref(), Some(source));
            assert!(asked.flags.peak_detect && asked.sample_spec.sample_rate <= 25);
            assert_eq!(asked.flags.no_inhibit_auto_suspend, lets_it_sleep);
            assert_eq!(
                asked.props.get(Prop::ApplicationId),
                Some(format!("{LEVEL_METER}\0").as_bytes())
            );
        }
    }
}
