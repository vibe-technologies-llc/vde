use std::{
    collections::HashMap,
    fs, io, iter,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

use zbus::{OwnedVariant, Variant};

use crate::{
    disk::Part,
    objects::{Said, path_in, path_of, taken},
    table_of_files::places_in,
};

const FSTAB: &str = "fstab";
const OPTIONS: &str = "opts";
const WAITS: &str = "noauto";

pub type Item = (String, Said);

#[derive(Clone, Debug, PartialEq)]
pub struct Begins {
    pub at: PathBuf,
    pub is_on: bool,
    item: Item,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Adds(Item),
    Replaces { old: Item, new: Item },
}

impl Begins {
    pub(crate) fn of(block: &Said) -> Option<Self> {
        let items: Vec<Item> = taken(block, "Configuration")?;
        let item = items.into_iter().find(|(kind, _)| kind == FSTAB)?;

        Some(Self {
            at: path_in(&item.1, "dir")?,
            is_on: !options_of(&item.1).iter().any(|option| option == WAITS),
            item,
        })
    }

    fn turned(&self, is_on: bool) -> Option<Change> {
        if self.is_on == is_on {
            return None;
        }

        let kept = options_of(&self.item.1)
            .into_iter()
            .filter(|option| option != WAITS);
        let options: Vec<String> = if is_on {
            kept.collect()
        } else {
            kept.chain([WAITS.to_owned()]).collect()
        };

        let mut new = self.item.clone();

        new.1
            .insert(OPTIONS.to_owned(), bytes(options.join(",").as_bytes()));

        Some(Change::Replaces {
            old: self.item.clone(),
            new,
        })
    }
}

pub fn change_of(part: &Part, is_on: bool, is_taken: impl Fn(&Path) -> bool) -> Option<Change> {
    match &part.begins {
        Some(begins) => begins.turned(is_on),

        None => (is_on && part.can_begin_with_the_machine())
            .then(|| Change::Adds(added(part, is_taken))),
    }
}

pub fn is_taken_on_this_machine() -> impl Fn(&Path) -> bool {
    let places = places_in(&fs::read_to_string("/etc/fstab").unwrap_or_default());

    move |at| {
        let has_something_in_it = || match fs::read_dir(at) {
            Ok(mut inside) => inside.next().is_some(),
            Err(error) => error.kind() != io::ErrorKind::NotFound,
        };

        places.iter().any(|place| place == at) || has_something_in_it()
    }
}

fn place_of(part: &Part, is_taken: impl Fn(&Path) -> bool) -> PathBuf {
    let name = part
        .called()
        .map(|name| name.replace(|letter: char| letter == '/' || letter.is_control(), "-"))
        .filter(|name| !["", ".", ".."].contains(&name.trim()))
        .unwrap_or_else(|| part.uuid.clone());
    let numbered = (2_u32..).map(|number| format!("{name} {number}"));

    iter::once(name.clone())
        .chain(numbered)
        .map(|name| Path::new("/mnt").join(name))
        .find(|at| !is_taken(at))
        .expect("one of the numbers is free")
}

fn added(part: &Part, is_taken: impl Fn(&Path) -> bool) -> Item {
    const HARMLESS: &str = "nosuid,nodev,nofail,x-gvfs-show";

    let source = format!("UUID={}", part.uuid);
    let at = place_of(part, is_taken);

    let said = HashMap::from([
        ("fsname".to_owned(), bytes(source.as_bytes())),
        ("dir".to_owned(), bytes(at.as_os_str().as_bytes())),
        ("type".to_owned(), bytes(b"auto")),
        (OPTIONS.to_owned(), bytes(HARMLESS.as_bytes())),
        ("freq".to_owned(), number(0)),
        ("passno".to_owned(), number(0)),
    ]);

    (FSTAB.to_owned(), said)
}

fn options_of(said: &Said) -> Vec<String> {
    taken::<Vec<u8>>(said, OPTIONS)
        .map(|bytes| {
            path_of(bytes)
                .to_string_lossy()
                .split(',')
                .filter(|option| !option.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn bytes(text: &[u8]) -> OwnedVariant {
    let ended: Vec<u8> = text.iter().copied().chain([0]).collect();

    owned(Variant::from(ended))
}

fn number(number: i32) -> OwnedVariant {
    owned(Variant::from(number))
}

fn owned(value: Variant<'_>) -> OwnedVariant {
    OwnedVariant::try_from(value).expect("a value without a file in it can be kept")
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{Change, FSTAB, change_of};
    use crate::{
        disk::{Holds, Part},
        objects::path_in,
    };

    fn part(label: &str, uuid: &str) -> Part {
        Part {
            label: label.to_owned(),
            uuid: uuid.to_owned(),
            ..Part::imagined("sdz1", 1, 0, 0, Holds::Files("ext4".to_owned()))
        }
    }

    fn place(part: &Part, taken: &[&str]) -> Option<String> {
        let is_taken = |at: &Path| taken.iter().any(|taken| Path::new(taken) == at);

        match change_of(part, true, is_taken)? {
            Change::Adds((kind, said)) => {
                assert_eq!(kind, FSTAB);
                Some(path_in(&said, "dir")?.to_str()?.to_owned())
            }

            Change::Replaces { .. } => None,
        }
    }

    #[test]
    fn a_drive_opened_with_the_machine_lies_below_mnt_whatever_it_is_called() {
        let at = |label| place(&part(label, "1-2"), &[]).unwrap();

        assert_eq!(at("Films"), "/mnt/Films");
        assert_eq!(at(".."), "/mnt/1-2");
        assert_eq!(at(" .. "), "/mnt/1-2");
        assert_eq!(at("../etc"), "/mnt/..-etc");
        assert_eq!(at("a\nb"), "/mnt/a-b");
    }

    #[test]
    fn two_drives_that_are_called_alike_get_a_folder_each() {
        let data = part("Basic data partition", "1-2");

        assert_eq!(
            place(&data, &["/mnt/Basic data partition"]).unwrap(),
            "/mnt/Basic data partition 2"
        );
        assert_eq!(
            place(
                &data,
                &["/mnt/Basic data partition", "/mnt/Basic data partition 2"]
            )
            .unwrap(),
            "/mnt/Basic data partition 3"
        );
    }

    #[test]
    fn nothing_is_written_for_what_cannot_be_told_from_others() {
        assert_eq!(place(&part("Films", ""), &[]), None);
        assert_eq!(place(&part("Films", "1 / ext4"), &[]), None);
        assert!(!part("Films", "").can_begin_with_the_machine());
    }
}
