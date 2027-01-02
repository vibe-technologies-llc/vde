use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

use rustix::fs::{CWD, FileType, Mode, OFlags, ResolveFlags, fstat, major, minor, openat2};

use crate::{
    descriptor::{DescriptorSummary, MOST_DESCRIPTOR_BYTES, inspect_descriptor},
    error::{Error, Result},
    hidpp::Session,
    line::{HidrawLine, Line},
    razer, roccat, sinowealth, steelseries,
    types::{
        DpiApplied, DpiStorage, LOGITECH_VENDOR_ID, ListedMouse, Mouse, MouseAddress,
        ProfileControl, RECEIVER_SLOTS, ReceiverKind, ReportRateApplied, Slot, StepsApplied,
        Transport, UnsupportedMouse, is_valid_node_name,
    },
};

const BUS_BLUETOOTH: u16 = 0x0005;

const MOST_HIDRAW_DEVICES: usize = 128;
const MOST_UEVENT_BYTES: u64 = 16_384;
const MOST_DEV_BYTES: u64 = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SysfsNode {
    pub name: String,
    pub bus: u16,
    pub vendor: u16,
    pub product: u16,
    pub hid_name: String,
    pub phys: String,
    pub uniq: String,
    pub major: u32,
    pub minor: u32,
    pub descriptor: DescriptorSummary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Maker {
    Logitech,
    Razer(&'static razer::Model),
    SteelSeries(&'static steelseries::Model),
    Sinowealth(sinowealth::NodeMatch),
    Roccat(&'static roccat::Model),
}

impl SysfsNode {
    pub const fn receiver_kind(&self) -> Option<ReceiverKind> {
        if self.vendor != LOGITECH_VENDOR_ID {
            return None;
        }

        receiver_kind_for(self.product)
    }

    pub const fn can_speak_hidpp(&self) -> bool {
        self.vendor == LOGITECH_VENDOR_ID && self.descriptor.speaks_hidpp()
    }

    pub fn interface_number(&self) -> Option<u8> {
        let (_, suffix) = self.phys.rsplit_once("/input")?;

        suffix.parse().ok()
    }

    pub fn maker(&self) -> Option<Maker> {
        if self.can_speak_hidpp() {
            return Some(Maker::Logitech);
        }

        if let Some(model) = razer::match_node(self) {
            return Some(Maker::Razer(model));
        }

        if let Some(model) = steelseries::match_node(self) {
            return Some(Maker::SteelSeries(model));
        }

        if let Some(matched) = sinowealth::match_node(self) {
            return Some(Maker::Sinowealth(matched));
        }

        if let Some(model) = roccat::match_node(self) {
            return Some(Maker::Roccat(model));
        }

        None
    }

    pub fn is_supported(&self) -> bool {
        self.maker().is_some()
    }

    pub const fn transport(&self) -> Transport {
        if let Some(receiver) = self.receiver_kind() {
            return Transport::Receiver(receiver);
        }

        match self.bus {
            BUS_BLUETOOTH => Transport::Bluetooth,
            _ => Transport::Usb,
        }
    }

    pub fn physical_group(&self) -> String {
        if let Some((prefix, _)) = self.phys.rsplit_once("/input") {
            return prefix.to_owned();
        }

        if !self.phys.is_empty() {
            return self.phys.clone();
        }

        self.name.clone()
    }

    fn check_slot(&self, slot: Slot) -> Result<()> {
        match (self.receiver_kind(), slot) {
            (Some(_), Slot::Receiver(number)) if (1..=RECEIVER_SLOTS).contains(&number) => Ok(()),
            (None, Slot::Direct) => Ok(()),
            _ => Err(Error::NotADevice),
        }
    }
}

pub const fn receiver_kind_for(product: u16) -> Option<ReceiverKind> {
    match product {
        0xc52b | 0xc532 => Some(ReceiverKind::Unifying),
        0xc548 => Some(ReceiverKind::Bolt),

        0xc539 | 0xc53a | 0xc53f | 0xc541 | 0xc545 | 0xc547 | 0xc54d => {
            Some(ReceiverKind::Lightspeed)
        }

        _ => None,
    }
}

pub trait Devices {
    fn nodes(&self) -> Vec<SysfsNode>;
    fn node(&self, name: &str) -> Result<SysfsNode>;
    fn open(&self, node: &SysfsNode) -> Result<Box<dyn Line>>;
}

#[derive(Clone, Debug)]
pub struct Machine {
    sysfs_hidraw: PathBuf,
    dev_dir: PathBuf,
}

impl Machine {
    pub fn of_the_machine() -> Self {
        Self {
            sysfs_hidraw: PathBuf::from("/sys/class/hidraw"),
            dev_dir: PathBuf::from("/dev"),
        }
    }

    pub fn in_folders(sysfs_hidraw: PathBuf, dev_dir: PathBuf) -> Self {
        Self {
            sysfs_hidraw,
            dev_dir,
        }
    }

    fn read_node(&self, name: &str) -> Result<SysfsNode> {
        if !is_valid_node_name(name) {
            return Err(Error::NotADevice);
        }

        let entry = self.sysfs_hidraw.join(name);
        let device = entry.join("device");

        let dev_text =
            read_bounded_string(&entry.join("dev"), MOST_DEV_BYTES).map_err(|_| Error::NotFound)?;
        let (major_num, minor_num) = parse_dev_numbers(&dev_text).ok_or(Error::NotADevice)?;

        let uevent = read_bounded_string(&device.join("uevent"), MOST_UEVENT_BYTES)
            .map_err(|_| Error::NotFound)?;
        let (bus, vendor, product) = parse_hid_id(&uevent).ok_or(Error::NotSupported)?;
        let hid_name = uevent_value(&uevent, "HID_NAME").unwrap_or_default();
        let phys = uevent_value(&uevent, "HID_PHYS").unwrap_or_default();
        let uniq = uevent_value(&uevent, "HID_UNIQ").unwrap_or_default();

        let descriptor_bytes = read_bounded_bytes(
            &device.join("report_descriptor"),
            MOST_DESCRIPTOR_BYTES as u64,
        )
        .map_err(|_| Error::NotSupported)?;
        let descriptor = inspect_descriptor(&descriptor_bytes);

        Ok(SysfsNode {
            name: name.to_owned(),
            bus,
            vendor,
            product,
            hid_name,
            phys,
            uniq,
            major: major_num,
            minor: minor_num,
            descriptor,
        })
    }
}

impl Devices for Machine {
    fn nodes(&self) -> Vec<SysfsNode> {
        let Ok(entries) = fs::read_dir(&self.sysfs_hidraw) else {
            return Vec::new();
        };

        let mut names: Vec<String> = entries
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| is_valid_node_name(name))
            .take(MOST_HIDRAW_DEVICES)
            .collect();

        names.sort();

        names
            .into_iter()
            .filter_map(|name| self.read_node(&name).ok())
            .collect()
    }

    fn node(&self, name: &str) -> Result<SysfsNode> {
        self.read_node(name)
    }

    fn open(&self, node: &SysfsNode) -> Result<Box<dyn Line>> {
        if !is_valid_node_name(&node.name) {
            return Err(Error::NotADevice);
        }

        if !node.is_supported() {
            return Err(Error::NotSupported);
        }

        let dev_dir = openat2(
            CWD,
            &self.dev_dir,
            OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
            ResolveFlags::NO_SYMLINKS,
        )
        .map_err(|errno| Error::Io(errno.into()))?;

        let fd = openat2(
            &dev_dir,
            &node.name,
            OFlags::RDWR | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC,
            Mode::empty(),
            ResolveFlags::NO_SYMLINKS | ResolveFlags::BENEATH,
        )
        .map_err(|errno| Error::Io(errno.into()))?;

        let stat = fstat(&fd).map_err(|errno| Error::Io(errno.into()))?;

        if FileType::from_raw_mode(stat.st_mode) != FileType::CharacterDevice {
            return Err(Error::NotADevice);
        }

        if major(stat.st_rdev) != node.major || minor(stat.st_rdev) != node.minor {
            return Err(Error::NotADevice);
        }

        Ok(Box::new(HidrawLine::new(fd)))
    }
}

pub struct Mice<D: Devices> {
    devices: D,
}

impl Mice<Machine> {
    pub fn of_the_machine() -> Self {
        Self::new(Machine::of_the_machine())
    }
}

impl<D: Devices> Mice<D> {
    pub const fn new(devices: D) -> Self {
        Self { devices }
    }

    pub fn list(&self) -> Vec<ListedMouse> {
        let nodes = self.devices.nodes();
        let mut found = Vec::new();
        let mut handled_groups = BTreeSet::new();

        for node in &nodes {
            let Some(maker) = node.maker() else {
                continue;
            };

            let Ok(mut line) = self.devices.open(node) else {
                continue;
            };

            let transport = node.transport();

            match maker {
                Maker::Logitech => {
                    let mut session = Session::new(
                        line.as_mut(),
                        node.descriptor.hidpp_short,
                        node.descriptor.hidpp_long,
                    );
                    let slots: Vec<Slot> = match node.receiver_kind() {
                        Some(_) => (1..=RECEIVER_SLOTS).map(Slot::Receiver).collect(),
                        None => vec![Slot::Direct],
                    };

                    let mut found_any_on_node = false;

                    for slot in slots {
                        let address = MouseAddress {
                            node: node.name.clone(),
                            slot,
                        };
                        let serial = match slot {
                            Slot::Direct => non_empty(&node.uniq),
                            Slot::Receiver(_) => None,
                        };

                        if let Ok(mouse) = session.read_mouse(
                            address,
                            node.vendor,
                            node.product,
                            &node.hid_name,
                            serial,
                            transport,
                        ) {
                            found.push(ListedMouse::Supported(mouse));
                            found_any_on_node = true;
                        }
                    }

                    if found_any_on_node || node.receiver_kind().is_some() {
                        handled_groups.insert(node.physical_group());
                    }
                }

                Maker::Razer(model) => {
                    let address = MouseAddress {
                        node: node.name.clone(),
                        slot: Slot::Direct,
                    };
                    let mut session = razer::Session::new(line.as_mut(), model);

                    if let Ok(mouse) = session.read_mouse(address, non_empty(&node.uniq), transport)
                    {
                        found.push(ListedMouse::Supported(mouse));
                        handled_groups.insert(node.physical_group());
                    }
                }

                Maker::SteelSeries(model) => {
                    let address = MouseAddress {
                        node: node.name.clone(),
                        slot: Slot::Direct,
                    };
                    let mut session = steelseries::Session::new(line.as_mut(), model);

                    if let Ok(mouse) = session.read_mouse(address, non_empty(&node.uniq), transport)
                    {
                        found.push(ListedMouse::Supported(mouse));
                        handled_groups.insert(node.physical_group());
                    }
                }

                Maker::Sinowealth(matched) => {
                    let address = MouseAddress {
                        node: node.name.clone(),
                        slot: Slot::Direct,
                    };
                    let mut session = sinowealth::Session::new(line.as_mut(), matched);

                    if let Ok(mouse) = session.read_mouse(address, non_empty(&node.uniq), transport)
                    {
                        found.push(ListedMouse::Supported(mouse));
                        handled_groups.insert(node.physical_group());
                    }
                }

                Maker::Roccat(model) => {
                    let address = MouseAddress {
                        node: node.name.clone(),
                        slot: Slot::Direct,
                    };
                    let mut session = roccat::Session::new(line.as_mut(), model);

                    if let Ok(mouse) = session.read_mouse(address, non_empty(&node.uniq), transport)
                    {
                        found.push(ListedMouse::Supported(mouse));
                        handled_groups.insert(node.physical_group());
                    }
                }
            }
        }

        let mut seen_unsupported = BTreeSet::new();

        for node in &nodes {
            if !node.descriptor.has_mouse || node.descriptor.has_keyboard {
                continue;
            }

            let group = node.physical_group();

            if handled_groups.contains(&group) || !seen_unsupported.insert(group) {
                continue;
            }

            found.push(ListedMouse::Unsupported(UnsupportedMouse {
                name: node.hid_name.clone(),
                vendor: node.vendor,
                product: node.product,
                transport: node.transport(),
            }));
        }

        found
    }

    pub fn read(&self, target: &MouseAddress) -> Result<Mouse> {
        let (node, maker, mut line) = self.open_target(target)?;

        match maker {
            Maker::Logitech => {
                let mut session = Session::new(
                    line.as_mut(),
                    node.descriptor.hidpp_short,
                    node.descriptor.hidpp_long,
                );
                let serial = match target.slot {
                    Slot::Direct => non_empty(&node.uniq),
                    Slot::Receiver(_) => None,
                };

                session.read_mouse(
                    target.clone(),
                    node.vendor,
                    node.product,
                    &node.hid_name,
                    serial,
                    node.transport(),
                )
            }

            Maker::Razer(model) => razer::Session::new(line.as_mut(), model).read_mouse(
                target.clone(),
                non_empty(&node.uniq),
                node.transport(),
            ),

            Maker::SteelSeries(model) => steelseries::Session::new(line.as_mut(), model)
                .read_mouse(target.clone(), non_empty(&node.uniq), node.transport()),

            Maker::Sinowealth(matched) => sinowealth::Session::new(line.as_mut(), matched)
                .read_mouse(target.clone(), non_empty(&node.uniq), node.transport()),

            Maker::Roccat(model) => roccat::Session::new(line.as_mut(), model).read_mouse(
                target.clone(),
                non_empty(&node.uniq),
                node.transport(),
            ),
        }
    }

    pub fn set_dpi(&self, target: &MouseAddress, dpi: u16) -> Result<DpiApplied> {
        let (node, maker, mut line) = self.open_target(target)?;

        match maker {
            Maker::Logitech => {
                let mut session = Session::new(
                    line.as_mut(),
                    node.descriptor.hidpp_short,
                    node.descriptor.hidpp_long,
                );

                session.set_dpi(target, dpi)
            }

            Maker::Razer(model) => razer::Session::new(line.as_mut(), model).set_dpi(dpi),

            Maker::SteelSeries(model) => {
                steelseries::Session::new(line.as_mut(), model).set_dpi(dpi)
            }

            Maker::Sinowealth(matched) => {
                sinowealth::Session::new(line.as_mut(), matched).set_dpi(dpi)
            }

            Maker::Roccat(model) => roccat::Session::new(line.as_mut(), model).set_dpi(dpi),
        }
    }

    pub fn set_steps(
        &self,
        target: &MouseAddress,
        steps: &[u16],
        active: usize,
    ) -> Result<StepsApplied> {
        let (node, maker, mut line) = self.open_target(target)?;

        match maker {
            Maker::Logitech => {
                let mut session = Session::new(
                    line.as_mut(),
                    node.descriptor.hidpp_short,
                    node.descriptor.hidpp_long,
                );

                session.set_steps(target, steps, active)
            }

            Maker::Razer(model) => {
                razer::Session::new(line.as_mut(), model).set_steps(steps, active)
            }

            Maker::SteelSeries(model) => {
                steelseries::Session::new(line.as_mut(), model).set_steps(steps, active)
            }

            Maker::Sinowealth(matched) => {
                sinowealth::Session::new(line.as_mut(), matched).set_steps(steps, active)
            }

            Maker::Roccat(model) => {
                roccat::Session::new(line.as_mut(), model).set_steps(steps, active)
            }
        }
    }

    pub fn set_report_rate(&self, target: &MouseAddress, hz: u16) -> Result<ReportRateApplied> {
        let (node, maker, mut line) = self.open_target(target)?;

        match maker {
            Maker::Logitech => {
                let mut session = Session::new(
                    line.as_mut(),
                    node.descriptor.hidpp_short,
                    node.descriptor.hidpp_long,
                );

                session.set_report_rate(target, hz, node.transport())
            }

            Maker::Razer(model) => razer::Session::new(line.as_mut(), model).set_report_rate(hz),

            Maker::SteelSeries(model) => {
                steelseries::Session::new(line.as_mut(), model).set_report_rate(hz)
            }

            Maker::Sinowealth(matched) => {
                sinowealth::Session::new(line.as_mut(), matched).set_report_rate(hz)
            }

            Maker::Roccat(model) => roccat::Session::new(line.as_mut(), model).set_report_rate(hz),
        }
    }

    pub fn set_profile_control(
        &self,
        target: &MouseAddress,
        control: ProfileControl,
    ) -> Result<DpiStorage> {
        let (node, maker, mut line) = self.open_target(target)?;

        match maker {
            Maker::Logitech => {
                let mut session = Session::new(
                    line.as_mut(),
                    node.descriptor.hidpp_short,
                    node.descriptor.hidpp_long,
                );

                session.set_profile_control(target, control)
            }

            Maker::Razer(_) | Maker::SteelSeries(_) | Maker::Sinowealth(_) | Maker::Roccat(_) => {
                Err(Error::FeatureNotSupported)
            }
        }
    }

    fn open_target(&self, target: &MouseAddress) -> Result<(SysfsNode, Maker, Box<dyn Line>)> {
        if !target.is_valid() {
            return Err(Error::NotADevice);
        }

        let node = self.devices.node(&target.node)?;

        let Some(maker) = node.maker() else {
            if node.descriptor.has_keyboard && !node.descriptor.has_mouse {
                return Err(Error::NotAMouse);
            }

            return Err(Error::NotSupported);
        };

        node.check_slot(target.slot)?;

        let line = self.devices.open(&node)?;

        Ok((node, maker, line))
    }
}

fn non_empty(text: &str) -> Option<String> {
    let trimmed = text.trim();

    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn read_bounded_bytes(path: &Path, limit: u64) -> std::io::Result<Vec<u8>> {
    let file = File::open(path)?;
    let mut buffer = Vec::new();

    file.take(limit + 1).read_to_end(&mut buffer)?;

    if buffer.len() as u64 > limit {
        return Err(std::io::ErrorKind::InvalidData.into());
    }

    Ok(buffer)
}

fn read_bounded_string(path: &Path, limit: u64) -> std::io::Result<String> {
    let bytes = read_bounded_bytes(path, limit)?;

    String::from_utf8(bytes).map_err(|_| std::io::ErrorKind::InvalidData.into())
}

fn parse_dev_numbers(text: &str) -> Option<(u32, u32)> {
    let (major_part, minor_part) = text.trim().split_once(':')?;

    Some((major_part.parse().ok()?, minor_part.parse().ok()?))
}

fn parse_hid_id(uevent: &str) -> Option<(u16, u16, u16)> {
    let line = uevent_value(uevent, "HID_ID")?;
    let mut parts = line.split(':');

    let bus = u16::from_str_radix(parts.next()?, 16).ok()?;
    let vendor = u32::from_str_radix(parts.next()?, 16).ok()?;
    let product = u32::from_str_radix(parts.next()?, 16).ok()?;

    if parts.next().is_some() {
        return None;
    }

    Some((
        bus,
        u16::try_from(vendor).ok()?,
        u16::try_from(product).ok()?,
    ))
}

fn uevent_value(uevent: &str, key: &str) -> Option<String> {
    uevent.lines().find_map(|line| {
        let (found_key, value) = line.split_once('=')?;

        (found_key == key).then(|| value.trim().to_owned())
    })
}
