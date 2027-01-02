use serde::{Deserialize, Serialize};

pub const LOGITECH_VENDOR_ID: u16 = 0x046d;
pub const RAZER_VENDOR_ID: u16 = 0x1532;
pub const STEELSERIES_VENDOR_ID: u16 = 0x1038;
pub const SINOWEALTH_VENDOR_ID: u16 = 0x258a;
pub const GLORIOUS_VENDOR_ID: u16 = 0x3794;
pub const ROCCAT_VENDOR_ID: u16 = 0x1e7d;
pub const CORSAIR_VENDOR_ID: u16 = 0x1b1c;
pub const MOST_STEPS: usize = 8;
pub const RECEIVER_SLOTS: u8 = 6;
pub const DEVICE_DIRECT: u8 = 0xff;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub enum Slot {
    Direct,
    Receiver(u8),
}

impl Slot {
    pub const fn is_valid(self) -> bool {
        match self {
            Self::Direct => true,
            Self::Receiver(slot) => slot >= 1 && slot <= RECEIVER_SLOTS,
        }
    }

    pub const fn wire_index(self) -> Option<u8> {
        match self {
            Self::Direct => Some(DEVICE_DIRECT),
            Self::Receiver(slot) if slot >= 1 && slot <= RECEIVER_SLOTS => Some(slot),
            Self::Receiver(_) => None,
        }
    }
}

#[derive(Clone, Debug, Hash, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub struct MouseAddress {
    pub node: String,
    pub slot: Slot,
}

impl MouseAddress {
    pub fn is_valid(&self) -> bool {
        is_valid_node_name(&self.node) && self.slot.is_valid()
    }
}

pub fn is_valid_node_name(name: &str) -> bool {
    const PREFIX: &str = "hidraw";
    const MOST_DIGITS: usize = 6;

    let Some(digits) = name.strip_prefix(PREFIX) else {
        return false;
    };

    !digits.is_empty()
        && digits.len() <= MOST_DIGITS
        && digits.bytes().all(|byte| byte.is_ascii_digit())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum ReceiverKind {
    Unifying,
    Bolt,
    Lightspeed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Transport {
    Usb,
    Bluetooth,
    Receiver(ReceiverKind),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct MouseIdentity {
    pub vendor: u16,
    pub product: u16,
    pub unit_id: Option<u32>,
    pub serial: Option<String>,
}

impl MouseIdentity {
    pub fn stable_key(&self) -> Option<String> {
        if let Some(unit) = self.unit_id.filter(|&unit| unit != 0) {
            return Some(format!(
                "{:04x}:{:04x}:unit-{:08x}",
                self.vendor, self.product, unit
            ));
        }

        let serial = self
            .serial
            .as_deref()
            .map(sanitize_key_part)
            .filter(|serial| !serial.is_empty());

        if let Some(serial) = serial {
            return Some(format!(
                "{:04x}:{:04x}:serial-{serial}",
                self.vendor, self.product
            ));
        }

        (self.vendor != 0 && self.product != 0)
            .then(|| format!("{:04x}:{:04x}", self.vendor, self.product))
    }
}

fn sanitize_key_part(raw: &str) -> String {
    const LONGEST: usize = 64;

    raw.trim()
        .chars()
        .filter(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | ':' | '.')
        })
        .take(LONGEST)
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct DpiRange {
    pub min: u16,
    pub max: u16,
    pub step: u16,
}

impl DpiRange {
    pub const fn is_valid(self) -> bool {
        self.min > 0 && self.step > 0 && self.max >= self.min
    }

    pub const fn contains(self, dpi: u16) -> bool {
        self.is_valid()
            && dpi >= self.min
            && dpi <= self.max
            && (dpi - self.min).is_multiple_of(self.step)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum DpiChoices {
    List(Vec<u16>),
    Range(DpiRange),
    Ranges(Vec<DpiRange>),
}

impl DpiChoices {
    pub fn contains(&self, dpi: u16) -> bool {
        if dpi == 0 {
            return false;
        }

        match self {
            Self::List(values) => values.contains(&dpi),
            Self::Range(range) => range.contains(dpi),
            Self::Ranges(ranges) => ranges.iter().any(|range| range.contains(dpi)),
        }
    }

    pub fn min(&self) -> Option<u16> {
        match self {
            Self::List(values) => values.iter().copied().min(),
            Self::Range(range) => range.is_valid().then_some(range.min),
            Self::Ranges(ranges) => ranges
                .iter()
                .filter(|range| range.is_valid())
                .map(|range| range.min)
                .min(),
        }
    }

    pub fn max(&self) -> Option<u16> {
        match self {
            Self::List(values) => values.iter().copied().max(),
            Self::Range(range) => range.is_valid().then_some(range.max),
            Self::Ranges(ranges) => ranges
                .iter()
                .filter(|range| range.is_valid())
                .map(|range| range.max)
                .max(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum DpiStorage {
    Host,
    OnboardMemory {
        active_profile: u16,
        profile_count: u8,
    },
    DeviceMemoryOnly,
}

impl DpiStorage {
    pub const fn takes_changes(self) -> bool {
        matches!(self, Self::Host | Self::DeviceMemoryOnly)
    }

    pub const fn writes_lasting_memory(self) -> bool {
        matches!(self, Self::DeviceMemoryOnly)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Confirmation {
    Confirmed,
    Unconfirmed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum ProfileControl {
    Host,
    Onboard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum WriteTarget {
    Volatile,
    DeviceMemory,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct DpiState {
    pub current: u16,
    pub current_known: bool,
    pub current_y: Option<u16>,
    pub default: Option<u16>,
    pub supported: DpiChoices,
    pub max_steps: u8,
    pub writes_to: WriteTarget,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ReportRateState {
    pub current_hz: u16,
    pub current_known: bool,
    pub supported_hz: Vec<u16>,
    pub writes_to: WriteTarget,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum BatteryLevel {
    Critical,
    Low,
    Good,
    Full,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum BatteryState {
    Discharging,
    Charging,
    Full,
    Fault,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum BatterySource {
    Status,
    Voltage,
    Unified,
    Direct,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Battery {
    pub percent: Option<u8>,
    pub level: Option<BatteryLevel>,
    pub state: BatteryState,
    pub millivolts: Option<u16>,
    pub source: BatterySource,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Mouse {
    pub address: MouseAddress,
    pub identity: MouseIdentity,
    pub name: String,
    pub transport: Transport,
    pub storage: DpiStorage,
    pub dpi: Option<DpiState>,
    pub report_rate: Option<ReportRateState>,
    pub battery: Option<Battery>,
}

impl Mouse {
    pub fn stable_id(&self) -> Option<String> {
        self.identity.stable_key()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct UnsupportedMouse {
    pub name: String,
    pub vendor: u16,
    pub product: u16,
    pub transport: Transport,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum ListedMouse {
    Supported(Mouse),
    Unsupported(UnsupportedMouse),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct DpiApplied {
    pub current: u16,
    pub writes_to: WriteTarget,
    pub confirmation: Confirmation,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct StepsApplied {
    pub current: u16,
    pub steps: Vec<u16>,
    pub active: usize,
    pub writes_to: WriteTarget,
    pub confirmation: Confirmation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ReportRateApplied {
    pub current_hz: u16,
    pub writes_to: WriteTarget,
    pub confirmation: Confirmation,
}
