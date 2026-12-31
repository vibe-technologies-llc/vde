use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::reader::short_text_of;

#[derive(Clone, Debug, Default)]
pub(crate) struct Chip {
    pub name: Arc<str>,
    warmth: Option<PathBuf>,
}

impl Chip {
    pub fn of(proc: &Path, sys: &Path, text: &mut Vec<u8>) -> Self {
        const SENSORS: [&str; 5] = [
            "k10temp",
            "zenpower",
            "coretemp",
            "cpu_thermal",
            "x86_pkg_temp",
        ];

        let told = short_text_of(&proc.join("cpuinfo"), text).unwrap_or_default();
        let warmth = fs::read_dir(sys.join("class/hwmon"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|sensors| sensors.path())
            .find(|sensors| {
                short_text_of(&sensors.join("name"), text)
                    .is_some_and(|name| SENSORS.contains(&name.trim()))
            })
            .map(|sensors| sensors.join("temp1_input"));

        Self {
            name: named_in(&told).into(),
            warmth,
        }
    }

    pub fn warmth(&self, text: &mut Vec<u8>) -> Option<f32> {
        let thousandths: i32 = short_text_of(self.warmth.as_ref()?, text)?
            .trim()
            .parse()
            .ok()?;

        Some(thousandths as f32 / 1e3)
    }
}

pub(crate) fn clock_of(sys: &Path, cores: usize, text: &mut Vec<u8>) -> Option<u64> {
    let kilohertz: Vec<u64> = (0..cores)
        .map_while(|core| {
            let path = format!("devices/system/cpu/cpu{core}/cpufreq/scaling_cur_freq");

            short_text_of(&sys.join(path), text)?.trim().parse().ok()
        })
        .collect();

    kilohertz
        .iter()
        .sum::<u64>()
        .checked_div(kilohertz.len() as u64)
        .map(|between| between.saturating_mul(1000))
}

fn named_in(cpuinfo: &str) -> String {
    const NOISE: [&str; 5] = ["(R)", "(TM)", "(r)", "(tm)", " CPU"];

    let whole = cpuinfo
        .lines()
        .find(|line| line.starts_with("model name"))
        .and_then(|line| line.split_once(':'))
        .map(|(_, name)| name)
        .unwrap_or_default();
    let quiet = NOISE
        .iter()
        .fold(whole.to_owned(), |name, noise| name.replace(noise, ""));
    let before_what_goes_with_it = quiet
        .split(['@'])
        .next()
        .and_then(|name| name.split(" with ").next())
        .unwrap_or_default();

    before_what_goes_with_it
        .split_ascii_whitespace()
        .filter(|word| !word.ends_with("-Core") && *word != "Processor")
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::named_in;

    #[test]
    fn a_processor_is_called_by_its_model_without_what_is_told_beside_it() {
        let named = |name: &str| named_in(&format!("processor\t: 0\nmodel name\t: {name}\n"));

        assert_eq!(
            named("AMD Ryzen 7 7800X3D 8-Core Processor"),
            "AMD Ryzen 7 7800X3D"
        );
        assert_eq!(
            named("AMD Ryzen 3 3200U with Radeon Vega Mobile Gfx"),
            "AMD Ryzen 3 3200U"
        );
        assert_eq!(
            named("Intel(R) Core(TM) i7-8565U CPU @ 1.80GHz"),
            "Intel Core i7-8565U"
        );
        assert_eq!(named_in("processor: 0\n"), "");
    }
}
