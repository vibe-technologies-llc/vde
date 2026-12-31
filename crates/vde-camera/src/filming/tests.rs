use std::{
    env, fs,
    path::PathBuf,
    process,
    sync::{
        Arc,
        mpsc::{Receiver, channel},
    },
    thread,
    time::{Duration, Instant},
};

use vde_core::{Picture, Pixels, Size, Written};
use vde_filming::Hears;

use super::{Coders, Codes, Film, Reached, Room, as_saved};
use crate::{
    error::{Error, Result},
    eye::Frame,
};

struct Pretended(Vec<u8>);

impl Codes for Pretended {
    fn size(&self) -> Size {
        Size {
            width: 64,
            height: 48,
        }
    }

    fn head(&self) -> &[u8] {
        &[
            0, 0, 0, 1, 0x67, 100, 0, 41, 7, 7, 0, 0, 0, 1, 0x68, 1, 2, 3,
        ]
    }

    fn code(&mut self, pixels: &[u8]) -> Result<&[u8]> {
        self.0.clear();
        self.0.extend_from_slice(&pixels[..64]);
        Ok(&self.0)
    }
}

fn pretended() -> Coders {
    Arc::new(|_| Ok(Box::new(Pretended(Vec::new()))))
}

fn frame(is_mirrored: bool) -> Frame {
    let pixels = Pixels {
        size: Size {
            width: 2,
            height: 1,
        },
        bytes: vec![1, 2, 3, 4, 5, 6, 7, 8],
    };
    let wide = Pixels {
        size: Size {
            width: 64,
            height: 48,
        },
        bytes: pixels.bytes.repeat(64 * 48 / 2),
    };

    Frame {
        picture: Picture::written_in(
            Pixels {
                size: wide.size,
                bytes: wide.bytes.into(),
            },
            Written::default(),
        ),
        is_mirrored,
        taken_at: Instant::now(),
    }
}

fn filmed(name: &str, frames: u32, room: u64, ears: Vec<Hears>) -> (PathBuf, Vec<Reached>) {
    let path = env::temp_dir().join(format!("vde-camera-{name}-{}.mp4", process::id()));
    let room: Room = Box::new(move |_| Some(room));
    let (tells, told) = channel();
    let _ = fs::remove_file(&path);

    let (running, shown) = Film {
        place: Some(Box::new({
            let path = path.clone();

            move || Ok(path)
        })),
        coders: pretended(),
        ears,
        is_saved_mirrored: false,
        room,
    }
    .begin(move |reached| {
        let _ = tells.send(reached);
    });

    for _ in 0..frames {
        if shown.send(frame(true)).is_err() {
            break;
        }

        thread::sleep(Duration::from_millis(20));
    }

    running.is_silenced(true);
    drop(shown);

    (path, all_of(&told))
}

fn all_of(told: &Receiver<Reached>) -> Vec<Reached> {
    let mut all = Vec::new();

    while let Ok(reached) = told.recv_timeout(Duration::from_secs(5)) {
        let is_over = !matches!(reached, Reached::Going { .. });

        all.push(reached);

        if is_over {
            break;
        }
    }

    all
}

#[test]
fn a_film_is_kept_when_it_is_stopped_and_tells_on_the_way_how_much_it_wrote() {
    let (path, told) = filmed("stopped", 4, 1 << 40, Vec::new());

    assert!(matches!(told[0], Reached::Going { bytes: 64, .. }));
    assert!(matches!(
        told.last(),
        Some(Reached::Kept { path: kept, thumb, is_out_of_room: false })
            if *kept == path && thumb.size.width == 64
    ));
    assert!(fs::metadata(&path).unwrap().len() > 256);

    fs::remove_file(path).unwrap();
}

#[test]
fn a_film_with_a_microphone_has_its_sound_beside_its_pictures() {
    let ears: Vec<Hears> = vec![Box::new(|hears| {
        while hears(&[0.25; 1920]) {
            thread::sleep(Duration::from_millis(20));
        }
    })];
    let (path, told) = filmed("heard", 25, 1 << 40, ears);

    assert!(matches!(told.last(), Some(Reached::Kept { .. })));
    assert!(
        told.iter()
            .any(|reached| matches!(reached, Reached::Going { loudness, .. } if *loudness > 0.1))
    );

    fs::remove_file(path).unwrap();
}

#[test]
fn a_film_ends_before_the_disk_is_full_and_is_kept() {
    let (path, told) = filmed("full", 4, 1 << 20, Vec::new());

    assert!(matches!(
        &told[..],
        [Reached::Kept { path: kept, is_out_of_room: true, .. }] if *kept == path
    ));

    fs::remove_file(path).unwrap();
}

#[test]
fn a_film_that_saw_nothing_leaves_no_file_behind() {
    let (path, told) = filmed("nothing", 0, 1 << 40, Vec::new());

    assert_eq!(told, [Reached::Failed]);
    assert!(!path.exists());
}

#[test]
fn a_card_that_writes_no_films_fails_the_film_and_leaves_no_file() {
    let path = env::temp_dir().join(format!("vde-camera-cardless-{}.mp4", process::id()));
    let (tells, told) = channel();
    let (_running, shown) = Film {
        place: Some(Box::new({
            let path = path.clone();

            move || Ok(path)
        })),
        coders: Arc::new(|_| Err(Error::NothingSeen)),
        ears: Vec::new(),
        is_saved_mirrored: false,
        room: Box::new(|_| None),
    }
    .begin(move |reached| {
        let _ = tells.send(reached);
    });

    shown.send(frame(false)).unwrap();

    assert_eq!(all_of(&told), [Reached::Failed]);
    assert!(!path.exists());
}

#[test]
fn what_is_saved_is_turned_back_from_the_mirror_unless_it_shall_stay() {
    let shown = frame(true);

    assert_eq!(as_saved(&shown, true)[..4], [1, 2, 3, 4]);
    assert_eq!(as_saved(&shown, false)[..4], [5, 6, 7, 8]);
    assert_eq!(as_saved(&frame(false), false)[..4], [1, 2, 3, 4]);
}
