use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

const MAX_POWER_SUPPLIES: usize = 256;
const MAX_READ_BYTES: u64 = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatteryStatus {
    Charging,
    Discharging,
    Full,
    NotCharging,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub status: BatteryStatus,
}

impl Battery {
    pub const fn is_charging(self) -> bool {
        matches!(self.status, BatteryStatus::Charging)
    }
}

pub fn battery_for_device(
    power_supply_root: &Path,
    device_sysfs: Option<&Path>,
    uniq: Option<&str>,
) -> Option<Battery> {
    let entries = fs::read_dir(power_supply_root).ok()?;
    let canonical_device = device_sysfs.and_then(|path| fs::canonicalize(path).ok());
    let device_ref = canonical_device.as_deref().or(device_sysfs);
    let normalized_uniq = uniq.and_then(normalize_mac_like);

    let mut entries: Vec<PathBuf> = entries
        .take(MAX_POWER_SUPPLIES)
        .flatten()
        .map(|entry| entry.path())
        .collect();

    entries.sort();

    for supply in entries {
        if !matches_device(&supply, device_ref, normalized_uniq.as_deref()) {
            continue;
        }

        if let Some(battery) = read_battery(&supply) {
            return Some(battery);
        }
    }

    None
}

fn matches_device(
    supply: &Path,
    device_sysfs: Option<&Path>,
    normalized_uniq: Option<&str>,
) -> bool {
    if let Some(device_path) = device_sysfs {
        let supply_device = supply.join("device");

        if let Ok(resolved) = fs::canonicalize(&supply_device)
            && share_device_tree(&resolved, device_path)
        {
            return true;
        }

        if let Ok(link) = fs::read_link(&supply_device) {
            let joined = if link.is_absolute() {
                link
            } else {
                supply.join(link)
            };

            if share_device_tree(&joined, device_path) {
                return true;
            }
        }
    }

    if let Some(uniq) = normalized_uniq
        && let Some(name) = supply.file_name().and_then(|name| name.to_str())
    {
        let lowered = name.to_ascii_lowercase();

        if lowered.contains(uniq) {
            return true;
        }

        let compact = uniq.replace(':', "");

        if compact.len() >= 12 && lowered.replace([':', '-', '_'], "").contains(&compact) {
            return true;
        }
    }

    false
}

fn share_device_tree(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }

    if a.starts_with(b) && is_specific_device_path(b) {
        return true;
    }

    if b.starts_with(a) && is_specific_device_path(a) {
        return true;
    }

    false
}

fn is_specific_device_path(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };

    !matches!(
        name,
        "" | "sys" | "devices" | "class" | "input" | "power_supply" | "virtual"
    )
}

fn read_battery(supply: &Path) -> Option<Battery> {
    if read_trimmed(&supply.join("type")).as_deref() != Some("Battery") {
        return None;
    }

    if read_trimmed(&supply.join("present")).as_deref() == Some("0") {
        return None;
    }

    let percent = read_trimmed(&supply.join("capacity"))
        .and_then(|text| text.parse::<i32>().ok())
        .map(|value| value.clamp(0, 100) as u8)
        .or_else(|| {
            let level = read_trimmed(&supply.join("capacity_level"))?;

            match level.as_str() {
                "Full" => Some(100),
                "High" => Some(75),
                "Normal" => Some(50),
                "Low" => Some(25),
                "Critical" => Some(5),
                _ => None,
            }
        })?;

    let status = match read_trimmed(&supply.join("status")).as_deref() {
        Some("Charging") => BatteryStatus::Charging,
        Some("Discharging") => BatteryStatus::Discharging,
        Some("Full") => BatteryStatus::Full,
        Some("Not charging") => BatteryStatus::NotCharging,
        _ => BatteryStatus::Unknown,
    };

    Some(Battery { percent, status })
}

fn read_trimmed(path: &Path) -> Option<String> {
    let file = File::open(path).ok()?;
    let mut text = String::new();

    file.take(MAX_READ_BYTES).read_to_string(&mut text).ok()?;
    Some(text.trim().to_owned())
}

fn normalize_mac_like(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == ':')
        .map(|ch| ch.to_ascii_lowercase())
        .collect();

    (cleaned.len() >= 8 && cleaned.chars().any(|ch| ch != '0' && ch != ':')).then_some(cleaned)
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        os::unix::fs::symlink,
        path::PathBuf,
        process,
        sync::atomic::{AtomicU32, Ordering},
    };

    use super::{Battery, BatteryStatus, battery_for_device};

    struct TempTree(PathBuf);

    impl TempTree {
        fn new(label: &str) -> Self {
            static COUNTER: AtomicU32 = AtomicU32::new(0);

            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let root = env::temp_dir().join(format!("vde-pads-bat-{label}-{}-{id}", process::id()));

            let _ = fs::remove_dir_all(&root);

            fs::create_dir_all(&root).unwrap();
            Self(root)
        }
    }

    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn battery_is_tied_to_its_gamepad_through_sysfs_device_and_ignores_unrelated_batteries() {
        let tree = TempTree::new("sysfs");
        let hid_dev = tree.0.join("devices/0005:054C:0CE6.0001");
        let input_dev = hid_dev.join("input/input12");
        let supplies = tree.0.join("power_supply");
        let laptop = supplies.join("BAT0");
        let pad_bat = supplies.join("ps-controller-battery-aa:bb:cc:dd:ee:ff");

        fs::create_dir_all(&input_dev).unwrap();
        fs::create_dir_all(&laptop).unwrap();
        fs::create_dir_all(&pad_bat).unwrap();

        fs::write(laptop.join("type"), "Battery\n").unwrap();
        fs::write(laptop.join("capacity"), "99\n").unwrap();
        fs::write(laptop.join("status"), "Discharging\n").unwrap();

        fs::write(pad_bat.join("type"), "Battery\n").unwrap();
        fs::write(pad_bat.join("scope"), "Device\n").unwrap();
        fs::write(pad_bat.join("capacity"), "65\n").unwrap();
        fs::write(pad_bat.join("status"), "Charging\n").unwrap();
        symlink(&hid_dev, pad_bat.join("device")).unwrap();

        let battery = battery_for_device(&supplies, Some(&input_dev), None);

        assert_eq!(
            battery,
            Some(Battery {
                percent: 65,
                status: BatteryStatus::Charging,
            })
        );
        assert!(battery.unwrap().is_charging());
    }

    #[test]
    fn battery_falls_back_to_capacity_level_and_clamps_hostile_values() {
        let tree = TempTree::new("level");
        let supplies = tree.0.join("power_supply");
        let switch_bat = supplies.join("nintendo_switch_controller_battery_11:22:33:44:55:66");

        fs::create_dir_all(&switch_bat).unwrap();
        fs::write(switch_bat.join("type"), "Battery\n").unwrap();
        fs::write(switch_bat.join("scope"), "Device\n").unwrap();
        fs::write(switch_bat.join("capacity_level"), "High\n").unwrap();
        fs::write(switch_bat.join("status"), "Discharging\n").unwrap();

        assert_eq!(
            battery_for_device(&supplies, None, Some("11:22:33:44:55:66")),
            Some(Battery {
                percent: 75,
                status: BatteryStatus::Discharging,
            })
        );

        fs::write(switch_bat.join("capacity"), "400\n").unwrap();

        assert_eq!(
            battery_for_device(&supplies, None, Some("11:22:33:44:55:66")),
            Some(Battery {
                percent: 100,
                status: BatteryStatus::Discharging,
            })
        );
    }
}
