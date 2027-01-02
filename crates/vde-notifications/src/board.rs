use std::{
    sync::mpsc::Sender,
    time::{Duration, Instant},
};

use jiff::{Timestamp, ZonedDateTime};
use parking_lot::{Condvar, Mutex};
use vde_core::Picture;
use vde_dates::QuietSchedule;
use vde_toolkit::{
    Art,
    config::{Notifications, QuietHours},
};

use crate::{
    error::{Error, Result},
    notice::{DEFAULT, Notice, Urgency},
    picture,
};

const MOST: usize = 50;
const MOST_MISSED: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Expired = 1,
    Dismissed = 2,
    Withdrawn = 3,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    Closed {
        id: u32,
        why: Why,
        to: Option<String>,
    },
    Chosen {
        id: u32,
        action: String,
        to: Option<String>,
    },
    Replied {
        id: u32,
        text: String,
        to: Option<String>,
    },
    Raise {
        id: u32,
        program: String,
        closes: bool,
    },
    Missed {
        count: usize,
    },
}

type Tells = Box<dyn Fn() + Send>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Notices,
    Levels,
}

#[derive(Clone, Debug)]
pub struct Seen {
    pub notice: Notice,
    pub age: Duration,
}

struct Shown {
    notice: Notice,
    ends: Option<Instant>,
    rests: Option<Duration>,
    came: Instant,
}

struct Pinned {
    notices: Vec<Shown>,
    missed: Vec<Notice>,
    held: Vec<u32>,
    lookers: Vec<Option<String>>,
    is_away: bool,
    is_locked: bool,
    notices_stay: bool,
    is_filmed: bool,
    is_filled: bool,
    quiet: QuietSchedule,
    last: u32,
    is_lost: bool,
    tells: [Option<Tells>; 2],
}

pub struct Board {
    pinned: Mutex<Pinned>,
    is_changed: Condvar,
    clock: Condvar,
    says: Sender<Said>,
}

pub fn ends_at(now: Instant, lasts: Option<Duration>) -> Option<Instant> {
    lasts.and_then(|lasts| now.checked_add(lasts))
}

fn due(
    entries: impl IntoIterator<Item = (u32, Option<Instant>)>,
    at: Instant,
) -> (Vec<u32>, Option<Instant>) {
    let mut expired = Vec::new();
    let mut next: Option<Instant> = None;

    for (id, ends) in entries {
        let Some(ends) = ends else {
            continue;
        };

        if ends <= at {
            expired.push(id);
        } else {
            next = Some(next.map_or(ends, |earliest| earliest.min(ends)));
        }
    }

    (expired, next)
}

impl Sort {
    const fn holds(self, notice: &Notice) -> bool {
        match self {
            Self::Notices => !notice.is_a_level,
            Self::Levels => notice.is_a_level,
        }
    }
}

impl Shown {
    fn rest(&mut self, now: Instant) {
        if let Some(ends) = self.ends.take() {
            self.rests = Some(ends.saturating_duration_since(now));
        }
    }

    fn go_on(&mut self, now: Instant) {
        if let Some(rests) = self.rests.take() {
            self.ends = ends_at(now, Some(rests));
        }
    }

    fn turns_older_at(&self, now: Instant) -> Option<Instant> {
        const MINUTE: u64 = 60;
        const HOUR: u64 = 60 * MINUTE;
        const DAY: u64 = 24 * HOUR;

        let age = now.saturating_duration_since(self.came).as_secs();
        let step = match age {
            ..HOUR => MINUTE,
            HOUR..DAY => HOUR,
            _ => DAY,
        };

        self.came
            .checked_add(Duration::from_secs((age / step + 1) * step))
    }
}

impl Pinned {
    fn numbered(&mut self, mut notice: Notice, replaces: u32) -> Notice {
        let id = if replaces == 0 {
            let mut candidate = self.last.checked_add(1).unwrap_or(1);

            while self.is_in_use(candidate) {
                candidate = candidate.checked_add(1).unwrap_or(1);
            }

            self.last = candidate;
            candidate
        } else {
            self.last = self.last.max(replaces);
            replaces
        };

        if let Some(before) = self.known(id) {
            notice.keeps_the_pictures_of(before);
        }

        Notice { id, ..notice }
    }

    fn known(&self, id: u32) -> Option<&Notice> {
        self.notices
            .iter()
            .map(|shown| &shown.notice)
            .chain(&self.missed)
            .find(|notice| notice.id == id)
    }

    const fn is_unseen(&self) -> bool {
        self.is_away || self.is_locked
    }

    fn settle_time(&mut self, now: Instant) {
        let is_unseen = self.is_unseen();
        let Self {
            notices,
            held,
            notices_stay,
            ..
        } = self;

        for shown in notices {
            let waits_to_be_seen = (is_unseen || *notices_stay) && !shown.notice.is_a_level;

            if waits_to_be_seen || held.contains(&shown.notice.id) {
                shown.rest(now);
            } else {
                shown.go_on(now);
            }
        }
    }

    fn is_in_use(&self, id: u32) -> bool {
        self.notices.iter().any(|shown| shown.notice.id == id)
            || self.missed.iter().any(|known| known.id == id)
    }

    fn next_turn_of_an_age(&self, now: Instant) -> Option<Instant> {
        self.notices
            .iter()
            .filter_map(|shown| shown.turns_older_at(now))
            .min()
    }

    fn keeps_few_wide_pictures(&mut self) {
        const MOST_WIDE: usize = 6;

        let wide = self
            .notices
            .iter_mut()
            .rev()
            .filter_map(|shown| shown.notice.picture.as_mut())
            .filter(|art| art.is_wide);

        for art in wide.skip(MOST_WIDE) {
            *art = picture::face_of(&art.picture.copied(), false);
        }
    }
}

impl Board {
    pub fn new(says: Sender<Said>) -> Self {
        Self {
            pinned: Mutex::new(Pinned {
                notices: Vec::new(),
                missed: Vec::new(),
                held: Vec::new(),
                lookers: Vec::new(),
                is_away: false,
                is_locked: false,
                notices_stay: false,
                is_filmed: false,
                is_filled: false,
                quiet: QuietSchedule::default(),
                last: 0,
                is_lost: false,
                tells: [None, None],
            }),
            is_changed: Condvar::new(),
            clock: Condvar::new(),
            says,
        }
    }

    pub fn pin(&self, notice: Notice, replaces: u32, ends: Option<Instant>) -> u32 {
        let mut pinned = self.pinned.lock();

        let now = Instant::now();
        let notice = pinned.numbered(notice, replaces);
        let id = notice.id;

        if !pinned.lookers.is_empty() && !notice.is_passing {
            self.put_into_the_centre(&mut pinned, notice);
            return id;
        }

        let was_missed = pinned.missed.len();
        let shown = Shown {
            notice,
            ends,
            rests: None,
            came: now,
        };

        pinned.missed.retain(|known| known.id != id);

        match pinned
            .notices
            .iter_mut()
            .find(|known| known.notice.id == id)
        {
            Some(known) => *known = shown,
            None => pinned.notices.push(shown),
        }

        pinned.settle_time(now);
        pinned.keeps_few_wide_pictures();

        let over = pinned.notices.len().saturating_sub(MOST);
        let gone: Vec<Notice> = pinned
            .notices
            .drain(..over)
            .map(|shown| shown.notice)
            .collect();

        self.set_aside(&mut pinned, gone);

        if over == 0 && pinned.missed.len() != was_missed {
            self.count(&pinned);
        }

        self.clock.notify_one();
        self.tell(&pinned);
        id
    }

    pub fn is_of(&self, id: u32, sandbox: &str) -> bool {
        self.pinned
            .lock()
            .known(id)
            .is_some_and(|notice| notice.sandbox.as_deref() == Some(sandbox))
    }

    pub fn miss(&self, notice: Notice, replaces: u32) -> u32 {
        let mut pinned = self.pinned.lock();

        let notice = Notice {
            was_never_shown: true,
            ..pinned.numbered(notice, replaces)
        };
        let id = notice.id;

        self.put_into_the_centre(&mut pinned, notice);
        id
    }

    pub fn puts_pictures(
        &self,
        id: u32,
        ticket: u64,
        picture: Option<Art>,
        badge: Option<Picture>,
    ) {
        let mut pinned = self.pinned.lock();

        let is_missed = pinned.missed.iter().any(|known| known.id == id);
        let Pinned {
            notices, missed, ..
        } = &mut *pinned;

        let Some(notice) = notices
            .iter_mut()
            .map(|shown| &mut shown.notice)
            .chain(missed)
            .find(|notice| notice.id == id && notice.awaits == Some(ticket))
        else {
            return;
        };

        notice.awaits = None;
        notice.picture = picture.or_else(|| notice.picture.take());
        notice.badge = badge.or_else(|| notice.badge.take());

        if is_missed {
            narrowed(notice);
            self.count(&pinned);
        } else {
            pinned.keeps_few_wide_pictures();
        }

        self.tell(&pinned);
    }

    pub fn put_away(&self, id: u32) {
        let mut pinned = self.pinned.lock();

        let gone: Vec<Notice> = pinned
            .notices
            .extract_if(.., |shown| shown.notice.id == id)
            .map(|shown| shown.notice)
            .collect();

        if gone.is_empty() {
            return;
        }

        self.set_aside(&mut pinned, gone);
        self.tell(&pinned);
    }

    pub fn close(&self, ids: &[u32], why: Why) {
        let mut pinned = self.pinned.lock();

        let was_missed = pinned.missed.len();
        let Pinned {
            notices, missed, ..
        } = &mut *pinned;

        let gone: Vec<(u32, Option<String>)> = notices
            .extract_if(.., |shown| ids.contains(&shown.notice.id))
            .map(|shown| shown.notice)
            .chain(missed.extract_if(.., |notice| ids.contains(&notice.id)))
            .map(|notice| (notice.id, notice.from))
            .collect();

        if gone.is_empty() {
            return;
        }

        for (id, to) in gone {
            self.say(Said::Closed { id, why, to });
        }

        if pinned.missed.len() != was_missed {
            self.count(&pinned);
        }

        self.tell(&pinned);
    }

    pub fn looked_at_by(&self, looker: Option<String>) {
        let mut pinned = self.pinned.lock();

        if !pinned.lookers.contains(&looker) {
            pinned.lookers.push(looker);
        }

        let gone: Vec<Notice> = pinned.notices.drain(..).map(|shown| shown.notice).collect();

        if !gone.is_empty() {
            self.set_aside(&mut pinned, gone);
            self.tell(&pinned);
        }
    }

    pub fn looked_away_by(&self, looker: Option<&str>) {
        self.pinned
            .lock()
            .lookers
            .retain(|known| known.as_deref() != looker);
    }

    pub fn has_left(&self, name: &str) {
        let mut pinned = self.pinned.lock();

        pinned
            .lookers
            .retain(|looker| looker.as_deref() != Some(name));

        let forgets = |notice: &mut Notice| {
            let is_of_the_gone = notice.reply.is_some() && notice.from.as_deref() == Some(name);

            if is_of_the_gone {
                notice.reply = None;
            }

            is_of_the_gone
        };
        let Pinned {
            notices, missed, ..
        } = &mut *pinned;

        let (mut shown, mut kept) = (false, false);

        for one in notices {
            shown |= forgets(&mut one.notice);
        }

        for notice in missed {
            kept |= forgets(notice);
        }

        if kept {
            self.count(&pinned);
        }

        if shown || kept {
            self.tell(&pinned);
        }
    }

    pub fn person_is_away(&self, is_away: bool) {
        self.changes_who_sees(|pinned| pinned.is_away = is_away);
    }

    pub fn screen_is_locked(&self, is_locked: bool) {
        self.changes_who_sees(|pinned| pinned.is_locked = is_locked);
    }

    pub fn is_locked(&self) -> bool {
        self.pinned.lock().is_locked
    }

    pub fn notices_stay(&self, stay: bool) {
        self.changes_who_sees(|pinned| pinned.notices_stay = stay);
    }

    pub fn screen_shows(&self, is_filmed: bool, is_filled: bool) {
        let mut pinned = self.pinned.lock();

        pinned.is_filmed = is_filmed;
        pinned.is_filled = is_filled;
    }

    pub fn is_kept_quiet_by(&self, wanted: &Notifications, at: &ZonedDateTime) -> bool {
        let pinned = self.pinned.lock();

        pinned.quiet.is_quiet(wanted, at)
            || (wanted.quiet_while_filmed && pinned.is_filmed)
            || (wanted.quiet_in_full_screen && pinned.is_filled)
    }

    pub fn suppress_quiet_until(&self, until: Option<Timestamp>) {
        self.pinned.lock().quiet.set_suppressed_until(until);
    }

    pub fn quiet_suppressed_until(&self) -> Option<Timestamp> {
        self.pinned.lock().quiet.suppressed_until()
    }

    pub fn clear_expired_quiet(&self, at: Timestamp) {
        self.pinned.lock().quiet.clear_expired(at);
    }

    pub fn quiet_hours_changed(&self, before: &QuietHours, after: &QuietHours) {
        self.pinned.lock().quiet.settings_changed(before, after);
    }

    fn changes_who_sees(&self, change: impl FnOnce(&mut Pinned)) {
        let mut pinned = self.pinned.lock();

        let was_unseen = pinned.is_unseen();

        change(&mut pinned);

        if pinned.is_unseen() == was_unseen {
            return;
        }

        pinned.settle_time(Instant::now());
        self.clock.notify_one();
        self.tell(&pinned);
    }

    #[cfg(test)]
    pub fn ends_and_rests(&self, id: u32) -> Option<(Option<Instant>, Option<Duration>)> {
        self.pinned
            .lock()
            .notices
            .iter()
            .find(|shown| shown.notice.id == id)
            .map(|shown| (shown.ends, shown.rests))
    }

    #[cfg(test)]
    fn expire_at(&self, at: Instant) -> Option<Instant> {
        let mut pinned = self.pinned.lock();

        self.expire_due(&mut pinned, at)
    }

    fn expire_due(&self, pinned: &mut Pinned, at: Instant) -> Option<Instant> {
        let (expired, next) = due(
            pinned
                .notices
                .iter()
                .map(|shown| (shown.notice.id, shown.ends)),
            at,
        );

        if !expired.is_empty() {
            let gone: Vec<Notice> = pinned
                .notices
                .extract_if(.., |shown| expired.contains(&shown.notice.id))
                .map(|shown| shown.notice)
                .collect();

            self.set_aside(pinned, gone);
            self.tell(pinned);
        }

        next
    }

    pub fn keep_time(&self) {
        let mut pinned = self.pinned.lock();

        loop {
            if pinned.is_lost {
                return;
            }

            let now = Instant::now();
            let expiry = self.expire_due(&mut pinned, now);
            let turn = (!pinned.is_unseen())
                .then(|| pinned.next_turn_of_an_age(now))
                .flatten();

            match expiry.into_iter().chain(turn).min() {
                Some(until) => {
                    self.clock.wait_until(&mut pinned, until);

                    if turn.is_some_and(|turn| turn <= Instant::now()) {
                        self.tell(&pinned);
                    }
                }

                None => {
                    self.clock.wait(&mut pinned);
                }
            }
        }
    }

    pub fn rests(&self, ids: &[u32]) {
        let mut pinned = self.pinned.lock();

        pinned.held = ids.to_vec();
        pinned.settle_time(Instant::now());
        self.clock.notify_one();
    }

    pub fn silence(&self, program: &str) {
        let mut pinned = self.pinned.lock();

        let gone: Vec<Notice> = pinned
            .notices
            .extract_if(.., |shown| {
                shown.notice.program.eq_ignore_ascii_case(program)
                    && shown.notice.urgency != Urgency::Critical
            })
            .map(|shown| shown.notice)
            .collect();

        if gone.is_empty() {
            return;
        }

        self.set_aside(&mut pinned, gone);
        self.tell(&pinned);
    }

    pub fn reply(&self, id: u32, text: &str) {
        let Some(notice) = self
            .notices()
            .into_iter()
            .chain(self.missed())
            .find(|notice| notice.id == id && notice.reply.is_some())
        else {
            return;
        };

        self.say(Said::Replied {
            id,
            text: text.to_owned(),
            to: notice.from,
        });

        if !notice.stays_after_an_action {
            self.close(&[id], Why::Dismissed);
        }
    }

    pub fn shown(&self, sort: Sort) -> Vec<Seen> {
        let now = Instant::now();

        self.pinned
            .lock()
            .notices
            .iter()
            .filter(|shown| sort.holds(&shown.notice))
            .map(|shown| Seen {
                notice: shown.notice.clone(),
                age: now.saturating_duration_since(shown.came),
            })
            .collect()
    }

    pub fn choose(&self, id: u32, action: &str) {
        let Some(notice) = self
            .notices()
            .into_iter()
            .chain(self.missed())
            .find(|notice| notice.id == id)
        else {
            return;
        };
        let closes = !notice.stays_after_an_action;

        if action == DEFAULT && !notice.has_a_default_action() && !notice.window_of.is_empty() {
            self.say(Said::Raise {
                id,
                program: notice.window_of,
                closes,
            });
            return;
        }

        self.say(Said::Chosen {
            id,
            action: action.to_owned(),
            to: notice.from,
        });

        if closes {
            self.close(&[id], Why::Dismissed);
        }
    }

    pub fn notices(&self) -> Vec<Notice> {
        self.pinned
            .lock()
            .notices
            .iter()
            .map(|shown| shown.notice.clone())
            .collect()
    }

    pub fn missed(&self) -> Vec<Notice> {
        self.pinned.lock().missed.clone()
    }

    pub fn how_many_were_missed(&self) -> usize {
        self.pinned.lock().missed.len()
    }

    pub fn tells(&self, sort: Sort, tells: impl Fn() + Send + 'static) {
        self.pinned.lock().tells[sort as usize] = Some(Box::new(tells));
    }

    pub fn is_lost(&self) {
        self.pinned.lock().is_lost = true;
        self.is_changed.notify_all();
        self.clock.notify_all();
    }

    pub fn wait_for(&self, sort: Sort) -> Result<()> {
        let mut pinned = self.pinned.lock();

        pinned.tells[sort as usize] = None;

        while !pinned.is_lost && !pinned.notices.iter().any(|shown| sort.holds(&shown.notice)) {
            self.is_changed.wait(&mut pinned);
        }

        if pinned.is_lost {
            Err(Error::CompositorGone)
        } else {
            Ok(())
        }
    }

    fn put_into_the_centre(&self, pinned: &mut Pinned, notice: Notice) {
        pinned.notices.retain(|known| known.notice.id != notice.id);
        pinned.missed.retain(|known| known.id != notice.id);
        self.set_aside(pinned, vec![notice]);
        self.tell(pinned);
    }

    fn set_aside(&self, pinned: &mut Pinned, gone: Vec<Notice>) {
        if gone.is_empty() {
            return;
        }

        let (passing, kept): (Vec<Notice>, Vec<Notice>) =
            gone.into_iter().partition(|notice| notice.is_passing);

        pinned.missed.extend(kept.into_iter().map(|mut notice| {
            narrowed(&mut notice);
            notice
        }));

        let over = pinned.missed.len().saturating_sub(MOST_MISSED);

        for gone in passing.into_iter().chain(pinned.missed.drain(..over)) {
            self.say(Said::Closed {
                id: gone.id,
                why: Why::Expired,
                to: gone.from,
            });
        }

        self.count(pinned);
    }

    fn count(&self, pinned: &Pinned) {
        self.say(Said::Missed {
            count: pinned.missed.len(),
        });
    }

    fn say(&self, said: Said) {
        let _ = self.says.send(said);
    }

    fn tell(&self, pinned: &Pinned) {
        for tells in pinned.tells.iter().flatten() {
            tells();
        }

        self.is_changed.notify_all();
    }
}

fn narrowed(notice: &mut Notice) {
    if let Some(art) = notice.picture.as_mut().filter(|art| art.is_wide) {
        *art = picture::face_of(&art.picture.copied(), false);
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc,
            mpsc::{Receiver, channel},
        },
        thread,
        time::{Duration, Instant},
    };

    use vde_core::{Pixels, Size};

    use super::{Board, MOST, Said, Sort, Why, due, ends_at};
    use crate::{
        error::Error,
        notice::{Notice, Share, Urgency},
        picture::art_of,
    };

    fn board() -> (Board, Receiver<Said>) {
        let (says, said) = channel();

        (Board::new(says), said)
    }

    fn closed(id: u32) -> Said {
        Said::Closed {
            id,
            why: Why::Expired,
            to: None,
        }
    }

    fn notice(summary: &str) -> Notice {
        Notice::new("Program", summary, "", &[])
    }

    #[test]
    fn what_is_on_the_screen_is_among_the_missed_once_it_is_looked_for_there() {
        let (says, _heard) = channel();
        let board = Board::new(says);

        board.pin(notice("First"), 0, None);
        board.pin(
            notice("Second"),
            0,
            Some(Instant::now() + Duration::from_secs(9)),
        );
        board.looked_at_by(None);
        board.looked_away_by(None);

        assert!(board.notices().is_empty());
        assert_eq!(board.how_many_were_missed(), 2);
    }

    #[test]
    fn a_notice_that_replaces_another_keeps_its_place_and_outlives_its_time() {
        let (board, said) = board();
        let now = Instant::now();
        let soon = now + Duration::from_secs(1);

        let first = board.pin(notice("First"), 0, Some(soon));
        let second = board.pin(notice("Second"), 0, None);

        assert_eq!(board.pin(notice("First again"), first, None), first);
        assert_eq!(board.expire_at(soon + Duration::from_secs(1)), None);

        let shown: Vec<(u32, String)> = board
            .notices()
            .into_iter()
            .map(|notice| (notice.id, notice.summary))
            .collect();

        assert_eq!(
            shown,
            [
                (first, "First again".to_owned()),
                (second, "Second".to_owned())
            ]
        );
        assert!(said.try_recv().is_err());
    }

    #[test]
    fn time_rests_under_the_pointer_and_goes_on_with_what_was_left() {
        let (board, _said) = board();
        let lasts = Duration::from_secs(100);
        let now = Instant::now();

        let first = board.pin(notice("First"), 0, Some(now + lasts));
        let second = board.pin(notice("Second"), 0, Some(now + lasts));

        board.rests(&[first]);

        assert!(matches!(
            board.ends_and_rests(first),
            Some((None, Some(rests))) if rests > lasts.mul_f32(0.9)
        ));
        assert!(matches!(
            board.ends_and_rests(second),
            Some((Some(_), None))
        ));

        board.expire_at(now + lasts * 2);

        assert_eq!(board.notices().len(), 1);
        assert_eq!(board.notices()[0].id, first);

        board.rests(&[]);

        assert!(matches!(
            board.ends_and_rests(first),
            Some((Some(until), None))
                if until >= now + lasts.mul_f32(0.9) && until <= Instant::now() + lasts
        ));
    }

    #[test]
    fn time_stands_still_while_nobody_is_here_or_the_screen_is_locked() {
        let (board, _said) = board();
        let lasts = Duration::from_secs(100);
        let now = Instant::now();
        let level = Notice {
            is_passing: true,
            share: Some(Share::of(40)),
            is_a_level: true,
            ..notice("Loudness")
        };
        let rests = |board: &Board| -> Vec<bool> {
            [Sort::Notices, Sort::Levels]
                .into_iter()
                .flat_map(|sort| board.shown(sort))
                .map(|seen| matches!(board.ends_and_rests(seen.notice.id), Some((None, Some(_)))))
                .collect()
        };

        board.pin(notice("Before"), 0, Some(now + lasts));
        board.person_is_away(true);
        board.pin(notice("While away"), 0, Some(now + lasts));
        board.pin(level, 0, Some(now + lasts));

        assert_eq!(rests(&board), [true, true, false]);

        board.screen_is_locked(true);
        board.person_is_away(false);
        board.rests(&[]);
        board.expire_at(now + lasts * 2);

        assert_eq!(rests(&board), [true, true]);

        board.screen_is_locked(false);

        assert_eq!(rests(&board), [false, false]);
    }

    #[test]
    fn while_the_centre_is_open_what_comes_goes_straight_into_it() {
        let (board, said) = board();
        let urgent = Notice {
            urgency: Urgency::Critical,
            ..notice("Urgent")
        };
        let passing = Notice {
            is_passing: true,
            ..notice("Passing")
        };
        let looker = Some(":1.5".to_owned());
        let summaries = |notices: Vec<Notice>| -> Vec<String> {
            notices.into_iter().map(|notice| notice.summary).collect()
        };

        board.looked_at_by(looker.clone());

        let first = board.pin(urgent, 0, None);

        board.pin(notice("Plain"), 0, None);
        board.pin(passing, 0, None);
        board.pin(notice("Urgent again"), first, None);
        board.miss(notice("Urgent once more"), first);

        assert_eq!(summaries(board.notices()), ["Passing"]);
        assert_eq!(summaries(board.missed()), ["Plain", "Urgent once more"]);
        assert!(
            said.try_iter()
                .all(|said| !matches!(said, Said::Closed { .. }))
        );

        board.looked_away_by(looker.as_deref());
        board.pin(notice("After"), 0, None);

        assert_eq!(summaries(board.notices()), ["Passing", "After"]);
    }

    #[test]
    fn a_program_that_has_left_is_neither_answered_nor_looking() {
        let (board, said) = board();
        let asking = || Notice {
            reply: Some("Reply".to_owned()),
            from: Some(":1.7".to_owned()),
            ..notice("Asking")
        };

        let shown = board.pin(asking(), 0, None);
        let kept = board.miss(asking(), 0);

        board.looked_at_by(Some(":1.5".to_owned()));
        board.has_left(":1.5");

        let after = board.pin(notice("After"), 0, None);

        assert!(board.notices().iter().any(|notice| notice.id == after));

        said.try_iter().count();
        board.has_left(":1.7");

        assert!(
            board
                .missed()
                .iter()
                .chain(&board.notices())
                .all(|notice| notice.reply.is_none())
        );
        assert_eq!(
            said.try_iter().collect::<Vec<_>>(),
            [Said::Missed { count: 2 }]
        );

        board.reply(shown, "Hello");
        board.reply(kept, "Hello");

        assert!(said.try_iter().next().is_none());
    }

    #[test]
    fn an_answer_from_the_centre_reaches_the_program_that_asked() {
        let (board, said) = board();
        let asking = |stays_after_an_action| Notice {
            reply: Some("Reply".to_owned()),
            from: Some(":1.7".to_owned()),
            stays_after_an_action,
            ..notice("Asking")
        };
        let replied = |id| Said::Replied {
            id,
            text: "Hello".to_owned(),
            to: Some(":1.7".to_owned()),
        };

        let goes = board.miss(asking(false), 0);
        let stays = board.miss(asking(true), 0);

        said.try_iter().count();
        board.reply(goes, "Hello");
        board.reply(stays, "Hello");

        let told: Vec<Said> = said
            .try_iter()
            .filter(|said| matches!(said, Said::Replied { .. }))
            .collect();
        let kept: Vec<u32> = board.missed().iter().map(|notice| notice.id).collect();

        assert_eq!(told, [replied(goes), replied(stays)]);
        assert_eq!(kept, [stays]);
    }

    #[test]
    fn a_notice_that_is_put_away_waits_in_the_centre_and_is_not_over() {
        let (board, said) = board();
        let soon = Instant::now() + Duration::from_secs(1);

        let first = board.pin(notice("First"), 0, Some(soon));
        let second = board.pin(notice("Second"), 0, None);

        board.put_away(first);
        board.put_away(first);

        let shown: Vec<u32> = board.notices().iter().map(|notice| notice.id).collect();
        let missed: Vec<u32> = board.missed().iter().map(|notice| notice.id).collect();

        assert_eq!(shown, [second]);
        assert_eq!(missed, [first]);
        assert_eq!(
            said.try_iter().collect::<Vec<_>>(),
            [Said::Missed { count: 1 }]
        );
    }

    #[test]
    fn a_silenced_program_takes_what_it_shows_to_the_centre_but_not_what_is_urgent() {
        let (board, _said) = board();
        let urgent = Notice {
            urgency: Urgency::Critical,
            ..notice("Urgent")
        };

        let plain = board.pin(notice("Plain"), 0, None);
        let urgent = board.pin(urgent, 0, None);

        board.silence("program");

        let shown: Vec<u32> = board.notices().iter().map(|notice| notice.id).collect();
        let missed: Vec<u32> = board.missed().iter().map(|notice| notice.id).collect();

        assert_eq!(shown, [urgent]);
        assert_eq!(missed, [plain]);
    }

    #[test]
    fn an_answer_is_sent_only_where_one_was_asked_for_and_then_the_notice_goes() {
        let (board, said) = board();
        let asking = Notice {
            reply: Some("Reply".to_owned()),
            ..notice("Asking")
        };

        let plain = board.pin(notice("Plain"), 0, None);
        let asking = board.pin(asking, 0, None);

        board.reply(plain, "Hello");
        board.reply(asking, "Hello");

        assert_eq!(
            said.try_iter().collect::<Vec<_>>(),
            [
                Said::Replied {
                    id: asking,
                    text: "Hello".to_owned(),
                    to: None
                },
                Said::Closed {
                    id: asking,
                    why: Why::Dismissed,
                    to: None
                }
            ]
        );
    }

    #[test]
    fn a_program_is_told_once_why_its_notice_went() {
        let (board, said) = board();
        let soon = Instant::now() + Duration::from_secs(1);

        let id = board.pin(notice("First"), 0, Some(soon));

        board.close(&[id], Why::Withdrawn);
        board.close(&[id], Why::Dismissed);
        board.expire_at(soon + Duration::from_secs(1));

        assert_eq!(
            said.try_iter().collect::<Vec<_>>(),
            [Said::Closed {
                id,
                why: Why::Withdrawn,
                to: None
            }]
        );
    }

    #[test]
    fn an_action_ends_a_notice_unless_it_stays() {
        let (board, said) = board();
        let first = board.pin(notice("First"), 0, None);
        let second = board.pin(
            Notice {
                stays_after_an_action: true,
                ..notice("Second")
            },
            0,
            None,
        );

        board.choose(first, "reply");
        board.choose(second, "next");

        assert_eq!(board.notices().len(), 1);
        assert_eq!(said.try_iter().count(), 3);
    }

    #[test]
    fn what_has_no_action_of_its_own_brings_up_the_window_of_its_program_from_the_centre_too() {
        let (board, said) = board();
        let of_a_program = |stays_after_an_action| Notice {
            window_of: "org.example.Mail".to_owned(),
            from: Some(":1.7".to_owned()),
            stays_after_an_action,
            ..notice("Mail")
        };

        let shown = board.pin(of_a_program(true), 0, None);
        let missed = board.miss(of_a_program(false), 0);

        board.choose(shown, "default");
        board.choose(missed, "default");
        board.choose(shown, "reply");
        board.choose(999, "default");

        let raised = |id, closes| Said::Raise {
            id,
            program: "org.example.Mail".to_owned(),
            closes,
        };
        let told: Vec<Said> = said
            .try_iter()
            .filter(|said| !matches!(said, Said::Missed { .. }))
            .collect();

        assert_eq!(
            told,
            [
                raised(shown, false),
                raised(missed, true),
                Said::Chosen {
                    id: shown,
                    action: "reply".to_owned(),
                    to: Some(":1.7".to_owned()),
                }
            ]
        );
        assert_eq!(board.how_many_were_missed(), 1);
    }

    #[test]
    fn a_program_that_never_stops_pushes_out_the_oldest() {
        let (board, said) = board();

        for _ in 0..MOST + 3 {
            board.pin(notice("Again"), 0, None);
        }

        assert_eq!(board.notices().len(), MOST);
        assert_eq!(board.notices()[0].id, 4);
        assert_eq!(said.try_iter().last(), Some(Said::Missed { count: 3 }));
    }

    #[test]
    fn only_the_newest_few_notices_keep_a_wide_picture() {
        let (board, _said) = board();
        let pixels = Pixels::clear(Size {
            width: 400,
            height: 200,
        });

        for _ in 0..10 {
            let shown = Notice {
                picture: Some(art_of(&pixels, false)),
                ..notice("View")
            };

            board.pin(shown, 0, None);
        }

        let wide: Vec<bool> = board
            .notices()
            .iter()
            .filter_map(|one| one.picture.as_ref())
            .map(|art| art.is_wide)
            .collect();

        assert_eq!(
            wide,
            [
                false, false, false, false, true, true, true, true, true, true
            ]
        );
    }

    #[test]
    fn what_was_not_seen_is_kept_until_it_is_looked_through() {
        let (board, said) = board();
        let soon = Instant::now() + Duration::from_secs(1);

        let first = board.pin(notice("First"), 0, Some(soon));
        let second = board.miss(notice("Second"), 0);
        let passing = Notice {
            is_passing: true,
            ..notice("Passing")
        };
        let passing = board.pin(passing, 0, Some(soon));

        board.expire_at(soon);

        let missed: Vec<u32> = board.missed().iter().map(|notice| notice.id).collect();

        assert_eq!(missed, [second, first]);
        assert!(board.notices().is_empty());
        assert!(said.try_iter().all(|said| said != closed(first)));

        board.pin(notice("Second again"), second, None);

        assert_eq!(board.how_many_were_missed(), 1);

        board.close(&[first, second], Why::Dismissed);

        assert!(board.missed().is_empty() && board.notices().is_empty());
        assert!(said.try_iter().any(|said| {
            said == Said::Closed {
                id: first,
                why: Why::Dismissed,
                to: None,
            }
        }));
        assert_ne!(passing, 0);
    }

    #[test]
    fn waiting_ends_with_a_notice_or_with_the_compositor() {
        let (board, _said) = board();

        board.pin(notice("First"), 0, None);

        assert!(board.wait_for(Sort::Notices).is_ok());

        board.is_lost();

        assert!(matches!(
            board.wait_for(Sort::Notices),
            Err(Error::CompositorGone)
        ));
    }

    #[test]
    fn a_number_a_program_named_is_not_given_out_again() {
        let (board, _said) = board();

        let named = board.pin(notice("Named"), 1, None);
        let next = board.pin(notice("Next"), 0, None);

        assert_eq!(named, 1);
        assert_ne!(next, 1);
        assert_ne!(next, 0);

        let high = board.pin(notice("High"), 10, None);
        let after_high = board.pin(notice("After"), 0, None);

        assert_eq!(high, 10);
        assert!(after_high > 10);

        let last = board.miss(notice("Last"), u32::MAX);
        let wrapped = board.pin(notice("Wrapped"), 0, None);

        assert_eq!(last, u32::MAX);
        assert_ne!(wrapped, 0);
        assert_ne!(wrapped, named);
        assert_ne!(wrapped, next);
    }

    #[test]
    fn what_is_due_and_when_to_wake_next_are_found_without_waiting() {
        let now = Instant::now();
        let past = now;
        let later = now + Duration::from_secs(5);
        let latest = now + Duration::from_secs(20);

        assert_eq!(due([(1, None), (2, None)], now), (vec![], None));
        assert_eq!(
            due(
                [
                    (1, Some(past)),
                    (2, Some(latest)),
                    (3, Some(later)),
                    (4, None)
                ],
                now
            ),
            (vec![1], Some(later))
        );
        assert_eq!(
            due([(2, Some(latest)), (3, Some(later))], later),
            (vec![3], Some(latest))
        );
        assert_eq!(ends_at(now, Some(Duration::MAX)), None);
        assert_eq!(ends_at(now, None), None);
    }

    #[test]
    fn one_clock_expires_many_notices_and_wakes_for_an_earlier_one() {
        let (says, _said) = channel();
        let board = Arc::new(Board::new(says));
        let clock = Arc::clone(&board);
        let keeper = thread::spawn(move || clock.keep_time());

        let now = Instant::now();
        let slow = board.pin(notice("Slow"), 0, Some(now + Duration::from_secs(60)));
        let fast = board.pin(notice("Fast"), 0, Some(now + Duration::from_millis(15)));

        for index in 0..30 {
            let offset = Duration::from_millis(10 + index);

            board.pin(notice("Many"), 0, Some(now + offset));
        }

        let until = Instant::now() + Duration::from_secs(5);

        while board.notices().len() > 1 {
            assert!(Instant::now() < until);

            thread::sleep(Duration::from_millis(5));
        }

        let left: Vec<u32> = board.notices().iter().map(|notice| notice.id).collect();

        assert_eq!(left, [slow]);
        assert_ne!(fast, slow);

        board.is_lost();
        keeper.join().unwrap();
    }

    #[test]
    fn cards_that_stay_do_not_expire_by_time_until_dismissed_or_withdrawn() {
        let (says, said) = channel();
        let board = Arc::new(Board::new(says));
        let now = Instant::now();

        board.notices_stay(true);

        let stayed = board.pin(notice("Stayed"), 0, Some(now + Duration::from_millis(20)));
        let withdrawn = board.pin(
            notice("Withdrawn"),
            0,
            Some(now + Duration::from_millis(20)),
        );

        assert_eq!(board.expire_at(now + Duration::from_secs(60)), None);
        assert_eq!(board.notices().len(), 2);

        board.close(&[withdrawn], Why::Withdrawn);

        assert_eq!(board.notices().len(), 1);
        assert_eq!(board.notices()[0].id, stayed);
        assert!(matches!(
            said.try_recv(),
            Ok(Said::Closed {
                id,
                why: Why::Withdrawn,
                ..
            }) if id == withdrawn
        ));

        board.close(&[stayed], Why::Dismissed);

        assert!(board.notices().is_empty());
    }
}
