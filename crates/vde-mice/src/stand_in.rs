use std::{
    collections::{BTreeMap, VecDeque},
    sync::Arc,
    time::Instant,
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
    sysfs::{Devices, SysfsNode},
    types::{DEVICE_DIRECT, DpiChoices, LOGITECH_VENDOR_ID},
};

pub const HIDPP_DESCRIPTOR: DescriptorSummary = DescriptorSummary {
    hidpp_short: true,
    hidpp_long: true,
    hidpp_very_long: false,
    has_mouse: false,
    has_keyboard: false,
};

pub const MOUSE_ONLY_DESCRIPTOR: DescriptorSummary = DescriptorSummary {
    hidpp_short: false,
    hidpp_long: false,
    hidpp_very_long: false,
    has_mouse: true,
    has_keyboard: false,
};

pub const KEYBOARD_ONLY_DESCRIPTOR: DescriptorSummary = DescriptorSummary {
    hidpp_short: false,
    hidpp_long: false,
    hidpp_very_long: false,
    has_mouse: false,
    has_keyboard: true,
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
}

#[derive(Clone, Default)]
pub struct FakeDevices {
    nodes: Arc<Mutex<Vec<SysfsNode>>>,
    lines: Arc<Mutex<BTreeMap<String, FakeLine>>>,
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

        self.lines
            .lock()
            .get(&node.name)
            .cloned()
            .map(|line| Box::new(line) as Box<dyn Line>)
            .ok_or(Error::NotFound)
    }
}
