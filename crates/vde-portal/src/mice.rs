use std::{
    collections::BTreeMap,
    env,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::Duration,
};

use parking_lot::Mutex;
use rustix::event::{PollFd, PollFlags, poll};
use vde_config::MouseSettings;
use vde_status::Uevents;
use vde_work::{
    DpiStorage, ListedMouse, MouseDone, MouseErrand, MouseTrouble, MouseWriteTarget, mice_does,
};

const SETTLE_DELAY: Duration = Duration::from_millis(250);
const LAST_WRITTEN_FILE: &str = "vde/mice-written.state";
const CACHE_HEADER: &str = "v1";
const MAX_CACHE_BYTES: u64 = 65_536;
const MAX_CACHED_MICE: usize = 128;
const MAX_ID_LEN: usize = 96;

pub trait Bridge: Send + Sync + 'static {
    fn ask(&self, errand: &MouseErrand) -> Result<MouseDone, MouseTrouble>;
}

struct HelperBridge;

impl Bridge for HelperBridge {
    fn ask(&self, errand: &MouseErrand) -> Result<MouseDone, MouseTrouble> {
        mice_does(errand)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LastWritten {
    pub dpi: Option<u16>,
    pub report_rate: Option<u16>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LastWrittenCache {
    entries: BTreeMap<String, LastWritten>,
}

impl LastWrittenCache {
    pub fn cache_path(state_dir: &Path) -> PathBuf {
        state_dir.join(LAST_WRITTEN_FILE)
    }

    pub fn load(state_dir: &Path) -> Self {
        let path = Self::cache_path(state_dir);
        let Ok(file) = File::open(path) else {
            return Self::default();
        };
        let mut text = String::new();

        if file
            .take(MAX_CACHE_BYTES)
            .read_to_string(&mut text)
            .is_err()
        {
            return Self::default();
        }

        Self::parse(&text)
    }

    fn parse(text: &str) -> Self {
        let mut lines = text.lines();

        if lines.next().map(str::trim) != Some(CACHE_HEADER) {
            return Self::default();
        }

        let mut entries = BTreeMap::new();

        for line in lines {
            if entries.len() >= MAX_CACHED_MICE {
                break;
            }

            let mut parts = line.split('\t');

            let Some(id) = parts.next() else {
                continue;
            };
            let Some(dpi_part) = parts.next() else {
                continue;
            };
            let Some(rate_part) = parts.next() else {
                continue;
            };

            if parts.next().is_some() || !is_valid_id(id) {
                continue;
            }

            let dpi = parse_optional_positive_u16(dpi_part);
            let report_rate = parse_optional_positive_u16(rate_part);

            if dpi.is_some() || report_rate.is_some() {
                entries.insert(id.to_owned(), LastWritten { dpi, report_rate });
            }
        }

        Self { entries }
    }

    pub fn save(&self, state_dir: &Path) -> io::Result<()> {
        let path = Self::cache_path(state_dir);

        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        let mut body = String::from(CACHE_HEADER);

        body.push('\n');

        for (id, entry) in self.entries.iter().take(MAX_CACHED_MICE) {
            if !is_valid_id(id) {
                continue;
            }

            body.push_str(id);
            body.push('\t');

            match entry.dpi {
                Some(dpi) => body.push_str(&dpi.to_string()),
                None => body.push('-'),
            }

            body.push('\t');

            match entry.report_rate {
                Some(hz) => body.push_str(&hz.to_string()),
                None => body.push('-'),
            }

            body.push('\n');
        }

        let temp = path.with_extension(format!("tmp.{}", std::process::id()));
        let mut file = File::create(&temp)?;

        file.write_all(body.as_bytes())?;
        file.sync_all()?;
        fs::rename(temp, path)
    }

    pub fn get(&self, stable_id: &str) -> LastWritten {
        self.entries.get(stable_id).copied().unwrap_or_default()
    }

    pub fn record_dpi(&mut self, stable_id: &str, dpi: u16) -> bool {
        if !is_valid_id(stable_id) {
            return false;
        }

        if !self.entries.contains_key(stable_id) && self.entries.len() >= MAX_CACHED_MICE {
            return false;
        }

        let entry = self.entries.entry(stable_id.to_owned()).or_default();

        if entry.dpi == Some(dpi) {
            return false;
        }

        entry.dpi = Some(dpi);
        true
    }

    pub fn record_report_rate(&mut self, stable_id: &str, hz: u16) -> bool {
        if !is_valid_id(stable_id) {
            return false;
        }

        if !self.entries.contains_key(stable_id) && self.entries.len() >= MAX_CACHED_MICE {
            return false;
        }

        let entry = self.entries.entry(stable_id.to_owned()).or_default();

        if entry.report_rate == Some(hz) {
            return false;
        }

        entry.report_rate = Some(hz);
        true
    }
}

fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_LEN
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'-' | b'_' | b'.'))
}

fn parse_optional_positive_u16(text: &str) -> Option<u16> {
    if text == "-" {
        return None;
    }

    text.parse::<u16>().ok().filter(|&value| value > 0)
}

fn default_state_dir() -> Option<PathBuf> {
    if let Some(state_home) = env::var_os("XDG_STATE_HOME") {
        let path = PathBuf::from(state_home);

        if path.is_absolute() {
            return Some(path);
        }
    }

    if let Some(home) = env::var_os("HOME") {
        let path = PathBuf::from(home).join(".local/state");

        if path.is_absolute() {
            return Some(path);
        }
    }

    env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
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
        Self::watch_with(initial, Arc::new(HelperBridge), default_state_dir())
    }

    fn watch_with(
        initial: BTreeMap<String, MouseSettings>,
        bridge: Arc<dyn Bridge>,
        state_dir: Option<PathBuf>,
    ) -> Self {
        let (mut wake_read, wake_write) = io::pipe().expect("a wake pipe");
        let shared = Arc::new(Mutex::new(Shared {
            desired: initial,
            stopped: false,
        }));
        let watcher_shared = Arc::clone(&shared);

        thread::spawn(move || {
            let uevents = Uevents::heard_once_udev_is_done().ok();
            let mut cache = state_dir
                .as_deref()
                .map(LastWrittenCache::load)
                .unwrap_or_default();

            let initial_desired = watcher_shared.lock().desired.clone();

            if !initial_desired.is_empty() {
                let (_, dirty) =
                    restore_once_with_cache(bridge.as_ref(), &initial_desired, &mut cache);

                if dirty && let Some(dir) = state_dir.as_deref() {
                    let _ = cache.save(dir);
                }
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
                    let (_, dirty) = restore_once_with_cache(bridge.as_ref(), &desired, &mut cache);

                    if dirty && let Some(dir) = state_dir.as_deref() {
                        let _ = cache.save(dir);
                    }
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

#[cfg(test)]
pub fn restore_once(bridge: &dyn Bridge, desired: &BTreeMap<String, MouseSettings>) -> Restored {
    let mut cache = LastWrittenCache::default();

    restore_once_with_cache(bridge, desired, &mut cache).0
}

pub fn restore_once_with_cache(
    bridge: &dyn Bridge,
    desired: &BTreeMap<String, MouseSettings>,
    cache: &mut LastWrittenCache,
) -> (Restored, bool) {
    if desired.is_empty() {
        return (Restored::default(), false);
    }

    let listed = match bridge.ask(&MouseErrand::List) {
        Ok(MouseDone::Listed(listed)) => listed,
        Ok(_) => return (Restored::default(), false),

        Err(MouseTrouble::NotAllowed | MouseTrouble::Dismissed | MouseTrouble::NoHelper) => {
            return (
                Restored {
                    failures: 1,
                    ..Restored::default()
                },
                false,
            );
        }

        Err(_) => {
            return (
                Restored {
                    failures: 1,
                    ..Restored::default()
                },
                false,
            );
        }
    };

    let mut restored = Restored::default();
    let mut cache_dirty = false;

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

        if matches!(mouse.storage, DpiStorage::OnboardMemory { .. }) {
            continue;
        }

        let lasting_memory = mouse.storage == DpiStorage::DeviceMemoryOnly;
        let remembered = cache.get(&stable_id);

        if let (Some(target_dpi), Some(dpi_state)) = (wanted.chosen_dpi(), &mouse.dpi)
            && dpi_state.supported.contains(target_dpi)
        {
            let writes_device_memory =
                lasting_memory || dpi_state.writes_to == MouseWriteTarget::DeviceMemory;
            let needs_write = if dpi_state.current_known {
                dpi_state.current != target_dpi
            } else if writes_device_memory {
                remembered.dpi != Some(target_dpi)
            } else {
                true
            };

            if needs_write {
                match bridge.ask(&MouseErrand::SetDpi {
                    target: mouse.address.clone(),
                    dpi: target_dpi,
                }) {
                    Ok(_) => {
                        restored.dpi_changes += 1;

                        if writes_device_memory && cache.record_dpi(&stable_id, target_dpi) {
                            cache_dirty = true;
                        }
                    }

                    Err(_) => restored.failures += 1,
                }
            } else if writes_device_memory && cache.record_dpi(&stable_id, target_dpi) {
                cache_dirty = true;
            }
        }

        if let (Some(target_hz), Some(rate_state)) =
            (wanted.chosen_report_rate(), &mouse.report_rate)
            && rate_state.supported_hz.contains(&target_hz)
        {
            let writes_device_memory =
                lasting_memory || rate_state.writes_to == MouseWriteTarget::DeviceMemory;
            let needs_write = if rate_state.current_known {
                rate_state.current_hz != target_hz
            } else if writes_device_memory {
                remembered.report_rate != Some(target_hz)
            } else {
                true
            };

            if needs_write {
                match bridge.ask(&MouseErrand::SetReportRate {
                    target: mouse.address.clone(),
                    hz: target_hz,
                }) {
                    Ok(_) => {
                        restored.rate_changes += 1;

                        if writes_device_memory && cache.record_report_rate(&stable_id, target_hz) {
                            cache_dirty = true;
                        }
                    }

                    Err(_) => restored.failures += 1,
                }
            } else if writes_device_memory && cache.record_report_rate(&stable_id, target_hz) {
                cache_dirty = true;
            }
        }
    }

    (restored, cache_dirty)
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, env, fs, process};

    use parking_lot::Mutex;
    use vde_config::MouseSettings;
    use vde_work::{
        DpiApplied, DpiChoices, DpiRange, DpiState, DpiStorage, ListedMouse, Mouse, MouseAddress,
        MouseConfirmation, MouseDone, MouseErrand, MouseIdentity, MouseSlot, MouseTransport,
        MouseTrouble, MouseWriteTarget, ReportRateApplied, ReportRateState, UnsupportedMouse,
    };

    use super::{Bridge, LastWrittenCache, Restored, restore_once, restore_once_with_cache};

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

                MouseErrand::SetDpi { target, dpi } => {
                    if let Some(error) = *self.set_error.lock() {
                        return Err(error);
                    }

                    if let Ok(items) = self.listed.lock().as_mut() {
                        for item in items.iter_mut() {
                            if let ListedMouse::Supported(mouse) = item
                                && mouse.address == *target
                                && let Some(dpi_state) = &mut mouse.dpi
                                && dpi_state.current_known
                            {
                                dpi_state.current = *dpi;
                            }
                        }
                    }

                    Ok(MouseDone::DpiSet(DpiApplied {
                        current: *dpi,
                        writes_to: MouseWriteTarget::Volatile,
                        confirmation: MouseConfirmation::Confirmed,
                    }))
                }

                MouseErrand::SetReportRate { target, hz } => {
                    if let Some(error) = *self.set_error.lock() {
                        return Err(error);
                    }

                    if let Ok(items) = self.listed.lock().as_mut() {
                        for item in items.iter_mut() {
                            if let ListedMouse::Supported(mouse) = item
                                && mouse.address == *target
                                && let Some(rate_state) = &mut mouse.report_rate
                                && rate_state.current_known
                            {
                                rate_state.current_hz = *hz;
                            }
                        }
                    }

                    Ok(MouseDone::ReportRateSet(ReportRateApplied {
                        current_hz: *hz,
                        writes_to: MouseWriteTarget::Volatile,
                        confirmation: MouseConfirmation::Confirmed,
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
                current_hz,
                current_known: true,
                supported_hz: vec![125, 250, 500, 1000],
                writes_to: MouseWriteTarget::Volatile,
            }),
            battery: None,
        }
    }

    fn sample_lasting_mouse(
        node: &str,
        product: u16,
        serial: &str,
        current_dpi: u16,
        current_hz: u16,
        readable: bool,
    ) -> Mouse {
        Mouse {
            address: MouseAddress {
                node: node.to_owned(),
                slot: MouseSlot::Direct,
            },
            identity: MouseIdentity {
                vendor: 0x1532,
                product,
                unit_id: None,
                serial: Some(serial.to_owned()),
            },
            name: "Razer Mouse".to_owned(),
            transport: MouseTransport::Usb,
            storage: DpiStorage::DeviceMemoryOnly,
            dpi: Some(DpiState {
                current: if readable { current_dpi } else { 0 },
                current_known: readable,
                current_y: None,
                default: None,
                supported: DpiChoices::Range(DpiRange {
                    min: 100,
                    max: 35_000,
                    step: 50,
                }),
                max_steps: 5,
                writes_to: MouseWriteTarget::DeviceMemory,
            }),
            report_rate: Some(ReportRateState {
                current_hz: if readable { current_hz } else { 0 },
                current_known: readable,
                supported_hz: vec![125, 500, 1000],
                writes_to: MouseWriteTarget::DeviceMemory,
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

    #[test]
    fn a_mouse_with_lasting_memory_is_not_written_twice_with_the_same_value_even_across_restarts() {
        let state_dir = env::temp_dir().join(format!("vde-portal-mice-state-{}", process::id()));

        let _ = fs::remove_dir_all(&state_dir);

        let readable = sample_lasting_mouse("hidraw0", 0x00b6, "RZ-READ", 800, 500, true);
        let unreadable = sample_lasting_mouse("hidraw1", 0x00b7, "RZ-BLIND", 0, 0, false);

        let desired = BTreeMap::from([
            (
                readable.stable_id().unwrap(),
                MouseSettings {
                    dpi: Some(1600),
                    report_rate: Some(1000),
                    ..MouseSettings::default()
                },
            ),
            (
                unreadable.stable_id().unwrap(),
                MouseSettings {
                    dpi: Some(1200),
                    report_rate: Some(500),
                    ..MouseSettings::default()
                },
            ),
        ]);
        let bridge = StandInBridge::with(vec![
            ListedMouse::Supported(readable.clone()),
            ListedMouse::Supported(unreadable.clone()),
        ]);

        let mut cache = LastWrittenCache::load(&state_dir);

        let (first, dirty) = restore_once_with_cache(&bridge, &desired, &mut cache);

        assert_eq!(
            first,
            Restored {
                dpi_changes: 2,
                rate_changes: 2,
                failures: 0,
            }
        );
        assert!(dirty);

        cache.save(&state_dir).unwrap();

        let (second, _) = restore_once_with_cache(&bridge, &desired, &mut cache);

        assert_eq!(second, Restored::default());

        let mut restarted_cache = LastWrittenCache::load(&state_dir);

        let (after_restart, _) = restore_once_with_cache(&bridge, &desired, &mut restarted_cache);

        assert_eq!(after_restart, Restored::default());

        let mut changed = desired.clone();

        changed
            .get_mut(&unreadable.stable_id().unwrap())
            .unwrap()
            .dpi = Some(2400);

        let (after_change, dirty_after_change) =
            restore_once_with_cache(&bridge, &changed, &mut restarted_cache);

        assert_eq!(
            after_change,
            Restored {
                dpi_changes: 1,
                rate_changes: 0,
                failures: 0,
            }
        );
        assert!(dirty_after_change);

        let _ = fs::remove_dir_all(&state_dir);
    }
}
