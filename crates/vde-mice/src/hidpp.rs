use std::time::{Duration, Instant};

use crate::{
    error::{Error, Result},
    line::Line,
    types::{
        Battery, BatteryLevel, BatterySource, BatteryState, Confirmation, DpiApplied, DpiChoices,
        DpiRange, DpiState, DpiStorage, MOST_STEPS, Mouse, MouseAddress, MouseIdentity,
        ProfileControl, ReportRateApplied, ReportRateState, StepsApplied, Transport, WriteTarget,
    },
};

pub const REPORT_SHORT: u8 = 0x10;
pub const REPORT_LONG: u8 = 0x11;
pub const REPORT_VERY_LONG: u8 = 0x12;

pub const SHORT_LEN: usize = 7;
pub const LONG_LEN: usize = 20;
pub const VERY_LONG_LEN: usize = 64;

pub const FEATURE_ROOT: u16 = 0x0000;
pub const FEATURE_DEVICE_FW_INFO: u16 = 0x0003;
pub const FEATURE_DEVICE_NAME: u16 = 0x0005;
pub const FEATURE_BATTERY_STATUS: u16 = 0x1000;
pub const FEATURE_BATTERY_VOLTAGE: u16 = 0x1001;
pub const FEATURE_UNIFIED_BATTERY: u16 = 0x1004;
pub const FEATURE_ADJUSTABLE_DPI: u16 = 0x2201;
pub const FEATURE_EXTENDED_ADJUSTABLE_DPI: u16 = 0x2202;
pub const FEATURE_REPORT_RATE: u16 = 0x8060;
pub const FEATURE_EXTENDED_REPORT_RATE: u16 = 0x8061;
pub const FEATURE_ONBOARD_PROFILES: u16 = 0x8100;

const HIDPP10_ERROR: u8 = 0x8f;
const HIDPP20_ERROR: u8 = 0xff;

const HIDPP10_ERR_CONNECT_FAIL: u8 = 0x04;
const HIDPP10_ERR_BUSY: u8 = 0x07;
const HIDPP10_ERR_UNKNOWN_DEVICE: u8 = 0x08;
const HIDPP10_ERR_RESOURCE_ERROR: u8 = 0x09;

const HIDPP20_ERR_INVALID_ARGUMENT: u8 = 0x02;
const HIDPP20_ERR_OUT_OF_RANGE: u8 = 0x03;
const HIDPP20_ERR_NOT_ALLOWED: u8 = 0x05;
const HIDPP20_ERR_BUSY: u8 = 0x08;
const HIDPP20_ERR_UNSUPPORTED: u8 = 0x09;

const STEP_MARKER: u16 = 0xe000;
const MODE_ONBOARD: u8 = 0x01;
const MODE_HOST: u8 = 0x02;

const DEVICE_TYPE_MOUSE: u8 = 3;
const DEVICE_TYPE_TRACKBALL: u8 = 5;

const MOST_DISCARDED_REPORTS: usize = 64;
const MOST_NAME_LENGTH: usize = 128;
const MOST_NAME_CHUNKS: usize = 64;
const MOST_SENSORS: u8 = 8;
const MOST_DPI_PAGES: u8 = 16;
const MOST_DPI_ENTRIES: usize = 256;

const DEFAULT_TIMEOUT: Duration = Duration::from_millis(500);

const EXTENDED_RATES_HZ: [u16; 7] = [125, 250, 500, 1000, 2000, 4000, 8000];
const LEGACY_RATES_HZ: [u16; 8] = [1000, 500, 333, 250, 200, 166, 143, 125];

pub struct Session<'a, L: Line + ?Sized> {
    line: &'a mut L,
    supports_short: bool,
    supports_long: bool,
    sw_id: u8,
    ping: u8,
    timeout: Duration,
}

#[derive(Clone, Copy, Debug)]
struct FeatureMap {
    fw_info: Option<u8>,
    device_name: Option<u8>,
    dpi: Option<u8>,
    dpi_extended: Option<u8>,
    report_rate: Option<u8>,
    report_rate_extended: Option<u8>,
    battery_unified: Option<u8>,
    battery_status: Option<u8>,
    battery_voltage: Option<u8>,
    onboard_profiles: Option<u8>,
}

#[derive(Clone, Copy, Debug)]
struct ExtendedDpiSnapshot {
    current_x: u16,
    default_x: Option<u16>,
    current_y: u16,
    lod: u8,
}

impl<'a, L: Line + ?Sized> Session<'a, L> {
    pub fn new(line: &'a mut L, supports_short: bool, supports_long: bool) -> Self {
        Self {
            line,
            supports_short,
            supports_long,
            sw_id: 1,
            ping: 0x5a,
            timeout: DEFAULT_TIMEOUT,
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    fn next_sw_id(&mut self) -> u8 {
        let current = self.sw_id;

        self.sw_id = if self.sw_id >= 15 { 1 } else { self.sw_id + 1 };
        current
    }

    fn next_ping(&mut self) -> u8 {
        let current = self.ping;

        self.ping = self.ping.wrapping_add(17);

        if self.ping == 0 {
            self.ping = 1;
        }

        current
    }

    pub fn call(
        &mut self,
        device_index: u8,
        feature_index: u8,
        function: u8,
        params: &[u8],
    ) -> Result<Vec<u8>> {
        if function > 15 || params.len() > LONG_LEN - 4 {
            return Err(Error::BadAnswer);
        }

        let sw_id = self.next_sw_id();
        let function_and_sw = (function << 4) | (sw_id & 0x0f);
        let report = self.encode_request(device_index, feature_index, function_and_sw, params)?;

        self.line.send(&report)?;

        let deadline = Instant::now() + self.timeout;
        let mut discarded = 0;

        loop {
            let reply = self.line.recv(deadline)?;

            if let Some(outcome) = match_reply(&reply, device_index, feature_index, function_and_sw)
            {
                return outcome;
            }

            discarded += 1;

            if discarded > MOST_DISCARDED_REPORTS {
                return Err(Error::Flooded);
            }
        }
    }

    fn encode_request(
        &self,
        device_index: u8,
        feature_index: u8,
        function_and_sw: u8,
        params: &[u8],
    ) -> Result<Vec<u8>> {
        let use_short = params.len() <= SHORT_LEN - 4 && self.supports_short && !self.supports_long;

        if use_short {
            let mut report = vec![0_u8; SHORT_LEN];

            report[0] = REPORT_SHORT;
            report[1] = device_index;
            report[2] = feature_index;
            report[3] = function_and_sw;
            report[4..4 + params.len()].copy_from_slice(params);
            Ok(report)
        } else if self.supports_long {
            let mut report = vec![0_u8; LONG_LEN];

            report[0] = REPORT_LONG;
            report[1] = device_index;
            report[2] = feature_index;
            report[3] = function_and_sw;
            report[4..4 + params.len()].copy_from_slice(params);
            Ok(report)
        } else {
            Err(Error::NotSupported)
        }
    }

    pub fn protocol_version(&mut self, device_index: u8) -> Result<(u8, u8)> {
        let ping = self.next_ping();
        let reply = self.call(device_index, 0x00, 0x01, &[0x00, 0x00, ping])?;

        if reply.len() < 3 || reply[2] != ping {
            return Err(Error::BadAnswer);
        }

        let (major, minor) = (reply[0], reply[1]);

        if major < 2 {
            return Err(Error::UnsupportedProtocol { major, minor });
        }

        Ok((major, minor))
    }

    pub fn find_feature(&mut self, device_index: u8, feature_id: u16) -> Result<Option<u8>> {
        let [hi, lo] = feature_id.to_be_bytes();

        let reply = self.call(device_index, 0x00, 0x00, &[hi, lo])?;
        let Some(&index) = reply.first() else {
            return Err(Error::BadAnswer);
        };

        Ok((index != 0).then_some(index))
    }

    fn discover_features(&mut self, device_index: u8) -> Result<FeatureMap> {
        let _ = self.protocol_version(device_index)?;

        Ok(FeatureMap {
            fw_info: self.find_feature(device_index, FEATURE_DEVICE_FW_INFO)?,
            device_name: self.find_feature(device_index, FEATURE_DEVICE_NAME)?,
            dpi_extended: self.find_feature(device_index, FEATURE_EXTENDED_ADJUSTABLE_DPI)?,
            dpi: self.find_feature(device_index, FEATURE_ADJUSTABLE_DPI)?,
            report_rate_extended: self.find_feature(device_index, FEATURE_EXTENDED_REPORT_RATE)?,
            report_rate: self.find_feature(device_index, FEATURE_REPORT_RATE)?,
            battery_unified: self.find_feature(device_index, FEATURE_UNIFIED_BATTERY)?,
            battery_status: self.find_feature(device_index, FEATURE_BATTERY_STATUS)?,
            battery_voltage: self.find_feature(device_index, FEATURE_BATTERY_VOLTAGE)?,
            onboard_profiles: self.find_feature(device_index, FEATURE_ONBOARD_PROFILES)?,
        })
    }

    pub fn read_mouse(
        &mut self,
        address: MouseAddress,
        vendor: u16,
        product: u16,
        fallback_name: &str,
        fallback_serial: Option<String>,
        transport: Transport,
    ) -> Result<Mouse> {
        let device_index = address.slot.wire_index().ok_or(Error::NotADevice)?;
        let features = self.discover_features(device_index)?;

        let (device_name, device_type) =
            self.read_name_and_type(device_index, features.device_name)?;

        ensure_mouse_device(
            device_type,
            features.dpi.is_some() || features.dpi_extended.is_some(),
        )?;

        let unit_id = self.read_unit_id(device_index, features.fw_info)?;
        let storage = self.read_storage(device_index, features.onboard_profiles)?;
        let dpi = self.read_dpi(device_index, features)?;
        let report_rate = self.read_report_rate(device_index, features, transport)?;
        let battery = self.read_battery(device_index, features)?;

        let name = device_name
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| sanitize_name(fallback_name));

        Ok(Mouse {
            address,
            identity: MouseIdentity {
                vendor,
                product,
                unit_id,
                serial: fallback_serial,
            },
            name,
            transport,
            storage,
            dpi,
            report_rate,
            battery,
        })
    }

    pub fn set_dpi(&mut self, address: &MouseAddress, dpi: u16) -> Result<DpiApplied> {
        let device_index = address.slot.wire_index().ok_or(Error::NotADevice)?;
        let features = self.discover_features(device_index)?;

        let (_, device_type) = self.read_name_and_type(device_index, features.device_name)?;

        ensure_mouse_device(
            device_type,
            features.dpi.is_some() || features.dpi_extended.is_some(),
        )?;
        ensure_host_storage(self.read_storage(device_index, features.onboard_profiles)?)?;

        let state = self
            .read_dpi(device_index, features)?
            .ok_or(Error::FeatureNotSupported)?;

        if !state.supported.contains(dpi) {
            return Err(Error::OutOfRange { dpi });
        }

        let read_back = self.write_and_confirm_dpi(device_index, features, dpi)?;

        Ok(DpiApplied {
            current: read_back,
            writes_to: WriteTarget::Volatile,
            confirmation: Confirmation::Confirmed,
        })
    }

    pub fn set_steps(
        &mut self,
        address: &MouseAddress,
        steps: &[u16],
        active: usize,
    ) -> Result<StepsApplied> {
        validate_steps_shape(steps, active)?;

        let device_index = address.slot.wire_index().ok_or(Error::NotADevice)?;
        let features = self.discover_features(device_index)?;

        let (_, device_type) = self.read_name_and_type(device_index, features.device_name)?;

        ensure_mouse_device(
            device_type,
            features.dpi.is_some() || features.dpi_extended.is_some(),
        )?;
        ensure_host_storage(self.read_storage(device_index, features.onboard_profiles)?)?;

        let state = self
            .read_dpi(device_index, features)?
            .ok_or(Error::FeatureNotSupported)?;

        for &step in steps {
            if !state.supported.contains(step) {
                return Err(Error::OutOfRange { dpi: step });
            }
        }

        let wanted = steps[active];
        let read_back = self.write_and_confirm_dpi(device_index, features, wanted)?;

        Ok(StepsApplied {
            current: read_back,
            steps: steps.to_vec(),
            active,
            writes_to: WriteTarget::Volatile,
            confirmation: Confirmation::Confirmed,
        })
    }

    pub fn set_report_rate(
        &mut self,
        address: &MouseAddress,
        hz: u16,
        transport: Transport,
    ) -> Result<ReportRateApplied> {
        let device_index = address.slot.wire_index().ok_or(Error::NotADevice)?;
        let features = self.discover_features(device_index)?;

        let (_, device_type) = self.read_name_and_type(device_index, features.device_name)?;

        ensure_mouse_device(
            device_type,
            features.dpi.is_some() || features.dpi_extended.is_some(),
        )?;
        ensure_host_storage(self.read_storage(device_index, features.onboard_profiles)?)?;

        let state = self
            .read_report_rate(device_index, features, transport)?
            .ok_or(Error::FeatureNotSupported)?;

        if !state.supported_hz.contains(&hz) {
            return Err(Error::NotARate { hz });
        }

        let read_back = if let Some(index) = features.report_rate_extended {
            let rate_index = EXTENDED_RATES_HZ
                .iter()
                .position(|&candidate| candidate == hz)
                .ok_or(Error::NotARate { hz })?;
            let connection = connection_type_byte(transport);

            let _ = self.call(device_index, index, 0x03, &[rate_index as u8])?;
            self.read_extended_report_rate_current(device_index, index, connection)?
        } else if let Some(index) = features.report_rate {
            let ms = LEGACY_RATES_HZ
                .iter()
                .position(|&candidate| candidate == hz)
                .map(|position| (position + 1) as u8)
                .ok_or(Error::NotARate { hz })?;

            let _ = self.call(device_index, index, 0x02, &[ms])?;
            self.read_legacy_report_rate_current(device_index, index)?
        } else {
            return Err(Error::FeatureNotSupported);
        };

        if read_back != hz {
            return Err(Error::NotConfirmed {
                asked: hz,
                read_back,
            });
        }

        Ok(ReportRateApplied {
            current_hz: read_back,
            writes_to: WriteTarget::Volatile,
            confirmation: Confirmation::Confirmed,
        })
    }

    pub fn set_profile_control(
        &mut self,
        address: &MouseAddress,
        control: ProfileControl,
    ) -> Result<DpiStorage> {
        let device_index = address.slot.wire_index().ok_or(Error::NotADevice)?;
        let features = self.discover_features(device_index)?;

        let (_, device_type) = self.read_name_and_type(device_index, features.device_name)?;

        ensure_mouse_device(
            device_type,
            features.dpi.is_some() || features.dpi_extended.is_some(),
        )?;

        let index = features
            .onboard_profiles
            .ok_or(Error::FeatureNotSupported)?;
        let mode_byte = match control {
            ProfileControl::Onboard => MODE_ONBOARD,
            ProfileControl::Host => MODE_HOST,
        };

        let _ = self.call(device_index, index, 0x01, &[mode_byte])?;

        let storage = self.read_storage(device_index, Some(index))?;
        let matches = matches!(
            (control, storage),
            (ProfileControl::Host, DpiStorage::Host)
                | (ProfileControl::Onboard, DpiStorage::OnboardMemory { .. })
        );

        if !matches {
            return Err(Error::BadAnswer);
        }

        Ok(storage)
    }

    fn write_and_confirm_dpi(
        &mut self,
        device_index: u8,
        features: FeatureMap,
        dpi: u16,
    ) -> Result<u16> {
        let read_back = if let Some(index) = features.dpi_extended {
            let before = self.read_extended_dpi_snapshot(device_index, index, 0)?;
            let [hi, lo] = dpi.to_be_bytes();

            let _ = self.call(device_index, index, 0x06, &[0, hi, lo, hi, lo, before.lod])?;
            let after = self.read_extended_dpi_snapshot(device_index, index, 0)?;

            after.current_x
        } else if let Some(index) = features.dpi {
            let [hi, lo] = dpi.to_be_bytes();

            let _ = self.call(device_index, index, 0x03, &[0, hi, lo])?;
            let (after, _) = self.read_basic_dpi_current(device_index, index, 0)?;

            after
        } else {
            return Err(Error::FeatureNotSupported);
        };

        if read_back != dpi {
            return Err(Error::NotConfirmed {
                asked: dpi,
                read_back,
            });
        }

        Ok(read_back)
    }

    fn read_unit_id(&mut self, device_index: u8, feature: Option<u8>) -> Result<Option<u32>> {
        let Some(index) = feature else {
            return Ok(None);
        };
        let reply = self.call(device_index, index, 0x00, &[])?;

        if reply.len() < 5 {
            return Err(Error::BadAnswer);
        }

        let unit = u32::from_be_bytes([reply[1], reply[2], reply[3], reply[4]]);

        Ok((unit != 0).then_some(unit))
    }

    fn read_name_and_type(
        &mut self,
        device_index: u8,
        feature: Option<u8>,
    ) -> Result<(Option<String>, Option<u8>)> {
        let Some(index) = feature else {
            return Ok((None, None));
        };
        let count_reply = self.call(device_index, index, 0x00, &[])?;
        let Some(&declared_length) = count_reply.first() else {
            return Err(Error::BadAnswer);
        };
        let length = usize::from(declared_length);

        if length > MOST_NAME_LENGTH {
            return Err(Error::BadAnswer);
        }

        let mut bytes = Vec::with_capacity(length);
        let mut chunks = 0;

        while bytes.len() < length {
            if chunks >= MOST_NAME_CHUNKS {
                return Err(Error::BadAnswer);
            }

            let offset = u8::try_from(bytes.len()).map_err(|_| Error::BadAnswer)?;
            let chunk = self.call(device_index, index, 0x01, &[offset])?;

            if chunk.is_empty() {
                return Err(Error::BadAnswer);
            }

            let take = (length - bytes.len()).min(chunk.len());

            bytes.extend_from_slice(&chunk[..take]);
            chunks += 1;
        }

        let type_reply = self.call(device_index, index, 0x02, &[])?;
        let device_type = type_reply.first().copied();
        let name = String::from_utf8_lossy(&bytes);

        Ok((Some(sanitize_name(&name)), device_type))
    }

    fn read_storage(&mut self, device_index: u8, feature: Option<u8>) -> Result<DpiStorage> {
        let Some(index) = feature else {
            return Ok(DpiStorage::Host);
        };
        let desc = self.call(device_index, index, 0x00, &[])?;

        if desc.len() < 4 {
            return Err(Error::BadAnswer);
        }

        let profile_count = desc[3];
        let mode_reply = self.call(device_index, index, 0x02, &[])?;
        let Some(&mode) = mode_reply.first() else {
            return Err(Error::BadAnswer);
        };

        match mode {
            MODE_HOST => Ok(DpiStorage::Host),

            MODE_ONBOARD => {
                let current_reply = self.call(device_index, index, 0x04, &[])?;

                if current_reply.len() < 2 {
                    return Err(Error::BadAnswer);
                }

                let active_profile = u16::from_be_bytes([current_reply[0], current_reply[1]]);

                Ok(DpiStorage::OnboardMemory {
                    active_profile,
                    profile_count,
                })
            }

            _ => Err(Error::BadAnswer),
        }
    }

    fn read_dpi(&mut self, device_index: u8, features: FeatureMap) -> Result<Option<DpiState>> {
        if let Some(index) = features.dpi_extended {
            return self.read_extended_dpi(device_index, index).map(Some);
        }

        if let Some(index) = features.dpi {
            return self.read_basic_dpi(device_index, index).map(Some);
        }

        Ok(None)
    }

    fn read_basic_dpi(&mut self, device_index: u8, index: u8) -> Result<DpiState> {
        let count_reply = self.call(device_index, index, 0x00, &[])?;
        let count = count_reply.first().copied().unwrap_or(0);

        if count == 0 || count > MOST_SENSORS {
            return Err(Error::BadAnswer);
        }

        let list_reply = self.call(device_index, index, 0x01, &[0])?;

        if list_reply.len() < 3 || list_reply[0] != 0 {
            return Err(Error::BadAnswer);
        }

        let raw_entries = parse_be16_entries(&list_reply[1..]);
        let supported = parse_dpi_entries(&raw_entries)?;
        let (current, default) = self.read_basic_dpi_current(device_index, index, 0)?;

        Ok(DpiState {
            current,
            current_known: true,
            current_y: None,
            default,
            supported,
            max_steps: MOST_STEPS as u8,
            writes_to: WriteTarget::Volatile,
        })
    }

    fn read_basic_dpi_current(
        &mut self,
        device_index: u8,
        index: u8,
        sensor: u8,
    ) -> Result<(u16, Option<u16>)> {
        let reply = self.call(device_index, index, 0x02, &[sensor])?;

        if reply.len() < 3 || reply[0] != sensor {
            return Err(Error::BadAnswer);
        }

        let current = u16::from_be_bytes([reply[1], reply[2]]);

        if current == 0 {
            return Err(Error::BadAnswer);
        }

        let default = reply
            .get(3..5)
            .map(|bytes| u16::from_be_bytes([bytes[0], bytes[1]]))
            .filter(|&value| value > 0);

        Ok((current, default))
    }

    fn read_extended_dpi(&mut self, device_index: u8, index: u8) -> Result<DpiState> {
        let count_reply = self.call(device_index, index, 0x00, &[])?;
        let count = count_reply.first().copied().unwrap_or(0);

        if count == 0 || count > MOST_SENSORS {
            return Err(Error::BadAnswer);
        }

        let mut entries = Vec::new();
        let mut terminated = false;

        for page in 0..MOST_DPI_PAGES {
            let reply = self.call(device_index, index, 0x02, &[0, 0, page])?;

            if reply.len() < 3 {
                return Err(Error::BadAnswer);
            }

            let mut saw_zero = false;
            let mut page_count = 0;

            for &pair in reply[1..].as_chunks::<2>().0 {
                let value = u16::from_be_bytes([pair[0], pair[1]]);

                if value == 0 {
                    saw_zero = true;
                    break;
                }

                if entries.len() >= MOST_DPI_ENTRIES {
                    return Err(Error::BadAnswer);
                }

                entries.push(value);
                page_count += 1;
            }

            if saw_zero || page_count == 0 {
                terminated = true;
                break;
            }
        }

        if !terminated {
            return Err(Error::BadAnswer);
        }

        let supported = parse_dpi_entries(&entries)?;
        let snapshot = self.read_extended_dpi_snapshot(device_index, index, 0)?;

        Ok(DpiState {
            current: snapshot.current_x,
            current_known: true,
            current_y: (snapshot.current_y > 0 && snapshot.current_y != snapshot.current_x)
                .then_some(snapshot.current_y),
            default: snapshot.default_x,
            supported,
            max_steps: MOST_STEPS as u8,
            writes_to: WriteTarget::Volatile,
        })
    }

    fn read_extended_dpi_snapshot(
        &mut self,
        device_index: u8,
        index: u8,
        sensor: u8,
    ) -> Result<ExtendedDpiSnapshot> {
        let reply = self.call(device_index, index, 0x05, &[sensor])?;

        if reply.len() < 10 || reply[0] != sensor {
            return Err(Error::BadAnswer);
        }

        let current_x = u16::from_be_bytes([reply[1], reply[2]]);
        let default_x = u16::from_be_bytes([reply[3], reply[4]]);
        let current_y = u16::from_be_bytes([reply[5], reply[6]]);
        let lod = reply[9];

        if current_x == 0 {
            return Err(Error::BadAnswer);
        }

        Ok(ExtendedDpiSnapshot {
            current_x,
            default_x: (default_x > 0).then_some(default_x),
            current_y,
            lod,
        })
    }

    fn read_report_rate(
        &mut self,
        device_index: u8,
        features: FeatureMap,
        transport: Transport,
    ) -> Result<Option<ReportRateState>> {
        if let Some(index) = features.report_rate_extended {
            let connection = connection_type_byte(transport);
            let list_reply = self.call(device_index, index, 0x01, &[])?;

            if list_reply.len() < 2 {
                return Err(Error::BadAnswer);
            }

            let mask = u16::from_be_bytes([list_reply[0], list_reply[1]]);
            let supported_hz = decode_extended_rates(mask);

            if supported_hz.is_empty() {
                return Err(Error::BadAnswer);
            }

            let current_hz =
                self.read_extended_report_rate_current(device_index, index, connection)?;

            return Ok(Some(ReportRateState {
                current_hz,
                current_known: true,
                supported_hz,
                writes_to: WriteTarget::Volatile,
            }));
        }

        if let Some(index) = features.report_rate {
            let list_reply = self.call(device_index, index, 0x00, &[])?;
            let Some(&mask) = list_reply.first() else {
                return Err(Error::BadAnswer);
            };
            let supported_hz = decode_legacy_rates(mask);

            if supported_hz.is_empty() {
                return Err(Error::BadAnswer);
            }

            let current_hz = self.read_legacy_report_rate_current(device_index, index)?;

            return Ok(Some(ReportRateState {
                current_hz,
                current_known: true,
                supported_hz,
                writes_to: WriteTarget::Volatile,
            }));
        }

        Ok(None)
    }

    fn read_legacy_report_rate_current(&mut self, device_index: u8, index: u8) -> Result<u16> {
        let reply = self.call(device_index, index, 0x01, &[])?;
        let Some(&ms) = reply.first() else {
            return Err(Error::BadAnswer);
        };

        if !(1..=8).contains(&ms) {
            return Err(Error::BadAnswer);
        }

        Ok(LEGACY_RATES_HZ[usize::from(ms - 1)])
    }

    fn read_extended_report_rate_current(
        &mut self,
        device_index: u8,
        index: u8,
        connection: u8,
    ) -> Result<u16> {
        let reply = self.call(device_index, index, 0x02, &[connection])?;
        let Some(&rate_index) = reply.first() else {
            return Err(Error::BadAnswer);
        };

        EXTENDED_RATES_HZ
            .get(usize::from(rate_index))
            .copied()
            .ok_or(Error::BadAnswer)
    }

    fn read_battery(&mut self, device_index: u8, features: FeatureMap) -> Result<Option<Battery>> {
        if let Some(index) = features.battery_unified {
            let caps = self.call(device_index, index, 0x00, &[])?;

            if caps.len() < 2 {
                return Err(Error::BadAnswer);
            }

            let status = self.call(device_index, index, 0x01, &[])?;

            if status.len() < 3 {
                return Err(Error::BadAnswer);
            }

            return parse_unified_battery(caps[1], status[0], status[1], status[2]).map(Some);
        }

        if let Some(index) = features.battery_status {
            let reply = self.call(device_index, index, 0x00, &[])?;

            if reply.len() < 3 {
                return Err(Error::BadAnswer);
            }

            return parse_status_battery(reply[0], reply[2]).map(Some);
        }

        if let Some(index) = features.battery_voltage {
            let reply = self.call(device_index, index, 0x00, &[])?;

            if reply.len() < 3 {
                return Err(Error::BadAnswer);
            }

            let millivolts = u16::from_be_bytes([reply[0], reply[1]]);

            return parse_voltage_battery(millivolts, reply[2]).map(Some);
        }

        Ok(None)
    }
}

fn match_reply(
    reply: &[u8],
    device_index: u8,
    feature_index: u8,
    function_and_sw: u8,
) -> Option<Result<Vec<u8>>> {
    let expected_len = match reply.first().copied()? {
        REPORT_SHORT => SHORT_LEN,
        REPORT_LONG => LONG_LEN,
        REPORT_VERY_LONG => VERY_LONG_LEN,
        _ => return None,
    };

    if reply.len() < expected_len {
        return Some(Err(Error::BadAnswer));
    }

    if reply[1] != device_index {
        return None;
    }

    if reply[2] == HIDPP10_ERROR {
        if reply[3] != feature_index || reply[4] != function_and_sw {
            return None;
        }

        let code = reply[5];

        return Some(Err(match code {
            HIDPP10_ERR_UNKNOWN_DEVICE => Error::NotFound,

            HIDPP10_ERR_CONNECT_FAIL | HIDPP10_ERR_BUSY | HIDPP10_ERR_RESOURCE_ERROR => {
                Error::Asleep
            }

            _ => Error::ProtocolError { code },
        }));
    }

    if reply[2] == HIDPP20_ERROR {
        if reply[3] != feature_index || reply[4] != function_and_sw {
            return None;
        }

        let code = reply[5];

        return Some(Err(match code {
            HIDPP20_ERR_BUSY => Error::Asleep,
            HIDPP20_ERR_UNSUPPORTED => Error::FeatureNotSupported,
            HIDPP20_ERR_NOT_ALLOWED => Error::HeldByMouse,

            HIDPP20_ERR_INVALID_ARGUMENT | HIDPP20_ERR_OUT_OF_RANGE => {
                Error::ProtocolError { code }
            }

            _ => Error::ProtocolError { code },
        }));
    }

    if reply[2] == feature_index && reply[3] == function_and_sw {
        return Some(Ok(reply[4..expected_len].to_vec()));
    }

    None
}

fn ensure_mouse_device(device_type: Option<u8>, has_dpi: bool) -> Result<()> {
    match device_type {
        Some(DEVICE_TYPE_MOUSE | DEVICE_TYPE_TRACKBALL) => Ok(()),
        Some(_) => Err(Error::NotAMouse),
        None if has_dpi => Ok(()),
        None => Err(Error::NotAMouse),
    }
}

const fn ensure_host_storage(storage: DpiStorage) -> Result<()> {
    match storage {
        DpiStorage::Host | DpiStorage::DeviceMemoryOnly => Ok(()),
        DpiStorage::OnboardMemory { .. } => Err(Error::HeldByMouse),
    }
}

pub fn validate_steps_shape(steps: &[u16], active: usize) -> Result<()> {
    if steps.is_empty() || steps.len() > MOST_STEPS || active >= steps.len() {
        return Err(Error::InvalidSteps);
    }

    for (index, &step) in steps.iter().enumerate() {
        if step == 0 || steps[..index].contains(&step) {
            return Err(Error::InvalidSteps);
        }
    }

    Ok(())
}

fn parse_be16_entries(bytes: &[u8]) -> Vec<u16> {
    let mut entries = Vec::new();

    for &pair in bytes.as_chunks::<2>().0 {
        let value = u16::from_be_bytes([pair[0], pair[1]]);

        if value == 0 {
            break;
        }

        entries.push(value);
    }

    entries
}

pub fn parse_dpi_entries(entries: &[u16]) -> Result<DpiChoices> {
    if entries.is_empty() || entries.len() > MOST_DPI_ENTRIES {
        return Err(Error::BadAnswer);
    }

    if entries.iter().any(|&value| value >= STEP_MARKER) {
        let mut ranges = Vec::new();
        let mut index = 0;

        while index < entries.len() {
            if index + 2 >= entries.len() {
                return Err(Error::BadAnswer);
            }

            let min = entries[index];
            let step_raw = entries[index + 1];
            let max = entries[index + 2];

            if min == 0 || min >= STEP_MARKER || step_raw < STEP_MARKER || max >= STEP_MARKER {
                return Err(Error::BadAnswer);
            }

            let step = step_raw - STEP_MARKER;
            let range = DpiRange { min, max, step };

            if !range.is_valid() {
                return Err(Error::BadAnswer);
            }

            ranges.push(range);
            index += 3;
        }

        return match ranges.as_slice() {
            [single] => Ok(DpiChoices::Range(*single)),
            _ => Ok(DpiChoices::Ranges(ranges)),
        };
    }

    let mut list: Vec<u16> = entries.iter().copied().filter(|&value| value > 0).collect();

    list.sort_unstable();
    list.dedup();

    if list.is_empty() {
        return Err(Error::BadAnswer);
    }

    Ok(DpiChoices::List(list))
}

fn decode_legacy_rates(mask: u8) -> Vec<u16> {
    let mut rates: Vec<u16> = (0..8)
        .filter(|bit| mask & (1 << bit) != 0)
        .map(|bit| LEGACY_RATES_HZ[bit])
        .collect();

    rates.sort_unstable();
    rates
}

fn decode_extended_rates(mask: u16) -> Vec<u16> {
    EXTENDED_RATES_HZ
        .iter()
        .enumerate()
        .filter(|(bit, _)| mask & (1 << bit) != 0)
        .map(|(_, &hz)| hz)
        .collect()
}

const fn connection_type_byte(transport: Transport) -> u8 {
    match transport {
        Transport::Usb => 0x00,
        Transport::Bluetooth | Transport::Receiver(_) => 0x01,
    }
}

fn parse_status_battery(discharge_level: u8, status: u8) -> Result<Battery> {
    if discharge_level > 100 {
        return Err(Error::BadAnswer);
    }

    let state = match status {
        0 => BatteryState::Discharging,
        1 | 2 | 4 => BatteryState::Charging,
        3 => BatteryState::Full,
        5..=7 => BatteryState::Fault,
        _ => BatteryState::Unknown,
    };
    let percent = (discharge_level > 0).then_some(discharge_level);

    Ok(Battery {
        percent,
        level: percent.map(level_from_percent),
        state,
        millivolts: None,
        source: BatterySource::Status,
    })
}

fn parse_unified_battery(
    capability_flags: u8,
    soc_percent: u8,
    level_bits: u8,
    charging_status: u8,
) -> Result<Battery> {
    if soc_percent > 100 {
        return Err(Error::BadAnswer);
    }

    let reports_exact = capability_flags & 0x02 != 0;
    let level = match level_bits {
        bits if bits & 0x08 != 0 => Some(BatteryLevel::Full),
        bits if bits & 0x04 != 0 => Some(BatteryLevel::Good),
        bits if bits & 0x02 != 0 => Some(BatteryLevel::Low),
        bits if bits & 0x01 != 0 => Some(BatteryLevel::Critical),
        _ => None,
    };
    let percent = if reports_exact || soc_percent > 0 {
        Some(soc_percent)
    } else {
        None
    };
    let state = match charging_status {
        0 => BatteryState::Discharging,
        1 | 2 => BatteryState::Charging,
        3 => BatteryState::Full,
        4 => BatteryState::Fault,
        _ => BatteryState::Unknown,
    };

    Ok(Battery {
        percent,
        level: level.or_else(|| percent.map(level_from_percent)),
        state,
        millivolts: None,
        source: BatterySource::Unified,
    })
}

fn parse_voltage_battery(millivolts: u16, flags: u8) -> Result<Battery> {
    if millivolts == 0 {
        return Err(Error::BadAnswer);
    }

    let state = if flags & 0x80 != 0 {
        match flags & 0x07 {
            3 => BatteryState::Full,
            4 => BatteryState::Fault,
            _ => BatteryState::Charging,
        }
    } else {
        BatteryState::Discharging
    };
    let percent = estimate_lipo_percent(millivolts);

    Ok(Battery {
        percent,
        level: percent.map(level_from_percent),
        state,
        millivolts: Some(millivolts),
        source: BatterySource::Voltage,
    })
}

fn estimate_lipo_percent(millivolts: u16) -> Option<u8> {
    const CURVE: [(u16, u8); 11] = [
        (3500, 0),
        (3650, 10),
        (3720, 20),
        (3760, 30),
        (3800, 40),
        (3840, 50),
        (3890, 60),
        (3950, 70),
        (4020, 80),
        (4100, 90),
        (4186, 100),
    ];

    if !(2000..=5500).contains(&millivolts) {
        return None;
    }

    if millivolts <= CURVE[0].0 {
        return Some(0);
    }

    for window in CURVE.windows(2) {
        let [(low_mv, low_pct), (high_mv, high_pct)] = [window[0], window[1]];

        if millivolts <= high_mv {
            let span_mv = u32::from(high_mv - low_mv);
            let span_pct = u32::from(high_pct - low_pct);
            let offset = u32::from(millivolts - low_mv);

            let interpolated = u32::from(low_pct) + (offset * span_pct) / span_mv;

            return Some(interpolated.min(100) as u8);
        }
    }

    Some(100)
}

const fn level_from_percent(percent: u8) -> BatteryLevel {
    match percent {
        0..=10 => BatteryLevel::Critical,
        11..=30 => BatteryLevel::Low,
        31..=89 => BatteryLevel::Good,
        _ => BatteryLevel::Full,
    }
}

fn sanitize_name(raw: &str) -> String {
    raw.trim_end_matches('\0')
        .chars()
        .filter(|character| !character.is_control())
        .take(MOST_NAME_LENGTH)
        .collect::<String>()
        .trim()
        .to_owned()
}
