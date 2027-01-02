mod descriptor;
mod error;
mod hidpp;
mod line;
#[cfg(any(test, feature = "stand-in"))]
pub mod stand_in;
mod sysfs;
#[cfg(test)]
mod tests;
mod types;

pub use crate::{
    descriptor::{DescriptorSummary, inspect_descriptor},
    error::{Error, Result},
    hidpp::{
        FEATURE_ADJUSTABLE_DPI, FEATURE_BATTERY_STATUS, FEATURE_BATTERY_VOLTAGE,
        FEATURE_DEVICE_FW_INFO, FEATURE_DEVICE_NAME, FEATURE_EXTENDED_ADJUSTABLE_DPI,
        FEATURE_EXTENDED_REPORT_RATE, FEATURE_ONBOARD_PROFILES, FEATURE_REPORT_RATE, FEATURE_ROOT,
        FEATURE_UNIFIED_BATTERY, LONG_LEN, REPORT_LONG, REPORT_SHORT, REPORT_VERY_LONG, SHORT_LEN,
        Session, VERY_LONG_LEN, parse_dpi_entries, validate_steps_shape,
    },
    line::{HidrawLine, Line},
    sysfs::{Devices, Machine, Mice, SysfsNode, receiver_kind_for},
    types::{
        Battery, BatteryLevel, BatterySource, BatteryState, DEVICE_DIRECT, DpiApplied, DpiChoices,
        DpiRange, DpiState, DpiStorage, LOGITECH_VENDOR_ID, ListedMouse, MOST_STEPS, Mouse,
        MouseAddress, MouseIdentity, ProfileControl, RECEIVER_SLOTS, ReceiverKind,
        ReportRateApplied, ReportRateState, Slot, StepsApplied, Transport, UnsupportedMouse,
        WriteTarget, is_valid_node_name,
    },
};
