use std::{
    collections::HashMap,
    fs,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    ops::ControlFlow,
    os::unix::fs::MetadataExt,
    path::Path,
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel},
    thread,
    time::{Duration, Instant},
};

use rustix::process::getuid;
use vde_config::{Settings, TunnelAppsMode, Watch};
use vde_work::{
    MOST_MATCH_V4, MOST_MATCH_V6, SteerMode, TUNNEL_APPS_STATE_ROOT, TunnelAppsOutcome,
    TunnelAppsRule, apply_tunnel_apps, clear_tunnel_apps, may_steer_tunnel_apps, slice_cgroup_path,
    tunnel_apps_state_file,
};
use zbus::{Connection, MatchRule, OwnedObjectPath, block_on, message::Type};

use crate::{
    around::{Around, InUse, NotJoined, Tunnel},
    blocking::{Aside, MARK, Opening, app_mark_for},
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

#[derive(Debug, Default)]
struct SteeringKeeper {
    applied: Option<(TunnelAppsRule, u64)>,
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

impl SteeringKeeper {
    fn reconcile(&mut self, around: &Around, settings: &Settings) {
        let person = getuid().as_raw();
        let desired = desired_steering_for(around, settings, person);

        match desired {
            Some(rule) => {
                if !may_steer_tunnel_apps() {
                    return;
                }

                if let Err(why) = ensure_user_slice(rule.mode.slice_name()) {
                    eprintln!("vde-status: the slice for tunnel apps did not start: {why}");
                    return;
                }

                let live_ino = fs::metadata(&rule.cgroup).ok().map(|meta| meta.ino());

                if let Some(ino) = live_ino
                    && self.applied.as_ref() == Some(&(rule.clone(), ino))
                {
                    return;
                }

                match apply_tunnel_apps(rule.clone()) {
                    Ok(TunnelAppsOutcome::Applied { cgroup_ino }) => {
                        self.applied = Some((rule, cgroup_ino));
                    }

                    Ok(TunnelAppsOutcome::Cleared) => {
                        self.applied = None;
                    }

                    Err(why) => {
                        eprintln!("vde-status: tunnel apps were not applied: {why}");
                        self.applied = None;
                    }
                }
            }

            None => {
                let state_exists =
                    tunnel_apps_state_file(Path::new(TUNNEL_APPS_STATE_ROOT), person).exists();

                if (self.applied.is_some() || state_exists) && may_steer_tunnel_apps() {
                    if let Err(why) = clear_tunnel_apps() {
                        eprintln!("vde-status: tunnel apps were not cleared: {why}");
                    }

                    self.applied = None;
                }
            }
        }
    }

    fn clear_on_exit(&mut self) {
        let person = getuid().as_raw();
        let state_exists =
            tunnel_apps_state_file(Path::new(TUNNEL_APPS_STATE_ROOT), person).exists();

        if (self.applied.is_some() || state_exists) && may_steer_tunnel_apps() {
            let _ = clear_tunnel_apps();

            self.applied = None;
        }
    }
}

pub fn desired_steering_for(
    around: &Around,
    settings: &Settings,
    person: u32,
) -> Option<TunnelAppsRule> {
    let tunnel = around.tunnels.iter().find(|tunnel| {
        if !tunnel.is_wireguard || !tunnel.is_turned_on() || tunnel.stands_aside().is_some() {
            return false;
        }

        let mode = settings
            .vpn
            .tunnels
            .get(&tunnel.uuid)
            .map_or(tunnel.apps_mode, |entry| entry.mode);

        mode != TunnelAppsMode::All
    })?;

    let mode = settings
        .vpn
        .tunnels
        .get(&tunnel.uuid)
        .map_or(tunnel.apps_mode, |entry| entry.mode);
    let wg_mark = if tunnel.fwmark > 0 {
        tunnel.fwmark
    } else {
        MARK
    };

    let mark = app_mark_for(mode, wg_mark)?;
    let steer_mode = match mode {
        TunnelAppsMode::Except => SteerMode::Except,
        TunnelAppsMode::Only => SteerMode::Only,
        TunnelAppsMode::All => return None,
    };

    let tunnel_v4: Vec<Ipv4Addr> = tunnel
        .dns
        .iter()
        .filter_map(|ip| match ip {
            IpAddr::V4(ip) if !ip.is_unspecified() && !ip.is_multicast() => Some(*ip),
            _ => None,
        })
        .take(MOST_MATCH_V4)
        .collect();
    let tunnel_v6: Vec<Ipv6Addr> = tunnel
        .dns
        .iter()
        .filter_map(|ip| match ip {
            IpAddr::V6(ip) if !ip.is_unspecified() && !ip.is_multicast() => Some(*ip),
            _ => None,
        })
        .take(MOST_MATCH_V6)
        .collect();

    let net_v4 = around
        .in_use
        .iter()
        .flat_map(|used| &used.dns)
        .find_map(|ip| match ip {
            IpAddr::V4(ip) if !ip.is_unspecified() && !ip.is_multicast() => Some(*ip),
            _ => None,
        });
    let net_v6 = around
        .in_use
        .iter()
        .flat_map(|used| &used.dns)
        .find_map(|ip| match ip {
            IpAddr::V6(ip) if !ip.is_unspecified() && !ip.is_multicast() => Some(*ip),
            _ => None,
        });

    let (target_v4, target_v6, match_v4, match_v6) = match steer_mode {
        SteerMode::Except => (net_v4, net_v6, tunnel_v4, tunnel_v6),
        SteerMode::Only => (
            tunnel_v4.first().copied(),
            tunnel_v6.first().copied(),
            Vec::new(),
            Vec::new(),
        ),
    };

    Some(TunnelAppsRule {
        tunnel_uuid: tunnel.uuid.clone(),
        mode: steer_mode,
        cgroup: slice_cgroup_path(person, steer_mode.slice_name()),
        mark,
        target_v4,
        target_v6,
        match_v4,
        match_v6,
    })
}

pub fn ensure_user_slice(slice: &str) -> zbus::Result<()> {
    const SYSTEMD: &str = "org.freedesktop.systemd1";
    const SYSTEMD_AT: &str = "/org/freedesktop/systemd1";
    const SYSTEMD_MANAGER: &str = "org.freedesktop.systemd1.Manager";

    block_on(async {
        let bus = Connection::session().await?;

        bus.call_method(
            Some(SYSTEMD),
            SYSTEMD_AT,
            Some(SYSTEMD_MANAGER),
            "StartUnit",
            &(slice, "replace"),
        )
        .await?
        .body()
        .deserialize::<OwnedObjectPath>()?;
        Ok(())
    })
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
    let mut steering = SteeringKeeper::default();

    loop {
        if let Ok(around) = block_on(Around::read(&connection)) {
            let settings = Settings::load().unwrap_or_default();
            let place = Whereabouts::of(&around.in_use, &settings.vpn.trusted);

            *patience = Patience::default();

            for (at, deed) in keeping.next(Instant::now(), place, &around.tunnels) {
                let tunnel = &around.tunnels[at];

                if let Err(why) = block_on(done(&connection, tunnel, deed)) {
                    eprintln!("vde-status: a tunnel is not where it belongs: {why}");
                }
            }

            steering.reconcile(&around, &settings);
        }

        let waits = keeping
            .looks_again_in(Instant::now())
            .unwrap_or(LOOKS_AT_LEAST_EVERY);

        match changes.recv_timeout(waits) {
            Ok(()) => thread::sleep(AT_REST),
            Err(RecvTimeoutError::Timeout) => {}

            Err(RecvTimeoutError::Disconnected) => {
                steering.clear_on_exit();
                return ControlFlow::Break(());
            }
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
    use std::{
        collections::BTreeMap,
        net::{Ipv4Addr, Ipv6Addr},
        time::{Duration, Instant},
    };

    use vde_config::{Settings, TunnelApps, TunnelAppsMode};
    use vde_work::{BYPASS_MARK, SteerMode, TUNNEL_APP_MARK};
    use zbus::OwnedObjectPath;

    use super::{Deed, Keeping, Whereabouts, desired_steering_for};
    use crate::{
        around::{Around, InUse, Through, Tunnel},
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

    #[test]
    fn desired_steering_picks_the_right_slice_mark_and_dns_for_except_and_only() {
        let mut office = tunnel(true);

        office.dns = vec!["10.8.0.1".parse().unwrap(), "fd08::1".parse().unwrap()];

        let mut wire = InUse::unknown("wire", Through::Cable);

        wire.dns = vec![
            "192.168.77.1".parse().unwrap(),
            "2001:db8:77::1".parse().unwrap(),
        ];

        let around = Around {
            in_use: vec![wire],
            tunnels: vec![office],
            ..Around::default()
        };
        let mut settings = Settings::default();

        assert_eq!(desired_steering_for(&around, &settings, 1000), None);

        settings.vpn.tunnels = BTreeMap::from([(
            "office".to_owned(),
            TunnelApps {
                mode: TunnelAppsMode::Except,
                apps: vec!["org.mozilla.firefox".to_owned()],
            },
        )]);

        let except = desired_steering_for(&around, &settings, 1000).unwrap();

        assert_eq!(except.mode, SteerMode::Except);
        assert_eq!(except.mark, BYPASS_MARK);
        assert_eq!(except.target_v4, Some(Ipv4Addr::new(192, 168, 77, 1)));
        assert_eq!(
            except.target_v6,
            Some("2001:db8:77::1".parse::<Ipv6Addr>().unwrap())
        );
        assert_eq!(except.match_v4, [Ipv4Addr::new(10, 8, 0, 1)]);
        assert_eq!(except.match_v6, ["fd08::1".parse::<Ipv6Addr>().unwrap()]);

        settings.vpn.tunnels.get_mut("office").unwrap().mode = TunnelAppsMode::Only;

        let only = desired_steering_for(&around, &settings, 1000).unwrap();

        assert_eq!(only.mode, SteerMode::Only);
        assert_eq!(only.mark, TUNNEL_APP_MARK);
        assert_eq!(only.target_v4, Some(Ipv4Addr::new(10, 8, 0, 1)));
        assert_eq!(only.target_v6, Some("fd08::1".parse::<Ipv6Addr>().unwrap()));
        assert!(only.match_v4.is_empty() && only.match_v6.is_empty());
    }
}
