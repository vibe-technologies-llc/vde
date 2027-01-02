use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use crate::table_of_files::{Mount, mounts_in, unescaped};

const ZFS: &str = "zfs";
const ONE_OF_A_POOL: &str = "zfs_member";

#[derive(Clone, Debug)]
pub struct Machine {
    root: PathBuf,
    devices: BTreeSet<String>,
    numbers: BTreeSet<String>,
    runs_from_a_pool: bool,
}

impl Machine {
    pub fn that_runs() -> Self {
        Self::under(Path::new("/"))
    }

    fn under(root: &Path) -> Self {
        let read = |path: &str| fs::read_to_string(root.join(path)).unwrap_or_default();

        let mounts = mounts_in(&read("proc/self/mountinfo"));
        let swaps = swaps_in(&read("proc/swaps"));

        let holds_a_swap = |mount: &&Mount| {
            swaps
                .iter()
                .any(|swap| home_of(swap, &mounts).is_some_and(|home| home.at == mount.at))
        };
        let of_the_machine: Vec<&Mount> = mounts
            .iter()
            .filter(|mount| is_of_the_machine(&mount.at) || holds_a_swap(mount))
            .collect();

        let sources = of_the_machine
            .iter()
            .map(|mount| mount.source.as_path())
            .chain(swaps.iter().map(PathBuf::as_path));

        let mounted: BTreeSet<String> =
            sources.filter_map(|path| kernel_name(root, path)).collect();
        let beside = all_of_each_btrfs(root)
            .into_iter()
            .filter(|all| !all.is_disjoint(&mounted))
            .flatten();

        Self {
            devices: beside.chain(mounted.iter().cloned()).collect(),
            numbers: of_the_machine
                .iter()
                .map(|mount| mount.number.clone())
                .collect(),
            runs_from_a_pool: of_the_machine.iter().any(|mount| mount.format == ZFS),
            root: root.to_owned(),
        }
    }

    pub fn lies_on(&self, device: &Path, format: Option<&str>) -> bool {
        if self.runs_from_a_pool && format == Some(ONE_OF_A_POOL) {
            return true;
        }

        kernel_name(&self.root, device)
            .is_some_and(|name| self.lies_above(&name, &mut BTreeSet::new()))
    }

    fn lies_above(&self, name: &str, looked_at: &mut BTreeSet<String>) -> bool {
        if !looked_at.insert(name.to_owned()) {
            return false;
        }

        let about = self.root.join("sys/class/block").join(name);
        let number = fs::read_to_string(about.join("dev")).unwrap_or_default();

        self.devices.contains(name)
            || self.numbers.contains(number.trim())
            || names_in(&about.join("holders"))
                .into_iter()
                .chain(parts_in(&about))
                .any(|above| self.lies_above(&above, looked_at))
    }
}

pub fn is_of_the_machine(at: &Path) -> bool {
    const HOMES: &str = "/home";
    const WITH_ALL_BELOW: [&str; 9] = [
        "/boot", "/efi", "/usr", "/var", "/etc", "/nix", "/opt", "/srv", "/root",
    ];

    let is_a_home = at.parent() == Some(Path::new(HOMES));

    at == Path::new("/")
        || at == Path::new(HOMES)
        || is_a_home
        || WITH_ALL_BELOW.iter().any(|above| at.starts_with(above))
}

fn swaps_in(listed: &str) -> Vec<PathBuf> {
    listed
        .lines()
        .skip(1)
        .filter_map(|line| line.split_whitespace().next())
        .map(unescaped)
        .collect()
}

fn home_of<'a>(file: &Path, mounts: &'a [Mount]) -> Option<&'a Mount> {
    if file.starts_with("/dev") {
        return None;
    }

    mounts
        .iter()
        .filter(|mount| file.starts_with(&mount.at))
        .max_by_key(|mount| mount.at.components().count())
}

fn kernel_name(root: &Path, device: &Path) -> Option<String> {
    let within = device.strip_prefix("/dev").ok()?;
    let real = fs::canonicalize(root.join("dev").join(within)).ok()?;

    Some(real.file_name()?.to_str()?.to_owned())
}

fn all_of_each_btrfs(root: &Path) -> Vec<BTreeSet<String>> {
    let known = root.join("sys/fs/btrfs");

    names_in(&known)
        .into_iter()
        .map(|one| {
            names_in(&known.join(one).join("devices"))
                .into_iter()
                .collect()
        })
        .collect()
}

fn parts_in(about: &Path) -> Vec<String> {
    names_in(about)
        .into_iter()
        .filter(|name| about.join(name).join("partition").is_file())
        .collect()
}

fn names_in(folder: &Path) -> Vec<String> {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        os::unix::fs::symlink,
        path::{Path, PathBuf},
        process,
    };

    use super::{Machine, is_of_the_machine};

    struct Imagined(PathBuf);

    impl Imagined {
        fn of(name: &str, mounts: &str, swaps: &str) -> Self {
            let root = env::temp_dir().join(format!("vde-machine-{}-{name}", process::id()));

            fs::create_dir_all(root.join("proc/self")).unwrap();
            fs::create_dir_all(root.join("dev/mapper")).unwrap();
            fs::write(root.join("proc/self/mountinfo"), mounts).unwrap();
            fs::write(
                root.join("proc/swaps"),
                format!("Filename\tType\tSize\tUsed\tPriority\n{swaps}"),
            )
            .unwrap();
            Self(root)
        }

        fn device(self, within: &str, number: &str, held_by: &[&str]) -> Self {
            let about = self.0.join("sys/class/block").join(within);
            let name = Path::new(within).file_name().unwrap();

            fs::create_dir_all(about.join("holders")).unwrap();
            fs::write(about.join("dev"), format!("{number}\n")).unwrap();
            fs::write(self.0.join("dev").join(name), "").unwrap();

            for holder in held_by {
                fs::write(about.join("holders").join(holder), "").unwrap();
            }

            self
        }

        fn called(self, name: &str, device: &str) -> Self {
            symlink(format!("../{device}"), self.0.join("dev/mapper").join(name)).unwrap();
            self
        }

        fn lies_on(&self, device: &str, format: Option<&str>) -> bool {
            Machine::under(&self.0).lies_on(Path::new(device), format)
        }
    }

    impl Drop for Imagined {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn homes_and_all_below_a_folder_of_the_system_are_the_machines_and_a_drive_inside_a_home_is_free()
     {
        for at in [
            "/",
            "/home",
            "/home/anna",
            "/var/lib",
            "/var/lib/containers",
            "/usr/local",
            "/root/old",
        ] {
            assert!(is_of_the_machine(Path::new(at)), "{at}");
        }

        for at in [
            "/home/anna/Games",
            "/mnt/films",
            "/run/media/anna/Stick",
            "/various",
        ] {
            assert!(!is_of_the_machine(Path::new(at)), "{at}");
        }
    }

    #[test]
    fn a_partition_below_a_lock_and_volumes_holds_the_system_that_runs() {
        let machine = Imagined::of(
            "volumes",
            "29 1 0:26 /@ / rw shared:1 - btrfs /dev/mapper/vg-root rw\n\
             40 29 8:33 / /run/media/me/Stick rw - ext4 /dev/sdc1 rw\n",
            "",
        )
        .device("sda2", "8:2", &["dm-0"])
        .device("dm-0", "254:0", &["dm-1", "dm-2"])
        .device("dm-1", "254:1", &[])
        .device("dm-2", "254:2", &[])
        .device("sdb1", "8:17", &["dm-3"])
        .device("dm-3", "254:3", &[])
        .device("sdc1", "8:33", &[])
        .called("vg-root", "dm-1");

        assert!(machine.lies_on("/dev/sda2", Some("LVM2_member")));
        assert!(!machine.lies_on("/dev/sdb1", Some("LVM2_member")));
        assert!(!machine.lies_on("/dev/sdc1", Some("ext4")));
    }

    #[test]
    fn a_drive_among_several_holds_the_system_on_a_part_of_what_they_are_together() {
        let machine = Imagined::of("together", "29 1 259:7 / / rw - ext4 /dev/root rw\n", "")
            .device("sda1", "8:1", &["md126"])
            .device("md126", "9:126", &[])
            .device("md126/md126p1", "259:7", &[]);

        fs::write(
            machine.0.join("sys/class/block/md126/md126p1/partition"),
            "1\n",
        )
        .unwrap();
        fs::create_dir_all(machine.0.join("sys/class/block/md126p1")).unwrap();
        fs::write(machine.0.join("sys/class/block/md126p1/dev"), "259:7\n").unwrap();

        assert!(machine.lies_on("/dev/sda1", Some("linux_raid_member")));
    }

    #[test]
    fn every_drive_of_a_btrfs_on_several_holds_the_system_and_those_of_another_do_not() {
        let machine = Imagined::of("btrfs", "29 1 0:26 /@ / rw - btrfs /dev/sda1 rw\n", "")
            .device("sda1", "8:1", &[])
            .device("sdb1", "8:17", &[])
            .device("sdc1", "8:33", &[])
            .device("sdd1", "8:49", &[]);

        for (one, devices) in [("1111", ["sda1", "sdb1"]), ("2222", ["sdc1", "sdd1"])] {
            for device in devices {
                let about = machine.0.join("sys/fs/btrfs").join(one).join("devices");

                fs::create_dir_all(&about).unwrap();
                fs::write(about.join(device), "").unwrap();
            }
        }

        assert!(machine.lies_on("/dev/sda1", Some("btrfs")));
        assert!(machine.lies_on("/dev/sdb1", Some("btrfs")));
        assert!(!machine.lies_on("/dev/sdc1", Some("btrfs")));
    }

    #[test]
    fn what_holds_the_memory_that_is_swapped_out_is_the_machines_too() {
        let machine = Imagined::of(
            "swap",
            "29 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
             30 29 8:17 / /mnt/large\\040one rw - ext4 /dev/sdb1 rw\n\
             31 29 8:49 / /mnt/other rw - ext4 /dev/sdd1 rw\n",
            "/dev/dm-0 partition 8 0 -2\n/mnt/large\\040one/swapfile file 8 0 -3\n",
        )
        .device("sda1", "8:1", &[])
        .device("sdb1", "8:17", &[])
        .device("sdc1", "8:33", &["dm-0"])
        .device("dm-0", "254:0", &[])
        .device("sdd1", "8:49", &[]);

        assert!(machine.lies_on("/dev/sdb1", Some("ext4")));
        assert!(machine.lies_on("/dev/sdc1", Some("LVM2_member")));
        assert!(!machine.lies_on("/dev/sdd1", Some("ext4")));
    }

    #[test]
    fn every_part_of_a_pool_is_the_machines_where_it_runs_from_one() {
        let mounts = "29 1 0:26 / / rw - zfs tank/root rw\n";
        let from_a_pool = Imagined::of("pool", mounts, "").device("sda1", "8:1", &[]);
        let from_none = Imagined::of("no-pool", "", "").device("sda1", "8:1", &[]);

        assert!(from_a_pool.lies_on("/dev/sda1", Some("zfs_member")));
        assert!(!from_a_pool.lies_on("/dev/sda1", Some("ext4")));
        assert!(!from_none.lies_on("/dev/sda1", Some("zfs_member")));
    }
}
