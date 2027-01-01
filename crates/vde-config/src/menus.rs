use serde::{Deserialize, Serialize};

use crate::known;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum StartLists {
    #[default]
    PinnedFirst,
    AllFirst,
    OnlyPinned,
    OnlyAll,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum StartPlace {
    Home,
    Desktop,
    Documents,
    Downloads,
    Pictures,
    Music,
    Videos,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum StartButton {
    Power,
    Settings,
    Lock,
    LogOut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum QuickPart {
    Player,
    Tiles,
    Volume,
    Brightness,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum QuickTile {
    Network,
    Bluetooth,
    Tunnels,
    Airplane,
    NightLight,
    Quiet,
    StaysLit,
    Dark,
    Screenshot,
    Recording,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct QuickMenu {
    #[serde(deserialize_with = "known::each_once")]
    pub parts: Vec<QuickPart>,
    #[serde(deserialize_with = "known::each_once")]
    pub tiles: Vec<QuickTile>,
}

impl StartLists {
    pub const fn has_pinned(self) -> bool {
        !matches!(self, Self::OnlyAll)
    }

    pub const fn has_all(self) -> bool {
        !matches!(self, Self::OnlyPinned)
    }
}

impl StartPlace {
    pub const ALL: [Self; 8] = [
        Self::Home,
        Self::Desktop,
        Self::Documents,
        Self::Downloads,
        Self::Pictures,
        Self::Music,
        Self::Videos,
        Self::Settings,
    ];
    pub const USUALLY: [Self; 4] = [Self::Home, Self::Documents, Self::Downloads, Self::Settings];
}

impl StartButton {
    pub const ALL: [Self; 4] = [Self::Power, Self::Settings, Self::Lock, Self::LogOut];
    pub const USUALLY: [Self; 3] = [Self::Power, Self::Lock, Self::LogOut];
}

impl QuickPart {
    pub const ALL: [Self; 4] = [Self::Player, Self::Tiles, Self::Volume, Self::Brightness];
}

impl QuickTile {
    pub const ALL: [Self; 10] = [
        Self::Network,
        Self::Bluetooth,
        Self::Tunnels,
        Self::Airplane,
        Self::NightLight,
        Self::Quiet,
        Self::StaysLit,
        Self::Dark,
        Self::Screenshot,
        Self::Recording,
    ];
    const USUALLY: [Self; 7] = [
        Self::Network,
        Self::Bluetooth,
        Self::Tunnels,
        Self::Airplane,
        Self::NightLight,
        Self::Quiet,
        Self::StaysLit,
    ];
}

impl Default for QuickMenu {
    fn default() -> Self {
        Self {
            parts: QuickPart::ALL.to_vec(),
            tiles: QuickTile::USUALLY.to_vec(),
        }
    }
}
