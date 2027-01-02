use std::rc::Rc;

use vde_phones_client::{Device, Power, State};
use vde_toolkit::{
    Area, Element, Setting, Tone, Typing,
    in_a_card::{self, CardRow},
    widgets::Icon,
};
use vde_words::common;

use super::{Asked, Concern, Deed, Phones, does, message, said, top::transfer_row};
use crate::{
    Message,
    sheet::{Row, Sheet},
    words,
};

const AROUND: f32 = 12.0;

pub fn fill(sheet: &mut Sheet, page: &Phones, state: &State, device: &Device, is_narrow: bool) {
    sheet.free("", standing(page, device, is_narrow));

    let transfers: Vec<Row> = state
        .transfers
        .iter()
        .filter(|transfer| transfer.device == device.key)
        .map(|transfer| transfer_row(page, state, transfer))
        .collect();

    if !transfers.is_empty() {
        sheet.card(words::phones_transfers(), None, transfers);
    }

    sheet.card(words::phones_permissions(), None, permissions(page, device));
    sheet.card("", None, vec![name_row(page, device)]);
}

fn in_a_row(name: &str, about: &str, control: Setting<Message>) -> Row {
    Row::of(
        name,
        about,
        set_in_a_row(name, Element::setting(name, about, control, None)),
    )
}

fn set_in_a_row(key: &str, element: Element<Message>) -> Element<Message> {
    Area {
        least: CardRow::<Message>::TWO_LINES,
        ..Area::of(format!("row of {key}"), in_a_card::setting(element))
    }
    .into()
}

fn standing(page: &Phones, device: &Device, is_narrow: bool) -> Element<Message> {
    const BETWEEN: f32 = 12.0;

    let key = device.key;
    let is_ringing = page.awaited(&Concern::Ringing(key)).is_some();
    let is_sending = page.awaited(&Concern::Sending(key)).is_some();
    let can_ring_now = !is_ringing && device.is_near && device.allows.ring;
    let can_send_now = !is_sending && (!device.has_introduced || device.allows.send_files);

    let mut actions = Vec::new();

    if device.has_ring() {
        actions.push(in_a_card::button(
            "ring device",
            words::phones_ring(),
            (Tone::Plain, Some(Icon::Bell)),
            can_ring_now.then(|| does(Deed::Ring(key))),
        ));
    }

    actions.push(in_a_card::button(
        "send file to device",
        words::phones_send_file(),
        (Tone::Plain, Some(Icon::Send)),
        can_send_now.then(|| message(Asked::ChooseFiles(key))),
    ));

    let named = vec![
        in_a_card::dot(said::icon_of_kind(device.kind), device.is_near),
        in_a_card::bold_words(said::standing_title(device), said::standing_about(device)),
    ];
    let mut parts = if is_narrow {
        vec![
            Element::apart(12, named),
            Element::gap(BETWEEN),
            Element::apart(8, actions),
        ]
    } else {
        vec![Element::apart(
            12,
            named.into_iter().chain(actions).collect(),
        )]
    };

    if !device.is_near {
        parts.extend([
            Element::gap(BETWEEN),
            Element::prose(words::phones_away_note(), Tone::Faint),
        ]);
    }

    in_a_card::card(
        "device standing",
        vec![Element::around(AROUND, AROUND, Element::stacked(parts))],
    )
}

fn permissions(page: &Phones, device: &Device) -> Vec<Row> {
    let key = device.key;
    let (may, sends_clipboard, is_turning) = match page.awaited(&Concern::Powers(key)) {
        Some(Deed::SetPowers {
            may,
            sends_clipboard,
            ..
        }) => (*may, *sends_clipboard, true),
        _ => (device.may, device.sends_clipboard, false),
    };

    let switch = |is_on: bool, next_may, next_sends| {
        let turned = does(Deed::SetPowers {
            device: key,
            may: next_may,
            sends_clipboard: next_sends,
        });

        if is_turning {
            Setting::Turning { is_on, turned }
        } else {
            Setting::Switch { is_on, turned }
        }
    };

    let mut rows = vec![
        in_a_row(
            words::phones_power_files(),
            words::phones_power_files_about(),
            switch(
                may.send_files,
                may.with(Power::SendFiles, !may.send_files),
                sends_clipboard,
            ),
        ),
        in_a_row(
            words::phones_power_links(),
            words::phones_power_links_about(),
            switch(
                may.open_links,
                may.with(Power::OpenLinks, !may.open_links),
                sends_clipboard,
            ),
        ),
        in_a_row(
            words::phones_power_clipboard_in(),
            words::phones_power_clipboard_in_about(),
            switch(
                may.set_clipboard,
                may.with(Power::SetClipboard, !may.set_clipboard),
                sends_clipboard,
            ),
        ),
    ];

    let clip_out_about = if device.has_introduced && !device.allows.set_clipboard {
        words::phones_power_clipboard_out_blocked()
    } else {
        words::phones_power_clipboard_out_about()
    };

    rows.push(in_a_row(
        words::phones_power_clipboard_out(),
        clip_out_about,
        switch(sends_clipboard, may, !sends_clipboard),
    ));

    if device.has_notices() {
        rows.push(in_a_row(
            words::phones_power_notices(),
            words::phones_power_notices_about(),
            switch(
                may.show_notices,
                may.with(Power::ShowNotices, !may.show_notices),
                sends_clipboard,
            ),
        ));
    }

    if device.has_notice_actions() {
        rows.push(in_a_row(
            words::phones_power_notice_actions(),
            words::phones_power_notice_actions_about(),
            switch(
                may.act_on_notices,
                may.with(Power::ActOnNotices, !may.act_on_notices),
                sends_clipboard,
            ),
        ));
    }

    if device.has_battery() {
        rows.push(in_a_row(
            words::phones_power_battery(),
            words::phones_power_battery_about(),
            switch(
                may.show_battery,
                may.with(Power::ShowBattery, !may.show_battery),
                sends_clipboard,
            ),
        ));
    }

    if device.has_ring() {
        rows.push(in_a_row(
            words::phones_power_ring(),
            words::phones_power_ring_about(),
            switch(may.ring, may.with(Power::Ring, !may.ring), sends_clipboard),
        ));
    }

    if device.has_playing() {
        rows.push(in_a_row(
            words::phones_power_playing(),
            words::phones_power_playing_about(),
            switch(
                may.show_playing,
                may.with(Power::ShowPlaying, !may.show_playing),
                sends_clipboard,
            ),
        ));
    }

    if device.has_control_playing() {
        rows.push(in_a_row(
            words::phones_power_control_playing(),
            words::phones_power_control_playing_about(),
            switch(
                may.control_playing,
                may.with(Power::ControlPlaying, !may.control_playing),
                sends_clipboard,
            ),
        ));
    }

    if device.has_pause_for_calls() {
        rows.push(in_a_row(
            words::phones_power_pause_for_calls(),
            words::phones_power_pause_for_calls_about(),
            switch(
                may.pause_for_calls,
                may.with(Power::PauseForCalls, !may.pause_for_calls),
                sends_clipboard,
            ),
        ));
    }

    if device.has_steer() {
        rows.push(in_a_row(
            words::phones_power_steer(),
            words::phones_power_steer_about(),
            switch(
                may.steer,
                may.with(Power::Steer, !may.steer),
                sends_clipboard,
            ),
        ));
    }

    rows
}

fn name_row(page: &Phones, device: &Device) -> Row {
    let is_kept = page.awaited(&Concern::Naming(device.key)).is_some();
    let keeps = page
        .renaming()
        .filter(|_| !is_kept)
        .map(|_| message(Asked::KeepName));
    let field = Setting::Typed(Typing {
        key: "name of the device".to_owned(),
        text: page
            .typed_name
            .clone()
            .unwrap_or_else(|| said::clean_shown(&device.name, 64)),
        unless_typed: String::new(),
        icon: None,
        takes_the_keys: false,
        is_wide: false,
        selects: None,
        typed: Rc::new(|name| message(Asked::TypeName(name))),
        entered: keeps.clone(),
    });
    let setting = Element::setting(common::name(), "", field, None);
    let element = match keeps {
        Some(keeps) => Element::row(vec![setting, Element::button(common::save(), keeps)]),
        None => setting,
    };

    Row::of(common::name(), "", set_in_a_row(common::name(), element))
}
