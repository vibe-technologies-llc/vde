use std::{
    fs::{self, File},
    io::{self, Read},
    path::Path,
};

use vde_packing::unzipped;

use crate::guarding::lockdown::Lockdown;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecureBoot {
    On,
    Off,
    StartedByABios,
    NotSupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Iommu {
    On,
    PassesThrough,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Mitigated,
    Vulnerable,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Weakness {
    pub name: String,
    pub said: String,
    pub standing: Standing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    pub secure_boot: SecureBoot,
    pub needs_signed_modules: Option<bool>,
    pub security_modules: Option<Vec<String>>,
    pub weaknesses: Option<Vec<Weakness>>,
    pub iommu: Iommu,
    pub has_shadow_stacks: bool,
    pub tracks_branches: bool,
    pub empties_what_is_given: Option<bool>,
    pub empties_what_is_freed: Option<bool>,
}

pub(super) struct Root<'a>(pub(super) &'a Path);

impl Machine {
    pub fn of_this_computer() -> Self {
        Self::below(Path::new("/"))
    }

    pub fn below(root: &Path) -> Self {
        let root = Root(root);
        let abilities = root.abilities();
        let has = |names: [&str; 2]| abilities.iter().any(|ability| names.contains(&&**ability));
        let (given, freed) = root.emptied();

        Self {
            secure_boot: root.secure_boot(),
            needs_signed_modules: root.needs_signed_modules(),
            security_modules: root.security_modules(),
            weaknesses: root.weaknesses(),
            iommu: root.iommu(),
            has_shadow_stacks: has(["user_shstk", "gcs"]),
            tracks_branches: has(["ibt", "bti"]),
            empties_what_is_given: given,
            empties_what_is_freed: freed,
        }
    }
}

impl Root<'_> {
    fn says(&self, path: &str) -> Option<String> {
        let said = fs::read_to_string(self.0.join(path)).ok()?;

        Some(said.trim().to_owned())
    }

    fn names_in(&self, folder: &str) -> Option<Vec<String>> {
        let mut names: Vec<String> = fs::read_dir(self.0.join(folder))
            .ok()?
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();

        names.sort();
        Some(names)
    }

    pub(super) fn secure_boot(&self) -> SecureBoot {
        const FIRMWARE: &str = "sys/firmware/efi";
        const SAID_IN: &str = "efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c";

        let firmware = self.0.join(FIRMWARE);

        if !firmware.is_dir() {
            return SecureBoot::StartedByABios;
        }

        match fs::read(firmware.join(SAID_IN)).as_deref() {
            Ok([.., 1]) => SecureBoot::On,
            Ok(_) => SecureBoot::Off,
            Err(_) => SecureBoot::NotSupported,
        }
    }

    pub(super) fn lockdown(&self) -> Option<Lockdown> {
        const NAME: &str = "lockdown";

        let is_left_out = self
            .says("sys/kernel/security/lsm")
            .is_some_and(|all| all.split(',').all(|name| name != NAME));

        if is_left_out {
            return None;
        }

        let said = self.says("sys/kernel/security/lockdown")?;
        let (_, chosen) = said.split_once('[')?;

        Lockdown::of_the_word(chosen.split_once(']')?.0)
    }

    pub(super) fn lockdown_it_was_told(&self) -> Option<Lockdown> {
        words_told(&self.told())
            .filter_map(|said| said.strip_prefix("lockdown="))
            .filter_map(|level| Lockdown::of_the_word(level.trim_matches('"')))
            .max()
    }

    pub(super) fn is_told(&self, word: &str) -> bool {
        self.told().split_whitespace().any(|said| said == word)
    }

    pub(super) fn unsigned_modules(&self) -> Vec<String> {
        const MODULES: &str = "sys/module";
        const WITHOUT_A_TRUSTED_SIGNATURE: char = 'E';

        self.names_in(MODULES)
            .unwrap_or_default()
            .into_iter()
            .filter(|name| {
                self.says(&format!("{MODULES}/{name}/taint"))
                    .is_some_and(|taint| taint.contains(WITHOUT_A_TRUSTED_SIGNATURE))
            })
            .collect()
    }

    pub(super) fn modules_that_draw(&self) -> Vec<String> {
        const CARDS: &str = "sys/class/drm";
        const DEVICES: &str = "sys/bus/pci/devices";
        const DRAWS: &str = "0x03";

        let cards = self
            .names_in(CARDS)
            .unwrap_or_default()
            .into_iter()
            .map(|card| format!("{CARDS}/{card}/device"));
        let devices = self
            .names_in(DEVICES)
            .unwrap_or_default()
            .into_iter()
            .map(|device| format!("{DEVICES}/{device}"))
            .filter(|device| {
                self.says(&format!("{device}/class"))
                    .is_some_and(|class| class.starts_with(DRAWS))
            });

        let mut modules: Vec<String> = cards
            .chain(devices)
            .filter_map(|device| {
                let module = fs::read_link(self.0.join(device).join("driver/module")).ok()?;

                Some(module.file_name()?.to_str()?.to_owned())
            })
            .collect();

        modules.sort();
        modules.dedup();
        modules
    }

    fn told(&self) -> String {
        self.says("proc/cmdline").unwrap_or_default()
    }

    fn needs_signed_modules(&self) -> Option<bool> {
        let is_said = self.says("sys/module/module/parameters/sig_enforce")? == "Y";

        Some(
            is_said
                || self
                    .lockdown()
                    .is_some_and(|lockdown| lockdown != Lockdown::Off),
        )
    }

    fn security_modules(&self) -> Option<Vec<String>> {
        const ALWAYS_THERE: &str = "capability";

        let said = self.says("sys/kernel/security/lsm")?;

        Some(
            said.split(',')
                .filter(|name| !name.is_empty() && *name != ALWAYS_THERE)
                .map(str::to_owned)
                .collect(),
        )
    }

    fn weaknesses(&self) -> Option<Vec<Weakness>> {
        const TOLD_IN: &str = "sys/devices/system/cpu/vulnerabilities";

        let names = self.names_in(TOLD_IN)?;

        Some(
            names
                .into_iter()
                .filter_map(|name| {
                    let said = self.says(&format!("{TOLD_IN}/{name}"))?;

                    weakness(name, &said)
                })
                .collect(),
        )
    }

    fn iommu(&self) -> Iommu {
        const GROUPS: &str = "sys/kernel/iommu_groups";
        const LETS_ALL_THROUGH: &str = "identity";

        let groups = self.names_in(GROUPS).unwrap_or_default();

        if groups.is_empty() {
            return Iommu::Off;
        }

        let lets_all_through = groups.iter().all(|group| {
            self.says(&format!("{GROUPS}/{group}/type"))
                .is_some_and(|kind| kind == LETS_ALL_THROUGH)
        });

        if lets_all_through {
            Iommu::PassesThrough
        } else {
            Iommu::On
        }
    }

    fn abilities(&self) -> Vec<String> {
        let said = self.says("proc/cpuinfo").unwrap_or_default();

        said.lines()
            .filter_map(|line| line.split_once(':'))
            .find(|(name, _)| matches!(name.trim(), "flags" | "Features"))
            .map(|(_, abilities)| abilities.split_whitespace().map(str::to_owned).collect())
            .unwrap_or_default()
    }

    fn emptied(&self) -> (Option<bool>, Option<bool>) {
        let told = self.told();
        let built = self.how_the_kernel_was_built();

        let holds = |word: &str, built_with: &str| {
            told_to(&told, word).or_else(|| {
                let built = built.as_ref()?;

                Some(built.lines().any(|line| line == built_with))
            })
        };

        (
            holds("init_on_alloc", "CONFIG_INIT_ON_ALLOC_DEFAULT_ON=y"),
            holds("init_on_free", "CONFIG_INIT_ON_FREE_DEFAULT_ON=y"),
        )
    }

    pub(super) fn how_the_kernel_was_built(&self) -> Option<String> {
        const MOST: u64 = 1 << 22;

        let release = self.says("proc/sys/kernel/osrelease").unwrap_or_default();
        let of_the_kernel = self.0.join("proc/config.gz");
        let kept = [
            self.0.join(format!("boot/config-{release}")),
            self.0.join(format!("usr/lib/modules/{release}/config")),
        ];

        unzipped_text(&of_the_kernel, MOST)
            .ok()
            .or_else(|| kept.iter().find_map(|path| fs::read_to_string(path).ok()))
    }
}

fn unzipped_text(path: &Path, most: u64) -> io::Result<String> {
    let mut text = String::new();

    unzipped(File::open(path)?)
        .take(most)
        .read_to_string(&mut text)?;
    Ok(text)
}

fn words_told(told: &str) -> impl Iterator<Item = &str> {
    told.split_whitespace().take_while(|said| *said != "--")
}

fn told_to(told: &str, word: &str) -> Option<bool> {
    words_told(told)
        .filter_map(|said| said.split_once('='))
        .filter(|(name, _)| *name == word)
        .filter_map(|(_, value)| match value {
            "1" | "y" | "Y" | "on" => Some(true),
            "0" | "n" | "N" | "off" => Some(false),
            _ => None,
        })
        .last()
}

fn weakness(name: String, said: &str) -> Option<Weakness> {
    const SAFE: &str = "Not affected";
    const GUARDED: &str = "Mitigation: ";
    const OPEN: &str = "ulnerable";
    const ONLY_WITH_BOTH_THREADS: &str = "SMT vulnerable";

    if said == SAFE {
        return None;
    }

    let is_open = said.replace(ONLY_WITH_BOTH_THREADS, "").contains(OPEN);
    let standing = if is_open {
        Standing::Vulnerable
    } else if said.contains(GUARDED) {
        Standing::Mitigated
    } else {
        Standing::Unknown
    };

    Some(Weakness {
        name: named(&name),
        said: said.replacen(GUARDED, "", 1),
        standing,
    })
}

fn named(file: &str) -> String {
    const KNOWN: [(&str, &str); 19] = [
        ("gather_data_sampling", "Downfall"),
        ("ghostwrite", "GhostWrite"),
        ("indirect_target_selection", "Indirect Target Selection"),
        ("itlb_multihit", "iTLB multihit"),
        ("l1tf", "L1 Terminal Fault"),
        ("mds", "Microarchitectural Data Sampling"),
        ("meltdown", "Meltdown"),
        ("mmio_stale_data", "MMIO stale data"),
        ("old_microcode", "Outdated microcode"),
        ("reg_file_data_sampling", "Register File Data Sampling"),
        ("retbleed", "Retbleed"),
        ("spec_rstack_overflow", "Inception"),
        ("spec_store_bypass", "Spectre variant 4"),
        ("spectre_v1", "Spectre variant 1"),
        ("spectre_v2", "Spectre variant 2"),
        ("srbds", "CrossTalk"),
        ("tsa", "Transient Scheduler Attacks"),
        ("tsx_async_abort", "TSX Asynchronous Abort"),
        ("vmscape", "VMScape"),
    ];

    KNOWN
        .iter()
        .find(|(known, _)| *known == file)
        .map_or_else(|| file.replace('_', " "), |(_, name)| (*name).to_owned())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{Iommu, Machine, SecureBoot, Standing, Weakness};
    use crate::scratch::Scratch;

    const ZIPPED_TO_EMPTY_WHAT_IS_GIVEN: [u8; 52] = [
        0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x03, 0x73, 0xf6, 0xf7, 0x73, 0xf3,
        0x74, 0x8f, 0xf7, 0xf4, 0xf3, 0x0c, 0x89, 0xf7, 0xf7, 0x8b, 0x77, 0xf4, 0xf1, 0xf1, 0x77,
        0x8e, 0x77, 0x71, 0x75, 0x73, 0x0c, 0xf5, 0x01, 0x09, 0xd8, 0x56, 0x72, 0x01, 0x00, 0x0d,
        0xd6, 0x2c, 0x45, 0x22, 0x00, 0x00, 0x00,
    ];

    fn machine(name: &str, files: &[(&str, &[u8])]) -> Machine {
        let scratch = Scratch::new(&format!("machine-{name}"));

        for (path, said) in files {
            let path = scratch.at(path);

            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, said).unwrap();
        }

        Machine::below(&scratch.at("."))
    }

    #[test]
    fn a_computer_that_tells_everything_is_read_as_it_says() {
        let machine = machine(
            "all",
            &[
                (
                    "sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c",
                    &[6, 0, 0, 0, 1],
                ),
                (
                    "sys/kernel/security/lockdown",
                    b"none [integrity] confidentiality\n",
                ),
                (
                    "sys/kernel/security/lsm",
                    b"lockdown,capability,landlock,yama",
                ),
                ("sys/module/module/parameters/sig_enforce", b"N\n"),
                (
                    "sys/devices/system/cpu/vulnerabilities/meltdown",
                    b"Not affected\n",
                ),
                (
                    "sys/devices/system/cpu/vulnerabilities/spectre_v2",
                    b"Mitigation: Retpolines; BHI: Vulnerable\n",
                ),
                (
                    "sys/devices/system/cpu/vulnerabilities/mds",
                    b"Mitigation: Clear CPU buffers; SMT vulnerable\n",
                ),
                (
                    "sys/devices/system/cpu/vulnerabilities/new_one",
                    b"Unknown: No mitigations\n",
                ),
                ("sys/kernel/iommu_groups/0/type", b"identity\n"),
                ("sys/kernel/iommu_groups/1/type", b"DMA-FQ\n"),
                (
                    "proc/cpuinfo",
                    b"processor\t: 0\nflags\t\t: fpu ibt user_shstk\n\nflags\t\t: fpu\n",
                ),
                (
                    "proc/cmdline",
                    b"quiet init_on_free=0 init_on_free=1 -- init_on_free=0\n",
                ),
                ("proc/config.gz", &ZIPPED_TO_EMPTY_WHAT_IS_GIVEN),
            ],
        );
        let weakness = |name: &str, said: &str, standing| Weakness {
            name: name.to_owned(),
            said: said.to_owned(),
            standing,
        };

        assert_eq!(
            machine,
            Machine {
                secure_boot: SecureBoot::On,
                needs_signed_modules: Some(true),
                security_modules: Some(vec![
                    "lockdown".to_owned(),
                    "landlock".to_owned(),
                    "yama".to_owned(),
                ]),
                weaknesses: Some(vec![
                    weakness(
                        "Microarchitectural Data Sampling",
                        "Clear CPU buffers; SMT vulnerable",
                        Standing::Mitigated,
                    ),
                    weakness("new one", "Unknown: No mitigations", Standing::Unknown),
                    weakness(
                        "Spectre variant 2",
                        "Retpolines; BHI: Vulnerable",
                        Standing::Vulnerable,
                    ),
                ]),
                iommu: Iommu::On,
                has_shadow_stacks: true,
                tracks_branches: true,
                empties_what_is_given: Some(true),
                empties_what_is_freed: Some(true),
            }
        );
    }

    #[test]
    fn a_computer_that_says_nothing_is_not_said_to_be_guarded() {
        assert_eq!(
            machine("nothing", &[("proc/version", b"Linux\n")]),
            Machine {
                secure_boot: SecureBoot::StartedByABios,
                needs_signed_modules: None,
                security_modules: None,
                weaknesses: None,
                iommu: Iommu::Off,
                has_shadow_stacks: false,
                tracks_branches: false,
                empties_what_is_given: None,
                empties_what_is_freed: None,
            }
        );
    }

    #[test]
    fn an_iommu_that_lets_every_device_through_is_not_called_on() {
        let machine = machine(
            "iommu",
            &[
                ("sys/kernel/iommu_groups/0/type", b"identity\n"),
                ("sys/kernel/iommu_groups/1/type", b"identity\n"),
                ("sys/firmware/efi/efivars/Other", &[0]),
            ],
        );

        assert_eq!(machine.iommu, Iommu::PassesThrough);
        assert_eq!(machine.secure_boot, SecureBoot::NotSupported);
    }

    #[test]
    fn how_the_kernel_was_built_is_also_read_from_the_file_beside_it() {
        let machine = machine(
            "built",
            &[
                ("proc/sys/kernel/osrelease", b"9.1-made-up\n"),
                (
                    "boot/config-9.1-made-up",
                    b"CONFIG_INIT_ON_FREE_DEFAULT_ON=y\n# CONFIG_INIT_ON_ALLOC_DEFAULT_ON is not set\n",
                ),
            ],
        );

        assert_eq!(machine.empties_what_is_given, Some(false));
        assert_eq!(machine.empties_what_is_freed, Some(true));
    }
}
