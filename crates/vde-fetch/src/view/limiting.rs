use vde_toolkit::{Button, Dialog, Element, Tone, widgets::Icon};
use vde_words::common;

use super::{
    parts::{View, main_button, small},
    speed::{megabytes, row},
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
        speed(words::download(), limiting.down(), Message::LimitsDownload),
    ];

    if limiting.sends {
        all.extend([speed(words::upload(), limiting.up(), Message::LimitsUpload)]);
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
        main_button(common::close(), Some(Message::PutsAway)),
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
    let number = row(name, megabytes(value.unwrap_or_default()), means);

    if value.is_some() {
        number
    } else {
        Element::stacked(vec![number, small(words::not_the_same(), Tone::Faint)])
    }
}
