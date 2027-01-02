use std::time::{Duration, Instant};

use crate::{
    descriptor::PAGE_GENERIC_DESKTOP,
    error::{Error, Result},
    hidpp::validate_steps_shape,
    line::Line,
    sysfs::SysfsNode,
    types::{
        Battery, BatteryLevel, BatterySource, BatteryState, Confirmation, DpiApplied, DpiChoices,
        DpiRange, DpiState, DpiStorage, Mouse, MouseAddress, MouseIdentity, RAZER_VENDOR_ID,
        ReportRateApplied, ReportRateState, StepsApplied, Transport, WriteTarget,
    },
};

pub const REPORT_LEN: usize = 90;
pub const FRAME_LEN: usize = REPORT_LEN + 1;
pub const MAX_DPI_STAGES: u8 = 5;

const MAX_ARGS: usize = 80;
const VARSTORE: u8 = 0x01;
const NOSTORE: u8 = 0x00;

const STATUS_NEW: u8 = 0x00;
const STATUS_BUSY: u8 = 0x01;
const STATUS_SUCCESS: u8 = 0x02;
const STATUS_FAILURE: u8 = 0x03;
const STATUS_TIMEOUT: u8 = 0x04;
const STATUS_NOT_SUPPORTED: u8 = 0x05;

const CLASS_INFO: u8 = 0x00;
const CLASS_DPI: u8 = 0x04;
const CLASS_POWER: u8 = 0x07;

const CMD_GET_SERIAL: u8 = 0x82;
const CMD_SET_POLL_V1: u8 = 0x05;
const CMD_GET_POLL_V1: u8 = 0x85;
const CMD_SET_POLL_V2: u8 = 0x40;
const CMD_GET_POLL_V2: u8 = 0xc0;
const CMD_SET_DPI_XY: u8 = 0x05;
const CMD_GET_DPI_XY: u8 = 0x85;
const CMD_SET_DPI_STAGES: u8 = 0x06;
const CMD_GET_DPI_STAGES: u8 = 0x86;
const CMD_GET_BATTERY: u8 = 0x80;
const CMD_GET_CHARGING: u8 = 0x84;

const WAIT_WIRED_US: u32 = 600;
const WAIT_RECEIVER_US: u32 = 31_000;
const WAIT_VIPER_US: u32 = 59_900;
const WAIT_ATHERIS_US: u32 = 400_000;

const MAX_ATTEMPTS: usize = 5;
const RETRY_DELAY: Duration = Duration::from_millis(10);
const DEFAULT_DEADLINE: Duration = Duration::from_millis(2500);

const RATES_V1: &[u16] = &[125, 500, 1000];
const RATES_V2: &[u16] = &[125, 500, 1000, 2000, 4000, 8000];
const PAGE_VENDOR: u16 = 0xff00;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PollProtocol {
    None,
    V1 { tx: u8 },
    V2 { tx: u8, second_tx: u8 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatterySupport {
    None,
    Rechargeable { tx: u8 },
    ReplaceableCell { tx: u8 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Model {
    pub vendor: u16,
    pub product: u16,
    pub name: &'static str,
    pub interface: u8,
    pub usage_page: u16,
    pub dpi_min: u16,
    pub dpi_max: u16,
    pub dpi_step: u16,
    pub max_steps: u8,
    pub dpi_tx: u8,
    pub stages_tx: Option<u8>,
    pub serial_tx: Option<u8>,
    pub poll: PollProtocol,
    pub battery: BatterySupport,
    pub wait_us: u32,
}

impl Model {
    pub const fn dpi_range(&self) -> DpiRange {
        DpiRange {
            min: self.dpi_min,
            max: self.dpi_max,
            step: self.dpi_step,
        }
    }

    pub const fn supported_rates(&self) -> &'static [u16] {
        match self.poll {
            PollProtocol::None => &[],
            PollProtocol::V1 { .. } => RATES_V1,
            PollProtocol::V2 { .. } => RATES_V2,
        }
    }

    pub const fn has_battery(&self) -> bool {
        !matches!(self.battery, BatterySupport::None)
    }
}

pub const MODELS: &[Model] = &[
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x005c,
        name: "Razer DeathAdder Elite",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 16_000,
        dpi_step: 50,
        max_steps: 1,
        dpi_tx: 0x3f,
        stages_tx: None,
        serial_tx: Some(0x3f),
        poll: PollProtocol::V1 { tx: 0x3f },
        battery: BatterySupport::None,
        wait_us: WAIT_WIRED_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x0064,
        name: "Razer Basilisk",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 16_000,
        dpi_step: 50,
        max_steps: 1,
        dpi_tx: 0x3f,
        stages_tx: None,
        serial_tx: Some(0x3f),
        poll: PollProtocol::V1 { tx: 0x3f },
        battery: BatterySupport::None,
        wait_us: WAIT_WIRED_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x0067,
        name: "Razer Naga Trinity",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 16_000,
        dpi_step: 50,
        max_steps: 1,
        dpi_tx: 0xff,
        stages_tx: None,
        serial_tx: Some(0xff),
        poll: PollProtocol::V1 { tx: 0xff },
        battery: BatterySupport::None,
        wait_us: WAIT_WIRED_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x006e,
        name: "Razer DeathAdder Essential",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 6400,
        dpi_step: 50,
        max_steps: 1,
        dpi_tx: 0xff,
        stages_tx: None,
        serial_tx: Some(0xff),
        poll: PollProtocol::V1 { tx: 0xff },
        battery: BatterySupport::None,
        wait_us: WAIT_WIRED_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x0078,
        name: "Razer Viper",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 16_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0xff,
        stages_tx: Some(0xff),
        serial_tx: Some(0xff),
        poll: PollProtocol::V1 { tx: 0xff },
        battery: BatterySupport::None,
        wait_us: WAIT_WIRED_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x007a,
        name: "Razer Viper Ultimate (Wired)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 20_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0xff,
        stages_tx: Some(0xff),
        serial_tx: Some(0xff),
        poll: PollProtocol::V1 { tx: 0xff },
        battery: BatterySupport::Rechargeable { tx: 0xff },
        wait_us: WAIT_VIPER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x007b,
        name: "Razer Viper Ultimate (Wireless)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 20_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0xff,
        stages_tx: Some(0xff),
        serial_tx: Some(0xff),
        poll: PollProtocol::V1 { tx: 0xff },
        battery: BatterySupport::Rechargeable { tx: 0xff },
        wait_us: WAIT_VIPER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x007c,
        name: "Razer DeathAdder V2 Pro (Wired)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 20_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x3f,
        stages_tx: Some(0xff),
        serial_tx: Some(0x3f),
        poll: PollProtocol::V1 { tx: 0x3f },
        battery: BatterySupport::Rechargeable { tx: 0x3f },
        wait_us: WAIT_VIPER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x007d,
        name: "Razer DeathAdder V2 Pro (Wireless)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 20_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x3f,
        stages_tx: Some(0xff),
        serial_tx: Some(0x3f),
        poll: PollProtocol::V1 { tx: 0x3f },
        battery: BatterySupport::Rechargeable { tx: 0x3f },
        wait_us: WAIT_VIPER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x0083,
        name: "Razer Basilisk X HyperSpeed",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 16_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0xff,
        stages_tx: Some(0xff),
        serial_tx: Some(0xff),
        poll: PollProtocol::V1 { tx: 0xff },
        battery: BatterySupport::ReplaceableCell { tx: 0xff },
        wait_us: WAIT_RECEIVER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x0084,
        name: "Razer DeathAdder V2",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 20_000,
        dpi_step: 50,
        max_steps: 1,
        dpi_tx: 0x3f,
        stages_tx: None,
        serial_tx: Some(0x3f),
        poll: PollProtocol::V1 { tx: 0x3f },
        battery: BatterySupport::None,
        wait_us: WAIT_WIRED_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x0085,
        name: "Razer Basilisk V2",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 20_000,
        dpi_step: 50,
        max_steps: 1,
        dpi_tx: 0x1f,
        stages_tx: None,
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::None,
        wait_us: WAIT_WIRED_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x0086,
        name: "Razer Basilisk Ultimate (Wired)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 20_000,
        dpi_step: 50,
        max_steps: 1,
        dpi_tx: 0x1f,
        stages_tx: None,
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0xff },
        battery: BatterySupport::Rechargeable { tx: 0x1f },
        wait_us: WAIT_RECEIVER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x0088,
        name: "Razer Basilisk Ultimate (Wireless)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 20_000,
        dpi_step: 50,
        max_steps: 1,
        dpi_tx: 0x1f,
        stages_tx: None,
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0xff },
        battery: BatterySupport::Rechargeable { tx: 0x1f },
        wait_us: WAIT_RECEIVER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x008a,
        name: "Razer Viper Mini",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 8500,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0xff,
        stages_tx: Some(0xff),
        serial_tx: Some(0xff),
        poll: PollProtocol::V1 { tx: 0xff },
        battery: BatterySupport::None,
        wait_us: WAIT_WIRED_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x008c,
        name: "Razer DeathAdder V2 Mini",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 8500,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x3f,
        stages_tx: Some(0xff),
        serial_tx: Some(0x3f),
        poll: PollProtocol::V1 { tx: 0x3f },
        battery: BatterySupport::None,
        wait_us: WAIT_WIRED_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x008f,
        name: "Razer Naga Pro (Wired)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 20_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::Rechargeable { tx: 0x1f },
        wait_us: WAIT_WIRED_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x0090,
        name: "Razer Naga Pro (Wireless)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 20_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::Rechargeable { tx: 0x1f },
        wait_us: WAIT_RECEIVER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x0091,
        name: "Razer Viper 8KHz",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 20_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0xff,
        stages_tx: Some(0xff),
        serial_tx: Some(0xff),
        poll: PollProtocol::V2 {
            tx: 0x1f,
            second_tx: 0xff,
        },
        battery: BatterySupport::None,
        wait_us: WAIT_WIRED_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x0094,
        name: "Razer Orochi V2 (Receiver)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 18_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::ReplaceableCell { tx: 0x1f },
        wait_us: WAIT_ATHERIS_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x0095,
        name: "Razer Orochi V2 (Bluetooth)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 18_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::ReplaceableCell { tx: 0x1f },
        wait_us: WAIT_ATHERIS_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x0096,
        name: "Razer Naga X",
        interface: 3,
        usage_page: PAGE_VENDOR,
        dpi_min: 100,
        dpi_max: 18_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0xff),
        serial_tx: Some(0x08),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::None,
        wait_us: WAIT_WIRED_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x0098,
        name: "Razer DeathAdder Essential (2021)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 6400,
        dpi_step: 50,
        max_steps: 1,
        dpi_tx: 0xff,
        stages_tx: None,
        serial_tx: Some(0xff),
        poll: PollProtocol::V1 { tx: 0xff },
        battery: BatterySupport::None,
        wait_us: WAIT_WIRED_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x0099,
        name: "Razer Basilisk V3",
        interface: 3,
        usage_page: PAGE_VENDOR,
        dpi_min: 100,
        dpi_max: 26_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0xff),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::None,
        wait_us: WAIT_WIRED_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x009c,
        name: "Razer DeathAdder V2 X HyperSpeed",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 14_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::ReplaceableCell { tx: 0x1f },
        wait_us: WAIT_RECEIVER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x00a3,
        name: "Razer Cobra",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 8500,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0xff,
        stages_tx: Some(0xff),
        serial_tx: Some(0xff),
        poll: PollProtocol::V1 { tx: 0xff },
        battery: BatterySupport::None,
        wait_us: WAIT_WIRED_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x00a5,
        name: "Razer Viper V2 Pro (Wired)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 30_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::Rechargeable { tx: 0x1f },
        wait_us: WAIT_RECEIVER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x00a6,
        name: "Razer Viper V2 Pro (Wireless)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 30_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::Rechargeable { tx: 0x1f },
        wait_us: WAIT_RECEIVER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x00a7,
        name: "Razer Naga V2 Pro (Wired)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 30_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::Rechargeable { tx: 0x1f },
        wait_us: WAIT_RECEIVER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x00a8,
        name: "Razer Naga V2 Pro (Wireless)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 30_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::Rechargeable { tx: 0x1f },
        wait_us: WAIT_RECEIVER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x00aa,
        name: "Razer Basilisk V3 Pro (Wired)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 30_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::Rechargeable { tx: 0x1f },
        wait_us: WAIT_RECEIVER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x00ab,
        name: "Razer Basilisk V3 Pro (Wireless)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 30_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::Rechargeable { tx: 0x1f },
        wait_us: WAIT_RECEIVER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x00af,
        name: "Razer Cobra Pro (Wired)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 30_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::Rechargeable { tx: 0x1f },
        wait_us: WAIT_RECEIVER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x00b0,
        name: "Razer Cobra Pro (Wireless)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 30_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::Rechargeable { tx: 0x1f },
        wait_us: WAIT_RECEIVER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x00b2,
        name: "Razer DeathAdder V3",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 30_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V2 {
            tx: 0x1f,
            second_tx: 0x1f,
        },
        battery: BatterySupport::None,
        wait_us: WAIT_WIRED_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x00b6,
        name: "Razer DeathAdder V3 Pro (Wired)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 35_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::Rechargeable { tx: 0x1f },
        wait_us: WAIT_RECEIVER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x00b7,
        name: "Razer DeathAdder V3 Pro (Wireless)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 35_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::Rechargeable { tx: 0x1f },
        wait_us: WAIT_RECEIVER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x00b8,
        name: "Razer Viper V3 HyperSpeed",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 30_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::ReplaceableCell { tx: 0x1f },
        wait_us: WAIT_VIPER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x00b9,
        name: "Razer Basilisk V3 X HyperSpeed",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 18_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::ReplaceableCell { tx: 0x1f },
        wait_us: WAIT_RECEIVER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x00be,
        name: "Razer DeathAdder V4 Pro (Wired)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 45_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V2 {
            tx: 0x1f,
            second_tx: 0x1f,
        },
        battery: BatterySupport::Rechargeable { tx: 0x1f },
        wait_us: WAIT_RECEIVER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x00bf,
        name: "Razer DeathAdder V4 Pro (Wireless)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 45_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V2 {
            tx: 0x1f,
            second_tx: 0x1f,
        },
        battery: BatterySupport::Rechargeable { tx: 0x1f },
        wait_us: WAIT_RECEIVER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x00c0,
        name: "Razer Viper V3 Pro (Wired)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 35_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::Rechargeable { tx: 0x1f },
        wait_us: WAIT_RECEIVER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x00c1,
        name: "Razer Viper V3 Pro (Wireless)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 35_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V2 {
            tx: 0x1f,
            second_tx: 0x1f,
        },
        battery: BatterySupport::Rechargeable { tx: 0x1f },
        wait_us: WAIT_VIPER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x00c4,
        name: "Razer DeathAdder V3 HyperSpeed (Wired)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 26_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::Rechargeable { tx: 0x1f },
        wait_us: WAIT_RECEIVER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x00c5,
        name: "Razer DeathAdder V3 HyperSpeed (Wireless)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 26_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::Rechargeable { tx: 0x1f },
        wait_us: WAIT_RECEIVER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x00cb,
        name: "Razer Basilisk V3 35K",
        interface: 3,
        usage_page: PAGE_VENDOR,
        dpi_min: 100,
        dpi_max: 35_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::None,
        wait_us: WAIT_WIRED_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x00cc,
        name: "Razer Basilisk V3 Pro 35K (Wired)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 35_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::Rechargeable { tx: 0x1f },
        wait_us: WAIT_RECEIVER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x00cd,
        name: "Razer Basilisk V3 Pro 35K (Wireless)",
        interface: 0,
        usage_page: PAGE_GENERIC_DESKTOP,
        dpi_min: 100,
        dpi_max: 35_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V1 { tx: 0x1f },
        battery: BatterySupport::Rechargeable { tx: 0x1f },
        wait_us: WAIT_RECEIVER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x00e5,
        name: "Razer Viper V4 Pro (Wired)",
        interface: 3,
        usage_page: PAGE_VENDOR,
        dpi_min: 100,
        dpi_max: 50_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V2 {
            tx: 0x1f,
            second_tx: 0x1f,
        },
        battery: BatterySupport::Rechargeable { tx: 0x1f },
        wait_us: WAIT_VIPER_US,
    },
    Model {
        vendor: RAZER_VENDOR_ID,
        product: 0x00e6,
        name: "Razer Viper V4 Pro (Wireless)",
        interface: 3,
        usage_page: PAGE_VENDOR,
        dpi_min: 100,
        dpi_max: 50_000,
        dpi_step: 50,
        max_steps: MAX_DPI_STAGES,
        dpi_tx: 0x1f,
        stages_tx: Some(0x1f),
        serial_tx: Some(0x1f),
        poll: PollProtocol::V2 {
            tx: 0x1f,
            second_tx: 0x1f,
        },
        battery: BatterySupport::Rechargeable { tx: 0x1f },
        wait_us: WAIT_VIPER_US,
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

    if model.usage_page == PAGE_GENERIC_DESKTOP {
        if !node.descriptor.has_mouse {
            return None;
        }
    } else if !node.descriptor.has_usage_page(model.usage_page) {
        return None;
    }

    Some(model)
}

pub fn calculate_crc(report: &[u8; REPORT_LEN]) -> u8 {
    report[2..88].iter().fold(0_u8, |acc, &byte| acc ^ byte)
}

pub fn build_report(
    tx: u8,
    command_class: u8,
    command_id: u8,
    data_size: u8,
    args: &[u8],
) -> [u8; REPORT_LEN] {
    let mut report = [0_u8; REPORT_LEN];

    report[0] = STATUS_NEW;
    report[1] = tx;
    report[5] = data_size;
    report[6] = command_class;
    report[7] = command_id;

    let copy_len = args.len().min(MAX_ARGS);

    report[8..8 + copy_len].copy_from_slice(&args[..copy_len]);
    report[88] = calculate_crc(&report);
    report
}

pub struct Session<'a, L: Line + ?Sized> {
    line: &'a mut L,
    model: &'static Model,
    deadline_span: Duration,
}

impl<'a, L: Line + ?Sized> Session<'a, L> {
    pub fn new(line: &'a mut L, model: &'static Model) -> Self {
        Self {
            line,
            model,
            deadline_span: DEFAULT_DEADLINE,
        }
    }

    pub fn exchange(
        &mut self,
        tx: u8,
        command_class: u8,
        command_id: u8,
        data_size: u8,
        args: &[u8],
    ) -> Result<[u8; REPORT_LEN]> {
        if usize::from(data_size) > MAX_ARGS || args.len() > MAX_ARGS {
            return Err(Error::BadAnswer);
        }

        let request = build_report(tx, command_class, command_id, data_size, args);
        let mut frame = [0_u8; FRAME_LEN];

        frame[0] = 0x00;
        frame[1..].copy_from_slice(&request);

        let deadline = Instant::now() + self.deadline_span;
        let wait = Duration::from_micros(u64::from(self.model.wait_us));
        let mut last_status: Option<u8> = None;
        let mut mismatch_count: usize = 0;

        for attempt in 0..MAX_ATTEMPTS {
            if Instant::now() >= deadline {
                return Err(Error::NoAnswerInTime);
            }

            if attempt > 0 {
                self.line.pause(RETRY_DELAY);
            }

            self.line.send_feature(&frame)?;
            self.line.pause(wait);

            let reply = self.line.get_feature(0x00, FRAME_LEN)?;

            if reply.len() != FRAME_LEN || reply[0] != 0x00 {
                return Err(Error::BadAnswer);
            }

            let mut report = [0_u8; REPORT_LEN];

            report.copy_from_slice(&reply[1..]);

            if calculate_crc(&report) != report[88] || usize::from(report[5]) > MAX_ARGS {
                return Err(Error::BadAnswer);
            }

            if report[2] != request[2]
                || report[3] != request[3]
                || report[6] != request[6]
                || report[7] != request[7]
            {
                mismatch_count += 1;
                continue;
            }

            match report[0] {
                STATUS_SUCCESS => return Ok(report),
                STATUS_BUSY => last_status = Some(STATUS_BUSY),

                STATUS_FAILURE => {
                    return Err(Error::ProtocolError {
                        code: STATUS_FAILURE,
                    });
                }

                STATUS_TIMEOUT => return Err(Error::Asleep),
                STATUS_NOT_SUPPORTED => return Err(Error::FeatureNotSupported),
                _ => return Err(Error::BadAnswer),
            }
        }

        if mismatch_count >= MAX_ATTEMPTS {
            return Err(Error::Flooded);
        }

        if last_status == Some(STATUS_BUSY) {
            return Err(Error::Busy);
        }

        Err(Error::BadAnswer)
    }

    pub fn read_mouse(
        &mut self,
        address: MouseAddress,
        fallback_serial: Option<String>,
        transport: Transport,
    ) -> Result<Mouse> {
        let serial = self.read_serial()?.or(fallback_serial);
        let (dpi_x, dpi_y) = self.read_dpi_xy()?;

        let dpi = Some(DpiState {
            current: dpi_x,
            current_known: true,
            current_y: (dpi_y > 0 && dpi_y != dpi_x).then_some(dpi_y),
            default: None,
            supported: DpiChoices::Range(self.model.dpi_range()),
            max_steps: self.model.max_steps,
            writes_to: WriteTarget::DeviceMemory,
        });
        let report_rate = self.read_report_rate()?;
        let battery = self.read_battery()?;

        Ok(Mouse {
            address,
            identity: MouseIdentity {
                vendor: self.model.vendor,
                product: self.model.product,
                unit_id: None,
                serial,
            },
            name: self.model.name.to_owned(),
            transport,
            storage: DpiStorage::DeviceMemoryOnly,
            dpi,
            report_rate,
            battery,
        })
    }

    pub fn set_dpi(&mut self, dpi: u16) -> Result<DpiApplied> {
        if !self.model.dpi_range().contains(dpi) {
            return Err(Error::OutOfRange { dpi });
        }

        let [hi, lo] = dpi.to_be_bytes();

        let args = [VARSTORE, hi, lo, hi, lo, 0, 0];

        let _ = self.exchange(self.model.dpi_tx, CLASS_DPI, CMD_SET_DPI_XY, 0x07, &args)?;

        let (read_back, _) = self.read_dpi_xy()?;

        if read_back != dpi {
            return Err(Error::NotConfirmed {
                asked: dpi,
                read_back,
            });
        }

        Ok(DpiApplied {
            current: read_back,
            writes_to: WriteTarget::DeviceMemory,
            confirmation: Confirmation::Confirmed,
        })
    }

    pub fn set_steps(&mut self, steps: &[u16], active: usize) -> Result<StepsApplied> {
        validate_steps_shape(steps, active)?;

        let Some(stages_tx) = self.model.stages_tx else {
            return Err(Error::FeatureNotSupported);
        };

        if steps.len() > usize::from(self.model.max_steps) {
            return Err(Error::InvalidSteps);
        }

        let range = self.model.dpi_range();

        for &step in steps {
            if !range.contains(step) {
                return Err(Error::OutOfRange { dpi: step });
            }
        }

        let mut args = [0_u8; 0x26];

        args[0] = VARSTORE;
        args[1] = (active + 1) as u8;
        args[2] = steps.len() as u8;

        for (index, &step) in steps.iter().enumerate() {
            let offset = 3 + index * 7;
            let [hi, lo] = step.to_be_bytes();

            args[offset] = index as u8;
            args[offset + 1] = hi;
            args[offset + 2] = lo;
            args[offset + 3] = hi;
            args[offset + 4] = lo;
        }

        let _ = self.exchange(stages_tx, CLASS_DPI, CMD_SET_DPI_STAGES, 0x26, &args)?;

        let (read_steps, read_active) = self.read_dpi_stages(stages_tx)?;

        if read_steps != steps || read_active != active {
            let asked = steps[active];
            let read_back = read_steps.get(read_active).copied().unwrap_or(0);

            return Err(Error::NotConfirmed { asked, read_back });
        }

        Ok(StepsApplied {
            current: read_steps[read_active],
            steps: read_steps,
            active: read_active,
            writes_to: WriteTarget::DeviceMemory,
            confirmation: Confirmation::Confirmed,
        })
    }

    pub fn set_report_rate(&mut self, hz: u16) -> Result<ReportRateApplied> {
        if !self.model.supported_rates().contains(&hz) {
            return Err(Error::NotARate { hz });
        }

        match self.model.poll {
            PollProtocol::None => return Err(Error::FeatureNotSupported),

            PollProtocol::V1 { tx } => {
                let code = encode_poll_v1(hz).ok_or(Error::NotARate { hz })?;
                let _ = self.exchange(tx, CLASS_INFO, CMD_SET_POLL_V1, 0x01, &[code])?;
            }

            PollProtocol::V2 { tx, second_tx } => {
                let code = encode_poll_v2(hz).ok_or(Error::NotARate { hz })?;
                let _ = self.exchange(tx, CLASS_INFO, CMD_SET_POLL_V2, 0x02, &[0x00, code])?;
                let _ =
                    self.exchange(second_tx, CLASS_INFO, CMD_SET_POLL_V2, 0x02, &[0x01, code])?;
            }
        }

        let read_back = self
            .read_report_rate()?
            .ok_or(Error::FeatureNotSupported)?
            .current_hz;

        if read_back != hz {
            return Err(Error::NotConfirmed {
                asked: hz,
                read_back,
            });
        }

        Ok(ReportRateApplied {
            current_hz: read_back,
            writes_to: WriteTarget::DeviceMemory,
            confirmation: Confirmation::Confirmed,
        })
    }

    fn read_serial(&mut self) -> Result<Option<String>> {
        let Some(tx) = self.model.serial_tx else {
            return Ok(None);
        };
        let reply = self.exchange(tx, CLASS_INFO, CMD_GET_SERIAL, 0x16, &[])?;
        let raw = &reply[8..30];
        let end = raw.iter().position(|&byte| byte == 0).unwrap_or(raw.len());

        let cleaned: String = raw[..end]
            .iter()
            .filter(|byte| byte.is_ascii_graphic())
            .map(|&byte| char::from(byte))
            .collect();

        Ok((!cleaned.is_empty()).then_some(cleaned))
    }

    fn read_dpi_xy(&mut self) -> Result<(u16, u16)> {
        let reply = self.exchange(
            self.model.dpi_tx,
            CLASS_DPI,
            CMD_GET_DPI_XY,
            0x07,
            &[NOSTORE],
        )?;
        let dpi_x = u16::from_be_bytes([reply[9], reply[10]]);
        let dpi_y = u16::from_be_bytes([reply[11], reply[12]]);

        if dpi_x == 0 || dpi_x > self.model.dpi_max {
            return Err(Error::BadAnswer);
        }

        Ok((dpi_x, dpi_y))
    }

    fn read_dpi_stages(&mut self, stages_tx: u8) -> Result<(Vec<u16>, usize)> {
        let reply = self.exchange(stages_tx, CLASS_DPI, CMD_GET_DPI_STAGES, 0x26, &[VARSTORE])?;
        let active_one_based = reply[9];
        let count = usize::from(reply[10]);

        if count == 0 || count > usize::from(MAX_DPI_STAGES) {
            return Err(Error::BadAnswer);
        }

        if active_one_based == 0 || usize::from(active_one_based) > count {
            return Err(Error::BadAnswer);
        }

        let mut steps = Vec::with_capacity(count);

        for index in 0..count {
            let offset = 8 + 4 + index * 7;

            if offset + 4 > 8 + usize::from(reply[5]) {
                return Err(Error::BadAnswer);
            }

            let dpi_x = u16::from_be_bytes([reply[offset], reply[offset + 1]]);

            if dpi_x == 0 {
                return Err(Error::BadAnswer);
            }

            steps.push(dpi_x);
        }

        Ok((steps, usize::from(active_one_based - 1)))
    }

    fn read_report_rate(&mut self) -> Result<Option<ReportRateState>> {
        let current_hz = match self.model.poll {
            PollProtocol::None => return Ok(None),

            PollProtocol::V1 { tx } => {
                let reply = self.exchange(tx, CLASS_INFO, CMD_GET_POLL_V1, 0x01, &[])?;

                decode_poll_v1(reply[8]).ok_or(Error::BadAnswer)?
            }

            PollProtocol::V2 { tx, .. } => {
                let reply = self.exchange(tx, CLASS_INFO, CMD_GET_POLL_V2, 0x01, &[])?;

                decode_poll_v2(reply[9]).ok_or(Error::BadAnswer)?
            }
        };

        Ok(Some(ReportRateState {
            current_hz,
            current_known: true,
            supported_hz: self.model.supported_rates().to_vec(),
            writes_to: WriteTarget::DeviceMemory,
        }))
    }

    fn read_battery(&mut self) -> Result<Option<Battery>> {
        let (tx, rechargeable) = match self.model.battery {
            BatterySupport::None => return Ok(None),
            BatterySupport::Rechargeable { tx } => (tx, true),
            BatterySupport::ReplaceableCell { tx } => (tx, false),
        };

        let level_reply = self.exchange(tx, CLASS_POWER, CMD_GET_BATTERY, 0x02, &[])?;
        let raw_level = level_reply[9];
        let percent = ((u16::from(raw_level) * 100) / 255) as u8;

        let state = if rechargeable {
            let charging_reply = self.exchange(tx, CLASS_POWER, CMD_GET_CHARGING, 0x02, &[])?;

            match charging_reply[9] {
                0 => BatteryState::Discharging,
                1 => BatteryState::Charging,
                _ => BatteryState::Unknown,
            }
        } else {
            BatteryState::Discharging
        };

        Ok(Some(Battery {
            percent: Some(percent),
            level: Some(level_from_percent(percent)),
            state,
            millivolts: None,
            source: BatterySource::Direct,
        }))
    }
}

const fn encode_poll_v1(hz: u16) -> Option<u8> {
    match hz {
        1000 => Some(0x01),
        500 => Some(0x02),
        125 => Some(0x08),
        _ => None,
    }
}

const fn decode_poll_v1(raw: u8) -> Option<u16> {
    match raw {
        0x01 => Some(1000),
        0x02 => Some(500),
        0x08 => Some(125),
        _ => None,
    }
}

const fn encode_poll_v2(hz: u16) -> Option<u8> {
    match hz {
        8000 => Some(0x01),
        4000 => Some(0x02),
        2000 => Some(0x04),
        1000 => Some(0x08),
        500 => Some(0x10),
        250 => Some(0x20),
        125 => Some(0x40),
        _ => None,
    }
}

const fn decode_poll_v2(raw: u8) -> Option<u16> {
    match raw {
        0x01 => Some(8000),
        0x02 => Some(4000),
        0x04 => Some(2000),
        0x08 => Some(1000),
        0x10 => Some(500),
        0x20 => Some(250),
        0x40 => Some(125),
        _ => None,
    }
}

const fn level_from_percent(percent: u8) -> BatteryLevel {
    match percent {
        0..=10 => BatteryLevel::Critical,
        11..=30 => BatteryLevel::Low,
        31..=89 => BatteryLevel::Good,
        _ => BatteryLevel::Full,
    }
}
