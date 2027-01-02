use std::{
    collections::{BTreeMap, BTreeSet},
    io::ErrorKind,
    path::PathBuf,
    sync::Arc,
    thread,
    time::Duration,
};

use evdev::{AbsoluteAxisCode, EventType, FFEffectCode, InputEvent, KeyCode, SynchronizationCode};
use parking_lot::Mutex;
use vde_config::{Page, Settings};
use vde_core::{Key, KeyEvent, Modifiers};
use vde_pads::{
    Access, Battery, BatteryStatus, Bits, Bus, DriverConvention, Error, GamepadId, GamepadInfo,
    HardwareId, Kind, LiveOptions, LivePad, MotorCapabilities, RawAbsInfo, RawSnapshot,
    StandInControl, StandInDevice, StandInHotplug, StandInHotplugControl, VENDOR_MICROSOFT,
    VENDOR_NINTENDO, VENDOR_SONY, Watcher,
};
use vde_toolkit::{Offscreen, widgets::Measure};

use super::{Asked, Door, GamepadPage};
use crate::{Message, SettingsApp, pictures::Drawing};

const LONG: Duration = Duration::from_millis(10);

pub fn standard_snapshot() -> RawSnapshot {
    let axis = RawAbsInfo {
        value: 0,
        min: -32768,
        max: 32767,
        fuzz: 16,
        flat: 0,
        resolution: 0,
    };
    let trigger = RawAbsInfo {
        value: 0,
        min: 0,
        max: 255,
        fuzz: 0,
        flat: 0,
        resolution: 0,
    };

    RawSnapshot {
        keys: BTreeSet::new(),
        abs: BTreeMap::from([
            (AbsoluteAxisCode::ABS_X.0, axis),
            (AbsoluteAxisCode::ABS_Y.0, axis),
            (AbsoluteAxisCode::ABS_RX.0, axis),
            (AbsoluteAxisCode::ABS_RY.0, axis),
            (AbsoluteAxisCode::ABS_Z.0, trigger),
            (AbsoluteAxisCode::ABS_RZ.0, trigger),
            (
                AbsoluteAxisCode::ABS_HAT0X.0,
                RawAbsInfo {
                    min: -1,
                    max: 1,
                    ..RawAbsInfo::default()
                },
            ),
            (
                AbsoluteAxisCode::ABS_HAT0Y.0,
                RawAbsInfo {
                    min: -1,
                    max: 1,
                    ..RawAbsInfo::default()
                },
            ),
        ]),
    }
}

pub fn xbox_pad(serial: &str, name: &str) -> GamepadInfo {
    let hw = HardwareId {
        bus: 0x0005,
        vendor: VENDOR_MICROSOFT,
        product: 0x0b13,
        version: 0x050f,
    };

    GamepadInfo {
        id: GamepadId::from_hardware(Some(serial), hw),
        connection_key: format!("input-xbox-{serial}"),
        name: name.to_owned(),
        node: PathBuf::from(format!("/dev/input/standin-{serial}")),
        sysfs_path: PathBuf::from("/sys/class/input/event10/device"),
        hardware: hw,
        bus: Bus::Bluetooth,
        driver: Some("xpad".to_owned()),
        kind: Kind::Xbox,
        convention: DriverConvention::XboxLabel,
        face_labels: Kind::Xbox.face_labels(),
        battery: Some(Battery {
            percent: 78,
            status: BatteryStatus::Discharging,
        }),
        companions: Vec::new(),
        access: Access::ReadWrite,
        supported_keys: Bits::from_iter([KeyCode::KEY_RECORD.0]),
        supported_abs: Bits::default(),
        supported_ff: Bits::from_iter([FFEffectCode::FF_RUMBLE.0]),
    }
}

pub fn playstation_pad(serial: &str, name: &str) -> GamepadInfo {
    let hw = HardwareId {
        bus: 0x0003,
        vendor: VENDOR_SONY,
        product: 0x0ce6,
        version: 0x0100,
    };

    GamepadInfo {
        id: GamepadId::from_hardware(Some(serial), hw),
        connection_key: format!("input-ps-{serial}"),
        name: name.to_owned(),
        node: PathBuf::from(format!("/dev/input/standin-{serial}")),
        sysfs_path: PathBuf::from("/sys/class/input/event11/device"),
        hardware: hw,
        bus: Bus::Usb,
        driver: Some("playstation".to_owned()),
        kind: Kind::PlayStation,
        convention: DriverConvention::Positional,
        face_labels: Kind::PlayStation.face_labels(),
        battery: Some(Battery {
            percent: 42,
            status: BatteryStatus::Charging,
        }),
        companions: Vec::new(),
        access: Access::ReadWrite,
        supported_keys: Bits::from_iter([KeyCode::BTN_TOUCH.0]),
        supported_abs: Bits::default(),
        supported_ff: Bits::from_iter([FFEffectCode::FF_RUMBLE.0]),
    }
}

pub fn nintendo_pad(serial: &str, name: &str) -> GamepadInfo {
    let hw = HardwareId {
        bus: 0x0005,
        vendor: VENDOR_NINTENDO,
        product: 0x2009,
        version: 0x0100,
    };

    GamepadInfo {
        id: GamepadId::from_hardware(Some(serial), hw),
        connection_key: format!("input-nin-{serial}"),
        name: name.to_owned(),
        node: PathBuf::from(format!("/dev/input/standin-{serial}")),
        sysfs_path: PathBuf::from("/sys/class/input/event12/device"),
        hardware: hw,
        bus: Bus::Bluetooth,
        driver: Some("nintendo".to_owned()),
        kind: Kind::Nintendo,
        convention: DriverConvention::Positional,
        face_labels: Kind::Nintendo.face_labels(),
        battery: Some(Battery {
            percent: 65,
            status: BatteryStatus::Discharging,
        }),
        companions: Vec::new(),
        access: Access::ReadWrite,
        supported_keys: Bits::default(),
        supported_abs: Bits::default(),
        supported_ff: Bits::from_iter([FFEffectCode::FF_RUMBLE.0]),
    }
}

pub fn other_pad(serial: &str, name: &str) -> GamepadInfo {
    let hw = HardwareId {
        bus: 0x0003,
        vendor: 0x1234,
        product: 0x5678,
        version: 0x0001,
    };

    GamepadInfo {
        id: GamepadId::from_hardware(Some(serial), hw),
        connection_key: format!("input-other-{serial}"),
        name: name.to_owned(),
        node: PathBuf::from(format!("/dev/input/standin-{serial}")),
        sysfs_path: PathBuf::from("/sys/class/input/event13/device"),
        hardware: hw,
        bus: Bus::Usb,
        driver: Some("hid-generic".to_owned()),
        kind: Kind::Other,
        convention: DriverConvention::Positional,
        face_labels: Kind::Other.face_labels(),
        battery: None,
        companions: Vec::new(),
        access: Access::ReadWrite,
        supported_keys: Bits::default(),
        supported_abs: Bits::default(),
        supported_ff: Bits::default(),
    }
}

pub fn key_event(code: KeyCode, pressed: bool) -> Vec<InputEvent> {
    vec![
        InputEvent::new(EventType::KEY.0, code.0, i32::from(pressed)),
        InputEvent::new(
            EventType::SYNCHRONIZATION.0,
            SynchronizationCode::SYN_REPORT.0,
            0,
        ),
    ]
}

pub fn axis_events(pairs: &[(AbsoluteAxisCode, i32)]) -> Vec<InputEvent> {
    let mut events: Vec<InputEvent> = pairs
        .iter()
        .map(|(axis, value)| InputEvent::new(EventType::ABSOLUTE.0, axis.0, *value))
        .collect();

    events.push(InputEvent::new(
        EventType::SYNCHRONIZATION.0,
        SynchronizationCode::SYN_REPORT.0,
        0,
    ));
    events
}

pub struct World {
    pub pads: Vec<GamepadInfo>,
    hotplug: Option<StandInHotplugControl>,
    snapshots: BTreeMap<GamepadId, RawSnapshot>,
    controls: BTreeMap<GamepadId, Vec<StandInControl>>,
    open_count: usize,
    pub refuses: bool,
}

pub struct Stage {
    pub world: Arc<Mutex<World>>,
}

impl Stage {
    pub fn with(pads: Vec<GamepadInfo>) -> Self {
        let mut snapshots = BTreeMap::new();

        for pad in &pads {
            snapshots.insert(pad.id.clone(), standard_snapshot());
        }

        Self {
            world: Arc::new(Mutex::new(World {
                pads,
                hotplug: None,
                snapshots,
                controls: BTreeMap::new(),
                open_count: 0,
                refuses: false,
            })),
        }
    }

    pub fn update_pads(&self, pads: Vec<GamepadInfo>) {
        let hotplug = {
            let mut world = self.world.lock();

            for pad in &pads {
                world
                    .snapshots
                    .entry(pad.id.clone())
                    .or_insert_with(standard_snapshot);
            }

            world.pads = pads.clone();
            world.hotplug.clone()
        };

        if let Some(hotplug) = hotplug {
            hotplug.update(pads);
        }
    }

    pub fn control(&self, id: &GamepadId) -> Option<StandInControl> {
        self.controls(id).pop()
    }

    pub fn controls(&self, id: &GamepadId) -> Vec<StandInControl> {
        self.world
            .lock()
            .controls
            .get(id)
            .cloned()
            .unwrap_or_default()
    }

    pub fn open_count(&self) -> usize {
        self.world.lock().open_count
    }

    pub fn door(&self) -> Door {
        let watch_world = Arc::clone(&self.world);
        let open_world = Arc::clone(&self.world);

        Door::through(
            move |on_change| {
                let initial = watch_world.lock().pads.clone();
                let (source, control) = StandInHotplug::pair(initial);

                watch_world.lock().hotplug = Some(control);

                Ok(Watcher::with_source(source, on_change))
            },
            move |info, settings, options, on_change| {
                let (snapshot, caps) = {
                    let world = open_world.lock();
                    let snapshot = world
                        .snapshots
                        .get(&info.id)
                        .cloned()
                        .unwrap_or_else(standard_snapshot);
                    let caps = MotorCapabilities {
                        strong_weak: info.has_rumble() && info.access.is_writable(),
                        triggers: false,
                    };

                    (snapshot, caps)
                };

                let (device, control) = StandInDevice::pair(snapshot, caps);

                {
                    let mut world = open_world.lock();

                    world.open_count += 1;

                    if world.refuses {
                        return Err(Error::PermissionDenied {
                            path: info.node.clone(),
                            source: ErrorKind::PermissionDenied.into(),
                        });
                    }

                    world
                        .controls
                        .entry(info.id.clone())
                        .or_default()
                        .push(control);
                }

                LivePad::from_device(
                    Box::new(device),
                    info.convention,
                    info.battery,
                    settings,
                    options,
                    on_change,
                )
            },
        )
    }
}

pub struct Window {
    pub shown: Offscreen<Drawing>,
}

impl Window {
    pub fn open(door: Door) -> Self {
        Self::sized(
            door,
            &Settings::default(),
            Measure::like(1.0, 8.0, 17.0),
            (1060, 1400),
        )
    }

    pub fn sized(
        door: Door,
        settings: &Settings,
        measure: Measure,
        (wide, tall): (u32, u32),
    ) -> Self {
        let mut gamepad = GamepadPage::through(door);

        gamepad.live_options = Some(LiveOptions {
            coalesce: Duration::from_millis(2),
            ..LiveOptions::default()
        });

        let app = SettingsApp {
            settings: settings.clone(),
            gamepad,
            ..SettingsApp::default()
        };
        let mut shown = Offscreen::of(Drawing(app), settings, measure);

        shown.is_sized(wide, tall);
        shown.says(Message::Turn(Page::Gamepad));

        Self { shown }
    }

    pub fn page(&self) -> &GamepadPage {
        &self.shown.app().0.gamepad
    }

    pub fn settings(&self) -> &Settings {
        &self.shown.app().0.settings
    }

    pub fn reads(&mut self) -> String {
        self.shown.reads_aloud().join("\n")
    }

    pub fn says(&mut self, asked: Asked) {
        self.shown.says(Message::Gamepad(asked));
    }

    pub fn until(&mut self, what: &str, is_so: impl Fn(&GamepadPage) -> bool) {
        for _ in 0..400 {
            self.shown.hears_what_is_posted();

            if is_so(self.page()) {
                return;
            }

            thread::sleep(LONG);
        }

        panic!("{what} never came to be");
    }

    pub fn types(&mut self, key: Key) {
        self.shown.types(&KeyEvent::pressed(key, Modifiers::NONE));
    }

    pub fn goes_by_keys_to(&mut self, name: &str) {
        const STEPS: usize = 300;
        const LAST: &str = "Sidebar edge";

        let mut way = Modifiers::NONE;

        for _ in 0..STEPS {
            let focused = self.shown.name_of_the_focused();

            if focused.as_deref() == Some(name) {
                return;
            }

            if focused.as_deref() == Some(LAST) {
                way = Modifiers::SHIFT;
            }

            self.shown.types(&KeyEvent::pressed(Key::Tab, way));
        }

        panic!("the keys do not come to {name:?} in {}", self.reads());
    }

    pub fn presses(&mut self, name: &str) {
        self.goes_by_keys_to(name);
        self.types(Key::Enter);
    }

    pub fn is_walked_through(&mut self) {
        self.goes_by_keys_to("Search settings");

        let walked = self.shown.walks_by_keys();

        assert!(walked.stops > 10, "{walked:#?}");
        assert_eq!(walked.nameless, Vec::<String>::new());
        assert_eq!(walked.unreached, Vec::<String>::new());
    }
}
