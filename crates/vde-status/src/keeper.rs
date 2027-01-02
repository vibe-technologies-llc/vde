use std::{
    collections::HashMap,
    ops::ControlFlow,
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel},
    thread,
    time::{Duration, Instant},
};

use vde_config::{Settings, Watch};
use zbus::{Connection, MatchRule, block_on, message::Type};

use crate::{
    around::{Around, InUse, NotJoined, Tunnel},
    blocking::{Aside, Opening},
    network::{MANAGER, MANAGER_AT},
    patience::Patience,
    signals::Ears,
};

const ACTIVE_AT: &str = "/org/freedesktop/NetworkManager/ActiveConnection";
const A_HALF_IS_ON_ITS_WAY_FOR: Duration = Duration::from_secs(4);
const AT_REST: Duration = Duration::from_millis(200);
const LOOKS_AT_LEAST_EVERY: Duration = Duration::from_secs(600);
const TRIED_AGAIN_AFTER: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Whereabouts {
    Nowhere,
    Trusted,
    Strange(Vec<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Deed {
    StepAside,
    TurnOn,
}

#[derive(Debug, Default)]
struct Keeping {
    was: Option<Whereabouts>,
    halves: HashMap<String, Instant>,
}

impl Whereabouts {
    fn of(in_use: &[InUse], trusted: &[String]) -> Self {
        let mut all: Vec<String> = in_use.iter().map(|used| used.saved.uuid.clone()).collect();

        all.sort();

        if all.is_empty() {
            Self::Nowhere
        } else if all.iter().all(|uuid| trusted.contains(uuid)) {
            Self::Trusted
        } else {
            Self::Strange(all)
        }
    }

    fn is_entered_from(&self, before: &Self) -> bool {
        match (self, before) {
            (Self::Strange(now), Self::Strange(before)) => {
                now.iter().any(|uuid| !before.contains(uuid))
            }

            (Self::Nowhere, before) => *before == Self::Trusted,
            (now, before) => now != before,
        }
    }
}

impl Keeping {
    fn next(&mut self, now: Instant, place: Whereabouts, tunnels: &[Tunnel]) -> Vec<(usize, Deed)> {
        let is_entered = self
            .was
            .as_ref()
            .is_some_and(|before| place.is_entered_from(before));
        let is_trusted = place == Whereabouts::Trusted;
        let is_new_here = self.was.is_none();

        self.was = Some(place);
        self.halves.retain(|uuid, _| {
            tunnels
                .iter()
                .any(|tunnel| tunnel.uuid == *uuid && is_a_half(tunnel))
        });

        tunnels
            .iter()
            .enumerate()
            .filter(|(_, tunnel)| tunnel.is_wireguard)
            .filter_map(|(at, tunnel)| {
                if tunnel.stands_aside() == Some(Aside::SigningIn) {
                    return None;
                }

                let deed = match (tunnel.by_itself, is_trusted) {
                    (true, true) if is_entered || is_new_here => {
                        tunnel.is_turned_on().then_some(Deed::StepAside)
                    }

                    (true, false) if is_entered => (!tunnel.is_turned_on()).then_some(Deed::TurnOn),

                    _ => None,
                };

                deed.or_else(|| self.mended(now, tunnel))
                    .map(|deed| (at, deed))
            })
            .collect()
    }

    fn mended(&mut self, now: Instant, tunnel: &Tunnel) -> Option<Deed> {
        if !is_a_half(tunnel) {
            return None;
        }

        let due = self
            .halves
            .entry(tunnel.uuid.clone())
            .or_insert(now + A_HALF_IS_ON_ITS_WAY_FOR);

        if now < *due {
            return None;
        }

        *due = now + TRIED_AGAIN_AFTER;
        Some(Deed::TurnOn)
    }

    fn looks_again_in(&self, now: Instant) -> Option<Duration> {
        self.halves
            .values()
            .min()
            .map(|due| due.saturating_duration_since(now))
    }
}

fn is_a_half(tunnel: &Tunnel) -> bool {
    tunnel.is_blocking() && !tunnel.is_open && !tunnel.is_opening
}

pub fn keep_the_tunnels() {
    let (says, changes) = channel();
    let of_the_settings = says.clone();

    thread::spawn(move || {
        let Ok(watch) = Watch::new() else {
            return;
        };

        while watch.wait().is_ok() && of_the_settings.send(()).is_ok() {}
    });

    thread::spawn(move || {
        let mut patience = Patience::default();

        loop {
            if kept_up((&says, &changes), &mut patience).is_break() {
                return;
            }

            thread::sleep(patience.waits());
        }
    });
}

fn kept_up(
    (says, changes): (&Sender<()>, &Receiver<()>),
    patience: &mut Patience,
) -> ControlFlow<()> {
    let Ok(connection) = block_on(Connection::system()) else {
        return ControlFlow::Continue(());
    };
    let (ends, ended) = channel::<()>();
    let heard = (says.clone(), connection.clone());

    thread::spawn(move || {
        let (says, connection) = heard;

        if let Err(why) = block_on(hear(&connection, &says)) {
            eprintln!("vde-status: what the networks do is not heard: {why}");
        }

        drop(ends);

        let _ = says.send(());
    });

    let mut keeping = Keeping::default();

    loop {
        if let Ok(around) = block_on(Around::read(&connection)) {
            let place = Whereabouts::of(&around.in_use, &trusted_networks());

            *patience = Patience::default();

            for (at, deed) in keeping.next(Instant::now(), place, &around.tunnels) {
                let tunnel = &around.tunnels[at];

                if let Err(why) = block_on(done(&connection, tunnel, deed)) {
                    eprintln!("vde-status: a tunnel is not where it belongs: {why}");
                }
            }
        }

        let waits = keeping
            .looks_again_in(Instant::now())
            .unwrap_or(LOOKS_AT_LEAST_EVERY);

        match changes.recv_timeout(waits) {
            Ok(()) => thread::sleep(AT_REST),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return ControlFlow::Break(()),
        }

        while changes.try_recv().is_ok() {}

        if ended.try_recv() == Err(TryRecvError::Disconnected) {
            return ControlFlow::Continue(());
        }
    }
}

pub(crate) fn trusted_networks() -> Vec<String> {
    Settings::load().unwrap_or_default().vpn.trusted
}

async fn hear(connection: &Connection, says: &Sender<()>) -> zbus::Result<()> {
    let of_the_manager = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(MANAGER)
        .path(MANAGER_AT)
        .build()?;
    let of_what_is_in_use = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(MANAGER)
        .path_namespace(ACTIVE_AT)
        .build()?;
    let of_who_is_there = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.DBus")
        .member("NameOwnerChanged")
        .arg(0, MANAGER)
        .build()?;

    Ears::open(
        connection,
        [of_the_manager, of_what_is_in_use, of_who_is_there],
    )
    .await?
    .hear(|_| says.send(()).is_ok())
    .await;
    Ok(())
}

async fn done(connection: &Connection, tunnel: &Tunnel, deed: Deed) -> Result<(), NotJoined> {
    match deed {
        Deed::TurnOn => tunnel.opened_over(connection).await,
        Deed::StepAside => stepped_aside(connection, tunnel, Aside::Trusted)
            .await
            .map(|_| ()),
    }
}

async fn stepped_aside(
    connection: &Connection,
    tunnel: &Tunnel,
    why: Aside,
) -> Result<Option<Opening>, NotJoined> {
    let not_left = |_| NotJoined::NotLeft {
        name: tunnel.name.clone(),
    };
    let opening = match tunnel.block {
        Some(_) => Some(
            Opening::made_over(connection, &tunnel.uuid, why)
                .await
                .map_err(not_left)?,
        ),
        None => None,
    };

    tunnel.left_alone_over(connection).await?;
    Ok(opening)
}

impl Tunnel {
    pub fn let_the_person_sign_in(
        self,
        for_as_long_as: Duration,
        ended: impl FnOnce(Result<(), NotJoined>) + Send + 'static,
    ) {
        thread::spawn(move || {
            let begun = block_on(async {
                let connection = Connection::system().await?;
                let opening = stepped_aside(&connection, &self, Aside::SigningIn).await?;

                Ok((connection, opening))
            });

            match begun {
                Err(why) => ended(Err(why)),

                Ok((connection, opening)) => {
                    ended(Ok(()));
                    self.comes_back(&connection, opening, for_as_long_as);
                }
            }
        });
    }

    fn comes_back(
        &self,
        connection: &Connection,
        opening: Option<Opening>,
        for_as_long_as: Duration,
    ) {
        const LOOKS_EVERY: Duration = Duration::from_secs(1);

        let until = Instant::now() + for_as_long_as;
        let stands = || match &opening {
            Some(opening) => block_on(opening.stands(connection)),
            None => true,
        };

        while stands() {
            if Instant::now() < until {
                thread::sleep(LOOKS_EVERY);
                continue;
            }

            if let Err(why) = block_on(self.opened_over(connection)) {
                eprintln!("vde-status: a tunnel is not back after signing in: {why}");
            }

            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use zbus::OwnedObjectPath;

    use super::{Deed, Keeping, Whereabouts};
    use crate::{
        around::Tunnel,
        blocking::{Aside, Block},
    };

    fn strange(uuid: &str) -> Whereabouts {
        Whereabouts::Strange(vec![uuid.to_owned()])
    }

    fn tunnel(is_open: bool) -> Tunnel {
        let mut tunnel = Tunnel::unknown("Office");

        tunnel.uuid = "office".to_owned();
        tunnel.is_wireguard = true;
        tunnel.by_itself = true;
        tunnel.is_turned(is_open);
        tunnel
    }

    fn blocking(is_up: bool, is_open: bool) -> Tunnel {
        let mut tunnel = tunnel(is_open);

        tunnel.block = Some(Block {
            is_up,
            lets_the_house_through: true,
            stands_aside: None,
            kept: OwnedObjectPath::default(),
            active: None,
        });
        tunnel
    }

    #[test]
    fn a_tunnel_steps_aside_where_it_is_trusted_and_is_back_on_the_way_out() {
        let now = Instant::now();
        let mut keeping = Keeping::default();

        assert_eq!(keeping.next(now, strange("cafe"), &[tunnel(true)]), []);
        assert_eq!(
            keeping.next(now, Whereabouts::Trusted, &[tunnel(true)]),
            [(0, Deed::StepAside)]
        );
        assert_eq!(
            keeping.next(now, Whereabouts::Trusted, &[tunnel(false)]),
            []
        );
        assert_eq!(
            keeping.next(now, Whereabouts::Nowhere, &[tunnel(false)]),
            [(0, Deed::TurnOn)]
        );
    }

    #[test]
    fn what_the_person_turned_by_hand_stays_until_another_network() {
        let now = Instant::now();
        let mut keeping = Keeping::default();

        keeping.next(now, strange("cafe"), &[tunnel(true)]);

        assert_eq!(keeping.next(now, strange("cafe"), &[tunnel(false)]), []);
        assert_eq!(
            keeping.next(now, Whereabouts::Nowhere, &[tunnel(false)]),
            []
        );
        assert_eq!(
            keeping.next(now, strange("hotel"), &[tunnel(false)]),
            [(0, Deed::TurnOn)]
        );

        keeping.next(now, Whereabouts::Trusted, &[tunnel(false)]);

        assert_eq!(keeping.next(now, Whereabouts::Trusted, &[tunnel(true)]), []);
    }

    #[test]
    fn a_tunnel_that_only_the_person_turns_on_is_left_alone() {
        let now = Instant::now();
        let mut keeping = Keeping::default();
        let by_hand = |is_open| {
            let mut tunnel = tunnel(is_open);

            tunnel.by_itself = false;
            tunnel
        };

        assert_eq!(
            keeping.next(now, Whereabouts::Trusted, &[by_hand(true)]),
            []
        );
        assert_eq!(keeping.next(now, strange("cafe"), &[by_hand(false)]), []);
    }

    #[test]
    fn a_block_without_its_tunnel_gets_it_back_and_not_at_once() {
        let now = Instant::now();
        let mut keeping = Keeping::default();
        let half = || [blocking(true, false)];
        let after = |seconds| now + Duration::from_secs(seconds);

        assert_eq!(keeping.next(now, strange("cafe"), &half()), []);
        assert_eq!(keeping.looks_again_in(now), Some(Duration::from_secs(4)));
        assert_eq!(
            keeping.next(after(4), strange("cafe"), &half()),
            [(0, Deed::TurnOn)]
        );
        assert_eq!(keeping.next(after(5), strange("cafe"), &half()), []);
        assert_eq!(
            keeping.next(after(24), strange("cafe"), &half()),
            [(0, Deed::TurnOn)]
        );

        keeping.next(after(25), strange("cafe"), &[blocking(true, true)]);

        assert_eq!(keeping.looks_again_in(now), None);
    }

    #[test]
    fn nobody_is_disturbed_who_signs_in_to_a_network() {
        let now = Instant::now();
        let mut keeping = Keeping::default();
        let mut signing_in = blocking(false, false);

        if let Some(block) = &mut signing_in.block {
            block.stands_aside = Some(Aside::SigningIn);
        }

        keeping.next(now, strange("cafe"), &[blocking(true, true)]);

        assert_eq!(keeping.next(now, strange("hotel"), &[signing_in]), []);
    }

    #[test]
    fn a_place_is_trusted_only_if_every_network_in_use_is() {
        use crate::around::{InUse, Through};

        let used = |uuid: &str| {
            let mut used = InUse::unknown(uuid, Through::Cable);

            used.saved.uuid = uuid.to_owned();
            used
        };
        let trusted = ["home".to_owned()];

        assert_eq!(Whereabouts::of(&[], &trusted), Whereabouts::Nowhere);
        assert_eq!(
            Whereabouts::of(&[used("home")], &trusted),
            Whereabouts::Trusted
        );
        assert_eq!(
            Whereabouts::of(&[used("home"), used("cafe")], &trusted),
            Whereabouts::Strange(vec!["cafe".to_owned(), "home".to_owned()])
        );
    }
}
