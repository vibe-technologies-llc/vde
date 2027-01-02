use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use evdev::{AbsoluteAxisCode, EventSummary, InputEvent, KeyCode, SynchronizationCode};
use parking_lot::Mutex;
use vde_config::{Gamepad, GamepadButton};

use crate::{
    apply::FactoryAbsCache,
    battery::Battery,
    device::{LinuxPadDevice, MotorCapabilities, PadDevice, RawAbsInfo, RawSnapshot},
    discovery::GamepadInfo,
    error::Result,
    kind::{DriverConvention, button_from_keycode},
    math::{AxisBounds, StickPoint, TriggerBounds, evaluate_stick, evaluate_trigger},
    motors::{MotorGuard, MotorTest, WorkerGate, run_motor_test},
};

pub const DEFAULT_COALESCE: Duration = Duration::from_millis(16);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StickState {
    pub raw: StickPoint,
    pub calibrated: StickPoint,
    pub raw_x: i32,
    pub raw_y: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TriggerState {
    pub raw: f32,
    pub calibrated: f32,
    pub raw_value: i32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PadState {
    pub raw_buttons: BTreeSet<GamepadButton>,
    pub buttons: BTreeSet<GamepadButton>,
    pub left_stick: StickState,
    pub right_stick: StickState,
    pub left_trigger: TriggerState,
    pub right_trigger: TriggerState,
    pub hat: (i8, i8),
    pub battery: Option<Battery>,
    pub disconnected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveOptions {
    pub coalesce: Duration,
    pub factory_abs: BTreeMap<u16, RawAbsInfo>,
}

impl Default for LiveOptions {
    fn default() -> Self {
        Self {
            coalesce: DEFAULT_COALESCE,
            factory_abs: BTreeMap::new(),
        }
    }
}

struct Shared {
    settings: Gamepad,
    state: PadState,
    convention: DriverConvention,
    battery: Option<Battery>,
    settings_dirty: bool,
}

pub struct LivePad {
    device: Arc<Mutex<Box<dyn PadDevice>>>,
    waker: Arc<dyn Fn() + Send + Sync>,
    gate: Arc<WorkerGate>,
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    capabilities: MotorCapabilities,
}

impl LivePad {
    pub fn open(
        info: &GamepadInfo,
        settings: Gamepad,
        mut options: LiveOptions,
        on_change: impl FnMut(PadState) + Send + 'static,
    ) -> Result<Self> {
        if options.factory_abs.is_empty() {
            options.factory_abs =
                FactoryAbsCache::load_default().originals_for(&info.connection_key);
        }

        let device = LinuxPadDevice::open(&info.node)?;

        Self::from_device(
            Box::new(device),
            info.convention,
            info.battery,
            settings,
            options,
            on_change,
        )
    }

    pub fn from_device(
        mut device: Box<dyn PadDevice>,
        convention: DriverConvention,
        battery: Option<Battery>,
        settings: Gamepad,
        options: LiveOptions,
        mut on_change: impl FnMut(PadState) + Send + 'static,
    ) -> Result<Self> {
        let capabilities = device.motor_capabilities();
        let waker = device.waker();
        let initial_snapshot = device.snapshot()?;
        let mut tracker = RawTracker::from_snapshot(initial_snapshot, options.factory_abs);

        let initial_state = tracker.compute_state(convention, &settings, battery, false);

        let device = Arc::new(Mutex::new(device));
        let gate = Arc::new(WorkerGate::new());
        let shared = Arc::new(Mutex::new(Shared {
            settings,
            state: initial_state.clone(),
            convention,
            battery,
            settings_dirty: false,
        }));
        let stop = Arc::new(AtomicBool::new(false));

        let worker_device = Arc::clone(&device);
        let worker_gate = Arc::clone(&gate);
        let worker_shared = Arc::clone(&shared);
        let worker_stop = Arc::clone(&stop);

        let worker = thread::spawn(move || {
            let mut last_notified = initial_state;
            let mut last_sent: Option<Instant> = None;
            let mut pending: Option<PadState> = None;

            while !worker_stop.load(Ordering::Acquire) {
                worker_gate.wait_while_paused();

                if worker_stop.load(Ordering::Acquire) {
                    break;
                }

                let wait = match (pending.is_some(), last_sent) {
                    (true, Some(sent)) => {
                        let elapsed = sent.elapsed();

                        if elapsed >= options.coalesce {
                            Some(Duration::ZERO)
                        } else {
                            Some(options.coalesce - elapsed)
                        }
                    }

                    (true, None) => Some(Duration::ZERO),
                    (false, _) => None,
                };

                let events = if wait == Some(Duration::ZERO) && pending.is_some() {
                    Ok(Vec::new())
                } else {
                    let mut dev = worker_device.lock();

                    dev.wait_events(wait)
                };

                if worker_stop.load(Ordering::Acquire) {
                    break;
                }

                let mut disconnected = false;
                let mut resync_needed = false;

                match events {
                    Ok(batch) => {
                        for event in batch {
                            if matches!(
                                event.destructure(),
                                EventSummary::Synchronization(
                                    _,
                                    SynchronizationCode::SYN_DROPPED,
                                    _
                                )
                            ) {
                                resync_needed = true;
                            } else {
                                tracker.apply_event(event);
                            }
                        }
                    }

                    Err(_) => {
                        disconnected = true;
                    }
                }

                if resync_needed && !disconnected {
                    worker_gate.wait_while_paused();

                    let resynced = worker_device.lock().snapshot();

                    match resynced {
                        Ok(snapshot) => tracker.replace_snapshot(snapshot),
                        Err(_) => disconnected = true,
                    }
                }

                let next_state = {
                    let mut guard = worker_shared.lock();

                    let state = tracker.compute_state(
                        guard.convention,
                        &guard.settings,
                        guard.battery,
                        disconnected,
                    );

                    guard.settings_dirty = false;
                    guard.state = state.clone();
                    state
                };

                if next_state != last_notified {
                    pending = Some(next_state);
                }

                if let Some(candidate) = pending.as_ref() {
                    let due = disconnected
                        || last_sent.is_none_or(|sent| sent.elapsed() >= options.coalesce);

                    if due {
                        let state = candidate.clone();

                        pending = None;
                        last_notified = state.clone();
                        last_sent = Some(Instant::now());
                        on_change(state);
                    }
                }

                if disconnected {
                    break;
                }
            }
        });

        Ok(Self {
            device,
            waker,
            gate,
            shared,
            stop,
            worker: Some(worker),
            capabilities,
        })
    }

    pub fn state(&self) -> PadState {
        self.shared.lock().state.clone()
    }

    pub const fn motor_capabilities(&self) -> MotorCapabilities {
        self.capabilities
    }

    pub fn update_settings(&self, settings: Gamepad) {
        {
            let mut guard = self.shared.lock();

            guard.settings = settings;
            guard.settings_dirty = true;
        }

        (self.waker)();
    }

    pub fn update_battery(&self, battery: Option<Battery>) {
        {
            let mut guard = self.shared.lock();

            guard.battery = battery;
            guard.settings_dirty = true;
        }

        (self.waker)();
    }

    pub fn test_motors(&self, test: MotorTest) -> Result<MotorGuard> {
        run_motor_test(
            &self.device,
            Arc::clone(&self.waker),
            Arc::clone(&self.gate),
            test,
        )
    }
}

impl Drop for LivePad {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        (self.waker)();

        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }

        let _ = self.device.lock().stop_motors();
    }
}

struct RawTracker {
    keys: BTreeSet<u16>,
    factory_abs: BTreeMap<u16, RawAbsInfo>,
    values: BTreeMap<u16, i32>,
}

impl RawTracker {
    fn from_snapshot(snapshot: RawSnapshot, factory_override: BTreeMap<u16, RawAbsInfo>) -> Self {
        let mut factory_abs = snapshot.abs.clone();

        for (axis, info) in factory_override {
            factory_abs.insert(axis, info);
        }

        let values = snapshot
            .abs
            .into_iter()
            .map(|(axis, info)| (axis, info.value))
            .collect();

        Self {
            keys: snapshot.keys,
            factory_abs,
            values,
        }
    }

    fn replace_snapshot(&mut self, snapshot: RawSnapshot) {
        self.keys = snapshot.keys;
        self.values.clear();

        for (axis, info) in snapshot.abs {
            self.values.insert(axis, info.value);
            self.factory_abs.entry(axis).or_insert(info);
        }
    }

    fn apply_event(&mut self, event: InputEvent) {
        match event.destructure() {
            EventSummary::Key(_, code, value) => {
                if value != 0 {
                    self.keys.insert(code.0);
                } else {
                    self.keys.remove(&code.0);
                }
            }

            EventSummary::AbsoluteAxis(_, axis, value) => {
                self.values.insert(axis.0, value);
                self.factory_abs.entry(axis.0).or_insert(RawAbsInfo {
                    value,
                    min: -32768,
                    max: 32767,
                    ..RawAbsInfo::default()
                });
            }

            _ => {}
        }
    }

    fn compute_state(
        &self,
        convention: DriverConvention,
        settings: &Gamepad,
        battery: Option<Battery>,
        disconnected: bool,
    ) -> PadState {
        let clean = settings.sanitized();
        let mut raw_buttons = BTreeSet::new();

        for &code in &self.keys {
            if let Some(button) = button_from_keycode(KeyCode(code), convention) {
                raw_buttons.insert(button);
            }
        }

        let hat_x = self
            .values
            .get(&AbsoluteAxisCode::ABS_HAT0X.0)
            .map_or(0, |&value| value.clamp(-1, 1) as i8);
        let hat_y = self
            .values
            .get(&AbsoluteAxisCode::ABS_HAT0Y.0)
            .map_or(0, |&value| value.clamp(-1, 1) as i8);

        if hat_x < 0 {
            raw_buttons.insert(GamepadButton::DpadLeft);
        } else if hat_x > 0 {
            raw_buttons.insert(GamepadButton::DpadRight);
        }

        if hat_y < 0 {
            raw_buttons.insert(GamepadButton::DpadUp);
        } else if hat_y > 0 {
            raw_buttons.insert(GamepadButton::DpadDown);
        }

        let buttons = raw_buttons
            .iter()
            .map(|button| clean.buttons.get(button).copied().unwrap_or(*button))
            .collect();

        let (lx_axis, ly_axis, rx_axis, ry_axis) = if clean.swap_sticks {
            (
                AbsoluteAxisCode::ABS_RX,
                AbsoluteAxisCode::ABS_RY,
                AbsoluteAxisCode::ABS_X,
                AbsoluteAxisCode::ABS_Y,
            )
        } else {
            (
                AbsoluteAxisCode::ABS_X,
                AbsoluteAxisCode::ABS_Y,
                AbsoluteAxisCode::ABS_RX,
                AbsoluteAxisCode::ABS_RY,
            )
        };

        let left_stick = self.stick_state(lx_axis, ly_axis, &clean.left_stick);
        let right_stick = self.stick_state(rx_axis, ry_axis, &clean.right_stick);

        let (lt_axis, lt_btn, rt_axis, rt_btn) = if clean.swap_triggers {
            (
                AbsoluteAxisCode::ABS_RZ,
                GamepadButton::RightTrigger,
                AbsoluteAxisCode::ABS_Z,
                GamepadButton::LeftTrigger,
            )
        } else {
            (
                AbsoluteAxisCode::ABS_Z,
                GamepadButton::LeftTrigger,
                AbsoluteAxisCode::ABS_RZ,
                GamepadButton::RightTrigger,
            )
        };

        let left_trigger =
            self.trigger_state(lt_axis, raw_buttons.contains(&lt_btn), &clean.left_trigger);
        let right_trigger =
            self.trigger_state(rt_axis, raw_buttons.contains(&rt_btn), &clean.right_trigger);

        PadState {
            raw_buttons,
            buttons,
            left_stick,
            right_stick,
            left_trigger,
            right_trigger,
            hat: (hat_x, hat_y),
            battery,
            disconnected,
        }
    }

    fn stick_state(
        &self,
        axis_x: AbsoluteAxisCode,
        axis_y: AbsoluteAxisCode,
        settings: &vde_config::StickSettings,
    ) -> StickState {
        let bounds_x = self.factory_abs.get(&axis_x.0).copied().unwrap_or_default();
        let bounds_y = self.factory_abs.get(&axis_y.0).copied().unwrap_or_default();
        let raw_x = self.values.get(&axis_x.0).copied().unwrap_or(0);
        let raw_y = self.values.get(&axis_y.0).copied().unwrap_or(0);

        let (raw, calibrated) = evaluate_stick(
            raw_x,
            raw_y,
            AxisBounds::new(bounds_x.min, bounds_x.max),
            AxisBounds::new(bounds_y.min, bounds_y.max),
            settings,
        );

        StickState {
            raw,
            calibrated,
            raw_x,
            raw_y,
        }
    }

    fn trigger_state(
        &self,
        axis: AbsoluteAxisCode,
        digital_pressed: bool,
        settings: &vde_config::TriggerSettings,
    ) -> TriggerState {
        if let Some(bounds) = self.factory_abs.get(&axis.0).copied() {
            let raw_value = self.values.get(&axis.0).copied().unwrap_or(0);
            let (raw, calibrated) = evaluate_trigger(
                raw_value,
                TriggerBounds::new(bounds.min, bounds.max),
                settings,
            );

            TriggerState {
                raw,
                calibrated,
                raw_value,
            }
        } else {
            let raw_value = i32::from(digital_pressed);
            let (raw, calibrated) = evaluate_trigger(raw_value, TriggerBounds::new(0, 1), settings);

            TriggerState {
                raw,
                calibrated,
                raw_value,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::{BTreeMap, BTreeSet},
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        thread,
        time::{Duration, Instant},
    };

    use evdev::{AbsoluteAxisCode, EventType, InputEvent, KeyCode, SynchronizationCode};
    use parking_lot::Mutex;
    use vde_config::{Gamepad, GamepadButton, StickSettings};

    use super::{LiveOptions, LivePad, PadState};
    use crate::{
        device::{MotorCapabilities, RawAbsInfo, RawSnapshot, StandInDevice},
        kind::DriverConvention,
        math::{AxisBounds, evaluate_stick},
        motors::MotorTest,
    };

    fn standard_snapshot() -> RawSnapshot {
        RawSnapshot {
            keys: BTreeSet::from([KeyCode::BTN_SOUTH.0]),
            abs: BTreeMap::from([
                (
                    AbsoluteAxisCode::ABS_X.0,
                    RawAbsInfo {
                        value: 16384,
                        min: -32768,
                        max: 32767,
                        ..RawAbsInfo::default()
                    },
                ),
                (
                    AbsoluteAxisCode::ABS_Y.0,
                    RawAbsInfo {
                        value: 0,
                        min: -32768,
                        max: 32767,
                        ..RawAbsInfo::default()
                    },
                ),
                (
                    AbsoluteAxisCode::ABS_Z.0,
                    RawAbsInfo {
                        value: 128,
                        min: 0,
                        max: 255,
                        ..RawAbsInfo::default()
                    },
                ),
            ]),
        }
    }

    #[test]
    fn initial_state_is_whole_on_open_and_resynchronizes_on_syn_dropped() {
        let (device, control) =
            StandInDevice::pair(standard_snapshot(), MotorCapabilities::default());
        let seen = Arc::new(Mutex::new(Vec::<PadState>::new()));
        let seen_cb = Arc::clone(&seen);

        let settings = Gamepad {
            left_stick: StickSettings {
                inner_dead_zone: 0.2,
                ..StickSettings::default()
            },
            buttons: BTreeMap::from([(GamepadButton::South, GamepadButton::East)]),
            ..Gamepad::default()
        };

        let live = LivePad::from_device(
            Box::new(device),
            DriverConvention::Positional,
            None,
            settings,
            LiveOptions {
                coalesce: Duration::from_millis(5),
                ..LiveOptions::default()
            },
            move |state| seen_cb.lock().push(state),
        )
        .unwrap();

        let initial = live.state();

        assert!(initial.raw_buttons.contains(&GamepadButton::South));
        assert!(initial.buttons.contains(&GamepadButton::East));
        assert!((initial.left_stick.raw.x - 0.5).abs() < 0.01);
        assert!(initial.left_stick.calibrated.x < initial.left_stick.raw.x);
        assert!((initial.left_trigger.raw - 0.5).abs() < 0.01);

        let mut after_drop = standard_snapshot();

        after_drop.keys = BTreeSet::from([KeyCode::BTN_NORTH.0]);
        after_drop
            .abs
            .get_mut(&AbsoluteAxisCode::ABS_X.0)
            .unwrap()
            .value = -32768;
        control.set_snapshot(after_drop);
        control.push(vec![InputEvent::new(
            EventType::SYNCHRONIZATION.0,
            SynchronizationCode::SYN_DROPPED.0,
            0,
        )]);

        let deadline = Instant::now() + Duration::from_secs(1);

        while Instant::now() < deadline {
            if live.state().raw_buttons.contains(&GamepadButton::North) {
                break;
            }

            thread::sleep(Duration::from_millis(5));
        }

        let resynced = live.state();

        assert!(resynced.raw_buttons.contains(&GamepadButton::North));
        assert!(!resynced.raw_buttons.contains(&GamepadButton::South));
        assert!((resynced.left_stick.raw.x + 1.0).abs() < 0.01);
        assert!(control.log().resyncs >= 2);

        drop(live);

        assert!(!control.is_open());
        assert!(control.log().dropped);
    }

    #[test]
    fn high_rate_events_are_coalesced_and_no_wakes_happen_when_nothing_changes() {
        let (device, control) =
            StandInDevice::pair(standard_snapshot(), MotorCapabilities::default());
        let wakes = Arc::new(AtomicUsize::new(0));
        let wakes_cb = Arc::clone(&wakes);

        let live = LivePad::from_device(
            Box::new(device),
            DriverConvention::Positional,
            None,
            Gamepad::default(),
            LiveOptions {
                coalesce: Duration::from_millis(25),
                ..LiveOptions::default()
            },
            move |_| {
                wakes_cb.fetch_add(1, Ordering::Relaxed);
            },
        )
        .unwrap();

        for _ in 0..20 {
            control.push(vec![
                InputEvent::new(EventType::ABSOLUTE.0, AbsoluteAxisCode::ABS_X.0, 16384),
                InputEvent::new(
                    EventType::SYNCHRONIZATION.0,
                    SynchronizationCode::SYN_REPORT.0,
                    0,
                ),
            ]);
        }

        thread::sleep(Duration::from_millis(60));

        assert_eq!(wakes.load(Ordering::Relaxed), 0);

        for step in 0..500 {
            control.push(vec![
                InputEvent::new(EventType::ABSOLUTE.0, AbsoluteAxisCode::ABS_X.0, step * 50),
                InputEvent::new(
                    EventType::SYNCHRONIZATION.0,
                    SynchronizationCode::SYN_REPORT.0,
                    0,
                ),
            ]);
        }

        thread::sleep(Duration::from_millis(60));

        let count = wakes.load(Ordering::Relaxed);

        assert!(
            (1..=4).contains(&count),
            "expected coalesced wakes, got {count}"
        );
        assert_eq!(live.state().left_stick.raw_x, 499 * 50);

        drop(live);

        assert!(!control.is_open());
    }

    #[test]
    fn live_preview_uses_factory_range_even_when_kernel_absinfo_is_already_trimmed() {
        let factory = RawAbsInfo {
            value: 0,
            min: -32768,
            max: 32767,
            fuzz: 16,
            flat: 128,
            resolution: 0,
        };
        let trimmed_snapshot = RawSnapshot {
            keys: BTreeSet::new(),
            abs: BTreeMap::from([
                (
                    AbsoluteAxisCode::ABS_X.0,
                    RawAbsInfo {
                        value: 16384,
                        min: -26214,
                        max: 26214,
                        fuzz: 16,
                        flat: 5243,
                        resolution: 0,
                    },
                ),
                (
                    AbsoluteAxisCode::ABS_Y.0,
                    RawAbsInfo {
                        value: 0,
                        min: -26214,
                        max: 26214,
                        fuzz: 16,
                        flat: 5243,
                        resolution: 0,
                    },
                ),
            ]),
        };
        let (device, control) =
            StandInDevice::pair(trimmed_snapshot.clone(), MotorCapabilities::default());
        let stick_settings = StickSettings {
            inner_dead_zone: 0.2,
            outer_dead_zone: 0.2,
            ..StickSettings::default()
        };
        let settings = Gamepad {
            left_stick: stick_settings.clone(),
            ..Gamepad::default()
        };
        let options = LiveOptions {
            coalesce: Duration::from_millis(5),
            factory_abs: BTreeMap::from([
                (AbsoluteAxisCode::ABS_X.0, factory),
                (AbsoluteAxisCode::ABS_Y.0, factory),
            ]),
        };

        let live = LivePad::from_device(
            Box::new(device),
            DriverConvention::Positional,
            None,
            settings,
            options,
            |_| {},
        )
        .unwrap();

        let (expected_raw, expected_cal) = evaluate_stick(
            16384,
            0,
            AxisBounds::new(-32768, 32767),
            AxisBounds::new(-32768, 32767),
            &stick_settings,
        );
        let state = live.state();

        assert!((state.left_stick.raw.x - expected_raw.x).abs() < 1e-5);
        assert!((state.left_stick.calibrated.x - expected_cal.x).abs() < 1e-5);

        let mut retrimmed = trimmed_snapshot;

        retrimmed
            .abs
            .get_mut(&AbsoluteAxisCode::ABS_X.0)
            .unwrap()
            .min = -20000;
        retrimmed
            .abs
            .get_mut(&AbsoluteAxisCode::ABS_X.0)
            .unwrap()
            .max = 20000;
        retrimmed
            .abs
            .get_mut(&AbsoluteAxisCode::ABS_X.0)
            .unwrap()
            .value = 26214;
        control.set_snapshot(retrimmed);
        control.push(vec![InputEvent::new(
            EventType::SYNCHRONIZATION.0,
            SynchronizationCode::SYN_DROPPED.0,
            0,
        )]);

        let deadline = Instant::now() + Duration::from_secs(1);

        while Instant::now() < deadline && live.state().left_stick.raw_x != 26214 {
            thread::sleep(Duration::from_millis(5));
        }

        let after_resync = live.state();

        assert!((after_resync.left_stick.raw.x - (26214.0 / 32767.0)).abs() < 1e-4);
        assert!((after_resync.left_stick.calibrated.x - 1.0).abs() < 1e-5);
    }

    #[test]
    fn an_idle_pad_waits_without_polling_and_wakes_immediately_for_motors_and_drop() {
        let (device, control) = StandInDevice::pair(
            standard_snapshot(),
            MotorCapabilities {
                strong_weak: true,
                triggers: false,
            },
        );
        let wakes = Arc::new(AtomicUsize::new(0));
        let wakes_cb = Arc::clone(&wakes);

        let live = LivePad::from_device(
            Box::new(device),
            DriverConvention::Positional,
            None,
            Gamepad::default(),
            LiveOptions::default(),
            move |_| {
                wakes_cb.fetch_add(1, Ordering::Relaxed);
            },
        )
        .unwrap();

        thread::sleep(Duration::from_millis(150));

        assert_eq!(control.log().wait_calls, 1);
        assert_eq!(wakes.load(Ordering::Relaxed), 0);

        let guard = live
            .test_motors(MotorTest::rumble(0.5, 0.25, Duration::from_millis(200)))
            .unwrap();

        assert_eq!(control.log().motor_starts.len(), 1);

        drop(guard);

        assert_eq!(control.log().motor_stops, 1);

        drop(live);

        assert!(!control.is_open());
    }
}
