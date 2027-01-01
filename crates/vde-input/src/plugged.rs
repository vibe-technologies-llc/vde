use std::{fs, path::Path};

use evdev::AbsoluteAxisCode;

use crate::{Kind, Traits, stylus::PenManner};

const WORD: u16 = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluggedIn {
    pub name: String,
    pub kind: Kind,
    pub feels_pressure: bool,
    pub pen_buttons: [bool; 3],
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Bits(Vec<u64>);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Claims {
    pub keys: Bits,
    pub relative: Bits,
    pub absolute: Bits,
    pub properties: Bits,
}

impl Bits {
    fn written(text: &str) -> Self {
        Self(
            text.split_whitespace()
                .rev()
                .map(|word| u64::from_str_radix(word, 16).unwrap_or_default())
                .collect(),
        )
    }

    pub fn has(&self, code: u16) -> bool {
        self.0
            .get(usize::from(code / WORD))
            .is_some_and(|word| word & (1 << (code % WORD)) != 0)
    }
}

impl FromIterator<u16> for Bits {
    fn from_iter<T: IntoIterator<Item = u16>>(codes: T) -> Self {
        let mut words = Vec::new();

        for code in codes {
            let place = usize::from(code / WORD);

            if words.len() <= place {
                words.resize(place + 1, 0);
            }

            words[place] |= 1 << (code % WORD);
        }

        Self(words)
    }
}

impl Claims {
    pub fn of(device: &evdev::Device) -> Self {
        Self {
            keys: device
                .supported_keys()
                .into_iter()
                .flat_map(|keys| keys.iter())
                .map(|key| key.0)
                .collect(),
            relative: device
                .supported_relative_axes()
                .into_iter()
                .flat_map(|axes| axes.iter())
                .map(|axis| axis.0)
                .collect(),
            absolute: device
                .supported_absolute_axes()
                .into_iter()
                .flat_map(|axes| axes.iter())
                .map(|axis| axis.0)
                .collect(),
            properties: device.properties().iter().map(|kind| kind.0).collect(),
        }
    }

    fn written_in(folder: &Path) -> Self {
        let bits = |name| Bits::written(&fs::read_to_string(folder.join(name)).unwrap_or_default());

        Self {
            keys: bits("capabilities/key"),
            relative: bits("capabilities/rel"),
            absolute: bits("capabilities/abs"),
            properties: bits("properties"),
        }
    }
}

pub fn plugged_in() -> Vec<PluggedIn> {
    plugged_in_below(Path::new("/sys/class/input"))
}

fn plugged_in_below(folder: &Path) -> Vec<PluggedIn> {
    const NODE: &str = "event";

    let mut found: Vec<PluggedIn> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(NODE))
        .filter_map(|entry| {
            let device = entry.path().join("device");
            let name = fs::read_to_string(device.join("name")).ok()?;
            let claims = Claims::written_in(&device);

            Some(PluggedIn {
                name: name.trim_end_matches('\n').to_owned(),
                kind: Traits::claimed(&claims).kind(),
                feels_pressure: claims.absolute.has(AbsoluteAxisCode::ABS_PRESSURE.0),
                pen_buttons: PenManner::BUTTONS.map(|code| claims.keys.has(code)),
            })
        })
        .collect();

    found.sort_by(|first, second| first.name.cmp(&second.name));
    found
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::Path, process};

    use evdev::KeyCode;

    use super::{Bits, PluggedIn, plugged_in_below};
    use crate::Kind;

    fn device(folder: &Path, node: &str, told: [(&str, &str); 5]) {
        let device = folder.join(node).join("device");

        fs::create_dir_all(device.join("capabilities")).unwrap();

        for (name, text) in told {
            fs::write(device.join(name), format!("{text}\n")).unwrap();
        }
    }

    #[test]
    fn bits_are_the_same_whether_the_kernel_writes_them_or_tells_them() {
        let codes = [
            KeyCode::BTN_STYLUS.0,
            KeyCode::KEY_A.0,
            KeyCode::KEY_ENTER.0,
        ];
        let told: Bits = codes.into_iter().collect();
        let written = Bits::written("800 0 0 0 0 50000000\n");

        assert_eq!(told, written);
        assert!(codes.into_iter().all(|code| written.has(code)));
        assert!(!written.has(KeyCode::KEY_B.0) && !written.has(u16::MAX));
    }

    #[test]
    fn tablets_and_touchscreens_are_found_without_opening_any_device() {
        let folder = env::temp_dir().join(format!("vde-plugged-{}", process::id()));

        device(
            &folder,
            "event7",
            [
                ("name", "A tablet Pen"),
                ("properties", "1"),
                ("capabilities/key", "1c03 0 0 0 0 0"),
                ("capabilities/rel", "0"),
                ("capabilities/abs", "1000d000003"),
            ],
        );
        device(
            &folder,
            "event8",
            [
                ("name", "A screen"),
                ("properties", "2"),
                ("capabilities/key", "400 0 0 0 0 0"),
                ("capabilities/rel", "0"),
                ("capabilities/abs", "260800000000003"),
            ],
        );
        fs::create_dir_all(folder.join("input3")).unwrap();

        let found = plugged_in_below(&folder);

        fs::remove_dir_all(&folder).unwrap();

        assert_eq!(
            found,
            [
                PluggedIn {
                    name: "A screen".to_owned(),
                    kind: Kind::Touchscreen,
                    feels_pressure: false,
                    pen_buttons: [false; 3],
                },
                PluggedIn {
                    name: "A tablet Pen".to_owned(),
                    kind: Kind::PenTablet,
                    feels_pressure: true,
                    pen_buttons: [true, true, false],
                },
            ]
        );
    }
}
