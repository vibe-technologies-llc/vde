use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use evdev::AbsoluteAxisCode;
use vde_config::{Gamepad, GamepadButton, StickSettings, TriggerSettings};

use crate::{
    device::{AbsSetter, LinuxAbsSetter, RawAbsInfo},
    discovery::{Access, Bits, GamepadInfo, HardwareId},
    error::Result,
    kind::keycode_for_button,
};

pub const ENV_SDL_GAMECONTROLLERCONFIG: &str = "SDL_GAMECONTROLLERCONFIG";
pub const ENV_SDL_LINUX_DEADZONES: &str = "SDL_JOYSTICK_LINUX_DEADZONES";
pub const SESSION_ENV_FILE: &str = "vde/gamepads.env";
pub const ABS_CACHE_FILE: &str = "vde/gamepads-abs.state";

const MAX_ENV_FILE_BYTES: u64 = 65_536;
const MAX_ABS_CACHE_BYTES: u64 = 65_536;
const MAX_CACHED_CONNECTIONS: usize = 64;
const MAX_CACHED_AXES: usize = 16;
const MAX_CONNECTION_KEY_LEN: usize = 64;
const ABS_CACHE_HEADER: &str = "v1";

const BTN_JOYSTICK: u16 = 0x120;
const KEY_MAX: u16 = 0x2ff;
const ABS_MAX: u16 = 0x3f;

const MANAGED_AXES: [AbsoluteAxisCode; 6] = [
    AbsoluteAxisCode::ABS_X,
    AbsoluteAxisCode::ABS_Y,
    AbsoluteAxisCode::ABS_Z,
    AbsoluteAxisCode::ABS_RX,
    AbsoluteAxisCode::ABS_RY,
    AbsoluteAxisCode::ABS_RZ,
];

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Mechanism {
    KernelAbsInfo,
    SdlEnvironment,
    PreviewOnly,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Gap {
    AlreadyRunningPrograms,
    DirectHidrawReaders,
    NonSdlPrograms,
    CurveAndRadialShape,
    NoWritePermission,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reach {
    pub mechanisms: Vec<Mechanism>,
    pub gaps: Vec<Gap>,
}

pub fn reach_of(settings: &Gamepad, pad: &GamepadInfo) -> Reach {
    let clean = settings.sanitized();
    let mut mechanisms = Vec::new();
    let mut gaps = Vec::new();

    let has_abs_tuning = clean.left_stick.inner_dead_zone > 0.0
        || clean.left_stick.outer_dead_zone > 0.0
        || clean.left_stick.range_x.is_some()
        || clean.left_stick.range_y.is_some()
        || clean.right_stick.inner_dead_zone > 0.0
        || clean.right_stick.outer_dead_zone > 0.0
        || clean.right_stick.range_x.is_some()
        || clean.right_stick.range_y.is_some()
        || clean.left_trigger.inner_dead_zone > 0.0
        || clean.left_trigger.outer_dead_zone > 0.0
        || clean.left_trigger.range.is_some()
        || clean.right_trigger.inner_dead_zone > 0.0
        || clean.right_trigger.outer_dead_zone > 0.0
        || clean.right_trigger.range.is_some();

    let has_curve_or_radial = (clean.left_stick.curve - 1.0).abs() > f64::EPSILON
        || (clean.right_stick.curve - 1.0).abs() > f64::EPSILON
        || (clean.left_trigger.curve - 1.0).abs() > f64::EPSILON
        || (clean.right_trigger.curve - 1.0).abs() > f64::EPSILON
        || clean.left_stick.inner_dead_zone > 0.0
        || clean.right_stick.inner_dead_zone > 0.0;

    let has_sdl_remap = clean.has_sdl_remapping();

    if has_abs_tuning {
        mechanisms.push(Mechanism::KernelAbsInfo);
        push_unique(&mut gaps, Gap::AlreadyRunningPrograms);
        push_unique(&mut gaps, Gap::DirectHidrawReaders);

        if pad.access != Access::ReadWrite {
            push_unique(&mut gaps, Gap::NoWritePermission);
        }
    }

    if has_sdl_remap || clean.has_dead_zone() {
        mechanisms.push(Mechanism::SdlEnvironment);
        push_unique(&mut gaps, Gap::AlreadyRunningPrograms);
        push_unique(&mut gaps, Gap::DirectHidrawReaders);

        if has_sdl_remap {
            push_unique(&mut gaps, Gap::NonSdlPrograms);
        }
    }

    if has_curve_or_radial {
        mechanisms.push(Mechanism::PreviewOnly);
        push_unique(&mut gaps, Gap::CurveAndRadialShape);
    }

    Reach { mechanisms, gaps }
}

fn push_unique<T: PartialEq>(list: &mut Vec<T>, item: T) {
    if !list.contains(&item) {
        list.push(item);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FactoryAbsCache {
    originals: BTreeMap<String, BTreeMap<u16, RawAbsInfo>>,
}

impl FactoryAbsCache {
    pub fn cache_path(runtime_dir: &Path) -> PathBuf {
        runtime_dir.join(ABS_CACHE_FILE)
    }

    pub fn load(runtime_dir: &Path) -> Self {
        let path = Self::cache_path(runtime_dir);
        let Ok(file) = File::open(path) else {
            return Self::default();
        };
        let mut text = String::new();

        if file
            .take(MAX_ABS_CACHE_BYTES)
            .read_to_string(&mut text)
            .is_err()
        {
            return Self::default();
        }

        let mut lines = text.lines();

        if lines.next() != Some(ABS_CACHE_HEADER) {
            return Self::default();
        }

        let mut originals: BTreeMap<String, BTreeMap<u16, RawAbsInfo>> = BTreeMap::new();

        for line in lines {
            let mut parts = line.split('\t');

            let (
                Some(key),
                Some(axis),
                Some(min),
                Some(max),
                Some(fuzz),
                Some(flat),
                Some(resolution),
                None,
            ) = (
                parts.next(),
                parts.next(),
                parts.next(),
                parts.next(),
                parts.next(),
                parts.next(),
                parts.next(),
                parts.next(),
            )
            else {
                continue;
            };

            if !is_valid_connection_key(key) {
                continue;
            }

            let (Ok(axis), Ok(min), Ok(max), Ok(fuzz), Ok(flat), Ok(resolution)) = (
                axis.parse::<u16>(),
                min.parse::<i32>(),
                max.parse::<i32>(),
                fuzz.parse::<i32>(),
                flat.parse::<i32>(),
                resolution.parse::<i32>(),
            ) else {
                continue;
            };

            if !is_managed_axis(axis) || min >= max || fuzz < 0 || flat < 0 {
                continue;
            }

            if !originals.contains_key(key) && originals.len() >= MAX_CACHED_CONNECTIONS {
                continue;
            }

            let axes = originals.entry(key.to_owned()).or_default();

            if axes.len() < MAX_CACHED_AXES {
                axes.insert(
                    axis,
                    RawAbsInfo {
                        value: 0,
                        min,
                        max,
                        fuzz,
                        flat,
                        resolution,
                    },
                );
            }
        }

        Self { originals }
    }

    pub fn load_default() -> Self {
        std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .map(|dir| Self::load(&dir))
            .unwrap_or_default()
    }

    pub fn save(&self, runtime_dir: &Path) -> io::Result<()> {
        let path = Self::cache_path(runtime_dir);

        if self.originals.is_empty() {
            return match fs::remove_file(&path) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(error),
            };
        }

        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        let mut text = String::from(ABS_CACHE_HEADER);

        text.push('\n');

        for (key, axes) in &self.originals {
            if !is_valid_connection_key(key) {
                continue;
            }

            for (&axis, info) in axes {
                if !is_managed_axis(axis) || info.min >= info.max {
                    continue;
                }

                text.push_str(&format!(
                    "{key}\t{axis}\t{}\t{}\t{}\t{}\t{}\n",
                    info.min, info.max, info.fuzz, info.flat, info.resolution
                ));
            }
        }

        let tmp = path.with_extension("state.tmp");
        let mut file = File::create(&tmp)?;

        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(tmp, path)
    }

    pub fn forget_missing(&mut self, active_connections: &[String]) {
        self.originals
            .retain(|key, _| active_connections.iter().any(|active| active == key));
    }

    pub fn has_connection(&self, connection_key: &str) -> bool {
        self.originals.contains_key(connection_key)
    }

    pub fn originals_for(&self, connection_key: &str) -> BTreeMap<u16, RawAbsInfo> {
        self.originals
            .get(connection_key)
            .cloned()
            .unwrap_or_default()
    }

    pub fn insert_original(
        &mut self,
        connection_key: impl Into<String>,
        axis: AbsoluteAxisCode,
        info: RawAbsInfo,
    ) {
        self.originals
            .entry(connection_key.into())
            .or_default()
            .insert(axis.0, info);
    }

    pub fn remember_before_a_change(
        &mut self,
        pads: &[GamepadInfo],
        settings: &BTreeMap<String, Gamepad>,
        mut open_setter: impl FnMut(&GamepadInfo) -> Result<Box<dyn AbsSetter>>,
    ) -> bool {
        let mut has_learned = false;

        for pad in pads {
            let is_tuned = settings
                .get(pad.id.as_str())
                .is_some_and(|chosen| !chosen.is_usual());

            if !is_tuned || self.has_connection(&pad.connection_key) {
                continue;
            }

            let Ok(setter) = open_setter(pad) else {
                continue;
            };

            for axis in MANAGED_AXES {
                if pad.supported_abs.has(axis.0)
                    && let Ok(info) = setter.get_abs(axis)
                {
                    self.insert_original(&pad.connection_key, axis, info);
                    has_learned = true;
                }
            }
        }

        has_learned
    }

    pub fn restore_all(
        &mut self,
        pads: &[GamepadInfo],
        mut open_setter: impl FnMut(&GamepadInfo) -> Result<Box<dyn AbsSetter>>,
    ) {
        let usual = Gamepad::default();

        for pad in pads {
            if !self.has_connection(&pad.connection_key) {
                continue;
            }

            if let Ok(setter) = open_setter(pad) {
                let _ = apply_kernel_abs(pad, &usual, &*setter, self);
            }
        }

        self.originals.clear();
    }
}

fn is_valid_connection_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= MAX_CONNECTION_KEY_LEN
        && key
            .chars()
            .all(|ch| !ch.is_control() && !ch.is_whitespace())
}

fn is_managed_axis(axis: u16) -> bool {
    MANAGED_AXES.iter().any(|managed| managed.0 == axis)
}

pub fn apply_all(
    pads: &[GamepadInfo],
    settings: &BTreeMap<String, Gamepad>,
    cache: &mut FactoryAbsCache,
    mut open_setter: impl FnMut(&GamepadInfo) -> Result<Box<dyn AbsSetter>>,
) -> SessionEnvironment {
    let active_connections: Vec<String> =
        pads.iter().map(|pad| pad.connection_key.clone()).collect();

    cache.forget_missing(&active_connections);

    let usual = Gamepad::default();

    for pad in pads {
        let chosen = settings.get(pad.id.as_str());
        let needs_apply = chosen.is_some_and(|pad_settings| !pad_settings.is_usual())
            || cache.has_connection(&pad.connection_key);

        if !needs_apply {
            continue;
        }

        if let Ok(setter) = open_setter(pad) {
            let _ = apply_kernel_abs(pad, chosen.unwrap_or(&usual), &*setter, cache);
        }
    }

    session_environment(pads, settings)
}

pub fn apply_all_linux(
    pads: &[GamepadInfo],
    settings: &BTreeMap<String, Gamepad>,
    cache: &mut FactoryAbsCache,
) -> SessionEnvironment {
    apply_all(pads, settings, cache, |pad| {
        Ok(Box::new(LinuxAbsSetter::open(&pad.node)?))
    })
}

pub fn session_env_path(runtime_dir: &Path) -> PathBuf {
    runtime_dir.join(SESSION_ENV_FILE)
}

pub fn write_session_env_file(runtime_dir: &Path, env: &SessionEnvironment) -> io::Result<()> {
    let path = session_env_path(runtime_dir);

    if env.is_empty() {
        return match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        };
    }

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut bytes = Vec::new();

    for (key, value) in env.pairs() {
        bytes.extend_from_slice(key.as_bytes());
        bytes.push(b'=');
        bytes.extend_from_slice(value.as_bytes());
        bytes.push(0);
    }

    let tmp = path.with_extension("env.tmp");
    let mut file = File::create(&tmp)?;

    file.write_all(&bytes)?;
    file.sync_all()?;
    fs::rename(tmp, path)
}

pub fn read_session_env_file(runtime_dir: &Path) -> Vec<(String, String)> {
    let path = session_env_path(runtime_dir);
    let Ok(file) = File::open(path) else {
        return Vec::new();
    };
    let mut bytes = Vec::new();

    if file
        .take(MAX_ENV_FILE_BYTES)
        .read_to_end(&mut bytes)
        .is_err()
    {
        return Vec::new();
    }

    bytes
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
        .filter_map(|entry| std::str::from_utf8(entry).ok())
        .filter_map(|entry| entry.split_once('='))
        .filter(|(key, _)| matches!(*key, ENV_SDL_GAMECONTROLLERCONFIG | ENV_SDL_LINUX_DEADZONES))
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect()
}

pub fn apply_kernel_abs(
    pad: &GamepadInfo,
    settings: &Gamepad,
    setter: &dyn AbsSetter,
    cache: &mut FactoryAbsCache,
) -> Result<bool> {
    let clean = settings.sanitized();
    let conn_key = &pad.connection_key;
    let mut changed = false;
    let mut any_modified = false;

    let stick_axes = [
        (
            AbsoluteAxisCode::ABS_X,
            &clean.left_stick,
            clean.left_stick.range_x,
        ),
        (
            AbsoluteAxisCode::ABS_Y,
            &clean.left_stick,
            clean.left_stick.range_y,
        ),
        (
            AbsoluteAxisCode::ABS_RX,
            &clean.right_stick,
            clean.right_stick.range_x,
        ),
        (
            AbsoluteAxisCode::ABS_RY,
            &clean.right_stick,
            clean.right_stick.range_y,
        ),
    ];

    for (axis, stick, range) in stick_axes {
        if !pad.supported_abs.has(axis.0) {
            continue;
        }

        let current = setter.get_abs(axis)?;
        let original = *cache
            .originals
            .entry(conn_key.clone())
            .or_default()
            .entry(axis.0)
            .or_insert(current);
        let desired = desired_stick_abs(original, stick, range);

        if desired != original {
            any_modified = true;
        }

        if desired != current {
            setter.set_abs(axis, desired)?;
            changed = true;
        }
    }

    let trigger_axes = [
        (AbsoluteAxisCode::ABS_Z, &clean.left_trigger),
        (AbsoluteAxisCode::ABS_RZ, &clean.right_trigger),
    ];

    for (axis, trigger) in trigger_axes {
        if !pad.supported_abs.has(axis.0) {
            continue;
        }

        let current = setter.get_abs(axis)?;
        let original = *cache
            .originals
            .entry(conn_key.clone())
            .or_default()
            .entry(axis.0)
            .or_insert(current);
        let desired = desired_trigger_abs(original, trigger);

        if desired != original {
            any_modified = true;
        }

        if desired != current {
            setter.set_abs(axis, desired)?;
            changed = true;
        }
    }

    if !any_modified {
        cache.originals.remove(conn_key);
    }

    Ok(changed)
}

fn desired_stick_abs(
    original: RawAbsInfo,
    stick: &StickSettings,
    range: Option<vde_config::AxisRange>,
) -> RawAbsInfo {
    let (base_min, base_max) = match range {
        Some(range) if range.is_valid() => (range.min, range.max),
        _ => (original.min, original.max),
    };

    if base_min >= base_max {
        return original;
    }

    let span = f64::from(base_max) - f64::from(base_min);
    let half_span = span * 0.5;
    let trim = (half_span * stick.outer_dead_zone).round() as i64;
    let min = (i64::from(base_min) + trim).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    let max = (i64::from(base_max) - trim).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;

    if min >= max {
        return original;
    }

    let flat = if stick.inner_dead_zone > 0.0 {
        let effective_half = (f64::from(max) - f64::from(min)) * 0.5;

        (effective_half * stick.inner_dead_zone)
            .round()
            .clamp(0.0, effective_half) as i32
    } else {
        original.flat
    };

    RawAbsInfo {
        min,
        max,
        flat,
        ..original
    }
}

fn desired_trigger_abs(original: RawAbsInfo, trigger: &TriggerSettings) -> RawAbsInfo {
    let (base_min, base_max) = match trigger.range {
        Some(range) if range.is_valid() => (range.min, range.max),
        _ => (original.min, original.max),
    };

    if base_min >= base_max {
        return original;
    }

    let span = f64::from(base_max) - f64::from(base_min);
    let trim = (span * trigger.outer_dead_zone).round() as i64;
    let max = (i64::from(base_max) - trim).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;

    if base_min >= max {
        return original;
    }

    let flat = if trigger.inner_dead_zone > 0.0 {
        let effective_span = f64::from(max) - f64::from(base_min);

        (effective_span * trigger.inner_dead_zone)
            .round()
            .clamp(0.0, effective_span) as i32
    } else {
        original.flat
    };

    RawAbsInfo {
        min: base_min,
        max,
        flat,
        ..original
    }
}

pub fn sdl_crc16(bytes: &[u8]) -> u16 {
    let mut crc: u16 = 0;

    for &byte in bytes {
        crc ^= u16::from(byte);

        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xa001;
            } else {
                crc >>= 1;
            }
        }
    }

    crc
}

pub fn sdl_guid(hardware: HardwareId, crc: u16) -> String {
    let words = [
        hardware.bus,
        crc,
        hardware.vendor,
        0,
        hardware.product,
        0,
        hardware.version,
        0,
    ];
    let mut out = String::with_capacity(32);

    for word in words {
        let [lo, hi] = word.to_le_bytes();

        out.push_str(&format!("{lo:02x}{hi:02x}"));
    }

    out
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionEnvironment {
    pub sdl_gamecontrollerconfig: Option<String>,
    pub sdl_linux_deadzones: bool,
}

impl SessionEnvironment {
    pub fn is_empty(&self) -> bool {
        self.sdl_gamecontrollerconfig.is_none() && !self.sdl_linux_deadzones
    }

    pub fn pairs(&self) -> Vec<(&'static str, String)> {
        let mut pairs = Vec::new();

        if let Some(config) = &self.sdl_gamecontrollerconfig {
            pairs.push((ENV_SDL_GAMECONTROLLERCONFIG, config.clone()));
        }

        if self.sdl_linux_deadzones {
            pairs.push((ENV_SDL_LINUX_DEADZONES, "1".to_owned()));
        }

        pairs
    }
}

pub fn session_environment(
    pads: &[GamepadInfo],
    settings: &BTreeMap<String, Gamepad>,
) -> SessionEnvironment {
    let mut lines = Vec::new();
    let mut deadzones = false;

    for pad in pads {
        let Some(chosen) = settings.get(pad.id.as_str()) else {
            continue;
        };

        if chosen.has_dead_zone() {
            deadzones = true;
        }

        if let Some(mapping) = sdl_mapping_for(pad, chosen) {
            lines.push(mapping);
        }
    }

    if !deadzones && settings.values().any(Gamepad::has_dead_zone) {
        deadzones = true;
    }

    SessionEnvironment {
        sdl_gamecontrollerconfig: (!lines.is_empty()).then(|| lines.join("\n")),
        sdl_linux_deadzones: deadzones,
    }
}

pub fn sdl_mapping_for(pad: &GamepadInfo, settings: &Gamepad) -> Option<String> {
    let clean = settings.sanitized();

    if !clean.has_sdl_remapping() {
        return None;
    }

    let button_indices = sdl_button_indices(&pad.supported_keys);
    let axis_indices = sdl_axis_indices(&pad.supported_abs);
    let has_hat0 = pad.supported_abs.has(AbsoluteAxisCode::ABS_HAT0X.0)
        || pad.supported_abs.has(AbsoluteAxisCode::ABS_HAT0Y.0);

    let mut physical_for_logical: BTreeMap<GamepadButton, GamepadButton> = BTreeMap::new();

    for button in GamepadButton::ALL {
        let mapped = clean.buttons.get(&button).copied().unwrap_or(button);

        physical_for_logical.entry(mapped).or_insert(button);
    }

    let mut fields = Vec::new();

    for logical in GamepadButton::ALL {
        if matches!(
            logical,
            GamepadButton::LeftTrigger | GamepadButton::RightTrigger
        ) && (pad.supported_abs.has(AbsoluteAxisCode::ABS_Z.0)
            || pad.supported_abs.has(AbsoluteAxisCode::ABS_RZ.0))
        {
            continue;
        }

        let Some(sdl_name) = sdl_button_name(logical) else {
            continue;
        };
        let Some(physical) = physical_for_logical.get(&logical).copied() else {
            continue;
        };

        if let Some(source) =
            sdl_source_for_button(physical, pad.convention, &button_indices, has_hat0)
        {
            fields.push(format!("{sdl_name}:{source}"));
        }
    }

    let (lx_axis, ly_axis, rx_axis, ry_axis) = if clean.swap_sticks {
        (
            AbsoluteAxisCode::ABS_RX,
            AbsoluteAxisCode::ABS_RY,
            AbsoluteAxisCode::ABS_X,
            AbsoluteAxisCode::ABS_Y,
        )
    } else {
        (
            AbsoluteAxisCode::ABS_X,
            AbsoluteAxisCode::ABS_Y,
            AbsoluteAxisCode::ABS_RX,
            AbsoluteAxisCode::ABS_RY,
        )
    };

    for (name, axis, inverted) in [
        ("leftx", lx_axis, clean.left_stick.invert_x),
        ("lefty", ly_axis, clean.left_stick.invert_y),
        ("rightx", rx_axis, clean.right_stick.invert_x),
        ("righty", ry_axis, clean.right_stick.invert_y),
    ] {
        if let Some(index) = axis_indices.get(&axis.0) {
            let suffix = if inverted { "~" } else { "" };

            fields.push(format!("{name}:a{index}{suffix}"));
        }
    }

    let (lt_axis, lt_btn, rt_axis, rt_btn) = if clean.swap_triggers {
        (
            AbsoluteAxisCode::ABS_RZ,
            GamepadButton::RightTrigger,
            AbsoluteAxisCode::ABS_Z,
            GamepadButton::LeftTrigger,
        )
    } else {
        (
            AbsoluteAxisCode::ABS_Z,
            GamepadButton::LeftTrigger,
            AbsoluteAxisCode::ABS_RZ,
            GamepadButton::RightTrigger,
        )
    };

    for (name, axis, fallback_btn, inverted) in [
        ("lefttrigger", lt_axis, lt_btn, clean.left_trigger.invert),
        ("righttrigger", rt_axis, rt_btn, clean.right_trigger.invert),
    ] {
        if let Some(index) = axis_indices.get(&axis.0) {
            let suffix = if inverted { "~" } else { "" };

            fields.push(format!("{name}:a{index}{suffix}"));
        } else if let Some(source) =
            sdl_source_for_button(fallback_btn, pad.convention, &button_indices, has_hat0)
        {
            fields.push(format!("{name}:{source}"));
        }
    }

    if fields.is_empty() {
        return None;
    }

    let safe_name = sanitize_sdl_name(&pad.name);
    let body = fields.join(",");
    let crc = sdl_crc16(pad.name.as_bytes());
    let mut lines = Vec::new();

    if crc != 0 {
        let with_crc = sdl_guid(pad.hardware, crc);

        lines.push(format!("{with_crc},{safe_name},{body},platform:Linux,"));
    }

    let without_crc = sdl_guid(pad.hardware, 0);

    lines.push(format!("{without_crc},{safe_name},{body},platform:Linux,"));
    Some(lines.join("\n"))
}

fn sdl_button_indices(keys: &Bits) -> BTreeMap<u16, usize> {
    let mut map = BTreeMap::new();
    let mut next = 0;

    for code in BTN_JOYSTICK..KEY_MAX {
        if keys.has(code) {
            map.insert(code, next);
            next += 1;
        }
    }

    for code in 0..BTN_JOYSTICK {
        if keys.has(code) {
            map.insert(code, next);
            next += 1;
        }
    }

    map
}

fn sdl_axis_indices(abs: &Bits) -> BTreeMap<u16, usize> {
    let mut map = BTreeMap::new();
    let mut next = 0;

    for code in 0..=ABS_MAX {
        let is_hat =
            (AbsoluteAxisCode::ABS_HAT0X.0..=AbsoluteAxisCode::ABS_HAT3Y.0).contains(&code);
        let is_mt =
            (AbsoluteAxisCode::ABS_MT_SLOT.0..=AbsoluteAxisCode::ABS_MT_TOOL_Y.0).contains(&code);

        if !is_hat && !is_mt && abs.has(code) {
            map.insert(code, next);
            next += 1;
        }
    }

    map
}

fn sdl_source_for_button(
    button: GamepadButton,
    convention: crate::kind::DriverConvention,
    button_indices: &BTreeMap<u16, usize>,
    has_hat0: bool,
) -> Option<String> {
    if let Some(code) = keycode_for_button(button, convention)
        && let Some(index) = button_indices.get(&code.0)
    {
        return Some(format!("b{index}"));
    }

    if has_hat0 {
        return match button {
            GamepadButton::DpadUp => Some("h0.1".to_owned()),
            GamepadButton::DpadRight => Some("h0.2".to_owned()),
            GamepadButton::DpadDown => Some("h0.4".to_owned()),
            GamepadButton::DpadLeft => Some("h0.8".to_owned()),
            _ => None,
        };
    }

    None
}

const fn sdl_button_name(button: GamepadButton) -> Option<&'static str> {
    match button {
        GamepadButton::South => Some("a"),
        GamepadButton::East => Some("b"),
        GamepadButton::West => Some("x"),
        GamepadButton::North => Some("y"),
        GamepadButton::LeftBumper => Some("leftshoulder"),
        GamepadButton::RightBumper => Some("rightshoulder"),
        GamepadButton::LeftTrigger => Some("lefttrigger"),
        GamepadButton::RightTrigger => Some("righttrigger"),
        GamepadButton::Back => Some("back"),
        GamepadButton::Start => Some("start"),
        GamepadButton::Guide => Some("guide"),
        GamepadButton::LeftStick => Some("leftstick"),
        GamepadButton::RightStick => Some("rightstick"),
        GamepadButton::DpadUp => Some("dpup"),
        GamepadButton::DpadDown => Some("dpdown"),
        GamepadButton::DpadLeft => Some("dpleft"),
        GamepadButton::DpadRight => Some("dpright"),
        GamepadButton::Share => Some("misc1"),
        GamepadButton::Touchpad => Some("touchpad"),
        GamepadButton::Paddle1 => Some("paddle1"),
        GamepadButton::Paddle2 => Some("paddle2"),
        GamepadButton::Paddle3 => Some("paddle3"),
        GamepadButton::Paddle4 => Some("paddle4"),
    }
}

fn sanitize_sdl_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|ch| !ch.is_control() && *ch != ',')
        .collect();

    if cleaned.is_empty() {
        "Gamepad".to_owned()
    } else {
        cleaned
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, path::PathBuf};

    use evdev::{AbsoluteAxisCode, KeyCode};
    use vde_config::{AxisRange, Gamepad, GamepadButton, StickSettings, TriggerSettings};

    use super::{
        FactoryAbsCache, Gap, Mechanism, apply_kernel_abs, reach_of, sdl_crc16, sdl_guid,
        sdl_mapping_for, session_environment,
    };
    use crate::{
        device::{MemoryAbsSetter, RawAbsInfo},
        discovery::{Access, Bits, Bus, GamepadId, GamepadInfo, HardwareId},
        kind::{DriverConvention, Kind, VENDOR_MICROSOFT},
    };

    fn xbox_pad(access: Access) -> GamepadInfo {
        let hardware = HardwareId {
            bus: 0x0003,
            vendor: VENDOR_MICROSOFT,
            product: 0x0b12,
            version: 0x050f,
        };
        let keys: Bits = [
            KeyCode::BTN_SOUTH.0,
            KeyCode::BTN_EAST.0,
            KeyCode::BTN_NORTH.0,
            KeyCode::BTN_WEST.0,
            KeyCode::BTN_TL.0,
            KeyCode::BTN_TR.0,
            KeyCode::BTN_SELECT.0,
            KeyCode::BTN_START.0,
            KeyCode::BTN_MODE.0,
            KeyCode::BTN_THUMBL.0,
            KeyCode::BTN_THUMBR.0,
        ]
        .into_iter()
        .collect();
        let abs: Bits = [
            AbsoluteAxisCode::ABS_X.0,
            AbsoluteAxisCode::ABS_Y.0,
            AbsoluteAxisCode::ABS_Z.0,
            AbsoluteAxisCode::ABS_RX.0,
            AbsoluteAxisCode::ABS_RY.0,
            AbsoluteAxisCode::ABS_RZ.0,
            AbsoluteAxisCode::ABS_HAT0X.0,
            AbsoluteAxisCode::ABS_HAT0Y.0,
        ]
        .into_iter()
        .collect();

        GamepadInfo {
            id: GamepadId::from_hardware(None, hardware),
            connection_key: "input9".to_owned(),
            name: "Microsoft Xbox Series S|X Controller".to_owned(),
            node: PathBuf::from("/dev/input/event9"),
            sysfs_path: PathBuf::from("/sys/class/input/event9/device"),
            hardware,
            bus: Bus::Usb,
            driver: Some("xpad".to_owned()),
            kind: Kind::Xbox,
            convention: DriverConvention::XboxLabel,
            face_labels: Kind::Xbox.face_labels(),
            battery: None,
            companions: Vec::new(),
            access,
            supported_keys: keys,
            supported_abs: abs,
            supported_ff: Bits::default(),
        }
    }

    #[test]
    fn eviocsabs_writes_range_and_flat_and_restores_originals_when_reset() {
        let pad = xbox_pad(Access::ReadWrite);
        let original_x = RawAbsInfo {
            value: 0,
            min: -32768,
            max: 32767,
            fuzz: 16,
            flat: 128,
            resolution: 0,
        };
        let original_z = RawAbsInfo {
            value: 0,
            min: 0,
            max: 1023,
            fuzz: 0,
            flat: 0,
            resolution: 0,
        };

        let setter = MemoryAbsSetter::new([
            (AbsoluteAxisCode::ABS_X, original_x),
            (AbsoluteAxisCode::ABS_Y, original_x),
            (AbsoluteAxisCode::ABS_RX, original_x),
            (AbsoluteAxisCode::ABS_RY, original_x),
            (AbsoluteAxisCode::ABS_Z, original_z),
            (AbsoluteAxisCode::ABS_RZ, original_z),
        ]);
        let mut cache = FactoryAbsCache::default();

        let tuned = Gamepad {
            left_stick: StickSettings {
                inner_dead_zone: 0.2,
                outer_dead_zone: 0.1,
                range_x: Some(AxisRange {
                    min: -30000,
                    center: 0,
                    max: 30000,
                }),
                ..StickSettings::default()
            },
            left_trigger: TriggerSettings {
                inner_dead_zone: 0.1,
                ..TriggerSettings::default()
            },
            ..Gamepad::default()
        };

        assert!(apply_kernel_abs(&pad, &tuned, &setter, &mut cache).unwrap());

        let updated_x = setter.current(AbsoluteAxisCode::ABS_X).unwrap();
        let updated_z = setter.current(AbsoluteAxisCode::ABS_Z).unwrap();

        assert_eq!((updated_x.min, updated_x.max), (-27000, 27000));
        assert_eq!(updated_x.flat, 5400);
        assert_eq!(updated_z.flat, 102);

        assert!(!apply_kernel_abs(&pad, &tuned, &setter, &mut cache).unwrap());
        assert!(apply_kernel_abs(&pad, &Gamepad::default(), &setter, &mut cache).unwrap());
        assert_eq!(setter.current(AbsoluteAxisCode::ABS_X).unwrap(), original_x);
        assert_eq!(setter.current(AbsoluteAxisCode::ABS_Z).unwrap(), original_z);
    }

    #[test]
    fn sdl_guid_and_mapping_reflect_button_remaps_swaps_and_inversions() {
        let hw = HardwareId {
            bus: 0x0003,
            vendor: VENDOR_MICROSOFT,
            product: 0x028e,
            version: 0x0110,
        };

        assert_eq!(sdl_guid(hw, 0), "030000005e0400008e02000010010000");
        assert_ne!(sdl_crc16(b"Microsoft Xbox Series S|X Controller"), 0);

        let pad = xbox_pad(Access::ReadWrite);

        assert_eq!(sdl_mapping_for(&pad, &Gamepad::default()), None);

        let tuned = Gamepad {
            left_stick: StickSettings {
                invert_y: true,
                inner_dead_zone: 0.15,
                ..StickSettings::default()
            },
            swap_sticks: true,
            buttons: BTreeMap::from([
                (GamepadButton::South, GamepadButton::East),
                (GamepadButton::East, GamepadButton::South),
            ]),
            ..Gamepad::default()
        };

        let mapping = sdl_mapping_for(&pad, &tuned).unwrap();

        assert!(mapping.contains("a:b1"));
        assert!(mapping.contains("b:b0"));
        assert!(mapping.contains("x:b2"));
        assert!(mapping.contains("y:b3"));
        assert!(mapping.contains("leftx:a3"));
        assert!(mapping.contains("lefty:a4~"));
        assert!(mapping.contains("rightx:a0"));
        assert!(mapping.contains("righty:a1"));
        assert!(mapping.contains("dpup:h0.1"));
        assert!(mapping.contains("platform:Linux,"));

        let env = session_environment(
            std::slice::from_ref(&pad),
            &BTreeMap::from([(pad.id.as_str().to_owned(), tuned)]),
        );

        assert!(env.sdl_gamecontrollerconfig.is_some());
        assert!(env.sdl_linux_deadzones);
    }

    #[test]
    fn reach_reports_exact_mechanisms_and_typed_gaps() {
        let writable = xbox_pad(Access::ReadWrite);
        let denied = xbox_pad(Access::PermissionDenied);

        assert_eq!(reach_of(&Gamepad::default(), &writable).mechanisms, []);
        assert_eq!(reach_of(&Gamepad::default(), &writable).gaps, []);

        let tuned = Gamepad {
            left_stick: StickSettings {
                inner_dead_zone: 0.15,
                curve: 1.8,
                ..StickSettings::default()
            },
            buttons: BTreeMap::from([(GamepadButton::South, GamepadButton::East)]),
            ..Gamepad::default()
        };

        let reach = reach_of(&tuned, &writable);

        assert!(reach.mechanisms.contains(&Mechanism::KernelAbsInfo));
        assert!(reach.mechanisms.contains(&Mechanism::SdlEnvironment));
        assert!(reach.mechanisms.contains(&Mechanism::PreviewOnly));
        assert!(reach.gaps.contains(&Gap::AlreadyRunningPrograms));
        assert!(reach.gaps.contains(&Gap::DirectHidrawReaders));
        assert!(reach.gaps.contains(&Gap::NonSdlPrograms));
        assert!(reach.gaps.contains(&Gap::CurveAndRadialShape));
        assert!(!reach.gaps.contains(&Gap::NoWritePermission));

        let blocked = reach_of(&tuned, &denied);

        assert!(blocked.gaps.contains(&Gap::NoWritePermission));
    }

    #[test]
    fn session_env_file_round_trips_filters_unknown_keys_and_clears_when_empty() {
        let dir = std::env::temp_dir().join(format!("vde-pads-env-{}", std::process::id()));

        let _ = std::fs::remove_dir_all(&dir);

        let env = super::SessionEnvironment {
            sdl_gamecontrollerconfig: Some("line1\nline2".to_owned()),
            sdl_linux_deadzones: true,
        };

        super::write_session_env_file(&dir, &env).unwrap();

        let read = super::read_session_env_file(&dir);

        assert_eq!(
            read,
            vec![
                (
                    super::ENV_SDL_GAMECONTROLLERCONFIG.to_owned(),
                    "line1\nline2".to_owned(),
                ),
                (super::ENV_SDL_LINUX_DEADZONES.to_owned(), "1".to_owned()),
            ]
        );

        std::fs::write(
            super::session_env_path(&dir),
            b"LD_PRELOAD=/evil.so\0SDL_JOYSTICK_LINUX_DEADZONES=1\0",
        )
        .unwrap();

        assert_eq!(
            super::read_session_env_file(&dir),
            vec![(super::ENV_SDL_LINUX_DEADZONES.to_owned(), "1".to_owned())]
        );

        super::write_session_env_file(&dir, &super::SessionEnvironment::default()).unwrap();

        assert!(!super::session_env_path(&dir).exists());
        assert!(super::read_session_env_file(&dir).is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn factory_abs_cache_persists_validates_and_distinguishes_connections() {
        let dir = std::env::temp_dir().join(format!("vde-pads-abs-cache-{}", std::process::id()));

        let _ = std::fs::remove_dir_all(&dir);

        let factory = RawAbsInfo {
            value: 0,
            min: -32768,
            max: 32767,
            fuzz: 16,
            flat: 128,
            resolution: 0,
        };
        let mut cache = FactoryAbsCache::default();

        cache.insert_original("input17", AbsoluteAxisCode::ABS_X, factory);
        cache.save(&dir).unwrap();

        let reloaded = FactoryAbsCache::load(&dir);

        assert_eq!(
            reloaded
                .originals_for("input17")
                .get(&AbsoluteAxisCode::ABS_X.0),
            Some(&factory)
        );
        assert!(reloaded.originals_for("input18").is_empty());

        std::fs::write(
            FactoryAbsCache::cache_path(&dir),
            "v1\ninput17\t0\t-32768\t32767\t16\t128\t0\nbad\t0\t100\t-100\t0\t0\t0\nevil\x07\t0\t-10\t10\t0\t0\t0\ninput17\t99\t-10\t10\t0\t0\t0\n",
        )
        .unwrap();

        let checked = FactoryAbsCache::load(&dir);

        assert_eq!(checked.originals_for("input17").len(), 1);
        assert!(checked.originals_for("bad").is_empty());

        let empty = FactoryAbsCache::default();

        empty.save(&dir).unwrap();

        assert!(!FactoryAbsCache::cache_path(&dir).exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
