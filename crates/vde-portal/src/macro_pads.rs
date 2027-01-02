use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::Duration,
};

use parking_lot::Mutex;
use vde_config::{Gamepad, GamepadButton, Macro, MacroTrigger};
use vde_pads::{GamepadInfo, LiveOptions, LivePad, PadState, keycode_for_button};
use vde_wayland::MacroPads;

const ABS_HAT0X: u16 = 0x10;
const ABS_HAT0Y: u16 = 0x11;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PadSignal {
    Button {
        pad: u32,
        button: GamepadButton,
        is_pressed: bool,
    },
    PadGone {
        pad: u32,
    },
}

pub trait PadSink: Send + Sync {
    fn ensure_connected(&self);
    fn disconnect(&self);
    fn send(&self, signal: PadSignal);
}

pub struct WaylandPadSink {
    connection: Mutex<Option<MacroPads>>,
}

impl WaylandPadSink {
    pub const fn new() -> Self {
        Self {
            connection: Mutex::new(None),
        }
    }
}

impl PadSink for WaylandPadSink {
    fn ensure_connected(&self) {
        let mut guard = self.connection.lock();

        if guard.is_some() {
            return;
        }

        match MacroPads::connect() {
            Ok(Some(pads)) => *guard = Some(pads),
            Ok(None) => {}

            Err(error) => {
                eprintln!("vde-portal: gamepad macros cannot reach the compositor: {error}");
            }
        }
    }

    fn disconnect(&self) {
        *self.connection.lock() = None;
    }

    fn send(&self, signal: PadSignal) {
        let mut guard = self.connection.lock();

        if guard.is_none()
            && let Ok(Some(pads)) = MacroPads::connect()
        {
            *guard = Some(pads);
        }

        let Some(pads) = guard.as_ref() else {
            return;
        };

        match signal {
            PadSignal::Button {
                pad,
                button,
                is_pressed,
            } => pads.button(pad, button.key(), is_pressed),
            PadSignal::PadGone { pad } => pads.pad_gone(pad),
        }
    }
}

pub type OpenLivePad = Arc<
    dyn Fn(&GamepadInfo, Gamepad, Box<dyn FnMut(PadState) + Send>) -> vde_pads::Result<LivePad>
        + Send
        + Sync,
>;

struct OpenPad {
    pad_id: u32,
    live: LivePad,
    wanted: Arc<Mutex<BTreeSet<GamepadButton>>>,
    held: Arc<Mutex<BTreeSet<GamepadButton>>>,
    settings: Gamepad,
}

pub struct MacroPadListener {
    wanted: BTreeSet<GamepadButton>,
    open: BTreeMap<String, OpenPad>,
    next_pad_id: u32,
    sink: Arc<dyn PadSink>,
    open_pad: OpenLivePad,
}

impl MacroPadListener {
    pub fn new() -> Self {
        let open_pad: OpenLivePad = Arc::new(|info, settings, on_change| {
            LivePad::open(
                info,
                settings,
                LiveOptions {
                    coalesce: Duration::ZERO,
                    ..LiveOptions::default()
                },
                on_change,
            )
        });

        Self::with_parts(Arc::new(WaylandPadSink::new()), open_pad)
    }

    pub fn with_parts(sink: Arc<dyn PadSink>, open_pad: OpenLivePad) -> Self {
        Self {
            wanted: BTreeSet::new(),
            open: BTreeMap::new(),
            next_pad_id: 1,
            sink,
            open_pad,
        }
    }

    pub fn sync(
        &mut self,
        pads: &[GamepadInfo],
        gamepad_settings: &BTreeMap<String, Gamepad>,
        macros: &[Macro],
    ) {
        let wanted = wanted_buttons(macros);

        self.wanted = wanted.clone();

        if wanted.is_empty() {
            self.close_all();
            self.sink.disconnect();
            return;
        }

        self.sink.ensure_connected();

        let keep: BTreeMap<&str, &GamepadInfo> = pads
            .iter()
            .filter(|info| info.access.is_openable())
            .filter(|info| {
                let settings = gamepad_settings.get(info.id.as_str());

                supports_any_wanted(info, settings, &wanted)
            })
            .map(|info| (info.connection_key.as_str(), info))
            .collect();

        let stale: Vec<String> = self
            .open
            .keys()
            .filter(|key| !keep.contains_key(key.as_str()))
            .cloned()
            .collect();

        for key in stale {
            if let Some(removed) = self.open.remove(&key) {
                drop(removed.live);
                self.sink.send(PadSignal::PadGone {
                    pad: removed.pad_id,
                });
            }
        }

        for (key, info) in keep {
            let settings = gamepad_settings
                .get(info.id.as_str())
                .cloned()
                .unwrap_or_default();

            if let Some(existing) = self.open.get_mut(key) {
                *existing.wanted.lock() = wanted.clone();

                let dropped_buttons: Vec<GamepadButton> = {
                    let mut held = existing.held.lock();

                    let dropped: Vec<GamepadButton> = held
                        .iter()
                        .copied()
                        .filter(|button| !wanted.contains(button))
                        .collect();

                    for button in &dropped {
                        held.remove(button);
                    }

                    dropped
                };

                for button in dropped_buttons {
                    self.sink.send(PadSignal::Button {
                        pad: existing.pad_id,
                        button,
                        is_pressed: false,
                    });
                }

                if existing.settings != settings {
                    existing.settings = settings.clone();
                    existing.live.update_settings(settings);
                }

                continue;
            }

            let pad_id = self.next_pad_id;

            self.next_pad_id = self.next_pad_id.wrapping_add(1).max(1);

            let shared_wanted = Arc::new(Mutex::new(wanted.clone()));
            let shared_held = Arc::new(Mutex::new(BTreeSet::<GamepadButton>::new()));
            let cb_wanted = Arc::clone(&shared_wanted);
            let cb_held = Arc::clone(&shared_held);
            let cb_sink = Arc::clone(&self.sink);

            let on_change = Box::new(move |state: PadState| {
                if state.disconnected {
                    cb_held.lock().clear();
                    cb_sink.send(PadSignal::PadGone { pad: pad_id });
                    return;
                }

                let active_wanted = cb_wanted.lock().clone();
                let next: BTreeSet<GamepadButton> = state
                    .buttons
                    .iter()
                    .copied()
                    .filter(|button| active_wanted.contains(button))
                    .collect();

                let (pressed, released) = {
                    let mut held = cb_held.lock();

                    let pressed: Vec<GamepadButton> = next.difference(&held).copied().collect();
                    let released: Vec<GamepadButton> = held.difference(&next).copied().collect();

                    *held = next;
                    (pressed, released)
                };

                for button in released {
                    cb_sink.send(PadSignal::Button {
                        pad: pad_id,
                        button,
                        is_pressed: false,
                    });
                }

                for button in pressed {
                    cb_sink.send(PadSignal::Button {
                        pad: pad_id,
                        button,
                        is_pressed: true,
                    });
                }
            });

            match (self.open_pad)(info, settings.clone(), on_change) {
                Ok(live) => {
                    self.open.insert(
                        key.to_owned(),
                        OpenPad {
                            pad_id,
                            live,
                            wanted: shared_wanted,
                            held: shared_held,
                            settings,
                        },
                    );
                }

                Err(error) => {
                    eprintln!(
                        "vde-portal: gamepad {} could not be opened for macros: {error}",
                        info.node.display()
                    );
                }
            }
        }
    }

    pub fn close_all(&mut self) {
        let open = std::mem::take(&mut self.open);

        for (_, removed) in open {
            drop(removed.live);
            self.sink.send(PadSignal::PadGone {
                pad: removed.pad_id,
            });
        }
    }

    #[cfg(test)]
    pub fn open_count(&self) -> usize {
        self.open.len()
    }
}

impl Drop for MacroPadListener {
    fn drop(&mut self) {
        self.close_all();
        self.sink.disconnect();
    }
}

pub fn wanted_buttons(macros: &[Macro]) -> BTreeSet<GamepadButton> {
    macros
        .iter()
        .filter(|entry| entry.is_on && !entry.steps.is_empty())
        .filter_map(|entry| match entry.trigger {
            Some(MacroTrigger::Gamepad(button)) => Some(button),
            _ => None,
        })
        .collect()
}

fn supports_any_wanted(
    info: &GamepadInfo,
    settings: Option<&Gamepad>,
    wanted: &BTreeSet<GamepadButton>,
) -> bool {
    let remapped_targets: BTreeSet<GamepadButton> = settings
        .map(|pad| pad.sanitized().buttons.values().copied().collect())
        .unwrap_or_default();
    let has_hat_x = info.supported_abs.has(ABS_HAT0X);
    let has_hat_y = info.supported_abs.has(ABS_HAT0Y);

    wanted.iter().any(|&button| {
        if remapped_targets.contains(&button) {
            return true;
        }

        let by_hat = match button {
            GamepadButton::DpadLeft | GamepadButton::DpadRight => has_hat_x,
            GamepadButton::DpadUp | GamepadButton::DpadDown => has_hat_y,
            _ => false,
        };

        by_hat
            || keycode_for_button(button, info.convention)
                .is_some_and(|code| info.supported_keys.has(code.0))
    })
}

#[cfg(test)]
mod tests {
    use std::{
        collections::{BTreeMap, BTreeSet},
        path::PathBuf,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        thread,
        time::{Duration, Instant},
    };

    use evdev::{AbsoluteAxisCode, EventType, InputEvent, KeyCode, SynchronizationCode};
    use parking_lot::Mutex;
    use vde_config::{GamepadButton, Macro, MacroStep, MacroTrigger};
    use vde_pads::{
        Access, Bits, Bus, DriverConvention, GamepadId, GamepadInfo, HardwareId, Kind, LiveOptions,
        LivePad, MotorCapabilities, RawSnapshot, StandInDevice, VENDOR_MICROSOFT,
    };

    use super::{MacroPadListener, OpenLivePad, PadSignal, PadSink};

    #[derive(Default)]
    struct FakeSink {
        connects: AtomicUsize,
        disconnects: AtomicUsize,
        signals: Mutex<Vec<PadSignal>>,
    }

    impl PadSink for FakeSink {
        fn ensure_connected(&self) {
            self.connects.fetch_add(1, Ordering::Relaxed);
        }

        fn disconnect(&self) {
            self.disconnects.fetch_add(1, Ordering::Relaxed);
        }

        fn send(&self, signal: PadSignal) {
            self.signals.lock().push(signal);
        }
    }

    fn sample_pad(connection_key: &str) -> GamepadInfo {
        let hw = HardwareId {
            bus: 0x0003,
            vendor: VENDOR_MICROSOFT,
            product: 0x0b12,
            version: 0x050f,
        };

        GamepadInfo {
            id: GamepadId::from_hardware(Some("aa:bb:cc:dd:ee:ff"), hw),
            connection_key: connection_key.to_owned(),
            name: "Xbox Series Controller".to_owned(),
            node: PathBuf::from("/dev/input/event10"),
            sysfs_path: PathBuf::from("/sys/class/input/event10/device"),
            hardware: hw,
            bus: Bus::Usb,
            driver: Some("xpad".to_owned()),
            kind: Kind::Xbox,
            convention: DriverConvention::XboxLabel,
            face_labels: Kind::Xbox.face_labels(),
            battery: None,
            companions: Vec::new(),
            access: Access::ReadWrite,
            supported_keys: [KeyCode::BTN_SOUTH.0, KeyCode::BTN_TR.0]
                .into_iter()
                .collect::<Bits>(),
            supported_abs: [AbsoluteAxisCode::ABS_X.0].into_iter().collect::<Bits>(),
            supported_ff: Bits::default(),
        }
    }

    fn rb_macro(is_on: bool) -> Macro {
        Macro {
            name: "Craft".to_owned(),
            is_on,
            trigger: Some(MacroTrigger::Gamepad(GamepadButton::RightBumper)),
            steps: vec![MacroStep::KeyDown("e".parse().unwrap())],
            ..Macro::default()
        }
    }

    #[test]
    fn listens_only_while_an_enabled_macro_wants_a_gamepad_and_only_for_wanted_buttons() {
        let pad = sample_pad("input10");
        let sink = Arc::new(FakeSink::default());
        let controls = Arc::new(Mutex::new(Vec::new()));
        let controls_cb = Arc::clone(&controls);
        let opens = Arc::new(AtomicUsize::new(0));
        let opens_cb = Arc::clone(&opens);

        let open_pad: OpenLivePad = Arc::new(move |info, settings, on_change| {
            opens_cb.fetch_add(1, Ordering::Relaxed);

            let (device, control) =
                StandInDevice::pair(RawSnapshot::default(), MotorCapabilities::default());

            controls_cb.lock().push(control);
            LivePad::from_device(
                Box::new(device),
                info.convention,
                None,
                settings,
                LiveOptions {
                    coalesce: Duration::ZERO,
                    ..LiveOptions::default()
                },
                on_change,
            )
        });

        let mut listener = MacroPadListener::with_parts(Arc::clone(&sink) as _, open_pad);

        listener.sync(std::slice::from_ref(&pad), &BTreeMap::new(), &[]);

        assert_eq!(opens.load(Ordering::Relaxed), 0);
        assert_eq!(listener.open_count(), 0);

        listener.sync(
            std::slice::from_ref(&pad),
            &BTreeMap::new(),
            &[rb_macro(false)],
        );

        assert_eq!(opens.load(Ordering::Relaxed), 0);

        listener.sync(
            std::slice::from_ref(&pad),
            &BTreeMap::new(),
            &[rb_macro(true)],
        );

        assert_eq!(opens.load(Ordering::Relaxed), 1);
        assert_eq!(listener.open_count(), 1);

        let control = controls.lock()[0].clone();

        control.push(vec![
            InputEvent::new(EventType::KEY.0, KeyCode::BTN_SOUTH.0, 1),
            InputEvent::new(
                EventType::SYNCHRONIZATION.0,
                SynchronizationCode::SYN_REPORT.0,
                0,
            ),
        ]);
        control.push(vec![
            InputEvent::new(EventType::KEY.0, KeyCode::BTN_TR.0, 1),
            InputEvent::new(
                EventType::SYNCHRONIZATION.0,
                SynchronizationCode::SYN_REPORT.0,
                0,
            ),
        ]);

        let deadline = Instant::now() + Duration::from_secs(1);

        while Instant::now() < deadline && sink.signals.lock().is_empty() {
            thread::sleep(Duration::from_millis(5));
        }

        control.push(vec![
            InputEvent::new(EventType::KEY.0, KeyCode::BTN_TR.0, 0),
            InputEvent::new(
                EventType::SYNCHRONIZATION.0,
                SynchronizationCode::SYN_REPORT.0,
                0,
            ),
        ]);

        let deadline = Instant::now() + Duration::from_secs(1);

        while Instant::now() < deadline && sink.signals.lock().len() < 2 {
            thread::sleep(Duration::from_millis(5));
        }

        assert_eq!(
            *sink.signals.lock(),
            [
                PadSignal::Button {
                    pad: 1,
                    button: GamepadButton::RightBumper,
                    is_pressed: true,
                },
                PadSignal::Button {
                    pad: 1,
                    button: GamepadButton::RightBumper,
                    is_pressed: false,
                },
            ]
        );

        listener.sync(
            std::slice::from_ref(&pad),
            &BTreeMap::new(),
            &[rb_macro(false)],
        );

        assert_eq!(listener.open_count(), 0);
        assert!(!control.is_open());
        assert_eq!(
            sink.signals.lock().last(),
            Some(&PadSignal::PadGone { pad: 1 })
        );
    }

    #[test]
    fn unplugging_a_gamepad_sends_pad_gone() {
        let pad = sample_pad("input22");
        let sink = Arc::new(FakeSink::default());
        let open_pad: OpenLivePad = Arc::new(|info, settings, on_change| {
            let (device, _control) =
                StandInDevice::pair(RawSnapshot::default(), MotorCapabilities::default());

            LivePad::from_device(
                Box::new(device),
                info.convention,
                None,
                settings,
                LiveOptions {
                    coalesce: Duration::ZERO,
                    ..LiveOptions::default()
                },
                on_change,
            )
        });

        let mut listener = MacroPadListener::with_parts(Arc::clone(&sink) as _, open_pad);

        listener.sync(&[pad], &BTreeMap::new(), &[rb_macro(true)]);

        assert_eq!(listener.open_count(), 1);

        listener.sync(&[], &BTreeMap::new(), &[rb_macro(true)]);

        assert_eq!(listener.open_count(), 0);
        assert_eq!(*sink.signals.lock(), [PadSignal::PadGone { pad: 1 }]);
    }

    #[test]
    fn ignores_gamepads_that_do_not_support_any_wanted_button() {
        let mut pad = sample_pad("input30");

        pad.supported_keys = BTreeSet::from([KeyCode::BTN_SOUTH.0])
            .into_iter()
            .collect::<Bits>();

        let sink = Arc::new(FakeSink::default());
        let opens = Arc::new(AtomicUsize::new(0));
        let opens_cb = Arc::clone(&opens);
        let open_pad: OpenLivePad = Arc::new(move |info, settings, on_change| {
            opens_cb.fetch_add(1, Ordering::Relaxed);

            let (device, _control) =
                StandInDevice::pair(RawSnapshot::default(), MotorCapabilities::default());

            LivePad::from_device(
                Box::new(device),
                info.convention,
                None,
                settings,
                LiveOptions::default(),
                on_change,
            )
        });

        let mut listener = MacroPadListener::with_parts(Arc::clone(&sink) as _, open_pad);

        listener.sync(&[pad], &BTreeMap::new(), &[rb_macro(true)]);

        assert_eq!(opens.load(Ordering::Relaxed), 0);
        assert_eq!(listener.open_count(), 0);
    }
}
