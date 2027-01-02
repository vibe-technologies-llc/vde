use std::{ops::Range, time::Duration};

use vde_config::{Comes, Easing, Motion, Movement};
use vde_core::{Edge, Point, Rect, Size};
use vde_protocol::client::{
    vde_shell_surface_v1::Hiding,
    vde_shell_v1::{self, VdeShellV1},
};
use vde_wm::{Placement, Tile, Window, WindowId};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::Layer, zwlr_layer_surface_v1::Anchor,
};

use super::{Desk, Guest, LEFT, Menu, Pane, Program, Stale, locking::Locker, parts, screen};
use crate::shell::{
    Fill, Laid, Shell, Subject,
    moving::Goal,
    styles::{self, Case, Passage, Stand},
};

const HALF_WAY: Duration = Duration::from_millis(50);
const AT_REST: Duration = Duration::from_secs(2);
const RESTED: Duration = Duration::from_millis(100);
const WHOLE: Rect = Rect::new(0, 0, 1000, 800);
const LEAF: Size = Size {
    width: 300,
    height: 200,
};
pub(super) const STYLES: [Movement; 5] = [
    Movement::Flow,
    Movement::Hinge,
    Movement::Depth,
    Movement::Calm,
    Movement::Custom,
];

impl Desk {
    pub fn moving() -> Self {
        Self::moving_as(Movement::Flow)
    }

    pub(super) fn moving_as(style: Movement) -> Self {
        let mut desk = Self::new();

        desk.shell.moves_as(Motion {
            style,
            ..Motion::default()
        });
        desk.at(Duration::ZERO);
        desk
    }

    fn moving_as_chosen(motion: Motion) -> Self {
        let mut desk = Self::new();

        desk.shell.moves_as(Motion {
            style: Movement::Custom,
            ..motion
        });
        desk.at(Duration::ZERO);
        desk
    }

    pub fn at(&mut self, now: Duration) -> Stale {
        self.shell.time_is(now);
        self.shell.was_stale(now)
    }

    pub(super) fn opacities(&self) -> Vec<f32> {
        self.shell
            .laid(Subject::AllAsItMoves)
            .into_iter()
            .filter_map(|laid| match laid {
                Laid::Picture(placed) => Some(placed.opacity),
                Laid::Plate(_) => None,
            })
            .collect()
    }
}

#[test]
fn a_window_grows_as_it_opens_and_is_clicked_where_it_will_be() {
    let mut desk = Desk::moving();

    let mut program = desk.enter();

    program.opened(&mut desk, 400, 300);
    desk.at(Duration::ZERO);

    let area = desk.areas()[0];

    desk.at(HALF_WAY / 2);

    assert!(desk.opacities()[0] < 1.0);

    assert!(desk.at(HALF_WAY).is_on("DP-1"));
    assert!(desk.pictures()[0].size.width < area.size.width);
    assert_eq!(desk.areas(), [area]);

    assert!(desk.at(AT_REST).is_on("DP-1"));
    assert_eq!(desk.pictures(), [area]);
    assert_eq!(desk.opacities(), [1.0]);
    assert_eq!(desk.at(AT_REST * 2), Stale::Nowhere);
}

#[test]
fn what_closes_is_seen_and_its_picture_kept_until_it_is_gone() {
    let mut desk = Desk::moving();

    let mut program = desk.enter();

    program.opened(&mut desk, 400, 300);
    desk.at(Duration::ZERO);
    desk.at(AT_REST);
    drop(program);

    let mut other = desk.enter();

    desk.talk(&mut other);

    assert_eq!(desk.areas(), []);
    assert_eq!(desk.shell.forgotten(), []);

    desk.at(AT_REST);
    desk.at(AT_REST + HALF_WAY);

    assert_eq!(desk.pictures().len(), 1);
    assert_eq!(desk.shell.forgotten(), []);

    desk.at(AT_REST * 2);

    assert_eq!(desk.pictures(), []);
    assert_eq!(desk.shell.forgotten().len(), 1);
}

#[test]
fn what_closes_may_go_otherwise_than_it_came() {
    let opened_and_closed = |motion: Motion| {
        let mut desk = Desk::moving_as_chosen(motion);

        let mut program = desk.enter();

        program.opened(&mut desk, 400, 300);
        desk.at(Duration::ZERO);
        desk.at(HALF_WAY);

        let opens_by_moving = desk.opacities()[0] < 1.0;

        desk.at(AT_REST);
        drop(program);

        let mut other = desk.enter();

        desk.talk(&mut other);
        desk.at(AT_REST);

        let is_seen_after = |desk: &mut Desk, millis| {
            desk.at(AT_REST + Duration::from_millis(millis));
            !desk.pictures().is_empty()
        };

        (
            opens_by_moving,
            is_seen_after(&mut desk, 20),
            is_seen_after(&mut desk, 400),
            is_seen_after(&mut desk, 700),
        )
    };

    assert_eq!(
        opened_and_closed(Motion::default()),
        (true, true, false, false)
    );
    assert_eq!(
        opened_and_closed(Motion {
            windows_close: Some(Comes::AtOnce),
            ..Motion::default()
        }),
        (true, false, false, false)
    );
    assert_eq!(
        opened_and_closed(Motion {
            windows_close: Some(Comes::Fading),
            windows_close_last: Some(600),
            ..Motion::default()
        }),
        (true, true, true, false)
    );
}

#[test]
fn a_window_opens_along_the_curve_that_was_chosen() {
    let wide_after = |curve: Easing, millis| {
        let mut desk = Desk::moving_as_chosen(Motion {
            windows_last: 400,
            windows_curve: curve,
            ..Motion::default()
        });

        let mut program = desk.enter();

        program.opened(&mut desk, 400, 300);
        desk.at(Duration::ZERO);
        desk.at(Duration::from_millis(millis));
        desk.pictures()[0].size.width
    };
    let whole = wide_after(Easing::Linear, 1000);

    for curve in [Easing::EaseOut, Easing::EaseInAndOut, Easing::Bounce] {
        assert_eq!(wide_after(curve, 1000), whole, "{curve:?}");
    }

    assert!(wide_after(Easing::EaseInAndOut, 100) < wide_after(Easing::Linear, 100));
    assert!(wide_after(Easing::Linear, 100) < wide_after(Easing::EaseOut, 100));
    assert!(wide_after(Easing::EaseOut, 255) <= whole);
    assert!(wide_after(Easing::Bounce, 255) > whole);
}

#[test]
fn a_picture_of_the_screen_leaves_out_what_is_only_still_going() {
    let mut desk = Desk::moving();

    let mut program = desk.enter();

    program.opened(&mut desk, 400, 300);
    desk.at(Duration::ZERO);
    desk.at(AT_REST);
    drop(program);

    let mut other = desk.enter();

    desk.talk(&mut other);
    desk.at(AT_REST);
    desk.at(AT_REST + HALF_WAY);

    assert_eq!(desk.shell.laid(Subject::AllAsItMoves).len(), 1);
    assert!(desk.shell.laid(Subject::AllAtRest).is_empty());
}

#[test]
fn a_window_glides_to_the_size_it_is_given() {
    let mut desk = Desk::moving();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 400, 300);

    desk.at(Duration::ZERO);
    desk.at(AT_REST);

    let before = desk.areas()[0];

    pane.toplevel.set_maximized();
    desk.talk(&mut program);
    program.show(&pane, 1000, 800);
    desk.talk(&mut program);
    desk.at(AT_REST);
    desk.at(AT_REST + HALF_WAY);

    let half_way = desk.pictures()[0].size.width;

    assert!(before.size.width < half_way && half_way < 1000);

    desk.at(AT_REST * 2);

    assert_eq!(desk.pictures(), [Rect::new(0, 0, 1000, 800)]);
}

fn that_stops_filling(desk: &mut Desk, program: &mut Program) -> Pane {
    let pane = program.opened(desk, 400, 300);

    pane.toplevel.set_fullscreen(None);
    desk.talk(program);
    program.show(&pane, WHOLE.size.width, WHOLE.size.height);
    desk.talk(program);
    desk.at(Duration::ZERO);
    desk.at(AT_REST);
    pane.toplevel.unset_fullscreen();
    desk.talk(program);
    program.accept(&pane);
    desk.talk(program);
    desk.at(AT_REST + HALF_WAY);
    pane
}

#[test]
fn a_window_that_closes_as_it_stops_filling_the_screen_goes_about_the_middle_of_it() {
    let mut desk = Desk::moving();

    let mut program = desk.enter();

    let _pane = that_stops_filling(&mut desk, &mut program);

    assert_eq!(desk.pictures(), [WHOLE]);

    drop(program);

    let mut other = desk.enter();

    desk.talk(&mut other);
    desk.at(AT_REST + HALF_WAY);
    desk.at(AT_REST + HALF_WAY * 2);

    let going = desk.pictures()[0];
    let left = going.origin.x;
    let right = WHOLE.right() - going.right();

    assert!(going.size.width > 800);
    assert!((left - right).abs() <= 1);
}

#[test]
fn a_window_that_stops_filling_the_screen_glides_once_it_draws_itself_smaller() {
    let mut desk = Desk::moving();

    let mut program = desk.enter();

    let pane = that_stops_filling(&mut desk, &mut program);

    program.show(&pane, 400, 300);
    desk.talk(&mut program);
    desk.at(AT_REST + HALF_WAY);
    desk.at(AT_REST + HALF_WAY * 2);

    let half_way = desk.pictures()[0].size.width;

    assert!(400 < half_way && half_way < WHOLE.size.width);

    desk.at(AT_REST * 2);

    assert_eq!(desk.pictures()[0].size.width, 400);
}

#[test]
fn a_window_is_not_stretched_over_the_screen_before_it_drew_itself_to_fill_it() {
    let mut desk = Desk::moving();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 400, 300);

    desk.at(Duration::ZERO);
    desk.at(AT_REST);

    let before = desk.pictures();

    pane.toplevel.set_fullscreen(None);
    desk.talk(&mut program);
    desk.at(AT_REST + Duration::from_millis(50));

    assert_eq!(desk.pictures(), before);

    program.show(&pane, WHOLE.size.width, WHOLE.size.height);
    desk.talk(&mut program);
    desk.at(AT_REST * 2);
    desk.at(AT_REST * 3);

    assert_eq!(desk.pictures(), [WHOLE]);
}

#[test]
fn a_window_that_draws_nothing_new_fills_the_screen_after_a_moment_all_the_same() {
    let mut desk = Desk::moving();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 400, 300);

    desk.at(Duration::ZERO);
    desk.at(AT_REST);

    let window = desk.shell.desktop.focused().unwrap().id;

    desk.shell
        .desktop
        .lies_at(window, Rect::new(10, 20, 400, 300));

    pane.toplevel.set_fullscreen(None);
    desk.talk(&mut program);

    let due = desk.shell.has_to_look_at().unwrap();

    desk.at(due);
    desk.at(due + AT_REST);

    assert_eq!(desk.areas(), [Rect::new(300, 250, 400, 300)]);
}

#[test]
fn a_window_that_began_by_filling_the_screen_chooses_its_size_once_it_no_longer_does() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.pane();

    pane.toplevel.set_fullscreen(None);
    pane.surface.commit();
    desk.talk(&mut program);
    program.show(&pane, WHOLE.size.width, WHOLE.size.height);
    desk.talk(&mut program);

    assert_eq!(desk.areas(), [WHOLE]);

    pane.toplevel.unset_fullscreen();
    desk.talk(&mut program);

    let (width, height, _) = *program.heard.configured.last().unwrap();

    assert_eq!((width, height), (0, 0));

    program.show(&pane, 400, 300);
    desk.talk(&mut program);

    assert_eq!(desk.areas(), [Rect::new(300, 250, 400, 300)]);
}

#[test]
fn a_window_that_never_draws_itself_smaller_is_not_waited_for_longer_than_a_second() {
    let mut desk = Desk::moving();

    let mut program = desk.enter();

    let _pane = that_stops_filling(&mut desk, &mut program);
    let patience = Duration::from_secs(1);

    assert_eq!(desk.shell.has_to_look_at(), Some(AT_REST + patience));

    desk.at(AT_REST + patience);
    desk.at(AT_REST * 2);

    assert_ne!(desk.areas(), [WHOLE]);
    assert_eq!(desk.shell.has_to_look_at(), None);
}

#[test]
fn a_window_that_changes_its_size_is_seen_as_it_was_until_that_has_faded() {
    for style in [
        Movement::Flow,
        Movement::Hinge,
        Movement::Depth,
        Movement::Custom,
    ] {
        let mut desk = Desk::moving_as(style);

        let mut program = desk.enter();

        let pane = program.opened(&mut desk, 400, 300);

        pane.toplevel.set_maximized();
        desk.talk(&mut program);
        program.show(&pane, 1000, 800);
        desk.talk(&mut program);
        desk.at(Duration::ZERO);
        desk.at(AT_REST);

        let before = desk.areas()[0];
        let surface = desk.shell.placed()[0].surface;

        pane.toplevel.unset_maximized();
        desk.talk(&mut program);
        program.show(&pane, 400, 300);
        desk.talk(&mut program);
        desk.at(AT_REST);

        let seen = |desk: &Desk| {
            desk.shell
                .laid(Subject::AllAsItMoves)
                .into_iter()
                .filter_map(|laid| match laid {
                    Laid::Picture(placed) => Some((placed.is_former, placed.area, placed.opacity)),
                    Laid::Plate(_) => None,
                })
                .collect::<Vec<_>>()
        };
        let [(false, _, 1.0), (true, area, opacity)] = seen(&desk)[..] else {
            panic!("{style:?} {:?}", seen(&desk));
        };

        assert!(opacity > 0.9, "{style:?} {opacity}");
        assert!(area.meets(&before.inset(300)), "{style:?} {area:?}");
        assert!(desk.shell.still_shows_the_former(surface));

        desk.at(AT_REST + HALF_WAY);

        let [(false, now, 1.0), (true, _, faded)] = seen(&desk)[..] else {
            panic!("{style:?} {:?}", seen(&desk));
        };

        assert!(faded < 1.0, "{style:?} {faded}");

        let rests = desk.areas()[0].size;

        assert!(now.size.width > rests.width, "{style:?} {now:?}");
        assert!(now.size.width < before.size.width, "{style:?} {now:?}");

        desk.at(AT_REST * 2);

        assert_eq!(seen(&desk).len(), 1, "{style:?}");
        assert!(!desk.shell.still_shows_the_former(surface));
    }
}

#[test]
fn a_locked_screen_shows_nothing_that_was_still_leaving() {
    let mut desk = Desk::moving();

    let mut program = desk.enter();
    let _locker = Locker::enters(&mut desk);

    program.opened(&mut desk, 400, 300);
    desk.at(Duration::ZERO);
    desk.at(HALF_WAY);
    desk.shell.ask_to_lock();
    desk.at(HALF_WAY);

    assert_eq!(desk.pictures(), []);
}

#[test]
fn what_covers_the_whole_screen_is_there_at_once() {
    let mut desk = Desk::moving();

    let mut program = desk.enter();

    let cover = program.layered(Layer::Overlay);

    cover.raw.set_anchor(Anchor::all());
    cover.raw.set_exclusive_zone(-1);
    program.show_layered(&mut desk, &cover);
    desk.at(Duration::ZERO);

    assert_eq!(desk.pictures(), [Rect::new(0, 0, 1000, 800)]);
    assert_eq!(desk.opacities(), [1.0]);
}

#[test]
fn nothing_moves_once_it_is_off() {
    let mut desk = Desk::new();

    desk.shell.moves_as(Motion {
        is_on: false,
        ..Motion::default()
    });

    let mut program = desk.enter();

    program.opened(&mut desk, 400, 300);
    desk.at(Duration::ZERO);

    assert_eq!(desk.pictures(), desk.areas());
    assert_eq!(desk.opacities(), [1.0]);
}

#[test]
fn a_window_put_away_goes_into_its_button_and_comes_back_out_of_it() {
    const BUTTON: Rect = Rect::new(600, 0, 32, 32);

    let mut desk = Desk::moving();

    let mut panel = desk.let_in(Guest::Part);
    let mut program = desk.enter();

    panel.shown_part(&mut desk, parts::panel);
    program.opened(&mut desk, 400, 300);
    desk.at(Duration::ZERO);
    desk.at(AT_REST);

    let window = desk.shell.desktop.focused().unwrap().id;
    let seen = |desk: &Desk| {
        *desk
            .pictures()
            .iter()
            .find(|area| area.size.height != 32)
            .unwrap()
    };
    let before = seen(&desk);

    desk.shell
        .has_its_button_at(window, "DP-1".to_owned(), BUTTON);
    desk.shell.minimize_the_focused();
    desk.at(AT_REST);
    desk.at(AT_REST + Duration::from_millis(290));

    let nearly_gone = seen(&desk);

    assert!(nearly_gone.size.width < 40, "{nearly_gone:?}");
    assert!(BUTTON.inset(-20).meets(&nearly_gone));

    desk.at(AT_REST * 2);
    desk.shell.bring(window);
    desk.at(AT_REST * 2);

    assert!(seen(&desk).size.width < 200);

    desk.at(AT_REST * 3);

    assert_eq!(seen(&desk), before);
}

struct TwoPanels {
    desk: Desk,
    _panels: Program,
    program: Program,
    window: WindowId,
}

impl TwoPanels {
    fn new() -> Self {
        Self::with_panels_on(0..2)
    }

    fn with_panels_on(places: Range<usize>) -> Self {
        let mut desk = Desk::moving();

        desk.shell
            .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);

        let mut panels = desk.let_in(Guest::Part);
        let mut program = desk.enter();

        for place in places {
            let surface = panels.surface();
            let raw = panels.global::<VdeShellV1>().get_panel(
                &surface,
                Some(&panels.nth_global(place)),
                vde_shell_v1::Edge::Top,
                32,
                &panels.handle,
                (),
            );

            surface.commit();
            desk.talk(&mut panels);

            let (serial, width, height) = *panels.heard.told_sizes.last().unwrap();

            panels.show_part(
                &parts::Part { surface, raw },
                serial,
                (width as i32, height as i32),
            );
            desk.talk(&mut panels);
        }

        program.opened(&mut desk, 400, 300);

        Self {
            window: desk.shell.desktop.focused().unwrap().id,
            desk,
            _panels: panels,
            program,
        }
    }

    fn lies_on_the_screen(&mut self, place: i32) {
        self.desk
            .shell
            .desktop
            .lies_at(self.window, Rect::new(1000 * place + 200, 100, 400, 300));
    }

    fn goes_on(&mut self, place: i32) -> Option<Goal> {
        self.lies_on_the_screen(place);
        self.desk.shell.goal_of(self.window)
    }

    fn button_on(&mut self, place: i32) -> Option<Rect> {
        self.goes_on(place).map(|goal| goal.button)
    }
}

#[test]
fn a_window_goes_into_its_button_on_the_screen_where_it_lies() {
    let mut two = TwoPanels::new();

    let window = two.window;
    let (first, second) = (Rect::new(100, 0, 32, 32), Rect::new(300, 0, 32, 32));

    for (name, at) in [("DP-1", first), ("DP-2", second)] {
        two.desk
            .shell
            .has_its_button_at(window, name.to_owned(), at);
    }

    assert_eq!(two.button_on(0), Some(first));
    assert_eq!(two.button_on(1), Some(Rect::new(1300, 0, 32, 32)));
    assert_eq!(two.goes_on(1).and_then(|goal| goal.edge), Some(Edge::Top));

    two.desk
        .shell
        .has_its_button_at(window, "DP-2".to_owned(), Rect::default());

    assert_eq!(two.button_on(0), Some(first));
    assert_eq!(two.button_on(1), None);
}

#[test]
fn a_button_told_for_any_screen_and_one_told_for_a_certain_one_never_stand_beside_each_other() {
    let mut two = TwoPanels::new();

    let window = two.window;
    let (before, after) = (Rect::new(0, 0, 32, 32), Rect::new(500, 0, 32, 32));

    for (former, latter) in [("DP-1", ""), ("", "DP-1")] {
        two.desk
            .shell
            .has_its_button_at(window, former.to_owned(), before);
        two.desk
            .shell
            .has_its_button_at(window, latter.to_owned(), after);

        assert_eq!(two.button_on(0), Some(after));

        two.desk
            .shell
            .has_its_button_at(window, latter.to_owned(), Rect::default());

        assert_eq!(two.button_on(0), None);
    }
}

#[test]
fn of_the_docks_of_others_the_one_on_the_screen_of_the_window_counts() {
    let mut two = TwoPanels::new();

    let window = two.window;
    let docks: Vec<_> = two
        .desk
        .shell
        .parts
        .iter()
        .map(|part| part.surface)
        .collect();
    let button = Rect::new(100, 0, 32, 32);

    two.desk
        .shell
        .has_its_button_elsewhere(window, docks[0], button);
    two.desk
        .shell
        .has_its_button_elsewhere(window, docks[1], button);

    assert_eq!(two.button_on(0), Some(button));
    assert_eq!(two.button_on(1), Some(Rect::new(1100, 0, 32, 32)));

    two.desk
        .shell
        .has_its_button_elsewhere(window, docks[1], Rect::default());

    assert_eq!(two.button_on(1), None);
}

#[test]
fn a_button_that_lies_off_its_panel_is_none() {
    let mut two = TwoPanels::new();

    let window = two.window;

    for at in [Rect::new(1400, 0, 32, 32), Rect::new(0, -900, 32, 32)] {
        two.desk
            .shell
            .has_its_button_at(window, "DP-1".to_owned(), at);

        assert_eq!(two.button_on(0), None);
    }
}

fn without_the_panels(desk: &Desk) -> Vec<(Rect, f32)> {
    desk.pictures()
        .into_iter()
        .zip(desk.opacities())
        .filter(|(area, _)| area.size.height != 32)
        .collect()
}

#[test]
fn a_window_without_a_button_shrinks_a_little_and_fades_where_it_stands_in_every_style() {
    const STEP: Duration = Duration::from_millis(8);

    for style in STYLES {
        let mut two = TwoPanels::new();

        two.desk.shell.moves_as(Motion {
            style,
            ..Motion::default()
        });
        two.desk.at(Duration::ZERO);
        two.desk.at(AT_REST);

        let (area, _) = without_the_panels(&two.desk)[0];
        let stays_about_its_middle = |desk: &Desk| {
            for (seen, _) in without_the_panels(desk) {
                let aside = seen.origin.x + seen.right() - area.origin.x - area.right();

                assert!(aside.abs() <= 2, "{style:?}: {seen:?}");
                assert_eq!(seen.shared_with(&area), Some(seen), "{style:?}");
                assert!(
                    seen.size.width * 10 >= area.size.width * 9 - 10,
                    "{style:?}"
                );
            }
        };

        two.desk.shell.minimize(two.window);
        two.desk.at(AT_REST);

        for step in 1..60 {
            two.desk.at(AT_REST + STEP * step);
            stays_about_its_middle(&two.desk);

            if step == 3 {
                assert_eq!(without_the_panels(&two.desk).len(), 1, "{style:?}");
            }
        }

        assert_eq!(without_the_panels(&two.desk), [], "{style:?}");

        two.desk.at(AT_REST * 2);
        two.desk.shell.bring(two.window);
        two.desk.at(AT_REST * 2);

        for step in 1..60 {
            two.desk.at(AT_REST * 2 + STEP * step);
            stays_about_its_middle(&two.desk);
        }

        assert_eq!(without_the_panels(&two.desk), [(area, 1.0)], "{style:?}");
    }
}

#[test]
fn a_window_goes_into_its_button_on_the_only_panel_though_that_stands_on_another_screen() {
    const BUTTON: Rect = Rect::new(300, 0, 32, 32);

    for told in ["", "DP-1"] {
        let mut two = TwoPanels::with_panels_on(0..1);

        two.desk
            .shell
            .has_its_button_at(two.window, told.to_owned(), BUTTON);

        assert_eq!(two.button_on(0), Some(BUTTON));
        assert_eq!(two.button_on(1), Some(BUTTON));

        two.desk.at(Duration::ZERO);
        two.desk.at(AT_REST);

        let mut shown_on_the_first = false;

        two.desk.shell.minimize(two.window);
        two.desk.at(AT_REST);

        for step in 1..40 {
            two.desk.at(AT_REST + Duration::from_millis(8) * step);

            let passes_over_the_first = without_the_panels(&two.desk)
                .iter()
                .any(|(area, _)| WHOLE.meets(area));

            shown_on_the_first |= passes_over_the_first;

            assert!(!passes_over_the_first || !two.desk.shell.is_at_rest_on("DP-1"));
        }

        assert!(shown_on_the_first);
    }
}

#[test]
fn a_window_goes_into_its_button_on_a_panel_that_is_hidden() {
    const BUTTON: Rect = Rect::new(600, 0, 32, 32);

    let mut desk = Desk::moving();

    let mut panel = desk.let_in(Guest::Part);
    let mut program = desk.enter();

    let bar = panel.shown_part(&mut desk, parts::panel);

    bar.raw.hide(Hiding::Always);
    desk.talk(&mut panel);
    desk.point_at(500, 600);
    program.opened(&mut desk, 400, 300);
    desk.at(Duration::ZERO);
    desk.at(AT_REST);

    let window = desk.shell.desktop.focused().unwrap().id;

    assert_eq!(desk.pictures().len(), 1);

    desk.shell
        .has_its_button_at(window, "DP-1".to_owned(), BUTTON);

    assert_eq!(
        desk.shell.goal_of(window),
        Some(Goal {
            button: BUTTON,
            edge: Some(Edge::Top)
        })
    );
}

#[test]
fn a_dialog_on_another_screen_goes_into_the_button_of_its_window() {
    let mut two = TwoPanels::new();

    let (window, dialog) = (two.window, WindowId(9000));
    let button = Rect::new(100, 0, 32, 32);

    two.lies_on_the_screen(0);
    two.desk.shell.desktop.open(Window {
        id: dialog,
        floating: Rect::new(1200, 100, 200, 100),
        parent: Some(window),
        ..Window::default()
    });
    two.desk
        .shell
        .has_its_button_at(window, "DP-1".to_owned(), button);

    assert_eq!(
        two.desk.shell.goal_of(dialog).map(|goal| goal.button),
        Some(button)
    );
}

#[test]
fn a_picture_smaller_than_the_screen_it_fills_lies_in_the_middle_and_leaves_from_there() {
    for style in STYLES {
        let mut desk = Desk::moving_as(style);

        let mut program = desk.enter();

        let pane = program.opened(&mut desk, 400, 300);

        pane.toplevel.set_fullscreen(None);
        desk.talk(&mut program);
        program.show(&pane, WHOLE.size.width, WHOLE.size.height);
        desk.talk(&mut program);
        desk.at(Duration::ZERO);
        desk.at(AT_REST);
        program.show(&pane, 600, 400);
        desk.talk(&mut program);
        desk.at(AT_REST * 2);

        assert_eq!(
            desk.pictures(),
            [Rect::new(200, 200, 600, 400)],
            "{style:?}"
        );

        drop(program);

        let mut other = desk.enter();

        desk.talk(&mut other);
        desk.at(AT_REST * 2);

        for step in 1..20 {
            desk.at(AT_REST * 2 + Duration::from_millis(8) * step);

            for seen in desk.pictures() {
                let aside = seen.origin.x + seen.right() - WHOLE.right();

                assert!(aside.abs() <= 2, "{style:?}: {seen:?}");
                assert!(seen.size.width <= 600, "{style:?}: {seen:?}");
            }
        }
    }
}

fn of_the_window(desk: &Desk, window: WindowId) -> Vec<(Rect, f32)> {
    let surface = desk.shell.toplevels[&window].surface;

    desk.shell
        .laid(Subject::AllAsItMoves)
        .into_iter()
        .filter_map(|laid| match laid {
            Laid::Picture(placed) if placed.surface == surface => {
                Some((placed.area, placed.opacity))
            }

            _ => None,
        })
        .collect()
}

struct Journey {
    two: TwoPanels,
    pane: Pane,
    style: Movement,
    now: Duration,
}

impl Journey {
    const BUTTON: Rect = Rect::new(600, 0, 32, 32);

    fn in_the(style: Movement) -> Self {
        let mut two = TwoPanels::new();

        two.desk.shell.moves_as(Motion {
            style,
            ..Motion::default()
        });
        two.desk.at(Duration::ZERO);
        two.desk.at(AT_REST);

        let pane = two.program.opened(&mut two.desk, 400, 300);

        two.desk.shell.minimize(two.window);
        two.window = two.desk.shell.desktop.focused().unwrap().id;
        two.desk.at(AT_REST * 2);

        for screen in ["DP-1", "DP-2"] {
            two.desk
                .shell
                .has_its_button_at(two.window, screen.to_owned(), Self::BUTTON);
        }

        two.desk.at(AT_REST * 3);

        Self {
            two,
            pane,
            style,
            now: AT_REST * 3,
        }
    }

    fn goes_on_after(&mut self, what: &str, does: impl FnOnce(&mut Shell, WindowId)) {
        const AT_FIRST: i32 = 200;
        const IN_A_MILLISECOND: i32 = 45;
        const LASTS: u32 = 700;

        let window = self.two.window;
        let desk = &mut self.two.desk;
        let program = &mut self.two.program;

        let mut before = of_the_window(desk, window);

        does(&mut desk.shell, window);
        desk.talk(program);

        let (width, height, _) = *program.heard.configured.last().unwrap();

        if width > 0 {
            program.show(&self.pane, width, height);
            desk.talk(program);
        }

        desk.at(self.now);

        let known = desk.shell.desktop.window(window).copied().unwrap();
        let goes = desk.shell.area_of_window(&known);
        let screen = desk.shell.screen_area_below(goes);
        let is_put = known.placement != Placement::Floating;

        for after in 1..LASTS {
            desk.at(self.now + Duration::from_millis(after.into()));

            let seen = of_the_window(desk, window);
            let farthest = if after == 1 {
                AT_FIRST
            } else {
                IN_A_MILLISECOND
            };
            let said = (self.style, what, after);

            for (area, _) in &seen {
                let has_come_along = before.is_empty()
                    || before
                        .iter()
                        .any(|(former, _)| farthest_corner(*former, *area) <= farthest);

                assert!(has_come_along, "{said:?}: {area:?} after {before:?}");
                assert!(
                    !is_put || area.shared_with(&screen) == Some(*area),
                    "{said:?}: {area:?} leaves {screen:?}"
                );
            }

            before = seen;
        }

        self.now += AT_REST;
        desk.at(self.now);

        let rests = of_the_window(desk, window);

        assert!(
            known.is_minimized && rests.is_empty() || rests == [(goes, 1.0)],
            "{:?}, {what}: {rests:?}",
            self.style
        );
    }
}

fn farthest_corner(one: Rect, other: Rect) -> i32 {
    [
        one.origin.x - other.origin.x,
        one.origin.y - other.origin.y,
        one.right() - other.right(),
        one.bottom() - other.bottom(),
    ]
    .into_iter()
    .map(i32::abs)
    .max()
    .unwrap_or_default()
}

#[test]
fn wherever_a_window_is_put_it_goes_there_without_a_jump_and_without_leaving_its_screen() {
    for style in STYLES.into_iter().filter(|style| *style != Movement::Calm) {
        let mut journey = Journey::in_the(style);

        journey.goes_on_after("maximized", |shell, window| {
            shell.turn(window, Placement::Maximized);
        });
        journey.goes_on_after("put away from maximized", Shell::minimize);
        journey.goes_on_after("brought back maximized", Shell::bring);
        journey.goes_on_after("restored", |shell, window| {
            shell.turn(window, Placement::Maximized);
        });
        journey.goes_on_after("put away", Shell::minimize);
        journey.goes_on_after("brought back", Shell::bring);
        journey.goes_on_after("snapped", |shell, window| shell.tile(window, Tile::LEFT));
        journey.goes_on_after("snapped to the other side", |shell, window| {
            shell.tile(window, Tile::RIGHT);
        });
        journey.goes_on_after("put away from its side", Shell::minimize);
        journey.goes_on_after("brought back to its side", Shell::bring);
        journey.goes_on_after("filling the screen", |shell, window| {
            shell.turn(window, Placement::Fullscreen);
        });
        journey.goes_on_after("put away from filling", Shell::minimize);
        journey.goes_on_after("brought back filling", Shell::bring);
        journey.goes_on_after("filling no longer", |shell, window| {
            shell.turn(window, Placement::Fullscreen);
        });
        journey.goes_on_after("floating again", |shell, window| {
            shell.put(window, Placement::Floating);
        });
        journey.goes_on_after("moved to the other screen", |shell, window| {
            shell.move_to(window, "DP-2".to_owned());
        });
        journey.goes_on_after("put away on the other screen", Shell::minimize);
        journey.goes_on_after("brought back on the other screen", Shell::bring);
    }
}

#[test]
fn a_dialog_goes_into_the_button_of_its_window() {
    const BUTTON: Rect = Rect::new(900, 0, 32, 32);

    let mut desk = Desk::moving();

    let mut panel = desk.let_in(Guest::Part);
    let mut program = desk.enter();

    panel.shown_part(&mut desk, parts::panel);

    let pane = program.opened(&mut desk, 400, 300);
    let window = desk.shell.desktop.focused().unwrap().id;
    let dialog = program.pane();

    dialog.toplevel.set_parent(Some(&pane.toplevel));
    desk.talk(&mut program);
    program.show(&dialog, 200, 100);
    desk.talk(&mut program);
    desk.shell
        .has_its_button_at(window, "DP-1".to_owned(), BUTTON);
    desk.at(Duration::ZERO);
    desk.at(AT_REST);
    desk.shell.minimize(window);
    desk.at(AT_REST);
    desk.at(AT_REST + Duration::from_millis(290));

    let leaving: Vec<Rect> = desk
        .pictures()
        .into_iter()
        .filter(|area| area.size.width < 1000)
        .collect();

    assert_eq!(leaving.len(), 2);
    assert!(
        leaving.iter().all(|area| BUTTON.inset(-20).meets(area)),
        "{leaving:?}"
    );
}

#[test]
fn a_window_let_go_of_at_an_edge_glides_there_and_so_does_what_shows_where_it_lands() {
    let mut desk = Desk::moving();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 200, 100);
    let shown = |desk: &Desk| desk.plates(|fill| fill == Fill::Landing);

    desk.at(Duration::ZERO);
    desk.at(AT_REST - RESTED);

    let before = desk.areas()[0];

    desk.point_at(before.origin.x + 100, before.origin.y + 10);
    desk.press(LEFT);
    pane.toplevel._move(&program.global(), 0);
    desk.talk(&mut program);
    desk.point_at(2, 400);

    assert_eq!(shown(&desk), []);

    desk.at(AT_REST);

    assert!(desk.at(AT_REST + HALF_WAY).is_on("DP-1"));

    let growing = shown(&desk)[0].size.width;

    assert!((200..500).contains(&growing), "{growing}");

    desk.at(AT_REST * 2);

    assert_eq!(shown(&desk), [Rect::new(0, 0, 500, 800)]);

    desk.release(LEFT);
    desk.at(AT_REST * 2);
    desk.at(AT_REST * 2 + HALF_WAY);

    let gliding = desk.pictures()[0].size;

    assert!((201..500).contains(&gliding.width), "{gliding:?}");

    desk.at(AT_REST * 3);
    desk.at(AT_REST * 3 + HALF_WAY);

    assert_eq!(shown(&desk), []);
}

#[test]
fn a_window_carried_quickly_past_an_edge_shows_no_landing_but_lands_when_let_go_of() {
    let mut desk = Desk::moving();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 200, 100);
    let shown = |desk: &Desk| desk.plates(|fill| fill == Fill::Landing);
    let before = desk.areas()[0];

    desk.at(Duration::ZERO);
    desk.point_at(before.origin.x + 100, before.origin.y + 10);
    desk.press(LEFT);
    pane.toplevel._move(&program.global(), 0);
    desk.talk(&mut program);

    for step in 0..10 {
        desk.at(AT_REST + Duration::from_millis(40) * step);
        desk.point_at(2, 200 + 40 * step as i32);

        assert_eq!(shown(&desk), []);
    }

    desk.release(LEFT);

    assert_eq!(
        desk.shell.desktop.focused().unwrap().placement,
        Placement::beside(Point { x: 2, y: 560 }, WHOLE).unwrap()
    );
}

#[test]
fn a_maximized_window_pulled_off_the_top_shows_no_landing_before_it_has_left_it() {
    let mut desk = Desk::moving();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 200, 100);
    let shown = |desk: &Desk| desk.plates(|fill| fill == Fill::Landing);

    pane.toplevel.set_maximized();
    desk.talk(&mut program);
    program.show(&pane, 1000, 800);
    desk.talk(&mut program);
    desk.at(Duration::ZERO);
    desk.at(AT_REST);
    desk.point_at(500, 1);
    desk.press(LEFT);
    pane.toplevel._move(&program.global(), 0);
    desk.talk(&mut program);
    desk.point_at(530, 1);
    desk.at(AT_REST + RESTED);

    assert_eq!(shown(&desk), []);

    desk.point_at(530, 300);
    desk.point_at(530, 1);
    desk.at(AT_REST + RESTED * 2);

    assert_eq!(shown(&desk).len(), 1);
}

#[test]
fn a_menu_leaves_to_where_it_came_from_wherever_the_pointer_went() {
    let leaves_after = |(x, y): (i32, i32)| {
        let mut desk = Desk::moving();

        let mut program = desk.enter();

        let pane = program.opened(&mut desk, 400, 300);
        let beside = desk.areas()[0].origin;

        desk.point_at(beside.x + 4, beside.y + 4);

        let menu = program.opened_menu(&mut desk, &pane.shell, false);

        desk.at(Duration::ZERO);
        desk.at(AT_REST);
        desk.point_at(x, y);
        desk.at(AT_REST);
        menu.popup.destroy();
        menu.shell.destroy();
        desk.talk(&mut program);
        desk.at(AT_REST);
        desk.at(AT_REST + HALF_WAY);
        desk.pictures()
    };
    let there = leaves_after((10, 10));

    assert_eq!(there.len(), 2);
    assert_eq!(leaves_after((990, 790)), there);
    assert_eq!(leaves_after((500, 400)), there);
}

#[test]
fn a_menu_grows_out_of_what_it_belongs_to_wherever_the_pointer_is() {
    let begins_after = |(x, y): (i32, i32)| {
        let mut desk = Desk::moving();

        let mut program = desk.enter();

        let pane = program.opened(&mut desk, 400, 300);

        desk.at(Duration::ZERO);
        desk.at(AT_REST);
        desk.point_at(x, y);
        program.opened_menu(&mut desk, &pane.shell, false);
        desk.at(AT_REST);

        let rests = *desk.areas().last().unwrap();

        (*desk.pictures().last().unwrap(), rests)
    };

    let (began, rests) = begins_after((10, 10));

    assert_eq!(began.origin.y, rests.origin.y);
    assert!(began.size.width < rests.size.width);
    assert_eq!(begins_after((990, 790)), (began, rests));
    assert_eq!(
        begins_after((rests.right() + 20, rests.bottom() - 20)),
        (began, rests)
    );
}

#[test]
fn a_window_fades_into_the_button_another_panel_says_it_has_and_stays_behind_the_panel() {
    const ON_ITS_WAY: Duration = Duration::from_millis(120);

    let mut desk = Desk::moving();

    let mut panel = desk.let_in(Guest::Part);
    let mut program = desk.enter();

    let _panel = panel.shown_part(&mut desk, parts::panel);

    program.opened(&mut desk, 400, 300);
    desk.at(Duration::ZERO);
    desk.at(AT_REST);

    let window = desk.shell.desktop.focused().unwrap().id;
    let bar = desk.shell.placed().last().unwrap().surface;

    desk.shell
        .has_its_button_elsewhere(window, bar, Rect::new(600, 0, 32, 32));
    desk.shell.minimize_the_focused();
    desk.at(AT_REST);
    desk.at(AT_REST + ON_ITS_WAY);

    let (lowest, highest) = (desk.pictures()[0], *desk.pictures().last().unwrap());

    assert!(lowest.size.width < 400, "{lowest:?}");
    assert!(desk.opacities()[0] < 0.9, "{:?}", desk.opacities());
    assert_eq!(highest.size.height, 32);

    desk.at(AT_REST + Duration::from_millis(290));

    let lowest = desk.pictures()[0];

    assert!(lowest.size.width < 40, "{lowest:?}");
    assert!((560..680).contains(&lowest.origin.x), "{lowest:?}");

    desk.at(AT_REST * 2);
    desk.shell.bring(window);
    desk.at(AT_REST * 2);

    assert!(desk.pictures()[0].size.width < 200);
    assert_eq!(desk.pictures().last().unwrap().size.height, 32);
}

#[test]
fn in_every_style_a_window_comes_goes_and_comes_to_rest_within_half_a_second() {
    const SOON: Duration = Duration::from_millis(500);

    for style in STYLES {
        let mut desk = Desk::moving_as(style);

        let mut program = desk.enter();

        program.opened(&mut desk, 400, 300);
        desk.at(Duration::ZERO);

        let area = desk.areas()[0];

        desk.at(Duration::from_millis(30));

        let shown = |desk: &Desk| (desk.pictures(), desk.opacities());

        assert_ne!(shown(&desk), (vec![area], vec![1.0]), "{style:?}");

        desk.at(SOON);

        assert_eq!(shown(&desk), (vec![area], vec![1.0]), "{style:?}");

        drop(program);

        let mut other = desk.enter();

        desk.talk(&mut other);
        desk.at(AT_REST);
        desk.at(AT_REST + Duration::from_millis(30));

        assert_eq!(desk.pictures().len(), 1, "{style:?}");

        desk.at(AT_REST + SOON);

        assert_eq!(desk.pictures(), [], "{style:?}");
    }
}

#[test]
fn who_wants_it_calm_sees_windows_fade_where_they_are_and_never_move() {
    const SOON: Duration = Duration::from_millis(40);

    let mut desk = Desk::moving_as(Movement::Calm);

    let mut panel = desk.let_in(Guest::Part);
    let mut program = desk.enter();

    panel.shown_part(&mut desk, parts::panel);
    desk.at(Duration::ZERO);

    let pane = program.opened(&mut desk, 400, 300);

    desk.at(AT_REST);

    let area = desk.areas()[0];
    let fades_there = |desk: &Desk| {
        desk.pictures()
            .iter()
            .zip(desk.opacities())
            .any(|(shown, opacity)| *shown == area && opacity > 0.0 && opacity < 1.0)
    };

    desk.at(AT_REST + SOON);

    assert!(fades_there(&desk), "{:?}", desk.pictures());

    desk.at(AT_REST * 2);
    desk.shell.minimize_the_focused();
    desk.at(AT_REST * 2);
    desk.at(AT_REST * 2 + SOON);

    assert!(fades_there(&desk), "{:?}", desk.pictures());

    desk.at(AT_REST * 3);
    desk.shell
        .bring(desk.shell.toplevels.keys().copied().next().unwrap());
    desk.at(AT_REST * 3);
    desk.at(AT_REST * 4);
    pane.toplevel.set_maximized();
    desk.talk(&mut program);
    program.show(&pane, 1000, 768);
    desk.talk(&mut program);
    desk.at(AT_REST * 4);
    desk.at(AT_REST * 4 + Duration::from_millis(1));

    assert_ne!(desk.areas(), [area]);
    assert_eq!(desk.pictures(), desk.areas());
}

#[test]
fn a_hinged_window_unrolls_below_its_title_and_is_never_stretched() {
    let mut desk = Desk::moving_as(Movement::Hinge);

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 400, 300);

    desk.at(Duration::ZERO);

    let area = desk.areas()[0];

    desk.at(Duration::from_millis(30));

    let unrolling = desk.pictures()[0];

    assert_eq!(unrolling.size.width, area.size.width);
    assert!(unrolling.size.height < area.size.height * 3 / 4);

    desk.at(AT_REST);
    pane.toplevel.set_maximized();
    desk.talk(&mut program);
    program.show(&pane, 1000, 800);
    desk.talk(&mut program);
    desk.at(AT_REST);

    let covered = desk
        .shell
        .laid(Subject::AllAsItMoves)
        .into_iter()
        .find_map(|laid| match laid {
            Laid::Picture(placed) => Some(placed),
            Laid::Plate(_) => None,
        })
        .unwrap();
    let shown = covered.seen.across[0];

    assert_eq!(covered.seen.origin, [0.0, 0.0]);
    assert!(shown < 1.0 && covered.seen.down[1] < 1.0);
    assert!((shown * 1000.0 - covered.area.size.width as f32).abs() < 2.0);
}

#[test]
fn in_every_style_a_window_that_turns_back_half_way_goes_on_from_where_it_is() {
    for style in STYLES {
        let mut desk = Desk::moving_as(style);

        let mut panel = desk.let_in(Guest::Part);
        let mut program = desk.enter();

        panel.shown_part(&mut desk, parts::panel);
        program.opened(&mut desk, 400, 300);
        desk.at(Duration::ZERO);
        desk.at(AT_REST);

        let window = desk.shell.desktop.focused().unwrap().id;
        let turned_at = AT_REST + Duration::from_millis(80);
        let seen = |desk: &Desk| {
            *desk
                .pictures()
                .iter()
                .find(|area| area.size.height != 32)
                .unwrap()
        };

        desk.shell.minimize_the_focused();
        desk.at(AT_REST);
        desk.at(turned_at);

        let half_way = seen(&desk);

        desk.shell.bring(window);
        desk.at(turned_at);

        assert_eq!(seen(&desk), half_way, "{style:?}");
    }
}

fn a_leaf_opens(style: Movement) -> (Desk, Rect, (Program, parts::Part, Menu)) {
    a_leaf_opens_beside(style, Rect::new(100, 0, 40, 32))
}

fn a_leaf_opens_beside(
    style: Movement,
    button: Rect,
) -> (Desk, Rect, (Program, parts::Part, Menu)) {
    let mut desk = Desk::moving_as(style);

    let mut shell = desk.let_in(Guest::Part);

    let part = shell.shown_part(&mut desk, parts::panel);

    desk.at(Duration::ZERO);
    desk.at(AT_REST);

    let positioner = shell.positioner(button, LEAF);
    let menu = shell.made_menu(None, &positioner, |popup| part.raw.get_popup(popup));

    desk.talk(&mut shell);
    menu.shell.ack_configure(shell.heard.serial.unwrap());
    menu.surface
        .attach(Some(&shell.buffer(LEAF.width, LEAF.height)), 0, 0);
    menu.surface.commit();
    desk.talk(&mut shell);
    desk.at(AT_REST);

    let rests = *desk.areas().last().unwrap();

    (desk, rests, (shell, part, menu))
}

#[test]
fn a_window_that_is_switched_to_is_there_at_once_in_every_style() {
    for style in [
        Movement::Flow,
        Movement::Hinge,
        Movement::Depth,
        Movement::Calm,
        Movement::Custom,
    ] {
        let mut desk = Desk::moving_as(style);

        let mut program = desk.enter();

        let first = program.opened(&mut desk, 400, 300);
        let _second = program.opened(&mut desk, 300, 200);

        desk.at(Duration::ZERO);
        desk.at(AT_REST);
        first.toplevel.set_minimized();
        desk.talk(&mut program);
        desk.at(AT_REST);
        desk.at(AT_REST * 2);
        desk.shell.switch_windows(false);
        desk.at(AT_REST * 3);
        desk.shell.stop_switching(true);
        desk.at(AT_REST * 3);

        assert_eq!(desk.pictures().len(), 2, "{style:?}");
        assert!(desk.opacities().iter().all(|opacity| *opacity == 1.0));
        assert_eq!(desk.pictures(), desk.areas(), "{style:?}");
    }
}

#[test]
fn the_list_of_windows_is_whole_in_its_first_picture_and_gone_with_the_keys_in_every_style() {
    for style in STYLES {
        let mut desk = Desk::moving_as(style);

        let mut program = desk.enter();

        let _first = program.opened(&mut desk, 400, 300);
        let _second = program.opened(&mut desk, 300, 200);

        desk.at(Duration::ZERO);
        desk.at(AT_REST);
        desk.at(AT_REST * 2);

        let before = desk.pictures();

        desk.shell.switch_windows(false);

        let first = desk.pictures();

        desk.at(AT_REST * 2);

        assert_eq!(first.len(), before.len() + 2, "{style:?}");
        assert_eq!(desk.pictures(), first, "{style:?}");
        assert!(desk.opacities().iter().all(|opacity| *opacity == 1.0));

        desk.shell.stop_switching(false);
        desk.at(AT_REST * 2);

        assert_eq!(desk.pictures(), before, "{style:?}");
    }
}

#[test]
fn what_is_closed_is_gone_within_a_tenth_of_a_second_in_every_style() {
    for style in [
        Movement::Flow,
        Movement::Hinge,
        Movement::Depth,
        Movement::Calm,
    ] {
        let (mut desk, _, (mut shell, _part, menu)) = a_leaf_opens(style);

        desk.at(AT_REST * 2);

        let at_rest = desk.pictures().len();

        menu.popup.destroy();
        menu.shell.destroy();
        desk.talk(&mut shell);
        desk.at(AT_REST * 2);
        desk.at(AT_REST * 2 + Duration::from_millis(125));

        let is_seen = desk.pictures().len() == at_rest
            && desk
                .opacities()
                .last()
                .is_some_and(|opacity| *opacity > 0.0);

        assert!(!is_seen, "{style:?} {:?}", desk.opacities());
    }
}

#[test]
fn a_hinged_leaf_slides_out_from_behind_the_panel_and_never_over_it() {
    let (mut desk, rests, _shell) = a_leaf_opens(Movement::Hinge);

    desk.at(AT_REST + Duration::from_millis(30));

    let sliding = *desk.pictures().last().unwrap();

    assert_eq!(sliding.origin.y, 32);
    assert!(sliding.size.height < rests.size.height);
    assert_eq!(sliding.size.width, rests.size.width);
    assert_eq!(desk.opacities(), [1.0, 1.0]);

    desk.at(AT_REST * 2);

    assert_eq!(*desk.pictures().last().unwrap(), rests);
}

#[test]
fn a_leaf_that_grows_out_of_the_panel_reaches_into_the_corner_and_is_never_drawn_over_the_panel() {
    for style in STYLES {
        let (mut desk, rests, _shell) = a_leaf_opens_beside(style, Rect::new(0, 0, 40, 32));

        assert_eq!((rests.origin.x, rests.origin.y), (0, 32), "{style:?}");

        for after in [10, 30, 60, 100] {
            desk.at(AT_REST + Duration::from_millis(after));

            let opening = *desk.pictures().last().unwrap();

            assert!(opening.origin.y >= 32, "{style:?} {opening:?}");
        }
    }
}

#[test]
fn a_leaf_that_flows_is_uncovered_from_its_button_on() {
    let (mut desk, rests, _shell) = a_leaf_opens(Movement::Flow);

    desk.at(AT_REST + Duration::from_millis(30));

    let opening = *desk.pictures().last().unwrap();

    assert!(opening.size.width < rests.size.width, "{opening:?}");
    assert!(opening.size.height < rests.size.height, "{opening:?}");

    desk.at(AT_REST * 2);

    assert_eq!(*desk.pictures().last().unwrap(), rests);
}

#[test]
fn nothing_is_laid_over_what_lies_behind_an_open_leaf() {
    for style in STYLES {
        let (mut desk, _, _shell) = a_leaf_opens(style);

        desk.at(AT_REST * 2);

        assert!(desk.plates(|_| true).is_empty(), "{style:?}");
    }
}

#[test]
fn a_maximized_window_pulled_loose_shrinks_about_the_hand_that_holds_it() {
    const SHARES: [i32; 4] = [0, 20, 40, 80];

    let mut desk = Desk::moving();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 400, 300);

    desk.at(Duration::ZERO);
    desk.at(AT_REST);
    pane.toplevel.set_maximized();
    desk.talk(&mut program);
    program.show(&pane, 1000, 800);
    desk.talk(&mut program);
    desk.at(AT_REST);
    desk.at(AT_REST * 2);

    desk.point_at(750, 10);
    desk.press(LEFT);
    pane.toplevel._move(&program.global(), 0);
    desk.talk(&mut program);
    desk.point_at(750, 40);
    program.show(&pane, 400, 300);
    desk.talk(&mut program);

    for after in SHARES {
        let x = 750 - after * 2;

        desk.point_at(x, 40 + after);
        desk.at(AT_REST * 2 + Duration::from_millis(after.unsigned_abs().into()));

        for picture in desk.pictures() {
            let share = f64::from(x - picture.origin.x) / f64::from(picture.size.width);

            assert!((share - 0.75).abs() < 0.02, "{after} ms: {picture:?}");
        }
    }
}

#[test]
fn a_maximized_window_pulled_loose_is_seen_on_every_screen_it_is_carried_to_at_once() {
    let mut desk = Desk::moving();

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);

    let mut program = desk.enter();

    desk.point_at(500, 400);

    let pane = program.opened(&mut desk, 400, 300);

    desk.at(Duration::ZERO);
    desk.at(AT_REST);
    pane.toplevel.set_maximized();
    desk.talk(&mut program);
    program.show(&pane, 1000, 800);
    desk.talk(&mut program);
    desk.at(AT_REST);
    desk.at(AT_REST * 2);

    desk.point_at(750, 10);
    desk.press(LEFT);
    pane.toplevel._move(&program.global(), 0);
    desk.talk(&mut program);
    desk.point_at(750, 40);
    program.show(&pane, 400, 300);
    desk.talk(&mut program);
    desk.at(AT_REST * 2);

    for (after, x) in [(16, 950), (32, 1150), (48, 1350)] {
        desk.point_at(x, 40);

        let stale = desk.at(AT_REST * 2 + Duration::from_millis(after));
        let pictures = desk.pictures();

        assert!(stale.is_on("DP-2"), "{after} ms");
        assert!(!pictures.is_empty(), "{after} ms");

        for picture in pictures {
            let share = f64::from(x - picture.origin.x) / f64::from(picture.size.width);

            assert!((share - 0.75).abs() < 0.02, "{after} ms: {picture:?}");
        }
    }
}

#[test]
fn a_notice_goes_away_without_a_look_at_the_other_screen() {
    for style in [Movement::Flow, Movement::Hinge, Movement::Depth] {
        let plan = |passage| {
            let goes = Rect::new(1700, 900, 200, 100);

            styles::plan(
                style,
                Case::Notice(Edge::Right),
                Stand {
                    goes,
                    card: goes,
                    screen: Rect::new(0, 0, 1920, 1080),
                },
                passage,
            )
        };

        for passage in [Passage::Comes, Passage::Goes] {
            assert_eq!(plan(passage).within, Some(Rect::new(0, 0, 1920, 1080)));
        }
    }
}

#[test]
fn a_window_that_closes_over_another_is_seen_going_above_it() {
    for style in STYLES {
        let mut desk = Desk::moving_as(style);

        let mut behind = desk.enter();
        let mut program = desk.enter();

        let below = behind.opened(&mut desk, 800, 600);
        let above = program.opened(&mut desk, 400, 300);

        desk.at(Duration::ZERO);
        desk.at(AT_REST);

        above.toplevel.destroy();
        above.shell.destroy();
        above.surface.destroy();
        desk.talk(&mut program);
        desk.at(AT_REST);
        behind.show(&below, 800, 600);
        desk.talk(&mut behind);
        desk.at(AT_REST + HALF_WAY / 2);

        let pictures = desk.pictures();

        assert_eq!(pictures.len(), 2, "{style:?}");
        assert!(pictures[1].size.width <= 400, "{style:?}: {pictures:?}");
        assert!(desk.opacities()[1] > 0.0, "{style:?}");
    }
}

#[test]
fn in_every_style_a_notice_comes_and_goes_on_its_own_screen_alone() {
    const STEP: Duration = Duration::from_millis(15);
    const STEPS: u32 = 40;

    for style in STYLES {
        let mut desk = Desk::moving_as(style);

        desk.shell
            .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);

        let first = desk.shell.screens[0].area;
        let mut program = desk.let_in(Guest::Part);
        let stays_there = |desk: &mut Desk, since: Duration| {
            let mut was_seen = false;

            for step in 0..STEPS {
                desk.at(since + STEP * step);

                for picture in desk.pictures() {
                    was_seen = true;

                    assert_eq!(picture.shared_with(&first), Some(picture), "{style:?}");
                }
            }

            assert!(was_seen, "{style:?}");
        };

        program.shown_part(&mut desk, parts::notices);
        stays_there(&mut desk, Duration::ZERO);
        desk.at(AT_REST);
        drop(program);

        let mut other = desk.enter();

        desk.talk(&mut other);
        stays_there(&mut desk, AT_REST);
    }
}

#[test]
fn a_notice_whose_window_shrinks_to_its_card_as_it_comes_is_never_seen_stretched() {
    const FIRST: i32 = 400;
    const THEN: i32 = 60;

    for style in STYLES {
        let mut desk = Desk::moving_as(style);

        let mut program = desk.let_in(Guest::Part);

        let part = program.part(parts::notices);

        desk.talk(&mut program);

        let serial = program.heard.told_sizes.last().unwrap().0;

        program.show_part(&part, serial, (300, FIRST));
        desk.talk(&mut program);
        desk.at(Duration::ZERO);

        part.surface.attach(Some(&program.buffer(300, THEN)), 0, 0);
        part.surface.commit();
        desk.talk(&mut program);

        for step in 1..20 {
            desk.at(Duration::from_millis(15) * step);

            let tallest = desk
                .pictures()
                .iter()
                .map(|picture| picture.size.height)
                .max();

            assert!(tallest <= Some(THEN + THEN / 10), "{style:?} {tallest:?}");
        }
    }
}

#[test]
fn how_loud_it_is_fades_away_where_it_stood() {
    const STEP: Duration = Duration::from_millis(15);
    const STEPS: u32 = 20;

    for style in STYLES {
        let mut desk = Desk::moving_as(style);

        let mut shell = desk.let_in(parts::PART);

        let part = shell.shown_part(&mut desk, parts::level);

        desk.at(Duration::ZERO);
        desk.at(AT_REST);

        let stood = desk.pictures()[0];

        part.raw.destroy();
        part.surface.destroy();
        desk.talk(&mut shell);
        desk.at(AT_REST);

        let mut fading = 0;

        for step in 1..STEPS {
            desk.at(AT_REST + STEP * step);

            for (picture, opacity) in desk.pictures().into_iter().zip(desk.opacities()) {
                assert_eq!(picture.shared_with(&stood), Some(picture), "{style:?}");

                fading += u32::from(opacity > 0.05 && opacity < 0.95);
            }
        }

        let least = if style == Movement::Custom { 3 } else { 8 };

        assert!(fading >= least, "{style:?}: {fading}");

        desk.at(AT_REST * 2);

        assert!(desk.pictures().is_empty(), "{style:?}");
    }
}

#[test]
fn nothing_behind_a_question_or_a_dialog_moves_or_fades() {
    for style in STYLES {
        let mut desk = Desk::moving_as(style);

        let mut program = desk.enter();
        let mut shell = desk.let_in(parts::PART);

        let pane = program.opened(&mut desk, 400, 300);

        desk.at(Duration::ZERO);
        desk.at(AT_REST);

        let behind = desk.pictures()[0];
        let overlay = shell.shown_part(&mut desk, parts::overlay);
        let dialog = program.pane();

        dialog.toplevel.set_parent(Some(&pane.toplevel));
        desk.talk(&mut program);
        program.show(&dialog, 200, 100);
        desk.talk(&mut program);
        desk.at(AT_REST);

        for step in 1..20 {
            desk.at(AT_REST + Duration::from_millis(8) * step);

            assert_eq!(desk.pictures()[0], behind, "{style:?}");
            assert_eq!(desk.opacities()[0], 1.0, "{style:?}");

            if step == 1 {
                assert!(
                    desk.opacities()[1..].iter().all(|seen| *seen < 1.0),
                    "{style:?}"
                );
            }
        }

        overlay.raw.destroy();
        dialog.toplevel.destroy();
        desk.talk(&mut shell);
        desk.talk(&mut program);
        desk.at(AT_REST * 2);
        desk.at(AT_REST * 2 + HALF_WAY);

        assert_eq!(desk.pictures()[0], behind, "{style:?}");
        assert_eq!(desk.opacities()[0], 1.0, "{style:?}");
    }
}

#[test]
fn a_dialog_comes_forward_within_170_milliseconds_and_goes_within_120() {
    let mut desk = Desk::moving();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 600, 500);
    let dialog = program.pane();

    dialog.toplevel.set_parent(Some(&pane.toplevel));
    desk.talk(&mut program);
    desk.at(Duration::ZERO);
    desk.at(AT_REST);
    program.show(&dialog, 400, 300);
    desk.talk(&mut program);
    desk.at(AT_REST);

    let area = desk.areas()[1];

    desk.at(AT_REST + Duration::from_millis(20));

    let coming = desk.pictures()[1];

    assert!(coming.size.width < area.size.width && coming.size.width > area.size.width * 9 / 10);

    desk.at(AT_REST + Duration::from_millis(171));

    assert_eq!(desk.pictures()[1], area);

    dialog.toplevel.destroy();
    desk.talk(&mut program);
    desk.at(AT_REST * 2);
    desk.at(AT_REST * 2 + Duration::from_millis(60));

    assert_eq!(desk.pictures().len(), 2);

    desk.at(AT_REST * 2 + Duration::from_millis(121));

    assert_eq!(desk.pictures().len(), 1);
}

#[test]
fn a_window_that_changes_its_own_size_goes_with_each_picture_and_keeps_its_top() {
    let mut desk = Desk::moving();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 400, 300);

    desk.at(Duration::ZERO);
    desk.at(AT_REST);

    let at_first = desk.areas()[0];
    let middle = 2 * at_first.origin.x + at_first.size.width;

    for height in (301..=420)
        .step_by(7)
        .chain((290..420).rev().step_by(9))
        .chain([300])
    {
        let width = height + 100;

        program.show(&pane, width, height);
        desk.talk(&mut program);
        desk.at(AT_REST);

        let now = desk.areas()[0];

        assert_eq!(desk.pictures(), [now]);
        assert_eq!(now.size, Size { width, height });
        assert_eq!(now.origin.y, at_first.origin.y);
        assert!((0..=1).contains(&(middle - 2 * now.origin.x - width)));
    }

    assert_eq!(desk.areas(), [at_first]);
}
