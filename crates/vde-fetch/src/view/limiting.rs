use vde_toolkit::{Button, Dialog, Element, Tone, widgets::Icon};
use vde_words::common;

use super::{
    limits::{megabytes, row, unless_limited},
    parts::{View, main_button, small},
};
use crate::{
    app::{FetchApp, Limiting, Message},
    words,
};

pub fn dialog(app: &FetchApp, limiting: &Limiting) -> Dialog<Message> {
    const WIDE: f32 = 420.0;

    let about = if limiting.downloads.len() == 1 {
        limiting.name.clone()
    } else {
        words::several_downloads(limiting.downloads.len() as u64)
    };
    let mut all = vec![
        small(about, Tone::Faint),
        speed(
            words::download_speed(),
            limiting.down(),
            Message::LimitsDownload,
        ),
    ];

    if limiting.sends {
        all.extend([speed(
            words::upload_speed(),
            limiting.up(),
            Message::LimitsUpload,
        )]);
    }

    let is_limited = limiting
        .downloads
        .iter()
        .any(|(_, speeds)| speeds.is_limited());

    all.extend([Element::answers(vec![
        Element::Button(Button {
            text: words::remove_speed_limit().to_owned(),
            icon: None,
            is_main: false,
            means: is_limited.then_some(Message::RemovesTheLimits),
        }),
        main_button(common::close(), None, Some(Message::PutsAway)),
    ])]);

    Dialog {
        title: words::speed_limit().to_owned(),
        icon: Icon::Gauge,
        view: Element::column(all),
        wide: WIDE * app.grown(),
        tall: 0.0,
        closed: Message::PutsAway,
    }
}

fn speed(name: &str, value: Option<u32>, means: fn(u32) -> Message) -> View {
    let about = value.map_or(words::not_the_same(), unless_limited);

    row((name, about), megabytes(value.unwrap_or_default()), means)
}
