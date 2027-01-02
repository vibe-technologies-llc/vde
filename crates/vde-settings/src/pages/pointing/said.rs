use vde_toolkit::{Tone, widgets::Icon};
use vde_words::numbers;
use vde_work::{
    MouseBattery, MouseBatteryLevel, MouseBatteryState, MouseErrand, MouseTransport, MouseTrouble,
    ReceiverKind,
};

use crate::words;

const MAX_NAME: usize = 56;

pub fn clean_shown(text: &str) -> String {
    let mut out = String::new();
    let mut was_space = true;

    for letter in text.chars() {
        if is_direction_mark(letter) || letter.is_control() {
            continue;
        }

        if letter.is_whitespace() {
            if !was_space {
                out.push(' ');
                was_space = true;
            }

            continue;
        }

        out.push(letter);
        was_space = false;
    }

    let trimmed = out.trim();

    match trimmed.char_indices().nth(MAX_NAME) {
        Some((end, _)) => format!("{}…", trimmed[..end].trim_end()),
        None => trimmed.to_owned(),
    }
}

pub fn transport_name(transport: MouseTransport) -> &'static str {
    match transport {
        MouseTransport::Usb => words::pointing_dpi_usb(),
        MouseTransport::Bluetooth => words::pointing_dpi_bluetooth(),
        MouseTransport::Receiver(ReceiverKind::Unifying) => words::pointing_dpi_unifying(),
        MouseTransport::Receiver(ReceiverKind::Bolt) => words::pointing_dpi_bolt(),
        MouseTransport::Receiver(ReceiverKind::Lightspeed) => words::pointing_dpi_lightspeed(),
    }
}

pub fn battery_icon(battery: MouseBattery) -> Icon {
    if battery.state == MouseBatteryState::Charging {
        return Icon::Charging;
    }

    if let Some(percent) = battery.percent {
        return Icon::of_a_charge(f32::from(percent) / 100.0);
    }

    match battery.level {
        Some(MouseBatteryLevel::Full) => Icon::of_a_charge(1.0),
        Some(MouseBatteryLevel::Good) => Icon::of_a_charge(0.7),
        Some(MouseBatteryLevel::Low) => Icon::of_a_charge(0.2),
        Some(MouseBatteryLevel::Critical) => Icon::BatteryWarning,
        None => Icon::of_a_charge(0.5),
    }
}

pub fn battery_tone(battery: MouseBattery) -> Tone {
    if battery.state == MouseBatteryState::Charging {
        return Tone::Success;
    }

    if let Some(percent) = battery.percent {
        return if percent <= 10 {
            Tone::Danger
        } else if percent <= 25 {
            Tone::Warning
        } else {
            Tone::Success
        };
    }

    match battery.level {
        Some(MouseBatteryLevel::Critical) => Tone::Danger,
        Some(MouseBatteryLevel::Low) => Tone::Warning,
        Some(MouseBatteryLevel::Good | MouseBatteryLevel::Full) => Tone::Success,
        None => Tone::Faint,
    }
}

pub fn battery_text(battery: MouseBattery) -> Option<String> {
    let base = if let Some(percent) = battery.percent {
        format!("{} %", numbers().whole(u64::from(percent)))
    } else {
        match battery.level {
            Some(MouseBatteryLevel::Full) => words::pointing_dpi_battery_full().to_owned(),
            Some(MouseBatteryLevel::Good) => words::pointing_dpi_battery_good().to_owned(),
            Some(MouseBatteryLevel::Low) => words::pointing_dpi_battery_low().to_owned(),
            Some(MouseBatteryLevel::Critical) => words::pointing_dpi_battery_critical().to_owned(),
            None => return None,
        }
    };

    if battery.state == MouseBatteryState::Charging {
        Some(words::pointing_dpi_battery_charging(base))
    } else {
        Some(base)
    }
}

pub fn dpi_number(dpi: u16) -> String {
    numbers().whole(u64::from(dpi))
}

pub fn dpi_label(dpi: u16) -> String {
    words::pointing_dpi_value(dpi_number(dpi))
}

pub fn dpi_label_set(dpi: u16) -> String {
    words::pointing_dpi_value_set(dpi_number(dpi))
}

pub fn hz_label(hz: u16) -> String {
    words::pointing_dpi_hz(numbers().whole(u64::from(hz)))
}

pub fn hz_label_set(hz: u16) -> String {
    words::pointing_dpi_hz_set(numbers().whole(u64::from(hz)))
}

pub fn ratio_text(current: u16, previous: u16) -> String {
    let ratio = f64::from(current) / f64::from(previous.max(1));

    numbers().shortest(ratio, 2)
}

pub fn trouble_text(trouble: MouseTrouble, errand: &MouseErrand) -> String {
    match trouble {
        MouseTrouble::Asleep => words::pointing_dpi_trouble_asleep().to_owned(),
        MouseTrouble::Busy => words::pointing_dpi_trouble_busy().to_owned(),

        MouseTrouble::Gone | MouseTrouble::NotFound => {
            words::pointing_dpi_trouble_gone().to_owned()
        }

        MouseTrouble::NotAllowed => words::pointing_dpi_trouble_refused().to_owned(),
        MouseTrouble::Dismissed => words::pointing_dpi_trouble_dismissed().to_owned(),
        MouseTrouble::NoHelper => words::pointing_dpi_trouble_no_helper().to_owned(),
        MouseTrouble::NoAnswerInTime => words::pointing_dpi_trouble_timeout().to_owned(),
        MouseTrouble::HeldByMouse => words::pointing_dpi_trouble_held().to_owned(),

        MouseTrouble::NotConfirmed { asked, read_back } => match errand {
            MouseErrand::SetReportRate { .. } => words::pointing_dpi_trouble_not_confirmed_rate(
                numbers().whole(u64::from(asked)),
                numbers().whole(u64::from(read_back)),
            ),

            _ => words::pointing_dpi_trouble_not_confirmed_dpi(
                dpi_number(asked),
                dpi_number(read_back),
            ),
        },

        _ => words::pointing_dpi_trouble_other().to_owned(),
    }
}

pub const fn can_retry(trouble: MouseTrouble) -> bool {
    matches!(
        trouble,
        MouseTrouble::Asleep | MouseTrouble::Busy | MouseTrouble::NoAnswerInTime | MouseTrouble::Io
    )
}

const fn is_direction_mark(letter: char) -> bool {
    matches!(
        letter,
        '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}
