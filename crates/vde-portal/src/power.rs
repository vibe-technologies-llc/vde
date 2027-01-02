use std::{
    collections::HashMap,
    env,
    future::poll_fn,
    iter::once,
    pin::Pin,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    task::Poll,
    thread,
    time::Duration,
};

use futures_core::Stream;
use vde_config::{Lid, Rest, WhenEmpty};
use vde_wayland::{Idle, ScreenHere};
use zbus::{
    Connection, MatchRule, Message, MessageStream, OwnedFd, OwnedObjectPath, OwnedVariant, Proxy,
    Variant, block_on, message::Type, proxy::MethodFlags,
};

use crate::{awake::Keeper, words};

const UPOWER: &str = "org.freedesktop.UPower";
const UPOWER_AT: &str = "/org/freedesktop/UPower";
const UPOWER_DEVICE: &str = "org.freedesktop.UPower.Device";
const DISPLAY_DEVICE: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
const LOGIND: &str = "org.freedesktop.login1";
const LOGIND_AT: &str = "/org/freedesktop/login1";
const LOGIND_MANAGER: &str = "org.freedesktop.login1.Manager";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
const NOTIFICATIONS_AT: &str = "/org/freedesktop/Notifications";
const UNASKED: MethodFlags = MethodFlags::NO_AUTO_START;

const LOW_PERCENT: f64 = 15.0;
const VERY_LOW_PERCENT: f64 = 5.0;
const EMPTY_PERCENT: f64 = 2.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BatteryState {
    pub is_present: bool,
    pub is_draining: bool,
    pub percentage: f64,
    pub time_to_empty: Option<Duration>,
    pub is_action_level: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PowerSnapshot {
    pub on_battery: bool,
    pub lid_is_present: bool,
    pub lid_is_closed: bool,
    pub battery: BatteryState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatteryWarning {
    Low,
    VeryLow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerAction {
    Notify {
        warning: BatteryWarning,
        percentage: u32,
        time_to_empty: Option<Duration>,
    },
    ClearNotice,
    Sleep,
    Hibernate,
    Lock,
    TurnScreensOff,
    WakeScreens,
}

#[derive(Debug, Default)]
pub struct Policy {
    warned_low: bool,
    warned_very_low: bool,
    acted_empty: bool,
    lid_was_closed: Option<bool>,
    screens_darkened_by_lid: bool,
}

#[derive(Clone, Debug)]
pub struct Power {
    asks: Sender<Event>,
}

struct Watch {
    session_bus: Connection,
    keeper: Arc<Keeper>,
    idle: Option<Idle>,
    policy: Policy,
    rest: Rest,
    notice: u32,
}

struct Machine<'a> {
    bus: &'a Connection,
    snapshot: PowerSnapshot,
    can_hibernate: bool,
    lid_lock: Option<OwnedFd>,
    armed: Option<Duration>,
    was_kept_from_sleep: bool,
    told_on_battery: Option<bool>,
}

#[derive(Clone, Debug)]
enum Event {
    UpowerChanged,
    LogindResumed,
    LogindChanged,
    InhibitorsChanged,
    SettingsChanged(Rest),
    IdleChanged(bool),
    BusLost,
}

impl Policy {
    pub fn battery_changed(
        &mut self,
        snapshot: &PowerSnapshot,
        rest: &Rest,
        can_hibernate: bool,
    ) -> Vec<PowerAction> {
        let is_charging_or_on_power =
            !snapshot.on_battery || (snapshot.battery.is_present && !snapshot.battery.is_draining);

        if is_charging_or_on_power {
            let had_warning = self.warned_low || self.warned_very_low;

            self.warned_low = false;
            self.warned_very_low = false;
            self.acted_empty = false;

            return if had_warning {
                vec![PowerAction::ClearNotice]
            } else {
                Vec::new()
            };
        }

        if !snapshot.battery.is_present || !snapshot.battery.is_draining {
            return Vec::new();
        }

        let percentage = snapshot.battery.percentage;
        let shown = percentage.clamp(0.0, 100.0).round() as u32;
        let mut actions = Vec::new();

        if (percentage <= EMPTY_PERCENT || snapshot.battery.is_action_level) && !self.acted_empty {
            self.acted_empty = true;
            self.warned_low = true;

            match rest.when_empty {
                WhenEmpty::Sleep => {
                    self.warned_very_low = true;
                    actions.push(PowerAction::Sleep);
                }

                WhenEmpty::Hibernate => {
                    self.warned_very_low = true;
                    actions.push(if can_hibernate {
                        PowerAction::Hibernate
                    } else {
                        PowerAction::Sleep
                    });
                }

                WhenEmpty::Nothing => {
                    if !self.warned_very_low {
                        self.warned_very_low = true;
                        actions.push(PowerAction::Notify {
                            warning: BatteryWarning::VeryLow,
                            percentage: shown,
                            time_to_empty: snapshot.battery.time_to_empty,
                        });
                    }
                }
            }
        } else if percentage <= VERY_LOW_PERCENT && !self.warned_very_low {
            self.warned_low = true;
            self.warned_very_low = true;
            actions.push(PowerAction::Notify {
                warning: BatteryWarning::VeryLow,
                percentage: shown,
                time_to_empty: snapshot.battery.time_to_empty,
            });
        } else if percentage <= LOW_PERCENT && !self.warned_low {
            self.warned_low = true;
            actions.push(PowerAction::Notify {
                warning: BatteryWarning::Low,
                percentage: shown,
                time_to_empty: snapshot.battery.time_to_empty,
            });
        }

        actions
    }

    pub fn lid_changed(
        &mut self,
        lid_is_present: bool,
        lid_is_closed: bool,
        rest: &Rest,
        has_other_screen: bool,
    ) -> Option<PowerAction> {
        if !lid_is_present {
            self.lid_was_closed = None;
            self.screens_darkened_by_lid = false;
            return None;
        }

        let was_closed = self.lid_was_closed.replace(lid_is_closed);

        match (was_closed, lid_is_closed) {
            (Some(false), true) => {
                if rest.ignores_lid_with_screen && has_other_screen {
                    return None;
                }

                match rest.lid {
                    Lid::Sleep => Some(PowerAction::Sleep),
                    Lid::Lock => Some(PowerAction::Lock),

                    Lid::ScreensOff => {
                        self.screens_darkened_by_lid = true;
                        Some(PowerAction::TurnScreensOff)
                    }

                    Lid::Nothing => None,
                }
            }

            (Some(true), false) => std::mem::take(&mut self.screens_darkened_by_lid)
                .then_some(PowerAction::WakeScreens),

            _ => None,
        }
    }

    pub fn idle_sleep_action(
        rest: &Rest,
        on_battery: bool,
        is_kept_awake: bool,
    ) -> Option<PowerAction> {
        (!is_kept_awake && rest.sleeps(on_battery).is_some()).then_some(PowerAction::Sleep)
    }
}

impl Power {
    pub fn watch(session_bus: Connection, keeper: Arc<Keeper>, rest: Rest) -> Self {
        let (asks, waiting) = channel();
        let of_keeper = asks.clone();

        keeper.on_change(move || {
            let _ = of_keeper.send(Event::InhibitorsChanged);
        });

        let of_idle = asks.clone();
        let idle = Idle::watched(move |is_idle| of_idle.send(Event::IdleChanged(is_idle)).is_ok())
            .inspect_err(|error| eprintln!("vde-portal: idle sleep is not watched: {error}"))
            .ok();
        let for_thread = asks.clone();

        thread::spawn(move || {
            let watch = Watch {
                session_bus,
                keeper,
                idle,
                policy: Policy::default(),
                rest,
                notice: 0,
            };

            watch.keep_up(&for_thread, &waiting);
        });
        Self { asks }
    }

    pub fn settled(&self, rest: Rest) {
        let _ = self.asks.send(Event::SettingsChanged(rest));
    }
}

pub fn has_external_screen(enabled_screens: &[&str]) -> bool {
    enabled_screens.len() > 1 || enabled_screens.iter().any(|name| !is_internal_screen(name))
}

pub fn is_block_inhibited(block_inhibited: &str) -> bool {
    block_inhibited
        .split(':')
        .any(|what| matches!(what, "idle" | "sleep"))
}

fn is_internal_screen(name: &str) -> bool {
    name.starts_with("eDP-")
        || name.starts_with("LVDS-")
        || name.starts_with("DSI-")
        || matches!(name, "eDP" | "LVDS" | "DSI")
}

impl Watch {
    fn keep_up(mut self, asks: &Sender<Event>, waiting: &Receiver<Event>) {
        const FIRST_WAIT: Duration = Duration::from_secs(1);
        const LONGEST_WAIT: Duration = Duration::from_secs(60);

        let mut waits = FIRST_WAIT;

        loop {
            if let Ok(bus) = block_on(Connection::system()) {
                let (asks, heard_on) = (asks.clone(), bus.clone());

                thread::spawn(move || {
                    let _ = block_on(listen(&heard_on, &asks));
                    let _ = asks.send(Event::BusLost);
                });

                waits = FIRST_WAIT;

                if !self.follow(&bus, waiting) {
                    return;
                }
            }

            thread::sleep(waits);
            waits = (waits * 2).min(LONGEST_WAIT);
        }
    }

    fn follow(&mut self, bus: &Connection, waiting: &Receiver<Event>) -> bool {
        let mut machine = Machine {
            bus,
            snapshot: block_on(read_upower_on(bus)).unwrap_or_default(),
            can_hibernate: block_on(can_hibernate_on(bus)),
            lid_lock: None,
            armed: None,
            was_kept_from_sleep: false,
            told_on_battery: None,
        };

        machine.hold_the_lid();
        machine.tell_compositor_of_battery();
        self.wait_for_nobody(&mut machine, false);
        self.heed(&machine);

        loop {
            let Ok(first) = waiting.recv() else {
                return false;
            };

            for event in once(first).chain(waiting.try_iter()) {
                match event {
                    Event::BusLost => return true,

                    Event::UpowerChanged => {
                        machine.look_again();
                        machine.tell_compositor_of_battery();
                        self.heed(&machine);
                        self.wait_for_nobody(&mut machine, false);
                    }

                    Event::LogindResumed => {
                        machine.look_again();
                        machine.tell_compositor_of_battery();
                        self.heed(&machine);
                        self.wait_for_nobody(&mut machine, true);
                    }

                    Event::LogindChanged => {
                        machine.can_hibernate = block_on(can_hibernate_on(bus));
                        machine.lid_lock = None;
                        machine.hold_the_lid();
                        self.wait_again_once_nothing_keeps_it_awake(&mut machine);
                    }

                    Event::InhibitorsChanged => {
                        self.wait_again_once_nothing_keeps_it_awake(&mut machine);
                    }

                    Event::SettingsChanged(rest) => {
                        self.rest = rest;
                        self.wait_for_nobody(&mut machine, false);
                    }

                    Event::IdleChanged(false) => machine.was_kept_from_sleep = false,
                    Event::IdleChanged(true) => self.sleep_as_nobody_is_here(&mut machine),
                }
            }
        }
    }

    fn sleep_as_nobody_is_here(&mut self, machine: &mut Machine<'_>) {
        let is_kept_awake = self.is_kept_awake(machine.bus);
        let action =
            Policy::idle_sleep_action(&self.rest, machine.snapshot.on_battery, is_kept_awake);

        machine.was_kept_from_sleep =
            is_kept_awake && self.rest.sleeps(machine.snapshot.on_battery).is_some();

        if let Some(action) = action.filter(|_| block_on(is_this_session_in_front(machine.bus))) {
            self.perform(machine.bus, action);
        }
    }

    fn wait_again_once_nothing_keeps_it_awake(&self, machine: &mut Machine<'_>) {
        if machine.was_kept_from_sleep && !self.is_kept_awake(machine.bus) {
            self.wait_for_nobody(machine, true);
        }
    }

    fn wait_for_nobody(&self, machine: &mut Machine<'_>, begins_anew: bool) {
        let wanted = self.rest.sleeps(machine.snapshot.on_battery);

        if begins_anew {
            machine.was_kept_from_sleep = false;
        }

        if begins_anew || wanted != machine.armed {
            machine.armed = wanted;

            if let Some(idle) = &self.idle {
                idle.after(wanted);
            }
        }
    }

    fn is_kept_awake(&self, bus: &Connection) -> bool {
        self.keeper.keeps().machine || block_on(is_logind_inhibited_on(bus))
    }

    fn heed(&mut self, machine: &Machine<'_>) {
        let snapshot = &machine.snapshot;

        for action in self
            .policy
            .battery_changed(snapshot, &self.rest, machine.can_hibernate)
        {
            self.perform(machine.bus, action);
        }

        let needs_screens = snapshot.lid_is_present && snapshot.lid_is_closed;
        let has_other_screen =
            needs_screens && self.rest.ignores_lid_with_screen && external_screen_connected();
        let of_the_lid = self.policy.lid_changed(
            snapshot.lid_is_present,
            snapshot.lid_is_closed,
            &self.rest,
            has_other_screen,
        );

        if let Some(action) = of_the_lid {
            self.perform(machine.bus, action);
        }
    }

    fn perform(&mut self, bus: &Connection, action: PowerAction) {
        match action {
            PowerAction::Notify {
                warning,
                percentage,
                time_to_empty,
            } => {
                let told = block_on(send_battery_notice_on(
                    &self.session_bus,
                    self.notice,
                    warning,
                    percentage,
                    time_to_empty,
                ));

                match told {
                    Ok(notice) => self.notice = notice,

                    Err(error) => {
                        eprintln!("vde-portal: nobody was told of the battery: {error}");
                    }
                }
            }

            PowerAction::ClearNotice => {
                let notice = std::mem::take(&mut self.notice);

                if notice != 0 {
                    let _ = block_on(close_notice_on(&self.session_bus, notice));
                }
            }

            PowerAction::Sleep => {
                if let Err(error) = block_on(suspend_on(bus)) {
                    eprintln!("vde-portal: the machine does not sleep: {error}");
                }
            }

            PowerAction::Hibernate => {
                if let Err(error) = block_on(hibernate_on(bus)) {
                    eprintln!("vde-portal: the machine does not hibernate: {error}");
                }
            }

            PowerAction::Lock => {
                if let Err(error) = vde_wayland::lock_the_session() {
                    eprintln!("vde-portal: the session is not locked: {error}");
                }
            }

            PowerAction::TurnScreensOff => {
                if let Err(error) = vde_wayland::rest_the_screens() {
                    eprintln!("vde-portal: the screens stay lit: {error}");
                }
            }

            PowerAction::WakeScreens => {
                if let Err(error) = vde_wayland::wake_the_screens() {
                    eprintln!("vde-portal: the screens stay dark: {error}");
                }
            }
        }
    }
}

impl Machine<'_> {
    fn look_again(&mut self) {
        if let Ok(snapshot) = block_on(read_upower_on(self.bus)) {
            self.snapshot = snapshot;
        }

        self.hold_the_lid();
    }

    fn tell_compositor_of_battery(&mut self) {
        let on_battery = self.snapshot.on_battery;

        if self.told_on_battery == Some(on_battery) {
            return;
        }

        if let Err(error) = vde_wayland::on_battery(on_battery) {
            eprintln!("vde-portal: the compositor was not told of the battery: {error}");
        } else {
            self.told_on_battery = Some(on_battery);
        }
    }

    fn hold_the_lid(&mut self) {
        if !self.snapshot.lid_is_present {
            self.lid_lock = None;
        } else if self.lid_lock.is_none() {
            self.lid_lock = block_on(inhibit_lid_on(self.bus))
                .inspect_err(|error| eprintln!("vde-portal: the lid is left to others: {error}"))
                .ok();
        }
    }
}

fn external_screen_connected() -> bool {
    let screens: Vec<ScreenHere> = vde_wayland::screens_here().unwrap_or_default();
    let enabled: Vec<&str> = screens
        .iter()
        .filter(|screen| screen.is_on)
        .map(|screen| screen.name.as_str())
        .collect();

    has_external_screen(&enabled)
}

async fn listen(connection: &Connection, asks: &Sender<Event>) -> zbus::Result<()> {
    let rules = [
        MatchRule::builder()
            .msg_type(Type::Signal)
            .interface(PROPERTIES)
            .path_namespace(UPOWER_AT)
            .build()?,
        MatchRule::builder()
            .msg_type(Type::Signal)
            .sender("org.freedesktop.DBus")
            .member("NameOwnerChanged")
            .arg(0, UPOWER)
            .build()?,
        MatchRule::builder()
            .msg_type(Type::Signal)
            .interface(LOGIND_MANAGER)
            .path(LOGIND_AT)
            .member("PrepareForSleep")
            .build()?,
        MatchRule::builder()
            .msg_type(Type::Signal)
            .interface(PROPERTIES)
            .path(LOGIND_AT)
            .build()?,
        MatchRule::builder()
            .msg_type(Type::Signal)
            .sender("org.freedesktop.DBus")
            .member("NameOwnerChanged")
            .arg(0, LOGIND)
            .build()?,
    ];
    let mut streams = Vec::with_capacity(rules.len());

    for rule in rules {
        streams.push(MessageStream::for_match_rule(rule, connection, None).await?);
    }

    loop {
        let heard = poll_fn(|context| {
            streams
                .iter_mut()
                .enumerate()
                .find_map(
                    |(index, stream)| match Pin::new(stream).poll_next(context) {
                        Poll::Ready(message) => Some(Poll::Ready((index, message))),
                        Poll::Pending => None,
                    },
                )
                .unwrap_or(Poll::Pending)
        })
        .await;

        let (index, Some(message)) = heard else {
            return Ok(());
        };
        let Ok(message): zbus::Result<Message> = message else {
            continue;
        };

        let event = match index {
            0 | 1 => Some(Event::UpowerChanged),
            2 => message
                .body()
                .deserialize::<bool>()
                .ok()
                .filter(|sleeping| !*sleeping)
                .map(|_| Event::LogindResumed),
            3 => Some(Event::InhibitorsChanged),
            4 => Some(Event::LogindChanged),
            _ => None,
        };

        if let Some(event) = event
            && asks.send(event).is_err()
        {
            return Ok(());
        }
    }
}

async fn read_upower_on(connection: &Connection) -> zbus::Result<PowerSnapshot> {
    const KIND_BATTERY: u32 = 2;
    const KIND_UPS: u32 = 3;
    const STATE_DISCHARGING: u32 = 2;
    const STATE_EMPTY: u32 = 3;
    const STATE_PENDING_DISCHARGE: u32 = 6;
    const WARNING_ACTION: u32 = 6;

    let upower = Proxy::new(connection, UPOWER, UPOWER_AT, PROPERTIES).await?;
    let said: HashMap<String, OwnedVariant> = upower
        .call_with_flags("GetAll", UNASKED, &(UPOWER,))
        .await?
        .unwrap_or_default();
    let on_battery = taken::<bool>(&said, "OnBattery").unwrap_or(false);
    let lid_is_present = taken::<bool>(&said, "LidIsPresent").unwrap_or(false);
    let lid_is_closed = taken::<bool>(&said, "LidIsClosed").unwrap_or(false);

    let daemon = Proxy::new(connection, UPOWER, UPOWER_AT, UPOWER).await?;
    let device_path = daemon
        .call_with_flags::<_, _, OwnedObjectPath>("GetDisplayDevice", UNASKED, &())
        .await
        .ok()
        .flatten()
        .map_or_else(
            || DISPLAY_DEVICE.to_owned(),
            |path| path.as_str().to_owned(),
        );

    let device = Proxy::new(connection, UPOWER, device_path.as_str(), PROPERTIES).await?;
    let dev: HashMap<String, OwnedVariant> = device
        .call_with_flags("GetAll", UNASKED, &(UPOWER_DEVICE,))
        .await
        .ok()
        .flatten()
        .unwrap_or_default();

    let kind = taken::<u32>(&dev, "Type").unwrap_or(0);
    let is_battery = matches!(kind, KIND_BATTERY | KIND_UPS);
    let is_present = is_battery && taken::<bool>(&dev, "IsPresent").unwrap_or(false);
    let state = taken::<u32>(&dev, "State").unwrap_or(0);

    let is_draining = is_present
        && on_battery
        && matches!(
            state,
            STATE_DISCHARGING | STATE_EMPTY | STATE_PENDING_DISCHARGE
        );
    let percentage = taken::<f64>(&dev, "Percentage")
        .filter(|value| value.is_finite())
        .unwrap_or(0.0);
    let time_to_empty = taken::<i64>(&dev, "TimeToEmpty")
        .filter(|seconds| *seconds > 0)
        .map(|seconds| Duration::from_secs(seconds as u64));
    let is_action_level = taken::<u32>(&dev, "WarningLevel") == Some(WARNING_ACTION);

    Ok(PowerSnapshot {
        on_battery,
        lid_is_present,
        lid_is_closed,
        battery: BatteryState {
            is_present,
            is_draining,
            percentage,
            time_to_empty,
            is_action_level,
        },
    })
}

async fn inhibit_lid_on(connection: &Connection) -> zbus::Result<OwnedFd> {
    connection
        .call_method(
            Some(LOGIND),
            LOGIND_AT,
            Some(LOGIND_MANAGER),
            "Inhibit",
            &("handle-lid-switch", "VDE", "VDE handles the lid", "block"),
        )
        .await?
        .body()
        .deserialize()
}

async fn can_hibernate_on(connection: &Connection) -> bool {
    connection
        .call_method(
            Some(LOGIND),
            LOGIND_AT,
            Some(LOGIND_MANAGER),
            "CanHibernate",
            &(),
        )
        .await
        .and_then(|reply| reply.body().deserialize::<String>())
        .is_ok_and(|answer| matches!(answer.as_str(), "yes" | "challenge"))
}

async fn is_this_session_in_front(connection: &Connection) -> bool {
    let Ok(session) = env::var("XDG_SESSION_ID") else {
        return true;
    };

    is_in_front_on(connection, &session).await.unwrap_or(true)
}

async fn is_in_front_on(connection: &Connection, session: &str) -> zbus::Result<bool> {
    const SESSION: &str = "org.freedesktop.login1.Session";

    let at: OwnedObjectPath = connection
        .call_method(
            Some(LOGIND),
            LOGIND_AT,
            Some(LOGIND_MANAGER),
            "GetSession",
            &(session,),
        )
        .await?
        .body()
        .deserialize()?;
    let said: OwnedVariant = connection
        .call_method(
            Some(LOGIND),
            &at,
            Some(PROPERTIES),
            "Get",
            &(SESSION, "Active"),
        )
        .await?
        .body()
        .deserialize()?;

    bool::try_from(said)
}

async fn is_logind_inhibited_on(connection: &Connection) -> bool {
    let Ok(properties) = Proxy::new(connection, LOGIND, LOGIND_AT, PROPERTIES).await else {
        return false;
    };

    properties
        .call_with_flags::<_, _, OwnedVariant>("Get", UNASKED, &(LOGIND_MANAGER, "BlockInhibited"))
        .await
        .ok()
        .flatten()
        .and_then(|value| String::try_from(value).ok())
        .is_some_and(|inhibited| is_block_inhibited(&inhibited))
}

async fn suspend_on(connection: &Connection) -> zbus::Result<()> {
    connection
        .call_method(
            Some(LOGIND),
            LOGIND_AT,
            Some(LOGIND_MANAGER),
            "Suspend",
            &(false,),
        )
        .await?;
    Ok(())
}

async fn hibernate_on(connection: &Connection) -> zbus::Result<()> {
    connection
        .call_method(
            Some(LOGIND),
            LOGIND_AT,
            Some(LOGIND_MANAGER),
            "Hibernate",
            &(false,),
        )
        .await?;
    Ok(())
}

async fn send_battery_notice_on(
    bus: &Connection,
    replaces_id: u32,
    warning: BatteryWarning,
    percentage: u32,
    time_to_empty: Option<Duration>,
) -> zbus::Result<u32> {
    const NORMAL: u8 = 1;
    const CRITICAL: u8 = 2;
    const USUAL_TIMEOUT: i32 = -1;
    const STAYS: i32 = 0;

    let (icon, summary, urgency, timeout) = match warning {
        BatteryWarning::Low => (
            "battery-low",
            words::battery_is_low(),
            NORMAL,
            USUAL_TIMEOUT,
        ),
        BatteryWarning::VeryLow => (
            "battery-caution",
            words::battery_is_very_low(),
            CRITICAL,
            STAYS,
        ),
    };
    let body = battery_notice_body(warning, percentage, time_to_empty);
    let hints: HashMap<&str, Variant<'_>> = HashMap::from([("urgency", Variant::from(urgency))]);
    let actions: [&str; 0] = [];

    let notice = (
        "VDE",
        replaces_id,
        icon,
        summary,
        body.as_str(),
        actions.as_slice(),
        hints,
        timeout,
    );
    let id: Option<u32> = Proxy::new(bus, NOTIFICATIONS, NOTIFICATIONS_AT, NOTIFICATIONS)
        .await?
        .call_with_flags("Notify", UNASKED, &notice)
        .await?;

    Ok(id.unwrap_or(replaces_id))
}

async fn close_notice_on(bus: &Connection, id: u32) -> zbus::Result<()> {
    let _: Option<()> = Proxy::new(bus, NOTIFICATIONS, NOTIFICATIONS_AT, NOTIFICATIONS)
        .await?
        .call_with_flags("CloseNotification", UNASKED, &(id,))
        .await?;

    Ok(())
}

fn battery_notice_body(
    warning: BatteryWarning,
    percentage: u32,
    time_to_empty: Option<Duration>,
) -> String {
    const MINUTE: u64 = 60;

    let remaining = time_to_empty.and_then(|duration| {
        let minutes = duration.as_secs() / MINUTE;

        (minutes > 0).then(|| format!("{}:{:02}", minutes / MINUTE, minutes % MINUTE))
    });

    match (warning, remaining) {
        (BatteryWarning::Low, Some(left)) => words::battery_left_for(left, percentage),
        (BatteryWarning::Low, None) => words::battery_left(percentage),

        (BatteryWarning::VeryLow, Some(left)) => words::battery_left_for_plug_in(left, percentage),

        (BatteryWarning::VeryLow, None) => words::battery_left_plug_in(percentage),
    }
}

fn taken<T: TryFrom<OwnedVariant>>(said: &HashMap<String, OwnedVariant>, key: &str) -> Option<T> {
    T::try_from(said.get(key)?.try_clone().ok()?).ok()
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        io::Read,
        os::{fd::AsFd, unix::net::UnixStream},
        sync::Arc,
        thread,
        time::Duration,
    };

    use parking_lot::Mutex;
    use vde_config::{Lid, Rest, WhenEmpty};
    use zbus::{
        Guid, OwnedFd, OwnedObjectPath, OwnedVariant, block_on, connection::Builder, interface,
    };

    use super::{
        BatteryState, BatteryWarning, DISPLAY_DEVICE, LOGIND_AT, NOTIFICATIONS_AT, Policy,
        PowerAction, PowerSnapshot, UPOWER_AT, can_hibernate_on, close_notice_on,
        has_external_screen, hibernate_on, inhibit_lid_on, is_block_inhibited,
        is_logind_inhibited_on, read_upower_on, send_battery_notice_on, suspend_on,
    };

    type InhibitCall = (String, String, String, String);

    struct MockUpower {
        on_battery: bool,
        lid_is_present: bool,
        lid_is_closed: bool,
    }

    struct MockDevice {
        is_present: bool,
        kind: u32,
        state: u32,
        percentage: f64,
        time_to_empty: i64,
        warning_level: u32,
    }

    struct MockLogind {
        can_hibernate: &'static str,
        block_inhibited: &'static str,
        inhibit_calls: Arc<Mutex<Vec<InhibitCall>>>,
        lid_writer: Mutex<Option<UnixStream>>,
        suspended: Arc<Mutex<Vec<bool>>>,
        hibernated: Arc<Mutex<Vec<bool>>>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct RecordedNotice {
        replaces_id: u32,
        icon: String,
        summary: String,
        body: String,
        urgency: u8,
        timeout: i32,
    }

    struct MockNotifications {
        next_id: Mutex<u32>,
        sent: Arc<Mutex<Vec<RecordedNotice>>>,
        closed: Arc<Mutex<Vec<u32>>>,
    }

    #[interface(name = "org.freedesktop.UPower")]
    impl MockUpower {
        #[zbus(property)]
        fn on_battery(&self) -> bool {
            self.on_battery
        }

        #[zbus(property)]
        fn lid_is_present(&self) -> bool {
            self.lid_is_present
        }

        #[zbus(property)]
        fn lid_is_closed(&self) -> bool {
            self.lid_is_closed
        }

        fn get_display_device(&self) -> OwnedObjectPath {
            OwnedObjectPath::try_from(DISPLAY_DEVICE).unwrap()
        }
    }

    #[interface(name = "org.freedesktop.UPower.Device")]
    impl MockDevice {
        #[zbus(property)]
        fn is_present(&self) -> bool {
            self.is_present
        }

        #[zbus(property, name = "Type")]
        fn kind(&self) -> u32 {
            self.kind
        }

        #[zbus(property)]
        fn state(&self) -> u32 {
            self.state
        }

        #[zbus(property)]
        fn percentage(&self) -> f64 {
            self.percentage
        }

        #[zbus(property)]
        fn time_to_empty(&self) -> i64 {
            self.time_to_empty
        }

        #[zbus(property)]
        fn warning_level(&self) -> u32 {
            self.warning_level
        }
    }

    #[interface(name = "org.freedesktop.login1.Manager")]
    impl MockLogind {
        fn inhibit(
            &self,
            what: String,
            who: String,
            why: String,
            mode: String,
        ) -> zbus::fdo::Result<OwnedFd> {
            self.inhibit_calls.lock().push((what, who, why, mode));

            let writer = self
                .lid_writer
                .lock()
                .take()
                .ok_or_else(|| zbus::fdo::Error::Failed("already taken".to_owned()))?;

            Ok(OwnedFd::from(std::os::fd::OwnedFd::from(writer)))
        }

        fn can_hibernate(&self) -> String {
            self.can_hibernate.to_owned()
        }

        fn suspend(&self, interactive: bool) {
            self.suspended.lock().push(interactive);
        }

        fn hibernate(&self, interactive: bool) {
            self.hibernated.lock().push(interactive);
        }

        #[zbus(property)]
        fn block_inhibited(&self) -> String {
            self.block_inhibited.to_owned()
        }
    }

    #[interface(name = "org.freedesktop.Notifications")]
    impl MockNotifications {
        #[allow(clippy::too_many_arguments)]
        fn notify(
            &self,
            _app_name: String,
            replaces_id: u32,
            app_icon: String,
            summary: String,
            body: String,
            _actions: Vec<String>,
            hints: HashMap<String, OwnedVariant>,
            expire_timeout: i32,
        ) -> u32 {
            let mut next = self.next_id.lock();

            let id = if replaces_id != 0 {
                replaces_id
            } else {
                *next += 1;
                *next
            };
            let urgency = hints
                .get("urgency")
                .and_then(|value| value.try_clone().ok())
                .and_then(|value| u8::try_from(value).ok())
                .unwrap_or(1);

            self.sent.lock().push(RecordedNotice {
                replaces_id,
                icon: app_icon,
                summary,
                body,
                urgency,
                timeout: expire_timeout,
            });
            id
        }

        fn close_notification(&self, id: u32) {
            self.closed.lock().push(id);
        }
    }

    fn draining(percentage: f64) -> PowerSnapshot {
        PowerSnapshot {
            on_battery: true,
            lid_is_present: true,
            lid_is_closed: false,
            battery: BatteryState {
                is_present: true,
                is_draining: true,
                percentage,
                time_to_empty: Some(Duration::from_mins(20)),
                is_action_level: false,
            },
        }
    }

    fn charging(percentage: f64) -> PowerSnapshot {
        PowerSnapshot {
            on_battery: false,
            lid_is_present: true,
            lid_is_closed: false,
            battery: BatteryState {
                is_present: true,
                is_draining: false,
                percentage,
                time_to_empty: None,
                is_action_level: false,
            },
        }
    }

    #[test]
    fn battery_warns_once_at_low_and_very_low_until_charged_again() {
        let mut policy = Policy::default();
        let rest = Rest::default();

        assert!(
            policy
                .battery_changed(&draining(20.0), &rest, true)
                .is_empty()
        );

        let low = policy.battery_changed(&draining(15.0), &rest, true);

        assert_eq!(
            low,
            [PowerAction::Notify {
                warning: BatteryWarning::Low,
                percentage: 15,
                time_to_empty: Some(Duration::from_mins(20)),
            }]
        );
        assert!(
            policy
                .battery_changed(&draining(16.0), &rest, true)
                .is_empty()
        );
        assert!(
            policy
                .battery_changed(&draining(14.0), &rest, true)
                .is_empty()
        );

        let very_low = policy.battery_changed(&draining(5.0), &rest, true);

        assert_eq!(
            very_low,
            [PowerAction::Notify {
                warning: BatteryWarning::VeryLow,
                percentage: 5,
                time_to_empty: Some(Duration::from_mins(20)),
            }]
        );
        assert!(
            policy
                .battery_changed(&draining(4.0), &rest, true)
                .is_empty()
        );
        assert!(
            policy
                .battery_changed(&draining(6.0), &rest, true)
                .is_empty()
        );

        assert_eq!(
            policy.battery_changed(&charging(10.0), &rest, true),
            [PowerAction::ClearNotice]
        );
        assert!(
            policy
                .battery_changed(&charging(50.0), &rest, true)
                .is_empty()
        );

        let low_again = policy.battery_changed(&draining(15.0), &rest, true);

        assert_eq!(
            low_again,
            [PowerAction::Notify {
                warning: BatteryWarning::Low,
                percentage: 15,
                time_to_empty: Some(Duration::from_mins(20)),
            }]
        );
    }

    #[test]
    fn battery_nearly_empty_sleeps_hibernates_or_does_nothing_as_configured() {
        let mut for_sleep = Policy::default();
        let sleep_rest = Rest {
            when_empty: WhenEmpty::Sleep,
            ..Rest::default()
        };

        assert_eq!(
            for_sleep.battery_changed(&draining(2.0), &sleep_rest, true),
            [PowerAction::Sleep]
        );
        assert!(
            for_sleep
                .battery_changed(&draining(1.0), &sleep_rest, true)
                .is_empty()
        );

        let mut for_hibernate = Policy::default();
        let hibernate_rest = Rest {
            when_empty: WhenEmpty::Hibernate,
            ..Rest::default()
        };

        assert_eq!(
            for_hibernate.battery_changed(&draining(2.0), &hibernate_rest, true),
            [PowerAction::Hibernate]
        );

        let mut fallback = Policy::default();

        assert_eq!(
            fallback.battery_changed(&draining(2.0), &hibernate_rest, false),
            [PowerAction::Sleep]
        );

        let mut for_nothing = Policy::default();
        let nothing_rest = Rest {
            when_empty: WhenEmpty::Nothing,
            ..Rest::default()
        };

        assert_eq!(
            for_nothing.battery_changed(&draining(2.0), &nothing_rest, true),
            [PowerAction::Notify {
                warning: BatteryWarning::VeryLow,
                percentage: 2,
                time_to_empty: Some(Duration::from_mins(20)),
            }]
        );
    }

    #[test]
    fn closing_the_lid_follows_the_setting_and_heeds_other_screens() {
        let mut policy = Policy::default();
        let sleep = Rest {
            lid: Lid::Sleep,
            ignores_lid_with_screen: true,
            ..Rest::default()
        };

        assert_eq!(policy.lid_changed(true, true, &sleep, false), None);
        assert_eq!(policy.lid_changed(true, false, &sleep, false), None);
        assert_eq!(policy.lid_changed(true, true, &sleep, true), None);
        assert_eq!(policy.lid_changed(true, false, &sleep, true), None);
        assert_eq!(
            policy.lid_changed(true, true, &sleep, false),
            Some(PowerAction::Sleep)
        );

        let lock = Rest {
            lid: Lid::Lock,
            ignores_lid_with_screen: false,
            ..Rest::default()
        };

        assert_eq!(policy.lid_changed(true, false, &lock, true), None);
        assert_eq!(
            policy.lid_changed(true, true, &lock, true),
            Some(PowerAction::Lock)
        );

        let darken = Rest {
            lid: Lid::ScreensOff,
            ..Rest::default()
        };

        assert_eq!(policy.lid_changed(true, false, &darken, false), None);
        assert_eq!(
            policy.lid_changed(true, true, &darken, false),
            Some(PowerAction::TurnScreensOff)
        );
        assert_eq!(
            policy.lid_changed(true, false, &darken, false),
            Some(PowerAction::WakeScreens)
        );

        let nothing = Rest {
            lid: Lid::Nothing,
            ..Rest::default()
        };

        assert_eq!(policy.lid_changed(true, true, &nothing, false), None);
    }

    #[test]
    fn external_screens_and_idle_sleep_decisions_are_accurate() {
        assert!(!has_external_screen(&[]));
        assert!(!has_external_screen(&["eDP-1"]));
        assert!(!has_external_screen(&["LVDS-1"]));
        assert!(!has_external_screen(&["DSI-1"]));
        assert!(has_external_screen(&["eDP-1", "HDMI-A-1"]));
        assert!(has_external_screen(&["HDMI-A-1"]));
        assert!(has_external_screen(&["DP-1", "DP-2"]));

        let rest = Rest {
            sleeps_on_battery: 15,
            sleeps_on_power: 0,
            ..Rest::default()
        };

        assert_eq!(
            Policy::idle_sleep_action(&rest, true, false),
            Some(PowerAction::Sleep)
        );
        assert_eq!(Policy::idle_sleep_action(&rest, true, true), None);
        assert_eq!(Policy::idle_sleep_action(&rest, false, false), None);

        assert!(!is_block_inhibited(""));
        assert!(!is_block_inhibited("handle-lid-switch"));
        assert!(is_block_inhibited("handle-lid-switch:idle"));
        assert!(is_block_inhibited("sleep"));
    }

    #[test]
    fn upower_state_is_read_over_dbus() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let server = thread::spawn(move || {
            let served = Builder::unix_stream(theirs)
                .server(Guid::generate())
                .p2p()
                .serve_at(
                    UPOWER_AT,
                    MockUpower {
                        on_battery: true,
                        lid_is_present: true,
                        lid_is_closed: true,
                    },
                )
                .serve_at(
                    DISPLAY_DEVICE,
                    MockDevice {
                        is_present: true,
                        kind: 2,
                        state: 2,
                        percentage: 14.5,
                        time_to_empty: 1800,
                        warning_level: 3,
                    },
                );

            block_on(served.build()).unwrap()
        });
        let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();
        let _server = server.join().unwrap();

        let snapshot = block_on(read_upower_on(&client)).unwrap();

        assert_eq!(
            snapshot,
            PowerSnapshot {
                on_battery: true,
                lid_is_present: true,
                lid_is_closed: true,
                battery: BatteryState {
                    is_present: true,
                    is_draining: true,
                    percentage: 14.5,
                    time_to_empty: Some(Duration::from_mins(30)),
                    is_action_level: false,
                },
            }
        );
    }

    #[test]
    fn logind_inhibitor_is_taken_and_released_on_drop_and_sleep_calls_are_non_interactive() {
        let (mut reader, writer) = UnixStream::pair().unwrap();
        let inhibit_calls = Arc::new(Mutex::new(Vec::new()));
        let suspended = Arc::new(Mutex::new(Vec::new()));
        let hibernated = Arc::new(Mutex::new(Vec::new()));

        let mock = MockLogind {
            can_hibernate: "yes",
            block_inhibited: "handle-lid-switch:idle",
            inhibit_calls: Arc::clone(&inhibit_calls),
            lid_writer: Mutex::new(Some(writer)),
            suspended: Arc::clone(&suspended),
            hibernated: Arc::clone(&hibernated),
        };
        let (ours, theirs) = UnixStream::pair().unwrap();

        let server = thread::spawn(move || {
            let served = Builder::unix_stream(theirs)
                .server(Guid::generate())
                .p2p()
                .serve_at(LOGIND_AT, mock);

            block_on(served.build()).unwrap()
        });
        let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();
        let _server = server.join().unwrap();

        assert!(block_on(can_hibernate_on(&client)));
        assert!(block_on(is_logind_inhibited_on(&client)));

        let held = block_on(inhibit_lid_on(&client)).unwrap();

        assert!(held.as_fd().try_clone_to_owned().is_ok());
        assert_eq!(
            *inhibit_calls.lock(),
            [(
                "handle-lid-switch".to_owned(),
                "VDE".to_owned(),
                "VDE handles the lid".to_owned(),
                "block".to_owned(),
            )]
        );

        drop(held);

        let mut bytes = Vec::new();

        assert_eq!(reader.read_to_end(&mut bytes).unwrap(), 0);

        block_on(suspend_on(&client)).unwrap();
        block_on(hibernate_on(&client)).unwrap();

        assert_eq!(*suspended.lock(), [false]);
        assert_eq!(*hibernated.lock(), [false]);
    }

    #[test]
    fn battery_notices_are_sent_with_expected_urgency_and_closed_when_cleared() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let closed = Arc::new(Mutex::new(Vec::new()));

        let mock = MockNotifications {
            next_id: Mutex::new(0),
            sent: Arc::clone(&sent),
            closed: Arc::clone(&closed),
        };
        let (ours, theirs) = UnixStream::pair().unwrap();

        let server = thread::spawn(move || {
            let served = Builder::unix_stream(theirs)
                .server(Guid::generate())
                .p2p()
                .serve_at(NOTIFICATIONS_AT, mock);

            block_on(served.build()).unwrap()
        });
        let client = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();
        let _server = server.join().unwrap();

        let id = block_on(send_battery_notice_on(
            &client,
            0,
            BatteryWarning::Low,
            15,
            Some(Duration::from_mins(25)),
        ))
        .unwrap();

        assert_eq!(id, 1);

        let same = block_on(send_battery_notice_on(
            &client,
            id,
            BatteryWarning::VeryLow,
            5,
            None,
        ))
        .unwrap();

        assert_eq!(same, id);

        block_on(close_notice_on(&client, id)).unwrap();

        let sent = sent.lock();

        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0].replaces_id, 0);
        assert_eq!(sent[0].summary, "Battery low");
        assert_eq!(sent[0].urgency, 1);
        assert_eq!(sent[0].timeout, -1);
        assert_eq!(sent[1].replaces_id, 1);
        assert_eq!(sent[1].summary, "Battery very low");
        assert_eq!(sent[1].urgency, 2);
        assert_eq!(sent[1].timeout, 0);
        assert_eq!(*closed.lock(), [1]);
    }
}
