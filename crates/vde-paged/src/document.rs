use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{self, Read},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use parking_lot::{Condvar, Mutex};
use vde_apart::Poured;
use vde_core::{Picture, Pixels, Size};
use zeroize::Zeroizing;

use crate::{
    error::Trouble,
    said::{Beginning, Chapter, Cut, Job, Opened, Said, Seek, Told, Words, framed, hears},
    seeking::{Hit, Needle},
    serving::{PAGES, PATIENCE},
};

const STRIKES_UNTIL_A_PAGE_IS_BROKEN: u8 = 2;

#[derive(Clone, Debug)]
pub enum Numbered {
    Locked,
    Unreadable(Trouble),
    Opened(Arc<Opened>),
    Chapters(Arc<Vec<Chapter>>),
    Drawn(u64, Cut, Picture),
    Words(u64, u32, Arc<Words>),
    Found {
        number: u64,
        page: u32,
        hits: Vec<Hit>,
    },
    Broken(u32),
}

type Tells = dyn Fn(Numbered) + Send + Sync;

#[derive(Debug, Default)]
struct Wishes {
    jobs: Vec<Job>,
    heard: u64,
    seek: Option<Arc<Sought>>,
    sought: HashSet<u32>,
    password: Option<Zeroizing<String>>,
    has_other_jobs: bool,
    has_another_seek: bool,
    has_another_password: bool,
    strikes: HashMap<u32, u8>,
    pages: u32,
    told: u64,
    is_over: bool,
    life: u64,
    is_alive: bool,
}

#[derive(Debug)]
struct Sought {
    number: u64,
    needle: Needle,
    from: u32,
}

#[derive(Debug, Default)]
struct Line {
    wishes: Mutex<Wishes>,
    has_news: Condvar,
    now: Mutex<Option<Arc<Poured>>>,
}

#[derive(Debug)]
pub struct Document {
    line: Arc<Line>,
}

struct Asleep<'a> {
    from: &'a Poured,
    until: Option<Instant>,
}

impl Read for Asleep<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let patience = self
            .until
            .map(|until| until.saturating_duration_since(Instant::now()));

        self.from
            .read_asleep(into, patience)
            .map_err(io::Error::other)
    }
}

impl Drop for Document {
    fn drop(&mut self) {
        self.line.wishes.lock().is_over = true;
        self.line.has_news.notify_all();

        if let Some(poured) = self.line.now.lock().as_ref() {
            poured.ends();
        }
    }
}

impl Document {
    pub fn opened(file: File, hands: u8, tells: impl Fn(Numbered) + Send + Sync + 'static) -> Self {
        let line = Arc::new(Line::default());
        let of_the_thread = Arc::clone(&line);

        thread::spawn(move || of_the_thread.lives(&file, hands, &tells));

        Self { line }
    }

    pub fn unlock(&self, password: &str) {
        let mut wishes = self.line.wishes.lock();

        wishes.password = Some(Zeroizing::new(password.to_owned()));
        wishes.has_another_password = true;
        drop(wishes);
        self.line.has_news.notify_all();
    }

    pub fn wants(&self, heard: u64, jobs: Vec<Job>) {
        let mut wishes = self.line.wishes.lock();

        wishes.jobs = jobs;
        wishes.heard = heard;
        wishes.has_other_jobs = true;
        drop(wishes);
        self.line.has_news.notify_all();
    }

    pub fn seeks(&self, number: u64, needle: Needle, from: u32) {
        self.seeks_or_not(Some(Sought {
            number,
            needle,
            from,
        }));
    }

    pub fn seeks_no_more(&self) {
        self.seeks_or_not(None);
    }

    fn seeks_or_not(&self, seek: Option<Sought>) {
        let mut wishes = self.line.wishes.lock();

        wishes.seek = seek.map(Arc::new);
        wishes.sought.clear();
        wishes.has_another_seek = true;
        drop(wishes);
        self.line.has_news.notify_all();
    }
}

impl Wishes {
    fn is_struck(&self, page: u32) -> bool {
        self.strikes.contains_key(&page)
    }

    fn is_broken(&self, page: u32) -> bool {
        self.strikes
            .get(&page)
            .is_some_and(|strikes| *strikes >= STRIKES_UNTIL_A_PAGE_IS_BROKEN)
    }

    fn jobs_to_say(&self) -> Vec<Job> {
        let sound: Vec<Job> = self
            .jobs
            .iter()
            .filter(|job| !self.is_struck(job.page()))
            .copied()
            .collect();

        if !sound.is_empty() {
            return sound;
        }

        self.jobs
            .iter()
            .find(|job| !self.is_broken(job.page()))
            .copied()
            .into_iter()
            .collect()
    }

    fn pages_to_seek_in(&self, from: u32) -> Vec<u32> {
        let from = from.min(self.pages);

        (from..self.pages)
            .chain(0..from)
            .filter(|page| !self.is_struck(*page) && !self.sought.contains(page))
            .collect()
    }

    fn next_said(&mut self, before: u64) -> Option<Said> {
        if std::mem::take(&mut self.has_another_password) {
            return self.password.clone().map(Said::Unlock);
        }

        if self.pages == 0 {
            return None;
        }

        if std::mem::take(&mut self.has_other_jobs) {
            return Some(Said::Wants {
                heard: self.heard.saturating_sub(before),
                jobs: self.jobs_to_say(),
            });
        }

        if std::mem::take(&mut self.has_another_seek) {
            let seek = self.seek.as_ref().map(|sought| Seek {
                number: sought.number,
                needle: sought.needle.clone(),
                pages: self.pages_to_seek_in(sought.from),
            });

            return Some(Said::Seeks(seek));
        }

        None
    }

    fn is_answered(&mut self, job: Job) -> u64 {
        self.told += 1;
        self.jobs.retain(|known| *known != job);

        let only_struck_ones_are_left =
            !self.jobs.is_empty() && self.jobs.iter().all(|job| self.is_struck(job.page()));

        self.has_other_jobs |= only_struck_ones_are_left;
        self.told
    }
}

impl Line {
    fn lives(&self, file: &File, hands: u8, tells: &Tells) {
        loop {
            let (password, before) = {
                let mut wishes = self.wishes.lock();

                if wishes.is_over {
                    return;
                }

                wishes.life += 1;
                wishes.is_alive = true;
                wishes.has_another_password = false;
                wishes.has_other_jobs = true;
                wishes.has_another_seek = wishes.seek.is_some();
                (wishes.password.clone().unwrap_or_default(), wishes.told)
            };

            let begun = postcard::to_stdvec(&Beginning { hands, password }).map(Zeroizing::new);
            let pours = if cfg!(test) {
                vde_apart::poured_shut_in
            } else {
                vde_apart::poured
            };
            let started = begun.ok().and_then(|begun| {
                let file = file.try_clone().ok()?;

                pours(&PAGES, &[file], None, &begun).ok()
            });
            let Some(started) = started.map(Arc::new) else {
                tells(Numbered::Unreadable(Trouble::Broke));
                return;
            };

            *self.now.lock() = Some(Arc::clone(&started));

            let mut under_way = Vec::new();

            let has_ended_well = thread::scope(|scope| {
                scope.spawn(|| self.speaks(&started, before));

                let has_ended_well = self.listens(&started, &mut under_way, tells);

                started.ends();
                self.wishes.lock().is_alive = false;
                self.has_news.notify_all();
                has_ended_well
            });

            *self.now.lock() = None;

            if has_ended_well || !self.goes_on_after(&under_way, tells) {
                return;
            }
        }
    }

    fn goes_on_after(&self, under_way: &[(u32, Instant)], tells: &Tells) -> bool {
        let mut wishes = self.wishes.lock();

        if wishes.is_over {
            return false;
        }

        if wishes.pages == 0 || under_way.is_empty() {
            drop(wishes);
            tells(Numbered::Unreadable(Trouble::Broke));
            return false;
        }

        let pages: HashSet<u32> = under_way.iter().map(|(page, _)| *page).collect();
        let mut broken = Vec::new();

        for page in pages {
            let strikes = wishes.strikes.entry(page).or_default();

            *strikes += 1;

            if *strikes >= STRIKES_UNTIL_A_PAGE_IS_BROKEN {
                broken.push(page);
            }
        }

        wishes.jobs.retain(|job| !broken.contains(&job.page()));
        drop(wishes);

        for page in broken {
            tells(Numbered::Broken(page));
        }

        true
    }

    fn speaks(&self, to: &Poured, before: u64) {
        loop {
            let said = {
                let mut wishes = self.wishes.lock();

                loop {
                    if wishes.is_over || !wishes.is_alive {
                        return;
                    }

                    if let Some(said) = wishes.next_said(before) {
                        break said;
                    }

                    self.has_news.wait(&mut wishes);
                }
            };
            let is_called_off = || {
                let wishes = self.wishes.lock();

                wishes.is_over || !wishes.is_alive
            };

            let is_said =
                framed(&said, 0).is_ok_and(|said| to.feeds(&said, &is_called_off).is_ok());

            if !is_said {
                to.ends();
                return;
            }
        }
    }

    fn listens(&self, from: &Poured, under_way: &mut Vec<(u32, Instant)>, tells: &Tells) -> bool {
        const FOR_LARGE_FILES: Duration = Duration::from_secs(60);

        let mut is_opened = false;
        let mut waits_for_a_person = false;

        loop {
            let until = if waits_for_a_person {
                None
            } else if is_opened {
                under_way.iter().map(|(_, until)| *until).min()
            } else {
                Some(Instant::now() + FOR_LARGE_FILES)
            };
            let mut heard_from = Asleep { from, until };

            let Ok(Some((told, body))) = hears::<Told>(&mut heard_from) else {
                return false;
            };
            let is_drawn = matches!(told, Told::Drawn(_));

            if body > 0 && !is_drawn {
                return false;
            }

            waits_for_a_person = false;

            match told {
                Told::Locked => {
                    if is_opened {
                        return false;
                    }

                    waits_for_a_person = true;
                    tells(Numbered::Locked);
                }

                Told::Unreadable(trouble) => {
                    tells(Numbered::Unreadable(trouble));
                    return true;
                }

                Told::Opened(opened) => {
                    if is_opened || !self.takes_the_sizes(opened, tells) {
                        return false;
                    }

                    is_opened = true;
                    self.has_news.notify_all();
                }

                Told::Chapters(chapters) => tells(Numbered::Chapters(Arc::new(chapters))),

                Told::Begun(job) => under_way.push((job.page(), Instant::now() + PATIENCE)),

                Told::Sought { page, .. } => under_way.push((page, Instant::now() + PATIENCE)),

                Told::Drawn(cut) => {
                    if !cut.can_be_drawn() || body as usize != cut.bytes() {
                        return false;
                    }

                    let mut bytes = vec![0; cut.bytes()];

                    if heard_from.read_exact(&mut bytes).is_err() {
                        return false;
                    }

                    let picture = Picture::from(Pixels {
                        size: Size {
                            width: cut.size.0.cast_signed(),
                            height: cut.size.1.cast_signed(),
                        },
                        bytes,
                    });
                    let number = self.is_answered(Job::Draw(cut), under_way);

                    tells(Numbered::Drawn(number, cut, picture));
                }

                Told::Words(page, words) => {
                    let number = self.is_answered(Job::Words(page), under_way);

                    tells(Numbered::Words(number, page, Arc::new(words)));
                }

                Told::Found { number, page, hits } => {
                    is_done_with(page, under_way);

                    let mut wishes = self.wishes.lock();

                    let is_awaited = wishes
                        .seek
                        .as_ref()
                        .is_some_and(|sought| sought.number == number);

                    if is_awaited {
                        wishes.sought.insert(page);
                        drop(wishes);
                        tells(Numbered::Found { number, page, hits });
                    }
                }
            }
        }
    }

    fn takes_the_sizes(&self, mut opened: Opened, tells: &Tells) -> bool {
        const LARGEST: f32 = 200_000.0;

        for (width, height) in &mut opened.sizes {
            for side in [width, height] {
                *side = if side.is_finite() {
                    side.clamp(1.0, LARGEST)
                } else {
                    1.0
                };
            }
        }

        let Ok(pages) = u32::try_from(opened.sizes.len()) else {
            return false;
        };
        let mut wishes = self.wishes.lock();

        let is_known_already = wishes.pages > 0;

        if pages == 0 || (is_known_already && wishes.pages != pages) {
            return false;
        }

        wishes.pages = pages;
        drop(wishes);

        if !is_known_already {
            tells(Numbered::Opened(Arc::new(opened)));
        }

        true
    }

    fn is_answered(&self, job: Job, under_way: &mut Vec<(u32, Instant)>) -> u64 {
        is_done_with(job.page(), under_way);

        let mut wishes = self.wishes.lock();

        let number = wishes.is_answered(job);
        let has_more_to_say = wishes.has_other_jobs;

        drop(wishes);

        if has_more_to_say {
            self.has_news.notify_all();
        }

        number
    }
}

fn is_done_with(page: u32, under_way: &mut Vec<(u32, Instant)>) {
    if let Some(place) = under_way.iter().position(|(known, _)| *known == page) {
        under_way.swap_remove(place);
    }
}
