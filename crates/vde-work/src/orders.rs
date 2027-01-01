use std::{
    fs, io,
    path::{Path, PathBuf},
};

use vde_config::{Files, Sorted};
use vde_core::{address_of, path_of};

use crate::state;

const NAMED: [(&str, Sorted); 7] = [
    ("name", Sorted::Name),
    ("size", Sorted::Size),
    ("kind", Sorted::Kind),
    ("changed", Sorted::Changed),
    ("created", Sorted::Created),
    ("permissions", Sorted::Permissions),
    ("owner", Sorted::Owner),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sorting {
    pub sorted: Sorted,
    pub is_falling: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Orders(Vec<(PathBuf, Sorting)>);

impl Sorting {
    pub const fn of(by: &Files) -> Self {
        Self {
            sorted: by.sorted,
            is_falling: by.is_falling,
        }
    }

    pub const fn put_into(self, by: &mut Files) {
        by.sorted = self.sorted;
        by.is_falling = self.is_falling;
    }
}

impl Orders {
    const MOST: usize = 200;

    pub fn place() -> Option<PathBuf> {
        state::place_of("folder-orders")
    }

    pub fn of_the_person() -> Self {
        Self::place()
            .map(|place| Self::load_from(&place))
            .unwrap_or_default()
    }

    pub fn load_from(path: &Path) -> Self {
        fs::read_to_string(path)
            .map(|text| Self::read(&text))
            .unwrap_or_default()
    }

    pub fn of(&self, folder: &Path) -> Option<Sorting> {
        self.0
            .iter()
            .find(|(kept, _)| kept == folder)
            .map(|(_, sorting)| *sorting)
    }

    pub fn by_for(&self, general: &Files, folder: &Path) -> Files {
        let mut by = general.clone();

        if let Some(own) = self.of(folder) {
            own.put_into(&mut by);
        }

        by
    }

    pub fn keep(&mut self, folder: &Path, sorting: Sorting) {
        self.forget(folder);
        self.0.push((folder.to_path_buf(), sorting));

        let too_many = self.0.len().saturating_sub(Self::MOST);

        self.0.drain(..too_many);
    }

    pub fn forget(&mut self, folder: &Path) {
        self.0.retain(|(kept, _)| kept != folder);
    }

    pub fn write_to(&self, path: &Path) -> io::Result<()> {
        state::keep(path, &self.written())
    }

    fn read(text: &str) -> Self {
        let mut orders = Self::default();

        for line in text.lines() {
            let mut parts = line.splitn(3, ' ');

            let (Some(sorted), Some(way), Some(address)) =
                (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let Some((_, sorted)) = NAMED.iter().find(|(name, _)| *name == sorted) else {
                continue;
            };

            if let Some(folder) = path_of(address) {
                orders.keep(
                    &folder,
                    Sorting {
                        sorted: *sorted,
                        is_falling: way == "falling",
                    },
                );
            }
        }

        orders
    }

    fn written(&self) -> String {
        self.0
            .iter()
            .filter_map(|(folder, sorting)| {
                let (name, _) = NAMED.iter().find(|(_, sorted)| *sorted == sorting.sorted)?;
                let way = if sorting.is_falling {
                    "falling"
                } else {
                    "rising"
                };

                Some(format!("{name} {way} {}\n", address_of(folder)))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::Path, process};

    use vde_config::{Files, Sorted};

    use super::{Orders, Sorting};

    const BY_SIZE: Sorting = Sorting {
        sorted: Sorted::Size,
        is_falling: true,
    };

    #[test]
    fn a_folder_keeps_an_order_of_its_own_through_the_file() {
        let folder = env::temp_dir().join(format!("vde-orders-{}", process::id()));
        let file = folder.join("vde/folder-orders");
        let mut orders = Orders::default();

        orders.keep(Path::new("/srv/a b\nc"), BY_SIZE);
        orders.write_to(&file).unwrap();

        let read = Orders::load_from(&file);

        assert_eq!(read, orders);
        assert_eq!(read.of(Path::new("/srv/a b\nc")), Some(BY_SIZE));
        assert_eq!(read.of(Path::new("/srv")), None);

        orders.forget(Path::new("/srv/a b\nc"));

        assert_eq!(orders, Orders::default());

        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_folder_without_an_order_of_its_own_follows_the_general_one() {
        let general = Files {
            shows_hidden: true,
            ..Files::default()
        };
        let mut orders = Orders::default();

        orders.keep(Path::new("/srv"), BY_SIZE);

        assert_eq!(
            orders.by_for(&general, Path::new("/srv")),
            Files {
                sorted: Sorted::Size,
                is_falling: true,
                ..general.clone()
            }
        );
        assert_eq!(orders.by_for(&general, Path::new("/srv/below")), general);
    }

    #[test]
    fn the_folder_sorted_longest_ago_is_forgotten_first() {
        let mut orders = Orders::default();
        let nth = |number: usize| format!("/{number}");

        for number in 0..Orders::MOST {
            orders.keep(Path::new(&nth(number)), BY_SIZE);
        }

        orders.keep(Path::new("/0"), BY_SIZE);
        orders.keep(Path::new("/new"), BY_SIZE);

        assert_eq!(orders.0.len(), Orders::MOST);
        assert_eq!(orders.of(Path::new("/1")), None);
        assert_eq!(orders.of(Path::new("/0")), Some(BY_SIZE));
    }
}
