use serde::{Deserialize, Serialize};

use crate::known;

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
