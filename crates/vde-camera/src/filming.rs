use std::{
    borrow::Cow,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};

use rustix::process::nice;
use vde_core::{Picture, Pixels, Rect, Size};
use vde_eye::{Frame, mirror};
use vde_filming::{Hears, Microphones, Sound, Writer};
use vde_toolkit::render::{Filmer, Studio};

use crate::{
    error::{Error, Result},
    takes::{no_wider_than, room_in},
};

const AT_MOST_A_SECOND: u32 = 60;
const KEPT_FREE: u64 = 200 << 20;
const SEEN_WIDE: i32 = 1280;

pub trait Codes {
    fn size(&self) -> Size;

    fn head(&self) -> &[u8];

    fn code(&mut self, pixels: &[u8]) -> Result<&[u8]>;

    fn is_by_the_processor(&self) -> bool {
        false
    }
}

pub type Coders = Arc<dyn Fn(Size) -> Result<Box<dyn Codes>> + Send + Sync>;
pub type Room = Box<dyn Fn(&Path) -> Option<u64> + Send>;
pub type Place = Box<dyn FnOnce() -> Result<PathBuf> + Send>;

#[derive(Clone, Debug, PartialEq)]
pub enum Reached {
    Going {
        bytes: u64,
        left: Option<Duration>,
        loudness: f32,
    },
    Kept {
        path: PathBuf,
        thumb: Picture,
        is_out_of_room: bool,
    },
    Failed,
}

pub struct Film {
    pub place: Option<Place>,
    pub coders: Coders,
    pub ears: Vec<Hears>,
    pub is_saved_mirrored: bool,
    pub room: Room,
}

pub struct Running {
    is_silent: Arc<AtomicBool>,
}

struct Reel {
    path: PathBuf,
    thumb: Picture,
    coder: Box<dyn Codes>,
    writer: Writer,
    sound: Option<Sound>,
    begun: Instant,
    reached: Duration,
    bytes: u64,
    pictures: u64,
}

struct OfThisComputer(Filmer);

impl Codes for OfThisComputer {
    fn size(&self) -> Size {
        self.0.size()
    }

    fn head(&self) -> &[u8] {
        self.0.head()
    }

    fn code(&mut self, pixels: &[u8]) -> Result<&[u8]> {
        self.0
            .film_pixels(pixels, false)
            .map_err(|error| Error::NotCoded(Box::new(error)))
    }

    fn is_by_the_processor(&self) -> bool {
        self.0.is_by_the_processor()
    }
}

impl Running {
    pub fn is_silenced(&self, is_silent: bool) {
        self.is_silent.store(is_silent, Ordering::Relaxed);
    }
}

impl Film {
    pub fn begin(self, told: impl Fn(Reached) + Send + 'static) -> (Running, SyncSender<Frame>) {
        const WAITING_AT_MOST: usize = 2;

        let (frames, shown) = sync_channel(WAITING_AT_MOST);
        let is_silent = Arc::new(AtomicBool::new(false));
        let running = Running {
            is_silent: Arc::clone(&is_silent),
        };

        thread::spawn(move || {
            let ended = self.runs(&shown, &is_silent, &told);

            match ended {
                Ok(kept) => told(kept),

                Err(error) => {
                    eprintln!("vde-camera: the film failed: {error:?}");
                    told(Reached::Failed);
                }
            }
        });

        (running, frames)
    }

    fn runs(
        mut self,
        shown: &Receiver<Frame>,
        is_silent: &AtomicBool,
        told: &impl Fn(Reached),
    ) -> Result<Reached> {
        const BEHIND_THE_OTHERS: i32 = 10;

        let Ok(first) = shown.recv() else {
            return Err(Error::NothingSeen);
        };
        let mut reel = self.begins(&first)?;

        if reel.coder.is_by_the_processor() {
            let _ = nice(BEHIND_THE_OTHERS)
                .inspect_err(|error| eprintln!("vde-camera: the film stays ahead: {error}"));
        }

        let mut is_out_of_room = false;
        let mut went = Ok(());

        for frame in [first].into_iter().chain(shown.iter()) {
            went = reel.takes(&frame, self.is_saved_mirrored);

            if went.is_err() {
                break;
            }

            let room = (self.room)(&reel.path);

            if room.is_some_and(|room| room < KEPT_FREE) {
                is_out_of_room = true;
                break;
            }

            if let Some(sound) = &reel.sound {
                sound.is_silenced(0, is_silent.load(Ordering::Relaxed));
            }

            told(Reached::Going {
                bytes: reel.bytes,
                left: room.and_then(|room| reel.lasts(room - KEPT_FREE)),
                loudness: reel
                    .sound
                    .as_ref()
                    .map_or(0.0, |sound| sound.loudest_since_last_asked(0)),
            });
        }

        let has_pictures = reel.pictures > 0;
        let (path, thumb) = (reel.path.clone(), reel.thumb.clone());
        let written = reel.ends();

        if !has_pictures {
            let _ = fs::remove_file(&path);

            return went.and(Err(Error::NothingSeen));
        }

        written?;

        if let Err(error) = went {
            eprintln!("vde-camera: the film ended early: {error:?}");
        }

        Ok(Reached::Kept {
            path,
            thumb,
            is_out_of_room,
        })
    }

    fn begins(&mut self, first: &Frame) -> Result<Reel> {
        let coder = (self.coders)(first.picture.size)?;
        let place = self.place.take().ok_or(Error::NothingSeen)?;
        let path = place()?;
        let first_seen = Pixels {
            size: first.picture.size,
            bytes: as_saved(first, self.is_saved_mirrored).into_owned(),
        };
        let thumb = no_wider_than(SEEN_WIDE, &first_seen);
        let microphones = Microphones::of(std::mem::take(&mut self.ears))?;

        let writer = Writer::begin(
            &path,
            coder.size(),
            coder.head(),
            microphones.as_ref().map(Microphones::track),
        )?;
        let sound = microphones.map(|microphones| microphones.begin(first.taken_at, writer.says()));

        Ok(Reel {
            path,
            thumb,
            coder,
            writer,
            sound,
            begun: first.taken_at,
            reached: Duration::ZERO,
            bytes: 0,
            pictures: 0,
        })
    }
}

impl Reel {
    fn takes(&mut self, frame: &Frame, is_saved_mirrored: bool) -> Result<()> {
        const AT_LEAST_APART: Duration = Duration::from_millis(1);

        let pixels = as_saved(frame, is_saved_mirrored);
        let at = frame.taken_at.saturating_duration_since(self.begun);
        let at = if self.pictures == 0 {
            at
        } else {
            at.max(self.reached + AT_LEAST_APART)
        };
        let coded = self.coder.code(&pixels)?.to_vec();
        let is_key = vde_filming::is_key(&coded);

        self.bytes += coded.len() as u64;
        self.writer.picture(coded, at, is_key)?;
        self.reached = at;
        self.pictures += 1;
        Ok(())
    }

    fn lasts(&self, room: u64) -> Option<Duration> {
        const TOLD_AFTER: Duration = Duration::from_secs(2);

        if self.reached < TOLD_AFTER || self.bytes == 0 {
            return None;
        }

        let seconds = self.reached.as_secs_f64() * room as f64 / self.bytes as f64;

        Duration::try_from_secs_f64(seconds).ok()
    }

    fn ends(self) -> Result<()> {
        let now = Instant::now();
        let lasted = now.saturating_duration_since(self.begun);

        if let Some(sound) = self.sound {
            sound.ends(now);
        }

        Ok(self.writer.ends(lasted)?)
    }
}

pub fn of_this_computer() -> Coders {
    Arc::new(|size| {
        let filmer = Studio::open(None)
            .and_then(|studio| studio.filmer(size, whole(size), AT_MOST_A_SECOND))
            .map_err(|error| Error::NoFilms(Box::new(error)))?;

        Ok(Box::new(OfThisComputer(filmer)))
    })
}

pub fn can_film(coders: &Coders) -> bool {
    const AS_SMALL_AS_CAMERAS_GIVE: Size = Size {
        width: 640,
        height: 480,
    };

    coders(AS_SMALL_AS_CAMERAS_GIVE)
        .inspect_err(|error| eprintln!("vde-camera: films cannot be made here: {error:?}"))
        .is_ok()
}

pub fn room_beside(path: &Path) -> Option<u64> {
    room_in(path.parent()?).ok()
}

pub fn as_saved(frame: &Frame, is_saved_mirrored: bool) -> Cow<'_, [u8]> {
    if frame.is_mirrored == is_saved_mirrored {
        return Cow::Borrowed(&frame.picture.bytes);
    }

    let mut turned = Pixels {
        size: frame.picture.size,
        bytes: frame.picture.bytes.to_vec(),
    };

    mirror(&mut turned);
    Cow::Owned(turned.bytes)
}

const fn whole(size: Size) -> Rect {
    Rect::new(0, 0, size.width, size.height)
}

#[cfg(test)]
mod tests;
