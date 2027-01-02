use std::{
    collections::{HashMap, VecDeque},
    net::SocketAddr,
    sync::Arc,
    time::{Duration, Instant},
};

use smol::{
    Timer,
    channel::{Receiver, Sender, bounded},
    lock::Mutex,
    unblock,
};

use super::{
    carrying,
    events::{CarryEnded, Event, Refused},
    hub::{Hub, State},
};
use crate::{
    carry::{Destination, Giving, Item, Source, Taking},
    coding::{Few, Text},
    keys::{PublicKey, TransferId},
    powers::Power,
    pulse::Part,
    shake::Seat,
    words::{Arrived, FileOffer, Offering, Refusal, StopReason, Stopped, Taken, Word},
};

const MOST_FROM_ONE: usize = 32;
const MOST_FINISHED: usize = 256;
const TOLD_EVERY: Duration = Duration::from_millis(200);

pub(crate) enum Machine {
    Giving(Giving),
    Taking(Box<Taking>),
}

pub struct Sending {
    pub transfer: TransferId,
    pub offered_as: FileOffer,
    pub items: Vec<Item>,
    pub source: Box<dyn Source>,
}

#[derive(Default)]
pub(crate) struct Transfers {
    all: HashMap<TransferId, Transfer>,
    finished: VecDeque<(PublicKey, TransferId)>,
}

struct Transfer {
    with: PublicKey,
    seat: Seat,
    offer: Offering,
    stage: Stage,
    gives: bool,
    is_carried: bool,
    waits_for_its_offer: bool,
    told_at: Option<Instant>,
    reached: u64,
    machine: Option<Arc<Mutex<Machine>>>,
    runner: Option<Sender<()>>,
    poke: Sender<()>,
    poked: Receiver<()>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Offered,
    Goes,
}

pub(crate) struct Run {
    pub(crate) machine: Arc<Mutex<Machine>>,
    pub(crate) stopped: Receiver<()>,
    pub(crate) poked: Receiver<()>,
}

pub(crate) enum Standing {
    Goes(Run),
    Finished,
    Unknown,
}

pub(crate) struct Dialed {
    pub(crate) with: PublicKey,
    pub(crate) place: Option<SocketAddr>,
    pub(crate) reached: u64,
    pub(crate) poked: Receiver<()>,
}

impl Transfer {
    fn new(with: PublicKey, seat: Seat, offer: Offering, machine: Option<Machine>) -> Self {
        let (poke, poked) = bounded(1);

        Self {
            with,
            seat,
            offer,
            stage: Stage::Offered,
            gives: machine.is_some(),
            is_carried: false,
            waits_for_its_offer: false,
            told_at: None,
            reached: 0,
            machine: machine.map(|machine| Arc::new(Mutex::new(machine))),
            runner: None,
            poke,
            poked,
        }
    }
}

impl Transfers {
    pub(crate) fn forget(&mut self, with: &PublicKey) {
        self.all.retain(|_, transfer| transfer.with != *with);
    }

    fn finish(&mut self, with: PublicKey, transfer: TransferId) {
        self.finished.push_back((with, transfer));

        if self.finished.len() > MOST_FINISHED {
            self.finished.pop_front();
        }
    }
}

impl Hub {
    pub(crate) fn offer(
        self: &Arc<Self>,
        with: &PublicKey,
        sending: Sending,
    ) -> Result<(), Refused> {
        let Sending {
            transfer,
            offered_as,
            items,
            source,
        } = sending;
        let mut state = self.state();

        if state.is_over {
            return Err(Refused::Stopped);
        }

        let known = state.known(with).ok_or(Refused::Unknown)?;

        if !known.allows.has(Power::SendFiles) {
            return Err(Refused::NotAllowed {
                power: Power::SendFiles,
            });
        }

        if items.is_empty() {
            return Err(Refused::Nothing);
        }

        let offer = Offering {
            transfer,
            offered_as,
            count: items.len() as u32,
            bytes: items.iter().map(Item::size).sum(),
            names: Few::first(
                items
                    .iter()
                    .filter(|item| item.path.len() == 1)
                    .map(|item| Text::cut(&item.path[0])),
            ),
        };
        let machine = Machine::Giving(Giving::new(items, source));

        state.transfers.all.insert(
            transfer,
            Transfer::new(*with, self.seat, offer.clone(), Some(machine)),
        );
        self.tell_end(&mut state, with, self.seat, offer.into());
        Ok(())
    }

    pub(crate) fn accept(
        self: &Arc<Self>,
        transfer: TransferId,
        into: Box<dyn Destination>,
    ) -> Result<(), Refused> {
        let mut state = self.state();

        let standing = state
            .transfers
            .all
            .get_mut(&transfer)
            .filter(|standing| !standing.gives)
            .ok_or(Refused::NoSuchTransfer)?;

        if standing.stage != Stage::Offered {
            return Err(Refused::Answered);
        }

        standing.stage = Stage::Goes;
        standing.machine = Some(Arc::new(Mutex::new(Machine::Taking(Box::new(
            Taking::new(&standing.offer, into),
        )))));

        let (with, seat) = (standing.with, standing.seat);

        self.tell_end(&mut state, &with, seat, Taken { transfer }.into());
        self.carries(&mut state, transfer);
        Ok(())
    }

    pub(crate) fn refuse(
        self: &Arc<Self>,
        transfer: TransferId,
        why: Refusal,
    ) -> Result<(), Refused> {
        let mut state = self.state();

        let is_asked = state
            .transfers
            .all
            .get(&transfer)
            .is_some_and(|standing| !standing.gives && standing.stage == Stage::Offered);

        if !is_asked {
            return Err(Refused::NoSuchTransfer);
        }

        self.ends_for_both(&mut state, transfer, StopReason::Refused, Some(why));
        Ok(())
    }

    pub(crate) fn call_off(self: &Arc<Self>, transfer: TransferId) -> Result<(), Refused> {
        let mut state = self.state();

        if !state.transfers.all.contains_key(&transfer) {
            return Err(Refused::NoSuchTransfer);
        }

        self.ends_for_both(&mut state, transfer, StopReason::CalledOff, None);
        Ok(())
    }

    pub(crate) fn fails(self: &Arc<Self>, transfer: TransferId, why: StopReason) {
        self.ends_for_both(&mut self.state(), transfer, why, None);
    }

    fn ends_for_both(
        self: &Arc<Self>,
        state: &mut State,
        transfer: TransferId,
        why: StopReason,
        refusal: Option<Refusal>,
    ) {
        let Some(gone) = state.transfers.all.remove(&transfer) else {
            return;
        };

        self.tell_end(
            state,
            &gone.with,
            gone.seat,
            Stopped {
                transfer,
                why,
                refusal,
            }
            .into(),
        );

        if why != StopReason::Refused {
            self.happened(Event::CarryEnded {
                with: gone.with,
                transfer,
                how: CarryEnded::StoppedHere { why },
            });
        }

        self.leaves_nothing_of(gone);
    }

    fn leaves_nothing_of(&self, gone: Transfer) {
        if let Some(machine) = gone.machine
            && !gone.gives
        {
            self.spawn(unblock(move || {
                if let Machine::Taking(taking) = &mut *machine.lock_blocking()
                    && let Err(error) = taking.abandon()
                {
                    tracing::warn!(%error, "half a file could not be removed");
                }
            }));
        }
    }

    pub(crate) fn offered(
        self: &Arc<Self>,
        state: &mut State,
        with: &PublicKey,
        seat: Seat,
        offer: Offering,
    ) {
        let transfer = offer.transfer;
        let say = |why| {
            Word::from(Stopped {
                transfer,
                why: StopReason::Refused,
                refusal: Some(why),
            })
        };

        if state.transfers.finished.contains(&(*with, transfer)) {
            self.tell_end(state, with, seat, Arrived { transfer }.into());
            return;
        }

        if let Some(standing) = state.transfers.all.get_mut(&transfer) {
            if standing.with != *with || standing.gives {
                self.tell_end(state, with, seat, say(Refusal::TooManyAtOnce));
                return;
            }

            standing.seat = seat;
            standing.waits_for_its_offer = false;

            if standing.stage == Stage::Goes {
                self.tell_end(state, with, seat, Taken { transfer }.into());
                self.carries(state, transfer);
            }

            return;
        }

        if state
            .known(with)
            .is_none_or(|known| !known.may.has(Power::SendFiles))
        {
            self.tell_end(state, with, seat, say(Refusal::NotAllowed));
            return;
        }

        let from_them = state
            .transfers
            .all
            .values()
            .filter(|standing| standing.with == *with && !standing.gives)
            .count();

        if from_them >= MOST_FROM_ONE {
            self.tell_end(state, with, seat, say(Refusal::TooManyAtOnce));
            return;
        }

        state
            .transfers
            .all
            .insert(transfer, Transfer::new(*with, seat, offer.clone(), None));
        self.happened(Event::Offered { by: *with, offer });
    }

    pub(crate) fn taken(
        self: &Arc<Self>,
        state: &mut State,
        with: &PublicKey,
        transfer: TransferId,
    ) {
        if let Some(standing) = state
            .transfers
            .all
            .get_mut(&transfer)
            .filter(|standing| standing.with == *with && standing.gives)
        {
            standing.stage = Stage::Goes;
            self.carries(state, transfer);
        }
    }

    pub(crate) fn arrived(&self, state: &mut State, with: &PublicKey, transfer: TransferId) {
        let is_theirs = state
            .transfers
            .all
            .get(&transfer)
            .is_some_and(|standing| standing.with == *with && standing.gives);

        if is_theirs {
            state.transfers.all.remove(&transfer);
            self.happened(Event::CarryEnded {
                with: *with,
                transfer,
                how: CarryEnded::Sent,
            });
        }
    }

    pub(crate) fn stopped_by_them(
        self: &Arc<Self>,
        state: &mut State,
        with: &PublicKey,
        Stopped {
            transfer,
            why,
            refusal,
        }: Stopped,
    ) {
        let is_theirs = state
            .transfers
            .all
            .get(&transfer)
            .is_some_and(|standing| standing.with == *with);

        if !is_theirs {
            return;
        }

        if let Some(gone) = state.transfers.all.remove(&transfer) {
            self.happened(Event::CarryEnded {
                with: *with,
                transfer,
                how: match (why, refusal) {
                    (StopReason::Refused, refusal) => CarryEnded::RefusedByThem {
                        why: refusal.unwrap_or(Refusal::Unknown),
                    },
                    (why, _) => CarryEnded::StoppedByThem { why },
                },
            });
            self.leaves_nothing_of(gone);
        }
    }

    pub(crate) fn offers_again(self: &Arc<Self>, state: &mut State, with: &PublicKey, seat: Seat) {
        const OFFERED_AGAIN_WITHIN: Duration = Duration::from_secs(30);

        let mut again = Vec::new();
        let mut waits = false;

        for standing in state
            .transfers
            .all
            .values_mut()
            .filter(|standing| standing.with == *with && standing.seat == seat)
        {
            if standing.gives {
                standing.stage = Stage::Offered;
                standing.runner = None;
                again.push(standing.offer.clone());
            } else {
                standing.waits_for_its_offer = true;
                waits = true;
            }
        }

        for offer in again {
            self.tell_end(state, with, seat, offer.into());
        }

        if waits {
            let hub = Arc::downgrade(self);
            let with = *with;

            self.spawn(async move {
                Timer::after(OFFERED_AGAIN_WITHIN).await;

                if let Some(hub) = hub.upgrade() {
                    hub.lets_go_of_what_was_not_offered_again(&with);
                }
            });
        }
    }

    fn lets_go_of_what_was_not_offered_again(&self, with: &PublicKey) {
        let mut state = self.state();

        let gone: Vec<TransferId> = state
            .transfers
            .all
            .iter()
            .filter(|(_, standing)| standing.with == *with && standing.waits_for_its_offer)
            .map(|(transfer, _)| *transfer)
            .collect();

        for transfer in gone {
            state.transfers.all.remove(&transfer);
            self.happened(Event::CarryEnded {
                with: *with,
                transfer,
                how: CarryEnded::StoppedByThem {
                    why: StopReason::Forgotten,
                },
            });
        }
    }

    pub(crate) fn transfers_look_up(&self, state: &State, with: &PublicKey) {
        for standing in state.transfers.all.values() {
            if standing.with == *with {
                let _ = standing.poke.try_send(());
            }
        }
    }

    pub(crate) fn all_transfers_look_up(&self) {
        for standing in self.state().transfers.all.values() {
            let _ = standing.poke.try_send(());
        }
    }

    pub(crate) fn bytes_offered(&self, transfer: TransferId) -> Option<u64> {
        self.state()
            .transfers
            .all
            .get(&transfer)
            .map(|standing| standing.offer.bytes)
    }

    pub(crate) fn told_bytes(&self, transfer: TransferId, bytes: u64, is_last: bool) {
        let now = Instant::now();
        let mut state = self.state();

        let Some(standing) = state.transfers.all.get_mut(&transfer) else {
            return;
        };

        standing.reached = bytes;

        if is_last
            || standing
                .told_at
                .is_none_or(|before| now - before >= TOLD_EVERY)
        {
            standing.told_at = Some(now);
            self.happened(Event::Carried {
                with: standing.with,
                transfer,
                bytes,
                of: standing.offer.bytes,
            });
        }
    }

    pub(crate) fn all_arrived(&self, transfer: TransferId, names: Vec<String>) {
        let mut state = self.state();

        if let Some(done) = state.transfers.all.remove(&transfer) {
            state.transfers.finish(done.with, transfer);
            self.tell_end(
                &mut state,
                &done.with,
                done.seat,
                Arrived { transfer }.into(),
            );
            self.happened(Event::CarryEnded {
                with: done.with,
                transfer,
                how: CarryEnded::Arrived { names },
            });
        }
    }

    pub(crate) fn all_sent(&self, transfer: TransferId) {
        let mut state = self.state();

        if let Some(with) = state
            .transfers
            .all
            .get(&transfer)
            .map(|standing| standing.with)
        {
            self.arrived(&mut state, &with, transfer);
        }
    }

    pub(crate) fn stopped_over_its_line(self: &Arc<Self>, transfer: TransferId, why: StopReason) {
        let mut state = self.state();

        if let Some(with) = state
            .transfers
            .all
            .get(&transfer)
            .map(|standing| standing.with)
        {
            self.stopped_by_them(
                &mut state,
                &with,
                Stopped {
                    transfer,
                    why,
                    refusal: None,
                },
            );
        }
    }

    pub(crate) fn standing(&self, with: &PublicKey, transfer: TransferId) -> Standing {
        let mut state = self.state();

        if state.transfers.finished.contains(&(*with, transfer)) {
            return Standing::Finished;
        }

        let Some(standing) = state
            .transfers
            .all
            .get_mut(&transfer)
            .filter(|standing| standing.with == *with)
        else {
            return Standing::Unknown;
        };
        let Some(machine) = standing.machine.clone() else {
            return Standing::Unknown;
        };
        let (runner, stopped) = bounded(1);

        standing.stage = Stage::Goes;
        standing.runner = Some(runner);

        Standing::Goes(Run {
            machine,
            stopped,
            poked: standing.poked.clone(),
        })
    }

    pub(crate) fn dialed(&self, transfer: TransferId) -> Option<Dialed> {
        let mut state = self.state();

        let Some(standing) = state
            .transfers
            .all
            .get(&transfer)
            .filter(|standing| standing.stage == Stage::Goes)
        else {
            if let Some(standing) = state.transfers.all.get_mut(&transfer) {
                standing.is_carried = false;
            }

            return None;
        };

        Some(Dialed {
            with: standing.with,
            place: state.place_of(&standing.with, standing.seat),
            reached: standing.reached,
            poked: standing.poked.clone(),
        })
    }

    fn carries(self: &Arc<Self>, state: &mut State, transfer: TransferId) {
        let Some(standing) = state.transfers.all.get_mut(&transfer) else {
            return;
        };

        let _ = standing.poke.try_send(());

        if self.part == Part::Follows || std::mem::replace(&mut standing.is_carried, true) {
            return;
        }

        if let Err(error) = carrying::carrier(Arc::clone(self), transfer) {
            tracing::warn!(%error, "no thread for a file");
            standing.is_carried = false;
        }
    }
}
