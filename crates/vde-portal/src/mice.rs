use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    sync::Arc,
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use rustix::event::{PollFd, PollFlags, poll};
use vde_config::MouseSettings;
use vde_status::Uevents;
use vde_work::{DpiStorage, ListedMouse, MouseDone, MouseErrand, MouseTrouble, mice_does};

const SETTLE_DELAY: Duration = Duration::from_millis(250);

pub trait Bridge: Send + Sync + 'static {
    fn ask(&self, errand: &MouseErrand) -> Result<MouseDone, MouseTrouble>;
}

struct HelperBridge;

impl Bridge for HelperBridge {
    fn ask(&self, errand: &MouseErrand) -> Result<MouseDone, MouseTrouble> {
        mice_does(errand)
    }
}

#[derive(Debug)]
struct Shared {
    desired: BTreeMap<String, MouseSettings>,
    stopped: bool,
}

pub struct Mice {
    shared: Arc<Mutex<Shared>>,
    wake: Mutex<io::PipeWriter>,
}

impl Mice {
    pub fn watch(initial: BTreeMap<String, MouseSettings>) -> Self {
        Self::watch_with(initial, Arc::new(HelperBridge))
    }

    fn watch_with(initial: BTreeMap<String, MouseSettings>, bridge: Arc<dyn Bridge>) -> Self {
        let (mut wake_read, wake_write) = io::pipe().expect("a wake pipe");
        let shared = Arc::new(Mutex::new(Shared {
            desired: initial,
            stopped: false,
        }));
        let watcher_shared = Arc::clone(&shared);

        thread::spawn(move || {
            let uevents = Uevents::heard_once_udev_is_done().ok();

            let initial_desired = watcher_shared.lock().desired.clone();

            if !initial_desired.is_empty() {
                let _ = restore_once(bridge.as_ref(), &initial_desired);
            }

            loop {
                if watcher_shared.lock().stopped {
                    return;
                }

                let mut fds = vec![PollFd::new(&wake_read, PollFlags::IN)];

                if let Some(events) = &uevents {
                    fds.push(PollFd::new(events, PollFlags::IN));
                }

                if poll(&mut fds, None).is_err() {
                    return;
                }

                let woken = !fds[0].revents().is_empty();
                let mut byte = [0_u8; 64];

                if woken {
                    let _ = wake_read.read(&mut byte);
                }

                if watcher_shared.lock().stopped {
                    return;
                }

                let hotplug = uevents
                    .as_ref()
                    .is_some_and(|events| events.has_heard_of("hidraw").unwrap_or(false));

                if !woken && !hotplug {
                    continue;
                }

                if hotplug {
                    thread::sleep(SETTLE_DELAY);

                    if let Some(events) = &uevents {
                        let _ = events.has_heard_of("hidraw");
                    }
                }

                let desired = watcher_shared.lock().desired.clone();

                if !desired.is_empty() {
                    let _ = restore_once(bridge.as_ref(), &desired);
                }
            }
        });

        Self {
            shared,
            wake: Mutex::new(wake_write),
        }
    }

    pub fn settled(&self, mice: &BTreeMap<String, MouseSettings>) {
        let mut shared = self.shared.lock();

        if shared.desired == *mice {
            return;
        }

        shared.desired = mice.clone();
        drop(shared);

        let _ = self.wake.lock().write_all(&[1]);
    }
}

impl Drop for Mice {
    fn drop(&mut self) {
        self.shared.lock().stopped = true;

        let _ = self.wake.lock().write_all(&[0]);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Restored {
    pub dpi_changes: usize,
    pub rate_changes: usize,
    pub failures: usize,
}

pub fn restore_once(bridge: &dyn Bridge, desired: &BTreeMap<String, MouseSettings>) -> Restored {
    if desired.is_empty() {
        return Restored::default();
    }

    let listed = match bridge.ask(&MouseErrand::List) {
        Ok(MouseDone::Listed(listed)) => listed,
        Ok(_) => return Restored::default(),

        Err(MouseTrouble::NotAllowed | MouseTrouble::Dismissed | MouseTrouble::NoHelper) => {
            return Restored {
                failures: 1,
                ..Restored::default()
            };
        }

        Err(_) => {
            return Restored {
                failures: 1,
                ..Restored::default()
            };
        }
    };

    let mut restored = Restored::default();

    for entry in listed {
        let ListedMouse::Supported(mouse) = entry else {
            continue;
        };
        let Some(stable_id) = mouse.stable_id() else {
            continue;
        };
        let Some(wanted) = desired.get(&stable_id) else {
            continue;
        };

        if mouse.storage != DpiStorage::Host {
            continue;
        }

        if let (Some(target_dpi), Some(dpi_state)) = (wanted.chosen_dpi(), &mouse.dpi)
            && dpi_state.current != target_dpi
            && dpi_state.supported.contains(target_dpi)
        {
            match bridge.ask(&MouseErrand::SetDpi {
                target: mouse.address.clone(),
                dpi: target_dpi,
            }) {
                Ok(_) => restored.dpi_changes += 1,
                Err(_) => restored.failures += 1,
            }
        }

        if let (Some(target_hz), Some(rate_state)) =
            (wanted.chosen_report_rate(), &mouse.report_rate)
            && rate_state.current_hz != target_hz
            && rate_state.supported_hz.contains(&target_hz)
        {
            match bridge.ask(&MouseErrand::SetReportRate {
                target: mouse.address.clone(),
                hz: target_hz,
            }) {
                Ok(_) => restored.rate_changes += 1,
                Err(_) => restored.failures += 1,
            }
        }
    }

    restored
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use parking_lot::Mutex;
    use vde_config::MouseSettings;
    use vde_work::{
        DpiApplied, DpiChoices, DpiRange, DpiState, DpiStorage, ListedMouse, Mouse, MouseAddress,
        MouseDone, MouseErrand, MouseIdentity, MouseSlot, MouseTransport, MouseTrouble,
        MouseWriteTarget, ReportRateApplied, ReportRateState, UnsupportedMouse,
    };

    use super::{Bridge, Restored, restore_once};

    struct StandInBridge {
        listed: Mutex<Result<Vec<ListedMouse>, MouseTrouble>>,
        calls: Mutex<Vec<MouseErrand>>,
        set_error: Mutex<Option<MouseTrouble>>,
    }

    impl StandInBridge {
        fn with(listed: Vec<ListedMouse>) -> Self {
            Self {
                listed: Mutex::new(Ok(listed)),
                calls: Mutex::new(Vec::new()),
                set_error: Mutex::new(None),
            }
        }

        fn failing(trouble: MouseTrouble) -> Self {
            Self {
                listed: Mutex::new(Err(trouble)),
                calls: Mutex::new(Vec::new()),
                set_error: Mutex::new(None),
            }
        }
    }

    impl Bridge for StandInBridge {
        fn ask(&self, errand: &MouseErrand) -> Result<MouseDone, MouseTrouble> {
            self.calls.lock().push(errand.clone());

            match errand {
                MouseErrand::List => self.listed.lock().clone().map(MouseDone::Listed),

                MouseErrand::SetDpi { dpi, .. } => {
                    if let Some(error) = *self.set_error.lock() {
                        return Err(error);
                    }

                    Ok(MouseDone::DpiSet(DpiApplied {
                        current: *dpi,
                        writes_to: MouseWriteTarget::Volatile,
                    }))
                }

                MouseErrand::SetReportRate { hz, .. } => {
                    if let Some(error) = *self.set_error.lock() {
                        return Err(error);
                    }

                    Ok(MouseDone::ReportRateSet(ReportRateApplied {
                        current_hz: *hz,
                        writes_to: MouseWriteTarget::Volatile,
                    }))
                }

                _ => Err(MouseTrouble::NotSupported),
            }
        }
    }

    fn sample_mouse(unit_id: u32, current_dpi: u16, current_hz: u16, storage: DpiStorage) -> Mouse {
        Mouse {
            address: MouseAddress {
                node: "hidraw0".to_owned(),
                slot: MouseSlot::Direct,
            },
            identity: MouseIdentity {
                vendor: 0x046d,
                product: 0xc094,
                unit_id: Some(unit_id),
                serial: None,
            },
            name: "G Pro X".to_owned(),
            transport: MouseTransport::Usb,
            storage,
            dpi: Some(DpiState {
                current: current_dpi,
                current_y: None,
                default: Some(800),
                supported: DpiChoices::Range(DpiRange {
                    min: 100,
                    max: 25600,
                    step: 50,
                }),
                writes_to: MouseWriteTarget::Volatile,
            }),
            report_rate: Some(ReportRateState {
                current_hz,
                supported_hz: vec![125, 250, 500, 1000],
                writes_to: MouseWriteTarget::Volatile,
            }),
            battery: None,
        }
    }

    #[test]
    fn no_helper_is_started_when_no_mouse_settings_are_kept() {
        let bridge = StandInBridge::with(vec![ListedMouse::Supported(sample_mouse(
            1,
            800,
            1000,
            DpiStorage::Host,
        ))]);

        assert_eq!(restore_once(&bridge, &BTreeMap::new()), Restored::default());
        assert!(bridge.calls.lock().is_empty());
    }

    #[test]
    fn saved_dpi_and_rate_are_put_back_for_host_mice_and_onboard_mice_are_left_alone() {
        let host_mouse = sample_mouse(0x1111_2222, 800, 500, DpiStorage::Host);
        let already_set = sample_mouse(0x3333_4444, 1600, 1000, DpiStorage::Host);
        let onboard = sample_mouse(
            0x5555_6666,
            800,
            500,
            DpiStorage::OnboardMemory {
                active_profile: 0,
                profile_count: 5,
            },
        );
        let unsupported = ListedMouse::Unsupported(UnsupportedMouse {
            name: "Other".to_owned(),
            vendor: 0x1532,
            product: 0x00b6,
            transport: MouseTransport::Usb,
        });

        let bridge = StandInBridge::with(vec![
            ListedMouse::Supported(host_mouse.clone()),
            ListedMouse::Supported(already_set.clone()),
            ListedMouse::Supported(onboard.clone()),
            unsupported,
        ]);

        let mut desired = BTreeMap::new();

        for mouse in [&host_mouse, &already_set, &onboard] {
            desired.insert(
                mouse.stable_id().unwrap(),
                MouseSettings {
                    dpi: Some(1600),
                    steps: vec![800, 1600],
                    active_step: Some(1),
                    report_rate: Some(1000),
                },
            );
        }

        let restored = restore_once(&bridge, &desired);

        assert_eq!(
            restored,
            Restored {
                dpi_changes: 1,
                rate_changes: 1,
                failures: 0,
            }
        );
        assert_eq!(bridge.calls.lock().len(), 3);
    }

    #[test]
    fn a_mouse_that_leaves_and_comes_back_gets_its_saved_settings_back() {
        let mouse = sample_mouse(0x1111_2222, 800, 500, DpiStorage::Host);
        let desired = BTreeMap::from([(
            mouse.stable_id().unwrap(),
            MouseSettings {
                dpi: Some(1600),
                report_rate: Some(1000),
                ..MouseSettings::default()
            },
        )]);
        let bridge = StandInBridge::with(Vec::new());

        assert_eq!(restore_once(&bridge, &desired), Restored::default());

        *bridge.listed.lock() = Ok(vec![ListedMouse::Supported(mouse)]);

        assert_eq!(
            restore_once(&bridge, &desired),
            Restored {
                dpi_changes: 1,
                rate_changes: 1,
                failures: 0,
            }
        );
    }

    #[test]
    fn refusal_or_sleeping_mouse_does_not_retry_in_a_loop() {
        let bridge = StandInBridge::failing(MouseTrouble::NotAllowed);
        let desired = BTreeMap::from([(
            "046d:c094:unit-11112222".to_owned(),
            MouseSettings {
                dpi: Some(1600),
                ..MouseSettings::default()
            },
        )]);

        assert_eq!(
            restore_once(&bridge, &desired),
            Restored {
                dpi_changes: 0,
                rate_changes: 0,
                failures: 1,
            }
        );
        assert_eq!(bridge.calls.lock().len(), 1);
    }
}
