use std::{
    ops::Range,
    path::PathBuf,
    sync::atomic::{AtomicU32, Ordering},
};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct TabletId(pub u32);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct About {
    pub id: TabletId,
    pub name: String,
    pub bus: u16,
    pub vendor: u16,
    pub product: u16,
    pub group: String,
    pub path: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tablet {
    pub about: About,
    pub is_a_screen: bool,
    pub millimetres: Option<(f64, f64)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PadShape {
    pub about: About,
    pub buttons: u32,
    pub rings: u32,
    pub strips: u32,
    pub dials: u32,
    pub sides: Vec<PadSide>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PadSide {
    pub modes: u32,
    pub mode: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TabletDevice {
    Tablet(Tablet),
    Pad(PadShape),
}

impl TabletId {
    pub fn next() -> Self {
        static LAST: AtomicU32 = AtomicU32::new(0);

        Self(LAST.fetch_add(1, Ordering::Relaxed) + 1)
    }
}

impl About {
    pub fn is_built_in(&self) -> bool {
        const RS232: u16 = 0x13;
        const I2C: u16 = 0x18;
        const SPI: u16 = 0x1c;
        const RMI: u16 = 0x1d;

        matches!(self.bus, RS232 | I2C | SPI | RMI)
    }
}

impl PadShape {
    pub fn on_the_side(&self, side: usize, count: u32) -> Range<u32> {
        on_a_side(side, self.sides.len(), count)
    }

    pub fn side_of_the_button(&self, number: u32) -> usize {
        side_of(number, self.buttons, self.sides.len())
    }
}

impl TabletDevice {
    pub const fn about(&self) -> &About {
        match self {
            Self::Tablet(tablet) => &tablet.about,
            Self::Pad(pad) => &pad.about,
        }
    }
}

fn on_a_side(side: usize, sides: usize, count: u32) -> Range<u32> {
    let sides = sides.max(1);
    let before = |side: usize| (count as usize * side).div_ceil(sides) as u32;

    before(side)..before(side + 1)
}

pub(crate) fn side_of(number: u32, count: u32, sides: usize) -> usize {
    (0..sides)
        .find(|side| on_a_side(*side, sides, count).contains(&number))
        .unwrap_or(0)
}

pub(crate) fn group_of(physical_path: &str) -> &str {
    physical_path
        .rsplit_once('/')
        .filter(|(_, last)| last.starts_with("input"))
        .map_or(physical_path, |(before, _)| before)
}

#[cfg(test)]
mod tests {
    use super::{group_of, on_a_side, side_of};

    #[test]
    fn a_pad_with_two_sides_has_half_of_its_buttons_and_one_ring_on_each() {
        assert_eq!([0, 1].map(|side| on_a_side(side, 2, 16)), [0..8, 8..16]);
        assert_eq!([0, 1].map(|side| on_a_side(side, 2, 2)), [0..1, 1..2]);
        assert_eq!([0, 1].map(|side| on_a_side(side, 2, 1)), [0..1, 1..1]);
        assert_eq!(on_a_side(0, 1, 9), 0..9);
        assert_eq!(
            [0, 7, 8, 15].map(|number| side_of(number, 16, 2)),
            [0, 0, 1, 1]
        );
    }

    #[test]
    fn the_pen_and_the_pad_of_one_tablet_are_found_by_where_they_are_plugged_in() {
        assert_eq!(group_of("usb-0000:00:14.0-1/input0"), "usb-0000:00:14.0-1");
        assert_eq!(group_of("usb-0000:00:14.0-1/input1"), "usb-0000:00:14.0-1");
        assert_eq!(group_of("i2c-WCOM0042:00"), "i2c-WCOM0042:00");
        assert_eq!(group_of(""), "");
    }
}
