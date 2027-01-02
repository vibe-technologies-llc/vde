use std::path::{Path, PathBuf};

use zbus::OwnedObjectPath;

use crate::{
    begins::{Begins, Item},
    erasing::OwnErases,
    health::Health,
    machine::{Machine, is_of_the_machine},
    objects::{
        ATA, About, BLOCK, DRIVE, ENCRYPTED, FILESYSTEM, LOOP, NVME, Objects, PARTITION, SWAP,
        Said, TABLE, led_to, path_in, paths_in, taken, written,
    },
};

pub const MEBIBYTE: u64 = 1 << 20;
const LEAST_FREE: u64 = 4 * MEBIBYTE;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Nvme,
    Solid,
    Spinning,
    Stick,
    Card,
    Disc,
    Image(PathBuf),
    Together,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Table {
    Gpt,
    Mbr,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Disk {
    pub name: String,
    pub kind: Kind,
    pub size: u64,
    pub device: PathBuf,
    pub serial: String,
    pub table: Option<Table>,
    pub pieces: Vec<Piece>,
    pub health: Option<Health>,
    pub is_read_only: bool,
    pub is_plugged_in: bool,
    pub can_be_turned_off: bool,
    pub can_be_ejected: bool,
    pub own_erases: OwnErases,
    pub(crate) block: OwnedObjectPath,
    pub(crate) drive: Option<OwnedObjectPath>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Free(Free),
    Part(Box<Part>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Free {
    pub start: u64,
    pub size: u64,
    pub is_inside: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Holds {
    Files(String),
    Swap { is_used: bool },
    Locked,
    More(Vec<Piece>),
    Other(String),
    Nothing,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub number: Option<u32>,
    pub start: u64,
    pub size: u64,
    pub name: String,
    pub label: String,
    pub device: PathBuf,
    pub holds: Holds,
    pub is_encrypted: bool,
    pub is_read_only: bool,
    pub at: Vec<PathBuf>,
    pub begins: Option<Begins>,
    pub(crate) is_in_the_tables: bool,
    pub(crate) uuid: String,
    pub(crate) identity: String,
    pub(crate) block: OwnedObjectPath,
    pub(crate) opened: Option<OwnedObjectPath>,
    pub(crate) opened_size: Option<u64>,
    pub(crate) carries_the_machine: bool,
}

impl Disk {
    pub(crate) fn all_in(objects: &Objects) -> Vec<Self> {
        let machine = Machine::that_runs();
        let mut all: Vec<Self> = objects
            .iter()
            .filter_map(|(path, about)| Self::of(path, about, objects))
            .collect();

        for disk in &mut all {
            mark_what_carries(&machine, &mut disk.pieces);
        }

        let drives: Vec<Option<OwnedObjectPath>> =
            all.iter().map(|disk| disk.drive.clone()).collect();

        for disk in &mut all {
            let sharing = drives
                .iter()
                .filter(|drive| drive.is_some() && **drive == disk.drive);

            if sharing.count() > 1 {
                disk.own_erases = OwnErases::default();
            }
        }

        all.sort_by_cached_key(|disk| (disk.is_plugged_in, disk.device.clone()));
        all
    }

    fn of(path: &OwnedObjectPath, about: &About, objects: &Objects) -> Option<Self> {
        let block = about.get(BLOCK)?;
        let size = taken(block, "Size").filter(|size| *size > 0)?;
        let is_a_part =
            about.contains_key(PARTITION) || led_to(block, "CryptoBackingDevice").is_some();

        if is_a_part {
            return None;
        }

        let drive = led_to(block, "Drive");
        let of_the_drive = drive.as_ref().and_then(|drive| objects.get(drive));
        let whole = of_the_drive.and_then(|about| about.get(DRIVE));
        let behind = about
            .get(LOOP)
            .and_then(|image| path_in(image, "BackingFile"));
        let is_together = led_to(block, "MDRaid").is_some();

        let says = |key| whole.and_then(|whole| taken(whole, key)).unwrap_or(false);
        let is_plugged_in = says("Removable") || taken(block, "HintAuto").unwrap_or(false);

        let kind = match (behind, whole) {
            (Some(behind), _) => Kind::Image(behind),
            (None, Some(whole)) => kind_of(whole, of_the_drive, is_plugged_in),
            (None, None) if is_together => Kind::Together,
            (None, None) => return None,
        };
        let device = device_of(block);

        let name = name_of(&kind, whole, block, &device);
        let table = about.get(TABLE);

        Some(Self {
            pieces: match table {
                Some(table) => pieces_of(path, table, size, objects),
                None => vec![Piece::Part(Box::new(Part::of(path, about, objects)?))],
            },
            table: table.and_then(|table| match written(table, "Type").as_str() {
                "gpt" => Some(Table::Gpt),
                "dos" => Some(Table::Mbr),
                _ => None,
            }),
            health: of_the_drive.and_then(Health::of),
            own_erases: of_the_drive
                .filter(|_| !is_plugged_in)
                .map(OwnErases::of)
                .unwrap_or_default(),
            is_read_only: taken(block, "ReadOnly").unwrap_or(false),
            is_plugged_in: is_plugged_in || matches!(kind, Kind::Image(_)),
            can_be_turned_off: is_plugged_in && says("CanPowerOff"),
            can_be_ejected: is_plugged_in && says("Ejectable"),
            serial: whole
                .map(|whole| written(whole, "Serial"))
                .unwrap_or_default(),
            block: path.clone(),
            name,
            kind,
            size,
            device,
            drive,
        })
    }

    pub fn id(&self) -> &str {
        self.block.as_str()
    }

    pub fn parts(&self) -> Vec<&Part> {
        let mut all = Vec::new();

        gathered(&self.pieces, &mut all);
        all
    }

    pub fn is_of_the_machine(&self) -> bool {
        self.parts().iter().any(|part| part.is_of_the_machine())
    }
}

impl Part {
    pub(crate) fn of(path: &OwnedObjectPath, about: &About, objects: &Objects) -> Option<Self> {
        let block = about.get(BLOCK)?;
        let partition = about.get(PARTITION);
        let encrypted = about.get(ENCRYPTED);
        let opened = encrypted.and_then(|encrypted| led_to(encrypted, "CleartextDevice"));
        let within = opened
            .as_ref()
            .map_or(Some(about), |opened| objects.get(opened))?;
        let within_block = within.get(BLOCK)?;

        Some(Self {
            number: partition.and_then(|partition| taken(partition, "Number")),
            start: partition
                .and_then(|partition| taken(partition, "Offset"))
                .unwrap_or_default(),
            size: taken(block, "Size").unwrap_or_default(),
            name: partition
                .map(|partition| written(partition, "Name"))
                .unwrap_or_default(),
            label: written(within_block, "IdLabel"),
            device: device_of(block),
            holds: holds_of(within, encrypted.is_some() && opened.is_none()),
            is_encrypted: encrypted.is_some(),
            is_read_only: taken(block, "ReadOnly").unwrap_or(false),
            at: within
                .get(FILESYSTEM)
                .map(|files| paths_in(files, "MountPoints"))
                .unwrap_or_default(),
            begins: Begins::of(within_block),
            is_in_the_tables: [
                (Some(block), "Configuration"),
                (Some(within_block), "Configuration"),
                (encrypted, "ChildConfiguration"),
            ]
            .into_iter()
            .filter_map(|(said, key)| taken::<Vec<Item>>(said?, key))
            .any(|items| !items.is_empty()),
            uuid: written(within_block, "IdUUID"),
            identity: partition
                .map(|partition| written(partition, "UUID"))
                .unwrap_or_default(),
            block: path.clone(),
            opened_size: opened
                .is_some()
                .then(|| taken(within_block, "Size"))
                .flatten(),
            carries_the_machine: false,
            opened,
        })
    }

    pub fn called(&self) -> Option<&str> {
        [&self.label, &self.name]
            .into_iter()
            .find(|name| !name.is_empty())
            .map(String::as_str)
    }

    pub fn is_of_the_machine(&self) -> bool {
        self.carries_the_machine
            || self.at.iter().any(|at| is_of_the_machine(at))
            || matches!(&self.holds, Holds::Swap { is_used: true })
            || matches!(&self.holds, Holds::More(pieces) if holds_the_machine(pieces))
    }

    pub fn head(&self) -> u64 {
        self.opened_size
            .map_or(0, |opened| self.size.saturating_sub(opened))
    }

    pub(crate) fn room_at(&self, size: u64) -> Option<u64> {
        size.checked_sub(self.head())
            .filter(|room| *room >= MEBIBYTE)
    }

    pub fn can_begin_with_the_machine(&self) -> bool {
        self.begins.is_some() || is_an_identity(&self.uuid)
    }

    pub fn used(&self) -> Option<(u64, u64)> {
        let room = rustix::fs::statvfs(self.at.first()?).ok()?;
        let whole = room.f_blocks * room.f_frsize;

        Some((whole - room.f_bfree * room.f_frsize, whole))
    }

    pub(crate) fn inner(&self) -> &OwnedObjectPath {
        self.opened.as_ref().unwrap_or(&self.block)
    }
}

fn kind_of(whole: &Said, about: Option<&About>, is_plugged_in: bool) -> Kind {
    let is_nvme = about.is_some_and(|about| about.contains_key(NVME));
    let is_ata = about.is_some_and(|about| about.contains_key(ATA));
    let holds_what_is_taken_out = taken(whole, "MediaRemovable").unwrap_or(false);
    let turns = taken::<i32>(whole, "RotationRate").unwrap_or_default();
    let is_a_card = written(whole, "ConnectionBus") == "sdio"
        || taken::<Vec<String>>(whole, "MediaCompatibility")
            .unwrap_or_default()
            .iter()
            .any(|media| media.starts_with("flash"));

    if taken(whole, "Optical").unwrap_or(false) {
        Kind::Disc
    } else if is_nvme {
        Kind::Nvme
    } else if is_a_card {
        Kind::Card
    } else if turns != 0 && !holds_what_is_taken_out {
        Kind::Spinning
    } else if is_plugged_in && !is_ata {
        Kind::Stick
    } else {
        Kind::Solid
    }
}

fn name_of(kind: &Kind, whole: Option<&Said>, block: &Said, device: &Path) -> String {
    if let Kind::Image(behind) = kind {
        return behind
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
    }

    let of_the_maker = whole.map(|whole| {
        let (maker, model) = (written(whole, "Vendor"), written(whole, "Model"));

        if model.starts_with(&maker) {
            model
        } else {
            format!("{maker} {model}").trim().to_owned()
        }
    });

    of_the_maker
        .into_iter()
        .chain([written(block, "HintName"), written(block, "IdLabel")])
        .find(|name| !name.is_empty())
        .unwrap_or_else(|| device.display().to_string())
}

fn device_of(block: &Said) -> PathBuf {
    ["PreferredDevice", "Device"]
        .into_iter()
        .find_map(|key| path_in(block, key))
        .unwrap_or_default()
}

fn holds_of(about: &About, is_locked: bool) -> Holds {
    let format = about
        .get(BLOCK)
        .map(|block| written(block, "IdType"))
        .unwrap_or_default();

    if is_locked {
        Holds::Locked
    } else if about.contains_key(FILESYSTEM) {
        Holds::Files(format)
    } else if let Some(swap) = about.get(SWAP) {
        Holds::Swap {
            is_used: taken(swap, "Active").unwrap_or(false),
        }
    } else if format.is_empty() {
        Holds::Nothing
    } else {
        Holds::Other(format)
    }
}

fn pieces_of(path: &OwnedObjectPath, table: &Said, size: u64, objects: &Objects) -> Vec<Piece> {
    let is_one_of_its = |about: &About| {
        about
            .get(PARTITION)
            .and_then(|partition| led_to(partition, "Table"))
            .is_some_and(|table| table == *path)
    };
    let says = |about: &About, key| {
        about
            .get(PARTITION)
            .and_then(|partition| taken(partition, key))
            .unwrap_or(false)
    };

    let (mut within, mut outside) = (Vec::new(), Vec::new());

    for (path, about) in objects.iter().filter(|(_, about)| is_one_of_its(about)) {
        let Some(part) = Part::of(path, about, objects) else {
            continue;
        };

        if says(about, "IsContained") {
            within.push(part);
        } else {
            outside.push((part, says(about, "IsContainer")));
        }
    }

    let outside = outside
        .into_iter()
        .map(|(mut part, holds_more)| {
            if holds_more {
                let room = (part.start + MEBIBYTE, part.start + part.size);

                part.holds =
                    Holds::More(with_what_is_free(std::mem::take(&mut within), room, true));
            }

            part
        })
        .collect();
    let end = if written(table, "Type") == "gpt" {
        size.saturating_sub(MEBIBYTE)
    } else {
        size
    };

    with_what_is_free(outside, (MEBIBYTE, end), false)
}

fn with_what_is_free(
    mut parts: Vec<Part>,
    (start, end): (u64, u64),
    is_inside: bool,
) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut at = start;

    parts.sort_by_key(|part| part.start);

    let between = |from: u64, to: u64| {
        let from = from.next_multiple_of(MEBIBYTE);
        let size = to.saturating_sub(from);

        (size >= LEAST_FREE).then_some(Piece::Free(Free {
            start: from,
            size,
            is_inside,
        }))
    };

    for part in parts {
        pieces.extend(between(at, part.start));
        at = at.max(part.start + part.size);
        pieces.push(Piece::Part(Box::new(part)));
    }

    pieces.extend(between(at, end));
    pieces
}

fn gathered<'a>(pieces: &'a [Piece], into: &mut Vec<&'a Part>) {
    for piece in pieces {
        if let Piece::Part(part) = piece {
            into.push(part);

            if let Holds::More(pieces) = &part.holds {
                gathered(pieces, into);
            }
        }
    }
}

fn mark_what_carries(machine: &Machine, pieces: &mut [Piece]) {
    for piece in pieces {
        let Piece::Part(part) = piece else {
            continue;
        };
        let format = match &part.holds {
            Holds::Files(format) | Holds::Other(format) => Some(format.as_str()),
            _ => None,
        };

        part.carries_the_machine = machine.lies_on(&part.device, format);

        if let Holds::More(pieces) = &mut part.holds {
            mark_what_carries(machine, pieces);
        }
    }
}

fn is_an_identity(uuid: &str) -> bool {
    !uuid.is_empty()
        && uuid
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

fn holds_the_machine(pieces: &[Piece]) -> bool {
    let mut parts = Vec::new();

    gathered(pieces, &mut parts);
    parts.iter().any(|part| part.is_of_the_machine())
}
