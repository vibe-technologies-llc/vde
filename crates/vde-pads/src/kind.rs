use evdev::KeyCode;
use vde_config::GamepadButton;

pub const VENDOR_MICROSOFT: u16 = 0x045e;
pub const VENDOR_SONY: u16 = 0x054c;
pub const VENDOR_NINTENDO: u16 = 0x057e;
pub const VENDOR_8BITDO: u16 = 0x2dc8;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Kind {
    Xbox,
    PlayStation,
    Nintendo,
    Other,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum FaceGlyph {
    A,
    B,
    X,
    Y,
    Cross,
    Circle,
    Square,
    Triangle,
    South,
    East,
    North,
    West,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaceLabels {
    pub south: FaceGlyph,
    pub east: FaceGlyph,
    pub north: FaceGlyph,
    pub west: FaceGlyph,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriverConvention {
    Positional,
    XboxLabel,
}

impl Kind {
    pub const fn face_labels(self) -> FaceLabels {
        match self {
            Self::Xbox => FaceLabels {
                south: FaceGlyph::A,
                east: FaceGlyph::B,
                north: FaceGlyph::Y,
                west: FaceGlyph::X,
            },
            Self::PlayStation => FaceLabels {
                south: FaceGlyph::Cross,
                east: FaceGlyph::Circle,
                north: FaceGlyph::Triangle,
                west: FaceGlyph::Square,
            },
            Self::Nintendo => FaceLabels {
                south: FaceGlyph::B,
                east: FaceGlyph::A,
                north: FaceGlyph::X,
                west: FaceGlyph::Y,
            },
            Self::Other => FaceLabels {
                south: FaceGlyph::South,
                east: FaceGlyph::East,
                north: FaceGlyph::North,
                west: FaceGlyph::West,
            },
        }
    }
}

pub fn classify_kind(vendor: u16, product: u16, driver: Option<&str>) -> Kind {
    match (vendor, product) {
        (
            VENDOR_MICROSOFT,
            0x0202 | 0x0285 | 0x0287 | 0x0288 | 0x0289 | 0x028e | 0x028f | 0x0291 | 0x02a1 | 0x02d1
            | 0x02dd | 0x02e0 | 0x02e3 | 0x02ea | 0x02fd | 0x0719 | 0x0b00 | 0x0b05 | 0x0b12
            | 0x0b13 | 0x0b20 | 0x0b22,
        ) => Kind::Xbox,

        (VENDOR_SONY, 0x0268 | 0x05c4 | 0x09cc | 0x0ba0 | 0x0ce6 | 0x0df2) => Kind::PlayStation,

        (VENDOR_NINTENDO, 0x2006 | 0x2007 | 0x2009 | 0x200e | 0x2017 | 0x2019 | 0x201e) => {
            Kind::Nintendo
        }

        (
            VENDOR_8BITDO,
            0x2000 | 0x200a | 0x200f | 0x201b | 0x201e | 0x2027 | 0x3106 | 0x3109 | 0x310a | 0x310b,
        ) => Kind::Xbox,

        (
            VENDOR_8BITDO,
            0x6001 | 0x6002 | 0x6003 | 0x6006 | 0x6101 | 0x6102 | 0x6103 | 0x6106 | 0x9015 | 0x9018,
        ) => Kind::Nintendo,

        _ => match driver {
            Some("playstation" | "sony") => Kind::PlayStation,
            Some("nintendo") => Kind::Nintendo,

            Some("xpad" | "xpadneo" | "xone" | "xone-wired" | "xone-dongle" | "microsoft") => {
                Kind::Xbox
            }

            _ => Kind::Other,
        },
    }
}

pub fn driver_convention(vendor: u16, driver: Option<&str>) -> DriverConvention {
    match driver {
        Some("playstation" | "sony" | "nintendo") => DriverConvention::Positional,

        Some("xpad" | "xpadneo" | "xone" | "xone-wired" | "xone-dongle" | "microsoft") => {
            DriverConvention::XboxLabel
        }

        Some("hid-generic") if vendor == VENDOR_MICROSOFT => DriverConvention::XboxLabel,
        _ if vendor == VENDOR_MICROSOFT => DriverConvention::XboxLabel,
        _ => DriverConvention::Positional,
    }
}

pub const fn button_from_keycode(
    code: KeyCode,
    convention: DriverConvention,
) -> Option<GamepadButton> {
    match code {
        KeyCode::BTN_SOUTH => Some(GamepadButton::South),
        KeyCode::BTN_EAST => Some(GamepadButton::East),
        KeyCode::BTN_NORTH => Some(match convention {
            DriverConvention::Positional => GamepadButton::North,
            DriverConvention::XboxLabel => GamepadButton::West,
        }),
        KeyCode::BTN_WEST => Some(match convention {
            DriverConvention::Positional => GamepadButton::West,
            DriverConvention::XboxLabel => GamepadButton::North,
        }),
        KeyCode::BTN_TL => Some(GamepadButton::LeftBumper),
        KeyCode::BTN_TR => Some(GamepadButton::RightBumper),
        KeyCode::BTN_TL2 => Some(GamepadButton::LeftTrigger),
        KeyCode::BTN_TR2 => Some(GamepadButton::RightTrigger),
        KeyCode::BTN_SELECT => Some(GamepadButton::Back),
        KeyCode::BTN_START => Some(GamepadButton::Start),
        KeyCode::BTN_MODE => Some(GamepadButton::Guide),
        KeyCode::BTN_THUMBL => Some(GamepadButton::LeftStick),
        KeyCode::BTN_THUMBR => Some(GamepadButton::RightStick),
        KeyCode::BTN_DPAD_UP => Some(GamepadButton::DpadUp),
        KeyCode::BTN_DPAD_DOWN => Some(GamepadButton::DpadDown),
        KeyCode::BTN_DPAD_LEFT => Some(GamepadButton::DpadLeft),
        KeyCode::BTN_DPAD_RIGHT => Some(GamepadButton::DpadRight),
        KeyCode::KEY_RECORD => Some(GamepadButton::Share),
        KeyCode::BTN_TOUCH => Some(GamepadButton::Touchpad),
        KeyCode::BTN_TRIGGER_HAPPY5 => Some(GamepadButton::Paddle1),
        KeyCode::BTN_TRIGGER_HAPPY6 => Some(GamepadButton::Paddle2),
        KeyCode::BTN_TRIGGER_HAPPY7 => Some(GamepadButton::Paddle3),
        KeyCode::BTN_TRIGGER_HAPPY8 => Some(GamepadButton::Paddle4),
        _ => None,
    }
}

pub const fn keycode_for_button(
    button: GamepadButton,
    convention: DriverConvention,
) -> Option<KeyCode> {
    match button {
        GamepadButton::South => Some(KeyCode::BTN_SOUTH),
        GamepadButton::East => Some(KeyCode::BTN_EAST),
        GamepadButton::North => Some(match convention {
            DriverConvention::Positional => KeyCode::BTN_NORTH,
            DriverConvention::XboxLabel => KeyCode::BTN_WEST,
        }),
        GamepadButton::West => Some(match convention {
            DriverConvention::Positional => KeyCode::BTN_WEST,
            DriverConvention::XboxLabel => KeyCode::BTN_NORTH,
        }),
        GamepadButton::LeftBumper => Some(KeyCode::BTN_TL),
        GamepadButton::RightBumper => Some(KeyCode::BTN_TR),
        GamepadButton::LeftTrigger => Some(KeyCode::BTN_TL2),
        GamepadButton::RightTrigger => Some(KeyCode::BTN_TR2),
        GamepadButton::Back => Some(KeyCode::BTN_SELECT),
        GamepadButton::Start => Some(KeyCode::BTN_START),
        GamepadButton::Guide => Some(KeyCode::BTN_MODE),
        GamepadButton::LeftStick => Some(KeyCode::BTN_THUMBL),
        GamepadButton::RightStick => Some(KeyCode::BTN_THUMBR),
        GamepadButton::DpadUp => Some(KeyCode::BTN_DPAD_UP),
        GamepadButton::DpadDown => Some(KeyCode::BTN_DPAD_DOWN),
        GamepadButton::DpadLeft => Some(KeyCode::BTN_DPAD_LEFT),
        GamepadButton::DpadRight => Some(KeyCode::BTN_DPAD_RIGHT),
        GamepadButton::Share => Some(KeyCode::KEY_RECORD),
        GamepadButton::Touchpad => Some(KeyCode::BTN_TOUCH),
        GamepadButton::Paddle1 => Some(KeyCode::BTN_TRIGGER_HAPPY5),
        GamepadButton::Paddle2 => Some(KeyCode::BTN_TRIGGER_HAPPY6),
        GamepadButton::Paddle3 => Some(KeyCode::BTN_TRIGGER_HAPPY7),
        GamepadButton::Paddle4 => Some(KeyCode::BTN_TRIGGER_HAPPY8),
    }
}

#[cfg(test)]
mod tests {
    use evdev::KeyCode;
    use vde_config::GamepadButton;

    use super::{
        DriverConvention, FaceGlyph, FaceLabels, Kind, VENDOR_8BITDO, VENDOR_MICROSOFT,
        VENDOR_NINTENDO, VENDOR_SONY, button_from_keycode, classify_kind, driver_convention,
        keycode_for_button,
    };

    #[test]
    fn known_gamepads_are_classified_with_real_kernel_vendor_and_product_numbers() {
        assert_eq!(
            classify_kind(VENDOR_MICROSOFT, 0x02ea, Some("xpad")),
            Kind::Xbox
        );
        assert_eq!(
            classify_kind(VENDOR_MICROSOFT, 0x02fd, Some("microsoft")),
            Kind::Xbox
        );
        assert_eq!(
            classify_kind(VENDOR_MICROSOFT, 0x0b12, Some("xpad")),
            Kind::Xbox
        );
        assert_eq!(
            classify_kind(VENDOR_MICROSOFT, 0x0b13, Some("hid-generic")),
            Kind::Xbox
        );

        assert_eq!(
            classify_kind(VENDOR_SONY, 0x05c4, Some("playstation")),
            Kind::PlayStation
        );
        assert_eq!(
            classify_kind(VENDOR_SONY, 0x09cc, Some("playstation")),
            Kind::PlayStation
        );
        assert_eq!(
            classify_kind(VENDOR_SONY, 0x0ce6, Some("playstation")),
            Kind::PlayStation
        );
        assert_eq!(
            classify_kind(VENDOR_SONY, 0x0df2, Some("playstation")),
            Kind::PlayStation
        );

        assert_eq!(
            classify_kind(VENDOR_NINTENDO, 0x2009, Some("nintendo")),
            Kind::Nintendo
        );
        assert_eq!(
            classify_kind(VENDOR_NINTENDO, 0x2006, Some("nintendo")),
            Kind::Nintendo
        );

        assert_eq!(
            classify_kind(VENDOR_8BITDO, 0x2000, Some("xpad")),
            Kind::Xbox
        );
        assert_eq!(
            classify_kind(VENDOR_8BITDO, 0x310a, Some("xpad")),
            Kind::Xbox
        );
        assert_eq!(
            classify_kind(VENDOR_8BITDO, 0x6001, Some("xpad")),
            Kind::Nintendo
        );
        assert_eq!(
            classify_kind(VENDOR_8BITDO, 0x6103, Some("hid-generic")),
            Kind::Nintendo
        );

        assert_eq!(
            classify_kind(0x1234, 0x5678, Some("hid-generic")),
            Kind::Other
        );
    }

    #[test]
    fn face_labels_and_north_west_driver_quirk_match_each_kernel_driver() {
        assert_eq!(
            Kind::Xbox.face_labels(),
            FaceLabels {
                south: FaceGlyph::A,
                east: FaceGlyph::B,
                north: FaceGlyph::Y,
                west: FaceGlyph::X,
            }
        );
        assert_eq!(
            Kind::PlayStation.face_labels(),
            FaceLabels {
                south: FaceGlyph::Cross,
                east: FaceGlyph::Circle,
                north: FaceGlyph::Triangle,
                west: FaceGlyph::Square,
            }
        );
        assert_eq!(
            Kind::Nintendo.face_labels(),
            FaceLabels {
                south: FaceGlyph::B,
                east: FaceGlyph::A,
                north: FaceGlyph::X,
                west: FaceGlyph::Y,
            }
        );

        let xpad = driver_convention(VENDOR_MICROSOFT, Some("xpad"));
        let ps = driver_convention(VENDOR_SONY, Some("playstation"));
        let nintendo = driver_convention(VENDOR_NINTENDO, Some("nintendo"));
        let bitdo_xpad = driver_convention(VENDOR_8BITDO, Some("xpad"));

        assert_eq!(xpad, DriverConvention::XboxLabel);
        assert_eq!(bitdo_xpad, DriverConvention::XboxLabel);
        assert_eq!(ps, DriverConvention::Positional);
        assert_eq!(nintendo, DriverConvention::Positional);

        assert_eq!(
            button_from_keycode(KeyCode::BTN_NORTH, xpad),
            Some(GamepadButton::West)
        );
        assert_eq!(
            button_from_keycode(KeyCode::BTN_WEST, xpad),
            Some(GamepadButton::North)
        );
        assert_eq!(
            button_from_keycode(KeyCode::BTN_NORTH, ps),
            Some(GamepadButton::North)
        );
        assert_eq!(
            button_from_keycode(KeyCode::BTN_WEST, ps),
            Some(GamepadButton::West)
        );
        assert_eq!(
            button_from_keycode(KeyCode::BTN_NORTH, nintendo),
            Some(GamepadButton::North)
        );
        assert_eq!(
            button_from_keycode(KeyCode::BTN_WEST, nintendo),
            Some(GamepadButton::West)
        );

        for convention in [DriverConvention::Positional, DriverConvention::XboxLabel] {
            for button in GamepadButton::ALL {
                let code = keycode_for_button(button, convention).unwrap();

                assert_eq!(button_from_keycode(code, convention), Some(button));
            }
        }
    }
}
