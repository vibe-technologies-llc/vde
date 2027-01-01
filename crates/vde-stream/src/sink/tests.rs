use std::{
    fs::File,
    io,
    os::{
        fd::AsFd,
        unix::{fs::FileExt, net::UnixStream},
    },
    rc::Rc,
    time::{Duration, Instant},
};

use rustix::{
    event::{EventfdFlags, PollFd, PollFlags, Timespec, eventfd, poll},
    fs::{MemfdFlags, memfd_create},
};
use vde_core::{Maps, Size};

use super::{Came, Sink};
use crate::{
    camera::{Form, Mode, Packing, Rate, format_of, knobs},
    pod::Pod,
    said::{self, events},
    server::{Event, Server},
    stand_ins::{
        Daemon,
        lens::{Lens, Matchmaker, Shape},
    },
    wire::Connection,
};

const PATIENCE: Duration = Duration::from_secs(10);
const SIZE: Size = Size {
    width: 8,
    height: 4,
};

struct Unmapped;

impl Maps for Unmapped {
    fn lent(
        &self,
        _file: &File,
        _length: usize,
    ) -> io::Result<std::sync::Arc<dyn AsRef<[u8]> + Send + Sync>> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn filled(
        &self,
        _file: File,
        _length: usize,
    ) -> io::Result<Box<dyn std::ops::DerefMut<Target = [u8]>>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

fn mode(packing: Packing) -> Mode {
    Mode {
        packing,
        size: SIZE,
        rate: Rate {
            count: 30,
            seconds: 1,
        },
    }
}

fn pattern(number: u64) -> Vec<u8> {
    (0..64).map(|at| (number * 3 + at) as u8).collect()
}

fn blank(length: u64) -> File {
    let memory = File::from(memfd_create("test", MemfdFlags::CLOEXEC).unwrap());

    memory.set_len(length).unwrap();
    memory
}

fn words(file: &File, at: u64, words: &[u32]) {
    let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_ne_bytes()).collect();

    file.write_all_at(&bytes, at).unwrap();
}

fn word(file: &File, at: u64) -> u32 {
    let mut word = [0; 4];

    file.read_exact_at(&mut word, at).unwrap();
    u32::from_ne_bytes(word)
}

fn ints(numbers: &[u32]) -> Vec<Pod> {
    numbers
        .iter()
        .map(|number| Pod::Int(number.cast_signed()))
        .collect()
}

#[test]
fn a_picture_the_camera_shows_is_taken_and_its_buffer_given_back() {
    let (ours, theirs) = UnixStream::pair().unwrap();
    let mut daemon = Connection::over(theirs);
    let mut sink = Sink::over(ours, "vde-camera", 7, vec![mode(Packing::Yuy2)], &Unmapped).unwrap();

    let (memory, record, exchange, position) = (blank(4096), blank(4096), blank(8), blank(1024));
    let (woken, tells) = (
        eventfd(0, EventfdFlags::NONBLOCK).unwrap(),
        eventfd(0, EventfdFlags::NONBLOCK).unwrap(),
    );
    let mut say = |to: u32, what: u8, said: Vec<Pod>, fds: &[std::os::fd::BorrowedFd<'_>]| {
        daemon.say(to, what, said, fds).unwrap();
    };

    for (id, file) in [(1, &memory), (2, &record), (3, &exchange), (4, &position)] {
        say(
            said::CORE,
            events::MEMORY,
            vec![Pod::Int(id), Pod::Id(2), Pod::Fd(0), Pod::Int(0)],
            &[file.as_fd()],
        );
    }

    let mut transport = vec![Pod::Fd(0), Pod::Fd(1)];

    transport.extend(ints(&[2, 0, 4096]));
    say(
        said::NODE,
        events::TRANSPORT,
        transport,
        &[woken.as_fd(), tells.as_fd()],
    );
    say(
        said::NODE,
        events::EXCHANGE,
        vec![Pod::Id(7), Pod::Int(4), Pod::Int(0), Pod::Int(1024)],
        &[],
    );

    let format = format_of(&mode(Packing::Yuy2), None);
    let mut agreed = ints(&[0, 0]);

    agreed.extend([Pod::Id(said::FORMAT), Pod::Int(0), format]);
    say(said::NODE, events::PORT_PARAM, agreed, &[]);

    let buffers = ints(&[0, 0, 0, 0, 1, 1, 0, 1024, 1, 1, 32, 1, 4, 1, 0, 512, 64]);

    say(said::NODE, events::PORT_BUFFERS, buffers, &[]);
    say(
        said::NODE,
        events::PORT_EXCHANGE,
        ints(&[0, 0, 5, 1, 3, 0, 8]),
        &[],
    );
    say(
        said::NODE,
        events::COMMAND,
        vec![Pod::Object {
            kind: 0x30002,
            id: 2,
            fields: Vec::new(),
        }],
        &[],
    );

    let mut heard = Vec::new();

    sink.look(&mut |came| match came {
        Came::Agreed(form) => heard.push(format!("agreed {:?}", form.mode.packing)),
        Came::Runs(runs) => heard.push(format!("runs {runs}")),
        other => panic!("{other:?}"),
    })
    .unwrap();

    assert_eq!(heard, ["agreed Yuy2", "runs true"]);

    memory.write_all_at(&pattern(1), 512).unwrap();
    words(&memory, 32, &[0, 64, 16, 0]);
    words(&exchange, 0, &[2, 0]);
    words(&record, 0, &[1]);
    rustix::io::write(&woken, &1_u64.to_ne_bytes()).unwrap();

    let mut taken: Vec<(Form, u32, Vec<u8>)> = Vec::new();

    sink.look(&mut |came| match came {
        Came::Picture {
            form,
            stride,
            bytes,
        } => taken.push((form, stride, bytes.to_vec())),
        other => panic!("{other:?}"),
    })
    .unwrap();

    assert_eq!(taken.len(), 1);
    assert_eq!(taken[0].1, 16);
    assert_eq!(taken[0].2, pattern(1));
    assert_eq!(word(&exchange, 0), 1);
    assert_eq!(word(&exchange, 4), 0);
    assert_eq!(word(&record, 0), 3);
}

#[test]
fn what_lies_beside_a_picture_is_passed_over_however_long_it_is_said_to_be() {
    let (ours, _theirs) = UnixStream::pair().unwrap();
    let mut sink = Sink::over(ours, "vde-camera", 7, vec![mode(Packing::Yuy2)], &Unmapped).unwrap();

    sink.memory.insert(1, Rc::new(blank(4096)));

    let said = ints(&[1, 0, 1024, 2, 1, u32::MAX, 3, 12, 1, 1, 0, 1, 0, 64]);
    let buffer = sink
        .buffer(&mut Pod::Struct(said).into_reader().unwrap())
        .unwrap();

    assert_eq!(buffer.chunk, (1 << 32) + 16);
}

struct Watched {
    server: Server,
    heard: Vec<Event>,
}

impl Watched {
    fn until(&mut self, is_so: impl Fn(&[Event]) -> bool) {
        let asked = Instant::now();

        while !is_so(&self.heard) {
            assert!(asked.elapsed() < PATIENCE, "{:?}", self.heard);

            std::thread::sleep(Duration::from_millis(5));
            self.heard.extend(self.server.hear().unwrap());
        }
    }
}

fn shape(brings_memory: bool, packing: Packing) -> Shape {
    Shape {
        name: "made-up-camera",
        modes: vec![mode(packing)],
        knobs: Vec::new(),
        values: Vec::new(),
        brings_memory,
        pictures: Box::new(|_, number| pattern(number)),
    }
}

fn taken_from(brings_memory: bool) -> Vec<Vec<u8>> {
    let daemon = Daemon::started();
    let _lens = Lens::running(&daemon, shape(brings_memory, Packing::Yuy2));
    let _matchmaker = Matchmaker::running(&daemon);
    let mut sink = Sink::over(
        daemon.socket(),
        "vde-camera",
        0,
        vec![mode(Packing::Yuy2)],
        &Unmapped,
    )
    .unwrap();
    let mut taken = Vec::new();
    let asked = Instant::now();

    while taken.len() < 8 {
        assert!(asked.elapsed() < PATIENCE, "only {} came", taken.len());

        let fds: Vec<_> = sink.waits_on().collect();
        let mut polled: Vec<PollFd<'_>> = fds
            .iter()
            .map(|fd| PollFd::from_borrowed_fd(*fd, PollFlags::IN))
            .collect();
        let soon = Timespec {
            tv_sec: 0,
            tv_nsec: 5_000_000,
        };

        poll(&mut polled, Some(&soon)).unwrap();
        sink.look(&mut |came| {
            if let Came::Picture { bytes, .. } = came {
                taken.push(bytes.to_vec());
            }
        })
        .unwrap();
    }

    taken
}

fn are_in_order(taken: &[Vec<u8>]) -> bool {
    taken.windows(2).all(|two| {
        let [before, after] = [two[0][0], two[1][0]];

        let gone = after.wrapping_sub(before);

        two[0].len() == 64 && gone % 3 == 0 && gone > 0 && gone < 60
    })
}

#[test]
#[ignore = "needs a PipeWire daemon"]
fn pictures_of_a_camera_that_brings_its_own_memory_arrive_whole_and_in_order() {
    let taken = taken_from(true);

    assert!(are_in_order(&taken), "{taken:?}");
}

#[test]
#[ignore = "needs a PipeWire daemon"]
fn pictures_in_memory_the_daemon_made_arrive_whole_and_in_order() {
    let taken = taken_from(false);

    assert!(are_in_order(&taken), "{taken:?}");
}

#[test]
#[ignore = "needs a PipeWire daemon"]
fn a_camera_is_found_with_what_it_can_do_and_is_turned() {
    let daemon = Daemon::started();
    let knob = Pod::Object {
        kind: 0x40001,
        id: 1,
        fields: vec![
            crate::pod::Field::new(1, Pod::Id(knobs::BRIGHTNESS)),
            crate::pod::Field::new(
                3,
                Pod::Choice(
                    crate::pod::How::Step,
                    [128, 0, 255, 1].map(Pod::Int).to_vec(),
                ),
            ),
        ],
    };

    let lens = Lens::running(
        &daemon,
        Shape {
            knobs: vec![knob],
            values: vec![(knobs::BRIGHTNESS, 128)],
            ..shape(true, Packing::Mjpeg)
        },
    );
    let mut watched = Watched {
        server: Server::watching_cameras(daemon.socket()).unwrap(),
        heard: Vec::new(),
    };

    let params = |heard: &[Event], of: u32| {
        heard
            .iter()
            .filter_map(|event| match event {
                Event::Param {
                    of: kind, param, ..
                } if *kind == of => Some(param.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };

    watched.until(|heard| {
        !params(heard, crate::server::PROP_INFO).is_empty()
            && !params(heard, crate::server::PROPS).is_empty()
            && !params(heard, crate::server::ENUM_FORMAT).is_empty()
    });

    let formats = params(&watched.heard, crate::server::ENUM_FORMAT);
    let modes: Vec<Mode> = formats.iter().flat_map(crate::camera::modes_of).collect();
    let knob = params(&watched.heard, crate::server::PROP_INFO)
        .iter()
        .find_map(crate::camera::knob_of)
        .unwrap();
    let node = watched
        .heard
        .iter()
        .find_map(|event| match event {
            Event::Came { id, .. } => Some(*id),
            _ => None,
        })
        .unwrap();

    assert_eq!(modes, [mode(Packing::Mjpeg)]);

    watched
        .server
        .set_param(
            node,
            crate::server::PROPS,
            crate::camera::turned(&knob, 200),
        )
        .unwrap();

    let asked = Instant::now();
    let mut turned = Vec::new();

    while turned.is_empty() {
        assert!(asked.elapsed() < PATIENCE);

        std::thread::sleep(Duration::from_millis(5));
        turned = lens.turned();
    }

    assert_eq!(turned, [(knobs::BRIGHTNESS, 200)]);
}
