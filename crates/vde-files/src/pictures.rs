use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::Arc,
};

use vde_core::Picture;
pub use vde_programs::FINER;
use vde_programs::{DrawnIcons, Dress, Kinds, WantedIcon};
use vde_work::{Mounts, is_far_away};

use crate::{
    apart::{Apart, Next},
    previews::Source,
};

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
struct Kept {
    known: HashMap<Wanted, Option<Picture>>,
    drawn_last: HashMap<(PathBuf, i64), Wanted>,
    shown_first: HashMap<Wanted, bool>,
    previews: VecDeque<(Wanted, usize)>,
    bytes: usize,
}

#[derive(Debug, Default)]
pub struct Pictures {
    kept: RefCell<Kept>,
    icons: DrawnIcons,
    previews: Apart<Wanted>,
    wholes: Apart<Wanted>,
}

impl Wanted {
    fn subject(&self) -> Option<(PathBuf, i64)> {
        match self {
            Self::Icon { .. } => None,
            Self::Preview { path, changed, .. } => Some((path.clone(), *changed)),
        }
    }
}

impl Kept {
    fn meanwhile(&self, wanted: &Wanted) -> Option<Picture> {
        let last = self.drawn_last.get(&wanted.subject()?)?;

        self.known.get(last)?.clone()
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

impl Pictures {
    pub fn drawn_by(
        mimes: &Arc<Kinds>,
        told: impl Fn(Wanted, Made) -> bool + Clone + Send + 'static,
    ) -> Self {
        const MOST_HANDS_FOR_A_FILESYSTEM: usize = 3;
        const MOST_HANDS_FOR_THE_WHOLE: usize = 2;

        let (previews, wholes) = (told.clone(), told.clone());

        Self {
            icons: DrawnIcons::drawn_by(mimes, move |WantedIcon { name, side }, picture| {
                told(Wanted::Icon { name, side }, Made::Whole(picture))
            }),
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
        }
    }

    pub fn dress(&self, dress: Dress) {
        self.icons.dress(dress);
    }

    pub fn of(&self, wanted: Wanted) -> Option<Picture> {
        let path = match &wanted {
            Wanted::Icon { name, side } => {
                return self.icons.of(WantedIcon {
                    name: name.clone(),
                    side: *side,
                });
            }

            Wanted::Preview { path, .. } => path.clone(),
        };
        let mut kept = self.kept.borrow_mut();

        if let Some(picture) = kept.known.get(&wanted).cloned() {
            self.ask_for_the_whole(&mut kept, &wanted);
            return picture.or_else(|| kept.meanwhile(&wanted));
        }

        let meanwhile = kept.meanwhile(&wanted);

        kept.known.insert(wanted.clone(), None);

        if let Some(passed) = self.previews.ask(path, wanted) {
            kept.known.remove(&passed);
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
        if let Wanted::Icon { name, side } = wanted {
            let picture = match made {
                Made::First(picture) => Some(picture),
                Made::Whole(picture) => picture,
            };

            self.icons.learn(WantedIcon { name, side }, picture);
            return;
        }

        let mut kept = self.kept.borrow_mut();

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

        if let Some(picture) = &picture {
            let bytes = picture.bytes.len();

            if follows_a_first {
                kept.counts_anew(&wanted, bytes);
            } else {
                kept.counts(&wanted, bytes);
            }
        }

        if let Some(subject) = wanted.subject().filter(|_| picture.is_some()) {
            kept.drawn_last.insert(subject, wanted.clone());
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
