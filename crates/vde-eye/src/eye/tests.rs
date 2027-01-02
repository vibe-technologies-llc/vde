use std::{
    env,
    fs::{self, File},
    io,
    ops::DerefMut,
    os::unix::net::UnixStream,
    path::PathBuf,
    process,
    sync::{
        Arc,
        mpsc::{Receiver, channel},
    },
    time::{Duration, Instant},
};

use vde_core::{Maps, Size};
use vde_stream::{
    Field, How, Mode, Packing, Pod, Rate, knobs,
    stand_ins::{
        Daemon,
        lens::{Lens, Matchmaker, Shape},
    },
};

use super::{Eye, Order, Sight, Surroundings};
use crate::{
    error::{Error, Result},
    portal::Gate,
};

const LONG: Duration = Duration::from_secs(20);

struct Unmapped;

impl Maps for Unmapped {
    fn lent(&self, _file: &File, _length: usize) -> io::Result<Arc<dyn AsRef<[u8]> + Send + Sync>> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn filled(&self, _file: File, _length: usize) -> io::Result<Box<dyn DerefMut<Target = [u8]>>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

struct Through(Arc<Daemon>);

struct TurnedAway {
    asked: u32,
}

struct Watching {
    eye: Eye,
    told: Receiver<Sight>,
    folder: PathBuf,
}

impl Gate for Through {
    fn opened(&mut self) -> Result<()> {
        Ok(())
    }

    fn remote(&mut self) -> Result<UnixStream> {
        Ok(self.0.socket())
    }

    fn forget_the_refusal(&mut self) -> Result<()> {
        Ok(())
    }
}

impl Gate for TurnedAway {
    fn opened(&mut self) -> Result<()> {
        self.asked += 1;

        match self.asked {
            1 => Err(Error::Refused),
            _ => Err(Error::NoAnswer),
        }
    }

    fn remote(&mut self) -> Result<UnixStream> {
        Err(Error::NoAnswer)
    }

    fn forget_the_refusal(&mut self) -> Result<()> {
        Ok(())
    }
}

impl Watching {
    fn over(name: &str, gate: Box<dyn Gate>, patience: Duration) -> Self {
        let folder = env::temp_dir().join(format!("vde-eye-{name}-{}", process::id()));
        let around = Surroundings {
            program: "vde-camera",
            maps: &Unmapped,
            processes: folder.join("proc"),
            devices: folder.join("dev"),
            patience,
        };
        let (tells, told) = channel();

        let eye = Eye::opened(gate, around, move |sight| {
            let _ = tells.send(sight);
        })
        .unwrap();

        Self { eye, told, folder }
    }

    fn until(&self, is_it: impl Fn(&Sight) -> bool) -> Sight {
        let asked = Instant::now();

        loop {
            let sight = self
                .told
                .recv_timeout(LONG.saturating_sub(asked.elapsed()))
                .expect("it never came");

            if is_it(&sight) {
                return sight;
            }
        }
    }

    fn picture_of(&self, is_it: impl Fn(&super::Frame) -> bool) {
        let asked = Instant::now();

        loop {
            assert!(asked.elapsed() < LONG, "it never came");

            self.until(|sight| *sight == Sight::Frame);

            if self.eye.newest().is_some_and(|frame| is_it(&frame)) {
                return;
            }
        }
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn mode() -> Mode {
    Mode {
        packing: Packing::Yuy2,
        size: Size {
            width: 64,
            height: 48,
        },
        rate: Rate {
            count: 30,
            seconds: 1,
        },
    }
}

fn shape(shows: bool) -> Shape {
    let brightness = Pod::Object {
        kind: 0x40001,
        id: 1,
        fields: vec![
            Field::new(1, Pod::Id(knobs::BRIGHTNESS)),
            Field::new(
                3,
                Pod::Choice(How::Step, [128, 0, 255, 1].map(Pod::Int).to_vec()),
            ),
        ],
    };

    Shape {
        name: "made-up-camera",
        modes: vec![mode()],
        knobs: vec![brightness],
        values: vec![(knobs::BRIGHTNESS, 128)],
        brings_memory: true,
        pictures: Box::new(move |mode, _| {
            if !shows {
                return Vec::new();
            }

            let pixels = mode.size.width as usize * mode.size.height as usize;

            [235, 128, 235, 128].repeat(pixels / 2)
        }),
    }
}

#[test]
fn a_program_that_was_turned_down_is_told_so_and_asks_again_when_wanted() {
    let watching = Watching::over("refused", Box::new(TurnedAway { asked: 0 }), LONG);

    assert_eq!(watching.until(|_| true), Sight::Asking);
    assert_eq!(watching.until(|_| true), Sight::Refused);

    watching.eye.order(Order::AskAgain);

    assert_eq!(watching.until(|_| true), Sight::Asking);
    assert_eq!(watching.until(|_| true), Sight::Unreachable);
}

#[test]
#[ignore = "needs a PipeWire daemon"]
fn a_made_up_camera_is_seen_while_it_is_wanted_and_turned_as_asked() {
    let daemon = Arc::new(Daemon::started());
    let _matchmaker = Matchmaker::running(&daemon);
    let lens = Lens::running(&daemon, shape(true));
    let watching = Watching::over("seen", Box::new(Through(Arc::clone(&daemon))), LONG);
    let listed = watching.until(
        |sight| matches!(sight, Sight::Cameras(all) if all.iter().any(|one| !one.knobs.is_empty())),
    );
    let Sight::Cameras(cameras) = listed else {
        unreachable!();
    };

    assert_eq!(cameras[0].name, "made-up-camera");

    let used = Some(("made-up-camera".to_owned(), mode()));

    watching.eye.order(Order::Use(used));
    watching.until(|sight| *sight == Sight::Starting);
    watching.picture_of(|frame| {
        frame.is_mirrored
            && frame.picture.size == mode().size
            && frame.picture.bytes[..4] == [255, 255, 255, 255]
    });

    watching.eye.order(Order::Mirrored(false));
    watching.picture_of(|frame| !frame.is_mirrored);

    watching.eye.order(Order::Turn(knobs::BRIGHTNESS, 40));

    let asked = Instant::now();

    while !lens.turned().contains(&(knobs::BRIGHTNESS, 40)) {
        assert!(asked.elapsed() < LONG, "the camera was never turned");

        std::thread::sleep(Duration::from_millis(10));
    }

    watching.eye.order(Order::Look(false));

    let asked = Instant::now();

    while watching
        .told
        .recv_timeout(Duration::from_millis(300))
        .is_ok()
    {
        assert!(asked.elapsed() < LONG, "the camera went on showing");

        watching.eye.newest();
    }

    watching.eye.order(Order::Look(true));
    watching.until(|sight| *sight == Sight::Starting);
    watching.picture_of(|_| true);

    drop(lens);
    watching.until(|sight| matches!(sight, Sight::Cameras(all) if all.is_empty()));
}

#[test]
#[ignore = "needs a PipeWire daemon"]
fn a_camera_that_shows_nothing_is_given_up_after_a_while() {
    let daemon = Arc::new(Daemon::started());
    let _matchmaker = Matchmaker::running(&daemon);
    let _lens = Lens::running(&daemon, shape(false));
    let watching = Watching::over(
        "silent",
        Box::new(Through(Arc::clone(&daemon))),
        Duration::from_secs(1),
    );

    watching.until(|sight| matches!(sight, Sight::Cameras(all) if !all.is_empty()));
    watching
        .eye
        .order(Order::Use(Some(("made-up-camera".to_owned(), mode()))));
    watching.until(|sight| *sight == Sight::Silent);
}
