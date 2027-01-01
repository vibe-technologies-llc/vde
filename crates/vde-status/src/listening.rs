use std::{
    ffi::CStr,
    io::{BufRead, ErrorKind, Read},
    time::Duration,
};

use pulseaudio::protocol::{
    ChannelMap, Command, CreateRecordStreamReply, DEFAULT_SOURCE, Prop, Props, RecordStreamParams,
    SampleFormat, SampleSpec, read_descriptor,
    stream::{BufferAttr, StreamFlags},
};

use crate::sound::{Error, Line};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ear {
    Computer,
    Microphone,
    Source(u32),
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
}

impl Line {
    fn listens(&mut self, ear: Ear, mut hears: impl FnMut(&[f32]) -> bool) -> Result<(), Error> {
        const AT_ONCE: Duration = Duration::from_millis(20);
        const ASKS_WHETHER_TO_GO_ON: Duration = Duration::from_millis(200);
        const BYTES: usize = size_of::<f32>();

        let samples = Ear::RATE as usize * AT_ONCE.as_millis() as usize / 1000;
        let mut props = Props::new();

        props.set(Prop::MediaName, ear.heard_for());

        let (source_index, source_name) = ear.source();

        let stream = self.asked::<CreateRecordStreamReply>(&Command::CreateRecordStream(
            RecordStreamParams {
                sample_spec: SampleSpec {
                    format: SampleFormat::Float32Le,
                    channels: Ear::CHANNELS,
                    sample_rate: Ear::RATE,
                },
                channel_map: ChannelMap::stereo(),
                source_index,
                source_name: source_name.map(CStr::to_owned),
                buffer_attr: BufferAttr {
                    max_length: u32::MAX,
                    fragment_size: (samples * usize::from(Ear::CHANNELS) * BYTES) as u32,
                    ..BufferAttr::default()
                },
                flags: StreamFlags {
                    adjust_latency: true,
                    ..StreamFlags::default()
                },
                props,
                ..RecordStreamParams::default()
            },
        ))?;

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

#[cfg(test)]
mod tests {
    use std::{
        io::{Cursor, Read},
        os::unix::net::UnixStream,
        thread,
    };

    use pulseaudio::protocol::{
        AuthReply, Command, CreateRecordStreamReply, MAX_VERSION, SetClientNameReply,
        read_command_message, read_descriptor, write_memblock, write_reply_message,
    };

    use super::Ear;
    use crate::sound::Line;

    const CHANNEL: u32 = 6;

    fn serve(mut stream: UnixStream) {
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
                    assert_eq!(asked.source_name.as_deref(), Some(c"@DEFAULT_MONITOR@"));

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
        let mut heard = Vec::new();

        thread::spawn(move || serve(theirs));
        Line::greeted(ours, Vec::new())
            .unwrap()
            .listens(Ear::Computer, |samples| {
                heard.extend_from_slice(samples);
                heard.len() < 4
            })
            .unwrap();

        assert_eq!(heard, [0.5, 0.5, -0.25, -0.25]);
    }
}
