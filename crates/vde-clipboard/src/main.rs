mod days;
mod deeds;
mod draw;
mod error;
mod history;
mod kept;
mod kind;
mod layout;
mod offering;
mod picker;
#[cfg(test)]
mod pictures;
mod pinned;
mod signs;
mod words;

use std::{
    process::ExitCode,
    sync::{
        Arc,
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use vde_emoji::Book;
use vde_programs::Kind;
use vde_toolkit::{
    Post, Ready,
    config::Settings,
    reached,
    wayland::{Choosing, Copied, Copies, Giver, Pasting, Summons},
};

use crate::{
    error::Result,
    history::{History, Message},
    kept::{Heard, Kept, Shelf},
    kind::Seen,
    picker::{OpensAt, Picker, Remembered},
    signs::{Finder, Signs},
};

type Looks = Arc<dyn Fn(&Copied) -> Option<Seen> + Send + Sync>;

pub trait Gives: Send {
    fn give(&self, copied: &Arc<Copied>);

    fn give_back(&self, copied: &Arc<Copied>) {
        self.give(copied);
    }

    fn give_nothing(&self);

    fn paste(&self, pasting: Pasting);

    fn insert(&self, text: &str, pasting: Pasting);
}

#[derive(Default)]
pub struct Keeper {
    pub shelf: Mutex<Shelf>,
    pub signs: Mutex<Signs>,
    finder: Mutex<Finder>,
    giver: Mutex<Option<Box<dyn Gives>>>,
    shown: Mutex<Option<Post<Message>>>,
    sought: Mutex<Option<SyncSender<Arc<Copied>>>>,
}

impl Gives for Giver {
    fn give(&self, copied: &Arc<Copied>) {
        Giver::give(self, copied);
    }

    fn give_back(&self, copied: &Arc<Copied>) {
        self.give_back_unless_another_is_there(copied);
    }

    fn give_nothing(&self) {
        Giver::give_nothing(self);
    }

    fn paste(&self, pasting: Pasting) {
        Giver::paste(self, pasting);
    }

    fn insert(&self, text: &str, pasting: Pasting) {
        Giver::insert(self, text, pasting);
    }
}

impl Keeper {
    pub fn give(&self, copied: &Arc<Copied>) {
        if let Some(giver) = &*self.giver.lock() {
            giver.give(copied);
        }
    }

    fn give_back(&self, copied: &Arc<Copied>) {
        if let Some(giver) = &*self.giver.lock() {
            giver.give_back(copied);
        }
    }

    pub fn paste(&self, pasting: Pasting) {
        if let Some(giver) = &*self.giver.lock() {
            giver.paste(pasting);
        }
    }

    pub fn insert(&self, text: &str, pasting: Pasting) {
        if let Some(giver) = &*self.giver.lock() {
            giver.insert(text, pasting);
        }
    }

    pub fn give_nothing(&self) {
        if let Some(giver) = &*self.giver.lock() {
            giver.give_nothing();
        }
    }

    fn looks_at_files(self: &Arc<Self>, looks: &Looks) {
        const HANDS: usize = 3;
        const MOST_WAITING: usize = 64;

        let (sought, taken) = sync_channel(MOST_WAITING);
        let taken = Arc::new(Mutex::new(taken));

        for _ in 0..HANDS {
            let (keeper, taken, looks) = (Arc::clone(self), Arc::clone(&taken), Arc::clone(looks));

            thread::spawn(move || keeper.pictures_what_is_sought(&taken, &looks));
        }

        *self.sought.lock() = Some(sought);
    }

    fn pictures_what_is_sought(&self, taken: &Mutex<Receiver<Arc<Copied>>>, looks: &Looks) {
        loop {
            let next = taken.lock().recv();
            let Ok(copied) = next else {
                return;
            };

            if !self.shelf.lock().holds(&copied) {
                continue;
            }

            let Some(picture) = looks(&copied) else {
                continue;
            };

            if self.shelf.lock().shows(&copied, picture) {
                self.tells_who_looks();
            }
        }
    }

    pub fn seeks_pictures(&self, of: &[Kept]) {
        if let Some(sought) = &*self.sought.lock() {
            for kept in of.iter().filter(|kept| kept.what.lacks_a_file_picture()) {
                let _ = sought.try_send(Arc::clone(&kept.copied));
            }
        }
    }

    fn hears(&self, heard: Heard, most: usize) -> Option<Arc<Copied>> {
        let new = match &heard {
            Heard::Copied(kept) => Some(kept.clone()),
            Heard::NotToBeKept | Heard::Gone => None,
        };
        let again = self.shelf.lock().hears(heard, most);

        if let Some(kept) = new {
            self.seeks_pictures(&[kept]);
        }

        again
    }

    pub fn is_looked_at(&self, by: Post<Message>) {
        *self.shown.lock() = Some(by);
    }

    fn tells_who_looks(&self) {
        self.shown
            .lock()
            .take_if(|shown| !shown.send(Message::ThereIsMore));
    }

    fn finds_the_signs(&self) {
        let kept = self.shelf.lock().all();
        let known = self.signs.lock().clone();

        let found = self.finder.lock().finds(&kept, &known);

        self.signs.lock().learn(found);
    }

    fn keeps(self: &Arc<Self>) -> Result<()> {
        let keeper = Arc::clone(self);
        let copies = Copies::heard(&reached()?, move |news, made_in| {
            let settings = Settings::load().unwrap_or_default().clipboard;
            let heard = Heard::of(news, made_in);

            offering::offers_to_download(&heard, &settings);

            if let Some(copied) = keeper.hears(heard, settings.keeps as usize) {
                keeper.give_back(&copied);
            }

            keeper.finds_the_signs();
            keeper.tells_who_looks();
        })?;

        *self.giver.lock() = Some(Box::new(copies.giver()));

        let last = self.shelf.lock().last();

        if let Some(copied) = last {
            self.give_back(&copied);
        }

        self.finds_the_signs();

        Ok(copies.go_on()?)
    }
}

fn pasting_into(app_id: &str) -> Pasting {
    let programs = vde_programs::all();
    let is_a_terminal = vde_programs::of_a_window(&programs, app_id)
        .is_some_and(|program| program.kind == Kind::Terminal);

    if is_a_terminal {
        Pasting::AsInATerminal
    } else {
        Pasting::Usual
    }
}

fn main() -> ExitCode {
    if let Some(made) = vde_picture::makes_pictures(&vde_toolkit::render::Pages) {
        return made;
    }

    vde_toolkit::config::speak();
    vde_core::outcome("vde-clipboard", done())
}

fn done() -> Result<()> {
    const UNTIL_ANOTHER_IS_THERE: Duration = Duration::from_millis(200);

    let keeper = Arc::<Keeper>::default();
    let keeps = Arc::clone(&keeper);
    let looks: Looks = Arc::new(kind::seen_of_the_file);

    keeper.looks_at_files(&looks);

    let kept = keeper.shelf.lock().all();

    keeper.seeks_pictures(&kept);

    thread::spawn(move || {
        loop {
            if let Err(error) = keeps.keeps() {
                eprintln!("vde-clipboard: what is copied is not kept for now: {error}");
            }

            thread::sleep(UNTIL_ANOTHER_IS_THERE);
        }
    });

    loop {
        match shown_when_asked(&keeper) {
            Err(error) if error.is_of_a_lost_connection() => {
                thread::sleep(UNTIL_ANOTHER_IS_THERE);
            }

            done => return done,
        }
    }
}

fn shown_when_asked(keeper: &Arc<Keeper>) -> Result<()> {
    let mut summons = Summons::awaited(&[Choosing::OfWhatWasCopied, Choosing::OfEmoji])?;
    let mut ready: Option<Ready> = None;
    let mut picks: Option<(Arc<Book>, Remembered)> = None;

    loop {
        let choosing = summons.wait()?;

        if ready.is_none() {
            ready = Some(Ready::new()?);
        }

        let Some(ready) = &ready else {
            continue;
        };
        let settings = ready.settings();
        let most = settings.clipboard.keeps as usize;

        if choosing == Choosing::OfEmoji {
            let language = vde_words::spoken();
            let (_, remembered) = picks
                .take_if(|(book, _)| book.language() != language)
                .unzip();

            let (book, remembered) = picks.get_or_insert_with(|| {
                (
                    Arc::new(Book::in_language(language)),
                    remembered.unwrap_or_else(Remembered::of_the_person),
                )
            });
            let over = summons.over();

            ready.run(Picker::new(
                Arc::clone(keeper),
                Arc::clone(book),
                remembered.clone(),
                (!over.is_empty()).then(|| pasting_into(over)),
                most,
                OpensAt::of(summons.caret(), summons.window(), summons.pointed()),
            ))?;
        } else {
            ready.run(History::new(
                Arc::clone(keeper),
                settings
                    .clipboard
                    .pastes
                    .then(|| pasting_into(summons.over())),
                most,
                summons.pointed(),
            ))?;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{Arc, mpsc::channel},
        thread,
        time::{Duration, Instant},
    };

    use parking_lot::Mutex;
    use vde_core::{Pixels, Size};
    use vde_toolkit::wayland::{Copied, News};

    use super::{Keeper, Looks};
    use crate::{
        kept::{Heard, Shelf},
        kind::{FILES, SMALL, Seen},
        pinned::Pinned,
    };

    fn file(path: &str) -> Arc<Copied> {
        Arc::new(Copied {
            kinds: vec![(FILES.to_owned(), format!("file://{path}").into_bytes())],
        })
    }

    fn heard(copied: &Arc<Copied>) -> Heard {
        Heard::of(News::Copied(Arc::clone(copied)), None)
    }

    #[test]
    fn a_file_on_a_drive_that_does_not_answer_holds_up_nothing_that_is_copied() {
        const PATIENCE: Duration = Duration::from_secs(5);

        let keeper = Arc::<Keeper>::default();
        let (answers, answered) = channel::<()>();
        let answered = Mutex::new(answered);
        let looks: Looks = Arc::new(move |_| {
            let _ = answered.lock().recv();
            let small = Pixels::clear(SMALL);
            let large = Pixels::clear(Size {
                width: 4,
                height: 4,
            });

            Some(Seen {
                small: small.into(),
                large: large.into(),
            })
        });

        *keeper.shelf.lock() = Shelf::with(Pinned::nowhere());
        keeper.looks_at_files(&looks);

        let (far, near) = (file("/far/film.mkv"), file("/near/film.mkv"));
        let began = Instant::now();

        keeper.hears(heard(&far), 25);
        keeper.hears(heard(&near), 25);

        let kept = keeper.shelf.lock().all();

        assert!(began.elapsed() < Duration::from_secs(1));
        assert_eq!(kept.len(), 2);
        assert!(kept.iter().all(|kept| kept.what.seen().is_none()));

        drop(answers);

        while !keeper
            .shelf
            .lock()
            .all()
            .iter()
            .all(|kept| kept.what.seen().is_some())
        {
            assert!(began.elapsed() < PATIENCE, "a picture never came");

            thread::sleep(Duration::from_millis(10));
        }

        keeper.hears(heard(&far), 25);

        assert!(keeper.shelf.lock().all()[0].what.seen().is_some());
    }
}
