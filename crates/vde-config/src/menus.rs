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
    ColorPicker,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TileSize {
    Small,
    #[default]
    Medium,
    Large,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct QuickMenu {
    #[serde(deserialize_with = "known::each_once")]
    pub parts: Vec<QuickPart>,
    #[serde(deserialize_with = "known::each_once")]
    pub tiles: Vec<QuickTile>,
    #[serde(deserialize_with = "known::each_once")]
    pub small: Vec<QuickTile>,
    #[serde(deserialize_with = "known::each_once")]
    pub large: Vec<QuickTile>,
}

impl QuickPart {
    pub const ALL: [Self; 4] = [Self::Player, Self::Tiles, Self::Volume, Self::Brightness];
}

impl QuickTile {
    pub const ALL: [Self; 11] = [
        Self::Network,
        Self::Bluetooth,
        Self::Tunnels,
        Self::NightLight,
        Self::Quiet,
        Self::StaysLit,
        Self::Airplane,
        Self::Dark,
        Self::Screenshot,
        Self::Recording,
        Self::ColorPicker,
    ];
    const USUALLY: [Self; 6] = [
        Self::Network,
        Self::Bluetooth,
        Self::Tunnels,
        Self::NightLight,
        Self::Quiet,
        Self::StaysLit,
    ];
}

impl QuickMenu {
    pub fn size_of(&self, tile: QuickTile) -> TileSize {
        if self.large.contains(&tile) {
            TileSize::Large
        } else if self.small.contains(&tile) {
            TileSize::Small
        } else {
            TileSize::Medium
        }
    }

    pub fn size(&mut self, tile: QuickTile, size: TileSize) {
        self.small.retain(|one| *one != tile);
        self.large.retain(|one| *one != tile);

        match size {
            TileSize::Small => self.small.push(tile),
            TileSize::Medium => {}
            TileSize::Large => self.large.push(tile),
        }
    }
}

impl Default for QuickMenu {
    fn default() -> Self {
        Self {
            parts: QuickPart::ALL.to_vec(),
            tiles: QuickTile::USUALLY.to_vec(),
            small: Vec::new(),
            large: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{QuickMenu, QuickTile, TileSize};

    #[test]
    fn a_tile_has_one_size_and_gives_the_former_one_up() {
        let mut menu = QuickMenu::default();

        assert_eq!(menu.size_of(QuickTile::Network), TileSize::Medium);

        menu.size(QuickTile::Network, TileSize::Small);
        menu.size(QuickTile::Network, TileSize::Large);

        assert_eq!(menu.size_of(QuickTile::Network), TileSize::Large);
        assert!(menu.small.is_empty());

        menu.size(QuickTile::Network, TileSize::Medium);

        assert_eq!(menu, QuickMenu::default());
    }
}
