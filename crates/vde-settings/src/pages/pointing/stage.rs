use std::{
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use vde_config::{Page, Settings};
use vde_core::{Key, KeyEvent, Modifiers};
use vde_toolkit::{
    Offscreen,
    widgets::{Measure, Shape},
};
use vde_work::{
    DpiApplied, DpiChoices, DpiRange, DpiState, DpiStorage, ListedMouse, Mouse, MouseAddress,
    MouseBattery, MouseBatteryLevel, MouseBatterySource, MouseBatteryState, MouseConfirmation,
    MouseDone, MouseErrand, MouseIdentity, MouseSlot, MouseTransport, MouseTrouble,
    MouseWriteTarget, ProfileControl, ReceiverKind, ReportRateApplied, ReportRateState,
    StepsApplied, UnsupportedMouse,
};

use super::{Asked, Door, Mice, Watching};
use crate::{Message, SettingsApp, pictures::Drawing};

const LONG: Duration = Duration::from_millis(10);

type Watcher = Box<dyn Fn() -> bool + Send + 'static>;

pub struct Gate {
    entered: Sender<MouseErrand>,
    release: Mutex<Option<Receiver<()>>>,
}

impl Gate {
    pub fn pair() -> (Arc<Self>, Receiver<MouseErrand>, Sender<()>) {
        let (entered_tx, entered_rx) = channel();
        let (release_tx, release_rx) = channel();

        (
            Arc::new(Self {
                entered: entered_tx,
                release: Mutex::new(Some(release_rx)),
            }),
            entered_rx,
            release_tx,
        )
    }

    fn pause(&self, errand: &MouseErrand) {
        let receiver = self.release.lock().take();

        if let Some(rx) = receiver {
            let _ = self.entered.send(errand.clone());
            let _ = rx.recv_timeout(Duration::from_secs(5));
        }
    }
}

#[derive(Default)]
pub struct World {
    pub listed: Vec<ListedMouse>,
    pub list_error: Option<MouseTrouble>,
    pub write_error: Option<MouseTrouble>,
    pub calls: Vec<MouseErrand>,
    pub gate: Option<Arc<Gate>>,
    watchers: Vec<Watcher>,
}

pub struct Stage {
    pub world: Arc<Mutex<World>>,
}

pub struct Window {
    pub shown: Offscreen<Drawing>,
}

pub fn superlight(node: &str) -> Mouse {
    Mouse {
        address: MouseAddress {
            node: node.to_owned(),
            slot: MouseSlot::Receiver(1),
        },
        identity: MouseIdentity {
            vendor: 0x046d,
            product: 0xc547,
            unit_id: Some(0x1a2b_3c4d),
            serial: None,
        },
        name: "Logitech G Pro X Superlight".to_owned(),
        transport: MouseTransport::Receiver(ReceiverKind::Lightspeed),
        storage: DpiStorage::Host,
        dpi: Some(DpiState {
            current: 1600,
            current_known: true,
            current_y: None,
            default: Some(800),
            supported: DpiChoices::Range(DpiRange {
                min: 100,
                max: 25600,
                step: 50,
            }),
            max_steps: 8,
            writes_to: MouseWriteTarget::Volatile,
        }),
        report_rate: Some(ReportRateState {
            current_hz: 1000,
            current_known: true,
            supported_hz: vec![125, 250, 500, 1000],
            writes_to: MouseWriteTarget::Volatile,
        }),
        battery: Some(MouseBattery {
            percent: Some(84),
            level: Some(MouseBatteryLevel::Good),
            state: MouseBatteryState::Discharging,
            millivolts: None,
            source: MouseBatterySource::Unified,
        }),
    }
}

pub fn mx_master(node: &str) -> Mouse {
    Mouse {
        address: MouseAddress {
            node: node.to_owned(),
            slot: MouseSlot::Direct,
        },
        identity: MouseIdentity {
            vendor: 0x046d,
            product: 0xb034,
            unit_id: Some(0x5566_7788),
            serial: None,
        },
        name: "Logitech MX Master 3S".to_owned(),
        transport: MouseTransport::Bluetooth,
        storage: DpiStorage::Host,
        dpi: Some(DpiState {
            current: 1000,
            current_known: true,
            current_y: None,
            default: Some(1000),
            supported: DpiChoices::List(vec![400, 800, 1000, 1600, 2400, 4000]),
            max_steps: 8,
            writes_to: MouseWriteTarget::Volatile,
        }),
        report_rate: None,
        battery: Some(MouseBattery {
            percent: Some(22),
            level: Some(MouseBatteryLevel::Low),
            state: MouseBatteryState::Discharging,
            millivolts: None,
            source: MouseBatterySource::Unified,
        }),
    }
}

pub fn onboard_mouse(node: &str) -> Mouse {
    Mouse {
        storage: DpiStorage::OnboardMemory {
            active_profile: 0,
            profile_count: 5,
        },
        ..superlight(node)
    }
}

pub fn razer_deathadder(node: &str) -> Mouse {
    Mouse {
        address: MouseAddress {
            node: node.to_owned(),
            slot: MouseSlot::Direct,
        },
        identity: MouseIdentity {
            vendor: 0x1532,
            product: 0x00b6,
            unit_id: None,
            serial: Some("PM231234567890".to_owned()),
        },
        name: "Razer DeathAdder V3 Pro (Wired)".to_owned(),
        transport: MouseTransport::Usb,
        storage: DpiStorage::DeviceMemoryOnly,
        dpi: Some(DpiState {
            current: 1600,
            current_known: true,
            current_y: Some(1600),
            default: Some(800),
            supported: DpiChoices::Range(DpiRange {
                min: 100,
                max: 30_000,
                step: 50,
            }),
            max_steps: 5,
            writes_to: MouseWriteTarget::DeviceMemory,
        }),
        report_rate: Some(ReportRateState {
            current_hz: 1000,
            current_known: true,
            supported_hz: vec![125, 500, 1000],
            writes_to: MouseWriteTarget::DeviceMemory,
        }),
        battery: Some(MouseBattery {
            percent: Some(80),
            level: Some(MouseBatteryLevel::Good),
            state: MouseBatteryState::Charging,
            millivolts: None,
            source: MouseBatterySource::Direct,
        }),
    }
}

pub fn steelseries_rival600(node: &str) -> Mouse {
    Mouse {
        address: MouseAddress {
            node: node.to_owned(),
            slot: MouseSlot::Direct,
        },
        identity: MouseIdentity {
            vendor: 0x1038,
            product: 0x1724,
            unit_id: None,
            serial: None,
        },
        name: "SteelSeries Rival 600".to_owned(),
        transport: MouseTransport::Usb,
        storage: DpiStorage::Host,
        dpi: Some(DpiState {
            current: 0,
            current_known: false,
            current_y: None,
            default: None,
            supported: DpiChoices::Range(DpiRange {
                min: 100,
                max: 12_000,
                step: 100,
            }),
            max_steps: 2,
            writes_to: MouseWriteTarget::Volatile,
        }),
        report_rate: Some(ReportRateState {
            current_hz: 0,
            current_known: false,
            supported_hz: vec![125, 250, 500, 1000],
            writes_to: MouseWriteTarget::Volatile,
        }),
        battery: None,
    }
}

pub fn single_step_mouse(node: &str) -> Mouse {
    Mouse {
        address: MouseAddress {
            node: node.to_owned(),
            slot: MouseSlot::Direct,
        },
        identity: MouseIdentity {
            vendor: 0x1532,
            product: 0x0084,
            unit_id: None,
            serial: Some("PM200000000001".to_owned()),
        },
        name: "Razer DeathAdder Essential".to_owned(),
        transport: MouseTransport::Usb,
        storage: DpiStorage::DeviceMemoryOnly,
        dpi: Some(DpiState {
            current: 800,
            current_known: true,
            current_y: None,
            default: Some(800),
            supported: DpiChoices::Range(DpiRange {
                min: 200,
                max: 6400,
                step: 100,
            }),
            max_steps: 1,
            writes_to: MouseWriteTarget::DeviceMemory,
        }),
        report_rate: Some(ReportRateState {
            current_hz: 1000,
            current_known: true,
            supported_hz: vec![125, 500, 1000],
            writes_to: MouseWriteTarget::DeviceMemory,
        }),
        battery: None,
    }
}

pub fn unsupported_dell() -> UnsupportedMouse {
    UnsupportedMouse {
        name: "Dell MS116 Optical Mouse".to_owned(),
        vendor: 0x413c,
        product: 0x301a,
        transport: MouseTransport::Usb,
    }
}

impl World {
    pub fn with(listed: Vec<ListedMouse>) -> Self {
        Self {
            listed,
            ..Self::default()
        }
    }

    fn handle(&mut self, errand: &MouseErrand) -> Result<MouseDone, MouseTrouble> {
        self.calls.push(errand.clone());

        match errand {
            MouseErrand::List => {
                if let Some(error) = self.list_error {
                    return Err(error);
                }

                Ok(MouseDone::Listed(self.listed.clone()))
            }

            MouseErrand::Read { target } => self
                .find_mouse(target)
                .cloned()
                .map(MouseDone::Read)
                .ok_or(MouseTrouble::NotFound),

            MouseErrand::SetDpi { target, dpi } => {
                if let Some(error) = self.write_error {
                    return Err(error);
                }

                let mouse = self.find_mouse_mut(target).ok_or(MouseTrouble::NotFound)?;

                if !mouse.storage.takes_changes() {
                    return Err(MouseTrouble::HeldByMouse);
                }

                let state = mouse
                    .dpi
                    .as_mut()
                    .ok_or(MouseTrouble::FeatureNotSupported)?;

                if !state.supported.contains(*dpi) {
                    return Err(MouseTrouble::OutOfRange { dpi: *dpi });
                }

                let confirmation = if state.current_known {
                    state.current = *dpi;
                    MouseConfirmation::Confirmed
                } else {
                    MouseConfirmation::Unconfirmed
                };

                Ok(MouseDone::DpiSet(DpiApplied {
                    current: *dpi,
                    writes_to: state.writes_to,
                    confirmation,
                }))
            }

            MouseErrand::SetSteps {
                target,
                steps,
                active,
            } => {
                if let Some(error) = self.write_error {
                    return Err(error);
                }

                let mouse = self.find_mouse_mut(target).ok_or(MouseTrouble::NotFound)?;

                if !mouse.storage.takes_changes() {
                    return Err(MouseTrouble::HeldByMouse);
                }

                let state = mouse
                    .dpi
                    .as_mut()
                    .ok_or(MouseTrouble::FeatureNotSupported)?;
                let wanted = *steps.get(*active).ok_or(MouseTrouble::InvalidSteps)?;

                if !state.supported.contains(wanted) {
                    return Err(MouseTrouble::OutOfRange { dpi: wanted });
                }

                let confirmation = if state.current_known {
                    state.current = wanted;
                    MouseConfirmation::Confirmed
                } else {
                    MouseConfirmation::Unconfirmed
                };

                Ok(MouseDone::StepsSet(StepsApplied {
                    current: wanted,
                    steps: steps.clone(),
                    active: *active,
                    writes_to: state.writes_to,
                    confirmation,
                }))
            }

            MouseErrand::SetReportRate { target, hz } => {
                if let Some(error) = self.write_error {
                    return Err(error);
                }

                let mouse = self.find_mouse_mut(target).ok_or(MouseTrouble::NotFound)?;

                if !mouse.storage.takes_changes() {
                    return Err(MouseTrouble::HeldByMouse);
                }

                let state = mouse
                    .report_rate
                    .as_mut()
                    .ok_or(MouseTrouble::FeatureNotSupported)?;

                if !state.supported_hz.contains(hz) {
                    return Err(MouseTrouble::NotARate { hz: *hz });
                }

                let confirmation = if state.current_known {
                    state.current_hz = *hz;
                    MouseConfirmation::Confirmed
                } else {
                    MouseConfirmation::Unconfirmed
                };

                Ok(MouseDone::ReportRateSet(ReportRateApplied {
                    current_hz: *hz,
                    writes_to: state.writes_to,
                    confirmation,
                }))
            }

            MouseErrand::SetProfileControl { target, control } => {
                if let Some(error) = self.write_error {
                    return Err(error);
                }

                let mouse = self.find_mouse_mut(target).ok_or(MouseTrouble::NotFound)?;

                mouse.storage = match control {
                    ProfileControl::Host => DpiStorage::Host,
                    ProfileControl::Onboard => DpiStorage::OnboardMemory {
                        active_profile: 0,
                        profile_count: 5,
                    },
                };
                Ok(MouseDone::ProfileControlSet(mouse.storage))
            }
        }
    }

    fn find_mouse(&self, target: &MouseAddress) -> Option<&Mouse> {
        self.listed.iter().find_map(|entry| match entry {
            ListedMouse::Supported(mouse) if mouse.address == *target => Some(mouse),
            _ => None,
        })
    }

    fn find_mouse_mut(&mut self, target: &MouseAddress) -> Option<&mut Mouse> {
        self.listed.iter_mut().find_map(|entry| match entry {
            ListedMouse::Supported(mouse) if mouse.address == *target => Some(mouse),
            _ => None,
        })
    }
}

impl Stage {
    pub fn with(world: World) -> Self {
        Self {
            world: Arc::new(Mutex::new(world)),
        }
    }

    pub fn door(&self) -> Door {
        let ask_world = Arc::clone(&self.world);
        let watch_world = Arc::clone(&self.world);

        Door::through(
            move |errand| {
                let gate = if !matches!(errand, MouseErrand::List) {
                    ask_world.lock().gate.clone()
                } else {
                    None
                };

                if let Some(gate) = gate {
                    gate.pause(errand);
                }

                ask_world.lock().handle(errand)
            },
            move |on_change| {
                watch_world.lock().watchers.push(on_change);

                let (watching, _) = Watching::flag();

                Some(watching)
            },
        )
    }

    pub fn calls(&self) -> Vec<MouseErrand> {
        self.world.lock().calls.clone()
    }

    pub fn plug_event(&self) {
        let mut world = self.world.lock();

        world.watchers.retain(|watch| watch());
    }
}

impl Window {
    pub fn open(door: Door) -> Self {
        Self::sized(
            door,
            &Settings::default(),
            Measure::like(1.0, 8.0, 17.0),
            (1060, 1200),
        )
    }

    pub fn sized(
        door: Door,
        settings: &Settings,
        measure: Measure,
        (wide, tall): (u32, u32),
    ) -> Self {
        let app = SettingsApp {
            settings: settings.clone(),
            mice: Mice::through(door),
            ..SettingsApp::default()
        };
        let mut shown = Offscreen::of(Drawing(app), settings, measure);

        shown.is_sized(wide, tall);
        shown.says(Message::Turn(Page::Pointing));

        Self { shown }
    }

    pub fn mice(&self) -> &Mice {
        &self.shown.app().0.mice
    }

    pub fn settings(&self) -> &Settings {
        &self.shown.app().0.settings
    }

    pub fn reads(&mut self) -> String {
        self.shown.reads_aloud().join("\n")
    }

    pub fn drawn_text(&self) -> String {
        self.shown
            .shapes()
            .into_iter()
            .filter_map(|shape| match shape {
                Shape::Text { text, .. } => Some(text.to_string()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn says(&mut self, asked: Asked) {
        self.shown.says(Message::Mice(asked));
    }

    pub fn until(&mut self, what: &str, is_so: impl Fn(&Mice) -> bool) {
        for _ in 0..1000 {
            self.shown.hears_what_is_posted();

            if is_so(self.mice()) {
                return;
            }

            thread::sleep(LONG);
        }

        panic!("{what} never came to be");
    }

    pub fn loaded(&mut self) {
        self.until("mice loaded", |mice| mice.has_loaded() && !mice.is_busy());
    }

    pub fn rests(&mut self) {
        self.until("mice at rest", |mice| !mice.is_busy());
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

    pub fn is_walked_through(&mut self) {
        self.goes_by_keys_to("Search settings");

        let walked = self.shown.walks_by_keys();

        assert!(walked.stops > 10, "{walked:#?}");
        assert_eq!(walked.nameless, Vec::<String>::new());
        assert_eq!(walked.unreached, Vec::<String>::new());
    }
}
