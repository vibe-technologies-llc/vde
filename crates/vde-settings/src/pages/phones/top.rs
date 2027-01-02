use vde_phones_client::{CodeShown, Device, State, Transfer, TransferDirection, TransferStage};
use vde_toolkit::{
    Button, Element, Ground, Tone, Words,
    in_a_card::{self, CardRow},
    widgets::Icon,
};
use vde_words::common;

use super::{Asked, Concern, Deed, Phones, deeds::Trouble, does, message, said};
use crate::{
    Message,
    sheet::{Row, Sheet},
    words,
};

const LOWER: f32 = 150.0;
const QR_SIDE: f32 = 180.0;
const AROUND: f32 = 14.0;

pub fn fill(sheet: &mut Sheet, page: &Phones, is_narrow: bool) {
    let Some(seen) = &page.seen else {
        return;
    };

    let state = match &seen.state {
        Ok(state) => state,

        Err(Trouble::NotRunning) => {
            let told = (
                words::phones_not_running(),
                words::phones_not_running_about(),
            );
            let again = main_button(words::phones_try_again(), Some(message(Asked::ReadAgain)));

            sheet.free("", hollow("phones service not running", LOWER, told));
            sheet.free("", Element::middle(again));
            return;
        }

        Err(_) => {
            let told = (words::phones_not_read(), words::phones_not_read_about());
            let again = main_button(words::phones_try_again(), Some(message(Asked::ReadAgain)));

            sheet.free("", hollow("phones could not be read", LOWER, told));
            sheet.free("", Element::middle(again));
            return;
        }
    };

    if state.store_damaged {
        sheet.free("", store_damaged_banner());
    }

    if let Some(code) = &state.code {
        sheet.free("", pairing_card(page, code, is_narrow));
    } else if let Some(why) = state.last_code_ended {
        sheet.free("", code_ended_banner(why));
    }

    if state.devices.is_empty() {
        if state.code.is_none() {
            let told = (words::phones_none(), words::phones_none_about());
            let is_busy = page.awaited(&Concern::Code).is_some();
            let add = main_button(
                words::phones_add_device(),
                (!is_busy).then(|| does(Deed::ShowCode)),
            );

            sheet.free("", hollow("no devices paired", LOWER, told));
            sheet.free("", Element::middle(add));
        }
    } else {
        let adds = state.code.is_none().then(|| adding(page));
        let rows: Vec<Row> = state.devices.iter().map(row_of).chain(adds).collect();

        sheet.card("", None, rows);
    }

    if !state.transfers.is_empty() {
        let rows: Vec<Row> = state
            .transfers
            .iter()
            .map(|transfer| transfer_row(page, state, transfer))
            .collect();

        sheet.card(words::phones_transfers(), None, rows);
    }

    let port = if state.port == 0 {
        vde_phones_client::PORT
    } else {
        state.port
    };

    sheet.free(
        "",
        Element::prose(words::phones_firewall_note(port.to_string()), Tone::Faint),
    );
}

fn hollow(key: &str, tall: f32, told: (&str, &str)) -> Element<Message> {
    in_a_card::hollow(
        key,
        (Ground::Clear, tall),
        in_a_card::sign_of(32.0, Icon::Phone, Tone::Faint),
        told,
    )
}

fn adding(page: &Phones) -> Row {
    let name = words::phones_add_device();
    let is_busy = page.awaited(&Concern::Code).is_some();

    let row = CardRow {
        named: Some(name.to_owned()),
        means: (!is_busy).then(|| does(Deed::ShowCode)),
        ..CardRow::of(
            "add a device",
            vec![
                in_a_card::sign(Icon::Plus, Tone::Faint),
                in_a_card::words(name, ""),
            ],
        )
    };

    Row::of(name, "", row.view())
}

fn main_button(text: &str, means: Option<Message>) -> Element<Message> {
    Element::Button(Button {
        text: text.to_owned(),
        icon: None,
        is_main: true,
        means,
    })
}

fn store_damaged_banner() -> Element<Message> {
    in_a_card::card(
        "store damaged warning",
        vec![Element::around(
            AROUND,
            10.0,
            Element::apart(
                10,
                vec![
                    in_a_card::sign(Icon::Warning, Tone::Warning),
                    Element::prose(words::phones_store_damaged(), Tone::Warning),
                ],
            ),
        )],
    )
}

fn code_ended_banner(why: vde_phones_client::CodeEnd) -> Element<Message> {
    let (text, tone) = said::code_ended(why);
    let icon = match tone {
        Tone::Success => Icon::Check,
        Tone::Warning => Icon::Warning,
        _ => Icon::Info,
    };

    in_a_card::card(
        "code ended notice",
        vec![Element::around(
            AROUND,
            10.0,
            Element::apart(
                10,
                vec![in_a_card::sign(icon, tone), Element::prose(text, tone)],
            ),
        )],
    )
}

fn pairing_card(page: &Phones, code: &CodeShown, is_narrow: bool) -> Element<Message> {
    let is_busy = page.awaited(&Concern::Code).is_some();
    let copy_icon = if page.just_copied {
        Icon::Check
    } else {
        Icon::Copy
    };
    let copy_label = if page.just_copied {
        words::phones_code_copied()
    } else {
        words::phones_copy_code()
    };

    let copy = in_a_card::button(
        "copy pairing code",
        copy_label,
        (Tone::Plain, Some(copy_icon)),
        Some(message(Asked::CopyCode)),
    );
    let cancel = in_a_card::button(
        "cancel pairing code",
        common::cancel(),
        (Tone::Plain, None),
        (!is_busy).then(|| does(Deed::EndCode)),
    );

    let instructions = Element::stacked(vec![
        in_a_card::bold_words(words::phones_pair_title(), ""),
        Element::gap(6.0),
        Element::prose(words::phones_pair_steps(), Tone::Faint),
        Element::gap(8.0),
        Element::prose(said::code_lives(code.remaining_secs.max(1)), Tone::Faint),
        Element::gap(12.0),
        Element::apart(8, vec![copy, cancel]),
    ]);

    let qr = match &page.qr_picture {
        Some(picture) => {
            Element::Picture(picture.clone(), QR_SIDE).spoken(words::phones_qr_spoken())
        }

        None => in_a_card::working(32.0),
    };

    let content = if is_narrow {
        Element::stacked(vec![Element::middle(qr), Element::gap(12.0), instructions])
    } else {
        Element::apart(16, vec![qr, instructions])
    };

    in_a_card::card(
        "pairing code",
        vec![Element::around(AROUND, AROUND, content)],
    )
}

fn row_of(device: &Device) -> Row {
    let name = said::clean_shown(&device.name, 64);
    let about = said::row_about(device);

    let words = Element::Words(Words {
        name: name.clone(),
        beside: String::new(),
        about: about.clone(),
        ..Words::default()
    });

    let battery_parts: Vec<Element<Message>> = if device.has_battery()
        && let Some(battery) = device.battery
    {
        vec![
            in_a_card::small_sign(said::battery_icon(battery), Tone::Faint),
            in_a_card::small(said::battery_short(battery), Tone::Faint),
        ]
    } else {
        Vec::new()
    };

    let tone = if device.is_near {
        Tone::Accent
    } else {
        Tone::Faint
    };
    let parts = [
        in_a_card::sign(said::icon_of_kind(device.kind), tone),
        words,
    ]
    .into_iter()
    .chain(battery_parts)
    .chain([in_a_card::small_sign(Icon::Right, Tone::Faint)])
    .collect();
    let row = CardRow {
        least: CardRow::<Message>::TWO_LINES,
        named: Some(format!("{name}, {about}")),
        means: Some(message(Asked::Open(device.key))),
        ..CardRow::of(format!("device {}", device.key), parts)
    };

    Row::of(&name, &about, row.view())
}

pub fn transfer_row(page: &Phones, state: &State, transfer: &Transfer) -> Row {
    let device_name = state
        .devices
        .iter()
        .find(|device| device.key == transfer.device)
        .map_or("", |device| device.name.as_str());
    let title = said::transfer_title(transfer);
    let about = said::transfer_about(transfer, device_name);
    let is_busy = page.awaited(&Concern::Transfer(transfer.id)).is_some();

    let mut parts = vec![
        in_a_card::sign(
            match transfer.direction {
                TransferDirection::Incoming => Icon::Fetch,
                TransferDirection::Outgoing => Icon::Upload,
            },
            Tone::Faint,
        ),
        in_a_card::words(&title, &about),
    ];

    if transfer.direction == TransferDirection::Incoming && transfer.stage == TransferStage::Offered
    {
        parts.push(
            in_a_card::button(
                format!("refuse {}", transfer.id),
                words::phones_refuse(),
                (Tone::Plain, None),
                (!is_busy).then(|| does(Deed::Refuse(transfer.id))),
            )
            .called(words::phones_refuse_named(&title)),
        );
        parts.push(
            in_a_card::button(
                format!("accept {}", transfer.id),
                words::phones_accept(),
                (Tone::Plain, None),
                (!is_busy).then(|| does(Deed::Accept(transfer.id))),
            )
            .called(words::phones_accept_named(&title)),
        );
    } else {
        parts.push(
            Element::icon(
                Icon::Close,
                (!is_busy).then(|| does(Deed::Stop(transfer.id))),
            )
            .told(words::phones_cancel_named(&title)),
        );
    }

    let row = CardRow {
        least: CardRow::<Message>::TWO_LINES,
        ..CardRow::of(format!("transfer {}", transfer.id), parts)
    };

    Row::of(&title, &about, row.view())
}
