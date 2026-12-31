use vde_core::{Rect, Rgba, Size};

use crate::{Blurred, Framed, Item, Quad, Round, Scene, Sketched};

const WINDOW: Rect = Rect::new(100, 100, 200, 100);
const SCREEN: Size = Size {
    width: 1000,
    height: 1000,
};

fn quad(area: Rect) -> Quad {
    Quad {
        area,
        colour: Rgba::opaque(1, 2, 3),
        corner: 0,
    }
}

fn round(corner: f32, opacity: f32, [x, y, width, height]: [f32; 4]) -> Option<Round> {
    Some(Round {
        window: vde_widgets::Rect::new(x, y, width, height),
        corner,
        opacity,
    })
}

fn blurred(area: Rect) -> Blurred {
    Blurred {
        area,
        around: area,
        shape: 0,
        spread: 16.0,
        grain: 0.0,
        opacity: 1.0,
    }
}

fn kept(build: impl FnOnce(&mut Scene)) -> Vec<Rect> {
    let mut scene = Scene::default();

    build(&mut scene);
    scene.leave_out_what_is_hidden(SCREEN);
    scene
        .items()
        .iter()
        .filter_map(|item| match item {
            Item::Quad(quad) => Some(quad.area),
            Item::Blurred(blurred) => Some(blurred.area),
            _ => None,
        })
        .collect()
}

fn is_left_out_under(below: Rect, cover: Quad) -> bool {
    let above = cover.area;

    kept(|scene| {
        scene.quad(quad(below));
        scene.quad(cover);
    }) == [above]
}

#[test]
fn what_lies_wholly_behind_an_opaque_thing_is_left_out() {
    assert!(is_left_out_under(WINDOW, quad(WINDOW)));
    assert!(is_left_out_under(Rect::new(150, 120, 10, 10), quad(WINDOW)));
}

#[test]
fn what_is_only_half_behind_stays() {
    assert!(!is_left_out_under(
        Rect::new(50, 120, 100, 10),
        quad(WINDOW)
    ));
    assert!(!is_left_out_under(
        Rect::new(99, 100, 200, 100),
        quad(WINDOW)
    ));
}

#[test]
fn what_lies_beside_the_screen_is_left_out_and_what_reaches_onto_it_stays() {
    let beside = [
        Rect::new(-200, 100, 200, 100),
        Rect::new(1000, 100, 200, 100),
        Rect::new(100, -100, 200, 100),
        Rect::new(100, 1000, 200, 100),
    ];
    let onto = [
        Rect::new(-199, 100, 200, 100),
        Rect::new(999, 100, 200, 100),
        Rect::new(100, -99, 200, 100),
        Rect::new(100, 999, 200, 100),
    ];

    let all = kept(|scene| {
        for area in beside.into_iter().chain(onto) {
            scene.quad(quad(area));
        }

        scene.blurred(blurred(beside[0]));
    });

    assert_eq!(all, onto);
}

#[test]
fn what_two_things_hide_only_together_stays() {
    let below = quad(Rect::new(0, 0, 20, 10));
    let left = quad(Rect::new(0, 0, 10, 10));
    let right = quad(Rect::new(10, 0, 10, 10));

    let all = kept(|scene| {
        scene.quad(below.clone());
        scene.quad(left.clone());
        scene.quad(right.clone());
    });

    assert_eq!(all, [below.area, left.area, right.area]);
}

#[test]
fn what_is_seen_through_or_has_corners_of_its_own_hides_nothing() {
    let see_through = Quad {
        colour: Rgba {
            alpha: 254,
            ..quad(WINDOW).colour
        },
        ..quad(WINDOW)
    };
    let cornered = Quad {
        corner: 1,
        ..quad(WINDOW)
    };

    assert!(!is_left_out_under(Rect::new(150, 120, 10, 10), see_through));
    assert!(!is_left_out_under(Rect::new(150, 120, 10, 10), cornered));
}

fn is_left_out_under_a_round_one(below: Rect, round: Option<Round>) -> bool {
    kept(|scene| {
        scene.quad(quad(below));
        scene.round(round);
        scene.quad(quad(WINDOW));
    }) == [WINDOW]
}

#[test]
fn a_rounded_window_hides_only_what_lies_clear_of_its_corners() {
    let cut = round(10.0, 1.0, [100.0, 100.0, 200.0, 100.0]);

    assert!(is_left_out_under_a_round_one(
        Rect::new(110, 101, 180, 98),
        cut
    ));
    assert!(is_left_out_under_a_round_one(
        Rect::new(101, 110, 198, 80),
        cut
    ));
    assert!(!is_left_out_under_a_round_one(
        Rect::new(105, 105, 10, 10),
        cut
    ));
    assert!(!is_left_out_under_a_round_one(WINDOW, cut));
}

#[test]
fn a_fading_window_hides_nothing_and_one_without_corners_hides_all_of_itself() {
    let fading = round(0.0, 0.9, [100.0, 100.0, 200.0, 100.0]);
    let sharp = round(0.0, 1.0, [100.0, 100.0, 200.0, 100.0]);
    let too_round = round(60.0, 1.0, [100.0, 100.0, 200.0, 100.0]);

    assert!(!is_left_out_under_a_round_one(WINDOW, fading));
    assert!(is_left_out_under_a_round_one(WINDOW, sharp));
    assert!(!is_left_out_under_a_round_one(
        Rect::new(195, 145, 10, 10),
        too_round
    ));
}

#[test]
fn a_window_with_edges_between_pixels_hides_only_whole_pixels() {
    let cut = round(4.0, 1.0, [100.5, 100.5, 199.0, 99.0]);

    assert!(is_left_out_under_a_round_one(
        Rect::new(105, 101, 190, 98),
        cut
    ));
    assert!(!is_left_out_under_a_round_one(
        Rect::new(105, 100, 190, 98),
        cut
    ));
    assert!(!is_left_out_under_a_round_one(
        Rect::new(104, 101, 190, 98),
        cut
    ));
}

#[test]
fn what_is_kept_within_a_place_hides_and_is_seen_only_there() {
    let place = Rect::new(100, 100, 100, 100);
    let hidden = |below: Rect, within_below: bool| {
        kept(|scene| {
            if within_below {
                scene.within(Some(place));
            }

            scene.quad(quad(below));
            scene.within(Some(place));
            scene.quad(quad(WINDOW));
        })
        .len()
            == 1
    };

    assert!(hidden(Rect::new(110, 110, 10, 10), false));
    assert!(!hidden(Rect::new(250, 110, 10, 10), false));
    assert!(hidden(WINDOW, true));
}

#[test]
fn what_a_blur_reads_stays_unless_something_hides_it_from_the_blur() {
    let below = Rect::new(150, 150, 10, 10);
    let glass = Rect::new(170, 150, 20, 20);
    let cover = Rect::new(0, 0, 400, 400);

    let covered_above_the_blur = kept(|scene| {
        scene.quad(quad(below));
        scene.blurred(blurred(glass));
        scene.quad(quad(Rect::new(140, 140, 25, 25)));
    });
    let covered_under_the_blur = kept(|scene| {
        scene.quad(quad(below));
        scene.quad(quad(cover));
        scene.blurred(blurred(glass));
    });

    assert_eq!(covered_above_the_blur[0], below);
    assert_eq!(covered_under_the_blur, [cover, glass]);
}

#[test]
fn what_lies_past_the_reach_of_a_blur_is_left_out_under_a_cover_above_it() {
    let far = Rect::new(10, 10, 10, 10);
    let cover = Rect::new(0, 0, 40, 40);

    let all = kept(|scene| {
        scene.quad(quad(far));
        scene.blurred(blurred(Rect::new(300, 300, 20, 20)));
        scene.quad(quad(cover));
    });

    assert_eq!(all, [Rect::new(300, 300, 20, 20), cover]);
}

#[test]
fn a_blur_that_cannot_be_seen_reads_nothing() {
    let below = Rect::new(150, 150, 10, 10);
    let cover = Rect::new(0, 0, 400, 400);

    let all = kept(|scene| {
        scene.quad(quad(below));
        scene.blurred(blurred(Rect::new(170, 150, 20, 20)));
        scene.quad(quad(cover));
    });

    assert_eq!(all, [cover]);
}

#[test]
fn what_a_blur_under_another_reads_stays_too() {
    let below = Rect::new(100, 100, 10, 10);
    let low = Rect::new(150, 100, 20, 20);
    let high = Rect::new(200, 100, 20, 20);
    let cover = Rect::new(90, 90, 30, 30);

    let all = kept(|scene| {
        scene.quad(quad(below));
        scene.blurred(blurred(low));
        scene.quad(quad(cover));
        scene.blurred(blurred(high));
    });

    assert_eq!(all, [below, low, cover, high]);
}

#[test]
fn what_is_kept_within_a_place_reaches_further_for_a_blur() {
    let below = Rect::new(8, 8, 8, 8);
    let cover = Rect::new(0, 0, 10, 40);
    let place = Rect::new(9, 9, 1, 1);

    let under = |glass: Option<Rect>| {
        kept(|scene| {
            scene.within(Some(place));
            scene.quad(quad(below));
            scene.within(None);
            scene.quad(quad(cover));

            if let Some(glass) = glass {
                scene.blurred(blurred(glass));
            }
        })
        .contains(&below)
    };

    assert!(!under(None));
    assert!(under(Some(Rect::new(30, 8, 4, 4))));
}

fn sketched() -> Sketched {
    Sketched {
        shapes: vec![vde_widgets::Shape::Fill {
            rect: vde_widgets::Rect::new(0.0, 0.0, 1.0, 1.0),
            tint: vde_widgets::Tint::solid(vde_core::Rgb::new(0, 0, 0)),
            radius: 0.0,
        }],
        from: (110.0, 110.0),
        scale: 1.0,
        stretched: (1.0, 1.0),
    }
}

#[test]
fn what_comes_after_the_bar_of_a_window_is_not_kept_within_that_bar() {
    let bar = Rect::new(100, 80, 200, 20);
    let list = Rect::new(400, 300, 200, 100);
    let picture = Rect::new(410, 310, 50, 50);

    let all = kept(|scene| {
        scene.quad(quad(WINDOW));
        scene.within(Some(bar));
        scene.sketched(sketched());
        scene.quad(quad(list));
        scene.quad(quad(picture));
    });

    assert_eq!(all, [WINDOW, list, picture]);
}

#[test]
fn what_is_not_known_to_reach_a_certain_way_stays() {
    let mut scene = Scene::default();

    scene.sketched(sketched());
    scene.quad(quad(WINDOW));
    scene.leave_out_what_is_hidden(SCREEN);

    assert_eq!(scene.items().len(), 2);
}

#[test]
fn a_shadow_is_left_out_only_when_all_of_it_is_hidden() {
    let shadows_under = |cover: Rect| {
        let mut scene = Scene::default();

        scene.round(round(0.0, 1.0, [100.0, 100.0, 200.0, 100.0]));
        scene.shadow(10.0);
        scene.round(None);
        scene.quad(quad(cover));
        scene.leave_out_what_is_hidden(SCREEN);
        scene
            .items()
            .iter()
            .filter(|item| matches!(item, Item::Shadow(_)))
            .count()
    };

    assert_eq!(shadows_under(Rect::new(90, 92, 220, 120)), 0);
    assert_eq!(shadows_under(WINDOW), 1);
}

#[test]
fn a_scene_cut_round_as_a_whole_is_left_as_it_is() {
    let mut scene = Scene::default();

    scene.framed = Some(Framed {
        window: vde_widgets::Rect::new(0.0, 0.0, 400.0, 400.0),
        corner: 12.0,
        shadow: 0.0,
    });
    scene.quad(quad(WINDOW));
    scene.quad(quad(WINDOW));
    scene.leave_out_what_is_hidden(SCREEN);

    assert_eq!(scene.items().len(), 2);
}
