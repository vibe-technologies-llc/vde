use std::{
    collections::{BTreeMap, HashMap},
    mem,
    sync::Arc,
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use vde_config::{Captures, Settings};
use vde_programs::LastUsed;
use vde_wayland::{Answering, Seer, Seers};
use vde_work::{Asked, Given, WantsToSee};

use crate::{refusals::Refusals, wanting::Wants};

const UNKNOWN: &str = "?";
const SCREEN: &str = "screen";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Leave {
    Awaited,
    Once,
    Kept,
    Refused,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
enum Subject {
    Named(String),
    Unknown(u32),
}

#[derive(Debug)]
struct Watcher {
    subject: Subject,
    leave: Leave,
}

#[derive(Debug, PartialEq, Eq)]
enum Step {
    Answer(bool),
    Ask,
    Wait,
}

type Answers = Vec<(u32, bool)>;

#[derive(Default)]
struct Watchers {
    captures: Captures,
    known: BTreeMap<u32, Watcher>,
    questions: HashMap<Subject, Asked>,
    refusals: HashMap<Subject, u32>,
    answering: Option<Answering>,
}

impl Subject {
    fn of(number: u32, program: &str) -> Self {
        if program == UNKNOWN {
            Self::Unknown(number)
        } else {
            Self::Named(program.to_owned())
        }
    }

    fn program(&self) -> Option<&str> {
        match self {
            Self::Named(program) => Some(program),
            Self::Unknown(_) => None,
        }
    }

    fn shown(&self) -> &str {
        match self {
            Self::Named(program) => program,
            Self::Unknown(_) => UNKNOWN,
        }
    }
}

#[derive(Default)]
pub struct Sight {
    watchers: Mutex<Watchers>,
    one_at_a_time: Arc<Mutex<()>>,
}

impl Leave {
    const fn may_see(self) -> bool {
        matches!(self, Self::Once | Self::Kept)
    }
}

impl Watchers {
    fn kept(&self, subject: &Subject) -> Option<bool> {
        subject
            .program()
            .and_then(|program| self.captures.programs.get(program).copied())
    }

    fn comes(&mut self, number: u32, program: String) -> Step {
        let subject = Subject::of(number, &program);
        let kept = self.kept(&subject);
        let leave = match kept {
            _ if !self.captures.asks => Leave::Kept,
            Some(true) => Leave::Kept,
            Some(false) => Leave::Refused,
            None => Leave::Awaited,
        };

        let step = match leave {
            Leave::Awaited if self.questions.contains_key(&subject) => Step::Wait,
            Leave::Awaited => Step::Ask,
            _ => Step::Answer(leave.may_see()),
        };

        self.known.insert(number, Watcher { subject, leave });
        step
    }

    fn leaves(&mut self, number: u32) {
        let Some(gone) = self.known.remove(&number) else {
            return;
        };

        if !self.awaits(&gone.subject)
            && let Some(question) = self.questions.remove(&gone.subject)
        {
            question.stop();
        }

        if gone.subject.program().is_none() {
            self.refusals.remove(&gone.subject);
        }
    }

    fn awaits(&self, subject: &Subject) -> bool {
        self.known
            .values()
            .any(|watcher| &watcher.subject == subject && watcher.leave == Leave::Awaited)
    }

    fn is_answered(&mut self, subject: &Subject, given: Option<Given>) -> Answers {
        let leave = match given {
            Some(Given::Once) => Leave::Once,
            Some(Given::Always) => Leave::Kept,
            None => Leave::Refused,
        };
        let mut answers = Answers::new();

        self.questions.remove(subject);

        for (number, watcher) in &mut self.known {
            if &watcher.subject == subject && watcher.leave == Leave::Awaited {
                watcher.leave = leave;
                answers.push((*number, leave.may_see()));
            }
        }

        answers
    }

    fn is_refused_for_good(&mut self, subject: &Subject) -> bool {
        const OFTEN_ENOUGH: u32 = 3;

        let refusals = self.refusals.entry(subject.clone()).or_default();

        *refusals += 1;
        *refusals >= OFTEN_ENOUGH
    }

    fn settled(&mut self, captures: Captures) -> Answers {
        let mut answers = Answers::new();

        self.captures = captures;

        for (number, watcher) in &mut self.known {
            let kept = watcher
                .subject
                .program()
                .and_then(|program| self.captures.programs.get(program).copied());
            let leave = match kept {
                _ if !self.captures.asks => Leave::Kept,
                Some(true) => Leave::Kept,
                Some(false) => Leave::Refused,
                None if watcher.leave == Leave::Kept => Leave::Refused,
                None => watcher.leave,
            };
            let before = mem::replace(&mut watcher.leave, leave);

            if before.may_see() != leave.may_see() || before == Leave::Awaited && leave != before {
                answers.push((*number, leave.may_see()));
            }
        }

        let unasked: Vec<Subject> = self
            .questions
            .keys()
            .filter(|subject| !self.awaits(subject))
            .cloned()
            .collect();

        for subject in unasked {
            if let Some(question) = self.questions.remove(&subject) {
                question.stop();
            }
        }

        answers
    }

    fn all_are_gone(&mut self) {
        self.answering = None;
        self.known.clear();
        self.refusals
            .retain(|subject, _| subject.program().is_some());

        for (_, question) in self.questions.drain() {
            question.stop();
        }
    }

    fn tells(&self, answers: Answers) {
        if let Some(answering) = &self.answering {
            for (number, may) in answers {
                answering.answers(number, may);
            }
        }
    }
}

impl Sight {
    pub fn is_kept(self: &Arc<Self>, refusals: &Arc<Refusals>, wants: &Arc<Wants>) {
        let (sight, refusals, wants) = (Arc::clone(self), Arc::clone(refusals), Arc::clone(wants));

        thread::spawn(move || sight.hears_for_ever(&refusals, &wants));
    }

    pub fn turns(&self) -> Arc<Mutex<()>> {
        Arc::clone(&self.one_at_a_time)
    }

    pub fn settled(&self, captures: &Captures) {
        let mut watchers = self.watchers.lock();

        let answers = watchers.settled(captures.clone());

        watchers.tells(answers);
    }

    fn hears_for_ever(self: &Arc<Self>, refusals: &Arc<Refusals>, wants: &Arc<Wants>) {
        const UNTIL_ANOTHER_IS_THERE: Duration = Duration::from_millis(500);

        loop {
            if let Err(error) = self.hears(refusals, wants) {
                eprintln!("vde-portal: no program may see the screen for now: {error}");
            }

            self.watchers.lock().all_are_gone();
            wants.all_are_gone();
            thread::sleep(UNTIL_ANOTHER_IS_THERE);
        }
    }

    fn hears(
        self: &Arc<Self>,
        refusals: &Arc<Refusals>,
        wants: &Arc<Wants>,
    ) -> vde_wayland::Result<()> {
        let mut seers = Seers::heard()?;

        self.watchers.lock().answering = Some(seers.answering());
        wants.is_answered_by(seers.answering());

        loop {
            for seer in seers.wait()? {
                match seer {
                    Seer::Left { number } => self.watchers.lock().leaves(number),
                    Seer::Refused { program, power } => refusals.comes(&program, &power),
                    Seer::Used { program, power } => remembers_the_use(&program, &power),

                    Seer::Wants {
                        number,
                        program,
                        power,
                    } => wants.comes(number, program, &power),

                    Seer::Asks { number, process } => {
                        let program = vde_programs::names_of(process)
                            .own
                            .unwrap_or_else(|| UNKNOWN.to_owned());

                        self.comes(number, program);
                    }
                }
            }
        }
    }

    fn comes(self: &Arc<Self>, number: u32, program: String) {
        let subject = Subject::of(number, &program);
        let mut watchers = self.watchers.lock();

        match watchers.comes(number, program) {
            Step::Wait => {}

            Step::Answer(may) => {
                watchers.tells(vec![(number, may)]);

                if may && let Some(program) = subject.program() {
                    remembers_the_use(program, SCREEN);
                }
            }

            Step::Ask => {
                let asked = Asked::default();
                let sight = Arc::clone(self);

                watchers.questions.insert(subject.clone(), asked.clone());
                thread::spawn(move || sight.asks(&subject, &asked));
            }
        }
    }

    fn asks(&self, subject: &Subject, asked: &Asked) {
        const UNTIL_THE_QUESTION_IS_OUT_OF_SIGHT: Duration = Duration::from_millis(300);

        let turn = self.one_at_a_time.lock();
        let wants = WantsToSee {
            program: subject.shown().to_owned(),
        };

        let given = wants.put(asked).unwrap_or_else(|error| {
            eprintln!("vde-portal: nobody was asked about the screen: {error}");
            None
        });

        drop(turn);

        if given.is_some() {
            thread::sleep(UNTIL_THE_QUESTION_IS_OUT_OF_SIGHT);
        }

        if asked.is_stopped() {
            return;
        }

        let mut watchers = self.watchers.lock();

        let answers = watchers.is_answered(subject, given);
        let is_for_good = subject.program().and_then(|_| match given {
            Some(Given::Always) => Some(true),
            Some(Given::Once) => None,
            None => watchers.is_refused_for_good(subject).then_some(false),
        });

        if let (Some(program), Some(may)) = (subject.program(), is_for_good) {
            watchers.captures.programs.insert(program.to_owned(), may);
        }

        watchers.tells(answers);
        drop(watchers);

        if let Some(program) = subject.program() {
            if given.is_some() {
                remembers_the_use(program, SCREEN);
            }

            if let Some(may) = is_for_good {
                let kept = Settings::change(|settings| {
                    settings.captures.programs.insert(program.to_owned(), may);
                });

                if let Err(error) = kept {
                    eprintln!("vde-portal: what was said about the screen is not kept: {error}");
                }
            }
        }
    }
}

fn remembers_the_use(program: &str, permission: &str) {
    if let Err(error) = LastUsed::remember(program, permission) {
        eprintln!("vde-portal: when a program used a permission is not kept: {error}");
    }
}

#[cfg(test)]
mod tests {
    use vde_config::Captures;
    use vde_work::{Asked, Given};

    use super::{Step, Subject, UNKNOWN, Watchers};

    const FILMS: &str = "/usr/bin/films";

    fn films() -> Subject {
        Subject::Named(FILMS.to_owned())
    }

    fn kept(program: &str, may: bool) -> Captures {
        Captures {
            asks: true,
            programs: [(program.to_owned(), may)].into(),
            recordings: None,
        }
    }

    #[test]
    fn a_program_is_asked_about_once_and_everything_of_it_hears_the_answer() {
        let mut watchers = Watchers::default();

        assert_eq!(watchers.comes(1, FILMS.to_owned()), Step::Ask);

        watchers.questions.insert(films(), Asked::default());

        assert_eq!(watchers.comes(2, FILMS.to_owned()), Step::Wait);
        assert_eq!(
            watchers.is_answered(&films(), Some(Given::Once)),
            [(1, true), (2, true)]
        );
        assert_eq!(watchers.comes(3, FILMS.to_owned()), Step::Ask);
    }

    #[test]
    fn what_was_kept_is_answered_at_once_and_can_be_taken_back() {
        let mut watchers = Watchers::default();

        assert_eq!(watchers.settled(kept(FILMS, true)), []);
        assert_eq!(watchers.comes(1, FILMS.to_owned()), Step::Answer(true));
        assert_eq!(watchers.settled(Captures::default()), [(1, false)]);
        assert_eq!(watchers.settled(kept(FILMS, true)), [(1, true)]);
        assert_eq!(watchers.settled(kept(FILMS, false)), [(1, false)]);
        assert_eq!(watchers.comes(2, FILMS.to_owned()), Step::Answer(false));
    }

    #[test]
    fn leave_given_once_outlives_other_changes_and_ends_with_the_program() {
        let mut watchers = Watchers::default();

        watchers.comes(1, FILMS.to_owned());
        watchers.is_answered(&films(), Some(Given::Once));

        assert_eq!(watchers.settled(kept("/usr/bin/other", true)), []);
        assert_eq!(watchers.settled(kept(FILMS, false)), [(1, false)]);

        watchers.leaves(1);

        assert!(watchers.known.is_empty());
    }

    #[test]
    fn a_question_nobody_waits_for_any_more_is_called_off() {
        let mut watchers = Watchers::default();
        let asked = Asked::default();

        for number in [1, 2] {
            watchers.comes(number, FILMS.to_owned());
        }

        watchers.questions.insert(films(), asked.clone());
        watchers.leaves(1);

        assert!(!asked.is_stopped());

        watchers.leaves(2);

        assert!(asked.is_stopped());

        let again = Asked::default();

        watchers.comes(3, FILMS.to_owned());
        watchers.questions.insert(films(), again.clone());

        assert_eq!(watchers.settled(kept(FILMS, true)), [(3, true)]);
        assert!(again.is_stopped());
    }

    #[test]
    fn a_program_refused_again_and_again_is_not_asked_about_for_ever() {
        let mut watchers = Watchers::default();

        assert_eq!(
            [(); 3].map(|()| watchers.is_refused_for_good(&films())),
            [false, false, true]
        );
    }

    #[test]
    fn two_unknown_programs_are_asked_about_apart() {
        let mut watchers = Watchers::default();
        let first = Subject::Unknown(1);
        let second = Subject::Unknown(2);
        let first_asked = Asked::default();
        let second_asked = Asked::default();

        assert_eq!(first.shown(), UNKNOWN);
        assert_eq!(watchers.comes(1, UNKNOWN.to_owned()), Step::Ask);

        watchers
            .questions
            .insert(first.clone(), first_asked.clone());

        assert_eq!(watchers.comes(2, UNKNOWN.to_owned()), Step::Ask);

        watchers
            .questions
            .insert(second.clone(), second_asked.clone());

        assert_eq!(watchers.comes(1, UNKNOWN.to_owned()), Step::Wait);
        assert_eq!(watchers.is_answered(&first, Some(Given::Once)), [(1, true)]);
        assert!(!second_asked.is_stopped());
        assert_eq!(watchers.settled(kept(UNKNOWN, true)), []);
        assert_eq!(watchers.comes(3, UNKNOWN.to_owned()), Step::Ask);

        watchers
            .questions
            .insert(Subject::Unknown(3), Asked::default());

        assert_eq!(
            [(); 3].map(|()| watchers.is_refused_for_good(&first)),
            [false, false, true]
        );
        assert!(!watchers.is_refused_for_good(&second));

        watchers.leaves(1);

        assert!(!watchers.refusals.contains_key(&first));
        assert!(watchers.refusals.contains_key(&second));

        watchers.leaves(2);

        assert!(second_asked.is_stopped());
        assert!(!watchers.refusals.contains_key(&second));

        watchers.all_are_gone();

        assert!(watchers.refusals.is_empty());
    }
}
