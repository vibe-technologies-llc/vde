use std::{
    collections::BTreeMap,
    fmt,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use evdev::{AbsoluteAxisCode, FFEffectCode, KeyCode, PropType, RelativeAxisCode};

use crate::{
    battery::{Battery, battery_for_device},
    kind::{DriverConvention, FaceLabels, Kind, classify_kind, driver_convention},
};

pub const SYS_INPUT: &str = "/sys/class/input";
pub const DEV_INPUT: &str = "/dev/input";
pub const SYS_POWER_SUPPLY: &str = "/sys/class/power_supply";

const WORD_BITS: u16 = 64;
const MAX_SCANNED_NODES: usize = 1024;
const MAX_GAMEPADS: usize = 64;
const MAX_COMPANIONS: usize = 8;
const MAX_SYSFS_READ_BYTES: u64 = 4096;
const MAX_NAME_CHARS: usize = 128;
const MAX_SERIAL_CHARS: usize = 64;

const BUS_USB: u16 = 0x0003;
const BUS_BLUETOOTH: u16 = 0x0005;
const BUS_VIRTUAL: u16 = 0x0006;

#[derive(Clone, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct GamepadId(String);

impl GamepadId {
    pub fn from_hardware(uniq: Option<&str>, hardware: HardwareId) -> Self {
        if let Some(serial) = uniq.and_then(sanitize_serial) {
            Self(format!("serial:{serial}"))
        } else {
            Self(format!(
                "{:04x}:{:04x}:{:04x}",
                hardware.vendor, hardware.product, hardware.version
            ))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for GamepadId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for GamepadId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct HardwareId {
    pub bus: u16,
    pub vendor: u16,
    pub product: u16,
    pub version: u16,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Bus {
    Usb,
    Bluetooth,
    Virtual,
    Other(u16),
}

impl Bus {
    pub const fn from_raw(raw: u16) -> Self {
        match raw {
            BUS_USB => Self::Usb,
            BUS_BLUETOOTH => Self::Bluetooth,
            BUS_VIRTUAL => Self::Virtual,
            other => Self::Other(other),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompanionKind {
    MotionSensor,
    Touchpad,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Companion {
    pub kind: CompanionKind,
    pub node: PathBuf,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    ReadWrite,
    ReadOnly,
    PermissionDenied,
    NotFound,
    Other,
}

impl Access {
    pub const fn is_openable(self) -> bool {
        matches!(self, Self::ReadWrite | Self::ReadOnly)
    }

    pub const fn is_writable(self) -> bool {
        matches!(self, Self::ReadWrite)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bits(Vec<u64>);

impl Bits {
    pub fn from_sysfs(text: &str) -> Self {
        Self(
            text.split_whitespace()
                .take(64)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .map(|word| u64::from_str_radix(word, 16).unwrap_or_default())
                .collect(),
        )
    }

    pub fn has(&self, code: u16) -> bool {
        self.0
            .get(usize::from(code / WORD_BITS))
            .is_some_and(|word| word & (1 << (code % WORD_BITS)) != 0)
    }

    pub fn codes_in(&self, start: u16, end_exclusive: u16) -> Vec<u16> {
        let mut found = Vec::new();

        for code in start..end_exclusive {
            if self.has(code) {
                found.push(code);
            }
        }

        found
    }
}

impl FromIterator<u16> for Bits {
    fn from_iter<T: IntoIterator<Item = u16>>(codes: T) -> Self {
        let mut words = Vec::new();

        for code in codes {
            let index = usize::from(code / WORD_BITS);

            if words.len() <= index {
                words.resize(index + 1, 0);
            }

            words[index] |= 1 << (code % WORD_BITS);
        }

        Self(words)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GamepadInfo {
    pub id: GamepadId,
    pub connection_key: String,
    pub name: String,
    pub node: PathBuf,
    pub sysfs_path: PathBuf,
    pub hardware: HardwareId,
    pub bus: Bus,
    pub driver: Option<String>,
    pub kind: Kind,
    pub convention: DriverConvention,
    pub face_labels: FaceLabels,
    pub battery: Option<Battery>,
    pub companions: Vec<Companion>,
    pub access: Access,
    pub supported_keys: Bits,
    pub supported_abs: Bits,
    pub supported_ff: Bits,
}

impl GamepadInfo {
    pub fn has_rumble(&self) -> bool {
        self.supported_ff.has(FFEffectCode::FF_RUMBLE.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Gamepad,
    MotionSensor,
    Touchpad,
    Other,
}

#[derive(Clone, Debug)]
struct ScannedNode {
    node: PathBuf,
    sysfs_device: PathBuf,
    connection_key: String,
    parent_key: String,
    name: String,
    uniq: Option<String>,
    hardware: HardwareId,
    driver: Option<String>,
    role: Role,
    keys: Bits,
    abs: Bits,
    ff: Bits,
}

pub fn discover() -> Vec<GamepadInfo> {
    discover_below(
        Path::new(SYS_INPUT),
        Path::new(DEV_INPUT),
        Path::new(SYS_POWER_SUPPLY),
        probe_access,
    )
}

pub fn discover_below(
    sys_input: &Path,
    dev_input: &Path,
    power_supply: &Path,
    probe: impl Fn(&Path) -> Access,
) -> Vec<GamepadInfo> {
    let mut entries: Vec<PathBuf> = fs::read_dir(sys_input)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("event"))
        .take(MAX_SCANNED_NODES)
        .map(|entry| entry.path())
        .collect();

    entries.sort();

    let scanned: Vec<ScannedNode> = entries
        .into_iter()
        .filter_map(|entry| scan_node(&entry, dev_input))
        .collect();

    let mut companions_by_group: BTreeMap<String, Vec<Companion>> = BTreeMap::new();

    for item in &scanned {
        let companion_kind = match item.role {
            Role::MotionSensor => Some(CompanionKind::MotionSensor),
            Role::Touchpad => Some(CompanionKind::Touchpad),
            Role::Gamepad | Role::Other => None,
        };

        if let Some(kind) = companion_kind
            && !item.parent_key.is_empty()
        {
            let list = companions_by_group
                .entry(item.parent_key.clone())
                .or_default();

            if list.len() < MAX_COMPANIONS {
                list.push(Companion {
                    kind,
                    node: item.node.clone(),
                    name: item.name.clone(),
                });
            }
        }
    }

    let mut pads = Vec::new();

    for item in scanned {
        if item.role != Role::Gamepad {
            continue;
        }

        if pads.len() >= MAX_GAMEPADS {
            break;
        }

        let kind = classify_kind(
            item.hardware.vendor,
            item.hardware.product,
            item.driver.as_deref(),
        );
        let convention = driver_convention(item.hardware.vendor, item.driver.as_deref());
        let id = GamepadId::from_hardware(item.uniq.as_deref(), item.hardware);
        let battery =
            battery_for_device(power_supply, Some(&item.sysfs_device), item.uniq.as_deref());
        let companions = companions_by_group
            .get(&item.parent_key)
            .cloned()
            .unwrap_or_default();
        let access = probe(&item.node);

        pads.push(GamepadInfo {
            id,
            connection_key: item.connection_key,
            name: item.name,
            node: item.node,
            sysfs_path: item.sysfs_device,
            hardware: item.hardware,
            bus: Bus::from_raw(item.hardware.bus),
            driver: item.driver,
            kind,
            convention,
            face_labels: kind.face_labels(),
            battery,
            companions,
            access,
            supported_keys: item.keys,
            supported_abs: item.abs,
            supported_ff: item.ff,
        });
    }

    pads.sort_by(|a, b| a.id.cmp(&b.id).then_with(|| a.node.cmp(&b.node)));
    pads
}

pub fn probe_access(node: &Path) -> Access {
    match OpenOptions::new().read(true).write(true).open(node) {
        Ok(_) => Access::ReadWrite,

        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            match OpenOptions::new().read(true).open(node) {
                Ok(_) => Access::ReadOnly,

                Err(read_error) if read_error.kind() == io::ErrorKind::PermissionDenied => {
                    Access::PermissionDenied
                }

                Err(read_error) if read_error.kind() == io::ErrorKind::NotFound => Access::NotFound,
                Err(_) => Access::Other,
            }
        }

        Err(error) if error.kind() == io::ErrorKind::NotFound => Access::NotFound,
        Err(_) => match OpenOptions::new().read(true).open(node) {
            Ok(_) => Access::ReadOnly,

            Err(read_error) if read_error.kind() == io::ErrorKind::PermissionDenied => {
                Access::PermissionDenied
            }

            Err(read_error) if read_error.kind() == io::ErrorKind::NotFound => Access::NotFound,
            Err(_) => Access::Other,
        },
    }
}

pub fn sanitize_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|ch| !ch.is_control())
        .take(MAX_NAME_CHARS)
        .collect();

    cleaned.trim().to_owned()
}

pub fn sanitize_serial(raw: &str) -> Option<String> {
    let trimmed = raw.trim_matches(['\n', '\r', ' ', '\t']);

    if trimmed.chars().any(char::is_control) {
        return None;
    }

    let cleaned: String = trimmed
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, ':' | '-' | '_'))
        .map(|ch| ch.to_ascii_lowercase())
        .take(MAX_SERIAL_CHARS)
        .collect();

    let meaningful = !cleaned.is_empty()
        && cleaned
            .chars()
            .any(|ch| !matches!(ch, '0' | ':' | '-' | '_'));

    meaningful.then_some(cleaned)
}

fn scan_node(entry: &Path, dev_input: &Path) -> Option<ScannedNode> {
    let event_name = entry.file_name()?;
    let device = entry.join("device");

    if !device.exists() {
        return None;
    }

    let raw_name = read_sysfs_string(&device.join("name")).unwrap_or_default();
    let name = sanitize_name(&raw_name);
    let phys = read_sysfs_string(&device.join("phys")).unwrap_or_default();
    let uniq = read_sysfs_string(&device.join("uniq")).filter(|value| !value.trim().is_empty());

    let id_dir = device.join("id");
    let hardware = HardwareId {
        bus: read_hex_u16(&id_dir.join("bustype")).unwrap_or_default(),
        vendor: read_hex_u16(&id_dir.join("vendor")).unwrap_or_default(),
        product: read_hex_u16(&id_dir.join("product")).unwrap_or_default(),
        version: read_hex_u16(&id_dir.join("version")).unwrap_or_default(),
    };

    let caps = device.join("capabilities");
    let keys = Bits::from_sysfs(&read_sysfs_string(&caps.join("key")).unwrap_or_default());
    let rel = Bits::from_sysfs(&read_sysfs_string(&caps.join("rel")).unwrap_or_default());
    let abs = Bits::from_sysfs(&read_sysfs_string(&caps.join("abs")).unwrap_or_default());
    let ff = Bits::from_sysfs(&read_sysfs_string(&caps.join("ff")).unwrap_or_default());
    let props =
        Bits::from_sysfs(&read_sysfs_string(&device.join("properties")).unwrap_or_default());

    let role = classify_role(&keys, &rel, &abs, &props);
    let driver = driver_of(&device);
    let parent_key = parent_group_key(&device, &phys, uniq.as_deref(), hardware);
    let connection_key = connection_key_of(&device, event_name);

    Some(ScannedNode {
        node: dev_input.join(event_name),
        sysfs_device: device,
        connection_key,
        parent_key,
        name,
        uniq,
        hardware,
        driver,
        role,
        keys,
        abs,
        ff,
    })
}

fn classify_role(keys: &Bits, rel: &Bits, abs: &Bits, props: &Bits) -> Role {
    let is_accelerometer = props.has(PropType::ACCELEROMETER.0);

    if is_accelerometer {
        return Role::MotionSensor;
    }

    let holds_pen = keys.has(KeyCode::BTN_TOOL_PEN.0)
        || (keys.has(KeyCode::BTN_STYLUS.0) && keys.has(KeyCode::BTN_TOUCH.0));
    let is_tablet_pad =
        keys.has(KeyCode::BTN_STYLUS.0) && !holds_pen && !keys.has(KeyCode::BTN_TOUCH.0);
    let has_mt = abs.has(AbsoluteAxisCode::ABS_MT_POSITION_X.0);
    let is_direct = props.has(PropType::DIRECT.0);
    let is_keyboard = keys.has(KeyCode::KEY_A.0) && keys.has(KeyCode::KEY_ENTER.0);
    let is_mouse = rel.has(RelativeAxisCode::REL_X.0)
        && rel.has(RelativeAxisCode::REL_Y.0)
        && keys.has(KeyCode::BTN_LEFT.0);

    if holds_pen || is_tablet_pad || (has_mt && is_direct) || is_keyboard {
        return Role::Other;
    }

    let gamepad_button_count = (KeyCode::BTN_SOUTH.0..=KeyCode::BTN_THUMBR.0)
        .filter(|code| keys.has(*code))
        .count();
    let has_joystick_buttons =
        (KeyCode::BTN_TRIGGER.0..=KeyCode::BTN_DEAD.0).any(|code| keys.has(code));
    let has_sticks = abs.has(AbsoluteAxisCode::ABS_X.0) && abs.has(AbsoluteAxisCode::ABS_Y.0);

    if has_mt
        && (keys.has(KeyCode::BTN_LEFT.0) || props.has(PropType::BUTTONPAD.0))
        && gamepad_button_count == 0
    {
        return Role::Touchpad;
    }

    if is_mouse && gamepad_button_count == 0 {
        return Role::Other;
    }

    if keys.has(KeyCode::BTN_SOUTH.0)
        || gamepad_button_count >= 2
        || (has_joystick_buttons && has_sticks && !keys.has(KeyCode::BTN_LEFT.0))
    {
        Role::Gamepad
    } else {
        Role::Other
    }
}

fn driver_of(device: &Path) -> Option<String> {
    let candidates = [
        device.join("device/driver"),
        device.join("driver"),
        device.join("device/device/driver"),
    ];

    for link in candidates {
        if let Ok(target) = fs::read_link(&link)
            && let Some(name) = target.file_name().and_then(|name| name.to_str())
        {
            let cleaned = sanitize_name(name);

            if !cleaned.is_empty() {
                return Some(cleaned);
            }
        }
    }

    None
}

fn parent_group_key(device: &Path, phys: &str, uniq: Option<&str>, hardware: HardwareId) -> String {
    if let Ok(parent) = fs::canonicalize(device.join("device")) {
        return parent.to_string_lossy().into_owned();
    }

    if let Ok(target) = fs::read_link(device.join("device")) {
        let joined = if target.is_absolute() {
            target
        } else {
            device.join(target)
        };

        return joined.to_string_lossy().into_owned();
    }

    let trimmed_phys = phys.trim();

    if !trimmed_phys.is_empty() {
        let prefix = trimmed_phys
            .rsplit_once('/')
            .filter(|(_, tail)| tail.starts_with("input"))
            .map_or(trimmed_phys, |(before, _)| before);

        return format!(
            "phys:{prefix}:{:04x}:{:04x}:{:04x}",
            hardware.bus, hardware.vendor, hardware.product
        );
    }

    if let Some(serial) = uniq.and_then(sanitize_serial) {
        return format!(
            "uniq:{serial}:{:04x}:{:04x}",
            hardware.vendor, hardware.product
        );
    }

    String::new()
}

fn connection_key_of(device: &Path, event_name: &std::ffi::OsStr) -> String {
    if let Ok(resolved) = fs::canonicalize(device)
        && let Some(base) = resolved.file_name().and_then(|name| name.to_str())
        && base.starts_with("input")
        && base[5..].chars().all(|ch| ch.is_ascii_digit())
        && base.len() > 5
    {
        return base.to_owned();
    }

    if let Ok(meta) = fs::metadata(device) {
        return format!("ino:{}:{}", meta.dev(), meta.ino());
    }

    format!("node:{}", event_name.to_string_lossy())
}

fn read_sysfs_string(path: &Path) -> Option<String> {
    let file = File::open(path).ok()?;
    let mut text = String::new();

    file.take(MAX_SYSFS_READ_BYTES)
        .read_to_string(&mut text)
        .ok()?;
    Some(text.trim_end_matches(['\n', '\r']).to_owned())
}

fn read_hex_u16(path: &Path) -> Option<u16> {
    let text = read_sysfs_string(path)?;

    u16::from_str_radix(text.trim().trim_start_matches("0x"), 16).ok()
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        os::unix::fs::symlink,
        path::{Path, PathBuf},
        process,
        sync::atomic::{AtomicU32, Ordering},
    };

    use evdev::{AbsoluteAxisCode, KeyCode, PropType, RelativeAxisCode};

    use super::{
        Access, Bits, Bus, CompanionKind, GamepadId, HardwareId, discover_below, sanitize_name,
    };
    use crate::{
        battery::{Battery, BatteryStatus},
        kind::{Kind, VENDOR_MICROSOFT, VENDOR_NINTENDO, VENDOR_SONY},
    };

    struct SysTree(PathBuf);

    impl SysTree {
        fn new(label: &str) -> Self {
            static COUNTER: AtomicU32 = AtomicU32::new(0);

            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let root = env::temp_dir().join(format!("vde-pads-sys-{label}-{}-{id}", process::id()));

            let _ = fs::remove_dir_all(&root);

            fs::create_dir_all(root.join("input")).unwrap();
            fs::create_dir_all(root.join("dev")).unwrap();
            fs::create_dir_all(root.join("power_supply")).unwrap();
            fs::create_dir_all(root.join("drivers")).unwrap();
            Self(root)
        }
    }

    struct FakeEvent<'a> {
        event: &'a str,
        parent_rel: &'a str,
        driver: &'a str,
        name: &'a str,
        uniq: &'a str,
        hardware: HardwareId,
        keys: &'a [u16],
        rel: &'a [u16],
        abs: &'a [u16],
        props: &'a [u16],
    }

    impl SysTree {
        fn add_event(&self, spec: FakeEvent<'_>) {
            let parent = self.0.join("devices").join(spec.parent_rel);
            let driver_dir = self.0.join("drivers").join(spec.driver);

            fs::create_dir_all(&parent).unwrap();
            fs::create_dir_all(&driver_dir).unwrap();

            let driver_link = parent.join("driver");

            if !driver_link.exists() {
                symlink(&driver_dir, &driver_link).unwrap();
            }

            let device = self.0.join("input").join(spec.event).join("device");

            fs::create_dir_all(device.join("id")).unwrap();
            fs::create_dir_all(device.join("capabilities")).unwrap();
            symlink(&parent, device.join("device")).unwrap();

            fs::write(device.join("name"), format!("{}\n", spec.name)).unwrap();
            fs::write(device.join("uniq"), format!("{}\n", spec.uniq)).unwrap();
            fs::write(
                device.join("id/bustype"),
                format!("{:04x}\n", spec.hardware.bus),
            )
            .unwrap();
            fs::write(
                device.join("id/vendor"),
                format!("{:04x}\n", spec.hardware.vendor),
            )
            .unwrap();
            fs::write(
                device.join("id/product"),
                format!("{:04x}\n", spec.hardware.product),
            )
            .unwrap();
            fs::write(
                device.join("id/version"),
                format!("{:04x}\n", spec.hardware.version),
            )
            .unwrap();
            fs::write(
                device.join("capabilities/key"),
                format!("{}\n", format_bits(spec.keys)),
            )
            .unwrap();
            fs::write(
                device.join("capabilities/rel"),
                format!("{}\n", format_bits(spec.rel)),
            )
            .unwrap();
            fs::write(
                device.join("capabilities/abs"),
                format!("{}\n", format_bits(spec.abs)),
            )
            .unwrap();
            fs::write(
                device.join("properties"),
                format!("{}\n", format_bits(spec.props)),
            )
            .unwrap();
        }
    }

    impl Drop for SysTree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn format_bits(codes: &[u16]) -> String {
        let bits: Bits = codes.iter().copied().collect();

        if bits.0.is_empty() {
            return "0".to_owned();
        }

        bits.0
            .iter()
            .rev()
            .map(|word| format!("{word:x}"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn gamepads_are_told_from_keyboards_mice_tablets_and_group_their_motion_sensors_and_touchpads()
    {
        let tree = SysTree::new("group");
        let dualsense = HardwareId {
            bus: 0x0005,
            vendor: VENDOR_SONY,
            product: 0x0ce6,
            version: 0x0100,
        };

        tree.add_event(FakeEvent {
            event: "event1",
            parent_rel: "kb0",
            driver: "usbhid",
            name: "AT Keyboard",
            uniq: "",
            hardware: HardwareId {
                bus: 0x0003,
                vendor: 0x0001,
                product: 0x0001,
                version: 0x0100,
            },
            keys: &[KeyCode::KEY_A.0, KeyCode::KEY_ENTER.0],
            rel: &[],
            abs: &[],
            props: &[],
        });
        tree.add_event(FakeEvent {
            event: "event2",
            parent_rel: "mouse0",
            driver: "usbhid",
            name: "USB Optical Mouse",
            uniq: "",
            hardware: HardwareId {
                bus: 0x0003,
                vendor: 0x046d,
                product: 0xc077,
                version: 0x0111,
            },
            keys: &[KeyCode::BTN_LEFT.0, KeyCode::BTN_RIGHT.0],
            rel: &[RelativeAxisCode::REL_X.0, RelativeAxisCode::REL_Y.0],
            abs: &[],
            props: &[],
        });
        tree.add_event(FakeEvent {
            event: "event3",
            parent_rel: "tablet0",
            driver: "wacom",
            name: "Wacom Pen",
            uniq: "",
            hardware: HardwareId {
                bus: 0x0003,
                vendor: 0x056a,
                product: 0x0357,
                version: 0x0100,
            },
            keys: &[KeyCode::BTN_TOOL_PEN.0, KeyCode::BTN_TOUCH.0],
            rel: &[],
            abs: &[AbsoluteAxisCode::ABS_X.0, AbsoluteAxisCode::ABS_Y.0],
            props: &[],
        });
        tree.add_event(FakeEvent {
            event: "event4",
            parent_rel: "0005:054C:0CE6.0001",
            driver: "playstation",
            name: "DualSense Wireless Controller",
            uniq: "aa:bb:cc:dd:ee:ff",
            hardware: dualsense,
            keys: &[
                KeyCode::BTN_SOUTH.0,
                KeyCode::BTN_EAST.0,
                KeyCode::BTN_NORTH.0,
                KeyCode::BTN_WEST.0,
            ],
            rel: &[],
            abs: &[AbsoluteAxisCode::ABS_X.0, AbsoluteAxisCode::ABS_Y.0],
            props: &[],
        });
        tree.add_event(FakeEvent {
            event: "event5",
            parent_rel: "0005:054C:0CE6.0001",
            driver: "playstation",
            name: "DualSense Wireless Controller Motion Sensors",
            uniq: "aa:bb:cc:dd:ee:ff",
            hardware: dualsense,
            keys: &[],
            rel: &[],
            abs: &[AbsoluteAxisCode::ABS_X.0, AbsoluteAxisCode::ABS_Y.0],
            props: &[PropType::ACCELEROMETER.0],
        });
        tree.add_event(FakeEvent {
            event: "event6",
            parent_rel: "0005:054C:0CE6.0001",
            driver: "playstation",
            name: "DualSense Wireless Controller Touchpad",
            uniq: "aa:bb:cc:dd:ee:ff",
            hardware: dualsense,
            keys: &[KeyCode::BTN_LEFT.0],
            rel: &[],
            abs: &[
                AbsoluteAxisCode::ABS_MT_POSITION_X.0,
                AbsoluteAxisCode::ABS_MT_POSITION_Y.0,
            ],
            props: &[PropType::BUTTONPAD.0],
        });

        let battery_dir = tree
            .0
            .join("power_supply/ps-controller-battery-aa:bb:cc:dd:ee:ff");

        fs::create_dir_all(&battery_dir).unwrap();
        fs::write(battery_dir.join("type"), "Battery\n").unwrap();
        fs::write(battery_dir.join("capacity"), "80\n").unwrap();
        fs::write(battery_dir.join("status"), "Discharging\n").unwrap();
        symlink(
            tree.0.join("devices/0005:054C:0CE6.0001"),
            battery_dir.join("device"),
        )
        .unwrap();

        let pads = discover_below(
            &tree.0.join("input"),
            &tree.0.join("dev"),
            &tree.0.join("power_supply"),
            |path: &Path| {
                if path.ends_with("event4") {
                    Access::PermissionDenied
                } else {
                    Access::ReadWrite
                }
            },
        );

        assert_eq!(pads.len(), 1);
        assert_eq!(pads[0].name, "DualSense Wireless Controller");
        assert_eq!(pads[0].kind, Kind::PlayStation);
        assert_eq!(pads[0].bus, Bus::Bluetooth);
        assert_eq!(pads[0].id.as_str(), "serial:aa:bb:cc:dd:ee:ff");
        assert_eq!(pads[0].access, Access::PermissionDenied);
        assert_eq!(
            pads[0].battery,
            Some(Battery {
                percent: 80,
                status: BatteryStatus::Discharging,
            })
        );
        assert_eq!(pads[0].companions.len(), 2);
        assert_eq!(pads[0].companions[0].kind, CompanionKind::MotionSensor);
        assert_eq!(pads[0].companions[1].kind, CompanionKind::Touchpad);
    }

    #[test]
    fn identity_uses_serial_when_present_and_vendor_product_version_otherwise_never_event_number() {
        let hw = HardwareId {
            bus: 0x0003,
            vendor: VENDOR_MICROSOFT,
            product: 0x0b12,
            version: 0x050f,
        };

        assert_eq!(
            GamepadId::from_hardware(Some("AA:BB:CC:DD:EE:FF"), hw).as_str(),
            "serial:aa:bb:cc:dd:ee:ff"
        );
        assert_eq!(
            GamepadId::from_hardware(Some("00:00:00:00:00:00"), hw).as_str(),
            "045e:0b12:050f"
        );
        assert_eq!(
            GamepadId::from_hardware(None, hw).as_str(),
            "045e:0b12:050f"
        );
        assert_eq!(
            GamepadId::from_hardware(Some("\x00\x1b[31m\n"), hw).as_str(),
            "045e:0b12:050f"
        );
    }

    #[test]
    fn hostile_device_names_and_thousands_of_devices_are_sanitized_and_bounded() {
        assert_eq!(
            sanitize_name("  \x1b[31mEvil\x00Pad\r\n\t  "),
            "[31mEvilPad"
        );

        let tree = SysTree::new("hostile");
        let hw = HardwareId {
            bus: 0x0003,
            vendor: VENDOR_NINTENDO,
            product: 0x2009,
            version: 0x0210,
        };

        for index in 0..1200 {
            let event = format!("event{index:04}");
            let parent = format!("usb{index:04}");
            let name = format!("Pad\x00\x07 {index}");

            tree.add_event(FakeEvent {
                event: &event,
                parent_rel: &parent,
                driver: "nintendo",
                name: &name,
                uniq: "",
                hardware: hw,
                keys: &[KeyCode::BTN_SOUTH.0, KeyCode::BTN_EAST.0],
                rel: &[],
                abs: &[AbsoluteAxisCode::ABS_X.0, AbsoluteAxisCode::ABS_Y.0],
                props: &[],
            });
        }

        let pads = discover_below(
            &tree.0.join("input"),
            &tree.0.join("dev"),
            &tree.0.join("power_supply"),
            |_| Access::ReadWrite,
        );

        assert_eq!(pads.len(), 64);
        assert!(
            pads.iter()
                .all(|pad| !pad.name.chars().any(char::is_control))
        );
    }
}
