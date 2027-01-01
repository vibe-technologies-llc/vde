use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
    thread,
};

use parking_lot::{Condvar, Mutex};
use vde_core::{Picture, Rect, Size};
use vde_picture::{Call, Grid, Headroom, Seen, Side, Wanted};
use vde_toolkit::Piece;

const HANDS: usize = 2;
const LEAST_LONG: i32 = 2048;

#[derive(Clone, Debug)]
pub struct Shown {
    pub size: Size,
    pub is_see_through: bool,
    pub is_moving: bool,
    pub grid: Option<Grid>,
    pub is_only_looked_at: bool,
    pub follows_the_light: bool,
    pub lit_for: Headroom,
    pub halvings: Arc<[Picture]>,
}

#[derive(Clone, Debug)]
pub enum Held {
    Shown(Shown),
    Broken,
}

#[derive(Clone, Debug)]
pub enum Told {
    Held(PathBuf),
    Closer(PathBuf),
}

#[derive(Debug, PartialEq, Eq)]
enum Job {
    Whole(PathBuf),
    Small(PathBuf),
}

#[derive(Debug, Default)]
struct Plan {
    wanted: Vec<PathBuf>,
    held: HashMap<PathBuf, Held>,
    in_hand: HashMap<PathBuf, Call>,
    being_written: HashSet<PathBuf>,
    closer: Option<(PathBuf, Vec<Piece>)>,
    changes: u64,
    headroom: Headroom,
    is_over: bool,
}

#[derive(Debug, Default)]
pub struct Loader(Arc<(Mutex<Plan>, Condvar)>);

impl Shown {
    pub fn scale(&self) -> f32 {
        self.halvings.first().map_or(1.0, |largest| {
            largest.size.width as f32 / self.size.width.max(1) as f32
        })
    }

    pub fn piece(&self) -> Piece {
        Piece {
            at: Rect {
                origin: vde_core::Point::default(),
                size: self.size,
            },
            halvings: Arc::clone(&self.halvings),
        }
    }

    fn turned(&self, side: Side) -> Self {
        let halvings: Arc<[Picture]> = self
            .halvings
            .iter()
            .map(|level| side.turned(level))
            .collect();

        Self {
            size: Size {
                width: self.size.height,
                height: self.size.width,
            },
            grid: self.grid.map(|grid| grid.turned(side)),
            halvings,
            ..self.clone()
        }
    }

    fn is_lit_for(&self, headroom: Headroom) -> bool {
        !self.follows_the_light || self.lit_for == headroom
    }

    fn is_whole(&self) -> bool {
        self.halvings
            .first()
            .is_none_or(|largest| largest.size == self.size)
    }
}

impl Plan {
    fn next(&self) -> Option<Job> {
        let (shown, around) = self.wanted.split_first()?;
        let is_free = |path: &&PathBuf| {
            !self.in_hand.contains_key(*path) && !self.being_written.contains(*path)
        };
        let has_closer = |path: &Path| {
            self.closer
                .as_ref()
                .is_some_and(|(closer, _)| closer == path)
        };

        let wants_the_whole = match self.held.get(shown) {
            None => true,

            Some(Held::Shown(held)) => {
                !held.is_lit_for(self.headroom) || !held.is_whole() && !has_closer(shown)
            }

            Some(Held::Broken) => false,
        };

        if wants_the_whole && is_free(&shown) {
            return Some(Job::Whole(shown.clone()));
        }

        around
            .iter()
            .filter(is_free)
            .find(|path| !self.is_ready(path))
            .cloned()
            .map(Job::Small)
    }

    fn is_ready(&self, path: &Path) -> bool {
        match self.held.get(path) {
            None => false,
            Some(Held::Shown(held)) => held.is_lit_for(self.headroom),
            Some(Held::Broken) => true,
        }
    }

    fn calls_off(&self, is_off: impl Fn(&Path) -> bool) {
        for (path, call) in &self.in_hand {
            if is_off(path) {
                call.off();
            }
        }
    }

    fn wants(&self, path: &Path) -> bool {
        self.wanted.iter().any(|wanted| wanted == path)
    }

    fn shows(&self, path: &Path) -> bool {
        self.wanted.first().is_some_and(|shown| shown == path)
    }
}

impl Loader {
    pub fn begin(&self, told: impl Fn(Told) -> bool + Clone + Send + 'static) {
        for _ in 0..HANDS {
            let (plan, told) = (Arc::clone(&self.0), told.clone());

            thread::spawn(move || work(&plan, &told));
        }
    }

    pub fn want(&self, wanted: Vec<PathBuf>) {
        let (plan, changed) = &*self.0;
        let mut plan = plan.lock();

        plan.held.retain(|path, _| wanted.contains(path));

        if let Some((path, _)) = &plan.closer
            && wanted.first() != Some(path)
        {
            plan.closer = None;
        }

        plan.calls_off(|path| !wanted.iter().any(|wanted| wanted == path));
        plan.wanted = wanted;
        drop(plan);
        changed.notify_all();
    }

    pub fn is_lit(&self, headroom: Headroom) {
        let (plan, changed) = &*self.0;
        let mut plan = plan.lock();

        if std::mem::replace(&mut plan.headroom, headroom) == headroom {
            return;
        }

        if let Some((path, _)) = &plan.closer
            && !plan.is_ready(path)
        {
            plan.closer = None;
        }

        drop(plan);
        changed.notify_all();
    }

    pub fn forget(&self, path: &Path) {
        let (plan, changed) = &*self.0;
        let mut plan = plan.lock();

        plan.changes += 1;
        plan.calls_off(|in_hand| in_hand == path);
        plan.held.remove(path);
        plan.closer.take_if(|(closer, _)| closer == path);
        drop(plan);
        changed.notify_all();
    }

    pub fn is_being_turned(&self, path: &Path, side: Side) {
        let mut plan = self.0.0.lock();

        plan.changes += 1;
        plan.calls_off(|in_hand| in_hand == path);
        plan.being_written.insert(path.to_path_buf());
        plan.closer.take_if(|(closer, _)| closer == path);

        if let Some(Held::Shown(shown)) = plan.held.get_mut(path) {
            *shown = shown.turned(side);
        }
    }

    pub fn is_written(&self, path: &Path) {
        self.0.0.lock().being_written.remove(path);
        self.0.1.notify_all();
    }

    pub fn held(&self, path: &Path) -> Option<Held> {
        self.0.0.lock().held.get(path).cloned()
    }

    pub fn closer(&self, path: &Path) -> Option<Vec<Piece>> {
        self.0
            .0
            .lock()
            .closer
            .as_ref()
            .filter(|(closer, _)| closer == path)
            .map(|(_, pieces)| pieces.clone())
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        self.0.0.lock().is_over = true;
        self.0.1.notify_all();
    }
}

fn work(shared: &(Mutex<Plan>, Condvar), told: &impl Fn(Told) -> bool) {
    let (plan, changed) = shared;

    loop {
        let (job, before, headroom, call) = {
            let mut plan = plan.lock();

            loop {
                if plan.is_over {
                    return;
                }

                if let Some(job) = plan.next() {
                    let (Job::Whole(path) | Job::Small(path)) = &job;
                    let call = Call::default();

                    plan.in_hand.insert(path.clone(), call.clone());
                    break (job, plan.changes, plan.headroom, call);
                }

                changed.wait(&mut plan);
            }
        };

        let (Job::Whole(path) | Job::Small(path)) = &job;

        do_the(&job, path, before, headroom, &call, plan, told);
        plan.lock().in_hand.remove(path);
        changed.notify_all();
    }
}

fn do_the(
    job: &Job,
    path: &Path,
    before: u64,
    headroom: Headroom,
    call: &Call,
    plan: &Mutex<Plan>,
    told: &impl Fn(Told) -> bool,
) {
    const SIDE_OF_A_DRAWING: u32 = 2048;

    let wanted = Wanted {
        side: SIDE_OF_A_DRAWING,
        apart: 2 * LEAST_LONG,
        with_the_large: matches!(job, Job::Whole(_)),
        with_colours: true,
        headroom,
    };
    let Ok(Seen {
        size,
        large,
        kept,
        is_moving,
        grid,
        is_only_looked_at,
        follows_the_light,
    }) = vde_picture::seen(path, wanted, call)
    else {
        if !call.is_off() && hold(plan, path, before, Held::Broken) {
            told(Told::Held(path.to_path_buf()));
        }

        return;
    };

    let shown = Shown {
        size,
        is_see_through: kept.last().is_some_and(|smallest| !smallest.is_opaque()),
        is_moving,
        grid,
        is_only_looked_at,
        follows_the_light,
        lit_for: headroom,
        halvings: kept.iter().cloned().collect(),
    };
    let is_whole = shown.is_whole();
    let is_new = {
        let is_held = matches!(
            plan.lock().held.get(path),
            Some(Held::Shown(held)) if held.is_lit_for(headroom)
        );

        !is_held && hold(plan, path, before, Held::Shown(shown))
    };

    if is_new {
        told(Told::Held(path.to_path_buf()));
    }

    if is_whole || large.is_empty() || !plan.lock().shows(path) {
        return;
    }

    let levels: Vec<Picture> = large.into_iter().chain(kept.into_iter().take(1)).collect();
    let pieces = cut_up(&levels);
    let mut plan = plan.lock();

    if plan.shows(path) && plan.changes == before {
        plan.closer = Some((path.to_path_buf(), pieces));
        drop(plan);
        told(Told::Closer(path.to_path_buf()));
    }
}

fn hold(plan: &Mutex<Plan>, path: &Path, before: u64, held: Held) -> bool {
    let mut plan = plan.lock();

    let is_wanted = plan.wants(path) && plan.changes == before;

    if is_wanted {
        plan.held.insert(path.to_path_buf(), held);
    }

    is_wanted
}

fn cut_up(levels: &[Picture]) -> Vec<Piece> {
    const SIDE: i32 = 512;

    let whole = levels[0].size;
    let along = |length: i32| (0..length).step_by(SIDE as usize);

    along(whole.height)
        .flat_map(|y| along(whole.width).map(move |x| (x, y)))
        .map(|(x, y)| {
            let at = Rect::new(x, y, SIDE.min(whole.width - x), SIDE.min(whole.height - y));
            let halvings = levels
                .iter()
                .enumerate()
                .map(|(halved, level)| level.cut(halved_so_often(at, halved, level.size)))
                .collect();

            Piece { at, halvings }
        })
        .collect()
}

fn halved_so_often(at: Rect, halved: usize, within: Size) -> Rect {
    let (left, top) = (at.origin.x >> halved, at.origin.y >> halved);
    let up = |edge: i32| (edge + (1 << halved) - 1) >> halved;
    let (right, bottom) = (
        up(at.right()).min(within.width),
        up(at.bottom()).min(within.height),
    );

    Rect::new(left, top, right - left, bottom - top)
}

#[cfg(test)]
mod tests {
    use std::{
        env,
        os::fd::AsFd,
        path::{Path, PathBuf},
        process::Command,
        sync::{
            atomic::{AtomicUsize, Ordering},
            mpsc::{Receiver, channel},
        },
        thread,
        time::{Duration, Instant},
    };

    use vde_core::{Rect, Size, Written};
    use vde_picture::{Call, Coding, Format, Headroom, Playing, Side, Wanted};
    use vde_toolkit::render::Pages;

    use super::{Held, Job, LEAST_LONG, Loader, Plan, Told, cut_up};
    use crate::scratch::Scratch;

    const PATIENCE: Duration = Duration::from_secs(20);

    fn loader() -> (Loader, Receiver<Told>) {
        let (says, heard) = channel();

        let loader = Loader::default();

        loader.begin(move |told| says.send(told).is_ok());
        (loader, heard)
    }

    fn next(heard: &Receiver<Told>) -> Told {
        heard.recv_timeout(Duration::from_secs(20)).unwrap()
    }

    #[test]
    fn a_large_picture_is_there_small_first_and_then_piece_by_piece() {
        let scratch = Scratch::new("large");
        let path = scratch.picture("large.png", (2 * LEAST_LONG + 100, 700));

        let (loader, heard) = loader();

        loader.want(vec![path.clone()]);

        assert!(matches!(next(&heard), Told::Held(_)));

        let Some(Held::Shown(shown)) = loader.held(&path) else {
            panic!("nothing is shown");
        };

        assert_eq!(
            shown.size,
            Size {
                width: 2 * LEAST_LONG + 100,
                height: 700
            }
        );
        assert!((shown.scale() - 0.5).abs() < 0.001);
        assert!(!shown.is_see_through);

        assert!(matches!(next(&heard), Told::Closer(told) if told == path));

        let pieces = loader.closer(&path).unwrap();

        assert_eq!(pieces.len(), 9 * 2);
        assert_eq!(pieces[0].halvings.len(), 2);
        assert_eq!(pieces[0].halvings[0].size, pieces[0].at.size);
    }

    #[test]
    fn what_lies_beside_is_held_ready_and_let_go_when_it_is_far() {
        let scratch = Scratch::new("beside");
        let all: Vec<PathBuf> = ["a.png", "b.png", "c.png"]
            .map(|name| scratch.picture(name, (40, 30)))
            .into();

        let (loader, heard) = loader();

        loader.want(all[..2].to_vec());
        next(&heard);
        next(&heard);

        assert!(all[..2].iter().all(|path| loader.held(path).is_some()));

        loader.want(all[2..].to_vec());
        next(&heard);

        assert!(all[..2].iter().all(|path| loader.held(path).is_none()));
        assert!(loader.held(&all[2]).is_some());
        assert!(loader.closer(&all[2]).is_none());
    }

    #[test]
    fn a_picture_keeps_its_colours_when_it_is_cut_into_pieces_and_turned() {
        let scratch = Scratch::new("wider");
        let path = scratch.wider_picture("wider.png", (2 * LEAST_LONG + 100, 300));

        let (loader, heard) = loader();

        loader.want(vec![path.clone()]);
        next(&heard);
        next(&heard);

        let Some(Held::Shown(shown)) = loader.held(&path) else {
            panic!("nothing is shown");
        };
        let colours = shown.halvings[0].colours();
        let pieces = loader.closer(&path).unwrap();

        assert!(colours.is_some());
        assert!(
            pieces
                .iter()
                .flat_map(|piece| piece.halvings.iter())
                .all(|level| level.colours() == colours)
        );

        loader.is_being_turned(&path, Side::Right);

        let Some(Held::Shown(turned)) = loader.held(&path) else {
            panic!("nothing is shown");
        };

        assert!(
            turned
                .halvings
                .iter()
                .all(|level| level.colours() == colours)
        );
    }

    #[test]
    fn a_deep_picture_stays_deep_in_every_piece_and_when_it_is_turned() {
        const SIZE: (u32, u32) = (2 * LEAST_LONG as u32 + 100, 300);

        let scratch = Scratch::new("deep");
        let opaque = scratch.deep_picture("deep.png", SIZE);
        let clear = scratch.clear_deep_picture("clear.png", SIZE, |at| {
            [(at as u16).wrapping_mul(7), 0x8000]
        });

        for (path, is_see_through) in [(opaque, false), (clear, true)] {
            let (loader, heard) = loader();

            loader.want(vec![path.clone()]);
            next(&heard);
            next(&heard);

            let Some(Held::Shown(shown)) = loader.held(&path) else {
                panic!("nothing is shown");
            };
            let written = shown.halvings[0].written();
            let pieces = loader.closer(&path).unwrap();

            assert!(shown.halvings[0].is_deep());
            assert_eq!(shown.is_see_through, is_see_through);
            assert_eq!(matches!(written, Written::InHalfFloats(_)), is_see_through);
            assert!(
                pieces
                    .iter()
                    .flat_map(|piece| piece.halvings.iter())
                    .all(|level| level.written() == written)
            );

            loader.is_being_turned(&path, Side::Right);

            let Some(Held::Shown(turned)) = loader.held(&path) else {
                panic!("nothing is shown");
            };

            assert_eq!(turned.size.height, shown.size.width);
            assert!(
                turned
                    .halvings
                    .iter()
                    .all(|level| level.written() == written)
            );
        }
    }

    #[test]
    fn a_picture_with_a_gain_map_is_read_again_when_the_screen_has_another_light() {
        let scratch = Scratch::new("lit");
        let path = scratch.picture_with_a_map("phone.jpg", (40, 30));
        let plain = scratch.picture("plain.png", (40, 30));

        let (loader, heard) = loader();
        let is_deep = |path: &Path| match loader.held(path) {
            Some(Held::Shown(shown)) => shown.halvings[0].is_deep(),
            _ => panic!("nothing is shown"),
        };

        loader.want(vec![path.clone()]);
        next(&heard);

        assert!(!is_deep(&path));

        loader.is_lit(Headroom::of(4.0));
        next(&heard);

        assert!(is_deep(&path));

        loader.is_lit(Headroom::NONE);
        next(&heard);

        assert!(!is_deep(&path));

        loader.want(vec![plain]);
        next(&heard);
        loader.is_lit(Headroom::of(2.0));

        assert!(heard.recv_timeout(Duration::from_millis(300)).is_err());
    }

    #[test]
    fn what_is_no_picture_is_told_to_be_broken() {
        let scratch = Scratch::new("broken");
        let path = scratch.at("broken.png");

        std::fs::write(&path, "no picture").unwrap();

        let (loader, heard) = loader();

        loader.want(vec![path.clone()]);
        next(&heard);

        assert!(matches!(loader.held(&path), Some(Held::Broken)));
    }

    #[test]
    fn what_is_shown_comes_before_what_lies_beside_it() {
        let paths = ["a", "b", "c"].map(PathBuf::from);
        let mut plan = Plan {
            wanted: paths.to_vec(),
            ..Plan::default()
        };

        assert_eq!(plan.next(), Some(Job::Whole(paths[0].clone())));

        plan.in_hand.insert(paths[0].clone(), Call::default());

        assert_eq!(plan.next(), Some(Job::Small(paths[1].clone())));

        plan.held.insert(paths[1].clone(), Held::Broken);

        assert_eq!(plan.next(), Some(Job::Small(paths[2].clone())));
    }

    #[test]
    fn pieces_of_every_halving_lie_where_they_lie_in_the_whole() {
        let size = Size {
            width: 1301,
            height: 523,
        };
        let numbered = vde_core::Pixels {
            size,
            bytes: (0..size.height)
                .flat_map(|y| {
                    (0..size.width).flat_map(move |x| [(x / 8) as u8, (y / 8) as u8, 0, 255])
                })
                .collect(),
        };
        let levels = vde_picture::halvings(numbered);
        let pieces = cut_up(&levels[..3]);

        assert_eq!(pieces.len(), 3 * 2);

        for piece in &pieces {
            for (halved, part) in piece.halvings.iter().enumerate() {
                let (x, y) = (piece.at.origin.x >> halved, piece.at.origin.y >> halved);
                let level = &levels[halved];

                let at = ((y * level.size.width + x) * 4) as usize;

                assert_eq!(part.bytes[..4], level.bytes[at..at + 4]);
            }
        }
    }

    #[test]
    fn a_picture_is_turned_at_once_and_read_again_once_its_file_is_written() {
        let scratch = Scratch::new("turned");
        let path = scratch.picture("wide.png", (2 * LEAST_LONG + 100, 300));

        let (loader, heard) = loader();

        loader.want(vec![path.clone()]);
        next(&heard);
        next(&heard);

        loader.is_being_turned(&path, Side::Right);

        let Some(Held::Shown(shown)) = loader.held(&path) else {
            panic!("nothing is shown");
        };

        assert_eq!(shown.size.height, 2 * LEAST_LONG + 100);
        assert_eq!(shown.halvings[0].size.height, LEAST_LONG + 50);
        assert!(loader.closer(&path).is_none());

        vde_picture::turn_the_file(&path, Side::Right).unwrap();
        loader.is_written(&path);

        assert!(matches!(next(&heard), Told::Closer(_)));

        let pieces = loader.closer(&path).unwrap();
        let bottom = pieces.iter().map(|piece| piece.at.bottom()).max();

        assert_eq!(bottom, Some(2 * LEAST_LONG + 100));
    }

    #[test]
    #[ignore = "measures time and tells nothing in a debug build"]
    fn how_long_a_large_jpeg_takes_to_be_there() {
        how_long("large.jpg", (6000, 4000), Format::Jpeg);
    }

    #[test]
    #[ignore = "measures time and tells nothing in a debug build"]
    fn how_long_a_png_of_4k_takes_to_be_there() {
        how_long("4k.png", (3840, 2160), Format::Png);
    }

    #[test]
    #[ignore = "measures time and tells nothing in a debug build"]
    fn how_long_a_small_picture_takes_to_be_there() {
        how_long("small.jpg", (800, 600), Format::Jpeg);
    }

    #[test]
    fn what_a_process_of_its_own_shows_is_what_would_be_shown_here() {
        let scratch = Scratch::new("apart");
        let large = scratch.picture("large.png", (2 * LEAST_LONG + 100, 700));
        let small = scratch.picture("small.png", (90, 60));
        let moving = scratch.moving("moving.gif", 3);
        let wanted = |with_the_large| Wanted {
            side: 2048,
            apart: 2 * LEAST_LONG,
            with_the_large,
            with_colours: false,
            headroom: Headroom::NONE,
        };

        let here: Vec<_> = [&large, &small, &moving]
            .map(|path| vde_picture::seen(path, wanted(true), &Call::default()).unwrap())
            .into();

        vde_picture::makes_pictures_by(well_behaved, &Pages, PATIENCE);

        let (loader, heard) = loader();

        for (path, here) in [&large, &small, &moving].into_iter().zip(&here) {
            loader.want(vec![path.clone()]);
            next(&heard);

            let Some(Held::Shown(shown)) = loader.held(path) else {
                panic!("nothing is shown");
            };

            assert_eq!(shown.size, here.size);
            assert_eq!(shown.is_moving, here.is_moving);
            assert_eq!(shown.halvings.len(), here.kept.len());
            assert!(
                shown
                    .halvings
                    .iter()
                    .zip(&here.kept)
                    .all(|(apart, here)| apart.bytes == here.bytes)
            );
        }

        loader.want(vec![large.clone()]);
        next(&heard);
        next(&heard);

        let levels: Vec<_> = here[0]
            .large
            .iter()
            .chain(here[0].kept.iter().take(1))
            .cloned()
            .collect();
        let pieces = loader.closer(&large).unwrap();

        assert!(
            pieces
                .iter()
                .zip(cut_up(&levels))
                .all(|(apart, here)| apart.at == here.at
                    && apart.halvings[0].bytes == here.halvings[0].bytes)
        );

        assert_eq!(vde_picture::shot(&small).unwrap().size, Some((90, 60)));

        let cut = vde_picture::cut_out(&small, Rect::new(0, 0, 10, 8), Coding::Anew).unwrap();

        assert_eq!(
            vde_picture::decoded(&cut, 0).unwrap().size,
            Size {
                width: 10,
                height: 8
            }
        );

        vde_picture::turn_the_file(&small, Side::Right).unwrap();

        assert_eq!(vde_picture::shot(&small).unwrap().size, Some((60, 90)));

        let mut playing = Playing::open(&moving, true, &Call::default())
            .unwrap()
            .unwrap();

        assert!(playing.advance().unwrap().is_some());
        assert_eq!(playing.frame().unwrap()[0].bytes, here[2].kept[0].bytes);
    }

    #[test]
    fn after_one_that_crashes_hangs_or_lies_the_next_picture_is_shown() {
        let scratch = Scratch::new("badly");
        let paths: Vec<PathBuf> = ["a.png", "b.png", "c.png", "d.png"]
            .map(|name| scratch.picture(name, (40, 30)))
            .into();
        let lie = scratch.at("lie");
        let mut said = [0_u8; 32];

        said[0] = 1;
        said[4..8].copy_from_slice(&30_000_i32.to_ne_bytes());
        said[8..12].copy_from_slice(&30_000_i32.to_ne_bytes());
        std::fs::write(&lie, said).unwrap();

        let told = format!("cat {} >&0; exec sleep 30", lie.display());
        let started = AtomicUsize::new(0);

        vde_picture::makes_pictures_by(
            move || match started.fetch_add(1, Ordering::Relaxed) {
                0 => shell("kill -KILL $$"),
                1 => shell("exec sleep 30"),
                2 => shell(&told),
                _ => well_behaved(),
            },
            &Pages,
            Duration::from_secs(2),
        );

        let (loader, heard) = loader();

        for path in &paths[..3] {
            loader.want(vec![path.clone()]);
            next(&heard);

            assert!(matches!(loader.held(path), Some(Held::Broken)));
        }

        loader.want(vec![paths[3].clone()]);
        next(&heard);

        assert!(matches!(loader.held(&paths[3]), Some(Held::Shown(_))));
    }

    #[test]
    fn a_picture_that_is_stepped_past_is_called_off_and_is_not_told_to_be_broken() {
        let scratch = Scratch::new("past");
        let (slow, wanted) = (
            scratch.picture("slow.png", (40, 30)),
            scratch.picture("wanted.png", (40, 30)),
        );
        let started = AtomicUsize::new(0);

        vde_picture::makes_pictures_by(
            move || match started.fetch_add(1, Ordering::Relaxed) {
                0 => shell("exec sleep 60"),
                _ => well_behaved(),
            },
            &Pages,
            Duration::from_secs(50),
        );

        let (loader, heard) = loader();

        loader.want(vec![slow.clone()]);
        thread::sleep(Duration::from_millis(300));
        loader.want(vec![wanted.clone()]);

        assert!(matches!(next(&heard), Told::Held(path) if path == wanted));

        let began = Instant::now();

        loader.want(vec![slow.clone()]);

        assert!(matches!(next(&heard), Told::Held(path) if path == slow));
        assert!(began.elapsed() < Duration::from_secs(10));
        assert!(matches!(loader.held(&slow), Some(Held::Shown(_))));
    }

    fn shell(script: &str) -> Command {
        let mut program = Command::new("/bin/sh");

        program.args(["-c", script]);
        program
    }

    fn well_behaved() -> Command {
        let mut program = Command::new("/proc/self/exe");

        program.args([
            "--ignored",
            "--exact",
            "loading::tests::pictures_are_made_here_for_the_tests_above",
        ]);
        program
    }

    #[test]
    #[ignore = "only the tests above start it"]
    fn pictures_are_made_here_for_the_tests_above() {
        if std::os::unix::net::UnixStream::from(
            std::io::stdin().as_fd().try_clone_to_owned().unwrap(),
        )
        .local_addr()
        .is_ok()
        {
            vde_picture::made_until_left_by(&Pages).unwrap();
        }
    }

    fn how_long(name: &str, (width, height): (i32, i32), format: Format) {
        const ROUNDS: usize = 15;

        if env::var_os("VDE_VIEW_DECODES_HERE").is_none() {
            vde_picture::makes_pictures_by(well_behaved, &Pages, PATIENCE);
        }

        let scratch = Scratch::new(name);
        let path = scratch.at(name);

        std::fs::write(&path, format.encoded(&photo(width, height)).unwrap()).unwrap();

        let (mut held, mut closer) = (Vec::new(), Vec::new());

        vde_picture::warms_up();
        thread::sleep(Duration::from_millis(5));

        let began = Instant::now();

        vde_picture::shot(&path).unwrap();
        println!("{name} its size, before the window: {:?}", began.elapsed());

        for _ in 0..ROUNDS {
            let (loader, heard) = loader();
            let began = Instant::now();

            loader.want(vec![path.clone()]);
            next(&heard);
            held.push(began.elapsed());

            if width >= 2 * LEAST_LONG {
                next(&heard);
                closer.push(began.elapsed());
            }
        }

        for (what, mut times) in [("there", held), ("closer", closer)] {
            if let Some(first) = times.first().copied() {
                times.sort_unstable();
                println!(
                    "{name} {what}: first {first:?}, quickest {:?}, middle {:?}",
                    times[0],
                    times[times.len() / 2]
                );
            }
        }
    }

    fn photo(width: i32, height: i32) -> vde_core::Pixels {
        let bytes = (0..height)
            .flat_map(|y| {
                (0..width).flat_map(move |x| {
                    let grain = (x.wrapping_mul(7919) ^ y.wrapping_mul(104_729)) >> 3 & 15;

                    [
                        (x / 24 + grain) as u8,
                        (y / 16 + grain) as u8,
                        ((x + y) / 40 + grain) as u8,
                        255,
                    ]
                })
            })
            .collect();

        vde_core::Pixels {
            size: Size { width, height },
            bytes,
        }
    }
}
