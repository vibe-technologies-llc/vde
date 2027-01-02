use std::{
    collections::{BTreeMap, HashMap},
    net::SocketAddr,
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

use smol::{
    Timer,
    channel::{Receiver, Sender, bounded},
    future::or,
};

use super::{
    dial::{Dialing, Proven, Spot},
    events::{Event, NotPaired, Refused},
    hub::{Attention, Hub, State},
    line::{Gone, Line, within},
    searching::searches,
    speaking::{Ended, speaks},
};
use crate::{
    PORT,
    backoff::{Backoff, Looked},
    code::Code,
    coding::{Few, Text},
    frames::Goodbye,
    kept::{Known, MOST_OTHERS},
    keys::{PublicKey, by_chance},
    presence::{Day, Sign},
    pulse::Part,
    shake::{Gate, Introduction, Mishap, Purpose, Seat},
    words::{Kind, Place},
};

const MOST_FOUND: usize = 64;
const MOST_PLACES_OF_ONE: usize = 8;

#[derive(Default)]
pub(crate) struct Calls {
    keepers: HashMap<PublicKey, Keeper>,
    found: BTreeMap<String, Vec<SocketAddr>>,
    pairing: Option<Sender<()>>,
}

struct Keeper {
    poke: Sender<()>,
    _stops_when_dropped: Sender<()>,
}

impl Calls {
    pub(crate) fn forget(&mut self, computer: &PublicKey) {
        self.keepers.remove(computer);
    }

    fn poke_all(&self) {
        for keeper in self.keepers.values() {
            let _ = keeper.poke.try_send(());
        }

        if let Some(pairing) = &self.pairing {
            let _ = pairing.try_send(());
        }
    }
}

impl Hub {
    pub(crate) fn keeps_all(self: &Arc<Self>) {
        let all: Vec<PublicKey> = self
            .state()
            .kept
            .others
            .iter()
            .map(|known| known.key)
            .collect();

        for computer in all {
            self.keeps(computer, None);
        }
    }

    pub(crate) fn reaches(self: &Arc<Self>, computer: &PublicKey) {
        if self.part == Part::Leads {
            self.keeps(*computer, None);
        }
    }

    pub(crate) fn keeps(self: &Arc<Self>, computer: PublicKey, line: Option<(SocketAddr, Line)>) {
        let (poke, poked) = bounded(1);
        let (stop, stopped) = bounded(1);
        let mut state = self.state();

        if state.is_over || (line.is_none() && state.calls.keepers.contains_key(&computer)) {
            return;
        }

        state.calls.keepers.insert(
            computer,
            Keeper {
                poke,
                _stops_when_dropped: stop,
            },
        );
        drop(state);

        let hub = Arc::clone(self);

        self.spawn(async move {
            or(keeps_near(&hub, &computer, line, &poked), async {
                let _ = stopped.recv().await;

                hub.lets_its_goodbye_out(&computer).await;
            })
            .await;
        });
    }

    async fn lets_its_goodbye_out(&self, computer: &PublicKey) {
        const PATIENCE: Duration = Duration::from_millis(500);
        const A_GLANCE: Duration = Duration::from_millis(10);

        let _ = within(PATIENCE, async {
            while self.state().place_of(computer, self.seat).is_some() {
                Timer::after(A_GLANCE).await;
            }

            Ok(())
        })
        .await;
    }

    pub(crate) fn poke(&self) {
        self.state().calls.poke_all();
    }

    pub(crate) fn found(&self, name: &str, places: Vec<SocketAddr>) {
        let mut state = self.state();

        let found = &mut state.calls.found;

        if found.len() >= MOST_FOUND && !found.contains_key(name) {
            found.pop_first();
        }

        let before = found.get(name).cloned().unwrap_or_default();
        let mut now: Vec<SocketAddr> = places;

        now.extend(before.iter().copied());
        now.dedup();

        let mut all: Vec<SocketAddr> = Vec::new();

        for place in now {
            if !all.contains(&place) && all.len() < MOST_PLACES_OF_ONE {
                all.push(place);
            }
        }

        found.insert(name.to_owned(), all);

        let away: Vec<PublicKey> = state
            .kept
            .others
            .iter()
            .map(|known| known.key)
            .filter(|computer| state.place_of(computer, self.seat).is_none())
            .collect();

        for computer in away {
            if let Some(keeper) = state.calls.keepers.get(&computer) {
                let _ = keeper.poke.try_send(());
            }
        }

        if let Some(pairing) = &state.calls.pairing {
            let _ = pairing.try_send(());
        }
    }

    pub(crate) fn looks_around(self: &Arc<Self>) {
        if self.settings.is_on_the_network {
            self.spawn(searches(Arc::clone(self)));
        }
    }

    pub(crate) fn misses_somebody(&self) -> (Attention, bool) {
        let state = self.state();
        let is_missed = |computer: &PublicKey| state.place_of(computer, self.seat).is_none();

        (
            state.attention,
            state.calls.pairing.is_some() || state.calls.keepers.keys().any(is_missed),
        )
    }

    pub(crate) fn lost(&self, name: &str) {
        self.state().calls.found.remove(name);
    }

    pub(crate) fn types_a_place(&self, computer: &PublicKey, typed: &str) -> Result<(), Refused> {
        let spot = spot_of(typed).ok_or(Refused::NotAnAddress)?;
        let text = Text::new(match &spot {
            Spot::At(place) => place.to_string(),
            Spot::Named(name) => name.clone(),
        })?;
        let mut state = self.state();

        let known = state.known_mut(computer).ok_or(Refused::Unknown)?;
        let before = std::mem::take(&mut known.typed).into_vec();

        known.typed = Few::first(
            [text.clone()]
                .into_iter()
                .chain(before.into_iter().filter(|one| *one != text)),
        );
        self.save(&state);

        if let Some(keeper) = state.calls.keepers.get(computer) {
            let _ = keeper.poke.try_send(());
        }

        Ok(())
    }

    fn spots_of(&self, computer: &PublicKey) -> Vec<Spot> {
        let state = self.state();
        let today = Day::of(SystemTime::now());

        let Some(known) = state.known(computer) else {
            return Vec::new();
        };

        let (signed, strange): (Vec<_>, Vec<_>) = state
            .calls
            .found
            .iter()
            .partition(|(name, _)| Sign::is_of(name, computer, today));
        let before = known.places.iter().copied().map(SocketAddr::from);
        let signed = signed.into_iter().flat_map(|(_, places)| places).copied();
        let strange = strange.into_iter().flat_map(|(_, places)| places).copied();
        let typed = known.typed.iter().filter_map(|typed| spot_of(typed));

        before
            .take(1)
            .chain(signed)
            .map(Spot::At)
            .chain(typed)
            .chain(
                known
                    .places
                    .iter()
                    .skip(1)
                    .copied()
                    .map(SocketAddr::from)
                    .chain(strange)
                    .map(Spot::At),
            )
            .collect()
    }

    fn spots_of_a_code(&self, code: &Code) -> Vec<Spot> {
        let state = self.state();
        let found = state.calls.found.values().flatten().copied();

        code.places().chain(found).map(Spot::At).collect()
    }

    fn looked(&self) -> Option<Looked> {
        match self.state().attention {
            Attention::Front => Some(Looked::At),
            Attention::Behind => Some(Looked::Away),
            Attention::Resting => None,
        }
    }

    pub(crate) fn pairs(self: &Arc<Self>, code: Code) {
        let (poke, poked) = bounded(1);
        let hub = Arc::clone(self);

        self.state().calls.pairing = Some(poke);

        self.spawn(async move {
            let paired = pairs(&hub, &code, &poked).await;

            match paired {
                Ok((place, line)) => hub.is_paired(&code, place, line),

                Err(why) => {
                    hub.state().calls.pairing = None;
                    hub.happened(Event::NotPaired { why });
                }
            }
        });
    }

    pub(crate) fn calls_pairing_off(&self) {
        self.state().calls.pairing = None;
    }

    fn is_paired(self: &Arc<Self>, code: &Code, place: SocketAddr, line: Line) {
        let mut state = self.state();

        state.calls.pairing = None;

        let may = self.settings.may;
        let name = code
            .name
            .clone()
            .unwrap_or_else(|| Text::cut(&place.ip().to_string()));

        let known = state.knows(Known::met(code.computer, name, Kind::Computer, may));

        known.reached_at(place.into());

        let other = known.clone();

        self.save(&state);
        drop(state);
        self.happened(Event::Paired { other });
        self.keeps(code.computer, Some((place, line)));
    }
}

impl State {
    pub(crate) fn has_room_for(&self, other: &PublicKey) -> bool {
        self.kept.others.len() < MOST_OTHERS || self.known(other).is_some()
    }

    pub(crate) fn knows(&mut self, met: Known) -> &mut Known {
        let key = met.key;

        self.kept.forgotten = Few::first(
            std::mem::take(&mut self.kept.forgotten)
                .into_vec()
                .into_iter()
                .filter(|one| *one != key),
        );

        if self.known(&key).is_none() {
            let before = std::mem::take(&mut self.kept.others).into_vec();

            self.kept.others = Few::first([met].into_iter().chain(before));
        }

        self.known_mut(&key)
            .expect("it was among them or has just been put there")
    }
}

async fn keeps_near(
    hub: &Arc<Hub>,
    computer: &PublicKey,
    mut line: Option<(SocketAddr, Line)>,
    poked: &Receiver<()>,
) {
    const LONG_ENOUGH: Duration = Duration::from_secs(5);
    const ANOTHER_HAS_THIS_KEY: Duration = Duration::from_mins(1);

    let mut backoff = Backoff::default();

    loop {
        let Some(looked) = hub.looked() else {
            let _ = poked.recv().await;

            continue;
        };

        let opened = match line.take() {
            Some(line) => Ok(line),
            None => calls(hub, computer, looked, poked).await,
        };

        match opened {
            Ok((place, line)) => {
                let begun = Instant::now();

                reached(hub, computer, place);

                match speaks(hub, computer, hub.seat, place, line).await {
                    Ended::Goodbye(Goodbye::Forgets) => {
                        hub.forget(computer, None);
                        hub.happened(Event::ForgottenBy { other: *computer });
                        return;
                    }

                    Ended::Goodbye(Goodbye::Replaced) => {
                        waits(poked, ANOTHER_HAS_THIS_KEY).await;
                    }

                    ended => tracing::debug!(?ended, "the line to a computer ended"),
                }

                if begun.elapsed() > LONG_ENOUGH {
                    backoff.begin_anew();
                }
            }

            Err(gone) => tracing::debug!(%gone, "no address of a computer answers"),
        }

        if hub.state().known(computer).is_none() {
            return;
        }

        let Some(looked) = hub.looked() else {
            continue;
        };
        let chance = by_chance::<1>().map_or(0, |[chance]| chance);

        if waits(poked, backoff.next(looked, chance)).await {
            backoff.begin_anew();
        }
    }
}

async fn calls(
    hub: &Arc<Hub>,
    computer: &PublicKey,
    looked: Looked,
    poked: &Receiver<()>,
) -> Result<(SocketAddr, Line), Gone> {
    const TRIES_AGAIN_EVERY: Duration = Duration::from_millis(700);

    let proven = Dialing {
        hub,
        computer: *computer,
        secret: None,
        poked,
        tries_again_every: (looked == Looked::At).then_some(TRIES_AGAIN_EVERY),
    }
    .first_that_proves_its_key(|| hub.spots_of(computer))
    .await?;
    let place = proven.place;

    Ok((place, proven.proceed(Purpose::Words(hub.seat), None).await?))
}

fn reached(hub: &Hub, computer: &PublicKey, place: SocketAddr) {
    let mut state = hub.state();

    if let Some(known) = state.known_mut(computer)
        && known.reached_at(Place::from(place))
    {
        hub.save(&state);
    }
}

async fn waits(poked: &Receiver<()>, time: Duration) -> bool {
    or(async { poked.recv().await.is_ok() }, async {
        Timer::after(time).await;
        false
    })
    .await
}

async fn pairs(
    hub: &Arc<Hub>,
    code: &Code,
    poked: &Receiver<()>,
) -> Result<(SocketAddr, Line), NotPaired> {
    const ALL_IN_ALL: Duration = Duration::from_secs(20);

    if !hub.state().has_room_for(&code.computer) {
        return Err(NotPaired::TooManyKnown);
    }

    or(
        pairs_at_last(hub, code, poked),
        or(
            async {
                Timer::after(ALL_IN_ALL).await;
                Err(NotPaired::Unreachable)
            },
            async {
                while hub.state().calls.pairing.is_some() {
                    Timer::after(Duration::from_millis(50)).await;
                }

                Err(NotPaired::CalledOff)
            },
        ),
    )
    .await
}

async fn pairs_at_last(
    hub: &Arc<Hub>,
    code: &Code,
    poked: &Receiver<()>,
) -> Result<(SocketAddr, Line), NotPaired> {
    const BETWEEN_TRIES: Duration = Duration::from_millis(300);
    const TRIES_AGAIN_EVERY: Duration = Duration::from_millis(1000);

    const MOST_HANGING_UP: u8 = 5;

    let mut was_let_in = false;
    let mut hung_up = 0;

    loop {
        let proven = Dialing {
            hub,
            computer: code.computer,
            secret: Some(code.secret.clone()),
            poked,
            tries_again_every: Some(TRIES_AGAIN_EVERY),
        }
        .first_that_proves_its_key(|| hub.spots_of_a_code(code))
        .await;

        let proven = match proven {
            Ok(proven) => proven,

            Err(Gone::Mishap(mishap)) => {
                return Err(match mishap {
                    Mishap::TheyAreTooOld { .. } => NotPaired::ComputerTooOld,

                    Mishap::TheyAreTooNew { .. } | Mishap::OtherGeneration { .. } => {
                        NotPaired::PhoneTooOld
                    }

                    _ => NotPaired::OtherComputer,
                });
            }

            Err(Gone::HungUp) if hung_up >= MOST_HANGING_UP => {
                return Err(NotPaired::OtherComputer);
            }

            Err(gone) => {
                hung_up += u8::from(matches!(gone, Gone::HungUp));
                Timer::after(BETWEEN_TRIES).await;
                continue;
            }
        };
        let gate = proven.gate();

        if gate == Some(Gate::Over) {
            return Err(if was_let_in {
                NotPaired::WrongSecret
            } else {
                NotPaired::CodeIsOver
            });
        }

        match lets_itself_in(hub, proven).await {
            Ok(paired) => return Ok(paired),
            Err(Gone::HungUp) if gate == Some(Gate::Used) => return Err(NotPaired::CodeIsUsed),
            Err(_) => was_let_in = true,
        }

        Timer::after(BETWEEN_TRIES).await;
    }
}

async fn lets_itself_in(hub: &Hub, proven: Proven) -> Result<(SocketAddr, Line), Gone> {
    const CONFIRMED_WITHIN: Duration = Duration::from_secs(5);

    let place = proven.place;
    let introduction = Introduction {
        name: hub.state().name.clone(),
        kind: hub.settings.kind,
    };
    let mut line = proven
        .proceed(Purpose::Words(Seat::Main), Some(introduction))
        .await?;

    within(CONFIRMED_WITHIN, line.first_frame()).await?;
    Ok((place, line))
}

fn spot_of(typed: &str) -> Option<Spot> {
    const LONGEST: usize = 255;

    let typed = typed.trim();

    if let Ok(place) = typed.parse::<SocketAddr>() {
        return Some(Spot::At(place));
    }

    if let Ok(address) = typed.trim_start_matches('[').trim_end_matches(']').parse() {
        return Some(Spot::At(SocketAddr::new(address, PORT)));
    }

    let (name, port) = match typed.rsplit_once(':') {
        Some((name, port)) => (name, port.parse().ok()?),
        None => (typed, PORT),
    };
    let is_a_name = !name.is_empty()
        && name.len() < LONGEST
        && name
            .chars()
            .all(|letter| letter.is_alphanumeric() || matches!(letter, '-' | '.' | '_'));

    is_a_name.then(|| Spot::Named(format!("{name}:{port}")))
}

#[cfg(test)]
mod tests {
    use super::{Spot, spot_of};
    use crate::PORT;

    #[test]
    fn a_place_is_typed_as_an_address_or_a_name_with_or_without_a_port() {
        for (typed, meant) in [
            ("10.0.0.2", Some(Spot::At(([10, 0, 0, 2], PORT).into()))),
            (
                " 10.0.0.2:4000 ",
                Some(Spot::At(([10, 0, 0, 2], 4000).into())),
            ),
            (
                "fd00::1",
                Some(Spot::At(format!("[fd00::1]:{PORT}").parse().unwrap())),
            ),
            (
                "[fd00::1]",
                Some(Spot::At(format!("[fd00::1]:{PORT}").parse().unwrap())),
            ),
            (
                "[fd00::1]:9",
                Some(Spot::At("[fd00::1]:9".parse().unwrap())),
            ),
            ("desk.lan", Some(Spot::Named(format!("desk.lan:{PORT}")))),
            ("desk:9", Some(Spot::Named("desk:9".to_owned()))),
            ("", None),
            ("desk:99999", None),
            ("http://desk", None),
            ("a b", None),
        ] {
            assert_eq!(spot_of(typed), meant, "{typed:?}");
        }
    }
}
