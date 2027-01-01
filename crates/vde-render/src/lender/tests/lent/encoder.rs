use std::{
    fs, io,
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::UnixListener,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use rustix::fs::{SeekFrom, seek};
use vde_core::{DmaBuf, Size};

use super::{
    Card, FILMS, Film, PATCH, SIZE, assert_near, drawn_for_parting,
    gstreamer::{
        CAPS, END_OF_STREAM, LONG_ENOUGH, NEW_BUFFER, Running, Scratch, are_installed,
        named_layout, pipeline, said,
    },
    parted_into, planes_of_the_patches,
};

const OF_DMABUF: u8 = 1;
const UNSAID: u64 = u64::MAX;

#[derive(Clone, Copy, Debug)]
struct Codec {
    name: &'static str,
    encoder: &'static str,
    parser: &'static str,
    caps: &'static str,
    raw: &'static str,
    layout: &'static str,
}

const fn codec_of(film: Film) -> Codec {
    if film.bits == 8 {
        Codec {
            name: "h264",
            encoder: "vah264enc",
            parser: "h264parse",
            caps: "video/x-h264",
            raw: "nv12",
            layout: "NV12",
        }
    } else {
        Codec {
            name: "hevc",
            encoder: "vah265enc",
            parser: "h265parse",
            caps: "video/x-h265",
            raw: "p010le",
            layout: "P010",
        }
    }
}

fn first_picture_of(film: &Path, codec: Codec, size: Size, into: &Path) -> [Vec<u8>; 2] {
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", codec.name, "-i"])
        .arg(film)
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", codec.raw])
        .arg(into)
        .status()
        .unwrap();

    assert!(status.success(), "ffmpeg: {status}");

    let mut light = fs::read(into).unwrap();

    let of_light = light.len() * 2 / 3;
    let colour = light.split_off(of_light);

    assert!(light.len() >= (size.width * size.height) as usize);
    [light, colour]
}

fn length_of(memory: &OwnedFd) -> u64 {
    seek(memory, SeekFrom::End(0)).unwrap()
}

fn packed_tightly(lent: &DmaBuf, codec: Codec) -> Option<[u64; 2]> {
    let bytes_of_a_sample = if codec.layout == "P010" { 2 } else { 1 };
    let stride = lent.size.width.unsigned_abs() * bytes_of_a_sample;

    lent.planes
        .iter()
        .all(|plane| plane.stride == stride)
        .then(|| {
            let of_light = u64::from(stride) * u64::from(lent.size.height.unsigned_abs());

            [
                of_light,
                length_of(&lent.memory) - u64::from(lent.planes[1].offset),
            ]
        })
}

fn buffer_of(lent: &DmaBuf, lengths: [u64; 2]) -> Vec<u8> {
    let mut payload = Vec::new();

    for unsaid in [0, UNSAID, UNSAID, UNSAID, UNSAID, UNSAID] {
        payload.extend(unsaid.to_ne_bytes());
    }

    payload.extend(0_u32.to_ne_bytes());
    payload.extend([OF_DMABUF, 2]);
    payload.extend(0_u16.to_ne_bytes());

    for (plane, length) in lent.planes.iter().zip(lengths) {
        payload.extend(length.to_ne_bytes());
        payload.extend(u64::from(plane.offset).to_ne_bytes());
    }

    payload
}

fn encoded(lent: &DmaBuf, codec: Codec, scratch: &Scratch) -> Option<PathBuf> {
    let socket = scratch.at("to-the-encoder");
    let film = scratch.at("encoded");
    let lengths = packed_tightly(lent, codec)?;
    let _ = fs::remove_file(&socket);
    let _ = fs::remove_file(&film);

    let listener = UnixListener::bind(&socket).unwrap();

    listener.set_nonblocking(true).unwrap();

    let mut running = Running::of(
        pipeline(&[
            "unixfdsrc".to_owned(),
            format!("socket-path={}", socket.display()),
            "!".to_owned(),
            codec.encoder.to_owned(),
            "rate-control=cqp".to_owned(),
            "qpi=1".to_owned(),
            "qpp=1".to_owned(),
            "!".to_owned(),
            codec.parser.to_owned(),
            "!".to_owned(),
            format!("{},stream-format=byte-stream", codec.caps),
            "!".to_owned(),
            "filesink".to_owned(),
            format!("location={}", film.display()),
        ])
        .stderr(Stdio::null()),
    );
    let until = Instant::now() + LONG_ENOUGH;
    let stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,

            Err(error) => {
                assert_eq!(error.kind(), io::ErrorKind::WouldBlock, "{error}");
                assert!(Instant::now() < until, "GStreamer never came");

                thread::sleep(Duration::from_millis(5));
            }
        }
    };

    stream.set_nonblocking(false).unwrap();

    let caps = format!(
        "video/x-raw(memory:DMABuf),format=(string)DMA_DRM,drm-format=(string){},\
         width=(int){},height=(int){},framerate=(fraction)30/1\0",
        named_layout(codec.layout, lent.modifier),
        lent.size.width,
        lent.size.height
    );

    said(&stream, CAPS, caps.as_bytes(), &[]);
    said(
        &stream,
        NEW_BUFFER,
        &buffer_of(lent, lengths),
        &[lent.memory.as_fd(); 2],
    );
    said(&stream, END_OF_STREAM, &[], &[]);

    let is_taken = running.has_succeeded();

    (is_taken && fs::metadata(&film).is_ok_and(|film| film.len() > 0)).then_some(film)
}

fn at_the_middles(plane: &[u8], film: Film, is_of_colour: bool) -> Vec<f64> {
    let bytes_of_a_sample = film.bits.div_ceil(8) as usize;
    let samples: Vec<f64> = plane
        .chunks_exact(bytes_of_a_sample)
        .map(|sample| {
            if film.bits == 8 {
                f64::from(sample[0])
            } else {
                f64::from(u16::from_le_bytes([sample[0], sample[1]]) >> 6)
            }
        })
        .collect();
    let smaller = if is_of_colour { 2 } else { 1 };
    let width = SIZE.width / smaller * smaller;

    (PATCH.1 / 2..SIZE.height)
        .step_by(PATCH.1 as usize)
        .flat_map(|y| {
            (PATCH.0 / 2..SIZE.width)
                .step_by(PATCH.0 as usize)
                .map(move |x| (x / smaller, y / smaller))
        })
        .flat_map(|(x, y)| {
            let at = y * width + x * smaller;

            (0..smaller).map(move |channel| (at + channel) as usize)
        })
        .map(|at| samples[at])
        .collect()
}

#[test]
#[ignore = "needs a GPU, GStreamer and FFmpeg"]
fn planes_that_are_lent_are_taken_by_the_encoder_of_the_card() {
    const LOST_IN_CODING: f64 = 3.0;

    let Some(card) = Card::found() else {
        return;
    };

    for film in FILMS {
        let codec = codec_of(film);

        if !are_installed(&["unixfdsrc", codec.encoder, codec.parser]) {
            eprintln!("{} is not installed", codec.encoder);
            continue;
        }

        let scratch = Scratch::new(codec.encoder);
        let [light, colour] = planes_of_the_patches(film);
        let from = card
            .lender
            .device
            .modifiers_to_part(SIZE, film.depth)
            .unwrap()[0];
        let drawn = drawn_for_parting(&card, film, from);
        let layouts = card.lender.modifiers_in_yuv(SIZE, film.format).unwrap();
        let mut taken = Vec::new();

        for layout in layouts {
            let lent = parted_into(&card, film, &drawn, layout).exported().unwrap();

            let Some(coded) = encoded(&lent, codec, &scratch) else {
                continue;
            };
            let found = first_picture_of(&coded, codec, SIZE, &scratch.at("decoded"));

            for (of_colour, (found, wanted)) in found.iter().zip([&light, &colour]).enumerate() {
                assert_near(
                    &at_the_middles(found, film, of_colour == 1),
                    &at_the_middles(wanted, film, of_colour == 1),
                    LOST_IN_CODING,
                    &format!("{film:?} {layout:#x} plane {of_colour}"),
                );
            }

            taken.push(layout);
        }

        eprintln!("{} takes the layouts {taken:x?}", codec.encoder);

        assert!(!taken.is_empty(), "{} takes nothing", codec.encoder);
    }
}
