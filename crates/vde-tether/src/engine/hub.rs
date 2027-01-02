use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

use parking_lot::{Mutex, MutexGuard};
use smol::{
    Executor, Task, Timer,
    channel::{Receiver, Sender, bounded},
    lock::Semaphore,
};

use super::{
    browse::BrowseState,
    computer::Hosting,
    events::{Event, Job, Refused, Settings},
    phone::Calls,
    pictures::Pictures,
    transfers::Transfers,
};
use crate::{
    coding::{Few, Text},
    frames::Goodbye,
    kept::{Kept, Known},
    keys::{Identity, NoChance, PictureId, PublicKey, by_chance},
    powers::{Power, Powers},
    pulse::{Pace, Part},
    shake::Seat,
    talk::{Heard, Next, NotTold, Talk},
    words::{Lasts, Picture, PictureWanted, Place, Who, Word},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Attention {
    #[default]
    Front,
    Behind,
    Resting,
}

pub(crate) struct Hub {
    pub(crate) part: Part,
    pub(crate) seat: Seat,
    pub(crate) identity: Identity,
    pub(crate) settings: Settings,
    pub(crate) files_at_once: Arc<Semaphore>,
    jobs: Sender<Job>,
    executor: Weak<Executor<'static>>,
    state: Mutex<State>,
}

pub(crate) struct State {
    pub(crate) kept: Kept,
    pub(crate) name: Text<64>,
    pub(crate) attention: Attention,
    pub(crate) ends: HashMap<(PublicKey, Seat), End>,
    pub(crate) transfers: Transfers,
    pub(crate) calls: Calls,
    pub(crate) hosting: Hosting,
    pub(crate) pictures: Pictures,
    pub(crate) browse: BrowseState,
    pub(crate) is_over: bool,
    lines: u64,
}

pub(crate) struct End {
    pub(crate) talk: Talk,
    pub(crate) line: Option<OpenLine>,
    pub(crate) is_near: bool,
    waits_for_who: bool,
    last_line: u64,
}

pub(crate) struct OpenLine {
    number: u64,
    pub(crate) place: SocketAddr,
    wake: Sender<()>,
    _stops_when_dropped: Sender<()>,
}

pub(crate) struct Opened {
    pub(crate) number: u64,
    pub(crate) woken: Receiver<()>,
    pub(crate) stopped: Receiver<()>,
}

pub(crate) enum Flow {
    GoesOn,
    Ends(Goodbye),
}

pub(crate) struct Founded {
    pub(crate) part: Part,
    pub(crate) seat: Seat,
    pub(crate) settings: Settings,
    pub(crate) kept: Kept,
    pub(crate) jobs: Sender<Job>,
    pub(crate) executor: Weak<Executor<'static>>,
}

impl Hub {
    const FILES_AT_ONCE: usize = 3;

    pub(crate) fn new(founded: Founded) -> Self {
        let Founded {
            part,
            seat,
            settings,
            kept,
            jobs,
            executor,
        } = founded;

        Self {
            part,
            seat,
            identity: kept.identity.clone(),
            files_at_once: Arc::new(Semaphore::new(Self::FILES_AT_ONCE)),
            jobs,
            executor,
            state: Mutex::new(State {
                kept,
                name: settings.name.clone(),
                attention: Attention::default(),
                ends: HashMap::new(),
                transfers: Transfers::default(),
                calls: Calls::default(),
                hosting: Hosting::default(),
                pictures: Pictures::default(),
                browse: BrowseState::default(),
                is_over: false,
                lines: 0,
            }),
            settings,
        }
    }

    pub(crate) fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock()
    }

    pub(crate) fn spawn(&self, work: impl Future<Output = ()> + Send + 'static) {
        if let Some(task) = self.task(work) {
            task.detach();
        }
    }

    pub(crate) fn task(&self, work: impl Future<Output = ()> + Send + 'static) -> Option<Task<()>> {
        self.executor.upgrade().map(|executor| executor.spawn(work))
    }

    pub(crate) fn happened(&self, event: Event) {
        let _ = self.jobs.try_send(Job::Happened(Box::new(event)));
    }

    pub(crate) fn tells_no_more(&self) {
        self.jobs.close();
    }

    pub(crate) fn has_much_to_tell(&self) -> bool {
        const MOST: usize = 1024;

        self.jobs.len() > MOST
    }

    pub(crate) fn save(&self, state: &State) {
        if self.seat == Seat::Main {
            let _ = self.jobs.try_send(Job::Save(state.kept.written()));
        }
    }

    pub(crate) fn pace(&self, attention: Attention) -> Pace {
        match attention {
            Attention::Front => self.settings.quick,
            Attention::Behind | Attention::Resting => self.settings.slow,
        }
    }

    pub(crate) fn who(&self, state: &State, with: &PublicKey) -> Who {
        Who {
            name: state.name.clone(),
            kind: self.settings.kind,
            system: self.settings.system.clone(),
            version: self.settings.version.clone(),
            can: self.settings.can,
            allows: state.known(with).map_or(Powers::NONE, |known| known.may),
            places: Few::first(state.hosting.places.iter().copied().map(Place::from)),
        }
    }

    pub(crate) fn say_who(&self, state: &mut State, with: &PublicKey) {
        let who = self.who(state, with);

        self.tell_end(state, with, self.seat, who.into());
    }

    pub(crate) fn say_who_to_all(&self) {
        let mut state = self.state();

        let all: Vec<PublicKey> = state.kept.others.iter().map(|known| known.key).collect();

        for with in all {
            if state.ends.contains_key(&(with, self.seat)) {
                self.say_who(&mut state, &with);
            }
        }
    }

    pub(crate) fn tell(&self, with: &PublicKey, word: Word) -> Result<(), Refused> {
        let mut state = self.state();

        if state.is_over {
            return Err(Refused::Stopped);
        }

        let known = state.known(with).ok_or(Refused::Unknown)?;

        if let Some(power) = word.needs()
            && !known.allows.has(power)
        {
            return Err(Refused::NotAllowed { power });
        }

        let end = self.end(&mut state, with, self.seat);

        if matches!(word.lasts(), Lasts::Shortly | Lasts::ForNow) && !end.is_near {
            return Err(Refused::Away);
        }

        self.told(end, word)
    }

    pub(crate) fn tell_end(&self, state: &mut State, with: &PublicKey, seat: Seat, word: Word) {
        if let Err(refused) = self.told(self.end(state, with, seat), word) {
            tracing::debug!(%refused, "a word of the line itself was not told");
        }
    }

    fn told(&self, end: &mut End, word: Word) -> Result<(), Refused> {
        let now = Instant::now();

        match end.talk.tell(word.clone(), now) {
            Ok(()) => {}
            Err(NotTold::TooLong) => return Err(Refused::LongerThanAWord),

            Err(NotTold::TooMuchWaits) => {
                if end.line.is_some() {
                    return Err(Refused::TooMuchWaits);
                }

                end.talk.begin_anew(number().unwrap_or_default());
                end.talk
                    .tell(word, now)
                    .map_err(|_| Refused::TooMuchWaits)?;
            }
        }

        end.wake();
        Ok(())
    }

    pub(crate) fn end<'a>(
        &self,
        state: &'a mut State,
        with: &PublicKey,
        seat: Seat,
    ) -> &'a mut End {
        let pace = self.pace(state.attention);

        state.ends.entry((*with, seat)).or_insert_with(|| End {
            talk: Talk::new(
                number().unwrap_or_default(),
                self.part,
                pace,
                Instant::now(),
            ),
            line: None,
            is_near: false,
            waits_for_who: false,
            last_line: 0,
        })
    }

    pub(crate) fn line_opens(
        &self,
        with: &PublicKey,
        seat: Seat,
        place: SocketAddr,
    ) -> Option<Opened> {
        let mut state = self.state();

        if state.is_over || state.known(with).is_none() {
            return None;
        }

        state.lines += 1;

        let number = state.lines;
        let pace = self.pace(state.attention);
        let part = self.part;
        let end = self.end(&mut state, with, seat);
        let (wake, woken) = bounded(1);
        let (stop, stopped) = bounded(1);

        end.talk.opened(part, pace, Instant::now());
        end.last_line = number;
        end.line = Some(OpenLine {
            number,
            place,
            wake,
            _stops_when_dropped: stop,
        });

        Some(Opened {
            number,
            woken,
            stopped,
        })
    }

    pub(crate) fn line_closes(self: &Arc<Self>, with: &PublicKey, seat: Seat, number: u64) {
        let mut state = self.state();

        let is_known = state.known(with).is_some();
        let Some(end) = state.ends.get_mut(&(*with, seat)) else {
            return;
        };

        if end.line.take_if(|line| line.number == number).is_none() {
            return;
        }

        end.talk.closed();

        if !is_known || seat != self.seat {
            state.ends.remove(&(*with, seat));
            return;
        }

        if end.is_near {
            let hub = Arc::downgrade(self);
            let with = *with;
            let grace = self.settings.grace;

            self.spawn(async move {
                Timer::after(grace).await;

                if let Some(hub) = hub.upgrade() {
                    hub.stays_away(&with, seat, number);
                }
            });
        }
    }

    fn stays_away(&self, with: &PublicKey, seat: Seat, number: u64) {
        let mut state = self.state();

        let Some(end) = state.ends.get_mut(&(*with, seat)) else {
            return;
        };

        if end.line.is_none() && end.is_near && end.last_line == number {
            end.is_near = false;
            state.browse.cancel_for(with);
            self.happened(Event::Away { other: *with });
        }
    }

    pub(crate) fn next_of_line(&self, with: &PublicKey, seat: Seat, number: u64) -> Next {
        let mut state = self.state();

        state
            .ends
            .get_mut(&(*with, seat))
            .filter(|end| end.has_line(number))
            .map_or(Next::Over, |end| end.talk.next(Instant::now()))
    }

    pub(crate) fn heard(
        self: &Arc<Self>,
        with: &PublicKey,
        seat: Seat,
        number: u64,
        frame: &[u8],
    ) -> Flow {
        let mut state = self.state();

        let Some(end) = state
            .ends
            .get_mut(&(*with, seat))
            .filter(|end| end.has_line(number))
        else {
            return Flow::Ends(Goodbye::Replaced);
        };

        let heard = end.talk.heard(frame, Instant::now());

        end.wake();

        match heard {
            None => {}
            Some(Heard::Strange(garbled)) => tracing::warn!(%garbled, "a strange word"),
            Some(Heard::Goodbye(why)) => return Flow::Ends(why),
            Some(Heard::Greeted { is_fresh }) => self.greeted(&mut state, with, seat, is_fresh),
            Some(Heard::Word(word)) => self.hears(&mut state, with, seat, word),
        }

        Flow::GoesOn
    }

    fn greeted(self: &Arc<Self>, state: &mut State, with: &PublicKey, seat: Seat, is_fresh: bool) {
        if seat == self.seat {
            let is_met = state.known(with).is_some_and(Known::has_introduced_itself);
            let end = self.end(state, with, seat);

            end.waits_for_who |= is_fresh && !is_met;

            if !end.waits_for_who && (!end.is_near || is_fresh) {
                self.is_near(end, with, is_fresh);
            }
        }

        if is_fresh {
            let who = self.who(state, with);

            self.tell_end(state, with, seat, who.into());
            self.offers_again(state, with, seat);
        }

        self.transfers_look_up(state, with);
    }

    fn is_near(&self, end: &mut End, with: &PublicKey, is_fresh: bool) {
        end.is_near = true;
        end.waits_for_who = false;
        self.happened(Event::Near {
            other: *with,
            is_fresh,
        });
    }

    fn hears(self: &Arc<Self>, state: &mut State, with: &PublicKey, seat: Seat, word: Word) {
        let Some(known) = state.known_mut(with) else {
            return;
        };

        if let Some(power) = word.needs()
            && !known.may.has(power)
        {
            tracing::debug!(?power, "a word was dropped that is not allowed");
            return;
        }

        match word {
            Word::Who(who) => {
                if seat != self.seat {
                    return;
                }

                if known.said(&who) {
                    let allows_browse = known.allows.has(Power::BrowseFiles);
                    let other = known.clone();

                    if !allows_browse {
                        state.browse.cancel_for(with);
                    }

                    self.save(state);
                    self.happened(Event::Met { other });
                }

                let end = self.end(state, with, seat);

                if end.waits_for_who {
                    self.is_near(end, with, true);
                }
            }

            Word::Offering(offer) => self.offered(state, with, seat, offer),
            Word::Taken(taken) => self.taken(state, with, taken.transfer),
            Word::Arrived(arrived) => self.arrived(state, with, arrived.transfer),
            Word::Stopped(stopped) => self.stopped_by_them(state, with, stopped),
            Word::BrowseWanted(wanted) => self.browse_wanted(state, with, seat, wanted.session),
            Word::BrowseRefused(refused) => self.browse_refused(state, with, refused.session),

            Word::PictureWanted(PictureWanted { picture }) => match state.pictures.get(picture) {
                Some(bytes) => {
                    if let Ok(bytes) = crate::Blob::new(bytes.to_vec()) {
                        self.tell_end(state, with, seat, Picture { picture, bytes }.into());
                    }
                }

                None => self.happened(Event::PictureMissed { by: *with, picture }),
            },

            Word::Picture(Picture { picture, bytes }) => {
                if PictureId::of(&bytes) == picture {
                    state.pictures.keep(Arc::from(bytes.into_bytes()));
                    self.happened(Event::PictureArrived { by: *with, picture });
                }
            }

            word => {
                for picture in pictures_of(&word) {
                    if state.pictures.get(picture).is_none() {
                        self.tell_end(state, with, seat, PictureWanted { picture }.into());
                    }
                }

                self.happened(Event::Told { by: *with, word });
            }
        }
    }

    pub(crate) fn forget(&self, with: &PublicKey, why: Option<Goodbye>) -> bool {
        let mut state = self.state();

        if state.known(with).is_none() {
            return false;
        }

        state.kept.others = Few::first(
            std::mem::take(&mut state.kept.others)
                .into_vec()
                .into_iter()
                .filter(|known| known.key != *with),
        );

        if why.is_some() {
            let before = std::mem::take(&mut state.kept.forgotten).into_vec();

            state.kept.forgotten = Few::first(
                [*with]
                    .into_iter()
                    .chain(before.into_iter().filter(|one| one != with)),
            );
        }

        let seats: Vec<Seat> = state
            .ends
            .keys()
            .filter(|(key, _)| key == with)
            .map(|(_, seat)| *seat)
            .collect();

        for seat in seats {
            if let (Some(why), Some(end)) = (why, state.ends.get_mut(&(*with, seat)))
                && end.line.is_some()
            {
                end.talk.say_goodbye(why);
                end.wake();
            } else {
                state.ends.remove(&(*with, seat));
            }
        }

        state.transfers.forget(with);
        state.calls.forget(with);
        state.browse.cancel_for(with);
        self.save(&state);
        true
    }

    pub(crate) fn attend(&self, attention: Attention) {
        let mut state = self.state();
        let pace = self.pace(attention);

        state.attention = attention;

        for end in state.ends.values_mut() {
            if attention == Attention::Resting {
                end.talk.say_goodbye(Goodbye::Rests);
            } else {
                end.talk.take_pace(pace);
            }

            end.wake();
        }
    }

    pub(crate) fn ask_all(&self) {
        const PATIENCE: Duration = Duration::from_millis(500);

        for end in self.state().ends.values_mut() {
            end.talk.ask_now(PATIENCE);
            end.wake();
        }
    }

    pub(crate) fn say_goodbye_to_all(&self) {
        let mut state = self.state();

        state.is_over = true;
        state.transfers = Transfers::default();
        state.calls = Calls::default();
        state.hosting = Hosting::default();
        state.browse.cancel_all();

        for end in state.ends.values_mut() {
            end.talk.say_goodbye(Goodbye::Stops);
            end.wake();
        }
    }

    pub(crate) fn has_lines(&self) -> bool {
        self.state().ends.values().any(|end| end.line.is_some())
    }
}

impl State {
    pub(crate) fn known(&self, with: &PublicKey) -> Option<&Known> {
        self.kept.others.iter().find(|known| known.key == *with)
    }

    pub(crate) fn known_mut(&mut self, with: &PublicKey) -> Option<&mut Known> {
        self.kept.others.each_mut().find(|known| known.key == *with)
    }

    pub(crate) fn place_of(&self, with: &PublicKey, seat: Seat) -> Option<SocketAddr> {
        self.ends
            .get(&(*with, seat))?
            .line
            .as_ref()
            .map(|line| line.place)
    }
}

impl End {
    pub(crate) fn wake(&self) {
        if let Some(line) = &self.line {
            let _ = line.wake.try_send(());
        }
    }

    fn has_line(&self, number: u64) -> bool {
        self.line.as_ref().is_some_and(|line| line.number == number)
    }
}

pub(crate) fn number() -> Result<u64, NoChance> {
    by_chance().map(u64::from_le_bytes)
}

fn pictures_of(word: &Word) -> impl Iterator<Item = PictureId> {
    match word {
        Word::Notice(notice) => [notice.app_picture, notice.picture],
        Word::Playing(playing) => [playing.art, None],
        _ => [None, None],
    }
    .into_iter()
    .flatten()
}
