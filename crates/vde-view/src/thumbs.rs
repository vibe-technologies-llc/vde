use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    ops::Deref,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
};

use parking_lot::{Condvar, Mutex};
use vde_core::{Picture, Pixels, Rect, Size};
use vde_picture::Side;

const HANDS: usize = 2;
const FINER: u32 = 2;

pub const SIDE: f32 = 52.0;

#[derive(Clone, Debug)]
pub struct Read {
    path: PathBuf,
    picture: Option<Picture>,
    before: u64,
}

#[derive(Debug, Default)]
struct Asked {
    wanted: Vec<PathBuf>,
    in_hand: HashSet<PathBuf>,
    changes: u64,
    is_over: bool,
}

#[derive(Debug, Default)]
pub struct Thumbs {
    asked: Arc<(Mutex<Asked>, Condvar)>,
    known: RefCell<HashMap<PathBuf, Option<Picture>>>,
}

impl Thumbs {
    pub fn begin(&self, told: impl Fn(Read) -> bool + Clone + Send + 'static) {
        for _ in 0..HANDS {
            let (asked, told) = (Arc::clone(&self.asked), told.clone());

            thread::spawn(move || work(&asked, &told));
        }
    }

    pub fn of(&self, path: &Path) -> Option<Picture> {
        self.known.borrow().get(path).cloned().flatten()
    }

    pub fn want(&self, nearest_first: impl Iterator<Item = PathBuf>) {
        let known = self.known.borrow();
        let mut asked = self.asked.0.lock();

        asked.wanted = nearest_first
            .filter(|path| !known.contains_key(path) && !asked.in_hand.contains(path))
            .collect();
        drop(asked);
        self.asked.1.notify_all();
    }

    pub fn learn(&self, read: Read) {
        const MOST: usize = 2000;

        let Read {
            path,
            picture,
            before,
        } = read;
        let mut asked = self.asked.0.lock();

        asked.in_hand.remove(&path);

        if before != asked.changes {
            asked.wanted.insert(0, path);
            drop(asked);
            self.asked.1.notify_all();
            return;
        }

        drop(asked);

        let mut known = self.known.borrow_mut();

        if known.len() >= MOST {
            known.clear();
        }

        known.insert(path, picture);
    }

    pub fn see(&self, path: &Path, halvings: &[Picture]) {
        if halvings.iter().any(|level| level.colours().is_some()) {
            self.read_next(path);
            return;
        }

        let enough = SIDE as i32 * FINER as i32;
        let small = halvings
            .iter()
            .rfind(|level| level.size.width.min(level.size.height) >= enough)
            .or_else(|| halvings.first());

        if let Some(small) = small {
            let picture = small_square(small).into();

            self.known
                .borrow_mut()
                .insert(path.to_path_buf(), Some(picture));
        }
    }

    fn read_next(&self, path: &Path) {
        let mut asked = self.asked.0.lock();

        let is_asked =
            asked.in_hand.contains(path) || asked.wanted.iter().any(|wanted| wanted == path);

        if !is_asked {
            asked.wanted.insert(0, path.to_path_buf());
            drop(asked);
            self.asked.1.notify_all();
        }
    }

    pub fn knows(&self, path: &Path) -> bool {
        self.known.borrow().contains_key(path)
    }

    pub fn turn(&self, path: &Path, side: Side) {
        self.asked.0.lock().changes += 1;

        if let Some(Some(picture)) = self.known.borrow_mut().get_mut(path) {
            *picture = side.applied(picture).into();
        }
    }

    pub fn forget(&self, path: &Path) {
        self.asked.0.lock().changes += 1;
        self.known.borrow_mut().remove(path);
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        self.asked.0.lock().is_over = true;
        self.asked.1.notify_all();
    }
}

fn work((asked, changed): &(Mutex<Asked>, Condvar), told: &impl Fn(Read) -> bool) {
    loop {
        let (path, before) = {
            let mut asked = asked.lock();

            loop {
                if asked.is_over {
                    return;
                }

                let next = asked
                    .wanted
                    .iter()
                    .position(|path| !asked.in_hand.contains(path));

                if let Some(next) = next {
                    let path = asked.wanted.remove(next);

                    asked.in_hand.insert(path.clone());
                    break (path, asked.changes);
                }

                changed.wait(&mut asked);
            }
        };

        let picture = drawn(&path).map(Picture::from);

        if !told(Read {
            path,
            picture,
            before,
        }) {
            return;
        }
    }
}

fn drawn(path: &Path) -> Option<Pixels> {
    const LARGE_ENOUGH: u32 = 160;

    let whole = vde_picture::preview(path, LARGE_ENOUGH, true)
        .or_else(|_| vde_picture::preview(path, LARGE_ENOUGH, false))
        .ok()?;

    Some(small_square(&whole))
}

fn small_square<Held: Deref<Target = [u8]>>(whole: &Pixels<Held>) -> Pixels {
    rounded(squared(whole, (SIDE as u32 * FINER) as i32))
}

fn squared<Held: Deref<Target = [u8]>>(whole: &Pixels<Held>, side: i32) -> Pixels {
    let Size { width, height } = whole.size;

    let shorter = width.min(height);
    let middle = whole.cut(Rect::new(
        (width - shorter) / 2,
        (height - shorter) / 2,
        shorter,
        shorter,
    ));

    if shorter <= side {
        return middle;
    }

    let mut square = Pixels::clear(Size {
        width: side,
        height: side,
    });
    let from = middle.bytes.as_chunks::<4>().0;
    let step = shorter as f32 / side as f32;

    for (place, to) in square.bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let across = |place: i32| {
            let at = ((place as f32 + 0.5) * step - 0.5).max(0.0);
            let first = at as i32;

            (first, (first + 1).min(shorter - 1), at - first as f32)
        };
        let (left, right, aside) = across(place as i32 % side);
        let (upper, lower, below) = across(place as i32 / side);
        let at = |x: i32, y: i32, part: usize| f32::from(from[(y * shorter + x) as usize][part]);

        *to = std::array::from_fn(|part| {
            let mixed = |one: f32, other: f32, share: f32| one + (other - one) * share;
            let above = mixed(at(left, upper, part), at(right, upper, part), aside);
            let under = mixed(at(left, lower, part), at(right, lower, part), aside);

            mixed(above, under, below).round() as u8
        });
    }

    square
}

fn rounded(mut square: Pixels) -> Pixels {
    const ROUND: f32 = 6.0 / SIDE;

    let side = square.size.width;
    let radius = side as f32 * ROUND;

    for (place, pixel) in square.bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let beyond = |at: i32| {
            let at = at as f32 + 0.5;

            (radius - at).max(at - (side as f32 - radius)).max(0.0)
        };
        let (across, down) = (beyond(place as i32 % side), beyond(place as i32 / side));

        let share = (radius - across.hypot(down) + 0.5).clamp(0.0, 1.0);

        if share < 1.0 {
            *pixel = pixel.map(|part| (f32::from(part) * share).round() as u8);
        }
    }

    square
}

#[cfg(test)]
mod tests {
    use std::{sync::mpsc::channel, time::Duration};

    use vde_picture::{Call, Headroom, Wanted};

    use super::{Side, Thumbs};
    use crate::scratch::Scratch;

    #[test]
    fn a_small_picture_is_a_square_with_round_corners() {
        let scratch = Scratch::new("thumbs");
        let path = scratch.picture("wide.png", (400, 200));

        let (says, heard) = channel();
        let thumbs = Thumbs::default();

        thumbs.begin(move |read| says.send(read).is_ok());
        thumbs.want([path.clone()].into_iter());

        let next = || heard.recv_timeout(Duration::from_secs(20)).unwrap();
        let read = next();
        let picture = read.picture.clone().unwrap();
        let alpha = |x: i32, y: i32| picture.bytes[((y * picture.size.width + x) * 4 + 3) as usize];

        assert_eq!(read.path, path);
        assert_eq!(picture.size.width, picture.size.height);
        assert_eq!(alpha(0, 0), 0);
        assert_eq!(alpha(picture.size.width / 2, picture.size.width / 2), 255);

        thumbs.turn(&path, Side::Right);
        thumbs.learn(read);

        assert!(thumbs.of(&path).is_none());

        thumbs.learn(next());

        assert!(thumbs.of(&path).is_some());
    }

    #[test]
    fn a_small_picture_of_one_with_colours_of_its_own_is_read_in_srgb() {
        let scratch = Scratch::new("wider-thumbs");
        let path = scratch.wider_picture("wider.png", (400, 200));
        let shown = vde_picture::seen(
            &path,
            Wanted {
                side: 2048,
                apart: 4096,
                with_the_large: false,
                with_colours: true,
                headroom: Headroom::NONE,
            },
            &Call::default(),
        )
        .unwrap();

        let (says, heard) = channel();
        let thumbs = Thumbs::default();

        thumbs.begin(move |read| says.send(read).is_ok());
        thumbs.see(&path, &shown.kept);

        assert!(shown.kept[0].colours().is_some());
        assert!(!thumbs.knows(&path));

        thumbs.learn(heard.recv_timeout(Duration::from_secs(20)).unwrap());

        assert_eq!(thumbs.of(&path).unwrap().colours(), None);
    }
}
