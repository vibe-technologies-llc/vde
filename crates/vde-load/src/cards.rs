use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::{
    graphics::Engine,
    machine::{Graphics, share},
    reader::short_text_of,
};

const VENDOR_OF_AMD: &str = "1002";
const BUSY: &str = "gpu_busy_percent";

#[derive(Clone, Debug)]
pub(crate) struct Card {
    folder: PathBuf,
    device: PathBuf,
    sensors: Option<PathBuf>,
    address: String,
    name: Arc<str>,
    tells_how_busy_it_is: bool,
}

impl Card {
    pub fn all_in(sys: &Path, shared: &Path, text: &mut Vec<u8>) -> Vec<Self> {
        let Ok(cards) = fs::read_dir(sys.join("class/drm")) else {
            return Vec::new();
        };

        let mut all: Vec<Self> = cards
            .flatten()
            .filter(|card| {
                card.file_name()
                    .to_str()
                    .and_then(|name| name.strip_prefix("card"))
                    .is_some_and(|number| number.bytes().all(|byte| byte.is_ascii_digit()))
            })
            .map(|card| Self::of(card.path(), shared, text))
            .collect();

        all.sort_by(|one, other| one.address.cmp(&other.address));
        all
    }

    fn of(folder: PathBuf, shared: &Path, text: &mut Vec<u8>) -> Self {
        let device = folder.join("device");
        let mut id = |name: &str| {
            short_text_of(&device.join(name), text)
                .map(|told| told.trim().trim_start_matches("0x").to_ascii_lowercase())
                .unwrap_or_default()
        };

        let (vendor, model, revision) = (id("vendor"), id("device"), id("revision"));

        Self {
            name: name_of(shared, &vendor, &model, &revision).into(),
            address: fs::canonicalize(&device)
                .ok()
                .and_then(|device| Some(device.file_name()?.to_str()?.to_owned()))
                .unwrap_or_default(),
            sensors: sensors_in(&device.join("hwmon")),
            tells_how_busy_it_is: device.join(BUSY).exists(),
            device,
            folder,
        }
    }

    pub const fn is_told_by_what_draws(&self) -> bool {
        !self.tells_how_busy_it_is
    }

    pub fn read(&self, engines: &HashMap<(String, Engine), f32>, text: &mut Vec<u8>) -> Graphics {
        let name = Arc::clone(&self.name);
        let mut told =
            |path: PathBuf| short_text_of(&path, text).map(|told| told.trim().to_owned());

        if told(self.device.join("power/runtime_status")).as_deref() == Some("suspended") {
            return Graphics {
                is_asleep: true,
                busy: Some(0.0),
                name,
                ..Graphics::default()
            };
        }

        let mut number = |path: PathBuf| told(path).and_then(|told| told.parse::<u64>().ok());

        let mut sensed = |kinds: &[&str]| {
            let sensors = self.sensors.as_ref()?;

            kinds.iter().find_map(|kind| number(sensors.join(kind)))
        };

        let warmth = sensed(&["temp1_input"]).map(|thousandths| thousandths as f32 / 1e3);
        let power =
            sensed(&["power1_average", "power1_input"]).map(|millionths| millionths as f32 / 1e6);
        let sensed_clock = sensed(&["freq1_input"]);
        let clock = sensed_clock.or_else(|| {
            let megahertz = number(self.folder.join("gt_act_freq_mhz"))
                .or_else(|| number(self.device.join("tile0/gt0/freq0/act_freq")))?;

            Some(megahertz.saturating_mul(1_000_000))
        });

        let engines: Vec<(Engine, f32)> = Engine::ALL
            .into_iter()
            .filter_map(|engine| {
                let busy = engines.get(&(self.address.clone(), engine))?;

                Some((engine, busy.min(1.0)))
            })
            .collect();
        let busiest = engines.iter().map(|(_, busy)| *busy).reduce(f32::max);

        Graphics {
            busy: number(self.device.join(BUSY))
                .map(|percent| share(percent, 100))
                .or(busiest),
            used: number(self.device.join("mem_info_vram_used")),
            total: number(self.device.join("mem_info_vram_total")),
            is_asleep: false,
            name,
            warmth,
            clock,
            power,
            engines,
        }
    }
}

fn sensors_in(folder: &Path) -> Option<PathBuf> {
    fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|sensors| sensors.path())
        .min()
}

fn name_of(shared: &Path, vendor: &str, model: &str, revision: &str) -> String {
    let read = |path: &str| {
        fs::read(shared.join(path)).map(|told| String::from_utf8_lossy(&told).into_owned())
    };
    let of_amd = || {
        (vendor == VENDOR_OF_AMD)
            .then(|| read("libdrm/amdgpu.ids").ok())
            .flatten()
            .and_then(|listed| named_by_amd(&listed, model, revision))
    };
    let of_any = || {
        ["hwdata/pci.ids", "misc/pci.ids"]
            .into_iter()
            .find_map(|path| read(path).ok())
            .and_then(|listed| named_by_pci(&listed, vendor, model))
    };
    let maker = maker_of(vendor);

    match of_amd().or_else(of_any) {
        Some(name) if maker.is_empty() || name.starts_with(maker) => name,
        Some(name) => format!("{maker} {name}"),
        None => maker.to_owned(),
    }
}

fn maker_of(vendor: &str) -> &'static str {
    match vendor {
        VENDOR_OF_AMD => "AMD",
        "8086" => "Intel",
        "10de" => "NVIDIA",
        _ => "",
    }
}

fn named_by_amd(listed: &str, model: &str, revision: &str) -> Option<String> {
    listed.lines().find_map(|line| {
        let mut fields = line.splitn(3, ',').map(str::trim);

        let is_it = fields.next()?.eq_ignore_ascii_case(model)
            && fields.next()?.eq_ignore_ascii_case(revision);

        is_it.then(|| fields.next().map(str::to_owned))?
    })
}

fn named_by_pci(listed: &str, vendor: &str, model: &str) -> Option<String> {
    let of_the_vendor = listed
        .lines()
        .skip_while(|line| !line.starts_with(vendor))
        .skip(1)
        .take_while(|line| line.is_empty() || line.starts_with(['\t', '#']));
    let whole = of_the_vendor
        .filter_map(|line| line.strip_prefix('\t'))
        .find_map(|line| line.strip_prefix(model)?.strip_prefix("  "))?;
    let sold_as = whole
        .rsplit_once('[')
        .and_then(|(_, name)| name.strip_suffix(']'))
        .unwrap_or(whole);

    sold_as
        .split('/')
        .next()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::{named_by_amd, named_by_pci};

    #[test]
    fn a_card_is_called_as_it_is_sold() {
        let of_amd =
            "# List\n1.0.0\n7480,\tC0,\tAMD Radeon RX 7600 XT\n7480,\tCF,\tAMD Radeon RX 7600\n";
        let of_all = "10de  NVIDIA Corporation\n\t2503  GA106 [GeForce RTX 3060]\n\t\t1043 8810  A board\n\t2504  GA106 [GeForce RTX 3060/3060 Lite]\n8086  Intel Corporation\n\t2503  Something else\n\t46a6  Alder Lake-P GT2 [Iris Xe Graphics]\n";

        assert_eq!(
            named_by_amd(of_amd, "7480", "cf").as_deref(),
            Some("AMD Radeon RX 7600")
        );
        assert_eq!(named_by_amd(of_amd, "7481", "cf"), None);
        assert_eq!(
            named_by_pci(of_all, "10de", "2504").as_deref(),
            Some("GeForce RTX 3060")
        );
        assert_eq!(
            named_by_pci(of_all, "8086", "46a6").as_deref(),
            Some("Iris Xe Graphics")
        );
        assert_eq!(named_by_pci(of_all, "10de", "46a6"), None);
    }
}
