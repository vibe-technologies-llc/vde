use std::{
    collections::{BTreeMap, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};

use parking_lot::Mutex;

use crate::{
    descriptor::DescriptorSummary,
    error::{Error, Result},
    hidpp::{
        FEATURE_ADJUSTABLE_DPI, FEATURE_BATTERY_STATUS, FEATURE_BATTERY_VOLTAGE,
        FEATURE_DEVICE_FW_INFO, FEATURE_DEVICE_NAME, FEATURE_EXTENDED_ADJUSTABLE_DPI,
        FEATURE_EXTENDED_REPORT_RATE, FEATURE_ONBOARD_PROFILES, FEATURE_REPORT_RATE,
        FEATURE_UNIFIED_BATTERY, LONG_LEN, REPORT_LONG, REPORT_SHORT, SHORT_LEN,
    },
    line::Line,
    razer, roccat, sinowealth, steelseries,
    sysfs::{Devices, SysfsNode},
    types::{DEVICE_DIRECT, DpiChoices, LOGITECH_VENDOR_ID},
};

pub const HIDPP_DESCRIPTOR: DescriptorSummary = DescriptorSummary {
    hidpp_short: true,
    hidpp_long: true,
    hidpp_very_long: false,
    has_mouse: false,
    has_keyboard: false,
    has_vendor_page: true,
    usage_pages: [0xff00, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    usage_page_count: 1,
    report_ids: [0; 16],
    report_id_count: 0,
};

pub const MOUSE_ONLY_DESCRIPTOR: DescriptorSummary = DescriptorSummary {
    hidpp_short: false,
    hidpp_long: false,
    hidpp_very_long: false,
    has_mouse: true,
    has_keyboard: false,
    has_vendor_page: false,
    usage_pages: [0x0001, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    usage_page_count: 1,
    report_ids: [0; 16],
    report_id_count: 0,
};

pub const KEYBOARD_ONLY_DESCRIPTOR: DescriptorSummary = DescriptorSummary {
    hidpp_short: false,
    hidpp_long: false,
    hidpp_very_long: false,
    has_mouse: false,
    has_keyboard: true,
    has_vendor_page: false,
    usage_pages: [0x0001, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    usage_page_count: 1,
    report_ids: [0; 16],
    report_id_count: 0,
};

#[derive(Clone, Debug)]
pub enum FakeDpi {
    Basic {
        choices: DpiChoices,
        current: u16,
        default: u16,
    },
    Extended {
        choices: DpiChoices,
        current_x: u16,
        current_y: u16,
        default_x: u16,
        lod: u8,
        endless_pages: bool,
    },
}

#[derive(Clone, Debug)]
pub enum FakeRate {
    Legacy { mask: u8, current_ms: u8 },
    Extended { mask: u16, current_index: u8 },
}

#[derive(Clone, Debug)]
pub enum FakeBattery {
    Status {
        level: u8,
        next_level: u8,
        status: u8,
    },
    Voltage {
        millivolts: u16,
        flags: u8,
    },
    Unified {
        capabilities: u8,
        soc: u8,
        level_bits: u8,
        status: u8,
    },
}

#[derive(Clone, Debug)]
pub struct FakeOnboard {
    pub profile_count: u8,
    pub mode: u8,
    pub active_profile: u16,
}

#[derive(Clone, Debug)]
pub struct FakeDevice {
    pub protocol_major: u8,
    pub protocol_minor: u8,
    pub device_type: u8,
    pub name: String,
    pub unit_id: u32,
    pub dpi: Option<FakeDpi>,
    pub report_rate: Option<FakeRate>,
    pub battery: Option<FakeBattery>,
    pub onboard: Option<FakeOnboard>,
    pub asleep: bool,
    pub ignore_dpi_writes: bool,
    pub ignore_rate_writes: bool,
    pub declared_name_len_override: Option<u8>,
    pub raw_dpi_entries_override: Option<Vec<u16>>,
}

impl FakeDevice {
    pub fn mouse(name: &str, unit_id: u32) -> Self {
        Self {
            protocol_major: 4,
            protocol_minor: 5,
            device_type: 3,
            name: name.to_owned(),
            unit_id,
            dpi: Some(FakeDpi::Basic {
                choices: DpiChoices::List(vec![400, 800, 1600, 3200]),
                current: 800,
                default: 800,
            }),
            report_rate: Some(FakeRate::Legacy {
                mask: 0x8b,
                current_ms: 1,
            }),
            battery: Some(FakeBattery::Unified {
                capabilities: 0x03,
                soc: 85,
                level_bits: 0x04,
                status: 0,
            }),
            onboard: None,
            asleep: false,
            ignore_dpi_writes: false,
            ignore_rate_writes: false,
            declared_name_len_override: None,
            raw_dpi_entries_override: None,
        }
    }

    pub fn keyboard(name: &str, unit_id: u32) -> Self {
        Self {
            protocol_major: 4,
            protocol_minor: 5,
            device_type: 0,
            name: name.to_owned(),
            unit_id,
            dpi: None,
            report_rate: None,
            battery: Some(FakeBattery::Unified {
                capabilities: 0x03,
                soc: 90,
                level_bits: 0x08,
                status: 0,
            }),
            onboard: None,
            asleep: false,
            ignore_dpi_writes: false,
            ignore_rate_writes: false,
            declared_name_len_override: None,
            raw_dpi_entries_override: None,
        }
    }

    fn feature_table(&self) -> Vec<(u16, u8)> {
        let mut table = Vec::new();
        let mut next = 1_u8;

        let mut add = |id: u16| {
            table.push((id, next));
            next += 1;
        };

        add(FEATURE_DEVICE_FW_INFO);
        add(FEATURE_DEVICE_NAME);

        match &self.dpi {
            Some(FakeDpi::Basic { .. }) => add(FEATURE_ADJUSTABLE_DPI),
            Some(FakeDpi::Extended { .. }) => add(FEATURE_EXTENDED_ADJUSTABLE_DPI),
            None => {}
        }

        match &self.report_rate {
            Some(FakeRate::Legacy { .. }) => add(FEATURE_REPORT_RATE),
            Some(FakeRate::Extended { .. }) => add(FEATURE_EXTENDED_REPORT_RATE),
            None => {}
        }

        match &self.battery {
            Some(FakeBattery::Status { .. }) => add(FEATURE_BATTERY_STATUS),
            Some(FakeBattery::Voltage { .. }) => add(FEATURE_BATTERY_VOLTAGE),
            Some(FakeBattery::Unified { .. }) => add(FEATURE_UNIFIED_BATTERY),
            None => {}
        }

        if self.onboard.is_some() {
            add(FEATURE_ONBOARD_PROFILES);
        }

        table
    }

    fn feature_index(&self, id: u16) -> u8 {
        self.feature_table()
            .into_iter()
            .find_map(|(feature_id, index)| (feature_id == id).then_some(index))
            .unwrap_or(0)
    }

    fn feature_id(&self, index: u8) -> Option<u16> {
        self.feature_table()
            .into_iter()
            .find_map(|(feature_id, idx)| (idx == index).then_some(feature_id))
    }

    fn handle(&mut self, dev_idx: u8, feat_idx: u8, fn_sw: u8, params: &[u8]) -> Vec<u8> {
        if self.asleep {
            return hidpp10_error(dev_idx, feat_idx, fn_sw, 0x09);
        }

        let function = fn_sw >> 4;

        if feat_idx == 0 {
            return match function {
                0 => {
                    let wanted = u16::from_be_bytes([params[0], params[1]]);
                    let index = self.feature_index(wanted);

                    long_reply(dev_idx, feat_idx, fn_sw, &[index, 0, 0])
                }

                1 => {
                    let ping = params.get(2).copied().unwrap_or(0);

                    long_reply(
                        dev_idx,
                        feat_idx,
                        fn_sw,
                        &[self.protocol_major, self.protocol_minor, ping],
                    )
                }

                _ => hidpp20_error(dev_idx, feat_idx, fn_sw, 0x07),
            };
        }

        let Some(feature_id) = self.feature_id(feat_idx) else {
            return hidpp20_error(dev_idx, feat_idx, fn_sw, 0x06);
        };

        match feature_id {
            FEATURE_DEVICE_FW_INFO => {
                if function == 0 {
                    let unit = self.unit_id.to_be_bytes();

                    long_reply(
                        dev_idx,
                        feat_idx,
                        fn_sw,
                        &[1, unit[0], unit[1], unit[2], unit[3], 0, 0],
                    )
                } else {
                    hidpp20_error(dev_idx, feat_idx, fn_sw, 0x07)
                }
            }

            FEATURE_DEVICE_NAME => match function {
                0 => {
                    let len = self
                        .declared_name_len_override
                        .unwrap_or(self.name.len() as u8);

                    long_reply(dev_idx, feat_idx, fn_sw, &[len])
                }

                1 => {
                    let offset = usize::from(params[0]);
                    let bytes = self.name.as_bytes();

                    let slice = bytes.get(offset..).unwrap_or(&[]);
                    let chunk = &slice[..slice.len().min(LONG_LEN - 4)];

                    long_reply(dev_idx, feat_idx, fn_sw, chunk)
                }

                2 => long_reply(dev_idx, feat_idx, fn_sw, &[self.device_type]),
                _ => hidpp20_error(dev_idx, feat_idx, fn_sw, 0x07),
            },

            FEATURE_ADJUSTABLE_DPI => {
                self.handle_basic_dpi(dev_idx, feat_idx, fn_sw, function, params)
            }

            FEATURE_EXTENDED_ADJUSTABLE_DPI => {
                self.handle_extended_dpi(dev_idx, feat_idx, fn_sw, function, params)
            }

            FEATURE_REPORT_RATE => {
                self.handle_legacy_rate(dev_idx, feat_idx, fn_sw, function, params)
            }

            FEATURE_EXTENDED_REPORT_RATE => {
                self.handle_extended_rate(dev_idx, feat_idx, fn_sw, function, params)
            }

            FEATURE_BATTERY_STATUS => match (&self.battery, function) {
                (
                    Some(FakeBattery::Status {
                        level,
                        next_level,
                        status,
                    }),
                    0,
                ) => long_reply(dev_idx, feat_idx, fn_sw, &[*level, *next_level, *status]),
                _ => hidpp20_error(dev_idx, feat_idx, fn_sw, 0x07),
            },

            FEATURE_BATTERY_VOLTAGE => match (&self.battery, function) {
                (Some(FakeBattery::Voltage { millivolts, flags }), 0) => {
                    let [hi, lo] = millivolts.to_be_bytes();

                    long_reply(dev_idx, feat_idx, fn_sw, &[hi, lo, *flags])
                }

                _ => hidpp20_error(dev_idx, feat_idx, fn_sw, 0x07),
            },

            FEATURE_UNIFIED_BATTERY => match (&self.battery, function) {
                (Some(FakeBattery::Unified { capabilities, .. }), 0) => {
                    long_reply(dev_idx, feat_idx, fn_sw, &[0x0f, *capabilities])
                }

                (
                    Some(FakeBattery::Unified {
                        soc,
                        level_bits,
                        status,
                        ..
                    }),
                    1,
                ) => long_reply(dev_idx, feat_idx, fn_sw, &[*soc, *level_bits, *status, 0]),
                _ => hidpp20_error(dev_idx, feat_idx, fn_sw, 0x07),
            },

            FEATURE_ONBOARD_PROFILES => {
                self.handle_onboard(dev_idx, feat_idx, fn_sw, function, params)
            }

            _ => hidpp20_error(dev_idx, feat_idx, fn_sw, 0x06),
        }
    }

    fn handle_basic_dpi(
        &mut self,
        dev_idx: u8,
        feat_idx: u8,
        fn_sw: u8,
        function: u8,
        params: &[u8],
    ) -> Vec<u8> {
        let raw_override = self.raw_dpi_entries_override.clone();
        let ignore_writes = self.ignore_dpi_writes;
        let Some(FakeDpi::Basic {
            choices,
            current,
            default,
        }) = &mut self.dpi
        else {
            return hidpp20_error(dev_idx, feat_idx, fn_sw, 0x09);
        };

        match function {
            0 => long_reply(dev_idx, feat_idx, fn_sw, &[1]),

            1 => {
                let entries = raw_override.unwrap_or_else(|| encode_dpi_choices(choices));
                let mut payload = vec![params[0]];

                for entry in entries.into_iter().take(7) {
                    payload.extend_from_slice(&entry.to_be_bytes());
                }

                long_reply(dev_idx, feat_idx, fn_sw, &payload)
            }

            2 => {
                let [cur_hi, cur_lo] = current.to_be_bytes();
                let [def_hi, def_lo] = default.to_be_bytes();

                long_reply(
                    dev_idx,
                    feat_idx,
                    fn_sw,
                    &[0, cur_hi, cur_lo, def_hi, def_lo],
                )
            }

            3 => {
                let wanted = u16::from_be_bytes([params[1], params[2]]);

                if !ignore_writes {
                    *current = wanted;
                }

                long_reply(dev_idx, feat_idx, fn_sw, &[0, params[1], params[2]])
            }

            _ => hidpp20_error(dev_idx, feat_idx, fn_sw, 0x07),
        }
    }

    fn handle_extended_dpi(
        &mut self,
        dev_idx: u8,
        feat_idx: u8,
        fn_sw: u8,
        function: u8,
        params: &[u8],
    ) -> Vec<u8> {
        let raw_override = self.raw_dpi_entries_override.clone();
        let ignore_writes = self.ignore_dpi_writes;
        let Some(FakeDpi::Extended {
            choices,
            current_x,
            current_y,
            default_x,
            lod,
            endless_pages,
        }) = &mut self.dpi
        else {
            return hidpp20_error(dev_idx, feat_idx, fn_sw, 0x09);
        };

        match function {
            0 => long_reply(dev_idx, feat_idx, fn_sw, &[1]),
            1 => long_reply(dev_idx, feat_idx, fn_sw, &[params[0], 0x03]),

            2 => {
                let page = usize::from(params[2]);

                if *endless_pages {
                    let mut payload = vec![0];

                    for _ in 0..7 {
                        payload.extend_from_slice(&800_u16.to_be_bytes());
                    }

                    return long_reply(dev_idx, feat_idx, fn_sw, &payload);
                }

                let entries = raw_override.unwrap_or_else(|| encode_dpi_choices(choices));
                let start = page * 7;
                let mut payload = vec![0];

                if start < entries.len() {
                    let end = (start + 7).min(entries.len());

                    for &entry in &entries[start..end] {
                        payload.extend_from_slice(&entry.to_be_bytes());
                    }
                }

                long_reply(dev_idx, feat_idx, fn_sw, &payload)
            }

            5 => {
                let [cx_hi, cx_lo] = current_x.to_be_bytes();
                let [dx_hi, dx_lo] = default_x.to_be_bytes();
                let [cy_hi, cy_lo] = current_y.to_be_bytes();

                long_reply(
                    dev_idx,
                    feat_idx,
                    fn_sw,
                    &[
                        0, cx_hi, cx_lo, dx_hi, dx_lo, cy_hi, cy_lo, dx_hi, dx_lo, *lod,
                    ],
                )
            }

            6 => {
                let wanted_x = u16::from_be_bytes([params[1], params[2]]);
                let wanted_y = u16::from_be_bytes([params[3], params[4]]);
                let wanted_lod = params[5];

                if !ignore_writes {
                    *current_x = wanted_x;
                    *current_y = wanted_y;
                    *lod = wanted_lod;
                }

                long_reply(dev_idx, feat_idx, fn_sw, &params[..6])
            }

            _ => hidpp20_error(dev_idx, feat_idx, fn_sw, 0x07),
        }
    }

    fn handle_legacy_rate(
        &mut self,
        dev_idx: u8,
        feat_idx: u8,
        fn_sw: u8,
        function: u8,
        params: &[u8],
    ) -> Vec<u8> {
        let ignore_writes = self.ignore_rate_writes;
        let Some(FakeRate::Legacy { mask, current_ms }) = &mut self.report_rate else {
            return hidpp20_error(dev_idx, feat_idx, fn_sw, 0x09);
        };

        match function {
            0 => long_reply(dev_idx, feat_idx, fn_sw, &[*mask]),
            1 => long_reply(dev_idx, feat_idx, fn_sw, &[*current_ms]),

            2 => {
                if !ignore_writes {
                    *current_ms = params[0];
                }

                long_reply(dev_idx, feat_idx, fn_sw, &[])
            }

            _ => hidpp20_error(dev_idx, feat_idx, fn_sw, 0x07),
        }
    }

    fn handle_extended_rate(
        &mut self,
        dev_idx: u8,
        feat_idx: u8,
        fn_sw: u8,
        function: u8,
        params: &[u8],
    ) -> Vec<u8> {
        let ignore_writes = self.ignore_rate_writes;
        let Some(FakeRate::Extended {
            mask,
            current_index,
        }) = &mut self.report_rate
        else {
            return hidpp20_error(dev_idx, feat_idx, fn_sw, 0x09);
        };

        match function {
            0 | 1 => {
                let [hi, lo] = mask.to_be_bytes();

                long_reply(dev_idx, feat_idx, fn_sw, &[hi, lo])
            }

            2 => long_reply(dev_idx, feat_idx, fn_sw, &[*current_index]),

            3 => {
                if !ignore_writes {
                    *current_index = params[0];
                }

                long_reply(dev_idx, feat_idx, fn_sw, &[])
            }

            _ => hidpp20_error(dev_idx, feat_idx, fn_sw, 0x07),
        }
    }

    fn handle_onboard(
        &mut self,
        dev_idx: u8,
        feat_idx: u8,
        fn_sw: u8,
        function: u8,
        params: &[u8],
    ) -> Vec<u8> {
        let Some(onboard) = &mut self.onboard else {
            return hidpp20_error(dev_idx, feat_idx, fn_sw, 0x09);
        };

        match function {
            0 => long_reply(
                dev_idx,
                feat_idx,
                fn_sw,
                &[1, 2, 1, onboard.profile_count, 0, 5, 4, 0x01, 0x00],
            ),

            1 => {
                onboard.mode = params[0];
                long_reply(dev_idx, feat_idx, fn_sw, &[])
            }

            2 => long_reply(dev_idx, feat_idx, fn_sw, &[onboard.mode]),

            4 => {
                let [hi, lo] = onboard.active_profile.to_be_bytes();

                long_reply(dev_idx, feat_idx, fn_sw, &[hi, lo])
            }

            _ => hidpp20_error(dev_idx, feat_idx, fn_sw, 0x07),
        }
    }
}

pub fn encode_dpi_choices(choices: &DpiChoices) -> Vec<u16> {
    match choices {
        DpiChoices::List(values) => values.clone(),
        DpiChoices::Range(range) => vec![range.min, 0xe000 | range.step, range.max],
        DpiChoices::Ranges(ranges) => ranges
            .iter()
            .flat_map(|range| [range.min, 0xe000 | range.step, range.max])
            .collect(),
    }
}

pub fn long_reply(dev_idx: u8, feat_idx: u8, fn_sw: u8, params: &[u8]) -> Vec<u8> {
    let mut report = vec![0_u8; LONG_LEN];

    report[0] = REPORT_LONG;
    report[1] = dev_idx;
    report[2] = feat_idx;
    report[3] = fn_sw;

    let copy_len = params.len().min(LONG_LEN - 4);

    report[4..4 + copy_len].copy_from_slice(&params[..copy_len]);
    report
}

pub fn short_reply(dev_idx: u8, feat_idx: u8, fn_sw: u8, params: &[u8]) -> Vec<u8> {
    let mut report = vec![0_u8; SHORT_LEN];

    report[0] = REPORT_SHORT;
    report[1] = dev_idx;
    report[2] = feat_idx;
    report[3] = fn_sw;

    let copy_len = params.len().min(SHORT_LEN - 4);

    report[4..4 + copy_len].copy_from_slice(&params[..copy_len]);
    report
}

pub fn hidpp10_error(dev_idx: u8, feat_idx: u8, fn_sw: u8, code: u8) -> Vec<u8> {
    short_reply(dev_idx, 0x8f, feat_idx, &[fn_sw, code, 0])
}

pub fn hidpp20_error(dev_idx: u8, feat_idx: u8, fn_sw: u8, code: u8) -> Vec<u8> {
    long_reply(dev_idx, 0xff, feat_idx, &[fn_sw, code])
}

#[derive(Default)]
pub struct FakeBusState {
    pub slots: BTreeMap<u8, FakeDevice>,
    pub queued_before_next_reply: VecDeque<Vec<u8>>,
    pub fail_after_sends: Option<usize>,
    pub sends: usize,
    pub sent: Vec<Vec<u8>>,
    pub force_short_garbage: bool,
    pub flood_count: usize,
    pub silent: bool,
}

#[derive(Clone, Default)]
pub struct FakeLine {
    pub state: Arc<Mutex<FakeBusState>>,
}

impl FakeLine {
    pub fn with_direct(device: FakeDevice) -> Self {
        let mut slots = BTreeMap::new();

        slots.insert(DEVICE_DIRECT, device);

        Self {
            state: Arc::new(Mutex::new(FakeBusState {
                slots,
                ..FakeBusState::default()
            })),
        }
    }

    pub fn with_receiver(slots: BTreeMap<u8, FakeDevice>) -> Self {
        Self {
            state: Arc::new(Mutex::new(FakeBusState {
                slots,
                ..FakeBusState::default()
            })),
        }
    }
}

impl Line for FakeLine {
    fn send(&mut self, report: &[u8]) -> Result<()> {
        let mut state = self.state.lock();

        if state
            .fail_after_sends
            .is_some_and(|limit| state.sends >= limit)
        {
            return Err(Error::Gone);
        }

        state.sends += 1;
        state.sent.push(report.to_vec());

        if state.silent {
            return Ok(());
        }

        if state.force_short_garbage {
            state
                .queued_before_next_reply
                .push_back(vec![REPORT_LONG, 0xff, 0x00]);
            return Ok(());
        }

        if state.flood_count > 0 {
            let count = state.flood_count;

            for _ in 0..count {
                state.queued_before_next_reply.push_back(long_reply(
                    report[1],
                    0x05,
                    0x00,
                    &[1, 2, 3],
                ));
            }

            return Ok(());
        }

        if report.len() < 4 {
            return Err(Error::BadAnswer);
        }

        let (dev_idx, feat_idx, fn_sw) = (report[1], report[2], report[3]);
        let params = &report[4..];

        let reply = match state.slots.get_mut(&dev_idx) {
            Some(device) => device.handle(dev_idx, feat_idx, fn_sw, params),
            None => hidpp10_error(dev_idx, feat_idx, fn_sw, 0x08),
        };

        state.queued_before_next_reply.push_back(reply);
        Ok(())
    }

    fn recv(&mut self, _until: Instant) -> Result<Vec<u8>> {
        let mut state = self.state.lock();

        if state
            .fail_after_sends
            .is_some_and(|limit| state.sends > limit)
        {
            return Err(Error::Gone);
        }

        state
            .queued_before_next_reply
            .pop_front()
            .ok_or(Error::NoAnswerInTime)
    }

    fn send_feature(&mut self, _report: &[u8]) -> Result<()> {
        Err(Error::NotSupported)
    }

    fn get_feature(&mut self, _report_id: u8, _length: usize) -> Result<Vec<u8>> {
        Err(Error::NotSupported)
    }

    fn pause(&mut self, _duration: Duration) {}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RazerFault {
    None,
    Asleep,
    Refused,
    Busy,
    BusyOnce,
    BadCrc,
    Truncated,
    FloodMismatch,
    GoneOnSendAfter(usize),
    GoneOnGetAfter(usize),
}

#[derive(Clone, Debug)]
pub struct FakeRazerState {
    pub serial: String,
    pub dpi_x: u16,
    pub dpi_y: u16,
    pub stages: Vec<u16>,
    pub active_stage: u8,
    pub poll_v1_code: u8,
    pub poll_v2_code: u8,
    pub battery_raw: u8,
    pub charging: u8,
    pub ignore_dpi_writes: bool,
    pub ignore_rate_writes: bool,
    pub fault: RazerFault,
    pub send_count: usize,
    pub get_count: usize,
    pub sent_reports: Vec<[u8; razer::REPORT_LEN]>,
    pub pending_reply: Option<Vec<u8>>,
    pub busy_returned: bool,
}

impl FakeRazerState {
    pub fn wired_v1(serial: &str) -> Self {
        Self {
            serial: serial.to_owned(),
            dpi_x: 1600,
            dpi_y: 1600,
            stages: vec![400, 800, 1600, 3200],
            active_stage: 3,
            poll_v1_code: 0x01,
            poll_v2_code: 0x08,
            battery_raw: 204,
            charging: 1,
            ignore_dpi_writes: false,
            ignore_rate_writes: false,
            fault: RazerFault::None,
            send_count: 0,
            get_count: 0,
            sent_reports: Vec::new(),
            pending_reply: None,
            busy_returned: false,
        }
    }
}

#[derive(Clone)]
pub struct FakeRazerLine {
    pub state: Arc<Mutex<FakeRazerState>>,
}

impl FakeRazerLine {
    pub fn new(state: FakeRazerState) -> Self {
        Self {
            state: Arc::new(Mutex::new(state)),
        }
    }
}

impl Line for FakeRazerLine {
    fn send(&mut self, _report: &[u8]) -> Result<()> {
        Err(Error::NotSupported)
    }

    fn recv(&mut self, _until: Instant) -> Result<Vec<u8>> {
        Err(Error::NotSupported)
    }

    fn send_feature(&mut self, report: &[u8]) -> Result<()> {
        let mut state = self.state.lock();

        if let RazerFault::GoneOnSendAfter(limit) = state.fault
            && state.send_count >= limit
        {
            return Err(Error::Gone);
        }

        state.send_count += 1;

        if report.len() != razer::FRAME_LEN || report[0] != 0x00 {
            return Err(Error::BadAnswer);
        }

        let mut req = [0_u8; razer::REPORT_LEN];

        req.copy_from_slice(&report[1..]);

        if razer::calculate_crc(&req) != req[88] {
            return Err(Error::BadAnswer);
        }

        state.sent_reports.push(req);

        let mut resp = req;

        match state.fault {
            RazerFault::Asleep => {
                resp[0] = 0x04;
            }

            RazerFault::Refused => {
                resp[0] = 0x03;
            }

            RazerFault::Busy => {
                resp[0] = 0x01;
            }

            RazerFault::BusyOnce if !state.busy_returned => {
                state.busy_returned = true;
                resp[0] = 0x01;
            }

            RazerFault::FloodMismatch => {
                resp[0] = 0x02;
                resp[6] = req[6].wrapping_add(1);
            }

            RazerFault::Truncated => {
                state.pending_reply = Some(vec![0x00, 0x02, 0x00]);
                return Ok(());
            }

            _ => {
                resp[0] = 0x02;
                apply_razer_command(&mut state, &req, &mut resp);
            }
        }

        resp[88] = razer::calculate_crc(&resp);

        if state.fault == RazerFault::BadCrc {
            resp[88] ^= 0xff;
        }

        let mut frame = vec![0_u8; razer::FRAME_LEN];

        frame[0] = 0x00;
        frame[1..].copy_from_slice(&resp);
        state.pending_reply = Some(frame);
        Ok(())
    }

    fn get_feature(&mut self, report_id: u8, length: usize) -> Result<Vec<u8>> {
        let mut state = self.state.lock();

        if let RazerFault::GoneOnGetAfter(limit) = state.fault
            && state.get_count >= limit
        {
            return Err(Error::Gone);
        }

        state.get_count += 1;

        if report_id != 0x00 || length != razer::FRAME_LEN {
            return Err(Error::BadAnswer);
        }

        state.pending_reply.take().ok_or(Error::NoAnswerInTime)
    }

    fn pause(&mut self, _duration: Duration) {}
}

fn apply_razer_command(
    state: &mut FakeRazerState,
    req: &[u8; razer::REPORT_LEN],
    resp: &mut [u8; razer::REPORT_LEN],
) {
    match (req[6], req[7]) {
        (0x00, 0x82) => {
            let bytes = state.serial.as_bytes();
            let len = bytes.len().min(22);

            resp[8..8 + len].copy_from_slice(&bytes[..len]);
        }

        (0x00, 0x85) => {
            resp[8] = state.poll_v1_code;
        }

        (0x00, 0x05) => {
            if !state.ignore_rate_writes {
                state.poll_v1_code = req[8];
            }
        }

        (0x00, 0xc0) => {
            resp[9] = state.poll_v2_code;
        }

        (0x00, 0x40) => {
            if !state.ignore_rate_writes {
                state.poll_v2_code = req[9];
            }
        }

        (0x04, 0x85) => {
            let [x_hi, x_lo] = state.dpi_x.to_be_bytes();
            let [y_hi, y_lo] = state.dpi_y.to_be_bytes();

            resp[9] = x_hi;
            resp[10] = x_lo;
            resp[11] = y_hi;
            resp[12] = y_lo;
        }

        (0x04, 0x05) => {
            if !state.ignore_dpi_writes {
                state.dpi_x = u16::from_be_bytes([req[9], req[10]]);
                state.dpi_y = u16::from_be_bytes([req[11], req[12]]);
            }
        }

        (0x04, 0x86) => {
            resp[8] = 0x01;
            resp[9] = state.active_stage;
            resp[10] = state.stages.len() as u8;

            for (index, &dpi) in state.stages.iter().enumerate() {
                let offset = 11 + index * 7;
                let [hi, lo] = dpi.to_be_bytes();

                resp[offset] = (index + 1) as u8;
                resp[offset + 1] = hi;
                resp[offset + 2] = lo;
                resp[offset + 3] = hi;
                resp[offset + 4] = lo;
            }
        }

        (0x04, 0x06) => {
            if !state.ignore_dpi_writes {
                let active = req[9];
                let count = usize::from(req[10]).min(usize::from(razer::MAX_DPI_STAGES));
                let mut stages = Vec::with_capacity(count);

                for index in 0..count {
                    let offset = 12 + index * 7;

                    stages.push(u16::from_be_bytes([req[offset], req[offset + 1]]));
                }

                state.active_stage = active;
                state.stages = stages;

                if let Some(&dpi) = state.stages.get(usize::from(active.saturating_sub(1))) {
                    state.dpi_x = dpi;
                    state.dpi_y = dpi;
                }
            }
        }

        (0x07, 0x80) => {
            resp[9] = state.battery_raw;
        }

        (0x07, 0x84) => {
            resp[9] = state.charging;
        }

        _ => {
            resp[0] = 0x05;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SteelSeriesFault {
    None,
    Silent,
    BadActive,
    FloodShort,
    GoneAfter(usize),
}

#[derive(Clone, Debug)]
pub struct FakeSteelSeriesState {
    pub protocol: steelseries::Protocol,
    pub active_slot: u8,
    pub slot_raw: [u8; 2],
    pub rate_raw: u8,
    pub ignore_dpi_writes: bool,
    pub fault: SteelSeriesFault,
    pub sent: Vec<Vec<u8>>,
    pub replies: VecDeque<Vec<u8>>,
}

impl FakeSteelSeriesState {
    pub fn new(protocol: steelseries::Protocol) -> Self {
        Self {
            protocol,
            active_slot: 1,
            slot_raw: [7, 15],
            rate_raw: 1,
            ignore_dpi_writes: false,
            fault: SteelSeriesFault::None,
            sent: Vec::new(),
            replies: VecDeque::new(),
        }
    }
}

#[derive(Clone)]
pub struct FakeSteelSeriesLine {
    pub state: Arc<Mutex<FakeSteelSeriesState>>,
}

impl FakeSteelSeriesLine {
    pub fn new(state: FakeSteelSeriesState) -> Self {
        Self {
            state: Arc::new(Mutex::new(state)),
        }
    }
}

impl Line for FakeSteelSeriesLine {
    fn send(&mut self, report: &[u8]) -> Result<()> {
        let mut state = self.state.lock();

        if let SteelSeriesFault::GoneAfter(limit) = state.fault
            && state.sent.len() >= limit
        {
            return Err(Error::Gone);
        }

        state.sent.push(report.to_vec());

        if report.len() < 4 || report[0] != 0x00 {
            return Err(Error::BadAnswer);
        }

        match (state.protocol, report[1]) {
            (steelseries::Protocol::V1, 0x03) if report.len() == steelseries::REPORT_SIZE_SHORT => {
                if !state.ignore_dpi_writes && (1..=2).contains(&report[2]) {
                    state.slot_raw[usize::from(report[2] - 1)] = report[3];
                }
            }

            (steelseries::Protocol::V1, 0x04) if report.len() == steelseries::REPORT_SIZE_SHORT => {
                state.rate_raw = report[3];
            }

            (steelseries::Protocol::V2, 0x53) if report.len() == steelseries::REPORT_SIZE_LONG => {
                if !state.ignore_dpi_writes && (1..=2).contains(&report[3]) {
                    state.slot_raw[usize::from(report[3] - 1)] = report[4];
                }
            }

            (steelseries::Protocol::V2, 0x54) if report.len() == steelseries::REPORT_SIZE_LONG => {
                state.rate_raw = report[3];
            }

            (steelseries::Protocol::V2, 0x92) if report.len() == steelseries::REPORT_SIZE_LONG => {
                match state.fault {
                    SteelSeriesFault::Silent => {}

                    SteelSeriesFault::FloodShort => {
                        for _ in 0..80 {
                            state.replies.push_back(vec![0x01, 0x02]);
                        }
                    }

                    SteelSeriesFault::BadActive => {
                        let mut reply = vec![0_u8; steelseries::REPORT_SIZE_LONG];

                        reply[1] = 9;
                        state.replies.push_back(reply);
                    }

                    _ => {
                        let mut reply = vec![0_u8; steelseries::REPORT_SIZE_LONG];

                        reply[1] = state.active_slot;
                        reply[2] = state.slot_raw[0];
                        reply[4] = state.slot_raw[1];
                        state.replies.push_back(reply);
                    }
                }
            }

            (steelseries::Protocol::V3, 0x03) if report.len() == steelseries::REPORT_SIZE_LONG => {
                if !state.ignore_dpi_writes && (1..=2).contains(&report[3]) {
                    state.slot_raw[usize::from(report[3] - 1)] = report[4];
                }
            }

            (steelseries::Protocol::V3, 0x04) if report.len() == steelseries::REPORT_SIZE_LONG => {
                state.rate_raw = report[3];
            }

            (steelseries::Protocol::V3, 0x16) if report.len() == steelseries::REPORT_SIZE_LONG => {
                match state.fault {
                    SteelSeriesFault::Silent => {}
                    SteelSeriesFault::BadActive => state.replies.push_back(vec![9]),

                    _ => {
                        let active = state.active_slot;

                        state.replies.push_back(vec![active]);
                    }
                }
            }

            (steelseries::Protocol::V4, 0x15) if report.len() == steelseries::REPORT_SIZE_LONG => {
                if !state.ignore_dpi_writes && (1..=2).contains(&report[2]) {
                    state.slot_raw[usize::from(report[2] - 1)] = report[3];
                }
            }

            (steelseries::Protocol::V4, 0x17) if report.len() == steelseries::REPORT_SIZE_SHORT => {
                state.rate_raw = report[3];
            }

            _ => return Err(Error::BadAnswer),
        }

        Ok(())
    }

    fn recv(&mut self, _until: Instant) -> Result<Vec<u8>> {
        let mut state = self.state.lock();

        state.replies.pop_front().ok_or(Error::NoAnswerInTime)
    }

    fn send_feature(&mut self, _report: &[u8]) -> Result<()> {
        Err(Error::NotSupported)
    }

    fn get_feature(&mut self, _report_id: u8, _length: usize) -> Result<Vec<u8>> {
        Err(Error::NotSupported)
    }

    fn pause(&mut self, _duration: Duration) {}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SinowealthFault {
    None,
    NoAnswerInTime,
    BadCommandEcho,
    UnknownSensor,
    TruncatedConfig,
    GoneAfter(usize),
}

#[derive(Clone, Debug)]
pub struct FakeSinowealthState {
    pub firmware: [u8; 4],
    pub config_report_id: u8,
    pub active_profile: u8,
    pub config: Vec<u8>,
    pub ignore_config_writes: bool,
    pub fault: SinowealthFault,
    pub pending_cmd: u8,
    pub feature_sends: usize,
    pub config_writes: usize,
}

impl FakeSinowealthState {
    pub fn glorious_model_o() -> Self {
        let mut config = vec![0_u8; 131];

        config[0] = sinowealth::REPORT_ID_CONFIG;
        config[1] = 0x11;
        config[9] = 0x06;
        config[10] = 0x04;
        config[11] = (2 << 4) | 4;
        config[12] = !0x0f;
        config[13] = 3;
        config[14] = 7;
        config[15] = 15;
        config[16] = 31;
        config[53] = 0x02;
        config[57] = 0xaa;
        config[58] = 0xbb;
        config[59] = 0xcc;
        config[129] = 0x01;

        Self {
            firmware: *b"V103",
            config_report_id: sinowealth::REPORT_ID_CONFIG,
            active_profile: 1,
            config,
            ignore_config_writes: false,
            fault: SinowealthFault::None,
            pending_cmd: 0,
            feature_sends: 0,
            config_writes: 0,
        }
    }
}

#[derive(Clone)]
pub struct FakeSinowealthLine {
    pub state: Arc<Mutex<FakeSinowealthState>>,
}

impl FakeSinowealthLine {
    pub fn new(state: FakeSinowealthState) -> Self {
        Self {
            state: Arc::new(Mutex::new(state)),
        }
    }
}

impl Line for FakeSinowealthLine {
    fn send(&mut self, _report: &[u8]) -> Result<()> {
        Err(Error::NotSupported)
    }

    fn recv(&mut self, _until: Instant) -> Result<Vec<u8>> {
        Err(Error::NotSupported)
    }

    fn send_feature(&mut self, report: &[u8]) -> Result<()> {
        let mut state = self.state.lock();

        if let SinowealthFault::GoneAfter(limit) = state.fault
            && state.feature_sends >= limit
        {
            return Err(Error::Gone);
        }

        state.feature_sends += 1;

        if report.len() == sinowealth::CMD_REPORT_LEN && report[0] == sinowealth::REPORT_ID_CMD {
            state.pending_cmd = report[1];
            return Ok(());
        }

        if report.len() == sinowealth::CONFIG_REPORT_LEN && report[0] == state.config_report_id {
            state.config_writes += 1;

            if !state.ignore_config_writes {
                let len = state.config.len();

                state.config.copy_from_slice(&report[..len]);
            }

            return Ok(());
        }

        Err(Error::BadAnswer)
    }

    fn get_feature(&mut self, report_id: u8, length: usize) -> Result<Vec<u8>> {
        let state = self.state.lock();

        if state.fault == SinowealthFault::NoAnswerInTime {
            return Err(Error::NoAnswerInTime);
        }

        if report_id == sinowealth::REPORT_ID_CMD && length == sinowealth::CMD_REPORT_LEN {
            let mut reply = vec![0_u8; sinowealth::CMD_REPORT_LEN];

            reply[0] = sinowealth::REPORT_ID_CMD;
            reply[1] = if state.fault == SinowealthFault::BadCommandEcho {
                state.pending_cmd.wrapping_add(1)
            } else {
                state.pending_cmd
            };

            match state.pending_cmd {
                0x01 => reply[2..6].copy_from_slice(&state.firmware),
                0x02 => reply[2] = state.active_profile,
                _ => {}
            }

            return Ok(reply);
        }

        if report_id == state.config_report_id && length == sinowealth::CONFIG_REPORT_LEN {
            if state.fault == SinowealthFault::TruncatedConfig {
                return Ok(vec![report_id, state.pending_cmd, 0, 0]);
            }

            let mut reply = state.config.clone();

            reply[0] = report_id;
            reply[1] = state.pending_cmd;
            reply[3] = 0;

            if state.fault == SinowealthFault::UnknownSensor {
                reply[9] = 0xfe;
            }

            return Ok(reply);
        }

        Err(Error::BadAnswer)
    }

    fn pause(&mut self, _duration: Duration) {}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoccatFault {
    None,
    Refused,
    Busy,
    BusyOnce,
    NeverReady,
    BadStatus,
    BadChecksum,
    Truncated,
    GoneAfter(usize),
}

#[derive(Clone, Debug)]
pub struct FakeRoccatState {
    pub variant: roccat::Variant,
    pub active_profile: u8,
    pub settings: Vec<u8>,
    pub ignore_writes: bool,
    pub fault: RoccatFault,
    pub feature_sends: usize,
    pub busy_returned: bool,
}

impl FakeRoccatState {
    pub fn new(variant: roccat::Variant) -> Self {
        let len = variant.settings_len();
        let mut settings = vec![0_u8; len];

        settings[0] = roccat::REPORT_ID_SETTINGS;
        settings[2] = 0;
        settings[6] = 0x1f;

        match variant {
            roccat::Variant::KoneXtd => {
                settings[1] = len as u8;
                settings[7..12].copy_from_slice(&[8, 16, 32, 64, 128]);
                settings[12] = 1;
                settings[13..18].copy_from_slice(&[8, 16, 32, 64, 128]);
                settings[19] = 3;
                settings[24] = 0x77;
            }

            roccat::Variant::KonePure => {
                settings[1] = 0x1f;
                settings[7..12].copy_from_slice(&[8, 16, 32, 64, 100]);
                settings[12] = 1;
                settings[13..18].copy_from_slice(&[8, 16, 32, 64, 100]);
                settings[19] = 3;
                settings[22] = 0x55;
            }

            roccat::Variant::KoneEmp => {
                settings[1] = 0x29;
                settings[7..12].copy_from_slice(&[3, 7, 15, 31, 63]);
                settings[12..17].copy_from_slice(&[3, 7, 15, 31, 63]);
                settings[17] = 1;
                settings[18] = 3;
                settings[19] = 0xff;
                settings[23] = 0x1e;
                settings[24] = 0x11;
                settings[25] = 0x22;
                settings[26] = 0x33;
            }
        }

        if variant.has_checksum() {
            let sum = roccat::compute_checksum(&settings);
            let [lo, hi] = sum.to_le_bytes();

            settings[len - 2] = lo;
            settings[len - 1] = hi;
        }

        Self {
            variant,
            active_profile: 0,
            settings,
            ignore_writes: false,
            fault: RoccatFault::None,
            feature_sends: 0,
            busy_returned: false,
        }
    }
}

#[derive(Clone)]
pub struct FakeRoccatLine {
    pub state: Arc<Mutex<FakeRoccatState>>,
}

impl FakeRoccatLine {
    pub fn new(state: FakeRoccatState) -> Self {
        Self {
            state: Arc::new(Mutex::new(state)),
        }
    }
}

impl Line for FakeRoccatLine {
    fn send(&mut self, _report: &[u8]) -> Result<()> {
        Err(Error::NotSupported)
    }

    fn recv(&mut self, _until: Instant) -> Result<Vec<u8>> {
        Err(Error::NotSupported)
    }

    fn send_feature(&mut self, report: &[u8]) -> Result<()> {
        let mut state = self.state.lock();

        if let RoccatFault::GoneAfter(limit) = state.fault
            && state.feature_sends >= limit
        {
            return Err(Error::Gone);
        }

        state.feature_sends += 1;

        if report.len() == roccat::CONTROL_REPORT_LEN && report[0] == roccat::REPORT_ID_CONTROL {
            return Ok(());
        }

        if report.len() == state.variant.settings_len() && report[0] == roccat::REPORT_ID_SETTINGS {
            if state.variant.has_checksum() {
                let expected = roccat::compute_checksum(report);
                let len = report.len();
                let given = u16::from_le_bytes([report[len - 2], report[len - 1]]);

                if expected != given {
                    return Err(Error::BadAnswer);
                }
            }

            if !state.ignore_writes {
                state.settings = report.to_vec();
            }

            return Ok(());
        }

        Err(Error::BadAnswer)
    }

    fn get_feature(&mut self, report_id: u8, length: usize) -> Result<Vec<u8>> {
        let mut state = self.state.lock();

        match report_id {
            roccat::REPORT_ID_PROFILE if length == roccat::PROFILE_REPORT_LEN => {
                Ok(vec![roccat::REPORT_ID_PROFILE, 0x03, state.active_profile])
            }

            roccat::REPORT_ID_CONTROL if length == roccat::CONTROL_REPORT_LEN => {
                let status = match state.fault {
                    RoccatFault::Refused => 0x02,
                    RoccatFault::Busy => 0x03,

                    RoccatFault::BusyOnce if !state.busy_returned => {
                        state.busy_returned = true;
                        0x03
                    }

                    RoccatFault::NeverReady => 0x00,
                    RoccatFault::BadStatus => 0x99,
                    _ => 0x01,
                };

                Ok(vec![roccat::REPORT_ID_CONTROL, status, 0x00])
            }

            roccat::REPORT_ID_SETTINGS if length == state.variant.settings_len() => {
                if state.fault == RoccatFault::Truncated {
                    return Ok(vec![roccat::REPORT_ID_SETTINGS, 0x00]);
                }

                let mut reply = state.settings.clone();

                if state.fault == RoccatFault::BadChecksum && state.variant.has_checksum() {
                    let last = reply.len() - 1;

                    reply[last] ^= 0xff;
                }

                Ok(reply)
            }

            _ => Err(Error::BadAnswer),
        }
    }

    fn pause(&mut self, _duration: Duration) {}
}

type LineOpener = Arc<dyn Fn() -> Box<dyn Line> + Send + Sync>;

#[derive(Clone, Default)]
pub struct FakeDevices {
    nodes: Arc<Mutex<Vec<SysfsNode>>>,
    lines: Arc<Mutex<BTreeMap<String, FakeLine>>>,
    custom_lines: Arc<Mutex<BTreeMap<String, LineOpener>>>,
    opened: Arc<Mutex<Vec<String>>>,
}

impl FakeDevices {
    pub fn add_hidpp_direct(
        &self,
        name: &str,
        product: u16,
        bus: u16,
        serial: &str,
        device: FakeDevice,
    ) -> FakeLine {
        let line = FakeLine::with_direct(device);
        let node = SysfsNode {
            name: name.to_owned(),
            bus,
            vendor: LOGITECH_VENDOR_ID,
            product,
            hid_name: "Logitech Mouse".to_owned(),
            phys: format!("usb-0000:00:14.0-{name}/input2"),
            uniq: serial.to_owned(),
            major: 240,
            minor: 1,
            descriptor: HIDPP_DESCRIPTOR,
        };

        self.nodes.lock().push(node);
        self.lines.lock().insert(name.to_owned(), line.clone());
        line
    }

    pub fn add_receiver(
        &self,
        name: &str,
        product: u16,
        slots: BTreeMap<u8, FakeDevice>,
    ) -> FakeLine {
        let line = FakeLine::with_receiver(slots);
        let node = SysfsNode {
            name: name.to_owned(),
            bus: 0x0003,
            vendor: LOGITECH_VENDOR_ID,
            product,
            hid_name: "Logitech USB Receiver".to_owned(),
            phys: format!("usb-0000:00:14.0-{name}/input2"),
            uniq: String::new(),
            major: 240,
            minor: 2,
            descriptor: HIDPP_DESCRIPTOR,
        };

        self.nodes.lock().push(node);
        self.lines.lock().insert(name.to_owned(), line.clone());
        line
    }

    pub fn add_raw_node(&self, node: SysfsNode) {
        self.nodes.lock().push(node);
    }

    pub fn add_custom_node<L>(&self, node: SysfsNode, line: L)
    where
        L: Line + Clone + Send + Sync + 'static,
    {
        let name = node.name.clone();

        self.nodes.lock().push(node);
        self.custom_lines
            .lock()
            .insert(name, Arc::new(move || Box::new(line.clone())));
    }

    pub fn opened_nodes(&self) -> Vec<String> {
        self.opened.lock().clone()
    }
}

impl Devices for FakeDevices {
    fn nodes(&self) -> Vec<SysfsNode> {
        self.nodes.lock().clone()
    }

    fn node(&self, name: &str) -> Result<SysfsNode> {
        self.nodes
            .lock()
            .iter()
            .find(|node| node.name == name)
            .cloned()
            .ok_or(Error::NotFound)
    }

    fn open(&self, node: &SysfsNode) -> Result<Box<dyn Line>> {
        self.opened.lock().push(node.name.clone());

        if let Some(opener) = self.custom_lines.lock().get(&node.name).cloned() {
            return Ok(opener());
        }

        self.lines
            .lock()
            .get(&node.name)
            .cloned()
            .map(|line| Box::new(line) as Box<dyn Line>)
            .ok_or(Error::NotFound)
    }
}
