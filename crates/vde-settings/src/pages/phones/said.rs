use vde_phones_client::{
    Battery, CodeEnd, Device, DeviceKind, Refusal, Transfer, TransferDirection, TransferStage,
};
use vde_toolkit::{Tone, widgets::Icon};
use vde_words::{numbers, sized};

use super::deeds::Trouble;
use crate::words;

const SHORT_NAME: usize = 48;

pub const fn icon_of_kind(kind: DeviceKind) -> Icon {
    match kind {
        DeviceKind::Computer | DeviceKind::Laptop => Icon::Screen,
        DeviceKind::Phone | DeviceKind::Tablet | DeviceKind::Unknown => Icon::Phone,
    }
}

pub fn kind_name(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Phone => words::phones_kind_phone(),
        DeviceKind::Tablet => words::phones_kind_tablet(),
        DeviceKind::Laptop => words::phones_kind_laptop(),
        DeviceKind::Computer => words::phones_kind_pc(),
        DeviceKind::Unknown => words::phones_kind_device(),
    }
}

pub fn clean_shown(text: &str, most: usize) -> String {
    let mut out = String::new();
    let mut was_space = true;

    for letter in text.chars() {
        if is_direction_mark(letter) {
            continue;
        }

        if letter.is_whitespace() {
            if !was_space {
                out.push(' ');
                was_space = true;
            }

            continue;
        }

        if letter.is_control() {
            continue;
        }

        out.push(letter);
        was_space = false;
    }

    let trimmed = out.trim();

    match trimmed.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", trimmed[..end].trim_end()),
        None => trimmed.to_owned(),
    }
}

pub fn shortened(name: &str) -> String {
    clean_shown(name, SHORT_NAME)
}

pub fn row_about(device: &Device) -> String {
    let kind = kind_name(device.kind);

    if device.is_near {
        words::phones_status_connected(kind)
    } else {
        words::phones_status_away(kind)
    }
}

pub fn standing_title(device: &Device) -> &'static str {
    if device.is_near {
        words::phones_connected()
    } else {
        words::phones_away()
    }
}

pub fn standing_about(device: &Device) -> String {
    let mut parts = vec![kind_name(device.kind).to_owned()];
    let system = clean_shown(&device.system, 32);

    if !system.is_empty() {
        parts.push(system);
    }

    if device.has_battery()
        && let Some(battery) = device.battery
    {
        parts.push(battery_text(battery));
    }

    parts.join(" · ")
}

pub fn battery_icon(battery: Battery) -> Icon {
    if battery.is_charging {
        Icon::Charging
    } else {
        Icon::of_a_charge(f32::from(battery.percent) / 100.0)
    }
}

pub fn battery_short(battery: Battery) -> String {
    format!("{} %", numbers().whole(u64::from(battery.percent)))
}

pub fn battery_text(battery: Battery) -> String {
    let percent = battery_short(battery);

    if battery.is_charging {
        words::phones_battery_charging(percent)
    } else {
        percent
    }
}

pub fn code_lives(seconds: u64) -> String {
    let minutes = seconds.div_ceil(60).max(1);

    words::phones_code_lives(minutes)
}

pub fn code_ended(why: CodeEnd) -> (String, Tone) {
    match why {
        CodeEnd::Used => (words::phones_code_ended_used().to_owned(), Tone::Success),
        CodeEnd::TooOld => (words::phones_code_ended_expired().to_owned(), Tone::Faint),
        CodeEnd::WrongTry => (words::phones_code_ended_wrong().to_owned(), Tone::Warning),
        CodeEnd::TakenBack => (words::phones_code_ended_cancelled().to_owned(), Tone::Faint),
    }
}

pub fn transfer_title(transfer: &Transfer) -> String {
    if transfer.count == 1
        && let Some(first) = transfer.names.first()
    {
        clean_shown(first, 64)
    } else {
        words::phones_transfer_files(u64::from(transfer.count))
    }
}

pub fn transfer_about(transfer: &Transfer, device_name: &str) -> String {
    let done = sized(transfer.carried);
    let total = sized(transfer.bytes);
    let device = shortened(device_name);

    match (transfer.direction, transfer.stage) {
        (TransferDirection::Incoming, TransferStage::Offered) => {
            words::phones_transfer_offered(&device, &total)
        }

        (TransferDirection::Incoming, _) => {
            words::phones_transfer_receiving(&device, &done, &total)
        }

        (TransferDirection::Outgoing, TransferStage::Waiting) => {
            words::phones_transfer_waiting(&device, &total)
        }

        (TransferDirection::Outgoing, _) => words::phones_transfer_sending(&device, &done, &total),
    }
}

pub fn failed(trouble: &Trouble) -> &'static str {
    match trouble {
        Trouble::NotRunning => words::phones_not_running(),
        Trouble::Refused(Refusal::Away) => words::phones_failed_away(),
        Trouble::Refused(Refusal::NotAllowed) => words::phones_failed_not_allowed(),
        Trouble::Refused(Refusal::NoRoom { .. }) => words::phones_failed_no_room(),
        Trouble::Refused(Refusal::TooManyDevices) => words::phones_failed_too_many(),

        Trouble::Refused(Refusal::FileUnreadable | Refusal::NothingToSend) => {
            words::phones_failed_file()
        }

        Trouble::Refused(Refusal::UnknownDevice) => words::phones_failed_gone(),
        _ => words::phones_failed(),
    }
}

const fn is_direction_mark(letter: char) -> bool {
    matches!(
        letter,
        '\u{061c}'
            | '\u{200b}'
            | '\u{200e}'
            | '\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{feff}'
            | '\u{fff9}'..='\u{fffb}'
    )
}
