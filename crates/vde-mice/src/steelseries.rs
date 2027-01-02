use std::time::{Duration, Instant};

use crate::{
    descriptor::PAGE_GENERIC_DESKTOP,
    error::{Error, Result},
    hidpp::validate_steps_shape,
    line::Line,
    sysfs::SysfsNode,
    types::{
        Confirmation, DpiApplied, DpiChoices, DpiRange, DpiState, DpiStorage, Mouse, MouseAddress,
        MouseIdentity, ReportRateApplied, ReportRateState, STEELSERIES_VENDOR_ID, StepsApplied,
        Transport, WriteTarget,
    },
};

pub const REPORT_SIZE_SHORT: usize = 32;
pub const REPORT_SIZE_LONG: usize = 64;
pub const MAX_STEPS: u8 = 2;

const REPORT_ID_UNNUMBERED: u8 = 0x00;
const REPORT_ID_CONTROL: u8 = 0x01;

const CMD_DPI_V1: u8 = 0x03;
const CMD_RATE_V1: u8 = 0x04;
const CMD_DPI_V2: u8 = 0x53;
const CMD_RATE_V2: u8 = 0x54;
const CMD_SETTINGS_V2: u8 = 0x92;
const CMD_DPI_V3: u8 = 0x03;
const CMD_RATE_V3: u8 = 0x04;
const CMD_SETTINGS_V3: u8 = 0x16;
const CMD_DPI_V4: u8 = 0x15;
const CMD_RATE_V4: u8 = 0x17;

const WRITE_PAUSE: Duration = Duration::from_millis(10);
const READ_TIMEOUT: Duration = Duration::from_millis(500);
const MOST_DISCARDED_REPORTS: usize = 64;

const PAGE_VENDOR: u16 = 0xff00;
const REPORT_RATES: &[u16] = &[125, 250, 500, 1000];
const KINZU_V2_DPIS: &[u16] = &[400, 800, 1600, 3200];
const KINZU_V3_DPIS: &[u16] = &[250, 500, 1000, 1250, 1500, 1750, 2000, 4000];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    V1,
    V2,
    V3,
    V4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DpiSpec {
    List(&'static [u16]),
    Range { min: u16, max: u16, step: u16 },
}

impl DpiSpec {
    pub fn to_choices(self) -> DpiChoices {
        match self {
            Self::List(values) => DpiChoices::List(values.to_vec()),
            Self::Range { min, max, step } => DpiChoices::Range(DpiRange { min, max, step }),
        }
    }

    pub fn contains(self, dpi: u16) -> bool {
        match self {
            Self::List(values) => values.contains(&dpi),
            Self::Range { min, max, step } => DpiRange { min, max, step }.contains(dpi),
        }
    }

    fn encode(self, dpi: u16) -> Option<u8> {
        match self {
            Self::List(values) => {
                let index = values.iter().position(|&candidate| candidate == dpi)?;

                u8::try_from(values.len() - index).ok()
            }

            Self::Range { min, max, step } => {
                let range = DpiRange { min, max, step };

                if !range.contains(dpi) {
                    return None;
                }

                let quotient = dpi / step;

                quotient.checked_sub(1).and_then(|v| u8::try_from(v).ok())
            }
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
    pub protocol: Protocol,
    pub dpi: DpiSpec,
    pub max_steps: u8,
    pub report_rates: &'static [u16],
}

const fn v1_list(product: u16, name: &'static str, list: &'static [u16]) -> Model {
    Model {
        vendor: STEELSERIES_VENDOR_ID,
        product,
        name,
        interface: 0,
        usage_page: PAGE_VENDOR,
        protocol: Protocol::V1,
        dpi: DpiSpec::List(list),
        max_steps: MAX_STEPS,
        report_rates: REPORT_RATES,
    }
}

const fn v1_range(product: u16, name: &'static str, min: u16, max: u16, step: u16) -> Model {
    Model {
        vendor: STEELSERIES_VENDOR_ID,
        product,
        name,
        interface: 0,
        usage_page: PAGE_VENDOR,
        protocol: Protocol::V1,
        dpi: DpiSpec::Range { min, max, step },
        max_steps: MAX_STEPS,
        report_rates: REPORT_RATES,
    }
}

const fn modern(product: u16, name: &'static str, protocol: Protocol) -> Model {
    Model {
        vendor: STEELSERIES_VENDOR_ID,
        product,
        name,
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        protocol,
        dpi: DpiSpec::Range {
            min: 100,
            max: 12_000,
            step: 100,
        },
        max_steps: MAX_STEPS,
        report_rates: REPORT_RATES,
    }
}

pub const MODELS: &[Model] = &[
    v1_list(0x1366, "SteelSeries Kinzu V2 Pro Edition", KINZU_V2_DPIS),
    v1_range(0x1369, "SteelSeries Sensei Raw", 90, 5670, 90),
    v1_list(0x1378, "SteelSeries Kinzu V2", KINZU_V2_DPIS),
    v1_range(0x1384, "SteelSeries Rival", 50, 6500, 50),
    v1_list(0x1388, "SteelSeries Kinzu V3", KINZU_V3_DPIS),
    v1_range(0x1392, "SteelSeries Rival", 50, 6500, 50),
    v1_range(0x1394, "SteelSeries Rival", 50, 6500, 50),
    v1_list(0x1702, "SteelSeries Rival 100/105", KINZU_V3_DPIS),
    v1_list(0x170a, "SteelSeries Rival 100/105", KINZU_V3_DPIS),
    v1_list(0x170b, "SteelSeries Rival 100/105", KINZU_V3_DPIS),
    v1_list(0x170c, "SteelSeries Rival 100/105", KINZU_V3_DPIS),
    v1_range(0x1710, "SteelSeries Rival", 50, 6500, 50),
    v1_range(0x1712, "SteelSeries Rival", 50, 6500, 50),
    v1_range(0x1714, "SteelSeries Rival", 50, 6500, 50),
    v1_range(0x1716, "SteelSeries Rival", 50, 6500, 50),
    v1_range(0x1718, "SteelSeries Rival", 50, 6500, 50),
    v1_range(0x171a, "SteelSeries Rival", 50, 6500, 50),
    v1_range(0x171c, "SteelSeries Rival", 50, 6500, 50),
    modern(0x1720, "SteelSeries Rival 310", Protocol::V2),
    modern(0x1722, "SteelSeries Sensei 310", Protocol::V2),
    modern(0x1724, "SteelSeries Rival 600", Protocol::V3),
    modern(0x1726, "SteelSeries Rival 650 Wireless", Protocol::V4),
    modern(0x172b, "SteelSeries Rival 650 Wireless", Protocol::V4),
    v1_list(0x1814, "SteelSeries Rival 100/105", KINZU_V3_DPIS),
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

    match model.protocol {
        Protocol::V1 => {
            if !node.descriptor.has_vendor_page {
                return None;
            }
        }

        Protocol::V2 | Protocol::V3 | Protocol::V4 => {
            if !node.descriptor.has_report_id(REPORT_ID_CONTROL) {
                return None;
            }
        }
    }

    Some(model)
}

pub struct Session<'a, L: Line + ?Sized> {
    line: &'a mut L,
    model: &'static Model,
    timeout: Duration,
}

impl<'a, L: Line + ?Sized> Session<'a, L> {
    pub fn new(line: &'a mut L, model: &'static Model) -> Self {
        Self {
            line,
            model,
            timeout: READ_TIMEOUT,
        }
    }

    pub fn read_mouse(
        &mut self,
        address: MouseAddress,
        fallback_serial: Option<String>,
        transport: Transport,
    ) -> Result<Mouse> {
        let (current_dpi, current_known) = match self.model.protocol {
            Protocol::V2 => {
                let (active, slots) = self.read_v2_settings()?;

                (slots[active], true)
            }

            Protocol::V3 => {
                let _ = self.read_v3_active_step()?;

                (0, false)
            }

            Protocol::V1 | Protocol::V4 => (0, false),
        };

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
            storage: DpiStorage::Host,
            dpi: Some(DpiState {
                current: current_dpi,
                current_known,
                current_y: None,
                default: None,
                supported: self.model.dpi.to_choices(),
                max_steps: self.model.max_steps,
                writes_to: WriteTarget::Volatile,
            }),
            report_rate: Some(ReportRateState {
                current_hz: 0,
                current_known: false,
                supported_hz: self.model.report_rates.to_vec(),
                writes_to: WriteTarget::Volatile,
            }),
            battery: None,
        })
    }

    pub fn set_dpi(&mut self, dpi: u16) -> Result<DpiApplied> {
        let encoded = self
            .model
            .dpi
            .encode(dpi)
            .ok_or(Error::OutOfRange { dpi })?;

        match self.model.protocol {
            Protocol::V2 => {
                let (active, _) = self.read_v2_settings()?;

                self.write_slot_dpi(active, encoded)?;

                let (after_active, slots) = self.read_v2_settings()?;

                let read_back = slots[after_active];

                if read_back != dpi {
                    return Err(Error::NotConfirmed {
                        asked: dpi,
                        read_back,
                    });
                }

                Ok(DpiApplied {
                    current: read_back,
                    writes_to: WriteTarget::Volatile,
                    confirmation: Confirmation::Confirmed,
                })
            }

            Protocol::V3 => {
                let active = self.read_v3_active_step()?;

                self.write_slot_dpi(active, encoded)?;

                Ok(DpiApplied {
                    current: dpi,
                    writes_to: WriteTarget::Volatile,
                    confirmation: Confirmation::Unconfirmed,
                })
            }

            Protocol::V1 | Protocol::V4 => {
                self.write_slot_dpi(0, encoded)?;
                self.write_slot_dpi(1, encoded)?;

                Ok(DpiApplied {
                    current: dpi,
                    writes_to: WriteTarget::Volatile,
                    confirmation: Confirmation::Unconfirmed,
                })
            }
        }
    }

    pub fn set_steps(&mut self, steps: &[u16], active: usize) -> Result<StepsApplied> {
        validate_steps_shape(steps, active)?;

        if steps.len() > usize::from(self.model.max_steps) {
            return Err(Error::InvalidSteps);
        }

        let mut encoded = Vec::with_capacity(steps.len());

        for &dpi in steps {
            encoded.push(
                self.model
                    .dpi
                    .encode(dpi)
                    .ok_or(Error::OutOfRange { dpi })?,
            );
        }

        for (slot, &raw) in encoded.iter().enumerate() {
            self.write_slot_dpi(slot, raw)?;
        }

        if encoded.len() == 1 {
            self.write_slot_dpi(1, encoded[0])?;
        }

        let confirmation = match self.model.protocol {
            Protocol::V2 => {
                let (_, slots) = self.read_v2_settings()?;

                for (slot, &expected) in steps.iter().enumerate() {
                    if slots[slot] != expected {
                        return Err(Error::NotConfirmed {
                            asked: expected,
                            read_back: slots[slot],
                        });
                    }
                }

                Confirmation::Confirmed
            }

            Protocol::V1 | Protocol::V3 | Protocol::V4 => Confirmation::Unconfirmed,
        };

        Ok(StepsApplied {
            current: steps[active],
            steps: steps.to_vec(),
            active,
            writes_to: WriteTarget::Volatile,
            confirmation,
        })
    }

    pub fn set_report_rate(&mut self, hz: u16) -> Result<ReportRateApplied> {
        if !self.model.report_rates.contains(&hz) {
            return Err(Error::NotARate { hz });
        }

        let report = match self.model.protocol {
            Protocol::V1 => {
                let mut buf = [0_u8; REPORT_SIZE_SHORT];

                buf[0] = REPORT_ID_UNNUMBERED;
                buf[1] = CMD_RATE_V1;
                buf[3] = encode_rate_v1_v4(hz).ok_or(Error::NotARate { hz })?;
                buf.to_vec()
            }

            Protocol::V2 => {
                let mut buf = [0_u8; REPORT_SIZE_LONG];

                buf[0] = REPORT_ID_UNNUMBERED;
                buf[1] = CMD_RATE_V2;
                buf[3] = (1000 / hz) as u8;
                buf.to_vec()
            }

            Protocol::V3 => {
                let mut buf = [0_u8; REPORT_SIZE_LONG];

                buf[0] = REPORT_ID_UNNUMBERED;
                buf[1] = CMD_RATE_V3;
                buf[3] = (1000 / hz) as u8;
                buf.to_vec()
            }

            Protocol::V4 => {
                let mut buf = [0_u8; REPORT_SIZE_SHORT];

                buf[0] = REPORT_ID_UNNUMBERED;
                buf[1] = CMD_RATE_V4;
                buf[3] = encode_rate_v1_v4(hz).ok_or(Error::NotARate { hz })?;
                buf.to_vec()
            }
        };

        self.line.pause(WRITE_PAUSE);
        self.line.send(&report)?;

        Ok(ReportRateApplied {
            current_hz: hz,
            writes_to: WriteTarget::Volatile,
            confirmation: Confirmation::Unconfirmed,
        })
    }

    fn write_slot_dpi(&mut self, slot: usize, encoded: u8) -> Result<()> {
        let slot_wire = u8::try_from(slot + 1).map_err(|_| Error::InvalidSteps)?;
        let report = match self.model.protocol {
            Protocol::V1 => {
                let mut buf = [0_u8; REPORT_SIZE_SHORT];

                buf[0] = REPORT_ID_UNNUMBERED;
                buf[1] = CMD_DPI_V1;
                buf[2] = slot_wire;
                buf[3] = encoded;
                buf.to_vec()
            }

            Protocol::V2 => {
                let mut buf = [0_u8; REPORT_SIZE_LONG];

                buf[0] = REPORT_ID_UNNUMBERED;
                buf[1] = CMD_DPI_V2;
                buf[3] = slot_wire;
                buf[4] = encoded;
                buf[7] = 0x42;
                buf.to_vec()
            }

            Protocol::V3 => {
                let mut buf = [0_u8; REPORT_SIZE_LONG];

                buf[0] = REPORT_ID_UNNUMBERED;
                buf[1] = CMD_DPI_V3;
                buf[3] = slot_wire;
                buf[4] = encoded;
                buf[6] = 0x42;
                buf.to_vec()
            }

            Protocol::V4 => {
                let mut buf = [0_u8; REPORT_SIZE_LONG];

                buf[0] = REPORT_ID_UNNUMBERED;
                buf[1] = CMD_DPI_V4;
                buf[2] = slot_wire;
                buf[3] = encoded;
                buf.to_vec()
            }
        };

        self.line.pause(WRITE_PAUSE);
        self.line.send(&report)
    }

    fn read_v2_settings(&mut self) -> Result<(usize, [u16; 2])> {
        let mut request = [0_u8; REPORT_SIZE_LONG];

        request[0] = REPORT_ID_UNNUMBERED;
        request[1] = CMD_SETTINGS_V2;

        self.line.pause(WRITE_PAUSE);
        self.line.send(&request)?;

        let reply = self.recv_bounded(6)?;
        let active_raw = reply[1];

        if !(1..=2).contains(&active_raw) {
            return Err(Error::BadAnswer);
        }

        let slot0 = 100_u16.saturating_mul(1 + u16::from(reply[2]));
        let slot1 = 100_u16.saturating_mul(1 + u16::from(reply[4]));

        if !self.model.dpi.contains(slot0) || !self.model.dpi.contains(slot1) {
            return Err(Error::BadAnswer);
        }

        Ok((usize::from(active_raw - 1), [slot0, slot1]))
    }

    fn read_v3_active_step(&mut self) -> Result<usize> {
        let mut request = [0_u8; REPORT_SIZE_LONG];

        request[0] = REPORT_ID_UNNUMBERED;
        request[1] = CMD_SETTINGS_V3;

        self.line.pause(WRITE_PAUSE);
        self.line.send(&request)?;

        let reply = self.recv_bounded(1)?;
        let active_raw = reply[0];

        if !(1..=2).contains(&active_raw) {
            return Err(Error::BadAnswer);
        }

        Ok(usize::from(active_raw - 1))
    }

    fn recv_bounded(&mut self, min_len: usize) -> Result<Vec<u8>> {
        let deadline = Instant::now() + self.timeout;
        let mut discarded = 0;

        loop {
            let reply = self.line.recv(deadline)?;

            if reply.len() >= min_len && reply.len() <= REPORT_SIZE_LONG {
                return Ok(reply);
            }

            discarded += 1;

            if discarded > MOST_DISCARDED_REPORTS {
                return Err(Error::Flooded);
            }
        }
    }
}

const fn encode_rate_v1_v4(hz: u16) -> Option<u8> {
    match hz {
        1000 => Some(0x01),
        500 => Some(0x02),
        250 => Some(0x03),
        125 => Some(0x04),
        _ => None,
    }
}
