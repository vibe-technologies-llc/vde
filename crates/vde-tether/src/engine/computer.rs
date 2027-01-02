use std::{
    collections::HashMap,
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream},
    sync::Arc,
    time::{Duration, Instant},
};

use smol::{
    Async, Timer,
    channel::{Receiver, Sender, bounded},
    future::or,
};
use zeroize::Zeroizing;

use super::{
    announcing::{Announced, announces},
    carrying,
    events::{CannotStart, CodeEnded, Event, Refused},
    hub::{Hub, State},
    line::{Carries, Gone, Line, Stream, plain, within},
    speaking::{Ended, speaks},
    wires::{Changes, Wire, here, places_for_a_code, places_to_tell},
};
use crate::{
    code::Code,
    coding::{Few, Text},
    frames::{Frame, Goodbye},
    kept::Known,
    keys::{OneTimeSecret, PublicKey},
    presence::Day,
    shake::{Answering, Caller, Gate, Mishap, Purpose, Seat, Speaks, is_ours},
    words::Kind,
};

#[derive(Clone, Debug)]
pub struct Invitation {
    pub text: Zeroizing<String>,
    pub lives: Duration,
}

#[derive(Default)]
pub(crate) struct Hosting {
    pub(crate) places: Vec<SocketAddr>,
    port: u16,
    wires: Vec<Wire>,
    invited: Option<Invited>,
    unproven: Vec<Unproven>,
    failed: Failed,
    numbers: u64,
    file_lines: usize,
    announce: Option<Sender<()>>,
    listens: Option<Sender<()>>,
}

struct Invited {
    number: u64,
    secret: OneTimeSecret,
    until: Instant,
    used_by: Option<PublicKey>,
}

struct Unproven {
    number: u64,
    address: IpAddr,
    _stops_when_dropped: Sender<()>,
}

#[derive(Default)]
struct Failed {
    since: Option<Instant>,
    times: HashMap<IpAddr, u32>,
}

struct FileLine(Arc<Hub>);

impl Drop for FileLine {
    fn drop(&mut self) {
        let hosting = &mut self.0.state().hosting;

        hosting.file_lines = hosting.file_lines.saturating_sub(1);
    }
}

impl Failed {
    const WITHIN: Duration = Duration::from_secs(10);
    const MOST_OF_ONE: u32 = 100;
    const MOST_ADDRESSES: usize = 1024;

    fn begin_anew_when_old(&mut self, now: Instant) {
        if self.since.is_none_or(|since| {
            now - since > Self::WITHIN || self.times.len() > Self::MOST_ADDRESSES
        }) {
            self.since = Some(now);
            self.times.clear();
        }
    }

    fn counts(&mut self, address: IpAddr, now: Instant) {
        self.begin_anew_when_old(now);
        *self.times.entry(one_neighbour(address)).or_default() += 1;
    }

    fn has_enough_of(&mut self, address: IpAddr, now: Instant) -> bool {
        self.begin_anew_when_old(now);
        self.times
            .get(&one_neighbour(address))
            .is_some_and(|times| *times >= Self::MOST_OF_ONE)
    }
}

impl Hosting {
    fn standing(&self, now: Instant) -> Option<&Invited> {
        self.invited.as_ref().filter(|invited| now < invited.until)
    }

    fn gate(&self) -> Gate {
        match self.standing(Instant::now()) {
            None => Gate::Over,
            Some(Invited { used_by: None, .. }) => Gate::Open,
            Some(Invited { .. }) => Gate::Used,
        }
    }

    fn number(&mut self) -> u64 {
        self.numbers += 1;
        self.numbers
    }

    fn lets_in(&mut self, address: IpAddr) -> Option<(u64, Receiver<()>)> {
        const MOST: usize = 16;
        const MOST_OF_ONE: usize = 6;

        if self.failed.has_enough_of(address, Instant::now()) {
            return None;
        }

        let number = self.number();
        let (stop, stopped) = bounded(1);
        let neighbour = one_neighbour(address);
        let of_one = self
            .unproven
            .iter()
            .filter(|one| one.address == neighbour)
            .count();

        let goes = if of_one >= MOST_OF_ONE {
            self.unproven
                .iter()
                .position(|one| one.address == neighbour)
        } else {
            (self.unproven.len() >= MOST).then_some(0)
        };

        if let Some(goes) = goes {
            self.unproven.remove(goes);
        }

        self.unproven.push(Unproven {
            number,
            address: neighbour,
            _stops_when_dropped: stop,
        });
        Some((number, stopped))
    }

    fn was_asked(&mut self, number: u64, address: IpAddr, is_proven: bool) {
        self.unproven.retain(|one| one.number != number);

        if !is_proven {
            self.failed.counts(address, Instant::now());
        }
    }

    fn takes_a_file_line(&mut self) -> bool {
        const MOST_FILE_LINES: usize = 64;

        let has_room = self.file_lines < MOST_FILE_LINES;

        self.file_lines += usize::from(has_room);
        has_room
    }

    fn announce_anew(&self) {
        if let Some(announce) = &self.announce {
            let _ = announce.try_send(());
        }
    }
}

impl Hub {
    pub(crate) fn hosts(self: &Arc<Self>) -> Result<(), CannotStart> {
        let last = self.state().kept.port;
        let (port, listeners) = listeners(self.settings.port, last).map_err(CannotStart::NoPort)?;
        let (stop, stopped) = bounded::<()>(1);
        let (announce, changed) = bounded(1);
        let mut state = self.state();

        state.hosting.port = port;
        state.hosting.listens = Some(stop);
        state.hosting.announce = Some(announce);

        if last != Some(port) {
            state.kept.port = Some(port);
            self.save(&state);
        }

        drop(state);
        self.looks_at_its_wires();

        for listener in listeners {
            let hub = Arc::clone(self);
            let stopped = stopped.clone();

            self.spawn(or(accepts(hub, listener), async move {
                let _ = stopped.recv().await;
            }));
        }

        if self.settings.is_on_the_network {
            self.spawn(announces(Arc::clone(self), changed));
        }

        if self.settings.places.is_none() {
            self.spawn(watches_its_wires(Arc::clone(self), stopped));
        }

        Ok(())
    }

    pub(crate) fn port(&self) -> u16 {
        self.state().hosting.port
    }

    fn looks_at_its_wires(&self) {
        let wires = here();
        let mut state = self.state();

        let port = state.hosting.port;
        let places = match &self.settings.places {
            Some(given) => given.clone(),

            None => places_to_tell(&wires)
                .into_iter()
                .map(|address| SocketAddr::new(address, port))
                .collect(),
        };

        if state.hosting.wires == wires && state.hosting.places == places {
            return;
        }

        state.hosting.wires = wires;
        state.hosting.places = places;
        state.hosting.announce_anew();
        drop(state);
        self.say_who_to_all();
    }

    pub(crate) fn announced(&self, day: Day) -> Option<Announced> {
        let state = self.state();

        if state.kept.others.is_empty() && state.hosting.invited.is_none() {
            return None;
        }

        let addresses: Vec<IpAddr> = state.hosting.places.iter().map(SocketAddr::ip).collect();

        Some(Announced::of(
            &self.identity.public(),
            day,
            state.hosting.port,
            &addresses,
        ))
    }

    pub(crate) fn invites(self: &Arc<Self>) -> Result<Invitation, Refused> {
        let secret = OneTimeSecret::by_chance().map_err(|_| Refused::NoChance)?;
        let mut state = self.state();

        if state.is_over {
            return Err(Refused::Stopped);
        }

        if !state.has_room_for(&self.identity.public()) {
            return Err(Refused::TooManyKnown);
        }

        let (port, addresses) = match &self.settings.places {
            Some(given) => {
                let port = given.first().map_or(state.hosting.port, SocketAddr::port);

                (
                    port,
                    Few::first(
                        given
                            .iter()
                            .filter(|place| place.port() == port)
                            .map(SocketAddr::ip),
                    ),
                )
            }

            None => (
                state.hosting.port,
                Few::first(places_for_a_code(&state.hosting.wires)),
            ),
        };

        let code = Code {
            computer: self.identity.public(),
            secret: secret.clone(),
            port,
            addresses,
            name: Some(state.name.clone()),
        };
        let number = state.hosting.number();
        let until = Instant::now() + self.settings.code_lives;

        state.hosting.invited = Some(Invited {
            number,
            secret,
            until,
            used_by: None,
        });
        state.hosting.announce_anew();

        let hub = Arc::downgrade(self);

        self.spawn(async move {
            Timer::at(until).await;

            if let Some(hub) = hub.upgrade() {
                hub.ends_invitation(Some(number), CodeEnded::TooOld);
            }
        });

        Ok(Invitation {
            text: code.text(),
            lives: self.settings.code_lives,
        })
    }

    pub(crate) fn ends_invitation(&self, number: Option<u64>, why: CodeEnded) {
        let mut state = self.state();

        let ended = state
            .hosting
            .invited
            .take_if(|invited| number.is_none_or(|number| invited.number == number));

        if let Some(ended) = ended {
            state.hosting.announce_anew();

            if ended.used_by.is_none() {
                self.happened(Event::CodeEnded { why });
            }
        }
    }

    fn pairs_with(&self, caller: &Caller, number: u64) -> Result<(), Gone> {
        let mut state = self.state();

        let Some(invited) = state
            .hosting
            .invited
            .as_ref()
            .filter(|invited| invited.number == number)
        else {
            return Err(Gone::HungUp);
        };

        match invited.used_by {
            Some(phone) if phone == caller.phone => return Ok(()),
            Some(_) => return Err(Gone::HungUp),
            None if state.has_room_for(&caller.phone) => {}
            None => return Err(Gone::HungUp),
        }

        if let Some(invited) = &mut state.hosting.invited {
            invited.used_by = Some(caller.phone);
        }

        let (name, kind) = caller
            .introduction
            .clone()
            .map_or((Text::default(), Kind::Phone), |introduction| {
                (introduction.name, introduction.kind)
            });

        let other = state
            .knows(Known::met(caller.phone, name, kind, self.settings.may))
            .clone();

        state.hosting.announce_anew();
        self.save(&state);
        self.happened(Event::CodeEnded {
            why: CodeEnded::Used,
        });
        self.happened(Event::Paired { other });
        Ok(())
    }
}

impl State {
    fn errands_of(&self, phone: &PublicKey) -> usize {
        self.ends
            .keys()
            .filter(|(key, seat)| key == phone && matches!(seat, Seat::Errand(_)))
            .count()
    }
}

fn listeners(wished: u16, last: Option<u16>) -> io::Result<(u16, Vec<Async<TcpListener>>)> {
    let ports = [Some(wished), last, Some(0)];
    let mut failed = io::Error::from(io::ErrorKind::AddrInUse);

    for port in ports.into_iter().flatten() {
        match listeners_at(port) {
            Ok(found) => return Ok(found),
            Err(error) => failed = error,
        }
    }

    Err(failed)
}

fn listeners_at(port: u16) -> io::Result<(u16, Vec<Async<TcpListener>>)> {
    let first = match TcpListener::bind((Ipv6Addr::UNSPECIFIED, port)) {
        Err(error) if error.kind() != io::ErrorKind::AddrInUse => {
            TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))?
        }

        bound => bound?,
    };
    let port = first.local_addr()?.port();
    let other = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).ok();

    let listeners = [first]
        .into_iter()
        .chain(other)
        .map(Async::new)
        .collect::<io::Result<_>>()?;

    Ok((port, listeners))
}

fn one_neighbour(address: IpAddr) -> IpAddr {
    const OF_A_NETWORK: u128 = !0 << 64;

    match address {
        IpAddr::V4(_) => address,
        IpAddr::V6(address) => Ipv6Addr::from(u128::from(address) & OF_A_NETWORK).into(),
    }
}

async fn watches_its_wires(hub: Arc<Hub>, stopped: Receiver<()>) {
    const THEY_SETTLE: Duration = Duration::from_millis(400);
    const LOOKS_ANYWAY: Duration = Duration::from_mins(5);

    let changes = Changes::new()
        .inspect_err(|error| tracing::warn!(%error, "changes of the network are not told"))
        .ok();

    let watches = async {
        loop {
            let changed = async {
                match &changes {
                    Some(changes) => {
                        if changes.next().await.is_err() {
                            Timer::after(THEY_SETTLE).await;
                        }
                    }

                    None => std::future::pending().await,
                }
            };

            or(changed, async {
                Timer::after(LOOKS_ANYWAY).await;
            })
            .await;
            Timer::after(THEY_SETTLE).await;
            hub.looks_at_its_wires();
        }
    };

    or(watches, async {
        let _ = stopped.recv().await;
    })
    .await;
}

async fn accepts(hub: Arc<Hub>, listener: Async<TcpListener>) {
    const RESTS: Duration = Duration::from_millis(200);

    loop {
        let (tcp, from) = match listener.accept().await {
            Ok(came) => came,

            Err(error) => {
                tracing::debug!(%error, "a caller was gone before it was let in");
                Timer::after(RESTS).await;
                continue;
            }
        };
        let from = plain(from);
        let let_in = hub.state().hosting.lets_in(from.ip());

        if let Some((number, stopped)) = let_in {
            hub.spawn(answers(Arc::clone(&hub), tcp, from, number, stopped));
        }
    }
}

async fn answers(
    hub: Arc<Hub>,
    tcp: Async<TcpStream>,
    from: SocketAddr,
    number: u64,
    stopped: Receiver<()>,
) {
    const PROVEN_WITHIN: Duration = Duration::from_secs(5);

    let proven = or(within(PROVEN_WITHIN, asks_who_it_is(&hub, tcp)), async {
        let _ = stopped.recv().await;
        Err(Gone::HungUp)
    })
    .await;

    hub.state()
        .hosting
        .was_asked(number, from.ip(), proven.is_ok());

    match proven {
        Ok((phone, purpose, line)) => serves(&hub, phone, purpose, from, line).await,
        Err(gone) => tracing::debug!(%gone, "a caller was not let in"),
    }
}

async fn asks_who_it_is(
    hub: &Hub,
    tcp: Async<TcpStream>,
) -> Result<(PublicKey, Purpose, Line), Gone> {
    let mut stream = Stream::new(tcp);

    let preface = stream.exactly().await?;

    is_ours(preface)?;

    let knock = stream.message().await?;

    let (answering, second) =
        Answering::knocked(&hub.identity, preface, &knock, Speaks::HERE, || {
            hub.state().hosting.gate()
        })?;

    stream.write(&second).await?;

    let third = stream.message().await?;
    let pairs = answering.pairs();
    let invited = hub
        .state()
        .hosting
        .standing(Instant::now())
        .map(|invited| (invited.number, invited.secret.clone()));

    let caller = match answering.proven(&third, invited.as_ref().map(|(_, secret)| secret)) {
        Ok(caller) => caller,

        Err(mishap) => {
            if let (true, Mishap::NotProven, Some((number, _))) = (pairs, &mishap, invited) {
                hub.was_tried_in_vain(number);
            }

            return Err(mishap.into());
        }
    };

    if pairs {
        let (number, _) = invited.ok_or(Gone::HungUp)?;

        hub.pairs_with(&caller, number)?;
    }

    let carries = match caller.purpose {
        Purpose::Words(_) => Carries::Words,
        Purpose::Files(_) => Carries::Files,
    };
    let mut line = Line::new(stream, caller.sealed, carries);

    if hub.state().known(&caller.phone).is_none() {
        tells_it_was_forgotten(hub, &caller.phone, &mut line).await?;
        return Err(Gone::HungUp);
    }

    Ok((caller.phone, caller.purpose, line))
}

async fn tells_it_was_forgotten(hub: &Hub, phone: &PublicKey, line: &mut Line) -> Result<(), Gone> {
    const PATIENCE: Duration = Duration::from_millis(500);

    if !hub.state().kept.forgotten.iter().any(|one| one == phone) {
        return Ok(());
    }

    let mut out = Vec::new();

    line.sealed
        .lock()
        .seal(&Frame::Goodbye(Goodbye::Forgets).written(), &mut out)?;
    line.stream.write(&out).await?;
    line.hangs_up(PATIENCE).await;
    Ok(())
}

async fn serves(hub: &Arc<Hub>, phone: PublicKey, purpose: Purpose, from: SocketAddr, line: Line) {
    const MOST_ERRANDS: usize = 4;

    match purpose {
        Purpose::Words(seat) => {
            if matches!(seat, Seat::Errand(_)) && hub.state().errands_of(&phone) >= MOST_ERRANDS {
                return;
            }

            let ended = speaks(hub, &phone, seat, from, line).await;

            tracing::debug!(?ended, "the line to a phone ended");

            if matches!(ended, Ended::Goodbye(Goodbye::Forgets)) && hub.forget(&phone, None) {
                hub.happened(Event::ForgottenBy { other: phone });
            }
        }

        Purpose::Files(transfer) => {
            if !hub.state().hosting.takes_a_file_line() {
                return;
            }

            let counted = FileLine(Arc::clone(hub));

            if let Err(error) =
                carrying::answers(Arc::clone(hub), phone, transfer, line, move || {
                    drop(counted)
                })
            {
                tracing::warn!(%error, "no thread for a file");
            }
        }
    }
}

impl Hub {
    fn was_tried_in_vain(&self, number: u64) {
        let is_used = self
            .state()
            .hosting
            .invited
            .as_ref()
            .is_some_and(|invited| invited.used_by.is_some());

        if !is_used {
            self.ends_invitation(Some(number), CodeEnded::WrongTry);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        net::{IpAddr, TcpListener},
        time::{Duration, Instant},
    };

    use super::{Failed, Hosting, listeners, one_neighbour};

    #[test]
    fn strangers_push_each_other_out_and_one_alone_cannot_take_every_place() {
        let mut hosting = Hosting::default();
        let of = |last| IpAddr::from([10, 0, 0, last]);

        let (_, quiet) = hosting.lets_in(of(1)).unwrap();
        let loud: Vec<_> = (0..40).map(|_| hosting.lets_in(of(2)).unwrap().1).collect();

        assert!(!quiet.is_closed());
        assert_eq!(loud.iter().filter(|one| !one.is_closed()).count(), 6);

        for last in 3..100 {
            hosting.lets_in(of(last));
        }

        assert!(quiet.is_closed());
        assert_eq!(hosting.unproven.len(), 16);
    }

    #[test]
    fn who_fails_again_and_again_is_not_listened_to_for_a_while() {
        let mut failed = Failed::default();
        let now = Instant::now();
        let [one, other] = [[10, 0, 0, 1], [10, 0, 0, 2]].map(IpAddr::from);

        for _ in 0..Failed::MOST_OF_ONE {
            assert!(!failed.has_enough_of(one, now));

            failed.counts(one, now);
        }

        assert!(failed.has_enough_of(one, now));
        assert!(!failed.has_enough_of(other, now));
        assert!(!failed.has_enough_of(one, now + Failed::WITHIN + Duration::from_secs(1)));
    }

    #[test]
    fn the_addresses_of_one_network_of_version_six_count_as_one() {
        let [one, two, far] = ["fd00::1", "fd00::2:3", "fd00:0:0:1::1"]
            .map(|written| written.parse::<IpAddr>().unwrap());

        assert_eq!(one_neighbour(one), one_neighbour(two));
        assert_ne!(one_neighbour(one), one_neighbour(far));
    }

    #[test]
    fn a_taken_port_is_left_for_the_last_one_and_then_for_any() {
        let taken = TcpListener::bind("0.0.0.0:0").unwrap();
        let wished = taken.local_addr().unwrap().port();

        smol::block_on(async {
            let (fallen_back, held) = listeners(wished, None).unwrap();

            assert_ne!(fallen_back, wished);

            drop(held);

            assert_eq!(listeners(wished, Some(fallen_back)).unwrap().0, fallen_back);
        });
    }
}
