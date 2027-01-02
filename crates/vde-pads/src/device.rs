use std::{
    collections::{BTreeMap, BTreeSet},
    fs::OpenOptions,
    io,
    os::fd::OwnedFd,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::Duration,
};

use evdev::{
    AbsoluteAxisCode, Device, FFEffect, FFEffectCode, FFEffectData, FFEffectKind, FFReplay,
    FFTrigger, InputEvent,
};
use input_linux::{AbsoluteAxis, AbsoluteInfo, EvdevHandle};
use parking_lot::Mutex;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::{Errno, read, write},
    pipe::{PipeFlags, pipe_with},
};

use crate::error::{Error, Result};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RawAbsInfo {
    pub value: i32,
    pub min: i32,
    pub max: i32,
    pub fuzz: i32,
    pub flat: i32,
    pub resolution: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RawSnapshot {
    pub keys: BTreeSet<u16>,
    pub abs: BTreeMap<u16, RawAbsInfo>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MotorCapabilities {
    pub strong_weak: bool,
    pub triggers: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MotorCommand {
    pub strong: u16,
    pub weak: u16,
    pub left_trigger: u16,
    pub right_trigger: u16,
    pub duration_ms: u16,
}

pub trait PadDevice: Send + 'static {
    fn snapshot(&mut self) -> Result<RawSnapshot>;
    fn wait_events(&mut self, timeout: Option<Duration>) -> Result<Vec<InputEvent>>;
    fn waker(&self) -> Arc<dyn Fn() + Send + Sync>;
    fn motor_capabilities(&self) -> MotorCapabilities;
    fn start_motors(&mut self, command: MotorCommand) -> Result<()>;
    fn stop_motors(&mut self) -> Result<()>;
}

pub trait AbsSetter {
    fn get_abs(&self, axis: AbsoluteAxisCode) -> Result<RawAbsInfo>;
    fn set_abs(&self, axis: AbsoluteAxisCode, info: RawAbsInfo) -> Result<()>;
}

pub struct LinuxPadDevice {
    path: PathBuf,
    device: Device,
    writable: bool,
    active_effect: Option<FFEffect>,
    wake_read: OwnedFd,
    wake_write: Arc<OwnedFd>,
}

impl LinuxPadDevice {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let (file, writable) = match OpenOptions::new().read(true).write(true).open(&path) {
            Ok(file) => (file, true),

            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                let file = OpenOptions::new()
                    .read(true)
                    .open(&path)
                    .map_err(|read_error| Error::opening(path.clone(), read_error))?;

                (file, false)
            }

            Err(error) => return Err(Error::opening(path, error)),
        };

        let device =
            Device::try_from(file).map_err(|source| Error::opening(path.clone(), source))?;

        device
            .set_nonblocking(true)
            .map_err(|source| Error::opening(path.clone(), source))?;

        let (wake_read, wake_write) =
            pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK).map_err(|errno| Error::Open {
                path: path.clone(),
                source: io::Error::from(errno),
            })?;

        Ok(Self {
            path,
            device,
            writable,
            active_effect: None,
            wake_read,
            wake_write: Arc::new(wake_write),
        })
    }

    fn drain_wake(&self) {
        let mut buf = [0_u8; 64];

        while read(&self.wake_read, &mut buf).is_ok_and(|n| n > 0) {}
    }
}

impl PadDevice for LinuxPadDevice {
    fn snapshot(&mut self) -> Result<RawSnapshot> {
        let keys = self
            .device
            .get_key_state()
            .map_err(|source| Error::Read {
                path: self.path.clone(),
                source,
            })?
            .iter()
            .map(|code| code.0)
            .collect();
        let abs = self
            .device
            .get_absinfo()
            .map_err(|source| Error::Read {
                path: self.path.clone(),
                source,
            })?
            .map(|(axis, info)| {
                (
                    axis.0,
                    RawAbsInfo {
                        value: info.value(),
                        min: info.minimum(),
                        max: info.maximum(),
                        fuzz: info.fuzz(),
                        flat: info.flat(),
                        resolution: info.resolution(),
                    },
                )
            })
            .collect();

        Ok(RawSnapshot { keys, abs })
    }

    fn wait_events(&mut self, timeout: Option<Duration>) -> Result<Vec<InputEvent>> {
        let mut events = Vec::new();

        match self.device.fetch_events() {
            Ok(fetched) => {
                events.extend(fetched);

                if !events.is_empty() {
                    return Ok(events);
                }
            }

            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}

            Err(source) => {
                return Err(Error::Read {
                    path: self.path.clone(),
                    source,
                });
            }
        }

        let timespec = timeout.and_then(|dur| Timespec::try_from(dur).ok());
        let mut fds = [
            PollFd::new(&self.device, PollFlags::IN),
            PollFd::new(&self.wake_read, PollFlags::IN),
        ];

        match poll(&mut fds, timespec.as_ref()) {
            Ok(_) | Err(Errno::INTR) => {}

            Err(errno) => {
                return Err(Error::Read {
                    path: self.path.clone(),
                    source: io::Error::from(errno),
                });
            }
        }

        if fds[1].revents().contains(PollFlags::IN) {
            self.drain_wake();
        }

        if fds[0]
            .revents()
            .intersects(PollFlags::ERR | PollFlags::HUP | PollFlags::NVAL)
        {
            return Err(Error::NotFound {
                path: self.path.clone(),
                source: io::Error::from(Errno::NODEV),
            });
        }

        if fds[0].revents().contains(PollFlags::IN) {
            match self.device.fetch_events() {
                Ok(fetched) => events.extend(fetched),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}

                Err(source) => {
                    return Err(Error::Read {
                        path: self.path.clone(),
                        source,
                    });
                }
            }
        }

        Ok(events)
    }

    fn waker(&self) -> Arc<dyn Fn() + Send + Sync> {
        let wake_write = Arc::clone(&self.wake_write);

        Arc::new(move || {
            let _ = write(&*wake_write, &[1]);
        })
    }

    fn motor_capabilities(&self) -> MotorCapabilities {
        let supported = self.device.supported_ff();
        let strong_weak = supported.is_some_and(|ff| ff.contains(FFEffectCode::FF_RUMBLE));

        MotorCapabilities {
            strong_weak,
            triggers: false,
        }
    }

    fn start_motors(&mut self, command: MotorCommand) -> Result<()> {
        let caps = self.motor_capabilities();

        if (command.left_trigger > 0 || command.right_trigger > 0) && !caps.triggers {
            return Err(Error::UnsupportedMotor);
        }

        if (command.strong > 0 || command.weak > 0) && !caps.strong_weak {
            return Err(Error::UnsupportedMotor);
        }

        if !self.writable {
            return Err(Error::MotorPermissionDenied {
                source: io::Error::from(io::ErrorKind::PermissionDenied),
            });
        }

        self.stop_motors()?;

        if command.duration_ms == 0 || (command.strong == 0 && command.weak == 0) {
            return Ok(());
        }

        let data = FFEffectData {
            direction: 0,
            trigger: FFTrigger::default(),
            replay: FFReplay {
                length: command.duration_ms,
                delay: 0,
            },
            kind: FFEffectKind::Rumble {
                strong_magnitude: command.strong,
                weak_magnitude: command.weak,
            },
        };

        let mut effect = self
            .device
            .upload_ff_effect(data)
            .map_err(|source| Error::Motor { source })?;

        effect.play(1).map_err(|source| Error::Motor { source })?;
        self.active_effect = Some(effect);
        Ok(())
    }

    fn stop_motors(&mut self) -> Result<()> {
        if let Some(mut effect) = self.active_effect.take() {
            let _ = effect.stop();
        }

        Ok(())
    }
}

impl Drop for LinuxPadDevice {
    fn drop(&mut self) {
        let _ = self.stop_motors();
    }
}

pub struct LinuxAbsSetter {
    path: PathBuf,
    handle: EvdevHandle<std::fs::File>,
}

impl LinuxAbsSetter {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .map_err(|source| Error::opening(path.clone(), source))?;

        Ok(Self {
            path,
            handle: EvdevHandle::new(file),
        })
    }
}

impl AbsSetter for LinuxAbsSetter {
    fn get_abs(&self, axis: AbsoluteAxisCode) -> Result<RawAbsInfo> {
        let linux_axis = to_input_linux_axis(axis).ok_or_else(|| Error::WriteCalibration {
            path: self.path.clone(),
            source: io::Error::from(Errno::INVAL),
        })?;
        let info = self
            .handle
            .absolute_info(linux_axis)
            .map_err(|source| Error::Read {
                path: self.path.clone(),
                source,
            })?;

        Ok(RawAbsInfo {
            value: info.value,
            min: info.minimum,
            max: info.maximum,
            fuzz: info.fuzz,
            flat: info.flat,
            resolution: info.resolution,
        })
    }

    fn set_abs(&self, axis: AbsoluteAxisCode, info: RawAbsInfo) -> Result<()> {
        let linux_axis = to_input_linux_axis(axis).ok_or_else(|| Error::WriteCalibration {
            path: self.path.clone(),
            source: io::Error::from(Errno::INVAL),
        })?;
        let raw = AbsoluteInfo {
            value: info.value,
            minimum: info.min,
            maximum: info.max,
            fuzz: info.fuzz,
            flat: info.flat,
            resolution: info.resolution,
        };

        self.handle
            .set_absolute_info(linux_axis, &raw)
            .map_err(|source| Error::WriteCalibration {
                path: self.path.clone(),
                source,
            })
    }
}

const fn to_input_linux_axis(axis: AbsoluteAxisCode) -> Option<AbsoluteAxis> {
    match axis {
        AbsoluteAxisCode::ABS_X => Some(AbsoluteAxis::X),
        AbsoluteAxisCode::ABS_Y => Some(AbsoluteAxis::Y),
        AbsoluteAxisCode::ABS_Z => Some(AbsoluteAxis::Z),
        AbsoluteAxisCode::ABS_RX => Some(AbsoluteAxis::RX),
        AbsoluteAxisCode::ABS_RY => Some(AbsoluteAxis::RY),
        AbsoluteAxisCode::ABS_RZ => Some(AbsoluteAxis::RZ),
        _ => None,
    }
}

#[derive(Debug, Default)]
pub struct StandInLog {
    pub motor_starts: Vec<MotorCommand>,
    pub motor_stops: usize,
    pub resyncs: usize,
    pub wait_calls: usize,
    pub dropped: bool,
}

#[derive(Clone)]
pub struct StandInControl {
    tx: Sender<StandInMessage>,
    snapshot: Arc<Mutex<RawSnapshot>>,
    log: Arc<Mutex<StandInLog>>,
    is_open: Arc<AtomicBool>,
}

enum StandInMessage {
    Events(Vec<InputEvent>),
    Disconnect,
    Wake,
}

pub struct StandInDevice {
    rx: Receiver<StandInMessage>,
    snapshot: Arc<Mutex<RawSnapshot>>,
    capabilities: MotorCapabilities,
    log: Arc<Mutex<StandInLog>>,
    is_open: Arc<AtomicBool>,
    tx: Sender<StandInMessage>,
}

impl StandInDevice {
    pub fn pair(initial: RawSnapshot, capabilities: MotorCapabilities) -> (Self, StandInControl) {
        let (tx, rx) = channel();
        let snapshot = Arc::new(Mutex::new(initial));
        let log = Arc::new(Mutex::new(StandInLog::default()));
        let is_open = Arc::new(AtomicBool::new(true));

        let control = StandInControl {
            tx: tx.clone(),
            snapshot: Arc::clone(&snapshot),
            log: Arc::clone(&log),
            is_open: Arc::clone(&is_open),
        };
        let device = Self {
            rx,
            snapshot,
            capabilities,
            log,
            is_open,
            tx,
        };

        (device, control)
    }
}

impl StandInControl {
    pub fn push(&self, events: Vec<InputEvent>) {
        let _ = self.tx.send(StandInMessage::Events(events));
    }

    pub fn set_snapshot(&self, snapshot: RawSnapshot) {
        *self.snapshot.lock() = snapshot;
    }

    pub fn disconnect(&self) {
        let _ = self.tx.send(StandInMessage::Disconnect);
    }

    pub fn log(&self) -> parking_lot::MutexGuard<'_, StandInLog> {
        self.log.lock()
    }

    pub fn is_open(&self) -> bool {
        self.is_open.load(Ordering::Acquire)
    }
}

impl PadDevice for StandInDevice {
    fn snapshot(&mut self) -> Result<RawSnapshot> {
        self.log.lock().resyncs += 1;
        Ok(self.snapshot.lock().clone())
    }

    fn wait_events(&mut self, timeout: Option<Duration>) -> Result<Vec<InputEvent>> {
        self.log.lock().wait_calls += 1;

        let received = match timeout {
            Some(dur) => self.rx.recv_timeout(dur),
            None => self.rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };

        match received {
            Ok(StandInMessage::Events(mut events)) => {
                while let Ok(next) = self.rx.try_recv() {
                    match next {
                        StandInMessage::Events(more) => events.extend(more),

                        StandInMessage::Disconnect => {
                            return Err(Error::NotFound {
                                path: PathBuf::from("/dev/input/standin"),
                                source: io::Error::from(Errno::NODEV),
                            });
                        }

                        StandInMessage::Wake => {}
                    }
                }

                Ok(events)
            }

            Ok(StandInMessage::Wake) | Err(RecvTimeoutError::Timeout) => Ok(Vec::new()),

            Ok(StandInMessage::Disconnect) | Err(RecvTimeoutError::Disconnected) => {
                Err(Error::NotFound {
                    path: PathBuf::from("/dev/input/standin"),
                    source: io::Error::from(Errno::NODEV),
                })
            }
        }
    }

    fn waker(&self) -> Arc<dyn Fn() + Send + Sync> {
        let tx = self.tx.clone();

        Arc::new(move || {
            let _ = tx.send(StandInMessage::Wake);
        })
    }

    fn motor_capabilities(&self) -> MotorCapabilities {
        self.capabilities
    }

    fn start_motors(&mut self, command: MotorCommand) -> Result<()> {
        if (command.left_trigger > 0 || command.right_trigger > 0) && !self.capabilities.triggers {
            return Err(Error::UnsupportedMotor);
        }

        if (command.strong > 0 || command.weak > 0) && !self.capabilities.strong_weak {
            return Err(Error::UnsupportedMotor);
        }

        self.log.lock().motor_starts.push(command);
        Ok(())
    }

    fn stop_motors(&mut self) -> Result<()> {
        self.log.lock().motor_stops += 1;
        Ok(())
    }
}

impl Drop for StandInDevice {
    fn drop(&mut self) {
        let _ = self.stop_motors();

        self.is_open.store(false, Ordering::Release);
        self.log.lock().dropped = true;
    }
}

#[derive(Default)]
pub struct MemoryAbsSetter {
    axes: Mutex<BTreeMap<u16, RawAbsInfo>>,
    writes: Mutex<Vec<(AbsoluteAxisCode, RawAbsInfo)>>,
    denied: bool,
}

impl MemoryAbsSetter {
    pub fn new(axes: impl IntoIterator<Item = (AbsoluteAxisCode, RawAbsInfo)>) -> Self {
        Self {
            axes: Mutex::new(
                axes.into_iter()
                    .map(|(axis, info)| (axis.0, info))
                    .collect(),
            ),
            writes: Mutex::new(Vec::new()),
            denied: false,
        }
    }

    pub fn denied() -> Self {
        Self {
            axes: Mutex::new(BTreeMap::new()),
            writes: Mutex::new(Vec::new()),
            denied: true,
        }
    }

    pub fn current(&self, axis: AbsoluteAxisCode) -> Option<RawAbsInfo> {
        self.axes.lock().get(&axis.0).copied()
    }

    pub fn writes(&self) -> Vec<(AbsoluteAxisCode, RawAbsInfo)> {
        self.writes.lock().clone()
    }
}

impl AbsSetter for MemoryAbsSetter {
    fn get_abs(&self, axis: AbsoluteAxisCode) -> Result<RawAbsInfo> {
        if self.denied {
            return Err(Error::PermissionDenied {
                path: PathBuf::from("/dev/input/standin"),
                source: io::Error::from(io::ErrorKind::PermissionDenied),
            });
        }

        self.axes
            .lock()
            .get(&axis.0)
            .copied()
            .ok_or_else(|| Error::Read {
                path: PathBuf::from("/dev/input/standin"),
                source: io::Error::from(Errno::INVAL),
            })
    }

    fn set_abs(&self, axis: AbsoluteAxisCode, info: RawAbsInfo) -> Result<()> {
        if self.denied {
            return Err(Error::PermissionDenied {
                path: PathBuf::from("/dev/input/standin"),
                source: io::Error::from(io::ErrorKind::PermissionDenied),
            });
        }

        self.axes.lock().insert(axis.0, info);
        self.writes.lock().push((axis, info));
        Ok(())
    }
}
