use std::{
    collections::{HashMap, VecDeque},
    fs::File,
    io::{self, Read, Seek as _, SeekFrom},
    sync::{Arc, OnceLock},
    thread,
    time::Duration,
};

use hayro::{
    RenderCache,
    hayro_interpret::InterpreterCache,
    hayro_syntax::{DecryptionError, LoadPdfError, Pdf},
};
use parking_lot::{Condvar, Mutex};
use vde_apart::{Handed, Pourer};
use zeroize::Zeroizing;

use crate::{
    drawing::drawn,
    error::Trouble,
    leading::{Leads, title_of},
    said::{Beginning, Job, Opened, Said, Seek, Spot, Tint, Told, Words, hears, tells},
    wording::{letters_of, pictures_of},
};

pub(crate) const PATIENCE: Duration = Duration::from_secs(20);
const MOST_BYTES: u64 = 1 << 30;
const STACK: usize = 32 << 20;

pub static PAGES: Pourer = Pourer {
    asked: "--reads-pages",
    prepares: || {},
    pours: serves,
    patience: PATIENCE,
};

#[derive(Default)]
struct Waiting {
    jobs: VecDeque<Job>,
    under_way: Vec<Job>,
    answered: VecDeque<(u64, Job)>,
    seek: Option<Arc<Seek>>,
    sought: usize,
    is_over: bool,
}

#[derive(Default)]
struct Desk {
    waiting: Mutex<Waiting>,
    has_news: Condvar,
}

enum Task {
    Job(Job),
    Seek(Arc<Seek>, u32),
}

struct Mouth {
    out: Mutex<(File, u64)>,
}

struct Known<'a> {
    pdf: &'a Pdf,
    leads: OnceLock<Leads<'a>>,
    pictures: Mutex<HashMap<u32, Arc<Vec<Spot>>>>,
    texts: Vec<OnceLock<String>>,
}

impl Mouth {
    fn tells(&self, told: &Told, body: &[u8]) -> io::Result<()> {
        tells(&mut self.out.lock().0, told, body)
    }

    fn answers(&self, told: &Told, body: &[u8], job: Job, desk: &Desk) -> io::Result<()> {
        let mut out = self.out.lock();

        out.1 += 1;

        let number = out.1;

        tells(&mut out.0, told, body)?;
        desk.is_answered(job, number);
        Ok(())
    }
}

impl Waiting {
    fn is_known(&self, job: &Job) -> bool {
        self.under_way.contains(job) || self.answered.iter().any(|(_, known)| known == job)
    }

    fn next(&mut self) -> Option<Task> {
        if let Some(job) = self.jobs.pop_front() {
            self.under_way.push(job);
            return Some(Task::Job(job));
        }

        let seek = self.seek.clone()?;
        let page = seek.pages.get(self.sought).copied();

        self.sought += 1;

        if page.is_none() {
            self.seek = None;
        }

        Some(Task::Seek(seek, page?))
    }
}

impl Desk {
    fn hears(&self, said: Said) {
        let mut waiting = self.waiting.lock();

        match said {
            Said::Unlock(_) => {}

            Said::Wants { heard, jobs } => {
                waiting.answered.retain(|(number, _)| *number > heard);

                let jobs = jobs
                    .into_iter()
                    .filter(|job| !waiting.is_known(job))
                    .collect();

                waiting.jobs = jobs;
            }

            Said::Seeks(seek) => {
                waiting.seek = seek.map(Arc::new);
                waiting.sought = 0;
            }
        }

        drop(waiting);
        self.has_news.notify_all();
    }

    fn is_answered(&self, job: Job, number: u64) {
        let mut waiting = self.waiting.lock();

        waiting.under_way.retain(|known| *known != job);
        waiting.answered.push_back((number, job));
    }

    fn next(&self) -> Option<Task> {
        let mut waiting = self.waiting.lock();

        loop {
            if waiting.is_over {
                return None;
            }

            if let Some(task) = waiting.next() {
                return Some(task);
            }

            self.has_news.wait(&mut waiting);
        }
    }

    fn is_over(&self) {
        self.waiting.lock().is_over = true;
        self.has_news.notify_all();
    }
}

impl<'a> Known<'a> {
    fn of(pdf: &'a Pdf) -> Self {
        Self {
            pdf,
            leads: OnceLock::new(),
            pictures: Mutex::default(),
            texts: pdf.pages().iter().map(|_| OnceLock::new()).collect(),
        }
    }

    fn leads(&self) -> &Leads<'a> {
        self.leads.get_or_init(|| Leads::of(self.pdf))
    }

    fn pictures_of(&self, page: u32) -> Arc<Vec<Spot>> {
        if let Some(known) = self.pictures.lock().get(&page) {
            return Arc::clone(known);
        }

        let found = self
            .pdf
            .pages()
            .get(page as usize)
            .map(|shown| pictures_of(shown, &InterpreterCache::new()))
            .unwrap_or_default();
        let found = Arc::new(found);

        self.pictures.lock().insert(page, Arc::clone(&found));
        found
    }
}

fn serves(handed: Handed) -> io::Result<()> {
    let Handed {
        mut read,
        said,
        mut fed,
        out,
        ..
    } = handed;
    let begun: Beginning = postcard::from_bytes(&said).map_err(io::Error::other)?;
    let file = read.pop().ok_or(io::ErrorKind::InvalidInput)?;
    let mouth = Mouth {
        out: Mutex::new((out, 0)),
    };

    let bytes = match whole(file)? {
        Ok(bytes) => Arc::new(bytes),
        Err(trouble) => return mouth.tells(&Told::Unreadable(trouble), &[]),
    };
    let Some(pdf) = opened(&bytes, begun.password, &mut fed, &mouth)? else {
        return Ok(());
    };
    let known = Known::of(&pdf);

    mouth.tells(
        &Told::Opened(Opened {
            title: title_of(&pdf),
            sizes: pdf
                .pages()
                .iter()
                .map(|page| page.render_dimensions())
                .collect(),
        }),
        &[],
    )?;

    let desk = Desk::default();

    thread::scope(|scope| {
        for _ in 0..begun.hands.clamp(1, 16) {
            thread::Builder::new()
                .stack_size(STACK)
                .spawn_scoped(scope, || {
                    if works(&known, &desk, &mouth).is_err() {
                        desk.is_over();
                    }
                })?;
        }

        thread::Builder::new()
            .stack_size(STACK)
            .spawn_scoped(scope, || {
                let _ = mouth.tells(&Told::Chapters(known.leads().chapters()), &[]);
            })?;

        while let Ok(Some((said, _))) = hears::<Said>(&mut fed) {
            desk.hears(said);
        }

        desk.is_over();
        Ok(())
    })
}

fn whole(mut file: File) -> io::Result<Result<Vec<u8>, Trouble>> {
    let length = file.seek(SeekFrom::End(0))?;

    if length > MOST_BYTES {
        return Ok(Err(Trouble::TooLarge {
            bytes: length,
            most: MOST_BYTES,
        }));
    }

    let mut bytes = Vec::with_capacity(length as usize + 1);

    file.rewind()?;
    file.take(MOST_BYTES).read_to_end(&mut bytes)?;
    Ok(Ok(bytes))
}

fn opened(
    bytes: &Arc<Vec<u8>>,
    mut password: Zeroizing<String>,
    fed: &mut File,
    mouth: &Mouth,
) -> io::Result<Option<Pdf>> {
    loop {
        let trouble = match Pdf::new_with_password(Arc::clone(bytes), &password) {
            Ok(pdf) if pdf.pages().is_empty() => Trouble::WithoutPages,
            Ok(pdf) => return Ok(Some(pdf)),

            Err(LoadPdfError::Decryption(DecryptionError::PasswordProtected)) => {
                mouth.tells(&Told::Locked, &[])?;

                match hears::<Said>(fed)? {
                    Some((Said::Unlock(tried), _)) => password = tried,
                    Some(_) => {}
                    None => return Ok(None),
                }

                continue;
            }

            Err(LoadPdfError::Decryption(_)) => Trouble::LockedInAnUnknownWay,
            Err(LoadPdfError::Invalid) => Trouble::Damaged,
        };

        mouth.tells(&Told::Unreadable(trouble), &[])?;
        return Ok(None);
    }
}

fn works<'a>(known: &Known<'a>, desk: &Desk, mouth: &Mouth) -> io::Result<()> {
    const UNTIL_WHAT_IS_KEPT_IS_LET_GO: u32 = 400;

    let mut cache = RenderCache::new();
    let mut wording = InterpreterCache::new();
    let mut done = 0_u32;

    while let Some(task) = desk.next() {
        done += 1;

        if done.is_multiple_of(UNTIL_WHAT_IS_KEPT_IS_LET_GO) {
            cache = RenderCache::new();
            wording = InterpreterCache::new();
        }

        match task {
            Task::Job(job) => {
                mouth.tells(&Told::Begun(job), &[])?;
                answers(known, job, (&cache, &wording), desk, mouth)?;
            }

            Task::Seek(seek, page) => {
                let (number, place) = (seek.number, page as usize);

                mouth.tells(&Told::Sought { number, page }, &[])?;

                let text = known.texts.get(place).map(|text| {
                    text.get_or_init(|| {
                        known
                            .pdf
                            .pages()
                            .get(place)
                            .map(|page| letters_of(page, &wording))
                            .unwrap_or_default()
                            .iter()
                            .map(|letter| letter.letter)
                            .collect()
                    })
                });
                let hits = text
                    .map(|text| seek.needle.hits_in(text.chars()))
                    .unwrap_or_default();

                mouth.tells(&Told::Found { number, page, hits }, &[])?;
            }
        }
    }

    Ok(())
}

fn answers<'a>(
    known: &Known<'a>,
    job: Job,
    (cache, wording): (&RenderCache<'a>, &InterpreterCache<'a>),
    desk: &Desk,
    mouth: &Mouth,
) -> io::Result<()> {
    let page = known
        .pdf
        .pages()
        .get(job.page() as usize)
        .ok_or(io::ErrorKind::InvalidInput)?;

    match job {
        Job::Draw(cut) => {
            if !cut.can_be_drawn() {
                return Err(io::ErrorKind::InvalidInput.into());
            }

            let pictures = if cut.tint == Tint::AsWritten {
                Arc::default()
            } else {
                known.pictures_of(cut.page)
            };

            mouth.answers(
                &Told::Drawn(cut),
                &drawn(page, cache, &cut, &pictures),
                job,
                desk,
            )
        }

        Job::Words(number) => {
            let words = Words {
                letters: letters_of(page, wording),
                links: known.leads().links_of(page),
            };

            mouth.answers(&Told::Words(number, words), &[], job, desk)
        }
    }
}
