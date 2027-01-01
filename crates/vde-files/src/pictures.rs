use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    thread,
};

use parking_lot::{Condvar, Mutex};
use vde_core::{Picture, Pixels, Size};
use vde_programs::{Dress, FOLDER, Mimes, Shelf};
use vde_work::{Mounts, is_far_away};

use crate::{
    apart::{Apart, Next},
    files::Kinds,
    previews::Source,
};

pub const FINER: u32 = 2;

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum Wanted {
    Icon {
        name: String,
        side: u32,
    },
    Preview {
        path: PathBuf,
        changed: i64,
        side: u32,
        from: Source,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Made {
    First(Picture),
    Whole(Option<Picture>),
}

#[derive(Debug, Default)]
struct Asked {
    icons: Vec<Wanted>,
    dress: Dress,
    is_over: bool,
}

#[derive(Debug, Default)]
struct Asks(Arc<(Mutex<Asked>, Condvar)>);

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
enum Subject {
    Icon(String),
    Preview(PathBuf, i64),
}

#[derive(Debug, Default)]
struct Kept {
    known: HashMap<Wanted, Option<Picture>>,
    drawn_last: HashMap<Subject, Wanted>,
    shown_first: HashMap<Wanted, bool>,
    on_their_way: HashSet<Wanted>,
    previews: VecDeque<(Wanted, usize)>,
    bytes: usize,
}

#[derive(Debug, Default)]
pub struct Pictures {
    kept: RefCell<Kept>,
    asked: Asks,
    previews: Apart<Wanted>,
    wholes: Apart<Wanted>,
}

impl Wanted {
    fn subject(&self) -> Subject {
        match self {
            Self::Icon { name, .. } => Subject::Icon(name.clone()),
            Self::Preview { path, changed, .. } => Subject::Preview(path.clone(), *changed),
        }
    }
}

impl Kept {
    fn meanwhile(&self, wanted: &Wanted) -> Option<Picture> {
        let last = self.drawn_last.get(&wanted.subject())?;

        self.known.get(last)?.clone()
    }

    fn nothing_yet(&self, wanted: &Wanted) -> Option<Picture> {
        static UNSEEN: OnceLock<Picture> = OnceLock::new();
        const SIZE: Size = Size {
            width: 1,
            height: 1,
        };

        self.on_their_way
            .contains(wanted)
            .then(|| UNSEEN.get_or_init(|| Pixels::clear(SIZE).into()).clone())
    }

    fn counts_anew(&mut self, wanted: &Wanted, bytes: usize) {
        let held = self.previews.iter_mut().rev().find(|(of, _)| of == wanted);

        match held {
            Some((_, held)) => {
                self.bytes = self.bytes - *held + bytes;
                *held = bytes;
            }

            None => self.counts(wanted, bytes),
        }
    }

    fn counts(&mut self, wanted: &Wanted, bytes: usize) {
        self.previews.push_back((wanted.clone(), bytes));
        self.bytes += bytes;
    }

    fn make_room(&mut self) {
        const MOST_BYTES: usize = 192 << 20;

        while self.bytes > MOST_BYTES
            && let Some((oldest, bytes)) = self.previews.pop_front()
        {
            self.known.remove(&oldest);
            self.shown_first.remove(&oldest);
            self.bytes -= bytes;
        }
    }
}

impl Drop for Asks {
    fn drop(&mut self) {
        self.0.0.lock().is_over = true;
        self.0.1.notify_all();
    }
}

impl Pictures {
    pub fn drawn_by(
        mimes: &Arc<Kinds>,
        told: impl Fn(Wanted, Made) -> bool + Clone + Send + 'static,
    ) -> Self {
        const MOST_HANDS_FOR_A_FILESYSTEM: usize = 3;
        const MOST_HANDS_FOR_THE_WHOLE: usize = 2;

        let (previews, wholes) = (told.clone(), told.clone());

        let pictures = Self {
            previews: Apart::worked(
                MOST_HANDS_FOR_A_FILESYSTEM,
                Next::Newest,
                Mounts::looked_up,
                move |path, wanted: Wanted| {
                    let made = previewed_first(path, &wanted);

                    previews(wanted, made)
                },
            ),
            wholes: Apart::worked(
                MOST_HANDS_FOR_THE_WHOLE,
                Next::Newest,
                Mounts::looked_up,
                move |path, wanted: Wanted| {
                    let made = Made::Whole(previewed(path, &wanted));

                    wholes(wanted, made)
                },
            ),
            ..Self::default()
        };
        let (asked, mimes) = (Arc::clone(&pictures.asked.0), Arc::clone(mimes));

        thread::spawn(move || draw_icons(&asked, &mimes, &told));
        pictures
    }

    pub fn dress(&self, dress: Dress) {
        let mut asked = self.asked.0.0.lock();

        if asked.dress != dress {
            asked.dress = dress;

            let mut kept = self.kept.borrow_mut();

            kept.known
                .retain(|wanted, _| matches!(wanted, Wanted::Preview { .. }));
            kept.drawn_last
                .retain(|subject, _| matches!(subject, Subject::Preview(..)));
            kept.on_their_way.clear();
        }
    }

    pub fn of(&self, wanted: Wanted) -> Option<Picture> {
        let mut kept = self.kept.borrow_mut();

        if let Some(picture) = kept.known.get(&wanted).cloned() {
            self.ask_for_the_whole(&mut kept, &wanted);
            return picture
                .or_else(|| kept.meanwhile(&wanted))
                .or_else(|| kept.nothing_yet(&wanted));
        }

        if matches!(wanted, Wanted::Icon { .. }) {
            kept.on_their_way.insert(wanted.clone());
        }

        let meanwhile = kept
            .meanwhile(&wanted)
            .or_else(|| kept.nothing_yet(&wanted));

        kept.known.insert(wanted.clone(), None);

        match &wanted {
            Wanted::Icon { .. } => {
                self.asked.0.0.lock().icons.push(wanted);
                self.asked.0.1.notify_one();
            }

            Wanted::Preview { path, .. } => {
                if let Some(passed) = self.previews.ask(path.clone(), wanted) {
                    kept.known.remove(&passed);
                }
            }
        }

        meanwhile
    }

    fn ask_for_the_whole(&self, kept: &mut Kept, wanted: &Wanted) {
        let Wanted::Preview { path, .. } = wanted else {
            return;
        };
        let Some(is_asked) = kept
            .shown_first
            .get_mut(wanted)
            .filter(|is_asked| !**is_asked)
        else {
            return;
        };

        *is_asked = true;

        if let Some(passed) = self.wholes.ask(path.clone(), wanted.clone())
            && let Some(is_asked) = kept.shown_first.get_mut(&passed)
        {
            *is_asked = false;
        }
    }

    pub fn learn(&self, wanted: Wanted, made: Made) {
        let mut kept = self.kept.borrow_mut();

        kept.on_their_way.remove(&wanted);

        let (picture, follows_a_first) = match made {
            Made::First(picture) => {
                kept.shown_first.insert(wanted.clone(), false);
                (Some(picture), false)
            }

            Made::Whole(picture) => {
                let follows_a_first = kept.shown_first.remove(&wanted).is_some();

                if follows_a_first && picture.is_none() {
                    return;
                }

                (picture, follows_a_first)
            }
        };

        if let (Wanted::Preview { .. }, Some(picture)) = (&wanted, &picture) {
            let bytes = picture.bytes.len();

            if follows_a_first {
                kept.counts_anew(&wanted, bytes);
            } else {
                kept.counts(&wanted, bytes);
            }
        }

        if picture.is_some() {
            kept.drawn_last.insert(wanted.subject(), wanted.clone());
        }

        kept.known.insert(wanted, picture);
        kept.make_room();
    }

    pub fn forget_what_waits(&self) {
        let (passed, wholes) = (self.previews.forget(), self.wholes.forget());
        let mut kept = self.kept.borrow_mut();

        for wanted in passed {
            kept.known.remove(&wanted);
        }

        for wanted in wholes {
            if let Some(is_asked) = kept.shown_first.get_mut(&wanted) {
                *is_asked = false;
            }
        }
    }
}

fn draw_icons(
    asked: &(Mutex<Asked>, Condvar),
    mimes: &Mimes,
    told: &impl Fn(Wanted, Made) -> bool,
) {
    let mut icons = Shelf::default();

    loop {
        let (wanted, dress) = {
            let mut asking = asked.0.lock();

            loop {
                if asking.is_over {
                    return;
                }

                if let Some(wanted) = asking.icons.pop() {
                    break (wanted, asking.dress.clone());
                }

                asked.1.wait(&mut asking);
            }
        };

        let picture = match &wanted {
            Wanted::Icon { name, side } => {
                let icons = icons.icons(&dress);

                names_of(name, mimes)
                    .iter()
                    .find_map(|name| icons.drawn_for(None, name, &[*side / FINER, *side]))
            }

            Wanted::Preview { .. } => None,
        };

        if !told(wanted, Made::Whole(picture)) {
            return;
        }
    }
}

fn names_of(name: &str, mimes: &Mimes) -> Vec<String> {
    if name == FOLDER {
        vec!["folder".to_owned(), "inode-directory".to_owned()]
    } else if name.contains('/') && !name.starts_with('/') {
        mimes.icons_of(name)
    } else {
        vec![name.to_owned()]
    }
}

fn previewed_first(path: &Path, wanted: &Wanted) -> Made {
    let first = match wanted {
        Wanted::Preview { side, from, .. } => from.first_preview_of(path, *side, is_far_away),
        Wanted::Icon { .. } => None,
    };

    first.map_or_else(|| Made::Whole(previewed(path, wanted)), Made::First)
}

fn previewed(path: &Path, wanted: &Wanted) -> Option<Picture> {
    let Wanted::Preview {
        changed,
        side,
        from,
        ..
    } = wanted
    else {
        return None;
    };

    from.preview_of(path, *changed, *side, is_far_away)
}

#[cfg(test)]
mod tests {
    use std::{
        env,
        fs::{self, File},
        path::PathBuf,
        process,
        sync::{Arc, mpsc::channel},
        time::Duration,
    };

    use vde_core::{Pixels, Size};
    use vde_picture::Format;
    use vde_programs::Dress;

    use super::{Made, Pictures, Wanted};
    use crate::previews::Source;

    fn noise(side: i32) -> Pixels {
        let mut state = 1_u32;
        let mut pixels = Pixels::clear(Size {
            width: side,
            height: side,
        });

        for byte in &mut pixels.bytes {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *byte = (state >> 24) as u8;
        }

        pixels
    }

    fn preview(changed: i64) -> Wanted {
        Wanted::Preview {
            path: PathBuf::from("/a"),
            changed,
            side: 1,
            from: Source::Itself,
        }
    }

    #[test]
    fn a_preview_that_is_asked_for_is_made_and_told() {
        const PATIENCE: Duration = Duration::from_secs(10);

        let path = env::temp_dir().join(format!("vde-files-told-{}", process::id()));

        vde_picture::write_a_png(&noise(16), File::create(&path).unwrap()).unwrap();

        let (sender, told) = channel();
        let pictures = Pictures::drawn_by(&Arc::default(), move |wanted, made| {
            sender.send((wanted, made)).is_ok()
        });
        let wanted = Wanted::Preview {
            path: path.clone(),
            changed: 1,
            side: 8,
            from: Source::Itself,
        };

        assert_eq!(pictures.of(wanted.clone()), None);

        let (what, made) = told.recv_timeout(PATIENCE).unwrap();

        fs::remove_file(&path).unwrap();
        pictures.learn(what, made);

        assert_eq!(pictures.of(wanted).unwrap().size.width, 8);
    }

    fn one_colour((width, height): (i32, i32), colour: [u8; 4]) -> Vec<u8> {
        let pixels = Pixels {
            size: Size { width, height },
            bytes: colour.repeat((width * height) as usize),
        };

        Format::Jpeg.encoded(&pixels).unwrap()
    }

    fn with_a_small_one(whole: &[u8], small: &[u8]) -> Vec<u8> {
        const SMALL_AT: u32 = 8 + 6 + 2 + 2 * 12 + 4;

        let tag = |number: u16, value: u32| {
            [
                &number.to_le_bytes()[..],
                &4_u16.to_le_bytes(),
                &1_u32.to_le_bytes(),
                &value.to_le_bytes(),
            ]
            .concat()
        };
        let exif = [
            &b"Exif\0\0II*\0"[..],
            &8_u32.to_le_bytes(),
            &0_u16.to_le_bytes(),
            &14_u32.to_le_bytes(),
            &2_u16.to_le_bytes(),
            &tag(0x0201, SMALL_AT),
            &tag(0x0202, small.len() as u32),
            &[0; 4],
            small,
        ]
        .concat();
        let length = (exif.len() as u16 + 2).to_be_bytes();

        [&whole[..2], &[0xff, 0xe1], &length, &exif, &whole[2..]].concat()
    }

    #[test]
    fn the_small_picture_a_camera_wrote_is_shown_until_the_whole_one_is_drawn() {
        const PATIENCE: Duration = Duration::from_secs(10);
        const BLUE: [u8; 4] = [255, 0, 0, 255];
        const RED: [u8; 4] = [0, 0, 255, 255];

        let path = env::temp_dir().join(format!("vde-files-first-{}", process::id()));
        let bytes = with_a_small_one(&one_colour((640, 480), BLUE), &one_colour((160, 120), RED));

        fs::write(&path, bytes).unwrap();

        let (sender, told) = channel();
        let pictures = Pictures::drawn_by(&Arc::default(), move |wanted, made| {
            sender.send((wanted, made)).is_ok()
        });
        let wanted = Wanted::Preview {
            path: path.clone(),
            changed: 1,
            side: 256,
            from: Source::Itself,
        };

        let shown = || {
            let picture = pictures.of(wanted.clone()).unwrap();

            (picture.size.width, picture.bytes[0] > 128)
        };
        let learns_what_is_told = || {
            let (what, made) = told.recv_timeout(PATIENCE).unwrap();

            pictures.learn(what, made);
        };

        assert_eq!(pictures.of(wanted.clone()), None);

        learns_what_is_told();

        assert_eq!(shown(), (160, false));

        learns_what_is_told();
        fs::remove_file(&path).unwrap();

        assert_eq!(shown(), (256, true));
        assert!(told.try_recv().is_err());
    }

    #[test]
    fn the_whole_picture_is_asked_for_once_and_anew_after_what_waits_was_dropped() {
        let pictures = Pictures::default();
        let small = || {
            Pixels::clear(Size {
                width: 2,
                height: 2,
            })
        };

        pictures.learn(preview(1), Made::First(small().into()));

        assert!(pictures.of(preview(1)).is_some());
        assert!(pictures.of(preview(1)).is_some());
        assert_eq!(pictures.wholes.forget().len(), 1);

        pictures.learn(preview(2), Made::First(small().into()));
        pictures.of(preview(2));
        pictures.forget_what_waits();
        pictures.of(preview(2));

        assert_eq!(pictures.wholes.forget().len(), 1);

        pictures.learn(preview(2), Made::Whole(None));

        assert!(pictures.of(preview(2)).is_some());
        assert!(pictures.wholes.forget().is_empty());
    }

    #[test]
    fn a_whole_picture_takes_the_room_of_the_small_one_it_follows() {
        let pictures = Pictures::default();
        let of = |side| {
            Pixels::clear(Size {
                width: side,
                height: side,
            })
        };

        pictures.learn(preview(1), Made::First(of(2).into()));
        pictures.learn(preview(1), Made::Whole(Some(of(8).into())));

        let kept = pictures.kept.borrow();

        assert_eq!(kept.previews.len(), 1);
        assert_eq!(kept.bytes, 8 * 8 * 4);
    }

    #[test]
    fn a_picture_is_asked_for_once_and_kept_until_the_theme_changes() {
        let pictures = Pictures::default();
        let icon = Wanted::Icon {
            name: "folder".to_owned(),
            side: 1,
        };
        let drawn = Pixels::clear(Size {
            width: 2,
            height: 2,
        });
        let width = |wanted| pictures.of(wanted).map(|picture| picture.size.width);

        assert_eq!(width(icon.clone()), Some(1));
        assert_eq!(width(icon.clone()), Some(1));
        assert_eq!(pictures.asked.0.0.lock().icons.len(), 1);

        pictures.learn(icon.clone(), Made::Whole(Some(drawn.into())));

        assert_eq!(width(icon.clone()), Some(2));

        pictures.dress(Dress {
            theme: Some("other".to_owned()),
            ..Dress::default()
        });

        assert_eq!(width(icon), Some(1));
    }

    #[test]
    fn the_place_of_an_icon_stays_empty_until_it_is_known_that_there_is_none() {
        let pictures = Pictures::default();
        let icon = Wanted::Icon {
            name: "nobody-has-this".to_owned(),
            side: 32,
        };

        assert!(pictures.of(icon.clone()).is_some());

        pictures.learn(icon.clone(), Made::Whole(None));

        assert_eq!(pictures.of(icon), None);
    }

    #[test]
    fn an_icon_wanted_at_a_new_size_is_shown_at_the_old_one_until_it_is_drawn() {
        let pictures = Pictures::default();
        let icon = |side| Wanted::Icon {
            name: "folder".to_owned(),
            side,
        };
        let drawn = |side| {
            Pixels::clear(Size {
                width: side,
                height: side,
            })
            .into()
        };
        let width = |wanted| pictures.of(wanted).map(|picture| picture.size.width);

        assert_eq!(width(icon(4)), Some(1));

        pictures.learn(icon(4), Made::Whole(Some(drawn(4))));

        assert_eq!(width(icon(2)), Some(4));
        assert_eq!(width(icon(2)), Some(4));
        assert_eq!(pictures.asked.0.0.lock().icons.len(), 2);

        pictures.learn(icon(2), Made::Whole(Some(drawn(2))));

        assert_eq!(width(icon(2)), Some(2));
    }

    #[test]
    fn the_oldest_previews_make_room_for_new_ones() {
        let pictures = Pictures::default();
        let large = Size {
            width: 5000,
            height: 5000,
        };

        for changed in 0..3 {
            pictures.learn(
                preview(changed),
                Made::Whole(Some(Pixels::clear(large).into())),
            );
        }

        assert_eq!(pictures.of(preview(0)), None);
        assert!(pictures.of(preview(1)).is_some());
        assert!(pictures.of(preview(2)).is_some());
    }
}
