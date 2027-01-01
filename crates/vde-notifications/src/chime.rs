use std::{
    fs::File,
    io::{self, Cursor, Read},
    ops::ControlFlow,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, SyncSender, sync_channel},
    thread,
    time::Duration,
};

use lewton::inside_ogg::OggStreamReader;
use opus_pure::{MAX_PACKET_SAMPLES, OggOpusReader, OpusHead, OpusMSDecoder, Trim};
use serde::{Deserialize, Serialize};
use vde_apart::{Reader, Tells};
use vde_status::Clip;

pub const LARGEST_FILE: usize = 4 << 20;
pub static SOUNDS: Reader = Reader {
    asked: "--reads-sounds",
    prepares: || {},
    reads: reads_a_sound,
    patience: Duration::from_secs(20),
    seconds_of_work: 120,
    most_told: 16 << 20,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    pub data: Option<Vec<u8>>,
    pub file: Option<PathBuf>,
    pub name: Option<String>,
    pub theme: Option<String>,
}

#[derive(Debug)]
pub struct Speaker {
    asks: SyncSender<Wanted>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Seat {
    Left,
    Right,
    Middle,
    BehindLeft,
    BehindRight,
    Behind,
    Deep,
}

#[derive(Clone, Copy, Debug)]
struct Shape {
    channels: u8,
    rate: u32,
    width: usize,
}

#[derive(Deserialize, Serialize)]
struct Heard {
    rate: u32,
    channels: u8,
    samples: Vec<u8>,
}

#[derive(Debug, thiserror::Error)]
pub enum Unplayable {
    #[error("the sound could not be opened")]
    NotOpened(#[source] Box<vde_picture::Error>),
    #[error("{} could not be read", path.display())]
    NotRead {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("a sound that was sent could not be held")]
    NotHeld(#[source] io::Error),
    #[error("the sound was not read by the program that reads sounds")]
    NotReadApart(#[source] vde_apart::Error),
    #[error("the program that reads sounds said nothing that can be played")]
    Garbled,
    #[error(transparent)]
    Flawed(#[from] Flaw),
}

#[derive(Debug, Deserialize, thiserror::Error, Serialize)]
pub enum Flaw {
    #[error("a sound may be {LARGEST_FILE} bytes at most")]
    TooLarge,
    #[error("only Ogg Vorbis, Ogg Opus and WAV are played")]
    UnknownKind,
    #[error("the Ogg Vorbis is broken: {why}")]
    BrokenVorbis { why: String },
    #[error("the Ogg Opus is broken: {why}")]
    BrokenOpus { why: String },
    #[error("the WAV is broken")]
    BrokenWave,
    #[error("WAV samples of kind {kind} with {bits} bits are not played")]
    UnknownSamples { kind: u16, bits: u16 },
    #[error("{channels} channels at {rate} Hz are not played")]
    UnknownShape { channels: u16, rate: u32 },
}

impl Speaker {
    pub fn new(folders: Vec<PathBuf>, plays: impl FnMut(&Clip) + Send + 'static) -> Self {
        let (asks, asked) = sync_channel(0);

        thread::spawn(move || rings(&asked, &folders, plays));
        Self { asks }
    }

    pub fn ring(&self, wanted: Wanted) {
        let _ = self.asks.try_send(wanted);
    }
}

impl Wanted {
    fn clip(&self, folders: &[PathBuf]) -> Option<Clip> {
        let heeded = |clip: Result<Clip, Unplayable>| {
            clip.inspect_err(|error| eprintln!("vde-notifications: no sound: {error}"))
                .ok()
        };
        let sent = || heeded(sent_as(self.data.as_deref()?));
        let of_the_file = || heeded(read(self.file.as_deref()?));
        let of_the_name = || {
            let path = found(folders, self.theme.as_deref(), self.name.as_deref()?)?;

            heeded(read(&path))
        };

        sent().or_else(of_the_file).or_else(of_the_name)
    }
}

impl Seat {
    const fn heard_by_each_ear(self) -> [f32; 2] {
        const SHARED: f32 = std::f32::consts::FRAC_1_SQRT_2;

        match self {
            Self::Left => [1.0, 0.0],
            Self::Right => [0.0, 1.0],
            Self::Middle => [SHARED, SHARED],
            Self::BehindLeft => [SHARED, 0.0],
            Self::BehindRight => [0.0, SHARED],
            Self::Behind => [0.5, 0.5],
            Self::Deep => [0.0, 0.0],
        }
    }

    const fn in_an_ogg(channels: u8) -> &'static [Self] {
        use Seat::{Behind, BehindLeft, BehindRight, Deep, Left, Middle, Right};

        match channels {
            3 => &[Left, Middle, Right],
            4 => &[Left, Right, BehindLeft, BehindRight],
            5 => &[Left, Middle, Right, BehindLeft, BehindRight],
            6 => &[Left, Middle, Right, BehindLeft, BehindRight, Deep],
            7 => &[Left, Middle, Right, BehindLeft, BehindRight, Behind, Deep],
            8 => &[
                Left,
                Middle,
                Right,
                BehindLeft,
                BehindRight,
                BehindLeft,
                BehindRight,
                Deep,
            ],
            _ => &[],
        }
    }

    const fn in_a_wave(channels: u8) -> &'static [Self] {
        use Seat::{Behind, BehindLeft, BehindRight, Deep, Left, Middle, Right};

        match channels {
            3 => &[Left, Right, Middle],
            4 => &[Left, Right, BehindLeft, BehindRight],
            5 => &[Left, Right, Middle, BehindLeft, BehindRight],
            6 => &[Left, Right, Middle, Deep, BehindLeft, BehindRight],
            7 => &[Left, Right, Middle, Deep, Behind, BehindLeft, BehindRight],
            8 => &[
                Left,
                Right,
                Middle,
                Deep,
                BehindLeft,
                BehindRight,
                BehindLeft,
                BehindRight,
            ],
            _ => &[],
        }
    }
}

impl Shape {
    fn of(channels: u16, rate: u32, width: usize) -> Result<Self, Flaw> {
        const RATES: std::ops::RangeInclusive<u32> = 8_000..=192_000;
        const MOST_CHANNELS: u8 = 8;

        match u8::try_from(channels) {
            Ok(channels @ 1..=MOST_CHANNELS) if RATES.contains(&rate) => Ok(Self {
                channels,
                rate,
                width,
            }),

            _ => Err(Flaw::UnknownShape { channels, rate }),
        }
    }

    fn most_samples(self) -> usize {
        const LONGEST_SECONDS: usize = 10;

        LONGEST_SECONDS * self.rate as usize * usize::from(self.channels)
    }

    fn clip(self, mut samples: Vec<i16>) -> Clip {
        let whole = samples.len().min(self.most_samples());

        samples.truncate(whole - whole % usize::from(self.channels));

        Clip {
            rate: self.rate,
            channels: self.channels,
            samples,
        }
    }

    fn clip_for_two_ears(self, samples: Vec<i16>, seats: &[Seat]) -> Clip {
        let all = self.clip(samples);

        if self.channels <= 2 {
            return all;
        }

        let heard: Vec<[f32; 2]> = seats.iter().map(|seat| seat.heard_by_each_ear()).collect();
        let loudest = |ear: usize| heard.iter().map(|shares| shares[ear]).sum::<f32>();
        let whole = loudest(0).max(loudest(1)).max(1.0);

        Clip {
            rate: all.rate,
            channels: 2,
            samples: all
                .samples
                .chunks_exact(usize::from(all.channels))
                .flat_map(|moment| {
                    [0, 1].map(|ear| {
                        let sum: f32 = moment
                            .iter()
                            .zip(&heard)
                            .map(|(sample, shares)| f32::from(*sample) * shares[ear])
                            .sum();

                        (sum / whole).round() as i16
                    })
                })
                .collect(),
        }
    }
}

pub fn is_a_sound_name(name: &str) -> bool {
    const LONGEST: usize = 64;

    (1..=LONGEST).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

pub fn found(folders: &[PathBuf], theme: Option<&str>, name: &str) -> Option<PathBuf> {
    const USUAL_THEME: &str = "freedesktop";
    const SILENCED: &str = "disabled";
    const KINDS: [&str; 4] = [SILENCED, "oga", "ogg", "wav"];

    if !is_a_sound_name(name) {
        return None;
    }

    let themes = theme
        .filter(|theme| is_a_sound_name(theme) && *theme != USUAL_THEME)
        .into_iter()
        .chain([USUAL_THEME]);
    let themes: Vec<&str> = themes.collect();
    let shorter = std::iter::successors(Some(name), |name| {
        name.rsplit_once('-').map(|(shorter, _)| shorter)
    });

    for name in shorter.filter(|name| !name.is_empty()) {
        for theme in &themes {
            for folder in folders {
                let home = folder.join("sounds").join(theme);

                for home in [home.join("stereo"), home] {
                    let file = KINDS
                        .iter()
                        .map(|kind| home.join(format!("{name}.{kind}")))
                        .find(|file| file.is_file());

                    if let Some(file) = file {
                        return file
                            .extension()
                            .is_none_or(|kind| kind != SILENCED)
                            .then_some(file);
                    }
                }
            }
        }
    }

    None
}

fn rings(asked: &Receiver<Wanted>, folders: &[PathBuf], mut plays: impl FnMut(&Clip)) {
    const PAUSE: Duration = Duration::from_millis(700);

    for wanted in asked {
        if let Some(clip) = wanted.clip(folders) {
            plays(&clip);
            thread::sleep(PAUSE);
        }
    }
}

fn read(path: &Path) -> Result<Clip, Unplayable> {
    let (file, _) =
        vde_picture::opened(path).map_err(|source| Unplayable::NotOpened(Box::new(source)))?;

    if !vde_apart::is_of_the_system(&file) {
        return read_apart(&file);
    }

    let bytes = bytes_of(file).map_err(|source| Unplayable::NotRead {
        path: path.to_path_buf(),
        source,
    })?;

    Ok(decoded(&bytes)?)
}

fn sent_as(data: &[u8]) -> Result<Clip, Unplayable> {
    if data.len() > LARGEST_FILE {
        return Err(Flaw::TooLarge.into());
    }

    read_apart(&vde_apart::held(data).map_err(Unplayable::NotHeld)?)
}

fn read_apart(file: &File) -> Result<Clip, Unplayable> {
    let mut said = Vec::new();

    vde_apart::read(&SOUNDS, file, &[], &|| false, &mut |part| {
        said.extend_from_slice(part);
        ControlFlow::Continue(())
    })
    .map_err(Unplayable::NotReadApart)?;

    let heard: Result<Heard, Flaw> =
        postcard::from_bytes(&said).map_err(|_| Unplayable::Garbled)?;

    clip_of(heard?)
}

fn clip_of(heard: Heard) -> Result<Clip, Unplayable> {
    const EARS: u8 = 2;

    let shape = Shape::of(heard.channels.into(), heard.rate, size_of::<i16>())?;

    if shape.channels > EARS {
        return Err(Unplayable::Garbled);
    }

    let samples = heard
        .samples
        .as_chunks::<2>()
        .0
        .iter()
        .take(shape.most_samples())
        .map(|sample| i16::from_le_bytes(*sample))
        .collect();

    Ok(shape.clip(samples))
}

fn bytes_of(file: File) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();

    file.take(LARGEST_FILE as u64 + 1).read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn reads_a_sound(file: File, _: &[u8], tells: &mut Tells<'_>) -> io::Result<()> {
    let heard = decoded(&bytes_of(file)?).map(|clip| Heard {
        rate: clip.rate,
        channels: clip.channels,
        samples: clip
            .samples
            .iter()
            .flat_map(|sample| sample.to_le_bytes())
            .collect(),
    });

    tells(&postcard::to_stdvec(&heard).map_err(io::Error::other)?)
}

fn decoded(bytes: &[u8]) -> Result<Clip, Flaw> {
    if bytes.len() > LARGEST_FILE {
        Err(Flaw::TooLarge)
    } else if bytes.starts_with(b"OggS") && is_opus(bytes) {
        of_an_opus(bytes)
    } else if bytes.starts_with(b"OggS") {
        of_a_vorbis(bytes)
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE") {
        of_a_wave(&bytes[12..])
    } else {
        Err(Flaw::UnknownKind)
    }
}

fn is_opus(ogg: &[u8]) -> bool {
    const PARTS_ARE_COUNTED_AT: usize = 26;

    ogg.get(PARTS_ARE_COUNTED_AT)
        .and_then(|parts| ogg.get(PARTS_ARE_COUNTED_AT + 1 + usize::from(*parts)..))
        .is_some_and(|first| first.starts_with(b"OpusHead"))
}

fn of_an_opus(bytes: &[u8]) -> Result<Clip, Flaw> {
    const RATE: i32 = 48_000;

    let broken = |source: opus_pure::Error| Flaw::BrokenOpus {
        why: source.to_string(),
    };
    let mut reader = OggOpusReader::new(Cursor::new(bytes)).map_err(broken)?;

    let shape = Shape::of(
        reader.head().channel_count.into(),
        RATE.cast_unsigned(),
        size_of::<i16>(),
    )?;
    let channels = usize::from(shape.channels);
    let mut decoder = decoder_of(reader.head(), RATE).map_err(broken)?;
    let mut trim = Trim::new(reader.head(), RATE, channels).map_err(broken)?;
    let mut block = vec![0; MAX_PACKET_SAMPLES * channels];
    let mut samples = Vec::new();

    while samples.len() < shape.most_samples() {
        let Some(packet) = reader.read_packet().map_err(broken)? else {
            break;
        };
        let count = decoder
            .decode_s16(&packet.data, MAX_PACKET_SAMPLES, &mut block)
            .map_err(broken)?;

        samples.extend(trim.keep(&packet, &block[..count * channels]));
    }

    Ok(shape.clip_for_two_ears(samples, Seat::in_an_ogg(shape.channels)))
}

fn decoder_of(head: &OpusHead, rate: i32) -> opus_pure::Result<OpusMSDecoder> {
    let mut decoder = OpusMSDecoder::new(rate, head.channel_count.into(), head.mapping_family)?;

    let layout = decoder.layout();
    let is_laid_out_as_usual = head.mapping_family == 0
        || layout.mapping == head.channel_mapping
            && layout.nb_streams == usize::from(head.stream_count)
            && layout.nb_coupled_streams == usize::from(head.coupled_count);

    if !is_laid_out_as_usual {
        return Err(opus_pure::Error::InvalidStream(
            "its channels are laid out in a way of its own",
        ));
    }

    for stream in decoder.streams_mut() {
        stream.gain_q8 = head.output_gain_q8.into();
    }

    Ok(decoder)
}

fn of_a_vorbis(bytes: &[u8]) -> Result<Clip, Flaw> {
    let broken = |source: lewton::VorbisError| Flaw::BrokenVorbis {
        why: source.to_string(),
    };
    let mut reader = OggStreamReader::new(Cursor::new(bytes)).map_err(broken)?;

    let shape = Shape::of(
        reader.ident_hdr.audio_channels.into(),
        reader.ident_hdr.audio_sample_rate,
        size_of::<i16>(),
    )?;
    let mut samples = Vec::new();

    while samples.len() < shape.most_samples() {
        let Some(packet) = reader.read_dec_packet_itl().map_err(broken)? else {
            break;
        };

        samples.extend(packet);
    }

    Ok(shape.clip_for_two_ears(samples, Seat::in_an_ogg(shape.channels)))
}

fn of_a_wave(mut chunks: &[u8]) -> Result<Clip, Flaw> {
    let mut shape = None;

    while let Some((header, rest)) = chunks.split_first_chunk::<8>() {
        let [a, b, c, d, size @ ..] = *header;
        let size = u32::from_le_bytes(size) as usize;
        let body = &rest[..size.min(rest.len())];

        match &[a, b, c, d] {
            b"fmt " => shape = Some(shape_of_a_wave(body)?),

            b"data" => {
                let shape: Shape = shape.ok_or(Flaw::BrokenWave)?;
                let samples = body
                    .chunks_exact(shape.width)
                    .take(shape.most_samples())
                    .map(|sample| match *sample {
                        [only] => (i16::from(only) - 128) << 8,
                        [.., low, high] => i16::from_le_bytes([low, high]),
                        [] => 0,
                    })
                    .collect();

                return Ok(shape.clip_for_two_ears(samples, Seat::in_a_wave(shape.channels)));
            }

            _ => {}
        }

        chunks = rest
            .get(size.saturating_add(size % 2)..)
            .unwrap_or_default();
    }

    Err(Flaw::BrokenWave)
}

fn shape_of_a_wave(body: &[u8]) -> Result<Shape, Flaw> {
    const PLAIN: u16 = 1;
    const EXTENSIBLE: u16 = 0xfffe;

    let number = |at: usize| {
        body.get(at..at + 2)
            .and_then(|bytes| bytes.try_into().ok())
            .map(u16::from_le_bytes)
            .ok_or(Flaw::BrokenWave)
    };

    let kind = match number(0)? {
        EXTENSIBLE => number(24)?,
        kind => kind,
    };
    let channels = number(2)?;
    let rate = u32::from(number(4)?) | u32::from(number(6)?) << 16;
    let bits = number(14)?;

    if kind != PLAIN || !matches!(bits, 8 | 16 | 24 | 32) {
        return Err(Flaw::UnknownSamples { kind, bits });
    }

    Shape::of(channels, rate, usize::from(bits / 8))
}

#[cfg(test)]
pub mod tests {
    use std::{
        env, fs,
        path::PathBuf,
        process,
        sync::mpsc::{channel, sync_channel},
        thread,
        time::Duration,
    };

    use opus_pure::{Application, MAX_PACKET_BYTES, OggOpusWriter, OpusHead, OpusMSEncoder};
    use vde_status::Clip;

    use super::{
        Flaw, Heard, LARGEST_FILE, SOUNDS, Wanted, clip_of, decoded, found, rings, sent_as,
    };

    const PATIENCE: Duration = Duration::from_secs(5);

    pub fn wave(channels: u16, rate: u32, bits: u16, data: &[u8]) -> Vec<u8> {
        let block = channels * (bits / 8);
        let format = [
            1_u16.to_le_bytes().as_slice(),
            &channels.to_le_bytes(),
            &rate.to_le_bytes(),
            &(rate * u32::from(block)).to_le_bytes(),
            &block.to_le_bytes(),
            &bits.to_le_bytes(),
        ]
        .concat();
        let chunk = |name: &[u8], body: &[u8]| {
            let pad = vec![0; body.len() % 2];

            [name, &(body.len() as u32).to_le_bytes(), body, &pad].concat()
        };

        let chunks = [
            chunk(b"JUNK", b"odd"),
            chunk(b"fmt ", &format),
            chunk(b"data", data),
        ]
        .concat();

        [
            b"RIFF".as_slice(),
            &(chunks.len() as u32 + 4).to_le_bytes(),
            b"WAVE",
            &chunks,
        ]
        .concat()
    }

    fn told(clip: &Clip) -> (u8, u32, &[i16]) {
        (clip.channels, clip.rate, &clip.samples)
    }

    #[test]
    fn a_wave_of_any_width_is_read_as_samples_of_sixteen_bits() {
        let eight = decoded(&wave(1, 8000, 8, &[128, 255, 0])).unwrap();
        let sixteen = decoded(&wave(2, 44100, 16, &[1, 0, 0, 1, 9])).unwrap();
        let wide = decoded(&wave(1, 48000, 24, &[9, 2, 1])).unwrap();

        assert_eq!(told(&eight), (1, 8000, &[0, 32512, -32768][..]));
        assert_eq!(told(&sixteen), (2, 44100, &[1, 256][..]));
        assert_eq!(told(&wide), (1, 48000, &[258][..]));
    }

    #[test]
    fn a_sound_that_a_program_sent_sounds_as_it_does_when_it_is_read_here() {
        let sent = wave(2, 44100, 16, &[1, 0, 0, 1, 9]);
        let apart = sent_as(&sent).unwrap();
        let here = decoded(&sent).unwrap();

        assert_eq!(told(&apart), told(&here));

        let held = vde_apart::held(&sent).unwrap();
        let shut_in = vde_apart::read_shut_in(&SOUNDS, held, &[])
            .unwrap()
            .concat();
        let heard: Result<Heard, Flaw> = postcard::from_bytes(&shut_in).unwrap();

        assert_eq!(told(&clip_of(heard.unwrap()).unwrap()), told(&here));
        assert!(sent_as(b"ID3 mp3").is_err());
        assert!(sent_as(&vec![0; LARGEST_FILE + 1]).is_err());
    }

    #[test]
    fn a_sound_is_cut_after_ten_seconds_and_one_that_is_too_large_is_not_read() {
        let long = decoded(&wave(1, 8000, 8, &vec![128; 100_000])).unwrap();

        assert_eq!(long.samples.len(), 80_000);
        assert!(matches!(
            decoded(&vec![0; LARGEST_FILE + 1]),
            Err(Flaw::TooLarge)
        ));
    }

    #[test]
    fn what_is_no_sound_or_an_unknown_one_is_told_of() {
        let whole = wave(1, 8000, 16, &[1, 0]);

        assert!(matches!(decoded(b"ID3 mp3"), Err(Flaw::UnknownKind)));
        assert!(matches!(
            decoded(b"OggS but no more"),
            Err(Flaw::BrokenVorbis { .. })
        ));
        assert!(matches!(decoded(&whole[..30]), Err(Flaw::BrokenWave)));
        assert!(matches!(
            decoded(&wave(9, 8000, 16, &[])),
            Err(Flaw::UnknownShape { channels: 9, .. })
        ));
        assert!(matches!(
            decoded(&wave(1, 1, 16, &[])),
            Err(Flaw::UnknownShape { rate: 1, .. })
        ));
        assert!(matches!(
            decoded(&wave(1, 8000, 12, &[])),
            Err(Flaw::UnknownSamples { bits: 12, .. })
        ));

        for end in 0..whole.len() {
            let _ = decoded(&whole[..end]);
        }
    }

    fn opus(channels: u8, family: u8, moments: usize) -> Vec<u8> {
        const RATE: i32 = 48_000;
        const OF_A_PACKET: usize = 960;

        let many = usize::from(channels);
        let mut coder =
            OpusMSEncoder::new(RATE, many, family, Application::RestrictedLowDelay).unwrap();

        let head = OpusHead::for_ms_encoder(&coder, 48_000);
        let mut writer = OggOpusWriter::new(Vec::new(), head).unwrap();
        let mut packet = vec![0; 8 * MAX_PACKET_BYTES];
        let on_the_first_channel: Vec<f32> = (0..OF_A_PACKET * many)
            .map(|at| {
                let turn = (at / many) as f32 * std::f32::consts::TAU / 96.0;

                if at % many == 0 {
                    turn.sin() / 2.0
                } else {
                    0.0
                }
            })
            .collect();

        for _ in 0..moments {
            let length = coder
                .encode(&on_the_first_channel, OF_A_PACKET, &mut packet)
                .unwrap();

            writer.write_packet(&packet[..length]).unwrap();
        }

        writer.finish().unwrap()
    }

    fn loudness(clip: &Clip, ear: usize) -> i32 {
        let all = clip.samples.iter().skip(ear).step_by(clip.channels.into());

        all.map(|sample| i32::from(*sample).abs()).max().unwrap()
    }

    #[test]
    fn opus_in_an_ogg_is_heard_with_as_many_channels_as_two_ears_take() {
        let one = decoded(&opus(1, 0, 10)).unwrap();
        let two = decoded(&opus(2, 0, 10)).unwrap();
        let six = decoded(&opus(6, 1, 10)).unwrap();

        assert_eq!((one.channels, two.channels, six.channels), (1, 2, 2));
        assert!([&one, &two, &six].iter().all(|clip| clip.rate == 48_000));
        assert!((8_000..=9_600).contains(&one.samples.len()));
        assert!(loudness(&one, 0) > 10_000);

        for clip in [&two, &six] {
            assert!(loudness(clip, 0) > 3_000);
            assert!(loudness(clip, 1) < loudness(clip, 0) / 8);
        }

        let apart = sent_as(&opus(6, 1, 10)).unwrap();

        assert_eq!(told(&apart), told(&six));
    }

    #[test]
    fn a_broken_opus_is_told_of_and_ends_nothing() {
        let whole = opus(2, 0, 3);

        for end in (0..whole.len()).step_by(7) {
            let _ = decoded(&whole[..end]);
        }

        assert!(matches!(
            decoded(&whole[..60]),
            Err(Flaw::BrokenOpus { .. })
        ));
    }

    #[test]
    fn a_sound_for_more_than_two_ears_is_mixed_for_two_and_never_grows_too_loud() {
        let moment = |samples: [i16; 6]| -> Vec<u8> {
            samples
                .iter()
                .flat_map(|sample| sample.to_le_bytes())
                .collect()
        };
        let heard = |samples| {
            let clip = decoded(&wave(6, 48_000, 16, &moment(samples))).unwrap();

            assert_eq!(clip.channels, 2);
            [clip.samples[0], clip.samples[1]]
        };

        let [left, right] = heard([10_000, 0, 0, 0, 0, 0]);

        assert!(left > 3_000 && right == 0);

        let [left, right] = heard([0, 0, 10_000, 0, 0, 0]);

        assert!(left > 2_000 && left == right);
        assert_eq!(heard([0, 0, 0, 10_000, 0, 0]), [0, 0]);
        assert_eq!(heard([i16::MAX; 6]), [i16::MAX; 2]);
        assert_eq!(heard([i16::MIN; 6]), [i16::MIN; 2]);
    }

    fn themes(name: &str, files: &[&str]) -> (PathBuf, Vec<PathBuf>) {
        let folder = env::temp_dir().join(format!("vde-chime-{name}-{}", process::id()));

        let _ = fs::remove_dir_all(&folder);

        for file in files {
            let file = folder.join(file);

            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, wave(1, 8000, 16, &[7, 0])).unwrap();
        }

        let folders = vec![folder.join("own"), folder.join("shared")];

        (folder, folders)
    }

    #[test]
    fn a_name_is_looked_up_in_the_theme_then_in_freedesktop_then_shortened() {
        let (folder, folders) = themes(
            "names",
            &[
                "shared/sounds/freedesktop/stereo/message.oga",
                "shared/sounds/freedesktop/stereo/bell.oga",
                "own/sounds/ocean/stereo/bell.ogg",
                "own/sounds/ocean/complete.disabled",
                "shared/sounds/freedesktop/stereo/complete.oga",
                "secret.wav",
            ],
        );
        let of = |theme, name| found(&folders, theme, name);
        let in_folder = |file: &str| Some(folder.join(file));

        assert_eq!(
            of(Some("ocean"), "bell"),
            in_folder("own/sounds/ocean/stereo/bell.ogg")
        );
        assert_eq!(
            of(None, "bell"),
            in_folder("shared/sounds/freedesktop/stereo/bell.oga")
        );
        assert_eq!(
            of(Some("ocean"), "message-new-email"),
            in_folder("shared/sounds/freedesktop/stereo/message.oga")
        );
        assert_eq!(of(Some("ocean"), "complete"), None);
        assert_eq!(of(None, "nothing"), None);
        assert_eq!(of(None, "../../../secret"), None);
        assert_eq!(
            of(Some("../.."), "bell"),
            in_folder("shared/sounds/freedesktop/stereo/bell.oga")
        );

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_file_that_cannot_be_played_gives_way_to_the_name() {
        let (folder, folders) = themes("way", &["shared/sounds/freedesktop/bell.wav", "broken"]);

        fs::write(folder.join("broken"), "no sound").unwrap();

        let wanted = Wanted {
            file: Some(folder.join("broken")),
            name: Some("bell".to_owned()),
            ..Wanted::default()
        };
        let none = Wanted {
            file: Some(folder.join("gone")),
            ..Wanted::default()
        };

        assert_eq!(wanted.clip(&folders).unwrap().samples, [7]);
        assert_eq!(none.clip(&folders), None);

        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn one_sound_is_heard_at_a_time_and_what_comes_meanwhile_is_let_go() {
        let (asks, asked) = sync_channel(0);
        let (starts, started) = channel();
        let (ends, ended) = channel::<()>();
        let sound = |sample: u8| Wanted {
            data: Some(wave(1, 8000, 16, &[sample, 0])),
            ..Wanted::default()
        };

        let player = thread::spawn(move || {
            rings(&asked, &[], |clip| {
                starts.send(clip.samples.clone()).unwrap();
                ended.recv().unwrap();
            });
        });

        asks.send(sound(1)).unwrap();

        assert_eq!(started.recv_timeout(PATIENCE).unwrap(), [1]);
        assert!(asks.try_send(sound(2)).is_err());

        ends.send(()).unwrap();

        assert!(asks.try_send(sound(3)).is_err());

        asks.send(sound(4)).unwrap();

        assert_eq!(started.recv_timeout(PATIENCE).unwrap(), [4]);

        ends.send(()).unwrap();
        drop(asks);
        player.join().unwrap();
    }
}
