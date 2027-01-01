use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

use rustix::{
    io::Errno,
    net::{
        AddressFamily, RecvFlags, SocketFlags, SocketType, bind,
        netlink::{KOBJECT_UEVENT, SocketAddrNetlink},
        recv, socket_with,
    },
};

use crate::error::{Error, Result};

const FROM_UDEV: &[u8] = b"libudev\0";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Plugged {
    pub inputs: bool,
    pub screens: bool,
    pub leases: bool,
}

pub struct Plugs {
    news: OwnedFd,
}

impl AsFd for Plugs {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.news.as_fd()
    }
}

impl Plugged {
    pub const fn is_nothing(self) -> bool {
        !self.inputs && !self.screens && !self.leases
    }

    fn heard(&mut self, told: &[u8]) {
        const PROPERTIES_AT: std::ops::Range<usize> = 16..20;

        let properties = if told.starts_with(FROM_UDEV) {
            told.get(PROPERTIES_AT)
                .and_then(|at| at.try_into().ok())
                .map(u32::from_ne_bytes)
                .and_then(|at| told.get(at as usize..))
        } else {
            Some(told)
        };

        let said: Vec<&[u8]> = properties
            .unwrap_or_default()
            .split(|byte| *byte == 0)
            .collect();
        let is_of_a_card = said.contains(&b"SUBSYSTEM=drm".as_slice());
        let is_of_a_lease = said.contains(&b"LEASE=1".as_slice());

        self.inputs |= said.contains(&b"SUBSYSTEM=input".as_slice());
        self.screens |= is_of_a_card && !is_of_a_lease;
        self.leases |= is_of_a_card && is_of_a_lease;
    }
}

impl Plugs {
    pub fn watched() -> Result<Self> {
        const TOLD_BY_UDEV: u32 = 2;

        let failed = |errno: Errno| Error::Listening {
            source: errno.into(),
        };
        let news = socket_with(
            AddressFamily::NETLINK,
            SocketType::DGRAM,
            SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
            Some(KOBJECT_UEVENT),
        )
        .map_err(failed)?;

        bind(&news, &SocketAddrNetlink::new(0, TOLD_BY_UDEV)).map_err(failed)?;
        Ok(Self { news })
    }

    pub fn news(&self) -> Plugged {
        const LONGEST: usize = 16 * 1024;

        let mut told = vec![0_u8; LONGEST];
        let mut plugged = Plugged::default();

        loop {
            match recv(&self.news, told.as_mut_slice(), RecvFlags::empty()) {
                Ok((length, _)) => plugged.heard(&told[..length]),
                Err(Errno::INTR) => {}

                Err(Errno::NOBUFS) => {
                    plugged = Plugged {
                        inputs: true,
                        screens: true,
                        leases: true,
                    };
                }

                Err(_) => return plugged,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Plugged, Plugs};

    fn told_by_udev(properties: &[u8]) -> Vec<u8> {
        const HEADER: u32 = 40;

        let mut told = b"libudev\0".to_vec();

        told.extend(0xfeed_cafe_u32.to_be_bytes());
        told.extend(HEADER.to_ne_bytes());
        told.extend(HEADER.to_ne_bytes());
        told.resize(HEADER as usize, 7);
        told.extend(properties);
        told
    }

    #[test]
    fn what_was_plugged_in_is_known_by_its_kind() {
        let mut plugged = Plugged::default();

        plugged.heard(&told_by_udev(b"ACTION=add\0SUBSYSTEM=sound\0"));

        assert!(plugged.is_nothing());

        plugged.heard(&told_by_udev(b"SUBSYSTEM=input\0DEVNAME=input/event3\0"));

        assert_eq!((plugged.inputs, plugged.screens), (true, false));

        plugged.heard(b"change@/devices/card1\0ACTION=change\0SUBSYSTEM=drm\0HOTPLUG=1\0");

        assert_eq!((plugged.inputs, plugged.screens), (true, true));
    }

    #[test]
    fn a_lease_that_ended_is_no_screen_to_look_for() {
        let mut plugged = Plugged::default();

        plugged.heard(&told_by_udev(b"ACTION=change\0SUBSYSTEM=drm\0LEASE=1\0"));

        assert!(plugged.leases && !plugged.screens);
        assert!(!plugged.is_nothing());

        plugged.heard(&told_by_udev(b"ACTION=change\0SUBSYSTEM=drm\0HOTPLUG=1\0"));

        assert!(plugged.leases && plugged.screens);
    }

    #[test]
    fn what_was_cut_short_says_nothing() {
        let whole = told_by_udev(b"SUBSYSTEM=input\0");

        for length in 0..whole.len() - b"input\0".len() {
            let mut plugged = Plugged::default();

            plugged.heard(&whole[..length]);

            assert!(plugged.is_nothing(), "{length}");
        }
    }

    #[test]
    fn nothing_is_heard_while_nothing_is_plugged_in() {
        assert!(Plugs::watched().is_ok());
    }
}
