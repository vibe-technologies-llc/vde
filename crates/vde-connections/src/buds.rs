use std::rc::Rc;

use vde_status::{BudPart, BudPlace, Charge, HeadphoneControl, ListeningMode, Peer};
use vde_toolkit::{
    Drops, Element, Room, Setting,
    widgets::{Entry, Icon},
};
use vde_words::common;

use crate::{bluetooth::Asked, words};

pub fn tells_its_charges(peer: &Peer) -> bool {
    peer.buds
        .as_ref()
        .is_some_and(|buds| !buds.charges.is_empty())
}

pub fn charges_in_short(peer: &Peer) -> Option<String> {
    let charges: Vec<String> = peer
        .buds
        .as_ref()?
        .charges
        .iter()
        .enumerate()
        .map(|(place, charge)| {
            let name = match place {
                0 => name_of(charge.part).to_owned(),
                _ => name_of(charge.part).to_lowercase(),
            };

            words::charge_of_a_part(name, u32::from(charge.share))
        })
        .collect();

    (!charges.is_empty()).then(|| charges.join(words::between_names()))
}

pub fn rows_of<M: Clone + From<Asked> + 'static>(peer: &Peer) -> Vec<Element<M>> {
    const BELOW_THE_NAME: Room = Room {
        before: 40.0,
        after: 10.0,
        above: 2.0,
        below: 2.0,
    };

    noise_control(peer)
        .into_iter()
        .map(|mode| Element::with_room(BELOW_THE_NAME, mode))
        .collect()
}

pub fn noise_control<M: Clone + From<Asked> + 'static>(peer: &Peer) -> Option<Element<M>> {
    let buds = peer.buds.as_ref()?;
    let now = buds.mode?;

    let entries: Vec<Entry<M>> = buds
        .modes
        .iter()
        .map(|mode| Entry {
            means: setting(peer, HeadphoneControl::Mode(*mode)),
            icon: if *mode == now {
                Icon::Check
            } else {
                Icon::Blank
            },
            text: name_of_a_mode(*mode).to_owned(),
            about: String::new(),
            chords: Vec::new(),
            marked: None,
        })
        .collect();

    let drops = Setting::Drops {
        text: name_of_a_mode(now).to_owned(),
        drops: Drops::Menu(Rc::new(move || vec![entries.clone()])),
    };

    Some(Element::setting(words::listening_mode(), "", drops, None))
}

pub fn setting<M: From<Asked>>(peer: &Peer, control: HeadphoneControl) -> M {
    M::from(Asked::Hear(Box::new(peer.clone()), control))
}

pub fn about(charge: &Charge) -> String {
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

pub fn name_of(part: BudPart) -> &'static str {
    match part {
        BudPart::Left => words::bud_left(),
        BudPart::Right => words::bud_right(),
        BudPart::Case => words::bud_case(),
        BudPart::Whole => words::bud_whole(),
    }
}

pub fn name_of_a_mode(mode: ListeningMode) -> &'static str {
    match mode {
        ListeningMode::Off => common::off(),
        ListeningMode::NoiseCancellation => words::noise_cancellation(),
        ListeningMode::Transparency => words::transparency(),
        ListeningMode::Adaptive => words::adaptive(),
    }
}

#[cfg(test)]
mod tests {
    use vde_status::{
        BudPart, BudPlace, Buds, Charge, HeadphoneControl, ListeningMode, Peer, Sort::Headphones,
    };
    use vde_toolkit::{Drops, Element, Setting, widgets::Icon};

    use super::{about, charges_in_short, name_of, noise_control, rows_of};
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
            ..Buds::default()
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
    fn each_bud_and_the_case_say_how_full_they_are() {
        let told = [
            ("Left", "In ear", 90),
            ("Right", "In case · Charging", 85),
            ("Case", "", 60),
        ];
        let worn = worn();
        let charges = &worn.buds.as_ref().unwrap().charges;

        for (charge, (name, place, share)) in charges.iter().zip(told) {
            assert_eq!(
                (name_of(charge.part), &*about(charge), charge.share),
                (name, place, share)
            );
        }

        assert_eq!(
            charges_in_short(&worn).as_deref(),
            Some("Left 90 %, right 85 %, case 60 %")
        );
    }

    #[test]
    fn only_the_modes_that_are_offered_can_be_chosen_and_the_one_in_use_is_marked() {
        let expected = [
            (
                "Noise cancellation",
                ListeningMode::NoiseCancellation,
                false,
            ),
            ("Transparency", ListeningMode::Transparency, true),
        ];

        for parts in [rows_of(&worn()), vec![noise_control(&worn()).unwrap()]] {
            let mut settings = Vec::new();

            parts.iter().for_each(|part| inside(part, &mut settings));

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
                assert!(matches!(
                    &entry.means,
                    Asked::Hear(_, HeadphoneControl::Mode(of)) if *of == mode
                ));
            }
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
        assert!(noise_control::<Asked>(&silent).is_none());
        assert!(rows_of::<Asked>(&plain).is_empty());
    }
}
