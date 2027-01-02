pub mod apply;
pub mod battery;
pub mod device;
pub mod discovery;
pub mod error;
pub mod kind;
pub mod live;
pub mod math;
pub mod motors;
pub mod watch;

pub use vde_config::{
    AxisRange, Gamepad, GamepadButton, StickSettings, TriggerRange, TriggerSettings,
};

pub use crate::{
    apply::{
        ABS_CACHE_FILE, ENV_SDL_GAMECONTROLLERCONFIG, ENV_SDL_LINUX_DEADZONES, FactoryAbsCache,
        Gap, Mechanism, Reach, SESSION_ENV_FILE, SessionEnvironment, apply_all, apply_all_linux,
        apply_kernel_abs, reach_of, read_session_env_file, sdl_crc16, sdl_guid, sdl_mapping_for,
        session_env_path, session_environment, write_session_env_file,
    },
    battery::{Battery, BatteryStatus, battery_for_device},
    device::{
        AbsSetter, LinuxAbsSetter, LinuxPadDevice, MemoryAbsSetter, MotorCapabilities,
        MotorCommand, PadDevice, RawAbsInfo, RawSnapshot, StandInControl, StandInDevice,
        StandInLog,
    },
    discovery::{
        Access, Bits, Bus, Companion, CompanionKind, GamepadId, GamepadInfo, HardwareId, discover,
        discover_below, probe_access, sanitize_name, sanitize_serial,
    },
    error::{Error, Result},
    kind::{
        DriverConvention, FaceGlyph, FaceLabels, Kind, VENDOR_8BITDO, VENDOR_MICROSOFT,
        VENDOR_NINTENDO, VENDOR_SONY, button_from_keycode, classify_kind, driver_convention,
        keycode_for_button,
    },
    live::{DEFAULT_COALESCE, LiveOptions, LivePad, PadState, StickState, TriggerState},
    math::{
        AxisBounds, StickCalibrator, StickPoint, TriggerBounds, TriggerCalibrator, evaluate_stick,
        evaluate_trigger, normalize_axis, normalize_trigger, shape_stick, shape_trigger,
    },
    motors::{MAX_MOTOR_TEST_DURATION, MotorGuard, MotorTest, capabilities_of},
    watch::{HotplugSource, StandInHotplug, StandInHotplugControl, Watcher},
};
