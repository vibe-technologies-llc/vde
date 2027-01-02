use std::path::PathBuf;

use zbus::OwnedObjectPath;

use crate::{
    disk::{Disk, Holds, Kind, Part, Piece, Table},
    erasing::OwnErases,
    health::{Health, Of, Test, Verdict},
};

fn block(name: &str) -> OwnedObjectPath {
    OwnedObjectPath::try_from(format!("/imagined/{name}")).unwrap_or_default()
}

impl Disk {
    pub fn imagined(device: &str, name: &str, kind: Kind, size: u64, pieces: Vec<Piece>) -> Self {
        Self {
            name: name.to_owned(),
            is_plugged_in: matches!(kind, Kind::Stick | Kind::Card | Kind::Image(_)),
            device: PathBuf::from("/imagined").join(device),
            serial: "4X7-22A".to_owned(),
            table: Some(Table::Gpt),
            health: None,
            own_erases: OwnErases::default(),
            is_read_only: false,
            can_be_turned_off: false,
            can_be_ejected: false,
            block: block(device),
            drive: None,
            kind,
            size,
            pieces,
        }
    }
}

impl Part {
    pub fn imagined(device: &str, number: u32, start: u64, size: u64, holds: Holds) -> Self {
        Self {
            number: Some(number),
            name: String::new(),
            label: String::new(),
            device: PathBuf::from("/imagined").join(device),
            is_encrypted: false,
            is_read_only: false,
            at: Vec::new(),
            begins: None,
            is_in_the_tables: false,
            uuid: String::new(),
            identity: format!("imagined-{device}"),
            block: block(device),
            opened: None,
            opened_size: None,
            carries_the_machine: false,
            start,
            size,
            holds,
        }
    }

    #[must_use]
    pub fn identified_by(self, uuid: &str) -> Self {
        Self {
            uuid: uuid.to_owned(),
            ..self
        }
    }

    pub fn unlocked_behind(self, head: u64) -> Self {
        Self {
            is_encrypted: true,
            opened_size: Some(self.size - head),
            ..self
        }
    }
}

impl Health {
    pub fn imagined(verdict: Verdict) -> Self {
        Self {
            warmth: None,
            worked: None,
            bad_sectors: 0,
            test: Test::Never,
            looked_at: 1,
            of: Of::Nvme,
            verdict,
        }
    }
}
