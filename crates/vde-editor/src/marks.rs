use std::{
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{Sender, channel},
    },
    thread,
};

use parking_lot::Mutex;
use vde_toolkit::{
    Between, EdgeMark, LineTint, Moved, Noted, Notes, Noting,
    document::{Differing, Former, Rope, Selection, Snapshot},
    syntax::Colouring,
    widgets::TabId,
};

use crate::words;

const PARTS_OF_THE_EDGE: usize = 300;

pub type Edges = Arc<[EdgeMark]>;
type Slot = Arc<Mutex<Option<Marks>>>;

#[derive(Clone, Debug)]
pub struct Marks {
    number: u64,
    former: Arc<Former>,
    text: Rope,
    differs: Arc<[Differing]>,
    noted: Arc<[Noted]>,
    edges: Edges,
}

#[derive(Clone, Debug)]
pub struct Comparing {
    pub tab: TabId,
    number: u64,
    former: Arc<Former>,
    text: Rope,
    shown: Notes,
    is_told_anyway: bool,
    slot: Slot,
}

#[derive(Clone, Debug)]
pub struct Theirs {
    former: Arc<Former>,
    colouring: Option<Colouring>,
}

#[derive(Clone, Debug)]
pub struct Beside {
    pub between: Arc<Between>,
    pub tints: Arc<[(Range<usize>, LineTint)]>,
}

#[derive(Debug, Default)]
pub struct Watched {
    former: Option<Arc<Former>>,
    theirs: Option<Theirs>,
    beside: Option<Beside>,
    marks: Option<Marks>,
    moved: Option<Moved>,
    asked: Option<(Arc<Former>, Rope)>,
    number: u64,
    slot: Slot,
}

#[derive(Debug)]
pub struct Comparer {
    asks: Sender<Comparing>,
    wanted: Arc<AtomicU64>,
}

#[derive(Debug)]
pub struct Spread {
    length: usize,
    first_of_each: Vec<Option<usize>>,
}

impl Comparing {
    pub fn done(self, stops: &dyn Fn() -> bool) -> bool {
        let Some(differs) = self.former.differs_from(&self.text, stops) else {
            return false;
        };
        let noted: Vec<Noted> = differs.iter().map(noted).collect();
        let of_the_edge: Vec<Noted> = if self.is_told_anyway {
            noted.iter().map(as_the_others_have_it).collect()
        } else {
            noted.clone()
        };
        let is_as_it_is_shown = !self.is_told_anyway && self.shown.as_they_lie_now() == noted;
        let edges = edges_of(&self.text, &of_the_edge);
        let mut slot = self.slot.lock();

        if slot.as_ref().is_none_or(|marks| marks.number < self.number) {
            *slot = Some(Marks {
                number: self.number,
                former: self.former,
                text: self.text,
                differs: differs.into(),
                noted: noted.into(),
                edges,
            });
        }

        !is_as_it_is_shown
    }
}

impl Comparer {
    pub fn started(told: impl Fn(TabId) + Send + 'static) -> Self {
        let (asks, asked) = channel::<Comparing>();
        let wanted = Arc::new(AtomicU64::new(0));
        let latest = Arc::clone(&wanted);

        thread::spawn(move || {
            while let Ok(first) = asked.recv() {
                let comparing = asked.try_iter().last().unwrap_or(first);
                let (tab, number) = (comparing.tab, comparing.number);

                if comparing.done(&|| latest.load(Ordering::Relaxed) != number) {
                    told(tab);
                }
            }
        });

        Self { asks, wanted }
    }

    pub fn ask(&self, comparing: Comparing) -> bool {
        self.wanted.store(comparing.number, Ordering::Relaxed);
        self.asks.send(comparing).is_ok()
    }
}

impl Watched {
    pub fn was_saved_as(&mut self, text: Rope) {
        self.former = Some(Arc::new(Former::of(text)));
        self.forget_theirs();
    }

    pub const fn knows_what_was_saved(&self) -> bool {
        self.former.is_some()
    }

    pub fn is_changed_to(&mut self, text: Rope, colouring: Option<Colouring>) {
        self.theirs = Some(Theirs {
            former: Arc::new(Former::of(text)),
            colouring,
        });
    }

    pub fn is_written_over_theirs(&mut self) {
        if let Some(theirs) = self.theirs.take() {
            self.former = Some(theirs.former);
            self.beside = None;
        }
    }

    pub fn forget_theirs(&mut self) {
        self.theirs = None;
        self.beside = None;
    }

    pub fn beside(&self) -> Option<&Beside> {
        self.beside.as_ref()
    }

    pub fn notes(&self) -> Notes {
        let Some(marks) = self.marks.as_ref().filter(|_| self.theirs.is_none()) else {
            return Notes::default();
        };

        Notes {
            all: Arc::clone(&marks.noted),
            moved: self.moved,
        }
    }

    pub fn edges(&self) -> Option<Edges> {
        self.marks.as_ref().map(|marks| Arc::clone(&marks.edges))
    }

    pub fn takes_what_was_found(&mut self) -> bool {
        let Some(marks) = self.slot.lock().take() else {
            return false;
        };

        let Some((_, now)) = self.asked.as_ref().filter(|(former, now)| {
            Arc::ptr_eq(former, &marks.former) && !former.text().is_the_same_as(now)
        }) else {
            return false;
        };

        self.moved = Moved::between(&marks.text, now);
        self.beside = self
            .theirs
            .as_ref()
            .map(|theirs| theirs.beside(&marks.differs, &marks.text));
        self.marks = Some(marks);
        true
    }

    pub fn compares(&mut self, tab: TabId, text: &Rope) -> Option<Comparing> {
        let against = self
            .theirs
            .as_ref()
            .map(|theirs| &theirs.former)
            .or(self.former.as_ref());
        let Some(against) = against.cloned() else {
            self.is_not_compared();
            return None;
        };
        let (is_against_another, is_of_another_text) =
            self.asked.as_ref().map_or((true, true), |(former, asked)| {
                (!Arc::ptr_eq(former, &against), !asked.is_the_same_as(text))
            });

        if !is_against_another && !is_of_another_text {
            return None;
        }

        self.takes_what_was_found();

        if is_against_another {
            self.marks = None;
            self.moved = None;
        }

        self.number = next_number();
        self.asked = Some((Arc::clone(&against), text.clone()));

        if against.text().is_the_same_as(text) {
            self.marks = None;
            self.moved = None;
            self.beside = None;
            *self.slot.lock() = None;
            return None;
        }

        self.moved = self
            .marks
            .as_ref()
            .and_then(|marks| Moved::between(&marks.text, text));

        Some(Comparing {
            tab,
            number: self.number,
            former: against,
            text: text.clone(),
            shown: Notes {
                all: self
                    .marks
                    .as_ref()
                    .map(|marks| Arc::clone(&marks.noted))
                    .unwrap_or_default(),
                moved: self.moved,
            },
            is_told_anyway: self.theirs.is_some(),
            slot: Arc::clone(&self.slot),
        })
    }

    fn is_not_compared(&mut self) {
        self.marks = None;
        self.moved = None;
        self.asked = None;
        self.beside = None;
        *self.slot.lock() = None;
    }

    pub fn change_at(&self, line: usize, text: &Rope) -> Option<(&Differing, &Rope)> {
        let marks = self
            .marks
            .as_ref()
            .filter(|marks| self.theirs.is_none() && marks.text.is_the_same_as(text))?;
        let former = self.former.as_ref()?.text();
        let holds = |change: &&Differing| {
            change.is.contains(&line) || change.is.is_empty() && change.is.start == line
        };

        marks
            .differs
            .iter()
            .find(|change| change.is.contains(&line))
            .or_else(|| marks.differs.iter().find(holds))
            .map(|change| (change, former))
    }
}

impl Theirs {
    fn beside(&self, differs: &[Differing], mine: &Rope) -> Beside {
        let text = self.former.text();
        let mut after = Vec::with_capacity(differs.len());
        let mut tints = Vec::with_capacity(differs.len());

        for change in differs {
            let begins_the_text = change.is == (0..0) && change.was.end < text.lines();
            let (was, is) = if begins_the_text && !mine.is_empty() {
                (0..change.was.end + 1, 0..1)
            } else {
                (change.was.clone(), change.is.clone())
            };

            if !is.is_empty() {
                tints.push((is.clone(), LineTint::Removed));
            }

            if !was.is_empty() {
                after.push((is.end.saturating_sub(1), was));
            }
        }

        Beside {
            between: Arc::new(Between {
                after,
                shown: Snapshot {
                    text: text.clone(),
                    selection: Selection::at(0),
                    followed: 0,
                },
                colouring: self.colouring.clone(),
                named: words::on_disk().to_owned(),
            }),
            tints: tints.into(),
        }
    }
}

impl Spread {
    pub fn over(text: &Rope) -> Self {
        Self {
            length: text.len().max(1),
            first_of_each: vec![None; PARTS_OF_THE_EDGE],
        }
    }

    pub fn holds(&mut self, at: usize) {
        let last = self.first_of_each.len() - 1;
        let part = (at * self.first_of_each.len() / self.length).min(last);

        self.first_of_each[part].get_or_insert(at);
    }

    pub fn edges(self, text: &Rope, noting: Option<Noting>) -> impl Iterator<Item = EdgeMark> {
        let lines = text.lines().max(1) as f32;
        let length = self.length as f32;

        self.first_of_each
            .into_iter()
            .flatten()
            .map(move |at| EdgeMark {
                by_bytes: at as f32 / length,
                by_lines: text.line_of(at) as f32 / lines,
                noting,
            })
    }
}

pub fn bytes_of(text: &Rope, lines: &Range<usize>) -> Range<usize> {
    let begins = |line: usize| {
        if line < text.lines() {
            text.line_start(line)
        } else {
            text.len()
        }
    };

    begins(lines.start)..begins(lines.end)
}

fn noted(change: &Differing) -> Noted {
    let noting = if change.was.is_empty() {
        Noting::New
    } else if change.is.is_empty() {
        Noting::Gone
    } else {
        Noting::Changed
    };

    Noted {
        lines: change.is.clone(),
        noting,
    }
}

fn as_the_others_have_it(noted: &Noted) -> Noted {
    Noted {
        noting: match noted.noting {
            Noting::Changed => Noting::Changed,
            Noting::New => Noting::Gone,
            Noting::Gone => Noting::New,
        },
        ..noted.clone()
    }
}

fn edges_of(text: &Rope, all: &[Noted]) -> Edges {
    [Noting::New, Noting::Changed, Noting::Gone]
        .into_iter()
        .flat_map(|noting| {
            let mut spread = Spread::over(text);

            for noted in all.iter().filter(|noted| noted.noting == noting) {
                let lines = noted.lines.start..noted.lines.end.max(noted.lines.start + 1);
                let step = (lines.len() / PARTS_OF_THE_EDGE).max(1);

                for line in lines.step_by(step) {
                    spread.holds(bytes_of(text, &(line..line)).start);
                }
            }

            spread.edges(text, Some(noting)).collect::<Vec<_>>()
        })
        .collect()
}

fn next_number() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);

    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

#[cfg(test)]
mod tests {
    use vde_toolkit::{
        Noting,
        document::{Document, Ending, Rope},
        widgets::TabId,
    };

    use super::{Watched, bytes_of};

    struct Typed {
        watched: Watched,
        document: Document,
        tab: TabId,
    }

    impl Typed {
        fn into(text: &str) -> Self {
            let text = Rope::from(text);
            let mut watched = Watched::default();

            watched.was_saved_as(text.clone());

            Self {
                watched,
                document: Document::of(text, Ending::Lf),
                tab: TabId::another(),
            }
        }

        fn replaces(&mut self, from: &str, with: &str) {
            let text = self.document.text();
            let held = text.slice(0..text.len());
            let at = held.find(from).unwrap();

            self.document.replace(at..at + from.len(), with);
        }

        fn is_compared(&mut self) -> Option<bool> {
            let told = self
                .watched
                .compares(self.tab, self.document.text())?
                .done(&|| false);

            self.watched.takes_what_was_found();
            Some(told)
        }

        fn noting(&self, line: usize) -> Option<Noting> {
            self.watched.notes().at(line)
        }
    }

    #[test]
    fn a_line_is_marked_as_it_differs_from_what_was_saved_and_no_longer_once_it_does_not() {
        let mut typed = Typed::into("one\ntwo\nthree\n");

        assert_eq!(typed.is_compared(), None);

        typed.replaces("two", "2");

        assert_eq!(typed.is_compared(), Some(true));
        assert_eq!(typed.noting(1), Some(Noting::Changed));
        assert_eq!(typed.noting(2), None);

        typed.replaces("2", "two");

        assert_eq!(typed.is_compared(), Some(true));
        assert_eq!(typed.noting(1), None);
    }

    #[test]
    fn nothing_is_told_while_one_goes_on_typing_in_a_marked_line() {
        let mut typed = Typed::into("one\ntwo\nthree\n");

        typed.replaces("two", "2");
        typed.is_compared();
        typed.replaces("2", "22");

        assert_eq!(typed.is_compared(), Some(false));
        assert_eq!(typed.noting(1), Some(Noting::Changed));
    }

    #[test]
    fn a_change_is_taken_back_by_what_was_saved_in_its_place() {
        for (now, line) in [
            ("one\n2\n3\nfour", 1),
            ("one\nfour", 1),
            ("one\ntwo\nthree\nmore\nfour", 3),
            ("one\ntwo\nthree", 2),
        ] {
            let was = "one\ntwo\nthree\nfour";
            let mut typed = Typed::into(was);

            typed.replaces(was, now);
            typed.is_compared();

            let text = typed.document.text().clone();
            let (change, former) = typed.watched.change_at(line, &text).unwrap();

            let (range, with) = (
                bytes_of(&text, &change.is),
                former.slice(bytes_of(former, &change.was)),
            );

            typed.document.replace(range, &with);

            let text = typed.document.text();

            assert_eq!(text.slice(0..text.len()), was, "{now:?}");
        }
    }

    #[test]
    fn what_another_program_wrote_stands_below_the_lines_it_differs_from() {
        let mut typed = Typed::into("one\ntwo\nthree\n");

        typed.replaces("two", "mine");
        typed
            .watched
            .is_changed_to(Rope::from("zero\none\ntheirs\nthree\n"), None);

        assert_eq!(typed.is_compared(), Some(true));

        let beside = typed.watched.beside().unwrap();

        assert_eq!(beside.between.after, [(0, 0..2), (1, 2..3)]);
        assert_eq!(beside.tints.len(), 2);
        assert!(typed.watched.notes().is_empty());

        typed.watched.is_written_over_theirs();
        typed.is_compared();

        assert!(typed.watched.beside().is_none());
        assert_eq!(typed.noting(1), Some(Noting::Changed));
    }
}
