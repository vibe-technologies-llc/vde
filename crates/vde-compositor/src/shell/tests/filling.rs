use std::time::Duration;

use vde_core::DmaBuf;
use wayland_client::protocol::{
    wl_compositor::WlCompositor, wl_region::WlRegion, wl_subcompositor::WlSubcompositor,
};
use wayland_protocols::wp::{
    linux_dmabuf::zv1::client::zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
    presentation_time::client::wp_presentation::WpPresentation,
    viewporter::client::wp_viewporter::WpViewporter,
};

use super::{Desk, Pane, Program, Stale, screen};
use crate::shell::{Haste, SurfaceId};

const WHOLE: (i32, i32) = (1000, 800);

fn filled(desk: &mut Desk, program: &mut Program) -> Pane {
    let pane = program.opened(desk, 10, 10);

    pane.toplevel.set_fullscreen(None);
    desk.talk(program);
    pane.surface
        .set_opaque_region(Some(&region(program, |region| {
            region.add(0, 0, WHOLE.0, WHOLE.1);
        })));
    program.show(&pane, WHOLE.0, WHOLE.1);
    desk.talk(program);
    settle(desk);
    pane
}

fn region(program: &Program, shape: impl FnOnce(&WlRegion)) -> WlRegion {
    let region = program
        .global::<WlCompositor>()
        .create_region(&program.handle, ());

    shape(&region);
    region
}

fn settle(desk: &mut Desk) -> Stale {
    desk.shell.was_stale(Duration::ZERO)
}

#[test]
fn a_new_picture_makes_only_the_screens_it_is_on_stale() {
    let mut desk = Desk::new();

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 10, 10);

    assert_eq!(settle(&mut desk), Stale::Everywhere);
    assert_eq!(settle(&mut desk), Stale::Nowhere);

    program.show(&pane, 10, 10);
    desk.talk(&mut program);

    let stale = settle(&mut desk);

    assert!(stale.is_on("DP-1"));
    assert!(!stale.is_on("DP-2"));

    program.show(&pane, 12, 10);
    desk.talk(&mut program);

    assert_eq!(settle(&mut desk), Stale::Everywhere);
}

#[test]
fn a_window_put_away_makes_nothing_stale() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 10, 10);

    pane.toplevel.set_minimized();
    desk.talk(&mut program);
    settle(&mut desk);
    program.show(&pane, 10, 10);
    desk.talk(&mut program);

    assert_eq!(settle(&mut desk), Stale::Nowhere);
}

#[test]
fn what_lies_below_a_window_that_fills_the_screen_makes_nothing_stale() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let below = program.opened(&mut desk, 10, 10);

    settle(&mut desk);

    let pane = filled(&mut desk, &mut program);

    assert!(desk.shell.what_fills("DP-1").is_some());
    assert_eq!(desk.shell.what_fills("DP-2"), None);

    below.surface.attach(Some(&program.buffer(10, 10)), 0, 0);
    below.surface.commit();
    desk.talk(&mut program);

    assert!(!settle(&mut desk).is_on("DP-1"));

    program.show(&pane, WHOLE.0, WHOLE.1);
    desk.talk(&mut program);

    assert!(settle(&mut desk).is_on("DP-1"));
}

#[test]
fn what_fills_a_screen_is_told_which_pictures_are_shown_as_they_are() {
    let mut desk = Desk::with_a_gpu(None);

    let mut program = desk.enter();

    desk.shell
        .shows_as_they_are("DP-1", [(DmaBuf::XRGB8888, DmaBuf::LINEAR)].into_iter());

    let pane = program.opened(&mut desk, 10, 10);

    program
        .global::<ZwpLinuxDmabufV1>()
        .get_surface_feedback(&pane.surface, &program.handle, ());
    desk.talk(&mut program);

    assert_eq!(program.heard.is_direct, [false]);

    pane.toplevel.set_fullscreen(None);
    desk.talk(&mut program);
    program.accept(&pane);
    pane.surface
        .attach(Some(&program.drawn(WHOLE.0, WHOLE.1)), 0, 0);
    pane.surface.commit();
    desk.talk(&mut program);
    settle(&mut desk);
    desk.talk(&mut program);

    assert_eq!(program.heard.is_direct, [false, true, false]);

    pane.toplevel.unset_fullscreen();
    desk.talk(&mut program);
    program.show(&pane, 10, 10);
    desk.talk(&mut program);
    settle(&mut desk);
    desk.talk(&mut program);

    assert_eq!(program.heard.is_direct, [false, true, false, false]);
}

#[test]
fn what_fills_a_screen_is_told_once_when_other_pictures_are_shown_as_they_are() {
    const PLAIN: (u32, u64) = (DmaBuf::XRGB8888, DmaBuf::LINEAR);

    let mut desk = Desk::with_a_gpu(None);

    let mut program = desk.enter();

    let pane = filled(&mut desk, &mut program);

    program
        .global::<ZwpLinuxDmabufV1>()
        .get_surface_feedback(&pane.surface, &program.handle, ());
    desk.talk(&mut program);

    let first = program.heard.is_direct.clone();

    desk.shell.shows_as_they_are("DP-1", [PLAIN].into_iter());
    desk.talk(&mut program);

    let told = program.heard.is_direct.clone();

    desk.shell.shows_as_they_are("DP-1", [PLAIN].into_iter());
    desk.talk(&mut program);

    let told_the_same = program.heard.is_direct.clone();

    desk.shell.shows_as_they_are("DP-1", [PLAIN; 0].into_iter());
    desk.talk(&mut program);

    assert_eq!(first, [false]);
    assert_eq!(told, [false, true, false]);
    assert_eq!(told_the_same, told);
    assert_eq!(program.heard.is_direct, [false, true, false, false]);
}

fn surface_at_the_top(desk: &Desk) -> SurfaceId {
    desk.shell.placed().last().unwrap().surface
}

#[test]
fn a_new_picture_says_that_it_alone_changed_and_anything_else_says_that_all_did() {
    let mut desk = Desk::new();

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 10, 10);
    let surface = surface_at_the_top(&desk);

    assert_eq!(settle(&mut desk).is_only_in("DP-1"), None);
    assert_eq!(settle(&mut desk).is_only_in("DP-1"), Some(Vec::new()));

    program.show(&pane, 10, 10);
    desk.talk(&mut program);

    let stale = settle(&mut desk);

    assert_eq!(stale.is_only_in("DP-1"), Some(vec![surface]));
    assert_eq!(stale.is_only_in("DP-2"), Some(Vec::new()));

    program.show(&pane, 12, 10);
    desk.talk(&mut program);

    assert_eq!(settle(&mut desk).is_only_in("DP-1"), None);
}

#[test]
fn a_game_that_says_the_same_again_with_each_picture_is_drawn_once_and_on_its_screen_only() {
    const FROM_THE_CORNER: [f64; 4] = [0.0, 0.0, 500.0, 400.0];

    let mut desk = Desk::new();

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);

    let mut program = desk.enter();

    let pane = filled(&mut desk, &mut program);
    let part = program
        .global::<WlCompositor>()
        .create_surface(&program.handle, ());

    let place = program.global::<WlSubcompositor>().get_subsurface(
        &part,
        &pane.surface,
        &program.handle,
        (),
    );
    let viewport = program
        .global::<WpViewporter>()
        .get_viewport(&part, &program.handle, ());

    let says = |at: (i32, i32), size: (i32, i32)| {
        let [x, y, width, height] = FROM_THE_CORNER;

        place.set_position(at.0, at.1);
        place.place_above(&pane.surface);
        viewport.set_source(x, y, width, height);
        viewport.set_destination(size.0, size.1);
        part.commit();
        pane.shell.set_window_geometry(0, 0, WHOLE.0, WHOLE.1);
        pane.surface.commit();
    };

    place.set_desync();
    part.attach(Some(&program.buffer(WHOLE.0, WHOLE.1)), 0, 0);
    says((0, 0), WHOLE);
    desk.talk(&mut program);

    assert_eq!(settle(&mut desk), Stale::Everywhere);

    part.attach(Some(&program.buffer(WHOLE.0, WHOLE.1)), 0, 0);
    part.commit();
    desk.talk(&mut program);

    let stale = settle(&mut desk);

    assert!(stale.is_on("DP-1"));
    assert!(!stale.is_on("DP-2"));

    says((0, 0), WHOLE);
    desk.talk(&mut program);

    assert_eq!(settle(&mut desk), Stale::Nowhere);

    says((5, 0), WHOLE);
    desk.talk(&mut program);

    assert_eq!(settle(&mut desk), Stale::Everywhere);

    says((5, 0), (500, 400));
    desk.talk(&mut program);

    assert_eq!(settle(&mut desk), Stale::Everywhere);
}

#[test]
fn a_game_that_says_with_each_picture_that_it_has_no_parent_is_drawn_once_and_on_its_screen_only() {
    let mut desk = Desk::new();

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);

    let mut program = desk.enter();

    let pane = filled(&mut desk, &mut program);

    program.show(&pane, WHOLE.0, WHOLE.1);
    pane.toplevel.set_parent(None);
    desk.talk(&mut program);

    let stale = settle(&mut desk);

    assert!(stale.is_on("DP-1"));
    assert!(!stale.is_on("DP-2"));

    pane.toplevel.set_parent(None);
    desk.talk(&mut program);

    assert_eq!(settle(&mut desk), Stale::Nowhere);
}

#[test]
fn a_window_is_drawn_anew_with_another_parent_and_not_when_it_says_the_same_one_again() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let parent = program.opened(&mut desk, 400, 300);
    let child = program.opened(&mut desk, 40, 40);

    settle(&mut desk);

    for (said, stale) in [
        (Some(&parent.toplevel), Stale::Everywhere),
        (Some(&parent.toplevel), Stale::Nowhere),
        (None, Stale::Everywhere),
        (None, Stale::Nowhere),
    ] {
        child.toplevel.set_parent(said);
        desk.talk(&mut program);

        assert_eq!(settle(&mut desk), stale);
    }
}

#[test]
fn a_program_that_asks_when_to_draw_is_answered_though_nothing_changed() {
    let mut desk = Desk::new();

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);

    let mut program = desk.enter();

    let pane = filled(&mut desk, &mut program);

    pane.surface.commit();
    desk.talk(&mut program);

    assert_eq!(settle(&mut desk), Stale::Nowhere);

    pane.surface.frame(&program.handle, ());
    pane.surface.commit();
    desk.talk(&mut program);

    let stale = settle(&mut desk);

    assert!(stale.is_on("DP-1"));
    assert!(!stale.is_on("DP-2"));
}

#[test]
fn a_picture_that_may_be_raised_is_told_its_layouts_once_until_another_takes_its_place() {
    const PLAIN: [(u32, u64); 1] = [(DmaBuf::XRGB8888, DmaBuf::LINEAR)];

    let mut desk = Desk::with_a_gpu(None);

    let mut program = desk.enter();

    let first = program.opened(&mut desk, 10, 10);
    let film = surface_at_the_top(&desk);
    let _second = program.opened(&mut desk, 10, 10);
    let other = surface_at_the_top(&desk);

    program
        .global::<ZwpLinuxDmabufV1>()
        .get_surface_feedback(&first.surface, &program.handle, ());
    desk.talk(&mut program);

    assert_eq!(program.heard.is_direct, [false]);

    desk.shell.shows_above("DP-1", PLAIN.into_iter());

    for _ in 0..3 {
        desk.shell.may_be_raised("DP-1", film);
    }

    desk.talk(&mut program);

    assert_eq!(program.heard.is_direct, [false, true, false]);

    desk.shell.may_be_raised("DP-1", other);
    desk.talk(&mut program);

    assert_eq!(program.heard.is_direct, [false, true, false, false]);
}

#[test]
fn only_a_picture_shown_as_it_is_is_told_to_be_shown_without_a_copy() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 10, 10);
    let surface = surface_at_the_top(&desk);

    for as_they_are in [vec![surface], vec![SurfaceId(u64::MAX)], Vec::new()] {
        program
            .global::<WpPresentation>()
            .feedback(&pane.surface, &program.handle, ());
        program.show(&pane, 10, 10);
        desk.talk(&mut program);

        let mut due = desk.shell.due_on("DP-1");

        due.are_shown_as_they_are(as_they_are);
        due.was_shown(Duration::ZERO, Duration::ZERO, Haste::AtTheBeat);
        desk.talk(&mut program);
    }

    assert_eq!(program.heard.was_copied, [false, true, true]);
}

#[test]
fn only_an_opaque_window_may_be_raised_and_only_while_the_screen_is_at_rest() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 10, 10);
    let surface = surface_at_the_top(&desk);

    settle(&mut desk);
    pane.surface.set_opaque_region(None);
    pane.surface.commit();
    desk.talk(&mut program);

    assert!(!desk.shell.is_an_opaque_window(surface));

    let whole = region(&program, |region| region.add(0, 0, 10, 10));

    pane.surface.set_opaque_region(Some(&whole));
    pane.surface.commit();
    desk.talk(&mut program);

    assert!(desk.shell.is_an_opaque_window(surface));
    assert!(!desk.shell.is_an_opaque_window(SurfaceId(u64::MAX)));
    assert!(desk.shell.is_at_rest_on("DP-1"));
    assert!(!desk.shell.is_at_rest_on("DP-9"));

    desk.shell.show_all_windows_or_not();

    assert!(!desk.shell.is_at_rest_on("DP-1"));
}

#[test]
fn a_window_one_can_see_through_fills_a_screen_only_where_it_says_it_is_opaque() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = filled(&mut desk, &mut program);
    let with_a_hole = region(&program, |region| {
        region.add(0, 0, WHOLE.0, WHOLE.1);
        region.subtract(5, 5, 1, 1);
    });

    for see_through in [None, Some(&with_a_hole)] {
        assert!(desk.shell.what_fills("DP-1").is_some());

        pane.surface.set_opaque_region(see_through);
        pane.surface.commit();
        desk.talk(&mut program);

        assert_eq!(desk.shell.what_fills("DP-1"), None);

        let whole = region(&program, |region| region.add(0, 0, WHOLE.0, WHOLE.1));

        pane.surface.set_opaque_region(Some(&whole));
        pane.surface.commit();
        desk.talk(&mut program);
    }
}

#[test]
fn a_new_picture_of_the_pointer_makes_nothing_stale_and_counts_as_a_move() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let (_, pointer) = program.seat();
    let _pane = program.opened(&mut desk, 200, 100);
    let look = program.surface();

    desk.point_at(410, 360);
    pointer.set_cursor(0, Some(&look), 3, 4);
    desk.talk(&mut program);
    settle(&mut desk);
    desk.shell.has_the_pointer_moved();

    for side in [8, 8, 24] {
        look.attach(Some(&program.buffer(side, side)), 0, 0);
        look.commit();
        desk.talk(&mut program);

        assert_eq!(settle(&mut desk), Stale::Nowhere, "{side}");
        assert!(desk.shell.has_the_pointer_moved(), "{side}");
    }

    look.attach(None, 0, 0);
    look.commit();
    desk.talk(&mut program);

    assert_eq!(settle(&mut desk), Stale::Nowhere);
    assert!(desk.shell.has_the_pointer_moved());
}

#[test]
fn a_frame_of_the_pointer_alone_answers_the_cursor_and_no_window() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let (_, pointer) = program.seat();
    let pane = program.opened(&mut desk, 200, 100);
    let look = program.surface();

    desk.point_at(410, 360);
    pointer.set_cursor(0, Some(&look), 3, 4);
    desk.talk(&mut program);

    for surface in [&look, &pane.surface] {
        program
            .global::<WpPresentation>()
            .feedback(surface, &program.handle, ());
        surface.commit();
    }

    desk.talk(&mut program);

    let mut due = desk.shell.due_of_the_cursors_on("DP-1");

    due.was_shown(Duration::ZERO, Duration::ZERO, Haste::AtTheBeat);
    desk.talk(&mut program);

    assert_eq!(program.heard.was_copied.len(), 1);
    assert!(!desk.shell.due_on("DP-1").is_empty());
}
