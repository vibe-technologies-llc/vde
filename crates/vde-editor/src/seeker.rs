use std::{
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{Sender, channel},
    },
    thread,
};

use vde_toolkit::{
    document::{Needle, Rope, Tally},
    widgets::TabId,
};

use crate::marks::{Edges, Spread};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sought {
    Next { from: usize },
    Previous { before: usize },
    Tally { at: usize },
    Everywhere { with: String },
}

#[derive(Clone, Debug)]
pub struct Request {
    pub number: u64,
    pub tab: TabId,
    pub text: Rope,
    pub needle: Needle,
    pub sought: Sought,
}

#[derive(Clone, Debug)]
pub enum Answer {
    Found {
        range: Option<Range<usize>>,
        tally: Tally,
        edges: Edges,
    },
    Replaced {
        before: Rope,
        after: Rope,
        count: usize,
    },
}

#[derive(Debug)]
pub struct Seeker {
    requests: Sender<Request>,
    wanted: Arc<AtomicU64>,
}

impl Request {
    pub fn answered(&self, stops: &dyn Fn() -> bool) -> Option<Answer> {
        let (text, needle) = (&self.text, &self.needle);

        let (range, at) = match &self.sought {
            Sought::Next { from } => (needle.after(text, *from, stops), None),
            Sought::Previous { before } => (needle.before(text, *before, stops), None),
            Sought::Tally { at } => (None, Some(*at)),

            Sought::Everywhere { with } => {
                let (after, count) = needle.replaced_everywhere(text, with, stops)?;

                return Some(Answer::Replaced {
                    before: text.clone(),
                    after,
                    count,
                });
            }
        };
        let at = at.unwrap_or_else(|| range.as_ref().map_or(0, |range| range.start));
        let mut spread = Spread::over(text);

        let tally = needle.tally_of_each(text, at, stops, |found| spread.holds(found))?;

        Some(Answer::Found {
            range,
            tally,
            edges: spread.edges(text, None).collect(),
        })
    }
}

impl Seeker {
    pub fn started(answered: impl Fn(TabId, u64, Answer) + Send + 'static) -> Self {
        let (requests, asked) = channel::<Request>();
        let wanted = Arc::new(AtomicU64::new(0));
        let latest = Arc::clone(&wanted);

        thread::spawn(move || {
            while let Ok(first) = asked.recv() {
                let request = asked.try_iter().last().unwrap_or(first);
                let stops = || latest.load(Ordering::Relaxed) != request.number;

                if let Some(answer) = request.answered(&stops) {
                    answered(request.tab, request.number, answer);
                }
            }
        });

        Self { requests, wanted }
    }

    pub fn ask(&self, request: Request) -> bool {
        self.wanted.store(request.number, Ordering::Relaxed);
        self.requests.send(request).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::mpsc::channel, time::Duration};

    use vde_toolkit::{
        document::{Needle, Rope},
        widgets::TabId,
    };

    use super::{Answer, Request, Seeker, Sought};

    #[test]
    fn what_is_asked_for_is_searched_for_on_another_thread() {
        let (tells, told) = channel();
        let seeker = Seeker::started(move |_, number, answer| {
            let _ = tells.send((number, answer));
        });
        let asked = seeker.ask(Request {
            number: 7,
            tab: TabId::another(),
            text: Rope::from("one two one"),
            needle: Needle::of("one", false).unwrap(),
            sought: Sought::Next { from: 1 },
        });

        assert!(asked);

        let (number, answer) = told.recv_timeout(Duration::from_secs(5)).unwrap();

        assert_eq!(number, 7);
        assert!(matches!(
            answer,
            Answer::Found { range: Some(range), tally, .. }
                if range == (8..11) && tally.count == 2 && tally.place == Some(2)
        ));
    }
}
