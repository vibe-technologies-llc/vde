use std::{
    env,
    ffi::OsStr,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use vde_programs::own_folder;
use vde_toolkit::Post;
use vde_work::{Asked, Choosing, Skips, Wanted, Watching, weighed};

use crate::{
    compress::{Compress, Said},
    remembered::Remembered,
    words,
};

#[derive(Clone, Debug, Default)]
pub(crate) struct Stop(Arc<AtomicBool>);

#[derive(Debug)]
pub(crate) struct Counting {
    pub number: u64,
    pub sources: Vec<PathBuf>,
    pub skips: Skips,
    pub stop: Stop,
}

impl Stop {
    pub(crate) fn stops(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl Watching for Stop {
    fn expect(&self, _: u64) {}

    fn advance(&self, _: u64) {}

    fn at(&self, _: &OsStr) {}

    fn is_stopped(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

impl Compress {
    pub fn begins<M: Send + 'static>(
        &mut self,
        post: Post<M>,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) {
        let counting = self.counting();

        thread::spawn(move || {
            let knows = Said::Knows(Arc::new(Remembered::read_now()), places());

            if post.send(says(knows)) {
                counting.counts(&post, says);
            }
        });
    }

    pub fn counts_anew<M: Send + 'static>(
        &mut self,
        post: Post<M>,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) {
        let counting = self.counting();

        thread::spawn(move || counting.counts(&post, says));
    }

    pub fn chooses_a_folder<M: Send + 'static>(
        &self,
        parent: Option<String>,
        post: Post<M>,
        says: impl Fn(Said) -> M + Copy + Send + 'static,
    ) {
        let choosing = Choosing {
            title: words::choose_folder().to_owned(),
            wanted: Wanted::Folders { several: false },
            folder: Some(self.into.clone()),
            parent,
            ..Choosing::default()
        };

        thread::spawn(move || {
            let chosen = choosing.put(&Asked::default()).ok().flatten();

            if let Some(into) = chosen.and_then(|chosen| chosen.paths.into_iter().next()) {
                post.send(says(Said::Into(into)));
            }
        });
    }
}

impl Counting {
    fn counts<M>(self, post: &Post<M>, says: impl Fn(Said) -> M + Copy + Send + 'static) {
        if let Ok(counted) = weighed(&self.sources, &self.skips, &self.stop) {
            post.send(says(Said::Counted(self.number, Arc::new(counted))));
        }
    }
}

fn places() -> Vec<PathBuf> {
    [
        own_folder("XDG_DESKTOP_DIR", "Desktop"),
        own_folder("XDG_DOCUMENTS_DIR", "Documents"),
        own_folder("XDG_DOWNLOAD_DIR", "Downloads"),
        env::home_dir(),
    ]
    .into_iter()
    .flatten()
    .filter(|path| path.is_dir())
    .collect()
}
