use std::rc::Rc;

use vde_toolkit::widgets::{Entry, Icon};
use vde_vault::{Listed, PASSING, Place, USUAL};

use crate::{app::Message, words};

#[derive(Clone)]
pub struct MenusOfItems {
    pub listed: Rc<Listed>,
    pub chosen: Vec<Place>,
    pub shown: Option<Place>,
}

impl MenusOfItems {
    pub fn of(&self, place: &Place) -> Vec<Vec<Entry<Message>>> {
        let places = if self.chosen.contains(place) {
            self.chosen.clone()
        } else {
            vec![place.clone()]
        };
        let moves = (!rings_that_last_alike(&self.listed, &places).is_empty()).then(|| {
            leads_on(entry(
                Icon::Exchange,
                words::move_to(),
                Message::OffersToMove(places.clone()),
            ))
        });
        let is_alone = places.len() == 1;
        let removes = keyed(
            entry(Icon::Trash, words::remove(), Message::Removes(places)),
            "delete",
        );

        if !is_alone {
            return vec![moves.into_iter().collect(), vec![removes]];
        }

        let (sign, name) = if self.shown.as_ref() == Some(place) {
            (Icon::EyeShut, words::hide_secret())
        } else {
            (Icon::Eye, words::show_secret())
        };

        let of_the_secret = vec![
            keyed(
                entry(
                    Icon::Copy,
                    words::copy_secret(),
                    Message::Copies(place.clone()),
                ),
                "ctrl+c",
            ),
            keyed(entry(sign, name, Message::Shows(place.clone())), "ctrl+h"),
            entry(
                Icon::Edit,
                words::change_secret(),
                Message::Changes(place.clone()),
            ),
        ];
        let renames = keyed(
            entry(
                Icon::Pencil,
                vde_words::common::rename(),
                Message::Renames(place.clone()),
            ),
            "f2",
        );
        let details = keyed(
            entry(
                Icon::Info,
                words::details(),
                Message::GoesInto(place.clone()),
            ),
            "alt+enter",
        );

        vec![
            of_the_secret,
            [renames]
                .into_iter()
                .chain(moves)
                .chain([details])
                .collect(),
            vec![removes],
        ]
    }
}

pub fn called_ring(listed: &Listed, id: &str) -> String {
    let label = listed
        .rings
        .iter()
        .find(|ring| ring.id == id)
        .map(|ring| ring.label.as_str())
        .unwrap_or_default();

    match id {
        PASSING => words::until_you_log_out().to_owned(),
        _ if !label.is_empty() => label.to_owned(),
        USUAL => words::login().to_owned(),
        other => other.to_owned(),
    }
}

fn rings_that_last_alike(listed: &Listed, places: &[Place]) -> Vec<String> {
    let is_passing = |ring: &str| ring == PASSING;

    if places.iter().any(|place| is_passing(&place.ring)) {
        return Vec::new();
    }

    listed
        .rings
        .iter()
        .map(|ring| ring.id.clone())
        .filter(|ring| !is_passing(ring))
        .collect()
}

pub fn rings_to_move_to(listed: &Listed, places: &[Place]) -> Vec<String> {
    rings_that_last_alike(listed, places)
        .into_iter()
        .filter(|ring| places.iter().any(|place| place.ring != *ring))
        .collect()
}

pub fn where_to_move(listed: &Listed, places: &[Place]) -> Vec<Vec<Entry<Message>>> {
    let others = rings_to_move_to(listed, places);
    let rings = rings_that_last_alike(listed, places)
        .into_iter()
        .map(|ring| {
            let holds_them_already = !others.contains(&ring);
            let means = if holds_them_already {
                Message::Nothing
            } else {
                Message::Moves(places.to_vec(), ring.clone())
            };

            ticked(called_ring(listed, &ring), holds_them_already, means)
        })
        .collect();

    vec![
        rings,
        vec![entry(
            Icon::Plus,
            words::new_keyring_ellipsis(),
            Message::AsksForARing(places.to_vec()),
        )],
    ]
}

pub fn entry(icon: Icon, text: impl Into<String>, means: Message) -> Entry<Message> {
    Entry {
        means,
        icon,
        text: text.into(),
        about: String::new(),
        chords: Vec::new(),
        marked: None,
    }
}

pub fn ticked(text: impl Into<String>, is_on: bool, means: Message) -> Entry<Message> {
    let icon = if is_on { Icon::Check } else { Icon::Blank };

    entry(icon, text, means)
}

pub fn keyed(entry: Entry<Message>, chord: &str) -> Entry<Message> {
    Entry {
        chords: vec![chord.to_owned()],
        ..entry
    }
}

pub fn leads_on(entry: Entry<Message>) -> Entry<Message> {
    keyed(entry, Entry::<Message>::LEADS_ON)
}
