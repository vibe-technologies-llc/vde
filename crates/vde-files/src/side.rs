use std::{iter, path::Path};

use vde_status::Drive;
use vde_toolkit::config::{self, SidePart};

use crate::{files::Files, places::Place, plugged};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Beside {
    pub part: SidePart,
    pub key: String,
    pub name: String,
}

impl Files {
    pub fn at_the_side(&self) -> Vec<Beside> {
        let mut all = self.all_that_may_be_at_the_side();

        all.retain(|beside| {
            self.by.side_parts.contains(&beside.part) && !self.by.side_hidden.contains(&beside.key)
        });
        all
    }

    pub fn kept_off_the_side(&self) -> Vec<Beside> {
        let mut all = self.all_that_may_be_at_the_side();

        all.retain(|beside| self.by.side_hidden.contains(&beside.key));
        all
    }

    fn all_that_may_be_at_the_side(&self) -> Vec<Beside> {
        let of_a_place = |part| {
            move |place: &Place| Beside {
                part,
                key: key_of(place),
                name: place.name.clone(),
            }
        };
        let this_computer = Beside {
            part: SidePart::Drives,
            key: key_at(Path::new(plugged::THIS_COMPUTER)),
            name: crate::words::place_this_computer().to_owned(),
        };
        let drives = self.plugged.drives.iter().map(|drive| Beside {
            part: SidePart::Drives,
            key: key_of_a_drive(drive),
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
        .position(|key| *key == beside.key)
        .unwrap_or(by.side_order.len());

    (of_the_part, of_the_key)
}

#[cfg(test)]
mod tests {
    use vde_toolkit::config::SidePart;

    use super::{Beside, moved};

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
            name: key.to_owned(),
        })
        .into()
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
