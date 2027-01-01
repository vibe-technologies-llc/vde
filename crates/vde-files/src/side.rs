use std::{iter, path::Path};

use vde_status::Drive;
use vde_toolkit::config::{self, SidePart};

use crate::{files::Files, places::Place, plugged};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Beside {
    pub part: SidePart,
    pub key: String,
    pub was_known_as: Option<String>,
    pub name: String,
}

impl Beside {
    pub fn goes_by(&self, key: &str) -> bool {
        self.key == key || self.was_known_as.as_deref() == Some(key)
    }
}

impl Files {
    pub fn at_the_side(&self) -> Vec<Beside> {
        let mut all = self.all_that_may_be_at_the_side();

        all.retain(|beside| self.by.side_parts.contains(&beside.part) && !self.is_kept_off(beside));
        all
    }

    pub fn kept_off_the_side(&self) -> Vec<Beside> {
        let mut all = self.all_that_may_be_at_the_side();

        all.retain(|beside| self.is_kept_off(beside));
        all
    }

    fn is_kept_off(&self, beside: &Beside) -> bool {
        self.by.side_hidden.iter().any(|key| beside.goes_by(key))
    }

    fn all_that_may_be_at_the_side(&self) -> Vec<Beside> {
        let of_a_place = |part| {
            move |place: &Place| Beside {
                part,
                key: key_of(place),
                was_known_as: None,
                name: place.name.clone(),
            }
        };
        let this_computer = Beside {
            part: SidePart::Drives,
            key: key_at(Path::new(plugged::THIS_COMPUTER)),
            was_known_as: None,
            name: crate::words::place_this_computer().to_owned(),
        };
        let drives = self.plugged.drives.iter().map(|drive| Beside {
            part: SidePart::Drives,
            key: key_of_a_drive(drive),
            was_known_as: Some(named_key_of_a_drive(drive)),
            name: drive.called().to_owned(),
        });

        let mut all: Vec<Beside> = self
            .places
            .own
            .iter()
            .map(of_a_place(SidePart::Places))
            .chain(
                self.places
                    .favourites
                    .iter()
                    .map(of_a_place(SidePart::Favourites)),
            )
            .chain(iter::once(this_computer))
            .chain(drives)
            .collect();

        all.sort_by_key(|beside| place_in(&self.by, beside));
        all
    }
}

pub fn key_of(place: &Place) -> String {
    if place.key.is_empty() {
        key_at(&place.path)
    } else {
        place.key.to_owned()
    }
}

pub fn key_of_a_drive(drive: &Drive) -> String {
    if drive.id.is_empty() {
        named_key_of_a_drive(drive)
    } else {
        format!("drive {} {}", drive.label, drive.id)
    }
}

fn named_key_of_a_drive(drive: &Drive) -> String {
    if drive.label.is_empty() {
        key_at(&drive.device)
    } else {
        format!("drive {}", drive.label)
    }
}

pub fn key_at(path: &Path) -> String {
    path.display().to_string()
}

pub fn moved(shown: &[Beside], key: &str, place: usize) -> Vec<String> {
    let Some(part) = shown
        .iter()
        .find(|beside| beside.key == key)
        .map(|beside| beside.part)
    else {
        return shown.iter().map(|beside| beside.key.clone()).collect();
    };
    let others: Vec<&Beside> = shown.iter().filter(|beside| beside.key != key).collect();

    let first = others
        .iter()
        .position(|beside| beside.part == part)
        .unwrap_or(others.len());
    let count = others.iter().filter(|beside| beside.part == part).count();

    let mut keys: Vec<String> = others.iter().map(|beside| beside.key.clone()).collect();

    keys.insert(place.clamp(first, first + count), key.to_owned());
    keys
}

fn place_in(by: &config::Files, beside: &Beside) -> (usize, usize) {
    let of_the_part = by
        .side_parts
        .iter()
        .position(|part| *part == beside.part)
        .unwrap_or(by.side_parts.len());
    let of_the_key = by
        .side_order
        .iter()
        .position(|key| beside.goes_by(key))
        .unwrap_or(by.side_order.len());

    (of_the_part, of_the_key)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use vde_status::Drive;
    use vde_toolkit::config::SidePart;

    use super::{Beside, key_of_a_drive, moved};
    use crate::files::Files;

    fn shown() -> Vec<Beside> {
        [
            (SidePart::Places, "home"),
            (SidePart::Places, "music"),
            (SidePart::Places, "bin"),
            (SidePart::Drives, "disk"),
            (SidePart::Drives, "stick"),
        ]
        .map(|(part, key)| Beside {
            part,
            key: key.to_owned(),
            was_known_as: None,
            name: key.to_owned(),
        })
        .into()
    }

    #[test]
    fn of_two_drives_of_one_name_only_the_one_that_was_hidden_is_hidden() {
        let drive = |device: &str, id: &str| {
            let mut drive = Drive::stick(device, 1);

            "Backup".clone_into(&mut drive.label);
            id.clone_into(&mut drive.id);
            drive
        };
        let mut files = Files::new(PathBuf::from("/"));
        let hides = |files: &mut Files, key: String| {
            files.by.side_hidden = vec![key];
            files
                .kept_off_the_side()
                .iter()
                .filter(|beside| beside.name == files.plugged.drives[0].called())
                .count()
        };

        files.plugged.drives = vec![drive("/dev/sda1", "1111"), drive("/dev/sdb1", "2222")];

        let first = key_of_a_drive(&files.plugged.drives[0]);

        assert_eq!(hides(&mut files, first), 1);
        assert_eq!(hides(&mut files, "drive Backup".to_owned()), 2);
    }

    #[test]
    fn what_lies_at_the_side_is_moved_among_its_own_kind_only() {
        assert_eq!(
            moved(&shown(), "bin", 0),
            ["bin", "home", "music", "disk", "stick"]
        );
        assert_eq!(
            moved(&shown(), "home", 9),
            ["music", "bin", "home", "disk", "stick"]
        );
        assert_eq!(
            moved(&shown(), "stick", 0),
            ["home", "music", "bin", "stick", "disk"]
        );
        assert_eq!(moved(&shown(), "gone", 1).len(), 5);
    }
}
