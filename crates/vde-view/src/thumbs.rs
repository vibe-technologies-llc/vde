use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque},
    ops::Deref,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
};

use parking_lot::{Condvar, Mutex};
use vde_core::{Picture, Pixels, Size, covering, scaled, with_round_corners};
use vde_picture::Side;

const HANDS: usize = 2;
pub const TALL: f32 = 40.0;
pub const NARROWEST: f32 = 0.72;
pub const WIDEST: f32 = 1.5;
pub const ROUND: f32 = 5.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cut {
    Strip,
    Album,
}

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

#[derive(Debug)]
pub struct Thumbs {
    cut: Cut,
    asked: Arc<(Mutex<Asked>, Condvar)>,
    known: RefCell<HashMap<PathBuf, Option<Picture>>>,
    learned: RefCell<VecDeque<PathBuf>>,
}

impl Cut {
    const fn most_kept(self) -> usize {
        match self {
            Self::Strip => 2000,
            Self::Album => 240,
        }
    }

    const fn tall(self) -> i32 {
        match self {
            Self::Strip => 2 * TALL as i32,
            Self::Album => 300,
        }
    }

    fn read(self, path: &Path) -> Option<Pixels> {
        const ENOUGH_FOR_THE_STRIP: u32 = 160;
        const ENOUGH_FOR_THE_ALBUM: u32 = 460;

        let whole = match self {
            Self::Strip => vde_picture::preview(path, ENOUGH_FOR_THE_STRIP, true)
                .or_else(|_| vde_picture::preview(path, ENOUGH_FOR_THE_STRIP, false)),
            Self::Album => vde_picture::preview(path, ENOUGH_FOR_THE_ALBUM, false),
        };

        whole.ok().map(|whole| self.made(&whole))
    }

    fn made<Held: Deref<Target = [u8]>>(self, whole: &Pixels<Held>) -> Pixels {
        let Size { width, height } = whole.size;

        let shape = width as f32 / height.max(1) as f32;
        let tall = self.tall().min(height).max(1);

        let sized = |shape: f32| Size {
            width: ((tall as f32 * shape).round() as i32).max(1),
            height: tall,
        };

        match self {
            Self::Strip => {
                let corner = ROUND * tall as f32 / TALL;

                with_round_corners(
                    covering(whole, sized(shape.clamp(NARROWEST, WIDEST))),
                    corner,
                )
            }

            Self::Album => scaled(whole, sized(shape)),
        }
    }
}

impl Thumbs {
    pub fn cut(cut: Cut) -> Self {
        Self {
            cut,
            asked: Arc::default(),
            known: RefCell::default(),
            learned: RefCell::default(),
        }
    }

    pub fn begin(&self, told: impl Fn(Read) -> bool + Clone + Send + 'static) {
        for _ in 0..HANDS {
            let (asked, told) = (Arc::clone(&self.asked), told.clone());

            let cut = self.cut;

            thread::spawn(move || work(cut, &asked, &told));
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

    pub fn wish(&self, path: &Path) {
        const MOST_AWAITED: usize = 80;

        if self.knows(path) {
            return;
        }

        let mut asked = self.asked.0.lock();

        if asked.in_hand.contains(path) || asked.wanted.iter().any(|wanted| wanted == path) {
            return;
        }

        asked.wanted.push(path.to_path_buf());

        let too_many = asked.wanted.len().saturating_sub(MOST_AWAITED);

        asked.wanted.drain(..too_many);
        drop(asked);
        self.asked.1.notify_one();
    }

    pub fn keeps_only(&self, most: usize) {
        let (mut known, mut learned) = (self.known.borrow_mut(), self.learned.borrow_mut());

        while known.len() > most {
            let Some(oldest) = learned.pop_front() else {
                break;
            };

            known.remove(&oldest);
        }
    }

    #[cfg(test)]
    pub fn awaits_nothing(&self) -> bool {
        let asked = self.asked.0.lock();

        asked.wanted.is_empty() && asked.in_hand.is_empty()
    }

    fn keep(&self, path: PathBuf, picture: Option<Picture>) {
        self.known.borrow_mut().insert(path.clone(), picture);

        {
            let mut learned = self.learned.borrow_mut();

            learned.retain(|learned| *learned != path);
            learned.push_back(path);
        }

        self.keeps_only(self.cut.most_kept());
    }

    pub fn learn(&self, read: Read) {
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
        self.keep(path, picture);
    }

    pub fn see(&self, path: &Path, halvings: &[Picture]) {
        if halvings.iter().any(|level| level.colours().is_some()) {
            self.read_next(path);
            return;
        }

        let small = halvings
            .iter()
            .rfind(|level| level.size.height >= self.cut.tall())
            .or_else(|| halvings.first());

        if let Some(small) = small {
            self.keep(path.to_path_buf(), Some(self.cut.made(small).into()));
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

fn work(cut: Cut, (asked, changed): &(Mutex<Asked>, Condvar), told: &impl Fn(Read) -> bool) {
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

        let picture = cut.read(&path).map(Picture::from);

        if !told(Read {
            path,
            picture,
            before,
        }) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::mpsc::channel, time::Duration};

    use vde_picture::{Call, Headroom, Wanted};

    use super::{Cut, Side, Thumbs};
    use crate::scratch::Scratch;

    #[test]
    fn a_small_picture_has_round_corners_and_is_no_wider_than_it_may_be() {
        let scratch = Scratch::new("thumbs");
        let path = scratch.picture("wide.png", (400, 200));

        let (says, heard) = channel();
        let thumbs = Thumbs::cut(Cut::Strip);

        thumbs.begin(move |read| says.send(read).is_ok());
        thumbs.want([path.clone()].into_iter());

        let next = || heard.recv_timeout(Duration::from_secs(20)).unwrap();
        let read = next();
        let picture = read.picture.clone().unwrap();
        let alpha = |x: i32, y: i32| picture.bytes[((y * picture.size.width + x) * 4 + 3) as usize];

        assert_eq!(read.path, path);
        assert_eq!((picture.size.width, picture.size.height), (120, 80));
        assert_eq!(alpha(0, 0), 0);
        assert_eq!(alpha(picture.size.width / 2, picture.size.height / 2), 255);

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
        let thumbs = Thumbs::cut(Cut::Strip);

        thumbs.begin(move |read| says.send(read).is_ok());
        thumbs.see(&path, &shown.kept);

        assert!(shown.kept[0].colours().is_some());
        assert!(!thumbs.knows(&path));

        thumbs.learn(heard.recv_timeout(Duration::from_secs(20)).unwrap());

        assert_eq!(thumbs.of(&path).unwrap().colours(), None);
    }

    #[test]
    fn a_preview_for_the_album_keeps_its_shape_and_only_the_latest_are_kept() {
        let scratch = Scratch::new("album-thumbs");
        let path = scratch.picture("wide.png", (900, 300));
        let (says, heard) = channel();
        let thumbs = Thumbs::cut(Cut::Album);

        thumbs.begin(move |read| says.send(read).is_ok());
        thumbs.wish(&path);
        thumbs.learn(heard.recv_timeout(Duration::from_secs(20)).unwrap());

        let size = thumbs.of(&path).unwrap().size;

        assert!((size.width as f32 / size.height as f32 - 3.0).abs() < 0.05);

        for at in 0..5 {
            thumbs.keep(scratch.at(&at.to_string()), None);
        }

        thumbs.keeps_only(2);

        assert!(!thumbs.knows(&path));
        assert!(thumbs.knows(&scratch.at("4")));
    }
}
