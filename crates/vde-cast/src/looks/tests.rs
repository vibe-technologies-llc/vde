use vde_core::{DmaBuf, Size};
use vde_stream::{Colours, Look, Nits, Offer, Pixel};
use vde_wayland::{Depth, Gamut, Light, Writing};

use super::{depth_of, film_of, nits_of, offered, wanted, without_films, without_the_gpu, writing};

const SRGB_MEASURED: [(i32, i32); 3] = [(648_500, 334_900), (309_500, 615_200), (150_500, 57_200)];
const DISPLAY_P3: [(i32, i32); 3] = [(680_000, 320_000), (265_000, 690_000), (150_000, 60_000)];
const BT2020: [(i32, i32); 3] = [(708_000, 292_000), (170_000, 797_000), (131_000, 46_000)];

fn light(is_hdr: bool, [red, green, blue]: [(i32, i32); 3]) -> Light {
    Light {
        is_hdr,
        white_nits: 203,
        brightest_nits: 1000,
        red,
        green,
        blue,
    }
}

const PQ: (Pixel, Colours) = (Pixel::Xrgb210, Colours::PQ);
const LINEAR: (Pixel, Colours) = (Pixel::RgbaF16, Colours::LINEAR);
const P3: (Pixel, Colours) = (Pixel::Xrgb210, Colours::P3);
const PLAIN: (Pixel, Colours) = (Pixel::Bgrx, Colours::SRGB);
const FILM: (Pixel, Colours) = (Pixel::Nv12, Colours::FILM);
const FILM_IN_PQ: (Pixel, Colours) = (Pixel::P010, Colours::FILM_IN_PQ);
const SEE_THROUGH: (Pixel, Colours) = (Pixel::Bgra, Colours::SRGB);
const SCREEN: bool = false;
const WINDOW: bool = true;

#[test]
fn a_screen_of_srgb_is_offered_in_srgb_and_as_a_film_of_it_alone() {
    let srgb = light(false, SRGB_MEASURED);

    assert_eq!(wanted(Some(&srgb), SCREEN, None), [FILM, PLAIN]);
}

#[test]
fn a_wide_screen_without_hdr_is_offered_in_linear_light_and_p3_before_srgb() {
    for corners in [DISPLAY_P3, BT2020] {
        assert_eq!(
            wanted(Some(&light(false, corners)), SCREEN, None),
            [LINEAR, P3, FILM, PLAIN]
        );
    }
}

#[test]
fn a_screen_that_shows_hdr_is_offered_in_pq_first() {
    assert_eq!(
        wanted(Some(&light(true, BT2020)), SCREEN, None),
        [PQ, LINEAR, P3, FILM_IN_PQ, PLAIN]
    );
    assert_eq!(
        wanted(Some(&light(true, SRGB_MEASURED)), SCREEN, None),
        [PQ, LINEAR, FILM_IN_PQ, PLAIN]
    );
}

#[test]
fn a_compositor_that_tells_no_light_is_offered_as_a_screen_of_srgb() {
    assert_eq!(wanted(None, SCREEN, None), [FILM, PLAIN]);
}

#[test]
fn a_look_is_offered_only_when_the_session_offers_its_pixels_somewhere() {
    let all = wanted(Some(&light(true, BT2020)), SCREEN, None);
    let looks = offered(&all, |pixel| match pixel {
        Pixel::Bgrx | Pixel::Bgra => (vec![7], true),
        Pixel::Xrgb210 => (vec![9], false),
        Pixel::RgbaF16 | Pixel::Nv12 | Pixel::P010 => (Vec::new(), false),
    });
    let look = |(pixel, colours), modifiers: &[u64], is_in_memory| Look {
        pixel,
        colours,
        modifiers: modifiers.to_vec(),
        is_in_memory,
    };

    assert_eq!(
        looks,
        [
            look(PQ, &[9], false),
            look(P3, &[9], false),
            look(PLAIN, &[7], true),
        ]
    );
}

#[test]
fn the_colours_agreed_on_are_those_the_compositor_is_told_to_write() {
    let light = light(true, BT2020);

    assert_eq!(
        writing(Colours::PQ, &light),
        Writing::Pq {
            white_nits: 203,
            brightest_nits: 1000,
        }
    );
    assert_eq!(
        writing(Colours::LINEAR, &light),
        Writing::Linear(Gamut::Bt2020)
    );
    assert_eq!(
        writing(Colours::P3, &light),
        Writing::Srgb(Gamut::DisplayP3)
    );
    assert_eq!(writing(Colours::SRGB, &light), Writing::Srgb(Gamut::Bt709));
    assert_eq!(writing(Colours::FILM, &light), Writing::Srgb(Gamut::Bt709));
    assert_eq!(
        writing(Colours::FILM_IN_PQ, &light),
        writing(Colours::PQ, &light)
    );
}

#[test]
fn nits_the_compositor_would_refuse_are_brought_within_bounds() {
    let of = |white_nits, brightest_nits| {
        nits_of(&Light {
            white_nits,
            brightest_nits,
            ..Light::default()
        })
    };
    let nits = |white, brightest| Nits { white, brightest };

    assert_eq!(of(0, 0), nits(1, 1));
    assert_eq!(of(400, 100), nits(400, 400));
    assert_eq!(of(20_000, 50_000), nits(10_000, 10_000));
    assert_eq!(of(203, 1000), nits(203, 1000));
}

#[test]
fn the_look_agreed_on_stays_at_its_place_where_a_new_film_would_not_be_offered_it() {
    let srgb = light(false, SRGB_MEASURED);
    let hdr = light(true, SRGB_MEASURED);

    assert_eq!(wanted(Some(&srgb), SCREEN, Some(PQ)), [PQ, FILM, PLAIN]);
    assert_eq!(
        wanted(Some(&srgb), SCREEN, Some(LINEAR)),
        [LINEAR, FILM, PLAIN]
    );
    assert_eq!(wanted(Some(&srgb), SCREEN, Some(P3)), [P3, FILM, PLAIN]);
    assert_eq!(
        wanted(Some(&hdr), SCREEN, Some(P3)),
        [PQ, LINEAR, P3, FILM_IN_PQ, PLAIN]
    );
    assert_eq!(
        wanted(Some(&hdr), SCREEN, Some(PLAIN)),
        [PQ, LINEAR, FILM_IN_PQ, PLAIN]
    );
    assert_eq!(wanted(None, SCREEN, Some(P3)), [P3, FILM, PLAIN]);
}

#[test]
fn a_window_is_offered_with_its_alpha_right_before_without_and_after_films() {
    let srgb = light(false, SRGB_MEASURED);
    let hdr = light(true, BT2020);

    assert_eq!(
        wanted(Some(&srgb), WINDOW, None),
        [FILM, SEE_THROUGH, PLAIN]
    );
    assert_eq!(
        wanted(Some(&hdr), WINDOW, None),
        [PQ, LINEAR, P3, FILM_IN_PQ, SEE_THROUGH, PLAIN]
    );
    assert_eq!(wanted(None, WINDOW, None), [FILM, SEE_THROUGH, PLAIN]);
    assert_eq!(
        wanted(Some(&srgb), WINDOW, Some(PQ)),
        [PQ, FILM, SEE_THROUGH, PLAIN]
    );
}

#[test]
fn a_screen_is_never_offered_with_alpha() {
    for is_hdr in [false, true] {
        for corners in [SRGB_MEASURED, DISPLAY_P3, BT2020] {
            let looks = wanted(Some(&light(is_hdr, corners)), SCREEN, None);

            assert!(!looks.contains(&SEE_THROUGH), "{looks:?}");
        }
    }
}

#[test]
fn a_film_in_pq_is_offered_only_while_hdr_is_shown_and_a_plain_one_only_otherwise() {
    for corners in [SRGB_MEASURED, DISPLAY_P3, BT2020] {
        for (is_hdr, there, missing) in [(true, FILM_IN_PQ, FILM), (false, FILM, FILM_IN_PQ)] {
            let light = light(is_hdr, corners);
            let looks = wanted(Some(&light), SCREEN, None);
            let held = wanted(Some(&light), SCREEN, Some(missing));

            assert!(looks.contains(&there) && !looks.contains(&missing));
            assert!(held.contains(&there) && held.contains(&missing));
        }
    }
}

#[test]
fn a_film_is_made_from_a_picture_of_no_fewer_bits() {
    assert_eq!(depth_of(Pixel::Nv12), Depth::Eight);
    assert_eq!(depth_of(Pixel::P010), Depth::Ten);
    assert_eq!(film_of(Pixel::Nv12), Some(DmaBuf::NV12));
    assert_eq!(film_of(Pixel::P010), Some(DmaBuf::P010));

    for pixel in [Pixel::Bgrx, Pixel::Bgra, Pixel::Xrgb210, Pixel::RgbaF16] {
        assert_eq!(film_of(pixel), None);
    }
}

#[test]
fn a_gpu_that_makes_no_films_still_lends_its_pictures_in_rgb() {
    let all = wanted(Some(&light(true, BT2020)), SCREEN, None);
    let offer = Offer {
        size: Size {
            width: 8,
            height: 8,
        },
        looks: offered(&all, |pixel| (vec![7], !pixel.is_in_yuv())),
        at_most_a_second: 60,
    };
    let of = |offer: &Offer| -> Vec<_> {
        offer
            .looks
            .iter()
            .map(|look| ((look.pixel, look.colours), look.modifiers.len()))
            .collect()
    };

    assert_eq!(
        of(&without_films(&offer)),
        [PQ, LINEAR, P3, PLAIN].map(|look| (look, 1))
    );
    assert_eq!(
        of(&without_the_gpu(&offer)),
        [PQ, LINEAR, P3, PLAIN].map(|look| (look, 0))
    );
}
