use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread,
    time::Duration,
};

use parking_lot::MutexGuard;
use vde_vt::{SearchOptions, Searching, Terminal};

use crate::shell::Shell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    Matches { count: usize, place: Option<usize> },
    NoPattern,
}

pub struct Request {
    pub number: u64,
    pub shell: Arc<Shell>,
    pub sought: String,
    pub options: SearchOptions,
    pub is_renewed: bool,
}

pub struct Searcher {
    requests: Sender<Request>,
    wanted: Arc<AtomicU64>,
}

impl Found {
    pub fn in_the(terminal: &Terminal) -> Self {
        Self::Matches {
            count: terminal.matches().len(),
            place: terminal.place_of_the_match(),
        }
    }
}

impl Request {
    fn answered(&self, is_wanted: impl Fn() -> bool) -> Option<Found> {
        let mut searching = if self.options.minds_case {
            Searching::with(&self.sought, self.options)
        } else if self.options.is_regex {
            Searching::with(&format!("(?i){}", self.sought), self.options)
        } else {
            Searching::with(&self.sought.to_lowercase(), self.options)
        };

        if !searching.is_valid() {
            let mut terminal = self.shell.terminal();

            return is_wanted().then(|| {
                terminal.stop_searching();
                Found::NoPattern
            });
        }

        loop {
            let mut terminal = self.shell.terminal();

            if !is_wanted() {
                return None;
            }

            if !terminal.search_a_piece(&mut searching) && !searching.has_unmatched_lines() {
                if self.is_renewed {
                    terminal.renew_matches(searching);
                } else {
                    terminal.take_matches(searching);
                }

                return Some(Found::in_the(&terminal));
            }

            MutexGuard::unlock_fair(terminal);
            searching.match_lines(&is_wanted);
        }
    }
}

impl Searcher {
    pub fn started(found: impl Fn(u64, Found) + Send + 'static) -> Self {
        let (requests, asked) = channel::<Request>();
        let wanted = Arc::new(AtomicU64::new(0));
        let latest = Arc::clone(&wanted);

        thread::spawn(move || {
            while let Ok(first) = asked.recv() {
                let Some(request) = settled(first, &asked) else {
                    return;
                };
                let answer = request.answered(|| latest.load(Ordering::SeqCst) == request.number);

                if let Some(answer) = answer {
                    found(request.number, answer);
                }
            }
        });

        Self { requests, wanted }
    }

    pub fn ask(&self, request: Request) {
        self.wanted.store(request.number, Ordering::SeqCst);

        if self.requests.send(request).is_err() {
            eprintln!("vde-terminal: nothing searches any more");
        }
    }

    pub fn stop(&self) {
        self.wanted.store(0, Ordering::SeqCst);
    }
}

impl Drop for Searcher {
    fn drop(&mut self) {
        self.stop();
    }
}

fn settled(first: Request, asked: &Receiver<Request>) -> Option<Request> {
    const BETWEEN_RENEWALS: Duration = Duration::from_millis(200);

    let mut request = asked.try_iter().last().unwrap_or(first);

    while request.is_renewed {
        match asked.recv_timeout(BETWEEN_RENEWALS) {
            Ok(later) => request = later,
            Err(RecvTimeoutError::Timeout) => break,
            Err(RecvTimeoutError::Disconnected) => return None,
        }
    }

    Some(request)
}
