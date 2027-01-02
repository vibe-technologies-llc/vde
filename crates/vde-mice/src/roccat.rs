use std::time::{Duration, Instant};

use crate::{
    error::{Error, Result},
    hidpp::validate_steps_shape,
    line::Line,
    sysfs::SysfsNode,
    types::{
        Confirmation, DpiApplied, DpiChoices, DpiRange, DpiState, DpiStorage, Mouse, MouseAddress,
        MouseIdentity, ROCCAT_VENDOR_ID, ReportRateApplied, ReportRateState, StepsApplied,
        Transport, WriteTarget,
    },
};

pub const REPORT_ID_CONTROL: u8 = 4;
pub const REPORT_ID_PROFILE: u8 = 5;
pub const REPORT_ID_SETTINGS: u8 = 6;
pub const REPORT_ID_KEY_MAPPING: u8 = 7;

pub const CONTROL_REPORT_LEN: usize = 3;
pub const PROFILE_REPORT_LEN: usize = 3;
pub const SETTINGS_LEN_XTD: usize = 43;
pub const SETTINGS_LEN_PURE: usize = 31;
pub const SETTINGS_LEN_EMP: usize = 41;

pub const MAX_STEPS: u8 = 5;
const MAX_PROFILES: u8 = 5;
const CONFIG_SETTINGS: u8 = 0x80;
const MAGIC_EMP_SETTINGS: u8 = 0x29;

const READY_OK: u8 = 0x01;
const READY_ERROR: u8 = 0x02;
const READY_BUSY: u8 = 0x03;
const READY_WAIT: u8 = 0x00;

const MAX_READY_RETRIES: usize = 10;
const READY_PAUSE: Duration = Duration::from_millis(10);
const BUSY_PAUSE: Duration = Duration::from_millis(100);
const READY_DEADLINE: Duration = Duration::from_millis(2000);

const PAGE_VENDOR: u16 = 0xff00;
const REPORT_RATES: &[u16] = &[125, 250, 500, 1000];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    KoneXtd,
    KonePure,
    KoneEmp,
}

impl Variant {
    pub const fn settings_len(self) -> usize {
        match self {
            Self::KoneXtd => SETTINGS_LEN_XTD,
            Self::KonePure => SETTINGS_LEN_PURE,
            Self::KoneEmp => SETTINGS_LEN_EMP,
        }
    }

    pub const fn has_checksum(self) -> bool {
        match self {
            Self::KoneXtd | Self::KoneEmp => true,
            Self::KonePure => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Model {
    pub vendor: u16,
    pub product: u16,
    pub name: &'static str,
    pub interface: u8,
    pub usage_page: u16,
    pub variant: Variant,
    pub dpi_min: u16,
    pub dpi_max: u16,
    pub dpi_step: u16,
    pub max_steps: u8,
    pub report_rates: &'static [u16],
}

impl Model {
    pub const fn dpi_range(&self) -> DpiRange {
        DpiRange {
            min: self.dpi_min,
            max: self.dpi_max,
            step: self.dpi_step,
        }
    }
}

pub const MODELS: &[Model] = &[
    Model {
        vendor: ROCCAT_VENDOR_ID,
        product: 0x2dbe,
        name: "Roccat Kone Pure",
        interface: 0,
        usage_page: PAGE_VENDOR,
        variant: Variant::KonePure,
        dpi_min: 200,
        dpi_max: 5000,
        dpi_step: 50,
        max_steps: MAX_STEPS,
        report_rates: REPORT_RATES,
    },
    Model {
        vendor: ROCCAT_VENDOR_ID,
        product: 0x2dc2,
        name: "Roccat Kone Pure",
        interface: 0,
        usage_page: PAGE_VENDOR,
        variant: Variant::KonePure,
        dpi_min: 200,
        dpi_max: 5000,
        dpi_step: 50,
        max_steps: MAX_STEPS,
        report_rates: REPORT_RATES,
    },
    Model {
        vendor: ROCCAT_VENDOR_ID,
        product: 0x2dcb,
        name: "Roccat Kone Pure",
        interface: 0,
        usage_page: PAGE_VENDOR,
        variant: Variant::KonePure,
        dpi_min: 200,
        dpi_max: 5000,
        dpi_step: 50,
        max_steps: MAX_STEPS,
        report_rates: REPORT_RATES,
    },
    Model {
        vendor: ROCCAT_VENDOR_ID,
        product: 0x2e22,
        name: "Roccat Kone XTD",
        interface: 0,
        usage_page: PAGE_VENDOR,
        variant: Variant::KoneXtd,
        dpi_min: 200,
        dpi_max: 8200,
        dpi_step: 50,
        max_steps: MAX_STEPS,
        report_rates: REPORT_RATES,
    },
    Model {
        vendor: ROCCAT_VENDOR_ID,
        product: 0x2e24,
        name: "Roccat Kone EMP",
        interface: 0,
        usage_page: PAGE_VENDOR,
        variant: Variant::KoneEmp,
        dpi_min: 100,
        dpi_max: 12_000,
        dpi_step: 100,
        max_steps: MAX_STEPS,
        report_rates: REPORT_RATES,
    },
];

pub fn lookup(vendor: u16, product: u16) -> Option<&'static Model> {
    MODELS
        .iter()
        .find(|model| model.vendor == vendor && model.product == product)
}

pub fn match_node(node: &SysfsNode) -> Option<&'static Model> {
    let model = lookup(node.vendor, node.product)?;

    if node.descriptor.has_keyboard {
        return None;
    }

    if node.interface_number() != Some(model.interface) {
        return None;
    }

    if !node.descriptor.has_vendor_page
        || !node.descriptor.has_report_id(REPORT_ID_SETTINGS)
        || !node.descriptor.has_report_id(REPORT_ID_KEY_MAPPING)
    {
        return None;
    }

    Some(model)
}

pub fn compute_checksum(report: &[u8]) -> u16 {
    if report.len() < 3 {
        return 0;
    }

    report[..report.len() - 2]
        .iter()
        .fold(0_u16, |acc, &byte| acc.wrapping_add(u16::from(byte)))
}

struct ParsedSettings {
    raw: Vec<u8>,
    profile: u8,
    dpi_mask: u8,
    x_steps: [u16; 5],
    y_steps: [u16; 5],
    active_slot: usize,
    report_rate: u16,
}

impl ParsedSettings {
    fn enabled_steps(&self) -> (Vec<u16>, Option<usize>) {
        let mut steps = Vec::new();
        let mut active_pos = None;

        for slot in 0..usize::from(MAX_STEPS) {
            if self.dpi_mask & (1 << slot) == 0 {
                continue;
            }

            if slot == self.active_slot {
                active_pos = Some(steps.len());
            }

            steps.push(self.x_steps[slot]);
        }

        (steps, active_pos)
    }

    fn current_dpi(&self) -> u16 {
        self.x_steps[self.active_slot]
    }

    fn current_y(&self) -> Option<u16> {
        let x = self.x_steps[self.active_slot];
        let y = self.y_steps[self.active_slot];

        (y > 0 && y != x).then_some(y)
    }
}

pub struct Session<'a, L: Line + ?Sized> {
    line: &'a mut L,
    model: &'static Model,
}

impl<'a, L: Line + ?Sized> Session<'a, L> {
    pub fn new(line: &'a mut L, model: &'static Model) -> Self {
        Self { line, model }
    }

    pub fn read_mouse(
        &mut self,
        address: MouseAddress,
        fallback_serial: Option<String>,
        transport: Transport,
    ) -> Result<Mouse> {
        let profile = self.read_active_profile()?;
        let settings = self.read_settings(profile)?;

        Ok(Mouse {
            address,
            identity: MouseIdentity {
                vendor: self.model.vendor,
                product: self.model.product,
                unit_id: None,
                serial: fallback_serial,
            },
            name: self.model.name.to_owned(),
            transport,
            storage: DpiStorage::DeviceMemoryOnly,
            dpi: Some(DpiState {
                current: settings.current_dpi(),
                current_known: true,
                current_y: settings.current_y(),
                default: None,
                supported: DpiChoices::Range(self.model.dpi_range()),
                max_steps: self.model.max_steps,
                writes_to: WriteTarget::DeviceMemory,
            }),
            report_rate: Some(ReportRateState {
                current_hz: settings.report_rate,
                current_known: true,
                supported_hz: self.model.report_rates.to_vec(),
                writes_to: WriteTarget::DeviceMemory,
            }),
            battery: None,
        })
    }

    pub fn set_dpi(&mut self, dpi: u16) -> Result<DpiApplied> {
        if !self.model.dpi_range().contains(dpi) {
            return Err(Error::OutOfRange { dpi });
        }

        let encoded = encode_dpi(self.model.variant, dpi).ok_or(Error::OutOfRange { dpi })?;
        let profile = self.read_active_profile()?;
        let mut settings = self.read_settings(profile)?;

        set_slot_dpi(
            self.model.variant,
            &mut settings.raw,
            settings.active_slot,
            encoded,
        );
        self.write_settings(settings.profile, &mut settings.raw)?;

        let after = self.read_settings(profile)?;

        if after.current_dpi() != dpi {
            return Err(Error::NotConfirmed {
                asked: dpi,
                read_back: after.current_dpi(),
            });
        }

        Ok(DpiApplied {
            current: after.current_dpi(),
            writes_to: WriteTarget::DeviceMemory,
            confirmation: Confirmation::Confirmed,
        })
    }

    pub fn set_steps(&mut self, steps: &[u16], active: usize) -> Result<StepsApplied> {
        validate_steps_shape(steps, active)?;

        if steps.len() > usize::from(self.model.max_steps) {
            return Err(Error::InvalidSteps);
        }

        let range = self.model.dpi_range();
        let mut encoded = Vec::with_capacity(steps.len());

        for &dpi in steps {
            if !range.contains(dpi) {
                return Err(Error::OutOfRange { dpi });
            }

            encoded.push(encode_dpi(self.model.variant, dpi).ok_or(Error::OutOfRange { dpi })?);
        }

        let profile = self.read_active_profile()?;
        let mut settings = self.read_settings(profile)?;
        let mut mask = 0_u8;

        for (slot, &raw) in encoded.iter().enumerate() {
            set_slot_dpi(self.model.variant, &mut settings.raw, slot, raw);
            mask |= 1 << slot;
        }

        settings.raw[6] = mask;
        set_active_slot(self.model.variant, &mut settings.raw, active as u8);

        self.write_settings(settings.profile, &mut settings.raw)?;

        let after = self.read_settings(profile)?;
        let (read_steps, read_active) = after.enabled_steps();

        if read_steps != steps || read_active != Some(active) {
            return Err(Error::NotConfirmed {
                asked: steps[active],
                read_back: after.current_dpi(),
            });
        }

        Ok(StepsApplied {
            current: after.current_dpi(),
            steps: read_steps,
            active,
            writes_to: WriteTarget::DeviceMemory,
            confirmation: Confirmation::Confirmed,
        })
    }

    pub fn set_report_rate(&mut self, hz: u16) -> Result<ReportRateApplied> {
        let rate_index = REPORT_RATES
            .iter()
            .position(|&candidate| candidate == hz)
            .map(|index| index as u8)
            .ok_or(Error::NotARate { hz })?;
        let profile = self.read_active_profile()?;
        let mut settings = self.read_settings(profile)?;

        set_rate_byte(self.model.variant, &mut settings.raw, rate_index);
        self.write_settings(settings.profile, &mut settings.raw)?;

        let after = self.read_settings(profile)?;

        if after.report_rate != hz {
            return Err(Error::NotConfirmed {
                asked: hz,
                read_back: after.report_rate,
            });
        }

        Ok(ReportRateApplied {
            current_hz: after.report_rate,
            writes_to: WriteTarget::DeviceMemory,
            confirmation: Confirmation::Confirmed,
        })
    }

    fn read_active_profile(&mut self) -> Result<u8> {
        let reply = self
            .line
            .get_feature(REPORT_ID_PROFILE, PROFILE_REPORT_LEN)?;

        if reply.len() != PROFILE_REPORT_LEN || reply[0] != REPORT_ID_PROFILE {
            return Err(Error::BadAnswer);
        }

        let profile = reply[2];

        if profile >= MAX_PROFILES {
            return Err(Error::BadAnswer);
        }

        Ok(profile)
    }

    fn select_settings(&mut self, profile: u8) -> Result<()> {
        let request = [REPORT_ID_CONTROL, profile, CONFIG_SETTINGS];

        self.line.send_feature(&request)?;
        self.wait_ready()
    }

    fn wait_ready(&mut self) -> Result<()> {
        let deadline = Instant::now() + READY_DEADLINE;
        let mut saw_busy = false;

        self.line.pause(READY_PAUSE);

        for _ in 0..MAX_READY_RETRIES {
            if Instant::now() >= deadline {
                return Err(Error::NoAnswerInTime);
            }

            let reply = self
                .line
                .get_feature(REPORT_ID_CONTROL, CONTROL_REPORT_LEN)?;

            if reply.len() != CONTROL_REPORT_LEN || reply[0] != REPORT_ID_CONTROL {
                return Err(Error::BadAnswer);
            }

            match reply[1] {
                READY_OK => return Ok(()),
                READY_ERROR => return Err(Error::ProtocolError { code: READY_ERROR }),

                READY_BUSY => {
                    saw_busy = true;
                    self.line.pause(BUSY_PAUSE);
                }

                READY_WAIT => {
                    self.line.pause(READY_PAUSE);
                }

                _ => return Err(Error::BadAnswer),
            }
        }

        if saw_busy {
            Err(Error::Busy)
        } else {
            Err(Error::NoAnswerInTime)
        }
    }

    fn read_settings(&mut self, profile: u8) -> Result<ParsedSettings> {
        self.select_settings(profile)?;

        let expected_len = self.model.variant.settings_len();
        let reply = self.line.get_feature(REPORT_ID_SETTINGS, expected_len)?;

        if reply.len() != expected_len || reply[0] != REPORT_ID_SETTINGS {
            return Err(Error::BadAnswer);
        }

        if self.model.variant.has_checksum() {
            let expected = compute_checksum(&reply);
            let given = u16::from_le_bytes([reply[expected_len - 2], reply[expected_len - 1]]);

            if expected != given {
                return Err(Error::BadAnswer);
            }
        }

        let dpi_mask = reply[6];
        let (x_raw, y_raw, active_raw, rate_raw) = match self.model.variant {
            Variant::KoneXtd | Variant::KonePure => (
                [reply[7], reply[8], reply[9], reply[10], reply[11]],
                [reply[13], reply[14], reply[15], reply[16], reply[17]],
                reply[12],
                reply[19],
            ),

            Variant::KoneEmp => (
                [reply[7], reply[8], reply[9], reply[10], reply[11]],
                [reply[12], reply[13], reply[14], reply[15], reply[16]],
                reply[17],
                reply[18],
            ),
        };

        let active_slot = usize::from(active_raw);

        if active_slot >= usize::from(MAX_STEPS) || dpi_mask & (1 << active_slot) == 0 {
            return Err(Error::BadAnswer);
        }

        let report_rate = REPORT_RATES
            .get(usize::from(rate_raw))
            .copied()
            .ok_or(Error::BadAnswer)?;
        let mut x_steps = [0_u16; 5];
        let mut y_steps = [0_u16; 5];
        let range = self.model.dpi_range();

        for slot in 0..5 {
            if dpi_mask & (1 << slot) == 0 {
                continue;
            }

            let x = decode_dpi(self.model.variant, x_raw[slot]);
            let y = decode_dpi(self.model.variant, y_raw[slot]);

            if !range.contains(x) || !range.contains(y) {
                return Err(Error::BadAnswer);
            }

            x_steps[slot] = x;
            y_steps[slot] = y;
        }

        Ok(ParsedSettings {
            raw: reply,
            profile,
            dpi_mask,
            x_steps,
            y_steps,
            active_slot,
            report_rate,
        })
    }

    fn write_settings(&mut self, profile: u8, raw: &mut [u8]) -> Result<()> {
        raw[0] = REPORT_ID_SETTINGS;
        raw[2] = profile;

        if self.model.variant == Variant::KoneEmp {
            raw[1] = MAGIC_EMP_SETTINGS;
        }

        if self.model.variant.has_checksum() {
            let sum = compute_checksum(raw);
            let [lo, hi] = sum.to_le_bytes();
            let len = raw.len();

            raw[len - 2] = lo;
            raw[len - 1] = hi;
        }

        self.line.send_feature(raw)?;
        self.wait_ready()
    }
}

const fn decode_dpi(variant: Variant, raw: u8) -> u16 {
    match variant {
        Variant::KoneXtd | Variant::KonePure => (raw as u16).saturating_mul(50),
        Variant::KoneEmp => (raw as u16).saturating_mul(100).saturating_add(100),
    }
}

const fn encode_dpi(variant: Variant, dpi: u16) -> Option<u8> {
    match variant {
        Variant::KoneXtd | Variant::KonePure => {
            if !dpi.is_multiple_of(50) {
                return None;
            }

            let raw = dpi / 50;

            if raw > u8::MAX as u16 {
                None
            } else {
                Some(raw as u8)
            }
        }

        Variant::KoneEmp => {
            if dpi < 100 || !dpi.is_multiple_of(100) {
                return None;
            }

            let raw = (dpi - 100) / 100;

            if raw > u8::MAX as u16 {
                None
            } else {
                Some(raw as u8)
            }
        }
    }
}

fn set_slot_dpi(variant: Variant, raw: &mut [u8], slot: usize, encoded: u8) {
    match variant {
        Variant::KoneXtd | Variant::KonePure => {
            raw[7 + slot] = encoded;
            raw[13 + slot] = encoded;
        }

        Variant::KoneEmp => {
            raw[7 + slot] = encoded;
            raw[12 + slot] = encoded;
        }
    }
}

fn set_active_slot(variant: Variant, raw: &mut [u8], slot: u8) {
    match variant {
        Variant::KoneXtd | Variant::KonePure => raw[12] = slot,
        Variant::KoneEmp => raw[17] = slot,
    }
}

fn set_rate_byte(variant: Variant, raw: &mut [u8], rate_index: u8) {
    match variant {
        Variant::KoneXtd | Variant::KonePure => raw[19] = rate_index,
        Variant::KoneEmp => raw[18] = rate_index,
    }
}
