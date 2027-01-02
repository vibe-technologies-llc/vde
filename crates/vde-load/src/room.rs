use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

const DEEPEST: usize = 8;

pub(crate) fn free_by_drive(proc: &Path, sys: &Path) -> HashMap<String, u64> {
    let mounts = fs::read_to_string(proc.join("self/mounts")).unwrap_or_default();
    let mut free: HashMap<String, u64> = HashMap::new();

    for (device, folder) in mounted_from_devices(&mounts) {
        let Some(room) = rustix::fs::statvfs(&folder)
            .ok()
            .map(|told| told.f_bavail.saturating_mul(told.f_frsize))
        else {
            continue;
        };

        for drive in drives_below(&sys.join("class/block"), &device, DEEPEST) {
            let known = free.entry(drive).or_default();

            *known = known.saturating_add(room);
        }
    }

    free
}

fn mounted_from_devices(mounts: &str) -> Vec<(String, PathBuf)> {
    const DEVICES: &str = "/dev/";

    let mut known = HashSet::new();

    mounts
        .lines()
        .filter_map(|line| {
            let mut fields = line.split(' ');

            let (device, folder) = (fields.next()?, fields.next()?);
            let device = device.strip_prefix(DEVICES)?;

            known.insert(device.to_owned()).then(|| {
                let whole = fs::canonicalize(Path::new(DEVICES).join(device)).ok();
                let name = whole
                    .as_deref()
                    .and_then(Path::file_name)
                    .map_or_else(|| device.to_owned(), |name| name.to_string_lossy().into());

                (name, unescaped(folder).into())
            })
        })
        .collect()
}

fn drives_below(blocks: &Path, device: &str, deepest: usize) -> Vec<String> {
    let Ok(at) = fs::canonicalize(blocks.join(device)) else {
        return Vec::new();
    };

    let carriers: Vec<String> = fs::read_dir(at.join("slaves"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|below| below.file_name().into_string().ok())
        .collect();

    if let Some(deepest) = deepest.checked_sub(1)
        && !carriers.is_empty()
    {
        return carriers
            .iter()
            .flat_map(|carrier| drives_below(blocks, carrier, deepest))
            .collect();
    }

    let whole = if at.join("partition").exists() {
        at.parent().unwrap_or(&at)
    } else {
        &at
    };

    whole
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .into_iter()
        .collect()
}

fn unescaped(folder: &str) -> String {
    [
        ("\\040", " "),
        ("\\011", "\t"),
        ("\\012", "\n"),
        ("\\134", "\\"),
    ]
    .into_iter()
    .fold(folder.to_owned(), |folder, (written, meant)| {
        folder.replace(written, meant)
    })
}

#[cfg(test)]
mod tests {
    use std::{env, fs, os::unix::fs::symlink, path::PathBuf, process};

    use super::{DEEPEST, drives_below, mounted_from_devices};

    struct Blocks(PathBuf);

    impl Blocks {
        fn new() -> Self {
            let root = env::temp_dir().join(format!("vde-load-room-{}", process::id()));
            let _ = fs::remove_dir_all(&root);

            for folder in [
                "devices/sda/sda2",
                "devices/dm-0/slaves",
                "devices/sdb",
                "class/block",
            ] {
                fs::create_dir_all(root.join(folder)).unwrap();
            }

            fs::write(root.join("devices/sda/sda2/partition"), "2").unwrap();

            for (name, at) in [
                ("sda", "sda"),
                ("sda2", "sda/sda2"),
                ("dm-0", "dm-0"),
                ("sdb", "sdb"),
            ] {
                symlink(
                    root.join("devices").join(at),
                    root.join("class/block").join(name),
                )
                .unwrap();
            }

            symlink(
                root.join("devices/sda/sda2"),
                root.join("devices/dm-0/slaves/sda2"),
            )
            .unwrap();
            Self(root)
        }
    }

    impl Drop for Blocks {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn what_is_free_belongs_to_the_drive_below_partitions_and_what_is_encrypted() {
        let blocks = Blocks::new();
        let of = |device: &str| drives_below(&blocks.0.join("class/block"), device, DEEPEST);

        assert_eq!(of("sda2"), ["sda"]);
        assert_eq!(of("dm-0"), ["sda"]);
        assert_eq!(of("sdb"), ["sdb"]);
        assert!(of("sdz").is_empty());
    }

    #[test]
    fn a_device_mounted_twice_is_counted_once_and_what_is_no_device_not_at_all() {
        let told = "/dev/made-up1 / btrfs rw 0 0\n/dev/made-up1 /home btrfs rw 0 0\nproc /proc proc rw 0 0\n/dev/made-up2 /run/media/A\\040stick vfat rw 0 0\n";

        assert_eq!(
            mounted_from_devices(told),
            [
                ("made-up1".to_owned(), PathBuf::from("/")),
                ("made-up2".to_owned(), PathBuf::from("/run/media/A stick")),
            ]
        );
    }
}
