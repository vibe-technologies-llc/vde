use crate::{
    Buds, Charge, Control, Controls, Error, LONGEST, Mode, Part, Place, Talk, stand_in::MadeUp,
};

const BATTERIES: [u8; 22] = [
    4, 0, 4, 0, 4, 0, 3, 2, 1, 0x64, 2, 1, 4, 1, 0x63, 1, 1, 8, 1, 0x11, 2, 1,
];

fn met(device: &mut MadeUp) -> Talk {
    let mut talk = Talk::default();

    talks(&mut talk, device, Talk::GREETING);
    talk
}

fn talks(talk: &mut Talk, device: &mut MadeUp, said: &[u8]) {
    let mut ahead = vec![said.to_vec()];

    while let Some(said) = ahead.pop() {
        for answer in device.hears(&said) {
            let next = talk.hear(&answer).unwrap();

            ahead.extend(next.iter().rev().map(|next| next.to_vec()));
        }
    }
}

fn place_of(buds: &Buds, part: Part) -> Option<Place> {
    buds.charges
        .iter()
        .find(|charge| charge.part == part)
        .and_then(|charge| charge.place)
}

fn random(seed: &mut u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed
}

fn is_sound(buds: &Buds) -> bool {
    let is_in_order = buds
        .charges
        .windows(2)
        .all(|pair| pair[0].part < pair[1].part);
    let is_a_share = buds.charges.iter().all(|charge| charge.share <= 100);

    let is_as_strong_as_it_may_be = buds
        .controls
        .adaptive_strength
        .is_none_or(|strength| strength <= 100);
    let is_through_a_mode = buds
        .controls
        .long_press
        .as_ref()
        .is_none_or(|modes| !modes.is_empty());

    is_in_order
        && is_a_share
        && is_as_strong_as_it_may_be
        && is_through_a_mode
        && buds.mode.is_none_or(|mode| buds.modes.contains(&mode))
}

#[test]
fn a_device_that_is_met_tells_its_batteries_its_ears_and_its_modes() {
    let buds = met(&mut MadeUp::in_both_ears()).buds();
    let bud = |part, share| Charge {
        part,
        share,
        is_charging: false,
        place: Some(Place::InEar),
    };

    assert_eq!(
        buds,
        Buds {
            charges: vec![
                bud(Part::Left, 90),
                bud(Part::Right, 85),
                Charge {
                    part: Part::Case,
                    share: 60,
                    is_charging: true,
                    place: None,
                },
            ],
            mode: Some(Mode::NoiseCancellation),
            modes: Mode::ALL.to_vec(),
            controls: MadeUp::in_both_ears().controls,
            is_speaking: false,
        }
    );
}

#[test]
fn the_packet_written_down_in_public_is_read_as_it_is_explained_there() {
    let mut talk = Talk::default();

    talk.hear(&BATTERIES).unwrap();

    let told: Vec<_> = talk
        .buds()
        .charges
        .iter()
        .map(|charge| (charge.part, charge.share, charge.is_charging))
        .collect();

    assert_eq!(
        told,
        [
            (Part::Left, 99, true),
            (Part::Right, 100, false),
            (Part::Case, 17, false)
        ]
    );
}

#[test]
fn a_device_that_does_not_answer_the_greeting_is_asked_all_the_same_and_only_once() {
    let mut talk = Talk::default();

    assert!(!talk.is_answered());
    assert_eq!(talk.hear_nothing().len(), 2);
    assert!(talk.is_answered());
    assert!(talk.hear_nothing().is_empty());
    assert!(talk.hear(&BATTERIES).unwrap().is_empty());
}

#[test]
fn a_bud_taken_out_is_told_for_the_side_that_leads() {
    let mut device = MadeUp::in_both_ears();

    let mut talk = met(&mut device);

    device.charges[1].place = Some(Place::OutOfEar);
    talk.hear(&device.tells_the_ears()).unwrap();

    assert_eq!(place_of(&talk.buds(), Part::Left), Some(Place::OutOfEar));
    assert_eq!(place_of(&talk.buds(), Part::Right), Some(Place::InEar));

    device.charges.swap(0, 1);
    talk.hear(&device.tells_the_batteries()).unwrap();
    talk.hear(&device.tells_the_ears()).unwrap();

    assert_eq!(place_of(&talk.buds(), Part::Left), Some(Place::OutOfEar));
    assert_eq!(place_of(&talk.buds(), Part::Right), Some(Place::InEar));
    assert_eq!(place_of(&talk.buds(), Part::Case), None);
}

#[test]
fn what_is_away_is_left_out_and_not_told_as_empty() {
    let mut device = MadeUp::in_both_ears();

    let mut talk = met(&mut device);

    device.charges.retain(|charge| charge.part != Part::Case);
    device.away.push(Part::Case);
    talk.hear(&device.tells_the_batteries()).unwrap();

    let parts: Vec<Part> = talk
        .buds()
        .charges
        .iter()
        .map(|charge| charge.part)
        .collect();

    assert_eq!(parts, [Part::Left, Part::Right]);
}

#[test]
fn a_mode_stands_where_it_is_wished_until_the_device_says_which_it_took() {
    let mut device = MadeUp::in_both_ears();

    let mut talk = met(&mut device);

    let wish = talk.wish(Control::Mode(Mode::Transparency)).unwrap();

    assert_eq!(wish.packet, [4, 0, 4, 0, 9, 0, 0x0d, 3, 0, 0, 0]);
    assert_eq!(talk.buds().mode, Some(Mode::Transparency));

    device.answers_with = Some(Mode::Off);
    talks(&mut talk, &mut device, &wish.packet);

    assert_eq!(talk.buds().mode, Some(Mode::Off));
}

#[test]
fn a_wish_without_an_answer_is_taken_back_and_never_a_later_one() {
    let mut talk = met(&mut MadeUp::in_both_ears());

    let first = talk.wish(Control::Mode(Mode::Transparency)).unwrap();
    let second = talk.wish(Control::Mode(Mode::Adaptive)).unwrap();

    talk.give_up(first.number);

    assert_eq!(talk.buds().mode, Some(Mode::Adaptive));

    talk.give_up(second.number);

    assert_eq!(talk.buds().mode, Some(Mode::NoiseCancellation));
}

#[test]
fn a_mode_that_is_forbidden_while_it_is_wished_stays_among_those_shown_until_the_answer() {
    let mut device = MadeUp::in_both_ears();

    let mut talk = met(&mut device);

    let wish = talk.wish(Control::Mode(Mode::Off)).unwrap();

    talk.hear(&[4, 0, 4, 0, 9, 0, 0x34, 2, 0, 0, 0]).unwrap();

    assert!(is_sound(&talk.buds()));
    assert!(talk.buds().modes.contains(&Mode::Off));

    talk.give_up(wish.number);

    assert!(!talk.buds().modes.contains(&Mode::Off));
}

#[test]
fn only_what_the_device_tells_of_is_offered() {
    let plain = MadeUp {
        mode: None,
        controls: Controls::default(),
        ..MadeUp::in_both_ears()
    };
    let without_adaptive = MadeUp {
        controls: Controls {
            off_allowed: Some(false),
            ..Controls::default()
        },
        ..MadeUp::in_both_ears()
    };
    let is_off = MadeUp {
        mode: Some(Mode::Off),
        ..without_adaptive.clone()
    };
    let offered = |mut device: MadeUp| met(&mut device).buds().modes;

    assert_eq!(offered(plain.clone()), []);
    assert_eq!(
        offered(without_adaptive),
        [Mode::NoiseCancellation, Mode::Transparency]
    );
    assert_eq!(
        offered(is_off),
        [Mode::Off, Mode::NoiseCancellation, Mode::Transparency]
    );
    assert_eq!(
        met(&mut plain.clone()).wish(Control::Mode(Mode::Off)),
        Err(Error::NotOffered { mode: Mode::Off })
    );
}

#[test]
fn a_packet_that_is_cut_off_or_too_long_is_refused_and_changes_nothing() {
    let device = MadeUp::in_both_ears();
    let mut packets = device.tells_all();

    packets.push(BATTERIES.to_vec());
    packets.push(device.tells_of_speaking(1));

    for packet in &packets {
        let needed = if packet[4] == 9 { 8 } else { packet.len() };

        for length in 0..needed {
            let mut talk = met(&mut device.clone());

            let before = talk.buds();
            let refused = talk.hear(&packet[..length]);

            assert!(
                matches!(refused, Err(Error::CutShort { length: of, .. }) if of == length),
                "{length} of {packet:?}"
            );
            assert_eq!(talk.buds(), before);
        }
    }

    let mut talk = Talk::default();
    let endless = [&[4, 0, 4, 0, 4, 0, 1][..], &[0; LONGEST]].concat();

    assert_eq!(
        talk.hear(&endless),
        Err(Error::TooLong {
            length: endless.len()
        })
    );
    assert_eq!(
        talk.hear(&[4, 0, 4, 0, 4, 0, 255, 2, 1, 50, 2, 1]),
        Err(Error::TooManyParts { count: 255 })
    );
    assert_eq!(talk.buds(), Buds::default());
}

#[test]
fn shares_places_modes_and_parts_nobody_knows_are_left_out() {
    let mut talk = Talk::default();

    talk.hear(&[
        4, 0, 4, 0, 4, 0, 3, 2, 1, 101, 2, 1, 0x40, 1, 50, 2, 1, 4, 1, 50, 9, 1,
    ])
    .unwrap();
    talk.hear(&[4, 0, 4, 0, 6, 0, 7, 9]).unwrap();
    talk.hear(&[4, 0, 4, 0, 9, 0, 0x0d, 200, 0, 0, 0]).unwrap();

    assert_eq!(
        talk.buds(),
        Buds {
            charges: vec![Charge {
                part: Part::Left,
                share: 50,
                is_charging: false,
                place: None
            }],
            mode: None,
            modes: Vec::new(),
            controls: Controls::default(),
            is_speaking: false,
        }
    );
}

#[test]
fn nothing_a_broken_device_sends_is_taken_for_more_than_it_is() {
    const ROUNDS: usize = 200_000;

    let device = MadeUp::in_both_ears();
    let mut whole = device.tells_all();

    whole.push(device.tells_of_speaking(1));
    whole.push(device.tells_of_speaking(8));

    let mut seed = 0x9e37_79b9_7f4a_7c15;
    let mut talk = Talk::default();

    for round in 0..ROUNDS {
        let mut packet = whole[random(&mut seed) as usize % whole.len()].clone();

        match random(&mut seed) % 4 {
            0 => {
                let length = random(&mut seed) as usize % (LONGEST + 64);

                packet = (0..length).map(|_| random(&mut seed) as u8).collect();
            }

            1 => packet.truncate(random(&mut seed) as usize % (packet.len() + 1)),

            2 => {
                for _ in 0..=random(&mut seed) % 4 {
                    let at = random(&mut seed) as usize % packet.len();

                    packet[at] = random(&mut seed) as u8;
                }
            }

            _ => {
                let more = random(&mut seed) as usize % 32;

                packet.extend((0..more).map(|_| random(&mut seed) as u8));
            }
        }

        let before = talk.buds();
        let is_refused = talk.hear(&packet).is_err();
        let after = talk.buds();

        assert!(is_sound(&after), "round {round}: {packet:?} gave {after:?}");
        assert!(!is_refused || before == after, "round {round}: {packet:?}");

        if let Some(mode) = Mode::of(random(&mut seed) as u8 % 8) {
            let wished = talk.wish(Control::Mode(mode));

            assert_eq!(wished.is_ok(), after.modes.contains(&mode));
            assert!(is_sound(&talk.buds()));
        }

        let identifier = random(&mut seed) as u8;
        let value = random(&mut seed) as u8;

        if let Some(control) = Control::read(identifier, value) {
            let _ = talk.wish(control);

            assert!(is_sound(&talk.buds()));
        }
    }
}

#[test]
fn each_setting_is_told_wished_and_taken_as_the_device_says() {
    let mut device = MadeUp::in_both_ears();

    let mut talk = met(&mut device);
    let wishes = [
        (Control::AdaptiveStrength(73), [0x2e, 73]),
        (Control::ConversationAwareness(true), [0x28, 1]),
        (Control::OneBudCancelling(true), [0x1b, 1]),
        (Control::OffAllowed(false), [0x34, 2]),
        (Control::AdaptingVolume(true), [0x26, 1]),
        (
            Control::LongPress(vec![Mode::NoiseCancellation, Mode::Adaptive]),
            [0x1a, 0x0a],
        ),
    ];

    for (control, [identifier, value]) in wishes {
        let wish = talk.wish(control.clone()).unwrap();

        assert_eq!(wish.packet, [4, 0, 4, 0, 9, 0, identifier, value, 0, 0, 0]);
        assert!(talk.buds().controls.all().contains(&control));

        talks(&mut talk, &mut device, &wish.packet);
        talk.give_up(wish.number);

        assert!(talk.buds().controls.all().contains(&control), "{control:?}");
    }

    assert_eq!(talk.buds().controls, device.controls);
}

#[test]
fn a_setting_nobody_answers_for_stays_as_wished_until_the_device_says_otherwise() {
    let mut talk = met(&mut MadeUp::in_both_ears());

    let weaker = talk.wish(Control::AdaptiveStrength(10)).unwrap();
    let stronger = talk.wish(Control::AdaptiveStrength(90)).unwrap();
    let aware = talk.wish(Control::ConversationAwareness(true)).unwrap();

    talk.give_up(weaker.number);

    assert_eq!(talk.buds().controls.adaptive_strength, Some(90));

    talk.give_up(stronger.number);
    talk.give_up(aware.number);

    assert_eq!(talk.buds().controls.adaptive_strength, Some(90));
    assert_eq!(talk.buds().controls.conversation_awareness, Some(true));

    talk.hear(&[4, 0, 4, 0, 9, 0, 0x28, 2, 0, 0, 0]).unwrap();

    assert_eq!(talk.buds().controls.conversation_awareness, Some(false));
}

#[test]
fn a_setting_the_device_does_not_tell_of_or_that_is_out_of_bounds_is_never_sent() {
    let mut plain = met(&mut MadeUp {
        controls: Controls::default(),
        ..MadeUp::in_both_ears()
    });
    let mut full = met(&mut MadeUp::in_both_ears());

    assert_eq!(
        plain.wish(Control::OneBudCancelling(true)),
        Err(Error::NotTold {
            control: Control::OneBudCancelling(true)
        })
    );
    assert_eq!(
        full.wish(Control::AdaptiveStrength(101)),
        Err(Error::TooStrong { strength: 101 })
    );
    assert_eq!(
        full.wish(Control::LongPress(vec![
            Mode::Transparency,
            Mode::Transparency
        ])),
        Err(Error::TooFewModes { count: 1 })
    );

    full.hear(&[4, 0, 4, 0, 9, 0, 0x34, 2, 0, 0, 0]).unwrap();

    assert_eq!(
        full.wish(Control::LongPress(vec![Mode::Off, Mode::Transparency])),
        Err(Error::NotOffered { mode: Mode::Off })
    );
}

#[test]
fn values_no_setting_has_change_nothing() {
    let mut talk = met(&mut MadeUp::in_both_ears());

    let before = talk.buds();

    for [identifier, value] in [
        [0x2e, 101],
        [0x28, 0],
        [0x28, 3],
        [0x1b, 9],
        [0x34, 0],
        [0x26, 255],
        [0x1a, 0],
        [0x1a, 0x1f],
        [0x55, 1],
    ] {
        talk.hear(&[4, 0, 4, 0, 9, 0, identifier, value, 0, 0, 0])
            .unwrap();
    }

    assert_eq!(talk.buds(), before);
}

#[test]
fn speaking_is_told_from_its_start_to_its_end_and_not_once_awareness_is_off() {
    let mut device = MadeUp::in_both_ears();

    let mut talk = met(&mut device);
    let says = |talk: &mut Talk, level| {
        talk.hear(&device.tells_of_speaking(level)).unwrap();
        talk.buds().is_speaking
    };

    for (level, is_speaking) in [
        (1, true),
        (4, true),
        (3, false),
        (2, true),
        (8, false),
        (2, true),
        (9, false),
        (1, true),
        (6, false),
    ] {
        assert_eq!(says(&mut talk, level), is_speaking, "{level}");
    }

    assert!(says(&mut talk, 1));

    talk.hear(&[4, 0, 4, 0, 9, 0, 0x28, 2, 0, 0, 0]).unwrap();

    assert!(!talk.buds().is_speaking);

    talk.hear(&[4, 0, 4, 0, 0x4b, 0, 9, 9, 9, 1]).unwrap();

    assert!(!talk.buds().is_speaking);
}
