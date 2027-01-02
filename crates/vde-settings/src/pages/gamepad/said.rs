use vde_config::{Gamepad, GamepadButton};
use vde_pads::{Access, Battery, BatteryStatus, Bus, FaceGlyph, GamepadInfo, Kind, PadState};
use vde_toolkit::widgets::Icon;

use crate::words;

pub fn bus_icon(bus: Bus) -> Icon {
    match bus {
        Bus::Bluetooth => Icon::Bluetooth,
        Bus::Usb => Icon::Usb,
        Bus::Virtual | Bus::Other(_) => Icon::Games,
    }
}

pub fn bus_name(bus: Bus) -> &'static str {
    match bus {
        Bus::Usb => words::gamepad_bus_usb(),
        Bus::Bluetooth => words::gamepad_bus_bluetooth(),
        Bus::Virtual => words::gamepad_bus_virtual(),
        Bus::Other(_) => words::gamepad_bus_other(),
    }
}

pub fn layout_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Xbox => words::gamepad_layout_xbox(),
        Kind::PlayStation => words::gamepad_layout_playstation(),
        Kind::Nintendo => words::gamepad_layout_nintendo(),
        Kind::Other => words::gamepad_layout_other(),
    }
}

pub fn battery_icon(battery: Battery) -> Icon {
    if battery.is_charging() {
        Icon::Charging
    } else if battery.percent <= 10 {
        Icon::Empty
    } else if battery.percent <= 35 {
        Icon::Low
    } else if battery.percent <= 75 {
        Icon::Half
    } else {
        Icon::Full
    }
}

pub fn battery_short(battery: Battery) -> String {
    match battery.status {
        BatteryStatus::Charging => words::gamepad_battery_charging(battery.percent.to_string()),
        _ => words::gamepad_battery(battery.percent.to_string()),
    }
}

pub fn pad_subtitle(pad: &GamepadInfo, battery: Option<Battery>) -> String {
    let mut parts = vec![pad.name.clone(), bus_name(pad.bus).to_owned()];

    if let Some(battery) = battery {
        parts.push(battery_short(battery));
    }

    parts.join(" · ")
}

pub fn row_detail(pad: &GamepadInfo) -> String {
    match pad.battery {
        Some(battery) if battery.is_charging() => {
            format!("{} · {}", bus_name(pad.bus), words::gamepad_charging())
        }

        _ => layout_name(pad.kind).to_owned(),
    }
}

pub fn access_error(access: Access) -> (&'static str, &'static str) {
    match access {
        Access::PermissionDenied => (
            words::gamepad_access_denied_title(),
            words::gamepad_access_denied_about(),
        ),
        Access::NotFound => (
            words::gamepad_access_missing_title(),
            words::gamepad_access_missing_about(),
        ),
        Access::Other | Access::ReadOnly | Access::ReadWrite => (
            words::gamepad_access_other_title(),
            words::gamepad_access_other_about(),
        ),
    }
}

pub fn face_glyph_short(glyph: FaceGlyph) -> &'static str {
    match glyph {
        FaceGlyph::A => "A",
        FaceGlyph::B => "B",
        FaceGlyph::X => "X",
        FaceGlyph::Y => "Y",
        FaceGlyph::Cross => "×",
        FaceGlyph::Circle => "○",
        FaceGlyph::Square => "□",
        FaceGlyph::Triangle => "△",
        FaceGlyph::South => "S",
        FaceGlyph::East => "E",
        FaceGlyph::North => "N",
        FaceGlyph::West => "W",
    }
}

pub fn face_glyph_name(glyph: FaceGlyph) -> &'static str {
    match glyph {
        FaceGlyph::A => words::gamepad_btn_a(),
        FaceGlyph::B => words::gamepad_btn_b(),
        FaceGlyph::X => words::gamepad_btn_x(),
        FaceGlyph::Y => words::gamepad_btn_y(),
        FaceGlyph::Cross => words::gamepad_btn_cross(),
        FaceGlyph::Circle => words::gamepad_btn_circle(),
        FaceGlyph::Square => words::gamepad_btn_square(),
        FaceGlyph::Triangle => words::gamepad_btn_triangle(),
        FaceGlyph::South => words::gamepad_btn_south(),
        FaceGlyph::East => words::gamepad_btn_east(),
        FaceGlyph::North => words::gamepad_btn_north(),
        FaceGlyph::West => words::gamepad_btn_west(),
    }
}

pub fn trigger_labels(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::PlayStation => ("L2", "R2"),
        Kind::Nintendo => ("ZL", "ZR"),
        Kind::Xbox | Kind::Other => ("LT", "RT"),
    }
}

pub fn bumper_labels(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::PlayStation => ("L1", "R1"),
        Kind::Nintendo => ("L", "R"),
        Kind::Xbox | Kind::Other => ("LB", "RB"),
    }
}

pub fn button_name(button: GamepadButton, pad: &GamepadInfo) -> &'static str {
    match button {
        GamepadButton::South => face_glyph_name(pad.face_labels.south),
        GamepadButton::East => face_glyph_name(pad.face_labels.east),
        GamepadButton::North => face_glyph_name(pad.face_labels.north),
        GamepadButton::West => face_glyph_name(pad.face_labels.west),
        GamepadButton::LeftBumper => match pad.kind {
            Kind::PlayStation => words::gamepad_btn_l1(),
            Kind::Nintendo => words::gamepad_btn_l(),
            Kind::Xbox | Kind::Other => words::gamepad_btn_lb(),
        },
        GamepadButton::RightBumper => match pad.kind {
            Kind::PlayStation => words::gamepad_btn_r1(),
            Kind::Nintendo => words::gamepad_btn_r(),
            Kind::Xbox | Kind::Other => words::gamepad_btn_rb(),
        },
        GamepadButton::LeftTrigger => match pad.kind {
            Kind::PlayStation => words::gamepad_btn_l2(),
            Kind::Nintendo => words::gamepad_btn_zl(),
            Kind::Xbox | Kind::Other => words::gamepad_btn_lt(),
        },
        GamepadButton::RightTrigger => match pad.kind {
            Kind::PlayStation => words::gamepad_btn_r2(),
            Kind::Nintendo => words::gamepad_btn_zr(),
            Kind::Xbox | Kind::Other => words::gamepad_btn_rt(),
        },
        GamepadButton::Back => match pad.kind {
            Kind::PlayStation => words::gamepad_btn_ps_back(),
            Kind::Nintendo => words::gamepad_btn_nin_back(),
            Kind::Xbox | Kind::Other => words::gamepad_btn_back(),
        },
        GamepadButton::Start => match pad.kind {
            Kind::PlayStation => words::gamepad_btn_ps_start(),
            Kind::Nintendo => words::gamepad_btn_nin_start(),
            Kind::Xbox | Kind::Other => words::gamepad_btn_start(),
        },
        GamepadButton::Guide => match pad.kind {
            Kind::PlayStation => words::gamepad_btn_ps_guide(),
            Kind::Nintendo => words::gamepad_btn_nin_guide(),
            Kind::Xbox | Kind::Other => words::gamepad_btn_guide(),
        },
        GamepadButton::LeftStick => words::gamepad_btn_l3(),
        GamepadButton::RightStick => words::gamepad_btn_r3(),
        GamepadButton::DpadUp => words::gamepad_btn_dpad_up(),
        GamepadButton::DpadDown => words::gamepad_btn_dpad_down(),
        GamepadButton::DpadLeft => words::gamepad_btn_dpad_left(),
        GamepadButton::DpadRight => words::gamepad_btn_dpad_right(),
        GamepadButton::Share => words::gamepad_btn_share(),
        GamepadButton::Touchpad => words::gamepad_btn_touchpad(),
        GamepadButton::Paddle1 => words::gamepad_btn_paddle1(),
        GamepadButton::Paddle2 => words::gamepad_btn_paddle2(),
        GamepadButton::Paddle3 => words::gamepad_btn_paddle3(),
        GamepadButton::Paddle4 => words::gamepad_btn_paddle4(),
    }
}

pub fn button_short(button: GamepadButton, pad: &GamepadInfo) -> &'static str {
    match button {
        GamepadButton::South => face_glyph_short(pad.face_labels.south),
        GamepadButton::East => face_glyph_short(pad.face_labels.east),
        GamepadButton::North => face_glyph_short(pad.face_labels.north),
        GamepadButton::West => face_glyph_short(pad.face_labels.west),
        GamepadButton::LeftBumper => bumper_labels(pad.kind).0,
        GamepadButton::RightBumper => bumper_labels(pad.kind).1,
        GamepadButton::LeftTrigger => trigger_labels(pad.kind).0,
        GamepadButton::RightTrigger => trigger_labels(pad.kind).1,
        GamepadButton::Back => match pad.kind {
            Kind::PlayStation => "Create",
            Kind::Nintendo => "−",
            Kind::Xbox | Kind::Other => "View",
        },
        GamepadButton::Start => match pad.kind {
            Kind::PlayStation => "Options",
            Kind::Nintendo => "+",
            Kind::Xbox | Kind::Other => "Menu",
        },
        GamepadButton::Guide => match pad.kind {
            Kind::PlayStation => "PS",
            Kind::Nintendo => "Home",
            Kind::Xbox | Kind::Other => "Guide",
        },
        GamepadButton::LeftStick => "L3",
        GamepadButton::RightStick => "R3",
        GamepadButton::DpadUp => "↑",
        GamepadButton::DpadDown => "↓",
        GamepadButton::DpadLeft => "←",
        GamepadButton::DpadRight => "→",
        GamepadButton::Share => "Share",
        GamepadButton::Touchpad => "Pad",
        GamepadButton::Paddle1 => "P1",
        GamepadButton::Paddle2 => "P2",
        GamepadButton::Paddle3 => "P3",
        GamepadButton::Paddle4 => "P4",
    }
}

pub fn sticks_summary(settings: &Gamepad) -> String {
    let clean = settings.sanitized();
    let left_dz = (clean.left_stick.inner_dead_zone * 100.0).round() as u32;
    let right_dz = (clean.right_stick.inner_dead_zone * 100.0).round() as u32;

    if left_dz > 0 && right_dz > 0 {
        words::gamepad_sticks_summary_both(left_dz.to_string(), right_dz.to_string())
    } else if left_dz > 0 {
        words::gamepad_sticks_summary_left(left_dz.to_string())
    } else if right_dz > 0 {
        words::gamepad_sticks_summary_right(right_dz.to_string())
    } else if clean.swap_sticks {
        words::gamepad_sticks_summary_swapped().to_owned()
    } else if !clean.left_stick.is_usual()
        || !clean.right_stick.is_usual()
        || !clean.left_trigger.is_usual()
        || !clean.right_trigger.is_usual()
        || clean.swap_triggers
    {
        words::gamepad_sticks_summary_tuned().to_owned()
    } else {
        words::gamepad_default().to_owned()
    }
}

pub fn buttons_summary(settings: &Gamepad, pad: &GamepadInfo) -> String {
    let clean = settings.sanitized();

    if clean.buttons.is_empty() {
        return words::gamepad_buttons_summary_none().to_owned();
    }

    let names: Vec<&str> = clean
        .buttons
        .keys()
        .take(3)
        .map(|button| button_short(*button, pad))
        .collect();

    words::gamepad_buttons_summary_some(clean.buttons.len(), names.join(", "))
}

pub fn signed_pair(x: f32, y: f32) -> String {
    let fmt = |v: f32| {
        if v.abs() < 0.005 {
            "0.00".to_owned()
        } else if v > 0.0 {
            format!("+{v:.2}")
        } else {
            format!("−{:.2}", v.abs())
        }
    };

    format!("{}, {}", fmt(x), fmt(y))
}

pub fn is_active(state: &PadState) -> bool {
    !state.buttons.is_empty()
        || state.left_trigger.calibrated > 0.02
        || state.right_trigger.calibrated > 0.02
        || state
            .left_stick
            .calibrated
            .x
            .hypot(state.left_stick.calibrated.y)
            > 0.02
        || state
            .right_stick
            .calibrated
            .x
            .hypot(state.right_stick.calibrated.y)
            > 0.02
}

pub fn curve_options() -> Vec<(String, f64)> {
    vec![
        (words::gamepad_curve_quick().to_owned(), 0.7),
        (words::gamepad_curve_linear().to_owned(), 1.0),
        (words::gamepad_curve_smooth().to_owned(), 1.5),
        (words::gamepad_curve_precise().to_owned(), 2.0),
        (words::gamepad_curve_very_precise().to_owned(), 2.5),
    ]
}

pub fn curve_label(curve: f64) -> String {
    let options = curve_options();

    options
        .into_iter()
        .min_by(|(_, a), (_, b)| (a - curve).abs().total_cmp(&(b - curve).abs()))
        .map(|(name, _)| name)
        .unwrap_or_else(|| words::gamepad_curve_linear().to_owned())
}
