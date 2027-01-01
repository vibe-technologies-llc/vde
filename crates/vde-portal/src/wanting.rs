use std::{
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use vde_config::{Power, Powers, Settings};
use vde_wayland::Answering;
use vde_work::{Asked, Lasting, WantsPowers};

const REFUSED: u32 = 0;
const THIS_ONCE: u32 = 1;
const WHILE_IT_RUNS: u32 = 2;

#[derive(Debug, Default)]
struct Gathered {
    numbers: Vec<u32>,
    powers: BTreeSet<Power>,
}

struct Question {
    gathered: Gathered,
    asked: Asked,
}

#[derive(Debug, PartialEq, Eq)]
enum Step {
    Refuse,
    Gather,
    Wait,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Outcome {
    numbers: Vec<u32>,
    span: u32,
    kept: Option<(BTreeSet<Power>, bool)>,
}

#[derive(Default)]
struct Wanted {
    powers: Powers,
    gathered: BTreeMap<String, Gathered>,
    gathering: BTreeSet<String>,
    asked: HashMap<String, Question>,
    refusals: HashMap<String, u32>,
    lately: VecDeque<Instant>,
    quiet_since: Option<Instant>,
}

#[derive(Default)]
pub struct Wants {
    wanted: Mutex<Wanted>,
    answering: Mutex<Option<Answering>>,
    one_at_a_time: Arc<Mutex<()>>,
}

impl Wanted {
    fn is_quiet(&self, now: Instant) -> bool {
        const QUIET: Duration = Duration::from_secs(300);

        self.quiet_since
            .is_some_and(|since| now.duration_since(since) < QUIET)
    }

    fn comes(&mut self, number: u32, program: &str, power: Power, now: Instant) -> Step {
        if self.is_quiet(now) {
            return Step::Refuse;
        }

        let gathered = self.gathered.entry(program.to_owned()).or_default();

        gathered.numbers.push(number);
        gathered.powers.insert(power);

        if self.gathering.insert(program.to_owned()) {
            Step::Gather
        } else {
            Step::Wait
        }
    }

    fn turns_away(&mut self, program: &str, now: Instant) -> Option<Vec<u32>> {
        if !self.is_quiet(now) {
            return None;
        }

        self.gathered
            .remove(program)
            .map(|gathered| gathered.numbers)
    }

    fn asks(&mut self, program: &str) -> Option<(WantsPowers, Asked)> {
        let Some(gathered) = self.gathered.remove(program) else {
            self.gathering.remove(program);
            return None;
        };
        let wants = WantsPowers {
            program: program.to_owned(),
            powers: gathered
                .powers
                .iter()
                .map(|power| power.key().to_owned())
                .collect(),
        };
        let asked = Asked::default();

        self.asked.insert(
            program.to_owned(),
            Question {
                gathered,
                asked: asked.clone(),
            },
        );
        Some((wants, asked))
    }

    fn is_answered(&mut self, program: &str, said: Option<Lasting>, now: Instant) -> Outcome {
        const OFTEN_ENOUGH: u32 = 3;

        let Some(Question { gathered, .. }) = self.asked.remove(program) else {
            return Outcome::default();
        };
        let (span, kept) = match said {
            Some(Lasting::Once) => (THIS_ONCE, None),
            Some(Lasting::UntilItCloses) => (WHILE_IT_RUNS, None),
            Some(Lasting::Always) => (WHILE_IT_RUNS, Some(true)),

            None => {
                let refusals = self.refusals.entry(program.to_owned()).or_default();

                *refusals += 1;

                let is_for_good = *refusals >= OFTEN_ENOUGH;

                self.is_refused_lately(now);
                (REFUSED, is_for_good.then_some(false))
            }
        };

        if said.is_some() {
            self.refusals.remove(program);
        }

        Outcome {
            numbers: gathered.numbers,
            span,
            kept: kept.map(|may| (gathered.powers, may)),
        }
    }

    fn is_refused_lately(&mut self, now: Instant) {
        const WITHIN: Duration = Duration::from_secs(60);
        const TOO_OFTEN: usize = 5;

        self.lately.push_back(now);

        while self
            .lately
            .front()
            .is_some_and(|first| now.duration_since(*first) > WITHIN)
        {
            self.lately.pop_front();
        }

        if self.lately.len() >= TOO_OFTEN {
            self.lately.clear();
            self.quiet_since = Some(now);
        }
    }

    fn settled(&mut self, powers: Powers) {
        self.powers = powers;

        let is_open = |program: &str, gathered: &Gathered| {
            gathered
                .powers
                .iter()
                .any(|power| self.powers.said_of(program, *power).is_none())
        };

        self.gathered
            .retain(|program, gathered| is_open(program, gathered));

        for (_, question) in self
            .asked
            .extract_if(|program, question| !is_open(program, &question.gathered))
        {
            question.asked.stop();
        }
    }

    fn all_are_gone(&mut self) {
        self.gathered.clear();

        for (_, question) in self.asked.drain() {
            question.asked.stop();
        }
    }
}

impl Wants {
    pub fn taking_turns_with(one_at_a_time: Arc<Mutex<()>>) -> Self {
        Self {
            one_at_a_time,
            ..Self::default()
        }
    }

    pub fn is_answered_by(&self, answering: Answering) {
        *self.answering.lock() = Some(answering);
    }

    pub fn settled(&self, powers: &Powers) {
        self.wanted.lock().settled(powers.clone());
    }

    pub fn all_are_gone(&self) {
        *self.answering.lock() = None;
        self.wanted.lock().all_are_gone();
    }

    pub fn comes(self: &Arc<Self>, number: u32, program: String, power: &str) {
        let step = match Power::called(power) {
            Some(power) => self
                .wanted
                .lock()
                .comes(number, &program, power, Instant::now()),
            None => Step::Refuse,
        };

        match step {
            Step::Wait => {}
            Step::Refuse => self.tells(&[number], REFUSED),

            Step::Gather => {
                let wants = Arc::clone(self);

                thread::spawn(move || wants.asks_about(&program));
            }
        }
    }

    fn tells(&self, numbers: &[u32], span: u32) {
        if let Some(answering) = self.answering.lock().as_ref() {
            for number in numbers {
                answering.answers_wanted(*number, span);
            }
        }
    }

    fn asks_about(&self, program: &str) {
        const UNTIL_THE_REST_IS_ASKED_FOR: Duration = Duration::from_millis(600);
        const UNTIL_THE_QUESTION_IS_OUT_OF_SIGHT: Duration = Duration::from_millis(300);

        loop {
            thread::sleep(UNTIL_THE_REST_IS_ASKED_FOR);

            let turn = self.one_at_a_time.lock();
            let turned_away = self.wanted.lock().turns_away(program, Instant::now());

            if let Some(numbers) = turned_away {
                self.tells(&numbers, REFUSED);
                continue;
            }

            let Some((wants, asked)) = self.wanted.lock().asks(program) else {
                return;
            };

            let (said, was_asked) = match wants.put(&asked) {
                Ok(said) => (said, true),

                Err(error) => {
                    eprintln!("vde-portal: nobody was asked what a program may do: {error}");
                    (None, false)
                }
            };

            if said.is_some() {
                thread::sleep(UNTIL_THE_QUESTION_IS_OUT_OF_SIGHT);
            }

            drop(turn);

            if asked.is_stopped() {
                continue;
            }

            if !was_asked {
                let numbers = self
                    .wanted
                    .lock()
                    .asked
                    .remove(program)
                    .map(|question| question.gathered.numbers)
                    .unwrap_or_default();

                self.tells(&numbers, REFUSED);
                continue;
            }

            let outcome = self
                .wanted
                .lock()
                .is_answered(program, said, Instant::now());

            self.tells(&outcome.numbers, outcome.span);

            if let Some((powers, may)) = outcome.kept {
                let kept = Settings::change(|settings| {
                    for power in &powers {
                        settings.powers.say(program, *power, may);
                    }
                });

                if let Err(error) = kept {
                    eprintln!("vde-portal: what a program may do is not kept: {error}");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use vde_config::{Power, Powers};
    use vde_work::Lasting;

    use super::{Outcome, REFUSED, Step, THIS_ONCE, WHILE_IT_RUNS, Wanted};

    const BAR: &str = "/usr/bin/bar";

    fn asked_about(wanted: &mut Wanted, number: u32, program: &str, power: Power) {
        wanted.comes(number, program, power, Instant::now());
        wanted.asks(program).unwrap();
    }

    #[test]
    fn what_a_program_wants_at_once_is_one_question() {
        let mut wanted = Wanted::default();
        let now = Instant::now();

        assert_eq!(wanted.comes(1, BAR, Power::Windows, now), Step::Gather);
        assert_eq!(wanted.comes(2, BAR, Power::Overlay, now), Step::Wait);

        let (wants, _) = wanted.asks(BAR).unwrap();

        assert_eq!(wants.powers, ["windows", "overlay"]);
        assert_eq!(wanted.comes(3, BAR, Power::Lock, now), Step::Wait);
        assert_eq!(
            wanted.is_answered(BAR, Some(Lasting::Once), now),
            Outcome {
                numbers: vec![1, 2],
                span: THIS_ONCE,
                kept: None,
            }
        );
        assert_eq!(wanted.asks(BAR).unwrap().0.powers, ["lock"]);
    }

    #[test]
    fn only_always_is_kept() {
        let mut wanted = Wanted::default();

        asked_about(&mut wanted, 1, BAR, Power::Overlay);

        let until = wanted.is_answered(BAR, Some(Lasting::UntilItCloses), Instant::now());

        assert_eq!((until.span, until.kept), (WHILE_IT_RUNS, None));

        asked_about(&mut wanted, 2, BAR, Power::Overlay);

        let always = wanted.is_answered(BAR, Some(Lasting::Always), Instant::now());

        assert_eq!(always.span, WHILE_IT_RUNS);
        assert_eq!(always.kept, Some(([Power::Overlay].into(), true)));
    }

    #[test]
    fn a_program_said_no_to_thrice_is_refused_for_good() {
        let mut wanted = Wanted::default();

        let kept = [1, 2, 3].map(|number| {
            asked_about(&mut wanted, number, BAR, Power::Overlay);

            let outcome = wanted.is_answered(BAR, None, Instant::now());

            assert_eq!(outcome.span, REFUSED);
            outcome.kept
        });

        assert_eq!(kept, [None, None, Some(([Power::Overlay].into(), false))]);
    }

    #[test]
    fn many_refusals_in_a_short_while_stop_all_questions_for_a_while() {
        let mut wanted = Wanted::default();
        let now = Instant::now();

        wanted.comes(7, BAR, Power::Overlay, now);

        assert_eq!(wanted.turns_away(BAR, now), None);

        for number in 0..5 {
            let program = format!("/tmp/program-{number}");

            asked_about(&mut wanted, number, &program, Power::Overlay);
            wanted.is_answered(&program, None, now);
        }

        assert_eq!(wanted.turns_away(BAR, now), Some(vec![7]));
        assert!(wanted.asks(BAR).is_none());
        assert_eq!(wanted.comes(9, BAR, Power::Overlay, now), Step::Refuse);
        assert_eq!(
            wanted.comes(10, BAR, Power::Overlay, now + Duration::from_secs(301)),
            Step::Gather
        );
    }

    #[test]
    fn a_question_the_settings_answer_meanwhile_is_called_off() {
        let mut wanted = Wanted::default();
        let mut said = Powers::default();

        wanted.comes(1, BAR, Power::Overlay, Instant::now());

        let (_, asked) = wanted.asks(BAR).unwrap();

        wanted.settled(said.clone());

        assert!(!asked.is_stopped());

        said.say(BAR, Power::Overlay, true);
        wanted.settled(said);

        assert!(asked.is_stopped());
        assert!(wanted.asked.is_empty());
    }
}
