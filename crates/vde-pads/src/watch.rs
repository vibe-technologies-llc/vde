use std::{
    io,
    os::fd::OwnedFd,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    thread::{self, JoinHandle},
};

use rustix::{
    event::{PollFd, PollFlags, poll},
    io::{Errno, read, write},
    net::{
        AddressFamily, RecvFlags, SocketFlags, SocketType, bind,
        netlink::{KOBJECT_UEVENT, SocketAddrNetlink},
        recv, socket_with,
    },
    pipe::{PipeFlags, pipe_with},
};

use crate::{
    discovery::{GamepadInfo, discover},
    error::{Error, Result},
};

pub trait HotplugSource: Send + 'static {
    fn list(&mut self) -> Vec<GamepadInfo>;
    fn wait_change(&mut self) -> Result<bool>;
    fn waker(&self) -> Arc<dyn Fn() + Send + Sync>;
}

pub struct Watcher {
    stop: Arc<AtomicBool>,
    waker: Arc<dyn Fn() + Send + Sync>,
    worker: Option<JoinHandle<()>>,
}

impl Watcher {
    pub fn start(on_change: impl FnMut(Vec<GamepadInfo>) + Send + 'static) -> Result<Self> {
        let source = UeventSource::open()?;

        Ok(Self::with_source(source, on_change))
    }

    pub fn with_source(
        mut source: impl HotplugSource,
        mut on_change: impl FnMut(Vec<GamepadInfo>) + Send + 'static,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let waker = source.waker();

        let worker = thread::spawn(move || {
            let mut last = source.list();

            on_change(last.clone());

            while !worker_stop.load(Ordering::Acquire) {
                match source.wait_change() {
                    Ok(true) => {}
                    Ok(false) => continue,
                    Err(_) => break,
                }

                if worker_stop.load(Ordering::Acquire) {
                    break;
                }

                let current = source.list();

                if current != last {
                    last = current.clone();
                    on_change(current);
                }
            }
        });

        Self {
            stop,
            waker,
            worker: Some(worker),
        }
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        (self.waker)();

        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct UeventSource {
    socket: OwnedFd,
    wake_read: OwnedFd,
    wake_write: Arc<OwnedFd>,
}

impl UeventSource {
    fn open() -> Result<Self> {
        const OF_THE_KERNEL: u32 = 1;
        const OF_UDEV: u32 = 2;

        let socket = bind_uevent(OF_UDEV)
            .or_else(|_| bind_uevent(OF_THE_KERNEL))
            .map_err(|errno| Error::Watch {
                source: io::Error::from(errno),
            })?;
        let (wake_read, wake_write) =
            pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK).map_err(|errno| Error::Watch {
                source: io::Error::from(errno),
            })?;

        Ok(Self {
            socket,
            wake_read,
            wake_write: Arc::new(wake_write),
        })
    }

    fn drain_wake(&self) {
        let mut buf = [0_u8; 64];

        while read(&self.wake_read, &mut buf).is_ok_and(|n| n > 0) {}
    }

    fn drain_relevant(&self) -> Result<bool> {
        const LONGEST: usize = 8192;

        let mut buf = [0_u8; LONGEST];
        let mut relevant = false;

        loop {
            match recv(&self.socket, &mut buf, RecvFlags::empty()) {
                Ok((len, _)) => {
                    relevant |= is_subsystem(&buf[..len], "input")
                        || is_subsystem(&buf[..len], "power_supply");
                }

                Err(Errno::AGAIN) => return Ok(relevant),
                Err(Errno::INTR) => {}
                Err(Errno::NOBUFS) => relevant = true,

                Err(errno) => {
                    return Err(Error::Watch {
                        source: io::Error::from(errno),
                    });
                }
            }
        }
    }
}

impl HotplugSource for UeventSource {
    fn list(&mut self) -> Vec<GamepadInfo> {
        discover()
    }

    fn wait_change(&mut self) -> Result<bool> {
        let mut fds = [
            PollFd::new(&self.socket, PollFlags::IN),
            PollFd::new(&self.wake_read, PollFlags::IN),
        ];

        match poll(&mut fds, None) {
            Ok(_) | Err(Errno::INTR) => {}

            Err(errno) => {
                return Err(Error::Watch {
                    source: io::Error::from(errno),
                });
            }
        }

        if fds[1].revents().contains(PollFlags::IN) {
            self.drain_wake();
            return Ok(false);
        }

        if fds[0].revents().contains(PollFlags::IN) {
            return self.drain_relevant();
        }

        Ok(false)
    }

    fn waker(&self) -> Arc<dyn Fn() + Send + Sync> {
        let wake_write = Arc::clone(&self.wake_write);

        Arc::new(move || {
            let _ = write(&*wake_write, &[1]);
        })
    }
}

pub struct StandInHotplug {
    current: Vec<GamepadInfo>,
    rx: Receiver<Option<Vec<GamepadInfo>>>,
    tx: Sender<Option<Vec<GamepadInfo>>>,
}

#[derive(Clone)]
pub struct StandInHotplugControl {
    tx: Sender<Option<Vec<GamepadInfo>>>,
}

impl StandInHotplug {
    pub fn pair(initial: Vec<GamepadInfo>) -> (Self, StandInHotplugControl) {
        let (tx, rx) = channel();

        (
            Self {
                current: initial,
                rx,
                tx: tx.clone(),
            },
            StandInHotplugControl { tx },
        )
    }
}

impl StandInHotplugControl {
    pub fn update(&self, pads: Vec<GamepadInfo>) {
        let _ = self.tx.send(Some(pads));
    }
}

impl HotplugSource for StandInHotplug {
    fn list(&mut self) -> Vec<GamepadInfo> {
        self.current.clone()
    }

    fn wait_change(&mut self) -> Result<bool> {
        match self.rx.recv() {
            Ok(Some(next)) => {
                self.current = next;
                Ok(true)
            }

            Ok(None) | Err(_) => Ok(false),
        }
    }

    fn waker(&self) -> Arc<dyn Fn() + Send + Sync> {
        let tx = self.tx.clone();

        Arc::new(move || {
            let _ = tx.send(None);
        })
    }
}

fn bind_uevent(group: u32) -> rustix::io::Result<OwnedFd> {
    let socket = socket_with(
        AddressFamily::NETLINK,
        SocketType::DGRAM,
        SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
        Some(KOBJECT_UEVENT),
    )?;

    bind(&socket, &SocketAddrNetlink::new(0, group))?;
    Ok(socket)
}

fn is_subsystem(message: &[u8], subsystem: &str) -> bool {
    const FROM_UDEV: &[u8] = b"libudev\0";
    const PROPERTIES_AT: std::ops::Range<usize> = 16..20;

    let properties = if message.starts_with(FROM_UDEV) {
        message
            .get(PROPERTIES_AT)
            .and_then(|slice| slice.try_into().ok())
            .map(u32::from_ne_bytes)
            .and_then(|offset| message.get(offset as usize..))
    } else {
        Some(message)
    };

    properties
        .unwrap_or_default()
        .split(|byte| *byte == 0)
        .filter_map(|line| line.strip_prefix(b"SUBSYSTEM="))
        .any(|name| name == subsystem.as_bytes())
}

#[cfg(test)]
mod tests {
    use std::{
        path::PathBuf,
        sync::Arc,
        thread,
        time::{Duration, Instant},
    };

    use parking_lot::Mutex;

    use super::{StandInHotplug, Watcher, is_subsystem};
    use crate::{
        discovery::{Access, Bits, Bus, GamepadId, GamepadInfo, HardwareId},
        kind::{DriverConvention, Kind, VENDOR_SONY},
    };

    fn fake_pad(bus: Bus, node: &str) -> GamepadInfo {
        let hw = HardwareId {
            bus: if bus == Bus::Bluetooth {
                0x0005
            } else {
                0x0003
            },
            vendor: VENDOR_SONY,
            product: 0x0ce6,
            version: 0x0100,
        };

        GamepadInfo {
            id: GamepadId::from_hardware(Some("aa:bb:cc:dd:ee:ff"), hw),
            connection_key: "input10".to_owned(),
            name: "DualSense Wireless Controller".to_owned(),
            node: PathBuf::from(node),
            sysfs_path: PathBuf::from("/sys/class/input/event10/device"),
            hardware: hw,
            bus,
            driver: Some("playstation".to_owned()),
            kind: Kind::PlayStation,
            convention: DriverConvention::Positional,
            face_labels: Kind::PlayStation.face_labels(),
            battery: None,
            companions: Vec::new(),
            access: Access::ReadWrite,
            supported_keys: Bits::default(),
            supported_abs: Bits::default(),
            supported_ff: Bits::default(),
        }
    }

    #[test]
    fn uevent_subsystem_filter_matches_kernel_and_udev_frames() {
        let kernel = b"add@/devices/input1\0SUBSYSTEM=input\0ACTION=add\0";

        assert!(is_subsystem(kernel, "input"));
        assert!(!is_subsystem(kernel, "power_supply"));

        let mut udev = b"libudev\0".to_vec();

        udev.extend(0xfeed_cafe_u32.to_be_bytes());
        udev.extend(40_u32.to_ne_bytes());
        udev.extend(40_u32.to_ne_bytes());
        udev.resize(40, 0);
        udev.extend(b"SUBSYSTEM=power_supply\0");

        assert!(is_subsystem(&udev, "power_supply"));
        assert!(!is_subsystem(&udev, "input"));
    }

    #[test]
    fn coming_going_and_replugging_over_usb_and_bluetooth_notifies_only_on_change() {
        let usb = fake_pad(Bus::Usb, "/dev/input/event10");
        let bluetooth = fake_pad(Bus::Bluetooth, "/dev/input/event14");
        let history = Arc::new(Mutex::new(Vec::<Vec<GamepadInfo>>::new()));
        let cb_history = Arc::clone(&history);
        let (source, control) = StandInHotplug::pair(Vec::new());

        let watcher = Watcher::with_source(source, move |pads| {
            cb_history.lock().push(pads);
        });

        control.update(vec![usb.clone()]);
        control.update(vec![usb.clone()]);
        control.update(Vec::new());
        control.update(vec![bluetooth.clone()]);

        let deadline = Instant::now() + Duration::from_secs(1);

        while Instant::now() < deadline && history.lock().len() < 4 {
            thread::sleep(Duration::from_millis(5));
        }

        drop(watcher);

        let history = history.lock();

        assert_eq!(history.len(), 4);
        assert!(history[0].is_empty());
        assert_eq!(history[1], vec![usb]);
        assert!(history[2].is_empty());
        assert_eq!(history[3], vec![bluetooth]);
    }

    #[test]
    fn uevent_watcher_starts_and_stops_cleanly_without_polling() {
        let called = Arc::new(Mutex::new(false));
        let cb = Arc::clone(&called);

        let watcher = Watcher::start(move |_| {
            *cb.lock() = true;
        })
        .unwrap();

        let deadline = Instant::now() + Duration::from_secs(1);

        while Instant::now() < deadline && !*called.lock() {
            thread::sleep(Duration::from_millis(5));
        }

        assert!(*called.lock());

        drop(watcher);
    }
}
