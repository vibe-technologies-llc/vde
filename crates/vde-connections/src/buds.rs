use std::rc::Rc;

use vde_status::{BudPart, BudPlace, Buds, Charge, ListeningMode, Peer};
use vde_toolkit::{
    Beside, Drops, Element, Quick, Room, Row, RowEnd, Setting,
    widgets::{Entry, Icon},
};
use vde_words::common;

use crate::{bluetooth::Asked, words};

pub fn tells_its_charges(peer: &Peer) -> bool {
    peer.buds
        .as_ref()
        .is_some_and(|buds| !buds.charges.is_empty())
}

pub fn rows_of<M: Clone + From<Asked> + 'static>(peer: &Peer) -> Vec<Element<M>> {
    let Some(buds) = &peer.buds else {
        return Vec::new();
    };
    let row = |name: &str| Row {
        lead: None,
        ..Row::of(Icon::Headphones, name)
    };

    let charges = buds.charges.iter().map(|charge| {
        Quick::Row(Row {
            about: about(charge),
            end: RowEnd::Charge(charge.share),
            ..row(name_of(charge.part))
        })
    });
    let heading = (!buds.modes.is_empty())
        .then(|| Quick::Heading(words::listening_mode().to_owned(), Beside::Nothing));
    let modes = buds.modes.iter().map(|mode| {
        let is_chosen = buds.mode == Some(*mode);
        let end = if is_chosen {
            RowEnd::Icon(Icon::Check)
        } else {
            RowEnd::Nothing
        };

        Quick::Row(Row {
            end,
            is_chosen,
            means: Some(choosing(peer, *mode)),
            ..row(called(*mode))
        })
    });

    charges
        .chain(heading)
        .chain(modes)
        .map(under_the_name)
        .collect()
}

pub fn card_of<M: Clone + From<Asked> + 'static>(peer: &Peer) -> Option<Element<M>> {
    let buds = peer.buds.as_ref()?;
    let charges = buds.charges.iter().map(|charge| {
        let share = words::share(u32::from(charge.share));

        Element::setting(
            name_of(charge.part),
            about(charge),
            Setting::Told(share),
            None,
        )
    });

    let rows: Vec<Element<M>> = charges.chain(mode_of(peer, buds)).collect();

    (!rows.is_empty()).then_some(Element::Rows(rows))
}

fn under_the_name<M>(part: Quick<M>) -> Element<M> {
    const BEFORE: f32 = 27.0;

    let room = Room {
        before: BEFORE,
        after: 0.0,
        above: 0.0,
        below: 0.0,
    };

    Element::with_room(room, part.into())
}

fn mode_of<M: Clone + From<Asked> + 'static>(peer: &Peer, buds: &Buds) -> Option<Element<M>> {
    let now = buds.mode?;
    let entries: Vec<Entry<M>> = buds
        .modes
        .iter()
        .map(|mode| Entry {
            means: choosing(peer, *mode),
            icon: if *mode == now {
                Icon::Check
            } else {
                Icon::Blank
            },
            text: called(*mode).to_owned(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        })
        .collect();

    let drops = Setting::Drops {
        text: called(now).to_owned(),
        drops: Drops::Menu(Rc::new(move || vec![entries.clone()])),
    };

    Some(Element::setting(words::listening_mode(), "", drops, None))
}

fn choosing<M: From<Asked>>(peer: &Peer, mode: ListeningMode) -> M {
    M::from(Asked::Hear(Box::new(peer.clone()), mode))
}

fn about(charge: &Charge) -> String {
    let place = charge.place.map(|place| match place {
        BudPlace::InEar => words::in_ear(),
        BudPlace::OutOfEar => words::not_in_ear(),
        BudPlace::InCase => words::in_case(),
    });

    match (place, charge.is_charging) {
        (Some(place), true) => words::bud_about(words::charging(), place),
        (Some(place), false) => place.to_owned(),
        (None, true) => words::charging().to_owned(),
        (None, false) => String::new(),
    }
}

fn name_of(part: BudPart) -> &'static str {
    match part {
        BudPart::Left => words::bud_left(),
        BudPart::Right => words::bud_right(),
        BudPart::Case => words::bud_case(),
        BudPart::Whole => words::bud_whole(),
    }
}

fn called(mode: ListeningMode) -> &'static str {
    match mode {
        ListeningMode::Off => common::off(),
        ListeningMode::NoiseCancellation => words::noise_cancellation(),
        ListeningMode::Transparency => words::transparency(),
        ListeningMode::Adaptive => words::adaptive(),
    }
}

#[cfg(test)]
mod tests {
    use vde_status::{BudPart, BudPlace, Buds, Charge, ListeningMode, Peer, Sort::Headphones};
    use vde_toolkit::{Drops, Element, Quick, RowEnd, Setting, widgets::Icon};

    use super::{card_of, rows_of};
    use crate::bluetooth::Asked;

    fn worn() -> Peer {
        let charge = |part, share, is_charging, place| Charge {
            part,
            share,
            is_charging,
            place,
        };
        let mut peer = Peer::unknown("AirPods Pro", Headphones, "AC:12:2F:6B:00:01");

        peer.is_joined = true;
        peer.buds = Some(Buds {
            charges: vec![
                charge(BudPart::Left, 90, false, Some(BudPlace::InEar)),
                charge(BudPart::Right, 85, true, Some(BudPlace::InCase)),
                charge(BudPart::Case, 60, false, None),
            ],
            mode: Some(ListeningMode::Transparency),
            modes: vec![
                ListeningMode::NoiseCancellation,
                ListeningMode::Transparency,
            ],
        });
        peer
    }

    fn inside<'a>(element: &'a Element<Asked>, found: &mut Vec<&'a Element<Asked>>) {
        match element {
            Element::Around(_, inner) => inside(inner, found),
            Element::Rows(all) => all.iter().for_each(|one| inside(one, found)),
            other => found.push(other),
        }
    }

    #[test]
    fn each_bud_and_the_case_say_how_full_they_are_and_where_in_both_places() {
        let told = [
            ("Left", "In ear", 90),
            ("Right", "In case · Charging", 85),
            ("Case", "", 60),
        ];
        let (rows, card) = (rows_of(&worn()), card_of(&worn()).unwrap());
        let (mut quick, mut settings) = (Vec::new(), Vec::new());

        rows.iter().for_each(|row| inside(row, &mut quick));
        inside(&card, &mut settings);

        for (at, (name, about, share)) in told.into_iter().enumerate() {
            let Element::Quick(row) = quick[at] else {
                panic!("no row for {name}");
            };
            let Quick::Row(row) = &**row else {
                panic!("no row for {name}");
            };

            assert_eq!((&*row.name, &*row.about), (name, about));
            assert!(matches!(row.end, RowEnd::Charge(of) if of == share));

            let Element::Setting {
                name: called,
                about: says,
                control: Setting::Told(says_share),
                ..
            } = settings[at]
            else {
                panic!("no row for {name}");
            };

            assert_eq!((&**called, &**says), (name, about));
            assert_eq!(*says_share, format!("{share} %"));
        }
    }

    #[test]
    fn only_the_modes_that_are_offered_can_be_chosen_and_the_one_in_use_is_marked() {
        let (rows, card) = (rows_of(&worn()), card_of(&worn()).unwrap());
        let (mut quick, mut settings) = (Vec::new(), Vec::new());

        rows.iter().for_each(|row| inside(row, &mut quick));
        inside(&card, &mut settings);

        let offered: Vec<_> = quick
            .iter()
            .filter_map(|element| match element {
                Element::Quick(row) => match &**row {
                    Quick::Row(row) => match &row.means {
                        Some(Asked::Hear(_, mode)) => Some((&*row.name, *mode, row.is_chosen)),
                        _ => None,
                    },
                    _ => None,
                },
                _ => None,
            })
            .collect();

        let expected = [
            (
                "Noise cancellation",
                ListeningMode::NoiseCancellation,
                false,
            ),
            ("Transparency", ListeningMode::Transparency, true),
        ];

        assert_eq!(offered, expected);

        let Some(Element::Setting {
            control:
                Setting::Drops {
                    text,
                    drops: Drops::Menu(menu),
                },
            ..
        }) = settings.last()
        else {
            panic!("no mode can be chosen");
        };
        let entries = menu().remove(0);

        assert_eq!(text, "Transparency");
        assert_eq!(entries.len(), expected.len());

        for (entry, (name, mode, is_chosen)) in entries.iter().zip(expected) {
            assert_eq!(entry.text, name);
            assert_eq!(entry.icon == Icon::Check, is_chosen);
            assert!(matches!(entry.means, Asked::Hear(_, of) if of == mode));
        }
    }

    #[test]
    fn headphones_that_tell_nothing_and_those_without_modes_show_nothing_of_it() {
        let mut silent = worn();
        let mut plain = worn();

        silent.buds = None;

        if let Some(buds) = &mut plain.buds {
            buds.mode = None;
            buds.modes.clear();
        }

        assert!(rows_of::<Asked>(&silent).is_empty());
        assert!(card_of::<Asked>(&silent).is_none());
        assert_eq!(rows_of::<Asked>(&plain).len(), 3);
    }
}
