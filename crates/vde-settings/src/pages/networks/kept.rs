use vde_status::Saved;
use vde_toolkit::{
    Element, Tone,
    in_a_card::{self, CardRow},
    widgets::Icon,
};

use super::{Asked, top};
use crate::{Message, SettingsApp, sheet::Sheet, words};

pub fn fill_the_saved(sheet: &mut Sheet, app: &SettingsApp) {
    let Some(around) = app.connections.around() else {
        return;
    };
    let rows = around
        .saved
        .iter()
        .enumerate()
        .map(row_of_a_saved)
        .collect();

    sheet.free("", in_a_card::card("saved networks", rows));
}

fn row_of_a_saved((place, saved): (usize, &Saved)) -> Element<Message> {
    let told = saved
        .is_active
        .then(|| in_a_card::small(words::network_connected(), Tone::Accent));
    let tone = if saved.is_active {
        Tone::Accent
    } else {
        Tone::Faint
    };

    let parts = [
        in_a_card::sign(top::sign_of(saved.medium), tone),
        in_a_card::words(&saved.name, ""),
    ]
    .into_iter()
    .chain(told)
    .chain([in_a_card::small_sign(Icon::Right, Tone::Faint)])
    .collect();

    CardRow {
        named: Some(saved.name.clone()),
        means: Some(Message::Networks(Asked::Open(Box::new(saved.clone())))),
        ..CardRow::of(format!("saved {place} {}", saved.name), parts)
    }
    .view()
}
