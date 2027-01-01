use vde_core::Size;
use vde_stream::{Colours, Offer, Pixel};
use vde_wayland::{Light, ToCast};

use super::Negotiation;
use crate::looks::{offered, wanted};

const PQ: (Pixel, Colours) = (Pixel::Xrgb210, Colours::PQ);
const LINEAR: (Pixel, Colours) = (Pixel::RgbaF16, Colours::LINEAR);
const P3: (Pixel, Colours) = (Pixel::Xrgb210, Colours::P3);
const PLAIN: (Pixel, Colours) = (Pixel::Bgrx, Colours::SRGB);
const FILM: (Pixel, Colours) = (Pixel::Nv12, Colours::FILM);
const FILM_IN_PQ: (Pixel, Colours) = (Pixel::P010, Colours::FILM_IN_PQ);
const SEE_THROUGH: (Pixel, Colours) = (Pixel::Bgra, Colours::SRGB);

const NARROW: [(i32, i32); 3] = [(640_000, 330_000), (300_000, 600_000), (150_000, 60_000)];
const WIDE: [(i32, i32); 3] = [(680_000, 320_000), (265_000, 690_000), (150_000, 60_000)];

#[derive(Clone, Copy, Debug)]
enum Seen {
    Plain,
    Wide,
    Hdr,
    HdrAndWide,
}

const ALL: [Seen; 4] = [Seen::Plain, Seen::Wide, Seen::Hdr, Seen::HdrAndWide];

fn light(seen: Seen) -> Light {
    let (is_hdr, [red, green, blue]) = match seen {
        Seen::Plain => (false, NARROW),
        Seen::Wide => (false, WIDE),
        Seen::Hdr => (true, NARROW),
        Seen::HdrAndWide => (true, WIDE),
    };

    Light {
        is_hdr,
        white_nits: 203,
        brightest_nits: 1000,
        red,
        green,
        blue,
    }
}

fn offer_in(seen: Seen, held: Option<(Pixel, Colours)>, width: i32) -> Offer {
    offer_of(&ToCast::Screen("DP-1".to_owned()), seen, held, width)
}

fn offer_of(what: &ToCast, seen: Seen, held: Option<(Pixel, Colours)>, width: i32) -> Offer {
    Offer {
        size: Size { width, height: 1 },
        looks: offered(
            &wanted(Some(&light(seen)), matches!(what, ToCast::Window(_)), held),
            |_| (vec![1], true),
        ),
        at_most_a_second: 60,
    }
}

fn running(seen: Seen, agreed: (Pixel, Colours)) -> Negotiation {
    Negotiation::of(offer_in(seen, Some(agreed), 8))
}

fn kinds() -> [ToCast; 2] {
    [
        ToCast::Screen("DP-1".to_owned()),
        ToCast::Window("vde-3-7".to_owned()),
    ]
}

fn is_offered_anew(what: &ToCast, agreed: (Pixel, Colours), from: Seen, to: Seen) -> bool {
    let of = |seen| offer_of(what, seen, Some(agreed), 8);

    Negotiation::of(of(from)).takes(Some(agreed), of(to))
}

#[test]
fn an_agreement_in_pq_or_linear_light_is_never_reached_anew_for_a_change_of_light() {
    for what in kinds() {
        for agreed in [PQ, LINEAR] {
            for from in ALL {
                for to in ALL {
                    assert!(
                        !is_offered_anew(&what, agreed, from, to),
                        "{what:?} {agreed:?} {from:?} {to:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn an_agreement_in_p3_or_srgb_is_reached_anew_only_when_a_better_look_has_come() {
    let comes = [
        (
            P3,
            [
                [false, true, true, true],
                [false, false, true, true],
                [false, false, false, false],
                [false, false, false, false],
            ],
        ),
        (
            PLAIN,
            [
                [false, true, true, true],
                [false, false, true, true],
                [false, true, false, true],
                [false, false, false, false],
            ],
        ),
        (
            SEE_THROUGH,
            [
                [false, true, true, true],
                [false, false, true, true],
                [false, true, false, true],
                [false, false, false, false],
            ],
        ),
    ];

    for what in kinds() {
        for (agreed, expected) in comes {
            if agreed == SEE_THROUGH && matches!(what, ToCast::Screen(_)) {
                continue;
            }

            for (from, row) in ALL.into_iter().zip(expected) {
                for (to, is_anew) in ALL.into_iter().zip(row) {
                    assert_eq!(
                        is_offered_anew(&what, agreed, from, to),
                        is_anew,
                        "{what:?} {agreed:?} {from:?} {to:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn what_is_agreed_on_stays_among_what_is_offered_anew() {
    let mut negotiation = running(Seen::Wide, P3);

    let new = offer_in(Seen::Hdr, negotiation.held(Some(P3)), 8);

    assert!(negotiation.takes(Some(P3), new));
    assert!(negotiation.offered().look(P3.0, P3.1).is_some());
}

#[test]
fn a_picture_of_another_size_asks_for_an_agreement_whatever_was_agreed_on() {
    for agreed in [PQ, LINEAR, P3, PLAIN] {
        let mut negotiation = running(Seen::HdrAndWide, agreed);

        assert!(negotiation.takes(Some(agreed), offer_in(Seen::Plain, Some(agreed), 9)));
        assert!(negotiation.offered().look(agreed.0, agreed.1).is_some());
    }
}

#[test]
fn with_nothing_agreed_on_every_change_of_what_is_offered_is_told() {
    let mut negotiation = running(Seen::Plain, PLAIN);

    assert!(!negotiation.takes(None, offer_in(Seen::Plain, None, 8)));
    assert!(negotiation.takes(None, offer_in(Seen::Hdr, None, 8)));
    assert!(negotiation.takes(None, offer_in(Seen::Plain, None, 8)));
}

#[test]
fn changes_during_an_agreement_wait_for_it_to_stand_and_end_in_the_right_look() {
    let mut negotiation = running(Seen::Plain, PLAIN);
    let offer_of =
        |negotiation: &Negotiation, agreed, seen| offer_in(seen, negotiation.held(Some(agreed)), 8);

    let on = offer_of(&negotiation, PLAIN, Seen::Hdr);

    assert!(negotiation.takes(Some(PLAIN), on));
    assert!(negotiation.is_renewing());

    for seen in [Seen::Plain, Seen::Hdr] {
        let new = offer_of(&negotiation, PLAIN, seen);

        assert!(!negotiation.takes(Some(PLAIN), new), "{seen:?}");
    }

    negotiation.forgets_the_renewal();

    let after = offer_of(&negotiation, PQ, Seen::Hdr);

    assert!(!negotiation.takes(Some(PQ), after));
}

#[test]
fn a_better_look_that_came_during_an_agreement_is_offered_once_it_stands() {
    let mut negotiation = running(Seen::Plain, PLAIN);

    assert!(negotiation.takes(Some(PLAIN), offer_in(Seen::Wide, Some(PLAIN), 8)));
    assert!(!negotiation.takes(Some(PLAIN), offer_in(Seen::Hdr, Some(PLAIN), 8)));

    negotiation.forgets_the_renewal();

    assert!(!negotiation.takes(Some(LINEAR), offer_in(Seen::Hdr, Some(LINEAR), 8)));
    assert!(negotiation.takes(Some(P3), offer_in(Seen::Hdr, Some(P3), 8)));
}

#[test]
fn what_was_agreed_on_is_held_while_a_new_agreement_is_reached() {
    let mut negotiation = running(Seen::Wide, P3);

    negotiation.offers_anew(Some(P3), offer_in(Seen::Plain, Some(P3), 8));

    assert_eq!(negotiation.held(None), Some(P3));
    assert_eq!(negotiation.held(Some(PQ)), Some(P3));

    assert!(negotiation.takes(None, offer_in(Seen::Plain, negotiation.held(None), 9)));
    assert_eq!(negotiation.held(None), Some(P3));

    negotiation.forgets_the_renewal();

    assert_eq!(negotiation.held(None), None);
}

#[test]
fn a_window_agreed_on_in_srgb_is_reached_anew_for_a_better_look_and_keeps_its_alpha_offered() {
    let window = ToCast::Window("vde-3-7".to_owned());
    let of = |seen, agreed| offer_of(&window, seen, Some(agreed), 8);

    for agreed in [SEE_THROUGH, PLAIN] {
        let mut negotiation = Negotiation::of(of(Seen::Plain, agreed));

        assert!(negotiation.takes(Some(agreed), of(Seen::Hdr, agreed)));
        assert!(
            negotiation
                .offered()
                .look(SEE_THROUGH.0, SEE_THROUGH.1)
                .is_some()
        );

        negotiation.forgets_the_renewal();

        assert!(!negotiation.takes(Some(agreed), of(Seen::Plain, agreed)));
    }
}

#[test]
fn a_film_in_pq_goes_on_whatever_the_light_becomes() {
    for what in kinds() {
        for from in ALL {
            for to in ALL {
                assert!(
                    !is_offered_anew(&what, FILM_IN_PQ, from, to),
                    "{what:?} {from:?} {to:?}"
                );
            }
        }
    }
}

#[test]
fn a_plain_film_is_offered_anew_once_a_better_look_has_come_and_stays_offered() {
    for what in kinds() {
        assert!(is_offered_anew(&what, FILM, Seen::Plain, Seen::Hdr));
        assert!(!is_offered_anew(&what, FILM, Seen::Hdr, Seen::Plain));
        assert!(!is_offered_anew(&what, FILM, Seen::Plain, Seen::Plain));
    }

    let on = offer_in(Seen::Hdr, Some(FILM), 8);

    assert!(on.look(FILM.0, FILM.1).is_some());
    assert!(on.look(FILM_IN_PQ.0, FILM_IN_PQ.1).is_some());
}

#[test]
fn a_film_for_encoders_that_comes_never_disturbs_who_takes_rgb() {
    let mut without = offer_in(Seen::Plain, Some(PLAIN), 8);

    without.looks.retain(|look| !look.pixel.is_in_yuv());

    let with = offer_in(Seen::Plain, Some(PLAIN), 8);

    assert_ne!(without, with);
    assert!(!Negotiation::of(without).takes(Some(PLAIN), with));
}
