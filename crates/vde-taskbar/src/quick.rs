use vde_config::{QuickPart, QuickTile};
use vde_toolkit::widgets::Icon;
use vde_words::common;

use crate::words;

pub fn name_of_a_part(part: QuickPart) -> &'static str {
    match part {
        QuickPart::Player => words::quick_player(),
        QuickPart::Tiles => words::quick_tiles(),
        QuickPart::Volume => words::quick_volume(),
        QuickPart::Brightness => common::brightness(),
    }
}

pub const fn icon_of_a_part(part: QuickPart) -> Icon {
    match part {
        QuickPart::Player => Icon::Music,
        QuickPart::Tiles => Icon::Grid,
        QuickPart::Volume => Icon::Loud,
        QuickPart::Brightness => Icon::Sun,
    }
}

pub fn name_of_a_tile(tile: QuickTile) -> &'static str {
    match tile {
        QuickTile::Network => "Wi-Fi",
        QuickTile::Bluetooth => common::bluetooth(),
        QuickTile::Tunnels => "VPN",
        QuickTile::Phone => words::quick_phone(),
        QuickTile::Airplane => words::quick_airplane(),
        QuickTile::NightLight => words::quick_night_light(),
        QuickTile::Quiet => common::do_not_disturb(),
        QuickTile::StaysLit => words::part_stays_lit(),
        QuickTile::Dark => words::quick_dark(),
        QuickTile::Screenshot => words::quick_screenshot(),
        QuickTile::Recording => words::quick_recording(),
        QuickTile::ColorPicker => words::quick_color_picker(),
    }
}

pub const fn icon_of_a_tile(tile: QuickTile) -> Icon {
    match tile {
        QuickTile::Network => Icon::Strong,
        QuickTile::Bluetooth => Icon::Bluetooth,
        QuickTile::Tunnels => Icon::Unshielded,
        QuickTile::Phone => Icon::Phone,
        QuickTile::Airplane => Icon::Airplane,
        QuickTile::NightLight => Icon::Moon,
        QuickTile::Quiet => Icon::Hushed,
        QuickTile::StaysLit => Icon::Sun,
        QuickTile::Dark => Icon::Look,
        QuickTile::Screenshot => Icon::Camera,
        QuickTile::Recording => Icon::Film,
        QuickTile::ColorPicker => Icon::Palette,
    }
}

pub fn place_of_a_tile(tile: QuickTile) -> String {
    format!("{}\t{}", words::quick_tiles(), name_of_a_tile(tile))
}
