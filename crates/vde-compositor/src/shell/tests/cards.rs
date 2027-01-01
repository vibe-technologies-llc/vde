use std::{collections::HashSet, time::Duration};

use vde_core::{DmaBuf, Layout};
use wayland_client::protocol::{wl_buffer::WlBuffer, wl_output::WlOutput, wl_shm::Format};
use wayland_protocols::{
    ext::{
        foreign_toplevel_list::v1::client::ext_foreign_toplevel_list_v1::ExtForeignToplevelListV1,
        image_capture_source::v1::client::{
            ext_foreign_toplevel_image_capture_source_manager_v1::ExtForeignToplevelImageCaptureSourceManagerV1,
            ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1,
        },
        image_copy_capture::v1::client::{
            ext_image_copy_capture_frame_v1::FailureReason,
            ext_image_copy_capture_session_v1::ExtImageCopyCaptureSessionV1,
        },
    },
    wp::linux_dmabuf::zv1::client::{
        zwp_linux_buffer_params_v1::Flags, zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
    },
};
use wayland_protocols_wlr::screencopy::v1::client::zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1;

use super::{
    Desk, LEFT, PLAIN, Pane, Program,
    capture::{Constraint, Taken},
    only_card, screen,
};
use crate::shell::KnownCard;

const OF_PROGRAMS: u64 = 7;
const BESIDE_IT: u64 = 8;
const TILED: Layout = Layout {
    modifier: 1234,
    ..PLAIN
};
const TILED_BESIDE: Layout = Layout {
    modifier: 5678,
    ..PLAIN
};
const WINDOW: (i32, i32) = (200, 100);

fn card_beside(drawn_on: &[Layout], screens: &[&str]) -> KnownCard {
    KnownCard {
        device: Some(BESIDE_IT),
        drawn_on: drawn_on.into(),
        screens: screens.iter().map(|name| (*name).to_owned()).collect(),
        draws_for_programs: false,
    }
}

fn two_cards() -> Vec<KnownCard> {
    vec![
        only_card(OF_PROGRAMS, vec![PLAIN, TILED]),
        card_beside(&[PLAIN, TILED_BESIDE], &["DP-2"]),
    ]
}

fn desk_of_two_cards() -> Desk {
    let mut desk = Desk::with_a_gpu(None);

    desk.shell.knows_the_cards(two_cards());
    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);
    settle(&mut desk);
    desk
}

fn settle(desk: &mut Desk) {
    desk.shell.was_stale(Duration::ZERO);
}

fn told((width, height): (u32, u32), device: u64, modifiers: &[u64]) -> Vec<Constraint> {
    vec![
        Constraint::Size(width, height),
        Constraint::InMemory(Format::Xrgb8888),
        Constraint::InMemory(Format::Argb8888),
        Constraint::InMemory(Format::Xrgb2101010),
        Constraint::InMemory(Format::Argb2101010),
        Constraint::Device(device),
        Constraint::Drawable(DmaBuf::XRGB8888, modifiers.to_vec()),
        Constraint::Done,
    ]
}

fn session_of_screen(program: &Program, place: usize) -> ExtImageCopyCaptureSessionV1 {
    let source = program
        .global::<ExtOutputImageCaptureSourceManagerV1>()
        .create_source(&program.nth_global::<WlOutput>(place), &program.handle, ());

    program.session(&source)
}

fn laid_out(program: &Program, (width, height): (i32, i32), modifier: u64) -> WlBuffer {
    program
        .params(64 * height as usize, 0, modifier)
        .create_immed(
            width,
            height,
            DmaBuf::XRGB8888,
            Flags::empty(),
            &program.handle,
            (),
        )
}

fn taken_on(desk: &mut Desk, screen: &str) -> usize {
    let due = desk.shell.captures_due(screen, &HashSet::new());
    let count = due.len();

    for capture in due {
        capture.was_taken(Duration::from_secs(1), None);
    }

    count
}

struct Filmed {
    program: Program,
    pane: Pane,
    film: Program,
    session: ExtImageCopyCaptureSessionV1,
}

fn a_filmed_window(desk: &mut Desk) -> Filmed {
    let mut program = desk.enter();

    let _pointer = program.seat();
    let pane = program.opened(desk, WINDOW.0, WINDOW.1);

    settle(desk);

    let mut film = desk.enter();

    let _list: ExtForeignToplevelListV1 = film.global();

    desk.talk(&mut film);

    let source = film
        .global::<ExtForeignToplevelImageCaptureSourceManagerV1>()
        .create_source(&film.heard.listed[0], &film.handle, ());
    let session = film.session(&source);

    desk.talk(&mut film);

    Filmed {
        program,
        pane,
        film,
        session,
    }
}

impl Filmed {
    fn goes_to_the_other_screen(&mut self, desk: &mut Desk) {
        let area = desk.areas()[0];

        desk.point_at(area.origin.x + 100, area.origin.y + 10);
        desk.press(LEFT);
        self.pane.toplevel._move(&self.program.global(), 0);
        desk.talk(&mut self.program);
        desk.point_at(1500, 300);
        desk.release(LEFT);
        desk.talk(&mut self.program);
        settle(desk);
        desk.talk(&mut self.film);
    }
}

#[test]
fn a_session_names_the_card_that_draws_its_screen() {
    let mut desk = desk_of_two_cards();

    let mut first = desk.enter();
    let mut second = desk.enter();

    let _of_the_first = session_of_screen(&first, 0);
    let _of_the_second = session_of_screen(&second, 1);

    desk.talk(&mut first);
    desk.talk(&mut second);

    assert_eq!(
        first.heard.constraints,
        told((1000, 800), OF_PROGRAMS, &[PLAIN.modifier, TILED.modifier])
    );
    assert_eq!(
        second.heard.constraints,
        told(
            (1000, 800),
            BESIDE_IT,
            &[PLAIN.modifier, TILED_BESIDE.modifier]
        )
    );
}

#[test]
fn a_screen_is_filmed_into_what_its_own_card_draws_on_and_into_nothing_else() {
    let mut desk = desk_of_two_cards();

    let mut program = desk.enter();

    let session = session_of_screen(&program, 1);
    let of_its_card = laid_out(&program, (1000, 800), TILED_BESIDE.modifier);
    let of_another = laid_out(&program, (1000, 800), TILED.modifier);

    let fits = program.capture_into(&session, &of_its_card);

    desk.talk(&mut program);

    assert_eq!(taken_on(&mut desk, "DP-2"), 1);

    desk.talk(&mut program);
    fits.destroy();

    let _refused = program.capture_into(&session, &of_another);

    desk.talk(&mut program);
    desk.shell.has_another_picture_to_capture();

    assert_eq!(taken_on(&mut desk, "DP-2"), 0);

    desk.talk(&mut program);

    assert!(program.fault().is_none());
    assert_eq!(program.heard.refusals, [FailureReason::BufferConstraints]);
}

#[test]
fn a_window_that_moves_to_the_other_cards_screen_has_its_session_told_anew() {
    let mut desk = desk_of_two_cards();

    let mut filmed = a_filmed_window(&mut desk);

    let size = (WINDOW.0 as u32, WINDOW.1 as u32);
    let before = laid_out(&filmed.film, WINDOW, TILED.modifier);

    assert_eq!(
        filmed.film.heard.constraints,
        told(size, OF_PROGRAMS, &[PLAIN.modifier, TILED.modifier])
    );

    filmed.film.heard.constraints.clear();
    filmed.goes_to_the_other_screen(&mut desk);

    assert_eq!(
        filmed.film.heard.constraints,
        told(size, BESIDE_IT, &[PLAIN.modifier, TILED_BESIDE.modifier])
    );

    let refused = filmed.film.capture_into(&filmed.session, &before);

    desk.talk(&mut filmed.film);

    assert_eq!(taken_on(&mut desk, "DP-2"), 0);

    desk.talk(&mut filmed.film);

    assert_eq!(
        filmed.film.heard.refusals,
        [FailureReason::BufferConstraints]
    );

    refused.destroy();

    let after = laid_out(&filmed.film, WINDOW, TILED_BESIDE.modifier);
    let _taken = filmed.film.capture_into(&filmed.session, &after);

    desk.talk(&mut filmed.film);

    assert_eq!(taken_on(&mut desk, "DP-2"), 1);
}

#[test]
fn a_picture_asked_for_before_the_window_moved_is_refused_and_not_left_waiting() {
    let mut desk = desk_of_two_cards();

    let mut filmed = a_filmed_window(&mut desk);

    let before = laid_out(&filmed.film, WINDOW, TILED.modifier);
    let first = filmed.film.capture_into(&filmed.session, &before);

    desk.talk(&mut filmed.film);

    assert_eq!(taken_on(&mut desk, "DP-1"), 1);

    desk.talk(&mut filmed.film);
    first.destroy();

    let _waiting = filmed.film.capture_into(&filmed.session, &before);

    desk.talk(&mut filmed.film);
    filmed.goes_to_the_other_screen(&mut desk);

    assert_eq!(taken_on(&mut desk, "DP-1"), 0);
    assert_eq!(taken_on(&mut desk, "DP-2"), 0);

    desk.talk(&mut filmed.film);

    assert_eq!(
        filmed.film.heard.refusals,
        [FailureReason::BufferConstraints]
    );
}

#[test]
fn a_session_is_told_anew_once_its_screen_hangs_on_another_card_or_its_card_is_gone() {
    let mut desk = desk_of_two_cards();

    let mut program = desk.enter();

    let _session = session_of_screen(&program, 1);

    desk.talk(&mut program);
    program.heard.constraints.clear();

    desk.shell.knows_the_cards(vec![KnownCard {
        screens: vec!["DP-1".to_owned(), "DP-2".to_owned()],
        ..only_card(OF_PROGRAMS, vec![PLAIN, TILED])
    }]);
    settle(&mut desk);
    desk.talk(&mut program);

    assert_eq!(
        program.heard.constraints,
        told((1000, 800), OF_PROGRAMS, &[PLAIN.modifier, TILED.modifier])
    );

    let _made_too_late = laid_out(&program, (1000, 800), TILED_BESIDE.modifier);

    desk.talk(&mut program);

    assert!(program.fault().is_none());
}

#[test]
fn one_card_is_named_once_however_often_it_is_told_of() {
    let mut desk = Desk::with_a_gpu(None);
    let cards = || vec![only_card(OF_PROGRAMS, vec![PLAIN, TILED])];

    desk.shell.knows_the_cards(cards());
    settle(&mut desk);

    let mut program = desk.enter();

    let _session = session_of_screen(&program, 0);

    desk.talk(&mut program);

    for _ in 0..3 {
        desk.shell.knows_the_cards(cards());
        desk.shell.show_on(vec![screen("DP-1", 1.0)]);
        settle(&mut desk);
        desk.talk(&mut program);
    }

    assert_eq!(
        program.heard.constraints,
        told((1000, 800), OF_PROGRAMS, &[PLAIN.modifier, TILED.modifier])
    );
}

#[test]
fn memory_no_card_was_ever_named_for_is_still_refused() {
    const OF_NOBODY: u64 = 4321;

    let mut desk = desk_of_two_cards();

    let mut program = desk.enter();

    for modifier in [TILED_BESIDE.modifier, OF_NOBODY] {
        program
            .params(256, 0, modifier)
            .create(8, 4, DmaBuf::XRGB8888, Flags::empty());
    }

    desk.talk(&mut program);

    assert_eq!(program.heard.made.len(), 1);
    assert_eq!(program.heard.failed, 1);
}

fn older_offers(desk: &mut Desk, place: usize) -> Vec<Taken> {
    let mut program = desk.enter();

    let _frame = program.global::<ZwlrScreencopyManagerV1>().capture_output(
        0,
        &program.nth_global::<WlOutput>(place),
        &program.handle,
        (),
    );

    desk.talk(&mut program);
    program.heard.taken
}

#[test]
fn an_older_capture_offers_memory_of_the_card_only_where_it_draws_on_all_a_program_may_bring() {
    let in_memory = || Taken::Offered(1000, 800, 4000);
    let drawn = || Taken::OfferedDrawn(DmaBuf::XRGB8888);

    let mut desk = desk_of_two_cards();

    assert_eq!(older_offers(&mut desk, 0), [in_memory(), drawn()]);
    assert_eq!(older_offers(&mut desk, 1), [in_memory()]);

    desk.shell.knows_the_cards(vec![
        only_card(OF_PROGRAMS, vec![PLAIN, TILED]),
        card_beside(&[TILED, TILED_BESIDE, PLAIN], &["DP-2"]),
    ]);

    assert_eq!(older_offers(&mut desk, 1), [in_memory(), drawn()]);
}

fn advised_while_it_fills(place: usize, cards: Option<Vec<KnownCard>>) -> (Desk, Program) {
    let mut desk = Desk::with_a_gpu(None);

    if let Some(cards) = cards {
        desk.shell.knows_the_cards(cards);
    }

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);

    for name in ["DP-1", "DP-2"] {
        desk.shell
            .shows_as_they_are(name, [(PLAIN.format, PLAIN.modifier)].into_iter());
    }

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 10, 10);

    pane.toplevel
        .set_fullscreen(Some(&program.nth_global::<WlOutput>(place)));
    desk.talk(&mut program);
    program.accept(&pane);
    pane.surface.attach(Some(&program.drawn(1000, 800)), 0, 0);
    pane.surface.commit();
    desk.talk(&mut program);
    settle(&mut desk);
    program
        .global::<ZwpLinuxDmabufV1>()
        .get_surface_feedback(&pane.surface, &program.handle, ());
    desk.talk(&mut program);

    (desk, program)
}

#[test]
fn feedback_names_the_card_whose_screen_shows_the_window_as_it_is() {
    let of_programs = rustix::fs::makedev(226, 128);
    let cards = || {
        vec![
            only_card(of_programs, vec![PLAIN, TILED]),
            card_beside(&[PLAIN], &["DP-2"]),
        ]
    };
    let heard = |(_, program): (Desk, Program)| (program.heard.is_direct, program.heard.targets);

    assert_eq!(
        heard(advised_while_it_fills(1, Some(cards()))),
        (vec![true, false], vec![BESIDE_IT, of_programs])
    );
    assert_eq!(
        heard(advised_while_it_fills(0, Some(cards()))),
        (vec![true, false], vec![of_programs, of_programs])
    );
    assert_eq!(
        heard(advised_while_it_fills(0, Some(cards()))),
        heard(advised_while_it_fills(0, None))
    );
}

#[test]
fn feedback_is_given_again_once_the_screen_a_window_fills_hangs_on_another_card() {
    let of_programs = rustix::fs::makedev(226, 128);
    let of_all = KnownCard {
        screens: vec!["DP-1".to_owned(), "DP-2".to_owned()],
        ..only_card(of_programs, vec![PLAIN])
    };
    let (mut desk, mut program) = advised_while_it_fills(1, Some(vec![of_all.clone()]));

    program.heard.targets.clear();
    desk.shell.knows_the_cards(vec![of_all]);
    desk.talk(&mut program);

    assert_eq!(program.heard.targets, []);

    desk.shell.knows_the_cards(vec![
        only_card(of_programs, vec![PLAIN]),
        card_beside(&[PLAIN], &["DP-2"]),
    ]);
    desk.talk(&mut program);

    assert_eq!(program.heard.targets, [BESIDE_IT, of_programs]);
}
