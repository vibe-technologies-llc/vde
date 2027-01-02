use serde::{Deserialize, Serialize};

pub const MOST_TUNNEL_APPS: usize = 256;
const MOST_APP_ID_BYTES: usize = 255;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TunnelAppsMode {
    #[default]
    All,
    Except,
    Only,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct TunnelApps {
    pub mode: TunnelAppsMode,
    pub apps: Vec<String>,
}

impl TunnelAppsMode {
    pub const ALL: [Self; 3] = [Self::All, Self::Except, Self::Only];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Except => "except",
            Self::Only => "only",
        }
    }
}

impl TunnelApps {
    pub fn is_usual(&self) -> bool {
        self.mode == TunnelAppsMode::All && self.chosen_apps().is_empty()
    }

    pub fn chosen_apps(&self) -> Vec<String> {
        let mut kept = Vec::new();

        for raw in &self.apps {
            let Some(id) = normalize_app_id(raw) else {
                continue;
            };

            if !kept.contains(&id) {
                kept.push(id);

                if kept.len() >= MOST_TUNNEL_APPS {
                    break;
                }
            }
        }

        kept
    }

    pub fn contains_app(&self, id: &str) -> bool {
        let Some(id) = normalize_app_id(id) else {
            return false;
        };

        self.chosen_apps().iter().any(|chosen| chosen == &id)
    }
}

pub fn normalize_app_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let stripped = trimmed.strip_suffix(".desktop").unwrap_or(trimmed);

    if stripped.is_empty()
        || stripped.len() > MOST_APP_ID_BYTES
        || stripped
            .bytes()
            .any(|byte| byte == b'/' || byte == b'\\' || byte == 0 || byte.is_ascii_control())
    {
        return None;
    }

    Some(stripped.to_owned())
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, path::Path};

    use super::{MOST_TUNNEL_APPS, TunnelApps, TunnelAppsMode, normalize_app_id};
    use crate::{Settings, understood::understood};

    #[test]
    fn an_old_settings_file_with_only_trusted_vpns_loads_unchanged() {
        let old = "version = 1\n\n[vpn]\ntrusted = [\"7b0f1c5e-0d0b-4c9e-8a51-3f2f5f0f7a11\"]\n";
        let (mut settings, skipped) = understood::<Settings>(old).unwrap();

        assert!(skipped.is_empty());
        assert_eq!(
            settings.vpn.trusted,
            ["7b0f1c5e-0d0b-4c9e-8a51-3f2f5f0f7a11"]
        );
        assert!(settings.vpn.tunnels.is_empty());

        let written = settings.edited(Path::new("settings.toml"), old).unwrap();

        assert_eq!(written, old);

        settings.vpn.tunnels.insert(
            "7b0f1c5e-0d0b-4c9e-8a51-3f2f5f0f7a11".to_owned(),
            TunnelApps::default(),
        );

        let with_usual = settings.edited(Path::new("settings.toml"), old).unwrap();

        assert_eq!(with_usual, old);
        assert!(!with_usual.contains("[vpn.tunnels"));
    }

    #[test]
    fn per_tunnel_apps_round_trip_through_toml_and_fall_back_on_bad_values() {
        let uuid = "7b0f1c5e-0d0b-4c9e-8a51-3f2f5f0f7a11";
        let mut settings = Settings::default();

        settings.vpn.tunnels = BTreeMap::from([(
            uuid.to_owned(),
            TunnelApps {
                mode: TunnelAppsMode::Only,
                apps: vec![
                    "org.mozilla.firefox.desktop".to_owned(),
                    "org.mozilla.firefox".to_owned(),
                    "org.gnome.Geary".to_owned(),
                ],
            },
        )]);

        let written = settings.edited(Path::new("settings.toml"), "").unwrap();
        let (loaded, skipped) = understood::<Settings>(&written).unwrap();

        assert!(skipped.is_empty(), "{skipped:?}");

        let tunnel = &loaded.vpn.tunnels[uuid];

        assert_eq!(tunnel.mode, TunnelAppsMode::Only);
        assert_eq!(
            tunnel.chosen_apps(),
            ["org.mozilla.firefox", "org.gnome.Geary"]
        );
        assert!(tunnel.contains_app("org.mozilla.firefox.desktop"));

        let bad =
            format!("[vpn.tunnels.\"{uuid}\"]\nmode = \"sometimes\"\napps = [\"good.app\", 42]\n");
        let (recovered, skipped) = understood::<Settings>(&bad).unwrap();

        assert_eq!(recovered.vpn.tunnels[uuid].mode, TunnelAppsMode::All);
        assert_eq!(recovered.vpn.tunnels[uuid].chosen_apps(), ["good.app"]);
        assert!(
            skipped
                .iter()
                .any(|entry| entry.to_string().ends_with(".mode"))
        );
    }

    #[test]
    fn app_ids_are_normalized_and_bounded() {
        assert_eq!(
            normalize_app_id("  org.mozilla.firefox.desktop  ").as_deref(),
            Some("org.mozilla.firefox")
        );
        assert_eq!(normalize_app_id(""), None);
        assert_eq!(normalize_app_id(".desktop"), None);
        assert_eq!(normalize_app_id("bad/path"), None);
        assert_eq!(normalize_app_id("bad\nline"), None);

        let too_many = TunnelApps {
            mode: TunnelAppsMode::Except,
            apps: (0..MOST_TUNNEL_APPS + 50)
                .map(|index| format!("org.example.app{index}"))
                .collect(),
        };

        assert_eq!(too_many.chosen_apps().len(), MOST_TUNNEL_APPS);
    }
}
