use crate::{
    error::{Error, Result},
    hidpp::validate_steps_shape,
    line::Line,
    sysfs::SysfsNode,
    types::{
        Confirmation, DpiApplied, DpiChoices, DpiRange, DpiState, DpiStorage, GLORIOUS_VENDOR_ID,
        Mouse, MouseAddress, MouseIdentity, ReportRateApplied, ReportRateState,
        SINOWEALTH_VENDOR_ID, StepsApplied, Transport, WriteTarget,
    },
};

pub const REPORT_ID_CONFIG: u8 = 0x04;
pub const REPORT_ID_CMD: u8 = 0x05;
pub const REPORT_ID_CONFIG_LONG: u8 = 0x06;

pub const CMD_REPORT_LEN: usize = 6;
pub const CONFIG_REPORT_LEN: usize = 520;
pub const CONFIG_MIN_LEN: usize = 123;
pub const CONFIG_MAX_LEN: usize = 167;
pub const MAX_STEPS: u8 = 8;

const CMD_FW_VERSION: u8 = 0x01;
const CMD_PROFILE: u8 = 0x02;
const CMD_GET_CONFIG_1: u8 = 0x11;
const CMD_GET_CONFIG_2: u8 = 0x21;
const CMD_GET_CONFIG_3: u8 = 0x31;

const SENSOR_PMW3360: u8 = 0x06;
const SENSOR_PMW3212: u8 = 0x08;
const SENSOR_PAW3325: u8 = 0x0b;
const SENSOR_PMW3327: u8 = 0x0e;
const SENSOR_PMW3389: u8 = 0x0f;

const XY_INDEPENDENT_BIT: u8 = 0x80;
const DPI_MIN: u16 = 100;
const DPI_STEP: u16 = 100;
const REPORT_RATES: &[u16] = &[125, 250, 500, 1000];
const PAGE_VENDOR: u16 = 0xff00;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Model {
    pub vendor: u16,
    pub product: u16,
    pub firmware: &'static [u8; 4],
    pub name: &'static str,
    pub interface: u8,
    pub usage_page: u16,
    pub dpi_min: u16,
    pub dpi_max: u16,
    pub dpi_step: u16,
    pub max_steps: u8,
    pub report_rates: &'static [u16],
}

const fn entry(
    vendor: u16,
    product: u16,
    firmware: &'static [u8; 4],
    name: &'static str,
    dpi_max: u16,
) -> Model {
    Model {
        vendor,
        product,
        firmware,
        name,
        interface: 1,
        usage_page: PAGE_VENDOR,
        dpi_min: DPI_MIN,
        dpi_max,
        dpi_step: DPI_STEP,
        max_steps: MAX_STEPS,
        report_rates: REPORT_RATES,
    }
}

pub const MODELS: &[Model] = &[
    entry(
        SINOWEALTH_VENDOR_ID,
        0x0027,
        b"3106",
        "DreamMachines DM5 Blink",
        16_000,
    ),
    entry(
        SINOWEALTH_VENDOR_ID,
        0x0027,
        b"3110",
        "Genesis Xenon 770",
        10_200,
    ),
    entry(
        SINOWEALTH_VENDOR_ID,
        0x0027,
        b"V102",
        "Glorious Model O",
        12_000,
    ),
    entry(
        SINOWEALTH_VENDOR_ID,
        0x0027,
        b"V161",
        "G-Wolves Hati HT-M Wired",
        12_000,
    ),
    entry(
        SINOWEALTH_VENDOR_ID,
        0x0029,
        b"V127",
        "Machenike M620",
        16_000,
    ),
    entry(
        SINOWEALTH_VENDOR_ID,
        0x0029,
        b"V287",
        "Mad Dog GM905",
        16_000,
    ),
    entry(
        SINOWEALTH_VENDOR_ID,
        0x0033,
        b"V102",
        "Glorious Model D",
        12_000,
    ),
    entry(
        SINOWEALTH_VENDOR_ID,
        0x0036,
        b"V103",
        "Glorious Model O/O-",
        12_000,
    ),
    entry(
        SINOWEALTH_VENDOR_ID,
        0x0051,
        b"2642",
        "T-Dagger Imperial T-TGM310",
        7200,
    ),
    entry(
        SINOWEALTH_VENDOR_ID,
        0x1007,
        b"2732",
        "T-Dagger Lieutenant T-TGM301",
        8000,
    ),
    entry(
        SINOWEALTH_VENDOR_ID,
        0x1007,
        b"9677",
        "Marvo Scorpion G961",
        10_200,
    ),
    entry(
        GLORIOUS_VENDOR_ID,
        0xa000,
        b"1009",
        "Glorious Model O Eternal",
        12_000,
    ),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NodeMatch {
    pub vendor: u16,
    pub product: u16,
    pub is_long: bool,
}

pub fn match_node(node: &SysfsNode) -> Option<NodeMatch> {
    if !MODELS
        .iter()
        .any(|model| model.vendor == node.vendor && model.product == node.product)
    {
        return None;
    }

    if node.interface_number() != Some(1) {
        return None;
    }

    if !node.descriptor.has_vendor_page || !node.descriptor.has_report_id(REPORT_ID_CMD) {
        return None;
    }

    let is_long = if node.descriptor.has_report_id(REPORT_ID_CONFIG) {
        false
    } else if node.descriptor.has_report_id(REPORT_ID_CONFIG_LONG) {
        true
    } else {
        return None;
    };

    Some(NodeMatch {
        vendor: node.vendor,
        product: node.product,
        is_long,
    })
}

pub fn lookup(vendor: u16, product: u16, firmware: &[u8; 4]) -> Option<&'static Model> {
    MODELS.iter().find(|model| {
        model.vendor == vendor && model.product == product && model.firmware == firmware
    })
}

struct ParsedConfig {
    raw: Vec<u8>,
    config_size: usize,
    config_cmd: u8,
    sensor: u8,
    dpi_max: u16,
    report_rate: u16,
    steps: Vec<u16>,
    active_index: usize,
    active_slot_bit: usize,
    current_dpi: u16,
    current_y: Option<u16>,
}

pub struct Session<'a, L: Line + ?Sized> {
    line: &'a mut L,
    matched: NodeMatch,
}

impl<'a, L: Line + ?Sized> Session<'a, L> {
    pub fn new(line: &'a mut L, matched: NodeMatch) -> Self {
        Self { line, matched }
    }

    fn config_report_id(&self) -> u8 {
        if self.matched.is_long {
            REPORT_ID_CONFIG_LONG
        } else {
            REPORT_ID_CONFIG
        }
    }

    fn identify(&mut self) -> Result<&'static Model> {
        let reply = self.query_cmd(CMD_FW_VERSION)?;
        let firmware: [u8; 4] = reply[2..6].try_into().map_err(|_| Error::BadAnswer)?;

        lookup(self.matched.vendor, self.matched.product, &firmware).ok_or(Error::NotSupported)
    }

    pub fn read_mouse(
        &mut self,
        address: MouseAddress,
        fallback_serial: Option<String>,
        transport: Transport,
    ) -> Result<Mouse> {
        let model = self.identify()?;
        let config = self.read_active_config()?;
        let range = DpiRange {
            min: DPI_MIN,
            max: config.dpi_max,
            step: DPI_STEP,
        };

        Ok(Mouse {
            address,
            identity: MouseIdentity {
                vendor: model.vendor,
                product: model.product,
                unit_id: None,
                serial: fallback_serial,
            },
            name: model.name.to_owned(),
            transport,
            storage: DpiStorage::DeviceMemoryOnly,
            dpi: Some(DpiState {
                current: config.current_dpi,
                current_known: true,
                current_y: config.current_y,
                default: None,
                supported: DpiChoices::Range(range),
                max_steps: model.max_steps,
                writes_to: WriteTarget::DeviceMemory,
            }),
            report_rate: Some(ReportRateState {
                current_hz: config.report_rate,
                current_known: true,
                supported_hz: model.report_rates.to_vec(),
                writes_to: WriteTarget::DeviceMemory,
            }),
            battery: None,
        })
    }

    pub fn set_dpi(&mut self, dpi: u16) -> Result<DpiApplied> {
        let _ = self.identify()?;
        let mut config = self.read_active_config()?;

        let range = DpiRange {
            min: DPI_MIN,
            max: config.dpi_max,
            step: DPI_STEP,
        };

        if !range.contains(dpi) {
            return Err(Error::OutOfRange { dpi });
        }

        let encoded = encode_dpi(config.sensor, dpi).ok_or(Error::OutOfRange { dpi })?;
        let independent = config.raw[10] & XY_INDEPENDENT_BIT != 0;

        if independent {
            config.raw[13 + config.active_slot_bit * 2] = encoded;
            config.raw[14 + config.active_slot_bit * 2] = encoded;
        } else {
            config.raw[13 + config.active_slot_bit] = encoded;
        }

        self.write_config(&config)?;

        let after = self.read_active_config()?;

        if after.current_dpi != dpi {
            return Err(Error::NotConfirmed {
                asked: dpi,
                read_back: after.current_dpi,
            });
        }

        Ok(DpiApplied {
            current: after.current_dpi,
            writes_to: WriteTarget::DeviceMemory,
            confirmation: Confirmation::Confirmed,
        })
    }

    pub fn set_steps(&mut self, steps: &[u16], active: usize) -> Result<StepsApplied> {
        validate_steps_shape(steps, active)?;

        let model = self.identify()?;

        if steps.len() > usize::from(model.max_steps) {
            return Err(Error::InvalidSteps);
        }

        let mut config = self.read_active_config()?;

        let range = DpiRange {
            min: DPI_MIN,
            max: config.dpi_max,
            step: DPI_STEP,
        };

        let mut encoded = Vec::with_capacity(steps.len());

        for &dpi in steps {
            if !range.contains(dpi) {
                return Err(Error::OutOfRange { dpi });
            }

            encoded.push(encode_dpi(config.sensor, dpi).ok_or(Error::OutOfRange { dpi })?);
        }

        config.raw[10] &= !XY_INDEPENDENT_BIT;
        config.raw[13..29].fill(0);

        let mut enabled_mask = 0_u8;

        for (slot, &raw_dpi) in encoded.iter().enumerate() {
            config.raw[13 + slot] = raw_dpi;
            enabled_mask |= 1 << slot;
        }

        let count_nibble = (steps.len() as u8) & 0x0f;
        let active_nibble = ((active as u8 + 1) & 0x0f) << 4;

        config.raw[11] = active_nibble | count_nibble;
        config.raw[12] = !enabled_mask;

        self.write_config(&config)?;

        let after = self.read_active_config()?;

        if after.steps != steps || after.active_index != active {
            return Err(Error::NotConfirmed {
                asked: steps[active],
                read_back: after.current_dpi,
            });
        }

        Ok(StepsApplied {
            current: after.current_dpi,
            steps: after.steps,
            active: after.active_index,
            writes_to: WriteTarget::DeviceMemory,
            confirmation: Confirmation::Confirmed,
        })
    }

    pub fn set_report_rate(&mut self, hz: u16) -> Result<ReportRateApplied> {
        let _ = self.identify()?;
        let raw_rate = encode_rate(hz).ok_or(Error::NotARate { hz })?;
        let mut config = self.read_active_config()?;

        config.raw[10] = (config.raw[10] & 0xf0) | (raw_rate & 0x0f);

        self.write_config(&config)?;

        let after = self.read_active_config()?;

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

    fn query_cmd(&mut self, cmd: u8) -> Result<[u8; CMD_REPORT_LEN]> {
        let request = [REPORT_ID_CMD, cmd, 0, 0, 0, 0];

        self.line.send_feature(&request)?;

        let reply = self.line.get_feature(REPORT_ID_CMD, CMD_REPORT_LEN)?;

        if reply.len() != CMD_REPORT_LEN || reply[0] != REPORT_ID_CMD || reply[1] != cmd {
            return Err(Error::BadAnswer);
        }

        let mut out = [0_u8; CMD_REPORT_LEN];

        out.copy_from_slice(&reply);
        Ok(out)
    }

    fn read_active_config(&mut self) -> Result<ParsedConfig> {
        let profile_reply = self.query_cmd(CMD_PROFILE)?;
        let config_cmd = match profile_reply[2] {
            1 => CMD_GET_CONFIG_1,
            2 => CMD_GET_CONFIG_2,
            3 => CMD_GET_CONFIG_3,
            _ => return Err(Error::BadAnswer),
        };
        let request = [REPORT_ID_CMD, config_cmd, 0, 0, 0, 0];

        self.line.send_feature(&request)?;

        let report_id = self.config_report_id();
        let reply = self.line.get_feature(report_id, CONFIG_REPORT_LEN)?;

        if reply.len() < CONFIG_MIN_LEN
            || reply.len() > CONFIG_REPORT_LEN
            || reply[0] != report_id
            || reply[1] != config_cmd
        {
            return Err(Error::BadAnswer);
        }

        let config_size = reply.len().min(CONFIG_MAX_LEN);
        let sensor = reply[9];
        let dpi_max = max_dpi_for_sensor(sensor).ok_or(Error::BadAnswer)?;
        let report_rate = decode_rate(reply[10] & 0x0f).ok_or(Error::BadAnswer)?;
        let independent = reply[10] & XY_INDEPENDENT_BIT != 0;
        let active_one_based = usize::from((reply[11] >> 4) & 0x0f);
        let disabled = reply[12];

        let mut steps = Vec::new();
        let mut enabled_bits = Vec::new();
        let mut y_values = Vec::new();

        for slot in 0..usize::from(MAX_STEPS) {
            if disabled & (1 << slot) != 0 {
                continue;
            }

            let (dpi_x, dpi_y) = if independent {
                (
                    decode_dpi(sensor, reply[13 + slot * 2]),
                    decode_dpi(sensor, reply[14 + slot * 2]),
                )
            } else {
                let value = decode_dpi(sensor, reply[13 + slot]);

                (value, value)
            };

            if dpi_x < DPI_MIN || dpi_x > dpi_max || dpi_y < DPI_MIN || dpi_y > dpi_max {
                return Err(Error::BadAnswer);
            }

            steps.push(dpi_x);
            enabled_bits.push(slot);
            y_values.push(dpi_y);
        }

        if steps.is_empty() || active_one_based == 0 || active_one_based > steps.len() {
            return Err(Error::BadAnswer);
        }

        let active_index = active_one_based - 1;
        let current_dpi = steps[active_index];

        let current_y = (y_values[active_index] != current_dpi).then_some(y_values[active_index]);

        Ok(ParsedConfig {
            raw: reply,
            config_size,
            config_cmd,
            sensor,
            dpi_max,
            report_rate,
            steps,
            active_index,
            active_slot_bit: enabled_bits[active_index],
            current_dpi,
            current_y,
        })
    }

    fn write_config(&mut self, config: &ParsedConfig) -> Result<()> {
        let mut buffer = vec![0_u8; CONFIG_REPORT_LEN];
        let copy_len = config.raw.len().min(CONFIG_REPORT_LEN);

        buffer[..copy_len].copy_from_slice(&config.raw[..copy_len]);
        buffer[0] = self.config_report_id();
        buffer[1] = config.config_cmd;
        buffer[3] = (config.config_size - 8) as u8;

        self.line.send_feature(&buffer)
    }
}

const fn max_dpi_for_sensor(sensor: u8) -> Option<u16> {
    match sensor {
        SENSOR_PMW3360 => Some(12_000),
        SENSOR_PMW3212 => Some(7200),
        SENSOR_PAW3325 => Some(8000),
        SENSOR_PMW3327 => Some(10_200),
        SENSOR_PMW3389 => Some(16_000),
        _ => None,
    }
}

const fn sensor_has_offset(sensor: u8) -> bool {
    matches!(sensor, SENSOR_PMW3360 | SENSOR_PAW3325 | SENSOR_PMW3327)
}

const fn decode_dpi(sensor: u8, raw: u8) -> u16 {
    let base = raw as u16;
    let adjusted = if sensor_has_offset(sensor) {
        base + 1
    } else {
        base
    };

    adjusted.saturating_mul(DPI_STEP)
}

const fn encode_dpi(sensor: u8, dpi: u16) -> Option<u8> {
    if dpi < DPI_MIN || !dpi.is_multiple_of(DPI_STEP) {
        return None;
    }

    let quotient = dpi / DPI_STEP;
    let raw = if sensor_has_offset(sensor) {
        match quotient.checked_sub(1) {
            Some(value) => value,
            None => return None,
        }
    } else {
        quotient
    };

    if raw > u8::MAX as u16 {
        None
    } else {
        Some(raw as u8)
    }
}

const fn encode_rate(hz: u16) -> Option<u8> {
    match hz {
        125 => Some(0x01),
        250 => Some(0x02),
        500 => Some(0x03),
        1000 => Some(0x04),
        _ => None,
    }
}

const fn decode_rate(raw: u8) -> Option<u16> {
    match raw {
        0x01 => Some(125),
        0x02 => Some(250),
        0x03 => Some(500),
        0x04 => Some(1000),
        _ => None,
    }
}
