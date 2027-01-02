use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use thiserror::Error;

use crate::{
    Garbled,
    frames::{Frame, Goodbye, Greeting},
    pulse::{Due, Pace, Part, Pulse},
    sealed::MOST_IN_A_RECORD,
    words::{LONGEST_WORD, Lasts, Word},
};

pub const MOST_WAITING: usize = 2048;
pub const MOST_BYTES_WAITING: usize = 8 << 20;

const PIECE: usize = 16 << 10;
const MOST_PASSING: usize = 256;
const SHORTLY: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    Greeted { is_fresh: bool },
    Word(Word),
    Goodbye(Goodbye),
    Strange(Garbled),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum NotTold {
    #[error("too much waits to be sent already")]
    TooMuchWaits,
    #[error("the word is longer than one may be")]
    TooLong,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    Frame(Vec<u8>),
    Dead,
    Over,
    Nothing { until: Instant },
}

#[derive(Clone, Debug)]
struct Outgoing {
    word: Word,
    bytes: Vec<u8>,
    until: Option<Instant>,
}

#[derive(Debug)]
struct Sending {
    outgoing: Outgoing,
    at: usize,
}

#[derive(Debug)]
pub struct Talk {
    mine: u64,
    theirs: Option<u64>,
    taken: u64,
    sent: u64,
    short: VecDeque<Outgoing>,
    long: VecDeque<Outgoing>,
    sending: Option<Sending>,
    unconfirmed: VecDeque<(Instant, Outgoing)>,
    passing: VecDeque<Vec<u8>>,
    hearing: Option<Vec<u8>>,
    pulse: Pulse,
    line: Line,
}

#[derive(Debug, Default)]
struct Line {
    is_open: bool,
    is_greeted: bool,
    greeting_is_due: bool,
    taken_is_due: bool,
    pace_is_due: bool,
    goodbye: Option<Goodbye>,
    beats_back: VecDeque<u64>,
}

impl Talk {
    pub fn new(conversation: u64, part: Part, pace: Pace, now: Instant) -> Self {
        Self {
            mine: conversation,
            theirs: None,
            taken: 0,
            sent: 0,
            short: VecDeque::new(),
            long: VecDeque::new(),
            sending: None,
            unconfirmed: VecDeque::new(),
            passing: VecDeque::new(),
            hearing: None,
            pulse: Pulse::new(part, pace, now),
            line: Line::default(),
        }
    }

    pub const fn is_open(&self) -> bool {
        self.line.is_open && self.line.is_greeted
    }

    #[cfg(test)]
    pub const fn pace(&self) -> Pace {
        self.pulse.pace()
    }

    #[cfg(any(test, feature = "fuzzing"))]
    pub fn holds(&self) -> usize {
        self.hearing.as_ref().map_or(0, Vec::len)
    }

    pub fn begin_anew(&mut self, conversation: u64) {
        self.mine = conversation;
        self.sent = 0;
        self.short.clear();
        self.long.clear();
        self.sending = None;
        self.unconfirmed.clear();
        self.passing.clear();
    }

    pub fn opened(&mut self, part: Part, pace: Pace, now: Instant) {
        self.closed();
        self.pulse = Pulse::new(part, pace, now);
        self.line = Line {
            is_open: true,
            greeting_is_due: true,
            pace_is_due: part == Part::Leads,
            ..Line::default()
        };
    }

    pub fn closed(&mut self) {
        self.line = Line::default();
        self.hearing = None;
        self.passing.clear();

        if let Some(Sending { outgoing, .. }) = self.sending.take() {
            self.long.push_front(outgoing);
        }
    }

    pub fn tell(&mut self, word: Word, now: Instant) -> Result<(), NotTold> {
        let bytes = word.written();

        if bytes.len() > LONGEST_WORD {
            return Err(NotTold::TooLong);
        }

        if word.lasts() == Lasts::ForNow {
            if self.is_open() && bytes.len() <= PIECE {
                if self.passing.len() >= MOST_PASSING {
                    self.passing.pop_front();
                }

                self.passing.push_back(bytes);
            }

            return Ok(());
        }

        self.drop_what_it_replaces(&word);

        if self.waiting() >= MOST_WAITING || self.bytes_waiting() + bytes.len() > MOST_BYTES_WAITING
        {
            return Err(NotTold::TooMuchWaits);
        }

        let outgoing = Outgoing {
            until: (word.lasts() == Lasts::Shortly).then(|| now + SHORTLY),
            word,
            bytes,
        };

        if outgoing.bytes.len() > PIECE {
            self.long.push_back(outgoing);
        } else {
            self.short.push_back(outgoing);
        }

        Ok(())
    }

    pub const fn ask_now(&mut self, patience: Duration) {
        self.pulse.ask_now(patience);
    }

    pub const fn take_pace(&mut self, pace: Pace) {
        self.pulse.take_pace(pace);
        self.line.pace_is_due = true;
    }

    pub const fn say_goodbye(&mut self, why: Goodbye) {
        self.line.goodbye = Some(why);
    }

    pub fn heard(&mut self, frame: &[u8], now: Instant) -> Option<Heard> {
        self.pulse.heard(now);

        match self.understood(frame) {
            Ok(heard) => heard,
            Err(garbled) => Some(Heard::Strange(garbled)),
        }
    }

    pub fn next(&mut self, now: Instant) -> Next {
        if !self.line.is_open {
            return Next::Over;
        }

        if std::mem::take(&mut self.line.greeting_is_due) {
            return Next::Frame(
                Frame::Greeting(Greeting {
                    conversation: self.mine,
                    yours: self.theirs,
                    taken: self.taken,
                })
                .written(),
            );
        }

        if let Some(why) = self.line.goodbye.take() {
            self.line.is_open = false;
            return Next::Frame(Frame::Goodbye(why).written());
        }

        if std::mem::take(&mut self.line.pace_is_due) {
            return Next::Frame(Frame::Pace(self.pulse.pace()).written());
        }

        if let Some(beat) = self.line.beats_back.pop_front() {
            return Next::Frame(Frame::BeatBack(beat).written());
        }

        if self.line.is_greeted {
            if let Some(bytes) = self.passing.pop_front() {
                return Next::Frame(Frame::Passing(&bytes).written());
            }

            if std::mem::take(&mut self.line.taken_is_due) {
                return Next::Frame(Frame::Taken(self.taken).written());
            }

            if let Some(frame) = self.next_word(now) {
                return Next::Frame(frame);
            }
        }

        self.pulse
            .owes(self.unconfirmed.front().map(|(since, _)| *since));

        match self.pulse.due(now) {
            Due::Beat(beat) => Next::Frame(Frame::Beat(beat).written()),
            Due::Dead => Next::Dead,
            Due::Nothing { until } => Next::Nothing { until },
        }
    }

    fn next_word(&mut self, now: Instant) -> Option<Vec<u8>> {
        while let Some(outgoing) = self.short.pop_front() {
            if outgoing.is_over(now) {
                continue;
            }

            let frame = Frame::Word(&outgoing.bytes).written();

            self.sent_whole(outgoing, now);
            return Some(frame);
        }

        if self.sending.is_none() {
            while let Some(outgoing) = self.long.pop_front() {
                if !outgoing.is_over(now) {
                    self.sending = Some(Sending { outgoing, at: 0 });
                    break;
                }
            }
        }

        let Sending { outgoing, at } = self.sending.as_mut()?;

        let end = (*at + PIECE).min(outgoing.bytes.len());
        let piece = &outgoing.bytes[*at..end];

        let frame = match (*at, end == outgoing.bytes.len()) {
            (0, _) => Frame::LongBegins(piece),
            (_, false) => Frame::LongGoesOn(piece),
            (_, true) => Frame::LongEnds(piece),
        }
        .written();

        *at = end;

        if end == outgoing.bytes.len()
            && let Some(Sending { outgoing, .. }) = self.sending.take()
        {
            self.sent_whole(outgoing, now);
        }

        Some(frame)
    }

    fn sent_whole(&mut self, outgoing: Outgoing, now: Instant) {
        self.sent += 1;
        self.unconfirmed.push_back((now, outgoing));
    }

    fn understood(&mut self, frame: &[u8]) -> Result<Option<Heard>, Garbled> {
        match Frame::read(frame)? {
            Frame::Greeting(greeting) => return Ok(self.greeted(greeting)),
            Frame::Taken(count) => self.confirmed(count),
            Frame::Beat(beat) => self.beat(beat),
            Frame::BeatBack(beat) => self.pulse.answered(beat),
            Frame::Pace(pace) => self.pulse.take_pace(pace),
            Frame::Goodbye(why) => return Ok(Some(Heard::Goodbye(why))),
            Frame::Unknown(_) => {}

            Frame::Passing(bytes) => {
                return Ok(Word::read(bytes)?
                    .filter(|word| word.lasts() == Lasts::ForNow)
                    .map(Heard::Word));
            }

            Frame::Word(bytes) => {
                self.take_one();
                return Ok(Word::read(bytes)?.map(Heard::Word));
            }

            Frame::LongBegins(bytes) => self.hearing = Some(bytes.to_vec()),

            Frame::LongGoesOn(bytes) => {
                self.hears_more(bytes)?;
            }

            Frame::LongEnds(bytes) => {
                self.take_one();
                self.hears_more(bytes)?;

                let whole = self.hearing.take().unwrap_or_default();

                return Ok(Word::read(&whole)?.map(Heard::Word));
            }
        }

        Ok(None)
    }

    fn hears_more(&mut self, bytes: &[u8]) -> Result<(), Garbled> {
        const GOES_ON: u8 = 3;

        let whole = self
            .hearing
            .as_mut()
            .ok_or(Garbled::OutOfTurn { kind: GOES_ON })?;

        if whole.len() + bytes.len() > LONGEST_WORD {
            self.hearing = None;
            return Err(Garbled::WordTooLong { most: LONGEST_WORD });
        }

        whole.extend_from_slice(bytes);
        Ok(())
    }

    const fn take_one(&mut self) {
        self.taken += 1;
        self.line.taken_is_due = true;
    }

    fn beat(&mut self, beat: u64) {
        const MOST_AT_ONCE: usize = 8;

        if self.line.beats_back.len() < MOST_AT_ONCE {
            self.line.beats_back.push_back(beat);
        }
    }

    fn greeted(&mut self, greeting: Greeting) -> Option<Heard> {
        if self.line.is_greeted {
            return None;
        }

        let Greeting {
            conversation,
            yours,
            taken,
        } = greeting;

        let they_remember = yours == Some(self.mine) && taken <= self.sent;
        let it_is_them = self.theirs == Some(conversation);

        if they_remember {
            self.confirmed(taken);
            self.sent = taken;
        } else {
            self.sent = 0;
        }

        if !it_is_them {
            self.theirs = Some(conversation);
            self.taken = 0;
        }

        while let Some((_, outgoing)) = self.unconfirmed.pop_back() {
            if outgoing.bytes.len() > PIECE {
                self.long.push_front(outgoing);
            } else {
                self.short.push_front(outgoing);
            }
        }

        self.line.is_greeted = true;
        Some(Heard::Greeted {
            is_fresh: !(they_remember && it_is_them),
        })
    }

    fn confirmed(&mut self, count: u64) {
        let first = self.sent - self.unconfirmed.len() as u64;
        let gone = count.saturating_sub(first);
        let gone = usize::try_from(gone).unwrap_or(usize::MAX);

        self.unconfirmed.drain(..gone.min(self.unconfirmed.len()));
    }

    fn drop_what_it_replaces(&mut self, word: &Word) {
        self.short.retain(|waits| !word.replaces(&waits.word));
        self.long.retain(|waits| !word.replaces(&waits.word));
        self.sending
            .take_if(|sending| word.replaces(&sending.outgoing.word));
    }

    fn waiting(&self) -> usize {
        self.short.len()
            + self.long.len()
            + self.unconfirmed.len()
            + usize::from(self.sending.is_some())
    }

    fn bytes_waiting(&self) -> usize {
        self.short
            .iter()
            .chain(&self.long)
            .chain(self.unconfirmed.iter().map(|(_, outgoing)| outgoing))
            .chain(self.sending.iter().map(|sending| &sending.outgoing))
            .map(|outgoing| outgoing.bytes.len())
            .sum()
    }
}

impl Outgoing {
    fn is_over(&self, now: Instant) -> bool {
        self.until.is_some_and(|until| now >= until)
    }
}

const _: () = assert!(PIECE < MOST_IN_A_RECORD);

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Heard, MOST_WAITING, Next, NotTold, PIECE, Talk};
    use crate::{
        Garbled, PictureId,
        coding::{Blob, Text},
        frames::{Frame, Goodbye},
        pulse::{Pace, Part},
        words::{Battery, Clip, Link, Picture, PointerMove, Ring, Word, tests::one_of_each},
    };

    struct Two {
        phone: Talk,
        computer: Talk,
        now: Instant,
    }

    impl Two {
        fn meet() -> Self {
            let now = Instant::now();

            let mut two = Self {
                phone: Talk::new(1, Part::Leads, Pace::QUICK, now),
                computer: Talk::new(2, Part::Follows, Pace::QUICK, now),
                now,
            };

            assert_eq!(two.line_opens(), [true, true]);
            two
        }

        fn line_opens(&mut self) -> [bool; 2] {
            self.phone.opened(Part::Leads, Pace::QUICK, self.now);
            self.computer.opened(Part::Follows, Pace::QUICK, self.now);

            let (by_computer, by_phone) = self.talk_until_silent();
            let fresh = |heard: &[Heard]| match heard.first() {
                Some(Heard::Greeted { is_fresh }) => *is_fresh,
                other => panic!("greeted first, not {other:?}"),
            };

            [fresh(&by_phone), fresh(&by_computer)]
        }

        fn line_is_cut(&mut self) {
            self.phone.closed();
            self.computer.closed();
        }

        fn talk_until_silent(&mut self) -> (Vec<Heard>, Vec<Heard>) {
            let mut by_computer = Vec::new();
            let mut by_phone = Vec::new();

            loop {
                let to_computer = self.phone.next(self.now);
                let to_phone = self.computer.next(self.now);

                if let Next::Frame(frame) = &to_computer {
                    by_computer.extend(self.computer.heard(frame, self.now));
                }

                if let Next::Frame(frame) = &to_phone {
                    by_phone.extend(self.phone.heard(frame, self.now));
                }

                if matches!(
                    (to_computer, to_phone),
                    (
                        Next::Nothing { .. } | Next::Over,
                        Next::Nothing { .. } | Next::Over
                    )
                ) {
                    return (by_computer, by_phone);
                }
            }
        }
    }

    fn link(number: usize) -> Word {
        Link {
            address: Text::new(format!("https://example.org/{number}")).unwrap(),
        }
        .into()
    }

    fn clip(length: usize) -> Word {
        Clip {
            text: Text::new("x".repeat(length)).unwrap(),
        }
        .into()
    }

    fn words(heard: Vec<Heard>) -> Vec<Word> {
        heard
            .into_iter()
            .filter_map(|heard| match heard {
                Heard::Word(word) => Some(word),
                _ => None,
            })
            .collect()
    }

    fn frame(talk: &mut Talk, now: Instant) -> Vec<u8> {
        match talk.next(now) {
            Next::Frame(frame) => frame,
            other => panic!("a frame, not {other:?}"),
        }
    }

    #[test]
    fn every_word_arrives_once_and_as_it_was_told() {
        let mut two = Two::meet();

        for word in one_of_each() {
            two.phone.tell(word.clone(), two.now).unwrap();

            let (heard, _) = two.talk_until_silent();

            assert_eq!(words(heard), [word]);
        }

        assert_eq!(two.phone.waiting(), 0);
    }

    #[test]
    fn what_was_on_the_way_when_the_line_was_cut_arrives_once_over_the_next() {
        for lost_from in 0..8 {
            let mut two = Two::meet();
            let mut heard = Vec::new();

            for number in 0..6 {
                two.phone.tell(link(number), two.now).unwrap();
            }

            for number in 0..6 {
                let frame = frame(&mut two.phone, two.now);

                if number < lost_from {
                    heard.extend(two.computer.heard(&frame, two.now));
                }
            }

            if lost_from > 3 {
                let confirmed = frame(&mut two.computer, two.now);

                two.phone.heard(&confirmed, two.now);
            }

            two.line_is_cut();
            two.phone.tell(link(6), two.now).unwrap();
            two.phone.opened(Part::Leads, Pace::QUICK, two.now);
            two.computer.opened(Part::Follows, Pace::QUICK, two.now);

            let (rest, _) = two.talk_until_silent();

            assert_eq!(rest[0], Heard::Greeted { is_fresh: false });

            heard.extend(rest);

            assert_eq!(words(heard), (0..7).map(link).collect::<Vec<_>>());
        }
    }

    #[test]
    fn a_side_that_began_anew_is_noticed_by_both_and_still_gets_what_was_not_confirmed() {
        let mut two = Two::meet();

        two.phone.tell(link(1), two.now).unwrap();
        two.talk_until_silent();
        two.phone.tell(link(2), two.now).unwrap();
        frame(&mut two.phone, two.now);
        two.line_is_cut();

        two.computer = Talk::new(3, Part::Follows, Pace::QUICK, two.now);
        two.phone.opened(Part::Leads, Pace::QUICK, two.now);
        two.computer.opened(Part::Follows, Pace::QUICK, two.now);

        let (by_computer, by_phone) = two.talk_until_silent();

        assert_eq!(by_phone, [Heard::Greeted { is_fresh: true }]);
        assert_eq!(
            by_computer,
            [Heard::Greeted { is_fresh: true }, Heard::Word(link(2)),]
        );

        two.line_is_cut();

        assert_eq!(two.line_opens(), [false, false]);
    }

    #[test]
    fn a_short_word_overtakes_a_long_one() {
        let mut two = Two::meet();
        let long = clip(PIECE * 5);

        two.phone.tell(long.clone(), two.now).unwrap();

        let first = frame(&mut two.phone, two.now);

        assert!(matches!(Frame::read(&first), Ok(Frame::LongBegins(_))));

        two.computer.heard(&first, two.now);
        two.phone.tell(link(1), two.now).unwrap();

        let (heard, _) = two.talk_until_silent();

        assert_eq!(words(heard), [link(1), long]);
    }

    #[test]
    fn a_long_word_that_was_cut_off_is_told_again_from_its_beginning() {
        let mut two = Two::meet();
        let long = clip(PIECE * 3 + 7);

        two.phone.tell(long.clone(), two.now).unwrap();

        for _ in 0..2 {
            let frame = frame(&mut two.phone, two.now);

            two.computer.heard(&frame, two.now);
        }

        two.line_is_cut();
        two.phone.opened(Part::Leads, Pace::QUICK, two.now);
        two.computer.opened(Part::Follows, Pace::QUICK, two.now);

        let (heard, _) = two.talk_until_silent();

        assert_eq!(words(heard), [long]);
    }

    #[test]
    fn a_newer_clipboard_takes_the_place_of_one_that_is_half_sent() {
        let mut two = Two::meet();

        two.phone.tell(clip(PIECE * 3), two.now).unwrap();

        let first = frame(&mut two.phone, two.now);

        two.computer.heard(&first, two.now);
        two.phone.tell(clip(PIECE * 2), two.now).unwrap();
        two.phone.tell(clip(5), two.now).unwrap();

        let (heard, _) = two.talk_until_silent();

        assert_eq!(words(heard), [clip(5)]);
    }

    #[test]
    fn while_the_line_is_gone_only_the_last_state_waits_and_a_press_is_over_soon() {
        let mut two = Two::meet();

        two.line_is_cut();

        for percent in 0..50 {
            two.phone
                .tell(
                    Battery {
                        percent,
                        is_charging: false,
                    }
                    .into(),
                    two.now,
                )
                .unwrap();
        }

        two.phone
            .tell(Ring { rings: true }.into(), two.now)
            .unwrap();
        two.phone
            .tell(PointerMove { right: 1, down: 1 }.into(), two.now)
            .unwrap();
        two.now += Duration::from_mins(1);
        two.phone.opened(Part::Leads, Pace::QUICK, two.now);
        two.computer.opened(Part::Follows, Pace::QUICK, two.now);

        let (heard, _) = two.talk_until_silent();

        assert_eq!(
            words(heard),
            [Battery {
                percent: 49,
                is_charging: false
            }
            .into()]
        );
    }

    #[test]
    fn what_waits_is_bounded_in_number_and_in_bytes() {
        let mut two = Two::meet();

        two.line_is_cut();

        for number in 0..MOST_WAITING {
            two.phone.tell(link(number), two.now).unwrap();
        }

        assert_eq!(two.phone.tell(link(0), two.now), Err(NotTold::TooMuchWaits));

        two.phone.begin_anew(9);

        let picture = |number: u8| {
            Word::from(Picture {
                picture: PictureId::new([number; 16]),
                bytes: Blob::new(vec![number; 512 << 10]).unwrap(),
            })
        };
        let told = (0..100)
            .take_while(|number| two.phone.tell(picture(*number), two.now).is_ok())
            .count();

        assert_eq!(told, 15);

        two.phone.begin_anew(10);

        assert_eq!(two.line_opens(), [true, true]);
    }

    #[test]
    fn a_word_that_never_ends_is_dropped_at_the_bound() {
        let mut two = Two::meet();
        let piece = vec![0; PIECE];

        two.computer
            .heard(&Frame::LongBegins(&piece).written(), two.now);

        let refused = (0..1000)
            .find_map(|_| {
                two.computer
                    .heard(&Frame::LongGoesOn(&piece).written(), two.now)
            })
            .unwrap();

        assert!(matches!(
            refused,
            Heard::Strange(Garbled::WordTooLong { .. })
        ));
        assert!(matches!(
            two.computer
                .heard(&Frame::LongGoesOn(&piece).written(), two.now),
            Some(Heard::Strange(Garbled::OutOfTurn { .. }))
        ));
    }

    #[test]
    fn a_strange_word_is_counted_so_that_it_does_not_come_again_and_again() {
        let mut two = Two::meet();

        assert!(matches!(
            two.computer
                .heard(&Frame::Word(&[2, 1, 1]).written(), two.now),
            Some(Heard::Strange(_))
        ));
        assert_eq!(
            Frame::read(&frame(&mut two.computer, two.now)),
            Ok(Frame::Taken(1))
        );
    }

    #[test]
    fn a_count_of_what_was_never_sent_confirms_nothing_more_than_there_is() {
        let mut two = Two::meet();

        two.phone.tell(link(1), two.now).unwrap();
        frame(&mut two.phone, two.now);
        two.phone.heard(&Frame::Taken(u64::MAX).written(), two.now);

        assert_eq!(two.phone.waiting(), 0);

        two.phone.tell(link(2), two.now).unwrap();
        two.phone.heard(&Frame::Taken(0).written(), two.now);
        frame(&mut two.phone, two.now);

        assert_eq!(two.phone.waiting(), 1);
    }

    #[test]
    fn a_line_that_does_not_answer_is_dead_and_one_that_does_goes_on() {
        let mut two = Two::meet();

        two.now += Duration::from_secs(5);

        let beat = frame(&mut two.phone, two.now);

        assert_eq!(Frame::read(&beat), Ok(Frame::Beat(1)));

        two.computer.heard(&beat, two.now);

        let back = frame(&mut two.computer, two.now);

        two.phone.heard(&back, two.now);
        two.now += Duration::from_secs(2);

        assert!(matches!(two.phone.next(two.now), Next::Nothing { .. }));

        two.phone.ask_now(Duration::from_millis(500));
        frame(&mut two.phone, two.now);
        two.now += Duration::from_millis(500);

        assert_eq!(two.phone.next(two.now), Next::Dead);
    }

    #[test]
    fn the_pace_of_the_phone_is_told_to_the_computer() {
        let mut two = Two::meet();

        two.phone.take_pace(Pace::SLOW);
        two.talk_until_silent();

        assert_eq!(two.computer.pace(), Pace::SLOW);
    }

    #[test]
    fn a_goodbye_is_heard() {
        let mut two = Two::meet();

        two.computer.say_goodbye(Goodbye::Forgets);

        let (_, by_phone) = two.talk_until_silent();

        assert_eq!(by_phone, [Heard::Goodbye(Goodbye::Forgets)]);
        assert_eq!(two.computer.next(two.now), Next::Over);
    }
}
