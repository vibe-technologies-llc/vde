use std::os::fd::OwnedFd;

use crate::geometry::Size;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceNumber {
    pub major: u32,
    pub minor: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlaneLayout {
    pub offset: u32,
    pub stride: u32,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct Layout {
    pub format: u32,
    pub modifier: u64,
    pub planes: u32,
}

#[derive(Debug)]
pub struct DmaBuf {
    pub memory: OwnedFd,
    pub memory_of_colour: Option<OwnedFd>,
    pub size: Size,
    pub format: u32,
    pub modifier: u64,
    pub planes: Vec<PlaneLayout>,
}

impl DeviceNumber {
    pub const fn of(number: u64) -> Self {
        Self {
            major: ((number >> 8) & 0xfff | (number >> 32) & 0xffff_f000) as u32,
            minor: (number & 0xff | (number >> 12) & 0xffff_ff00) as u32,
        }
    }
}

impl DmaBuf {
    pub const ARGB8888: u32 = u32::from_le_bytes(*b"AR24");
    pub const XRGB8888: u32 = u32::from_le_bytes(*b"XR24");
    pub const XBGR8888: u32 = u32::from_le_bytes(*b"XB24");
    pub const ARGB2101010: u32 = u32::from_le_bytes(*b"AR30");
    pub const XRGB2101010: u32 = u32::from_le_bytes(*b"XR30");
    pub const XBGR2101010: u32 = u32::from_le_bytes(*b"XB30");
    pub const XRGB16161616F: u32 = u32::from_le_bytes(*b"XR4H");
    pub const ABGR16161616F: u32 = u32::from_le_bytes(*b"AB4H");
    pub const XBGR16161616F: u32 = u32::from_le_bytes(*b"XB4H");
    pub const NV12: u32 = u32::from_le_bytes(*b"NV12");
    pub const P010: u32 = u32::from_le_bytes(*b"P010");
    pub const LINEAR: u64 = 0;

    pub const fn opaque(format: u32) -> u32 {
        let [first, second, third, fourth] = format.to_le_bytes();

        u32::from_le_bytes([
            if first == b'A' { b'X' } else { first },
            second,
            third,
            fourth,
        ])
    }

    pub const fn has_alpha(&self) -> bool {
        self.format.to_le_bytes()[0] == b'A'
    }

    pub const fn is_in_floats(&self) -> bool {
        matches!(self.format.to_le_bytes(), [.., b'4', b'H'])
    }

    pub const fn is_yuv(format: u32) -> bool {
        matches!(format, Self::NV12 | Self::P010)
    }

    pub const fn is_in_yuv(&self) -> bool {
        Self::is_yuv(self.format)
    }
}

#[cfg(test)]
mod tests {
    use super::{DeviceNumber, DmaBuf};

    #[test]
    fn a_device_is_known_by_the_two_halves_of_its_number() {
        for (number, major, minor) in [
            (0xe201, 226, 1),
            (0xe280, 226, 128),
            (0x0000_1000_1234_5678, 0x1456, 0x12378),
        ] {
            assert_eq!(DeviceNumber::of(number), DeviceNumber { major, minor });
        }
    }

    #[test]
    fn a_format_one_can_see_through_has_an_opaque_twin() {
        for (format, twin) in [
            (DmaBuf::ARGB8888, DmaBuf::XRGB8888),
            (DmaBuf::XRGB8888, DmaBuf::XRGB8888),
            (u32::from_le_bytes(*b"AB30"), DmaBuf::XBGR2101010),
            (DmaBuf::NV12, DmaBuf::NV12),
            (DmaBuf::P010, DmaBuf::P010),
        ] {
            assert_eq!(DmaBuf::opaque(format), twin);
        }
    }
}
