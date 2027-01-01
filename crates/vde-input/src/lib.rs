mod device;
mod error;
mod held;
mod keys;
mod motion;
mod pad;
mod shortcut;
mod steady;
mod stylus;
mod tablet;
mod touchpad;
mod touchscreen;

use std::{fs, path::PathBuf};

use evdev::{AbsoluteAxisCode, KeyCode, PropType, RelativeAxisCode};

pub use crate::{
    device::{Device, Drives, Gesture, Input, Lights, Manners, PlaceInAWindow, ScreenWindow},
    error::{Error, Result},
    keys::{Change, KEY_LENT_TO_A_LETTER, Keys, Modifiers, layout_of_one_letter, letter_of},
    motion::{Manner, Pace},
    pad::Pad,
    shortcut::{Chords, Command, Knob, Numbered, Shortcuts},
    steady::{Steady, Struck, Stuck, Ways, is_held_with_others},
    stylus::{Abilities, Buttons, Pen, Tool, ToolKind},
    tablet::{About, PadShape, Tablet, TabletDevice, TabletId},
    touchpad::{Clicks, TouchManner},
    touchscreen::Touch,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Keyboard,
    Mouse,
    Touchpad,
    Touchscreen,
    PenDisplay,
    PenTablet,
    TabletPad,
    Pointer,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub path: PathBuf,
    pub name: String,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Traits {
    types_letters: bool,
    moves_by_steps: bool,
    knows_positions: bool,
    points_at_places: bool,
    is_a_screen: bool,
    clicks: bool,
    holds_a_pen: bool,
    has_pad_controls: bool,
}

impl Traits {
    fn of(device: &evdev::Device) -> Self {
        let has_key = |key| {
            device
                .supported_keys()
                .is_some_and(|keys| keys.contains(key))
        };

        let holds_a_pen = has_key(KeyCode::BTN_TOOL_PEN)
            || has_key(KeyCode::BTN_STYLUS) && has_key(KeyCode::BTN_TOUCH);
        let has_pad_controls = has_key(KeyCode::BTN_STYLUS)
            && !holds_a_pen
            && !has_key(KeyCode::BTN_TOUCH)
            && (device.supported_keys().is_some_and(|keys| {
                keys.iter()
                    .any(|KeyCode(code)| (0x100..0x140).contains(&code))
            }) || device
                .supported_absolute_axes()
                .is_some_and(|axes| axes.contains(AbsoluteAxisCode::ABS_WHEEL)));

        Self {
            holds_a_pen,
            has_pad_controls,
            types_letters: has_key(KeyCode::KEY_A) && has_key(KeyCode::KEY_ENTER),
            moves_by_steps: device
                .supported_relative_axes()
                .is_some_and(|axes| axes.contains(RelativeAxisCode::REL_X)),
            knows_positions: device
                .supported_absolute_axes()
                .is_some_and(|axes| axes.contains(AbsoluteAxisCode::ABS_MT_POSITION_X)),
            points_at_places: device
                .supported_absolute_axes()
                .is_some_and(|axes| axes.contains(AbsoluteAxisCode::ABS_X)),
            is_a_screen: device.properties().contains(PropType::DIRECT),
            clicks: has_key(KeyCode::BTN_LEFT),
        }
    }

    const fn kind(self) -> Kind {
        if self.holds_a_pen && self.points_at_places && !self.knows_positions {
            if self.is_a_screen {
                Kind::PenDisplay
            } else {
                Kind::PenTablet
            }
        } else if self.has_pad_controls
            && !self.knows_positions
            && !self.types_letters
            && !self.moves_by_steps
        {
            Kind::TabletPad
        } else if self.knows_positions && self.is_a_screen {
            Kind::Touchscreen
        } else if self.knows_positions && self.clicks {
            Kind::Touchpad
        } else if self.moves_by_steps && self.clicks {
            Kind::Mouse
        } else if self.points_at_places && self.clicks {
            Kind::Pointer
        } else if self.types_letters {
            Kind::Keyboard
        } else {
            Kind::Other
        }
    }
}

pub fn openable() -> Vec<Found> {
    evdev::enumerate()
        .map(|(path, device)| Found {
            path,
            name: device.name().unwrap_or_default().to_owned(),
            kind: Traits::of(&device).kind(),
        })
        .collect()
}

pub fn nodes() -> Result<Vec<PathBuf>> {
    const FOLDER: &str = "/dev/input";
    const NODE: &str = "event";

    let listing = |source| Error::Listing {
        path: PathBuf::from(FOLDER),
        source,
    };
    let mut found = Vec::new();

    for entry in fs::read_dir(FOLDER).map_err(listing)? {
        let entry = entry.map_err(listing)?;

        if entry.file_name().to_string_lossy().starts_with(NODE) {
            found.push(entry.path());
        }
    }

    found.sort();
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::{Kind, Traits};

    #[test]
    fn a_device_is_told_by_what_it_can_do() {
        let touchpad = Traits {
            knows_positions: true,
            clicks: true,
            ..Traits::default()
        };
        let touchscreen = Traits {
            is_a_screen: true,
            ..touchpad
        };
        let mouse = Traits {
            moves_by_steps: true,
            clicks: true,
            ..Traits::default()
        };
        let pointer = Traits {
            points_at_places: true,
            clicks: true,
            ..Traits::default()
        };
        let keyboard = Traits {
            types_letters: true,
            ..Traits::default()
        };

        assert_eq!(touchpad.kind(), Kind::Touchpad);
        assert_eq!(touchscreen.kind(), Kind::Touchscreen);
        assert_eq!(mouse.kind(), Kind::Mouse);
        assert_eq!(pointer.kind(), Kind::Pointer);
        assert_eq!(keyboard.kind(), Kind::Keyboard);
        assert_eq!(Traits::default().kind(), Kind::Other);
    }

    #[test]
    fn a_tablet_is_no_mouse_touchpad_or_touchscreen_even_where_it_clicks() {
        let tablet = Traits {
            holds_a_pen: true,
            points_at_places: true,
            clicks: true,
            ..Traits::default()
        };
        let display = Traits {
            is_a_screen: true,
            ..tablet
        };
        let pad = Traits {
            has_pad_controls: true,
            points_at_places: true,
            ..Traits::default()
        };
        let touch_of_a_tablet = Traits {
            knows_positions: true,
            points_at_places: true,
            clicks: true,
            ..Traits::default()
        };

        assert_eq!(tablet.kind(), Kind::PenTablet);
        assert_eq!(display.kind(), Kind::PenDisplay);
        assert_eq!(pad.kind(), Kind::TabletPad);
        assert_eq!(touch_of_a_tablet.kind(), Kind::Touchpad);

        let claims_every_key = Traits {
            has_pad_controls: true,
            types_letters: true,
            ..Traits::default()
        };
        let mouse_with_every_button = Traits {
            has_pad_controls: true,
            moves_by_steps: true,
            clicks: true,
            ..Traits::default()
        };

        assert_eq!(claims_every_key.kind(), Kind::Keyboard);
        assert_eq!(mouse_with_every_button.kind(), Kind::Mouse);
    }
}
