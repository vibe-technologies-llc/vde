use std::{
    fs::{self, File},
    io::{IoSliceMut, Read},
    mem::MaybeUninit,
    os::{fd::OwnedFd, unix::net::UnixStream},
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg},
};
use vde_color::{Alpha, Described, Display, Primaries, Range, Stored, Transfer, Yuv as Written};
use vde_core::{DmaBuf, PlaneLayout, Rect, Seen, Size};
use vde_vk::{Depth, Kind, Onto};

use super::{
    FILMS, Film, PATCH, assert_near, channels,
    gstreamer::{
        CAPS, END_OF_STREAM, LONG_ENOUGH, NEW_BUFFER, Running, Scratch, are_installed,
        named_layout, pipeline,
    },
    level_of_a_patch,
};
use crate::{Image, Renderer, Scene};

const SIZES: [Size; 2] = [
    Size {
        width: 322,
        height: 182,
    },
    Size {
        width: 640,
        height: 360,
    },
];
const FRAMES: usize = 3;
const VIDEO_META: &[u8] = b"GstVideoMeta\0";
const HEAD_OF_A_BUFFER: usize = 56;
const OF_ONE_MEMORY: usize = 16;

#[derive(Clone, Copy, Debug)]
struct Codec {
    decoder: &'static str,
    parsers: &'static [&'static str],
    encoder: &'static str,
    wrapped_in: &'static str,
    options: &'static [&'static str],
    has_ten_bits: bool,
}

const CODECS: [Codec; 4] = [
    Codec {
        decoder: "vah264dec",
        parsers: &["h264parse"],
        encoder: "libx264",
        wrapped_in: "h264",
        options: &["-preset", "ultrafast"],
        has_ten_bits: false,
    },
    Codec {
        decoder: "vah265dec",
        parsers: &["h265parse"],
        encoder: "libx265",
        wrapped_in: "hevc",
        options: &["-preset", "ultrafast", "-x265-params", "log-level=error"],
        has_ten_bits: true,
    },
    Codec {
        decoder: "vavp9dec",
        parsers: &["ivfparse", "vp9parse"],
        encoder: "libvpx-vp9",
        wrapped_in: "ivf",
        options: &["-deadline", "realtime", "-cpu-used", "8"],
        has_ten_bits: true,
    },
    Codec {
        decoder: "vaav1dec",
        parsers: &["ivfparse", "av1parse"],
        encoder: "libsvtav1",
        wrapped_in: "ivf",
        options: &["-preset", "12"],
        has_ten_bits: true,
    },
];

struct Decoded {
    frames: Vec<DmaBuf>,
    _still_decoding: Running,
}

struct Coded {
    codec: Codec,
    film: Film,
    size: Size,
    wanted: Vec<Vec<f64>>,
    decoded: Vec<Decoded>,
}

const fn layout_name(film: Film) -> &'static str {
    if film.bits == 8 { "NV12" } else { "P010" }
}

const fn raw_name(film: Film) -> &'static str {
    if film.bits == 8 { "nv12" } else { "p010le" }
}

fn of_colour(size: Size) -> usize {
    (size.width / 2 * size.height / 2) as usize
}

fn pictured(film: Film, size: Size) -> Vec<u8> {
    let most = (1 << film.bits) - 1;
    let mut bytes = Vec::new();

    for frame in 0..FRAMES as i32 {
        let codes_at = |x: i32, y: i32| {
            let rgb = [0, 1, 2].map(|channel| {
                let level = level_of_a_patch(x + frame * PATCH.0, y, channel, most);

                f64::from(level) / f64::from(most)
            });

            film.codes(rgb).map(|code| code.round() as u16)
        };

        for (plane, step) in [(0, 1), (1, 2), (2, 2)] {
            for y in (0..size.height).step_by(step) {
                for x in (0..size.width).step_by(step) {
                    let code = codes_at(x, y)[plane];

                    if film.bits == 8 {
                        bytes.push(code as u8);
                    } else {
                        bytes.extend(code.to_le_bytes());
                    }
                }
            }
        }
    }

    bytes
}

fn ran(command: &mut Command) {
    let mut running = Running::of(command.stdout(Stdio::null()));

    assert!(running.has_succeeded(), "{command:?}");
}

fn encoded(codec: Codec, film: Film, size: Size, scratch: &Scratch) {
    let raw = scratch.at("pictured");
    let pixels = if film.bits == 8 {
        "yuv420p"
    } else {
        "yuv420p10le"
    };

    fs::write(&raw, pictured(film, size)).unwrap();
    ran(Command::new("ffmpeg")
        .env("SVT_LOG", "1")
        .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", pixels])
        .args(["-s", &format!("{}x{}", size.width, size.height)])
        .args(["-r", "30", "-i"])
        .arg(&raw)
        .args(["-c:v", codec.encoder])
        .args(codec.options)
        .args(["-f", codec.wrapped_in])
        .arg(scratch.at("coded")));
}

fn decoded_by_software(film: Film, size: Size, scratch: &Scratch) -> Vec<[Vec<u16>; 2]> {
    let raw = scratch.at("reference");

    ran(Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-i"])
        .arg(scratch.at("coded"))
        .args(["-fps_mode", "passthrough", "-f", "rawvideo"])
        .args(["-pix_fmt", raw_name(film)])
        .arg(&raw));

    let bytes = fs::read(raw).unwrap();
    let samples: Vec<u16> = if film.bits == 8 {
        bytes.into_iter().map(u16::from).collect()
    } else {
        bytes
            .as_chunks()
            .0
            .iter()
            .map(|sample| u16::from_le_bytes(*sample) >> 6)
            .collect()
    };
    let of_light = (size.width * size.height) as usize;
    let of_a_frame = of_light + 2 * of_colour(size);

    assert_eq!(samples.len(), FRAMES * of_a_frame, "{film:?} {size:?}");
    samples
        .chunks_exact(of_a_frame)
        .map(|frame| {
            let (light, colour) = frame.split_at(of_light);

            [light.to_vec(), colour.to_vec()]
        })
        .collect()
}

fn connected(socket: &Path, running: &mut Running) -> Option<UnixStream> {
    let until = Instant::now() + LONG_ENOUGH;

    loop {
        if let Ok(stream) = UnixStream::connect(socket) {
            return Some(stream);
        }

        if running.has_ended() {
            return None;
        }

        assert!(Instant::now() < until, "GStreamer never listened");

        thread::sleep(Duration::from_millis(5));
    }
}

fn heard(stream: &UnixStream) -> Option<(u32, Vec<u8>, Vec<OwnedFd>)> {
    let mut head = [0; 8];
    let mut room = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(2))];

    let mut beside = RecvAncillaryBuffer::new(&mut room);

    let received = recvmsg(
        stream,
        &mut [IoSliceMut::new(&mut head)],
        &mut beside,
        RecvFlags::CMSG_CLOEXEC,
    )
    .unwrap()
    .bytes;

    if received == 0 {
        return None;
    }

    let fds = beside
        .drain()
        .filter_map(|message| match message {
            RecvAncillaryMessage::ScmRights(fds) => Some(fds),
            _ => None,
        })
        .flatten()
        .collect();
    let mut rest = stream;

    rest.read_exact(&mut head[received..]).unwrap();

    let [kind, length] = [0, 4].map(|at| u32::from_ne_bytes(head[at..at + 4].try_into().unwrap()));
    let mut payload = vec![0; length as usize];

    rest.read_exact(&mut payload).unwrap();
    Some((kind, payload, fds))
}

fn said_in<'a>(caps: &'a str, field: &str) -> &'a str {
    let (_, after) = caps
        .split_once(field)
        .unwrap_or_else(|| panic!("no {field} in {caps}"));

    after.split([',', ';', '\0']).next().unwrap()
}

fn modifier_of(caps: &str) -> u64 {
    said_in(caps, "drm-format=(string)")
        .split_once(':')
        .map_or(DmaBuf::LINEAR, |(_, modifier)| {
            u64::from_str_radix(modifier.trim_start_matches("0x"), 16).unwrap()
        })
}

fn number_at<const LENGTH: usize>(bytes: &[u8], at: usize) -> [u8; LENGTH] {
    bytes[at..at + LENGTH].try_into().unwrap()
}

fn taken_over(payload: &[u8], mut fds: Vec<OwnedFd>, caps: &str, film: Film) -> DmaBuf {
    let memories: Vec<[u64; 2]> = (0..usize::from(payload[HEAD_OF_A_BUFFER - 3]))
        .map(|at| {
            let from = HEAD_OF_A_BUFFER + at * OF_ONE_MEMORY;

            [from, from + 8].map(|from| u64::from_ne_bytes(number_at(payload, from)))
        })
        .collect();
    let meta = payload
        .windows(VIDEO_META.len())
        .position(|window| window == VIDEO_META)
        .expect("the buffer says nothing of its planes");
    let version = meta + VIDEO_META.len();
    let told = &payload[version + 1..];

    assert_eq!(payload[version], 0, "a video meta of another version");
    assert_eq!(u32::from_ne_bytes(number_at(told, 16)), 2, "planes");
    assert_eq!(fds.len(), memories.len());

    let placed = [0, 1].map(|plane| {
        let mut left = u64::from_ne_bytes(number_at(told, 20 + 8 * plane));
        let stride = u32::from_ne_bytes(number_at(told, 36 + 4 * plane));

        let memory = memories
            .iter()
            .position(|[size, _]| {
                let is_here = left < *size;

                if !is_here {
                    left -= size;
                }

                is_here
            })
            .expect("a plane past the memory");
        let offset = u32::try_from(memories[memory][1] + left).unwrap();

        (memory, PlaneLayout { offset, stride })
    });

    let memory_of_colour = (placed[1].0 != placed[0].0).then(|| fds.remove(placed[1].0));
    let memory = fds.remove(0);

    let size = Size {
        width: said_in(caps, "width=(int)").parse().unwrap(),
        height: said_in(caps, "height=(int)").parse().unwrap(),
    };

    DmaBuf {
        memory,
        memory_of_colour,
        size,
        format: film.format,
        modifier: modifier_of(caps),
        planes: placed.map(|(_, laid_out)| laid_out).to_vec(),
    }
}

fn wait_until_written(memory: &OwnedFd) {
    let long_enough = Timespec::try_from(LONG_ENOUGH).unwrap();
    let mut polled = [PollFd::new(memory, PollFlags::IN)];

    assert_eq!(poll(&mut polled, Some(&long_enough)).unwrap(), 1);
}

fn decoded_by_the_card(
    codec: Codec,
    film: Film,
    offered: &[u64],
    name: &str,
    scratch: &Scratch,
) -> Option<Decoded> {
    let socket = scratch.at(name);
    let complaints = scratch.at(&format!("{name}.log"));
    let layouts: Vec<String> = offered
        .iter()
        .map(|modifier| named_layout(layout_name(film), *modifier))
        .collect();

    let elements: Vec<String> = ["filesrc".to_owned()]
        .into_iter()
        .chain([format!("location={}", scratch.at("coded").display())])
        .chain(
            codec
                .parsers
                .iter()
                .chain([&codec.decoder])
                .flat_map(|element| ["!".to_owned(), (*element).to_owned()]),
        )
        .chain([
            "!".to_owned(),
            format!(
                "video/x-raw(memory:DMABuf),format=DMA_DRM,drm-format=(string){{{}}}",
                layouts.join(",")
            ),
            "!".to_owned(),
            "glupload".to_owned(),
            "!".to_owned(),
            "unixfdsink".to_owned(),
            format!("socket-path={}", socket.display()),
            "wait-for-connection=true".to_owned(),
            "sync=false".to_owned(),
        ])
        .collect();

    let mut running = Running::of(
        pipeline(&elements)
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("DISPLAY")
            .env("GST_GL_PLATFORM", "egl")
            .env("GST_GL_WINDOW", "surfaceless")
            .stderr(File::create(&complaints).unwrap()),
    );

    let stream = connected(&socket, &mut running);
    let mut frames = Vec::new();
    let mut caps = String::new();

    if let Some(stream) = stream {
        stream.set_read_timeout(Some(LONG_ENOUGH)).unwrap();

        while frames.len() < FRAMES
            && let Some((kind, payload, fds)) = heard(&stream)
        {
            match kind {
                CAPS => caps = String::from_utf8(payload).unwrap(),
                NEW_BUFFER => frames.push(taken_over(&payload, fds, &caps, film)),
                END_OF_STREAM => break,
                _ => {}
            }
        }
    }

    if frames.is_empty() {
        let complaints = fs::read(complaints).unwrap();
        let complaints = String::from_utf8_lossy(&complaints);

        eprintln!(
            "{} gives no {} in {layouts:?}: {}",
            codec.decoder,
            layout_name(film),
            complaints
                .lines()
                .find(|line| line.starts_with("WARNING") || line.starts_with("ERROR"))
                .unwrap_or("nothing was said")
        );
        return None;
    }

    assert_eq!(frames.len(), FRAMES, "{} {film:?}", codec.decoder);

    for frame in &frames {
        wait_until_written(&frame.memory);

        if let Some(memory) = &frame.memory_of_colour {
            wait_until_written(memory);
        }
    }

    Some(Decoded {
        frames,
        _still_decoding: running,
    })
}

fn coded(codec: Codec, film: Film, size: Size, offered: &[u64]) -> Coded {
    let scratch = Scratch::new(&format!("{}-{}-{}", codec.decoder, film.bits, size.width));

    encoded(codec, film, size, &scratch);

    let wanted = decoded_by_software(film, size, &scratch)
        .iter()
        .map(|frame| seen_as_vde_color_says(film, size, frame))
        .collect();

    let decoded = [("offered", offered), ("linear", &[DmaBuf::LINEAR][..])]
        .into_iter()
        .filter_map(|(name, offered)| decoded_by_the_card(codec, film, offered, name, &scratch))
        .collect();

    Coded {
        codec,
        film,
        size,
        wanted,
        decoded,
    }
}

fn seen_as_vde_color_says(film: Film, size: Size, [light, colour]: &[Vec<u16>; 2]) -> Vec<f64> {
    let whole = if film.bits == 8 {
        255.0
    } else {
        65535.0 / 64.0
    };
    let into_rgb = Written {
        coefficients: film.coefficients,
        ..Written::default()
    }
    .into_rgb(Range::Limited, film.bits);
    let [width, height] = [size.width, size.height].map(|side| side as usize);

    let [across, down] = [width / 2, height / 2];

    (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            let near = y / 2;
            let far = if y % 2 == 0 {
                near.saturating_sub(1)
            } else {
                (near + 1).min(down - 1)
            };
            let beside = x.div_ceil(2).min(across - 1);

            let [blue, red] = [0, 1].map(|which| {
                let in_row = |row: usize| {
                    [x / 2, beside]
                        .map(|column| f64::from(colour[2 * (row * across + column) + which]))
                        .into_iter()
                        .sum::<f64>()
                        / 2.0
                };

                (0.75 * in_row(near) + 0.25 * in_row(far)) / whole
            });

            into_rgb.applied_to([f64::from(light[y * width + x]) / whole, blue, red])
        })
        .collect()
}

fn drawn(renderer: &Renderer, film: Film, frame: &DmaBuf) -> Vec<f64> {
    let size = frame.size;
    let onto = Onto {
        depth: Depth::Half,
        ..Onto::plain(size)
    };
    let mut canvas = renderer
        .canvas_to_read(onto, &Display::linear(Primaries::BT709))
        .unwrap();
    let mut scene = Scene::default();

    scene.image(Image {
        area: Rect::new(0, 0, size.width, size.height),
        seen: Seen::WHOLE,
        picture: renderer
            .imported(frame)
            .unwrap_or_else(|error| panic!("{film:?} {frame:?}: {error}")),
        opacity: 1.0,
        colours: Described::SRGB,
        stored: Stored {
            alpha: Alpha::Electrical,
            range: Range::Limited,
            yuv: Some(Written {
                coefficients: film.coefficients,
                ..Written::default()
            }),
        },
        is_opaque: true,
    });
    canvas.draw_to_read(&scene).unwrap();

    channels(Depth::Half, canvas.read().unwrap().unwrap())
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|pixel| [0, 1, 2].map(|at| Transfer::REFERENCE.encoded(pixel[at] / 2048.0)))
        .collect()
}

#[test]
#[ignore = "needs a GPU that decodes, GStreamer and FFmpeg"]
fn films_decoded_by_the_card_are_seen_as_vde_color_says_in_every_pixel() {
    let renderer = match Renderer::open(None) {
        Ok(renderer) if renderer.adapter().kind != Kind::Software => renderer,
        _ => return,
    };
    let offered = |film: Film| -> Vec<u64> {
        renderer
            .layouts()
            .into_iter()
            .filter(|layout| layout.format == film.format && layout.planes == 2)
            .map(|layout| layout.modifier)
            .collect()
    };

    let mut wanted = Vec::new();

    for codec in CODECS {
        let elements: Vec<&str> = ["unixfdsink", "glupload", codec.decoder]
            .into_iter()
            .chain(codec.parsers.iter().copied())
            .collect();

        if !are_installed(&elements) || !can_encode(codec) {
            eprintln!("{} or {} is not installed", codec.decoder, codec.encoder);
            continue;
        }

        for film in FILMS {
            if film.bits > 8 && !codec.has_ten_bits {
                continue;
            }

            let offered = offered(film);

            if offered.is_empty() {
                eprintln!("the renderer reads no {}", layout_name(film));
                continue;
            }

            wanted.extend(SIZES.map(|size| (codec, film, size, offered.clone())));
        }
    }

    let films: Vec<Coded> = thread::scope(|scope| {
        let working: Vec<_> = wanted
            .iter()
            .map(|(codec, film, size, offered)| {
                scope.spawn(move || coded(*codec, *film, *size, offered))
            })
            .collect();

        working
            .into_iter()
            .map(|film| film.join().unwrap())
            .collect()
    });

    for Coded {
        codec,
        film,
        size,
        wanted,
        decoded,
    } in films
    {
        let a_step = 1.0 / f64::from((1_u32 << film.bits) - 1);

        for Decoded { frames, .. } in &decoded {
            for (at, (frame, wanted)) in frames.iter().zip(&wanted).enumerate() {
                assert_eq!(frame.size, size, "{}", codec.decoder);

                assert_near(
                    &drawn(&renderer, film, frame),
                    wanted,
                    a_step,
                    &format!(
                        "{} {} {size:?} {:#x} frame {at}",
                        codec.decoder,
                        layout_name(film),
                        frame.modifier
                    ),
                );
            }

            let first = &frames[0];

            eprintln!(
                "{} {} {}x{} in {:#x}, planes {:?}, is seen as it should",
                codec.decoder,
                layout_name(film),
                size.width,
                size.height,
                first.modifier,
                first.planes
            );
        }
    }
}

fn can_encode(codec: Codec) -> bool {
    Command::new("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|output| {
            String::from_utf8_lossy(&output.stdout)
                .split_whitespace()
                .any(|word| word == codec.encoder)
        })
}
