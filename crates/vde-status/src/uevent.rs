use std::{
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    time::{Duration, Instant},
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::{Errno, Result},
    net::{
        AddressFamily, RecvFlags, SocketFlags, SocketType, bind,
        netlink::{KOBJECT_UEVENT, SocketAddrNetlink},
        recv, socket_with,
    },
};

#[derive(Debug)]
pub struct Uevents {
    socket: OwnedFd,
}

impl AsFd for Uevents {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.socket.as_fd()
    }
}

impl Uevents {
    pub fn heard() -> Result<Self> {
        const OF_THE_KERNEL: u32 = 1;

        Self::of_the_group(OF_THE_KERNEL)
    }

    pub fn heard_once_udev_is_done() -> Result<Self> {
        const OF_UDEV: u32 = 2;

        Self::of_the_group(OF_UDEV)
    }

    fn of_the_group(group: u32) -> Result<Self> {
        let socket = socket_with(
            AddressFamily::NETLINK,
            SocketType::DGRAM,
            SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
            Some(KOBJECT_UEVENT),
        )?;

        bind(&socket, &SocketAddrNetlink::new(0, group))?;
        Ok(Self { socket })
    }

    pub fn wait_for(&self, subsystem: &str, at_most: Option<Duration>) -> Result<()> {
        let until = at_most.map(|at_most| Instant::now() + at_most);

        loop {
            let left = until.map(|until| until.saturating_duration_since(Instant::now()));

            if left.is_some_and(|left| left.is_zero()) {
                return Ok(());
            }

            let left = left.and_then(|left| Timespec::try_from(left).ok());

            match poll(
                &mut [PollFd::new(&self.socket, PollFlags::IN)],
                left.as_ref(),
            ) {
                Ok(_) | Err(Errno::INTR) => {}
                Err(errno) => return Err(errno),
            }

            if self.has_heard_of(subsystem)? {
                return Ok(());
            }
        }
    }

    pub fn has_heard_of(&self, subsystem: &str) -> Result<bool> {
        const LONGEST: usize = 8192;

        let mut told = [0; LONGEST];
        let mut is_heard = false;

        loop {
            match recv(&self.socket, &mut told[..], RecvFlags::empty()) {
                Ok((read, _)) => is_heard |= is_about(&told[..read], subsystem),
                Err(Errno::AGAIN) => return Ok(is_heard),
                Err(Errno::INTR) => {}
                Err(Errno::NOBUFS) => is_heard = true,
                Err(errno) => return Err(errno),
            }
        }
    }
}

fn is_about(told: &[u8], subsystem: &str) -> bool {
    const FROM_UDEV: &[u8] = b"libudev\0";
    const PROPERTIES_AT: std::ops::Range<usize> = 16..20;

    let properties = if told.starts_with(FROM_UDEV) {
        told.get(PROPERTIES_AT)
            .and_then(|at| at.try_into().ok())
            .map(u32::from_ne_bytes)
            .and_then(|at| told.get(at as usize..))
    } else {
        Some(told)
    };

    properties
        .unwrap_or_default()
        .split(|byte| *byte == 0)
        .filter_map(|line| line.strip_prefix(b"SUBSYSTEM="))
        .any(|named| named == subsystem.as_bytes())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Uevents, is_about};

    #[test]
    fn what_the_kernel_says_is_told_apart_by_what_it_is_about() {
        let told = b"change@/devices/BAT0\0ACTION=change\0SUBSYSTEM=power_supply\0SEQNUM=7\0";

        assert!(is_about(told, "power_supply"));
        assert!(!is_about(told, "power"));
        assert!(!is_about(told, "drm"));
    }

    #[test]
    fn what_udev_says_once_it_is_done_is_read_past_its_head() {
        let mut told = b"libudev\0".to_vec();

        told.extend(0xfeed_cafe_u32.to_be_bytes());
        told.extend(40_u32.to_ne_bytes());
        told.extend(40_u32.to_ne_bytes());
        told.resize(40, 7);
        told.extend(b"SUBSYSTEM=hidraw\0");

        assert!(is_about(&told, "hidraw"));
        assert!(!is_about(&told, "hid"));

        for length in 0..40 {
            assert!(!is_about(&told[..length], "hidraw"));
        }
    }

    #[test]
    fn nobody_waits_longer_than_they_would() {
        let uevents = Uevents::heard().unwrap();

        uevents
            .wait_for("nothing.of.this.name", Some(Duration::from_millis(20)))
            .unwrap();
    }
}
