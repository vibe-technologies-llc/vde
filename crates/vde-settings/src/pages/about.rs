use std::{fs, rc::Rc, thread};

use vde_toolkit::{
    Drawn, Element, Post, Setting, in_a_card, machine,
    widgets::{Icon, Ink, Rect, Size},
};
use vde_words::common;

use crate::{
    Message, SettingsApp,
    sheet::{Row, Sheet},
    words,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct About {
    pub system: String,
    pub kernel: String,
    pub processor: String,
    pub graphics: String,
    pub memory: String,
    pub machine: String,
    pub is_loaded: bool,
}

impl About {
    pub fn look(adapter: Option<String>, post: &Post<Message>) {
        let post = post.clone();

        thread::spawn(move || {
            post.send(Message::About(Box::new(Self::read_here(adapter))));
        });
    }

    pub fn copied(&self) -> String {
        let mut lines = vec![format!("VDE: {VERSION}")];

        for (name, value) in [
            (words::about_system(), &self.system),
            (words::about_kernel(), &self.kernel),
            (words::about_processor(), &self.processor),
            (words::about_graphics(), &self.graphics),
            (words::about_memory(), &self.memory),
        ] {
            if !value.is_empty() {
                lines.push(format!("{name}: {value}"));
            }
        }

        lines.join("\n")
    }

    fn read_here(adapter: Option<String>) -> Self {
        let system = ["/etc/os-release", "/usr/lib/os-release"]
            .into_iter()
            .find_map(|path| fs::read_to_string(path).ok())
            .and_then(|text| system_in(&text))
            .unwrap_or_default();
        let kernel = machine::kernel();
        let processor = fs::read_to_string("/proc/cpuinfo")
            .ok()
            .and_then(|text| processor_in(&text))
            .unwrap_or_default();
        let graphics = machine::graphics(adapter.as_deref());
        let memory = fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|text| memory_in(&text))
            .unwrap_or_default();
        let machine = ["/proc/sys/kernel/hostname", "/etc/hostname"]
            .into_iter()
            .find_map(|path| fs::read_to_string(path).ok())
            .and_then(|text| first_line(&text))
            .unwrap_or_default();

        Self {
            system,
            kernel,
            processor,
            graphics,
            memory,
            machine,
            is_loaded: true,
        }
    }
}

pub fn fill(sheet: &mut Sheet, app: &SettingsApp) {
    let about = &app.about;
    let told = |name: &str, words: &str, value: String| {
        let shown = if value.is_empty() && about.is_loaded {
            words::unknown().to_owned()
        } else {
            value
        };

        Row::of(
            name,
            words,
            Element::setting(name, "", Setting::Told(shown), None),
        )
    };

    let version = words::about_version(VERSION);
    let of_vde = told("VDE", &version, VERSION.to_owned());
    let rows = vec![
        told(words::about_system(), &about.system, about.system.clone()),
        told(words::about_kernel(), &about.kernel, about.kernel.clone()),
        told(
            words::about_machine(),
            &about.machine,
            about.machine.clone(),
        ),
        told(
            words::about_processor(),
            &about.processor,
            about.processor.clone(),
        ),
        told(
            words::about_graphics(),
            &about.graphics,
            about.graphics.clone(),
        ),
        told(words::about_memory(), &about.memory, about.memory.clone()),
    ];
    let copy = Row::of(
        words::about_copy_details(),
        words::about_copy_details_about(),
        Element::setting(
            words::about_copy_details(),
            words::about_copy_details_about(),
            Setting::Press {
                text: common::copy().to_owned(),
                means: about.is_loaded.then_some(Message::CopyAbout),
            },
            None,
        ),
    );
    let first_start = vec![Row::of(
        words::first_start(),
        words::first_start_about(),
        Element::setting(
            words::first_start(),
            words::first_start_about(),
            Setting::Press {
                text: words::first_start_show().to_owned(),
                means: Some(Message::ShowTheFirstStart),
            },
            None,
        ),
    )];

    sheet.picture("", 8.0, sign_of_vde(version));
    sheet.found("", vec![of_vde, copy]);
    sheet.group("", rows);
    sheet.group("", first_start);
}

pub fn head(app: &SettingsApp) -> Element<Message> {
    in_a_card::acting(
        "copy details",
        Icon::Copy,
        words::about_copy_details(),
        app.about.is_loaded.then_some(Message::CopyAbout),
    )
}

fn sign_of_vde(version: String) -> Element<Message> {
    const TALL: f32 = 168.0;
    const ABOVE: f32 = 20.0;
    const SIGN: f32 = 64.0;
    const BELOW_THE_SIGN: f32 = 12.0;
    const NAME: f32 = 28.0;
    const LINE: f32 = 20.0;
    const ROUND: f32 = 15.0;
    const ACROSS: (f32, f32) = (18.0, 46.0);
    const DOWN: (f32, f32) = (21.0, 44.0);
    const THICK: f32 = 5.0;

    Element::Drawn(Drawn {
        wide: None,
        tall: TALL,
        draw: Rc::new(move |within, on| {
            let wear = *on.wear;
            let side = on.of(SIGN);
            let sign = Rect::new(
                (within.x + (within.width - side) / 2.0).round(),
                within.y + on.of(ABOVE),
                side,
                side,
            );
            let (round, thin) = (on.of(ROUND), on.thin());

            on.fill(sign, wear.raised, round);
            on.border(sign, wear.line, round, thin);

            let letter = Rect::new(
                sign.x + on.of(ACROSS.0),
                sign.y + on.of(DOWN.0),
                on.of(ACROSS.1 - ACROSS.0),
                on.of(DOWN.1 - DOWN.0),
            );
            let middle = letter.width / 2.0;

            on.curve(letter, on.of(THICK), wear.accent, 0.0, move |along| {
                let share = ((along - middle).abs() / middle).min(1.0);

                Some(letter.y + letter.height * (1.0 - share))
            });

            let name = Rect {
                y: sign.bottom() + on.of(BELOW_THE_SIGN),
                height: on.of(NAME),
                ..within
            };
            let below = Rect {
                y: name.bottom(),
                height: on.of(LINE),
                ..within
            };

            on.middle(
                name,
                "VDE",
                Ink::of(wear.text, wear.ground).sized(Size::Large).bold(),
            );
            on.middle(below, &version, Ink::of(wear.faint, wear.ground));
        }),
    })
    .spoken("VDE")
}

fn first_line(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_owned)
}

fn system_in(text: &str) -> Option<String> {
    let mut pretty = None;
    let mut name = None;
    let mut version = None;

    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        let Some((key, raw)) = line.split_once('=') else {
            continue;
        };
        let value = unquoted(raw.trim());

        if value.is_empty() {
            continue;
        }

        match key.trim() {
            "PRETTY_NAME" => pretty = Some(value),
            "NAME" => name = Some(value),
            "VERSION" => version = Some(value),
            "VERSION_ID" if version.is_none() => version = Some(value),
            _ => {}
        }
    }

    pretty.or_else(|| match (name, version) {
        (Some(name), Some(version)) => Some(format!("{name} {version}")),
        (Some(name), None) => Some(name),
        _ => None,
    })
}

fn unquoted(raw: &str) -> String {
    if let Some(inner) = raw
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    {
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();

        while let Some(letter) = chars.next() {
            if letter == '\\'
                && let Some(next) = chars.next()
            {
                out.push(next);
            } else {
                out.push(letter);
            }
        }

        return out;
    }

    raw.strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
        .unwrap_or(raw)
        .to_owned()
}

fn processor_in(text: &str) -> Option<String> {
    let mut model = None;
    let mut fallback = None;
    let mut count = 0_usize;

    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();

        match key {
            "processor" => count += 1,

            "model name" if model.is_none() && !value.is_empty() => {
                model = Some(collapsed(value));
            }

            "Model" | "Hardware" | "uarch" if fallback.is_none() && !value.is_empty() => {
                fallback = Some(collapsed(value));
            }

            _ => {}
        }
    }

    let model = model.or(fallback)?;

    Some(if count > 1 {
        format!("{model} × {count}")
    } else {
        model
    })
}

fn collapsed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn memory_in(text: &str) -> Option<String> {
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("MemTotal:") else {
            continue;
        };
        let kib: u64 = rest.split_whitespace().next()?.parse().ok()?;

        return Some(sized_kib(kib));
    }

    None
}

fn sized_kib(kib: u64) -> String {
    const UNITS: [&str; 4] = ["KiB", "MiB", "GiB", "TiB"];

    let mut left = kib as f64;
    let mut unit = 0;

    while left >= 1024.0 && unit + 1 < UNITS.len() {
        left /= 1024.0;
        unit += 1;
    }

    let numbers = vde_words::numbers();

    if unit > 0 && left < 100.0 {
        format!("{} {}", numbers.decimal(left, 1), UNITS[unit])
    } else {
        format!("{} {}", numbers.whole(left.round() as u64), UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use vde_config::Settings;

    use super::{About, fill, memory_in, processor_in, system_in};
    use crate::{SettingsApp, sheet::Body};

    #[test]
    fn os_release_prefers_pretty_name_and_unquotes_it() {
        assert_eq!(
            system_in("# comment\nNAME=\"Arch Linux\"\nPRETTY_NAME=\"Arch \\\"Test\\\" Linux\"\n"),
            Some("Arch \"Test\" Linux".to_owned())
        );
        assert_eq!(
            system_in("NAME='Debian'\nVERSION_ID=13\n"),
            Some("Debian 13".to_owned())
        );
        assert_eq!(system_in(""), None);
    }

    #[test]
    fn processor_and_memory_are_read_from_proc_text() {
        let cpu = "processor\t: 0\nmodel name\t: AMD  Ryzen 7\nSerial\t\t: 0000123456789\n\n\
                   processor\t: 1\nmodel name\t: AMD  Ryzen 7\n";
        let mem = "MemTotal:       32845120 kB\nMemFree:         1000000 kB\n";

        assert_eq!(processor_in(cpu), Some("AMD Ryzen 7 × 2".to_owned()));
        assert!(!processor_in(cpu).unwrap().contains("123456789"));
        assert_eq!(memory_in(mem), Some("31.3 GiB".to_owned()));
        assert_eq!(
            memory_in("MemTotal: 524288 kB\n"),
            Some("512 MiB".to_owned())
        );
    }

    #[test]
    fn copied_text_leaves_out_the_machine_name_and_other_private_details() {
        let about = About {
            system: "Example Linux".to_owned(),
            kernel: "Linux 6.12.0".to_owned(),
            processor: "Example CPU × 8".to_owned(),
            graphics: "Example GPU".to_owned(),
            memory: "16.0 GiB".to_owned(),
            machine: "secret-workstation".to_owned(),
            is_loaded: true,
        };
        let copied = about.copied();

        assert!(copied.contains(concat!("VDE: ", env!("CARGO_PKG_VERSION"))));
        assert!(copied.contains("System: Example Linux"));
        assert!(copied.contains("Kernel: Linux 6.12.0"));
        assert!(copied.contains("CPU: Example CPU × 8"));
        assert!(copied.contains("GPU: Example GPU"));
        assert!(copied.contains("Memory: 16.0 GiB"));
        assert!(!copied.contains("secret-workstation"));
        assert!(!copied.contains("Model"));
    }

    #[test]
    fn every_about_row_is_found_by_settings_search() {
        let mut sheet = crate::sheet::Sheet::of(&Settings::default());
        let app = SettingsApp {
            about: About {
                system: "Example OS".to_owned(),
                kernel: "Linux 6.12".to_owned(),
                processor: "Example CPU".to_owned(),
                graphics: "Example GPU".to_owned(),
                memory: "16.0 GiB".to_owned(),
                machine: "host".to_owned(),
                is_loaded: true,
            },
            ..SettingsApp::default()
        };

        fill(&mut sheet, &app);

        let rows: Vec<_> = sheet
            .groups
            .iter()
            .flat_map(|group| match &group.body {
                Body::Rows(rows) => rows.as_slice(),
                Body::Free(_) => &[],
            })
            .collect();

        for word in [
            "vde", "version", "system", "kernel", "cpu", "gpu", "memory", "model", "copy",
        ] {
            let sought = [word.to_owned()];

            assert!(
                rows.iter().any(|row| row.is_about(&sought)),
                "missing row for {word}"
            );
        }
    }
}
