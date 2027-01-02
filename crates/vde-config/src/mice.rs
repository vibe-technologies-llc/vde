use std::num::NonZeroU16;

use serde::{Deserialize, Deserializer};

pub const MOST_MOUSE_STEPS: usize = 8;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct MouseSettings {
    #[serde(deserialize_with = "optional_positive_u16")]
    pub dpi: Option<u16>,
    #[serde(deserialize_with = "positive_u16_list")]
    pub steps: Vec<u16>,
    pub active_step: Option<usize>,
    #[serde(deserialize_with = "optional_positive_u16")]
    pub report_rate: Option<u16>,
}

impl MouseSettings {
    pub fn is_usual(&self) -> bool {
        self.chosen_dpi().is_none()
            && self.chosen_steps().is_empty()
            && self.active_step.is_none()
            && self.chosen_report_rate().is_none()
    }

    pub fn chosen_steps(&self) -> Vec<u16> {
        let mut kept = Vec::new();

        for &step in &self.steps {
            if step > 0 && !kept.contains(&step) {
                kept.push(step);

                if kept.len() >= MOST_MOUSE_STEPS {
                    break;
                }
            }
        }

        kept
    }

    pub fn chosen_active_step(&self) -> Option<usize> {
        let steps = self.chosen_steps();

        self.active_step.filter(|&index| index < steps.len())
    }

    pub fn chosen_dpi(&self) -> Option<u16> {
        if let Some(dpi) = self.dpi.filter(|&dpi| dpi > 0) {
            return Some(dpi);
        }

        let steps = self.chosen_steps();

        self.active_step.and_then(|index| steps.get(index).copied())
    }

    pub fn chosen_report_rate(&self) -> Option<u16> {
        self.report_rate.filter(|&hz| hz > 0)
    }
}

fn optional_positive_u16<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<u16>, D::Error> {
    Option::<NonZeroU16>::deserialize(deserializer).map(|value| value.map(NonZeroU16::get))
}

fn positive_u16_list<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u16>, D::Error> {
    Vec::<NonZeroU16>::deserialize(deserializer)
        .map(|values| values.into_iter().map(NonZeroU16::get).collect())
}

#[cfg(test)]
mod tests {
    use super::MouseSettings;
    use crate::{Settings, understood::understood};

    #[test]
    fn strange_mouse_values_fall_back_one_by_one_and_keep_the_rest() {
        let text = "\
[mice.\"046d:4082:unit-1a2b3c4d\"]
dpi = 0
steps = [400, 0, \"fast\", 1600]
active-step = 1
report-rate = 1000

[mice.\"046d:b034:serial-aa:bb\"]
dpi = 1200
report-rate = -5
";

        let (settings, skipped) = understood::<Settings>(text).unwrap();
        let skipped: Vec<String> = skipped.iter().map(ToString::to_string).collect();

        let first = &settings.mice["046d:4082:unit-1a2b3c4d"];

        assert_eq!(first.dpi, None);
        assert_eq!(first.steps, [400, 1600]);
        assert_eq!(first.active_step, Some(1));
        assert_eq!(first.chosen_dpi(), Some(1600));
        assert_eq!(first.chosen_report_rate(), Some(1000));

        let second = &settings.mice["046d:b034:serial-aa:bb"];

        assert_eq!(second.dpi, Some(1200));
        assert_eq!(second.report_rate, None);

        assert!(skipped.iter().any(|entry| entry.ends_with(".dpi")));
        assert!(skipped.iter().any(|entry| entry.ends_with(".report-rate")));
        assert!(skipped.iter().any(|entry| entry.contains(".steps[")));
    }

    #[test]
    fn an_old_settings_file_without_mice_loads_cleanly_and_writes_nothing_for_usual_mice() {
        let old = "version = 1\nappearance = \"light\"\n\n[pointer]\nspeed = 0.25\n";
        let (mut settings, skipped) = understood::<Settings>(old).unwrap();

        assert!(skipped.is_empty());
        assert!(settings.mice.is_empty());

        let unchanged = settings
            .edited(std::path::Path::new("settings.toml"), old)
            .unwrap();

        assert_eq!(unchanged, old);

        settings.mice.insert(
            "046d:c094:unit-00000001".to_owned(),
            MouseSettings::default(),
        );

        let with_usual_mouse = settings
            .edited(std::path::Path::new("settings.toml"), old)
            .unwrap();

        assert_eq!(with_usual_mouse, old);
        assert!(!with_usual_mouse.contains("[mice"));
    }

    #[test]
    fn mouse_settings_round_trip_through_toml() {
        let mut settings = Settings::default();

        settings.mice.insert(
            "046d:4082:unit-1a2b3c4d".to_owned(),
            MouseSettings {
                dpi: Some(1600),
                steps: vec![400, 800, 1600, 3200],
                active_step: Some(2),
                report_rate: Some(1000),
            },
        );

        let written = settings
            .edited(std::path::Path::new("settings.toml"), "")
            .unwrap();
        let (loaded, skipped) = understood::<Settings>(&written).unwrap();

        assert!(skipped.is_empty());
        assert_eq!(loaded.mice, settings.mice);
    }
}
