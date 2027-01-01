use std::{
    fs, io,
    os::fd::{AsFd, OwnedFd},
    path::PathBuf,
    sync::Arc,
};

use rustix::fs::{Mode, OFlags, open};

use crate::uevent::Uevents;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    pub at: PathBuf,
    pub name: String,
}

pub trait Changes: AsFd + Send {
    fn has_heard(&self) -> bool;
}

pub trait Holes: Send + Sync {
    fn plugged(&self) -> Vec<Port>;
    fn opened(&self, port: &Port) -> io::Result<OwnedFd>;
    fn changes(&self) -> io::Result<Box<dyn Changes>>;
}

#[derive(Clone)]
pub struct Keyholes(Arc<dyn Holes>);

struct Machine {
    known_in: PathBuf,
    devices_in: PathBuf,
}

impl Keyholes {
    pub fn of_the_machine() -> Self {
        Self::of(Machine {
            known_in: PathBuf::from("/sys/class/hidraw"),
            devices_in: PathBuf::from("/dev"),
        })
    }

    pub fn of(holes: impl Holes + 'static) -> Self {
        Self(Arc::new(holes))
    }

    pub fn plugged(&self) -> Vec<Port> {
        self.0.plugged()
    }

    pub fn opened(&self, port: &Port) -> io::Result<OwnedFd> {
        self.0.opened(port)
    }

    pub fn changes(&self) -> io::Result<Box<dyn Changes>> {
        self.0.changes()
    }
}

impl Holes for Machine {
    fn plugged(&self) -> Vec<Port> {
        let Ok(known) = fs::read_dir(&self.known_in) else {
            return Vec::new();
        };

        let mut plugged: Vec<Port> = known
            .flatten()
            .filter_map(|device| {
                let told = device.path().join("device");
                let describes = fs::read(told.join("report_descriptor")).ok()?;

                is_of_a_security_key(&describes).then(|| Port {
                    at: self.devices_in.join(device.file_name()),
                    name: fs::read_to_string(told.join("uevent"))
                        .ok()
                        .as_deref()
                        .map(name_in)
                        .unwrap_or_default(),
                })
            })
            .collect();

        plugged.sort_by(|one, other| one.at.cmp(&other.at));
        plugged
    }

    fn opened(&self, port: &Port) -> io::Result<OwnedFd> {
        Ok(open(
            &port.at,
            OFlags::RDWR | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC,
            Mode::empty(),
        )?)
    }

    fn changes(&self) -> io::Result<Box<dyn Changes>> {
        Ok(Box::new(Uevents::heard_once_udev_is_done()?))
    }
}

impl Changes for Uevents {
    fn has_heard(&self) -> bool {
        self.has_heard_of("hidraw").unwrap_or_default()
    }
}

fn name_in(told: &str) -> String {
    told.lines()
        .find_map(|line| line.strip_prefix("HID_NAME="))
        .unwrap_or_default()
        .to_owned()
}

fn is_of_a_security_key(describes: &[u8]) -> bool {
    const LONG_ITEM: u8 = 0xfe;
    const USAGE_PAGE: u8 = 0x04;
    const OF_FIDO: u32 = 0xf1d0;

    let mut left = describes;

    while let Some((&begins, rest)) = left.split_first() {
        let length = match begins {
            LONG_ITEM => rest.first().map_or(0, |&size| usize::from(size) + 2),
            _ => [0, 1, 2, 4][usize::from(begins & 3)],
        };
        let Some((data, rest)) = rest.split_at_checked(length) else {
            return false;
        };
        let value = data
            .iter()
            .rev()
            .fold(0, |value, &byte| value << 8 | u32::from(byte));

        if begins & !3 == USAGE_PAGE && value == OF_FIDO {
            return true;
        }

        left = rest;
    }

    false
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use super::{Holes, Machine, is_of_a_security_key, name_in};

    const OF_A_KEY: [u8; 7] = [0x06, 0xd0, 0xf1, 0x09, 0x01, 0xa1, 0x01];
    const OF_A_KEYBOARD: [u8; 6] = [0x05, 0x01, 0x09, 0x06, 0xa1, 0x01];

    #[test]
    fn a_security_key_is_known_by_what_it_says_of_itself() {
        assert!(is_of_a_security_key(&OF_A_KEY));
        assert!(!is_of_a_security_key(&OF_A_KEYBOARD));
        assert!(!is_of_a_security_key(&[0x0a, 0xd0, 0xf1]));
        assert!(!is_of_a_security_key(&[0xfe, 0x03, 0x00, 0x06, 0xd0, 0xf1]));

        for length in 0..3 {
            assert!(!is_of_a_security_key(&OF_A_KEY[..length]));
        }

        for first in 0..=u8::MAX {
            for second in 0..=u8::MAX {
                is_of_a_security_key(&[first, second, 0x06, 0xd0]);
            }
        }
    }

    #[test]
    fn only_security_keys_are_offered_by_the_name_they_give() {
        let folder = env::temp_dir().join(format!("vde-keyholes-{}", process::id()));

        for (device, describes) in [("hidraw0", &OF_A_KEYBOARD[..]), ("hidraw1", &OF_A_KEY)] {
            let told = folder.join(device).join("device");

            fs::create_dir_all(&told).unwrap();
            fs::write(told.join("report_descriptor"), describes).unwrap();
            fs::write(told.join("uevent"), "DRIVER=hid\nHID_NAME=Maker Key 5\n").unwrap();
        }

        let machine = Machine {
            known_in: folder.clone(),
            devices_in: "/dev".into(),
        };
        let plugged = machine.plugged();

        assert_eq!(plugged.len(), 1);
        assert_eq!(plugged[0].at.as_os_str(), "/dev/hidraw1");
        assert_eq!(plugged[0].name, "Maker Key 5");
        assert_eq!(name_in("DRIVER=hid\n"), "");

        fs::remove_dir_all(folder).unwrap();
    }
}
