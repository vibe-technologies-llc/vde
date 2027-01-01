use std::{
    fs,
    io::pipe,
    os::{fd::AsFd, unix::net::UnixListener},
    sync::Arc,
};

use vde_protocol::session_management::client::xdg_session_manager_v1::{
    Reason, XdgSessionManagerV1,
};
use wayland_client::{delegate_noop, protocol::wl_compositor::WlCompositor};
use wayland_protocols::{
    wp::security_context::v1::client::{
        wp_security_context_manager_v1::WpSecurityContextManagerV1,
        wp_security_context_v1::WpSecurityContextV1,
    },
    xdg::toplevel_icon::v1::client::xdg_toplevel_icon_manager_v1::XdgToplevelIconManagerV1,
};

use super::{Desk, Guest, Heard, LEFT, Pointed, Program};
use crate::shell::{
    Visitor,
    tally::{Counts, Tally},
};

const MOST: u32 = 3;
const NO_MEMORY: u32 = 2;

delegate_noop!(Heard: WpSecurityContextManagerV1);
delegate_noop!(Heard: WpSecurityContextV1);

fn bounded(desk: &mut Desk) -> Program {
    desk.let_in_as(Visitor {
        tally: Arc::new(Tally::up_to([MOST; Counts::KINDS])),
        ..Guest::Program.into()
    })
}

fn assert_cut_off(desk: &mut Desk, program: &mut Program, by: &str) {
    assert!(!desk.is_heard_by(program));
    assert_eq!(program.fault(), Some((by.to_owned(), NO_MEMORY)));
}

#[test]
fn who_makes_more_surfaces_than_a_program_may_is_cut_off_alone() {
    let mut desk = Desk::new();

    let mut greedy = bounded(&mut desk);
    let mut modest = bounded(&mut desk);

    let _surfaces = [(); MOST as usize].map(|()| greedy.surface());
    let _others = [(); MOST as usize].map(|()| modest.surface());

    desk.talk(&mut greedy);

    let _one_more = greedy.surface();

    assert_cut_off(&mut desk, &mut greedy, "wl_surface");
    desk.talk(&mut modest);
}

#[test]
fn who_holds_more_files_than_a_program_may_is_cut_off_alone() {
    let mut desk = Desk::new();

    let mut greedy = bounded(&mut desk);
    let mut modest = bounded(&mut desk);

    let _buffers = [(); MOST as usize + 1].map(|()| greedy.buffer(1, 1));
    let _buffer = modest.buffer(1, 1);

    assert_cut_off(&mut desk, &mut greedy, "wl_shm");
    desk.talk(&mut modest);
}

#[test]
fn who_holds_more_steps_of_regions_than_a_program_may_is_cut_off_with_the_copies_counted() {
    let mut desk = Desk::new();

    let mut greedy = bounded(&mut desk);
    let mut copying = bounded(&mut desk);
    let mut modest = bounded(&mut desk);
    let region = |program: &Program| {
        program
            .global::<WlCompositor>()
            .create_region(&program.handle, ())
    };

    let shape = region(&modest);
    let surfaces = [(); MOST as usize].map(|()| modest.surface());

    (0..MOST as i32).for_each(|at| shape.add(at, 0, 1, 1));

    for surface in &surfaces {
        surface.set_input_region(Some(&shape));
        surface.set_opaque_region(Some(&shape));
        surface.commit();
    }

    desk.talk(&mut modest);

    let wide = region(&greedy);

    (0..=MOST as i32).for_each(|at| wide.add(at, 0, 1, 1));

    assert_cut_off(&mut desk, &mut greedy, "wl_region");

    let changing = region(&copying);
    let surface = copying.surface();

    changing.add(0, 0, 1, 1);
    changing.add(1, 0, 1, 1);
    surface.set_input_region(Some(&changing));
    changing.add(2, 0, 1, 1);

    assert_cut_off(&mut desk, &mut copying, "wl_region");

    shape.destroy();
    surfaces.iter().for_each(|surface| {
        surface.set_input_region(None);
        surface.set_opaque_region(None);
        surface.commit();
    });
    desk.talk(&mut modest);

    let another = region(&modest);

    (0..MOST as i32).for_each(|at| another.add(at, 0, 1, 1));
    desk.talk(&mut modest);
}

#[test]
fn who_makes_more_icons_than_a_program_may_is_cut_off_by_their_number_and_their_size() {
    let mut desk = Desk::new();

    let mut many = bounded(&mut desk);
    let mut large = bounded(&mut desk);
    let mut modest = bounded(&mut desk);
    let icon = |program: &Program| {
        program
            .global::<XdgToplevelIconManagerV1>()
            .create_icon(&program.handle, ())
    };

    let picture = modest.buffer(16, 16);

    for _ in 0..2 * MOST {
        let icon = icon(&modest);

        icon.add_buffer(&picture, 1);
        icon.add_buffer(&picture, 1);
        icon.destroy();
        desk.talk(&mut modest);
    }

    let _icons = [(); MOST as usize + 1].map(|()| icon(&many));

    assert_cut_off(&mut desk, &mut many, "xdg_toplevel_icon_v1");

    let picture = large.buffer(32, 32);

    icon(&large).add_buffer(&picture, 1);

    assert_cut_off(&mut desk, &mut large, "xdg_toplevel_icon_v1");
}

#[test]
fn who_opens_more_doors_or_sessions_than_a_program_may_is_cut_off() {
    let mut desk = Desk::new();

    let mut building = bounded(&mut desk);
    let mut keeping = bounded(&mut desk);
    let mut filming = bounded(&mut desk);

    let path = std::env::temp_dir().join(format!("vde-bounds-{}", std::process::id()));

    let _ = fs::remove_file(&path);

    let listener = UnixListener::bind(&path).unwrap();
    let (ends, _open) = pipe().unwrap();

    let makes = |program: &Program| {
        program
            .global::<WpSecurityContextManagerV1>()
            .create_listener(listener.as_fd(), ends.as_fd(), &program.handle, ())
    };

    for _ in 0..MOST {
        makes(&building).commit();
    }

    desk.talk(&mut building);

    assert_eq!(desk.shell.gates().len(), MOST as usize);

    let _one_more = makes(&building);

    assert_cut_off(&mut desk, &mut building, "wp_security_context_manager_v1");

    let sessions: XdgSessionManagerV1 = keeping.global();
    let _sessions = [(); MOST as usize + 1]
        .map(|()| sessions.get_session(Reason::Launch, None, &keeping.handle, ()));

    assert_cut_off(&mut desk, &mut keeping, "xdg_session_v1");

    for _ in 0..2 * MOST {
        filming.session_of_the_screen().destroy();
    }

    desk.talk(&mut filming);

    let _films = [(); MOST as usize + 1].map(|()| filming.session_of_the_screen());

    assert_cut_off(&mut desk, &mut filming, "ext_image_copy_capture_session_v1");

    let _ = fs::remove_file(path);
}

#[test]
fn what_a_program_gave_back_no_longer_counts() {
    let mut desk = Desk::new();

    let mut program = bounded(&mut desk);

    for _ in 0..5 * MOST {
        let surface = program.surface();
        let (pool, buffer) = program.pool_and_buffer(1, 1);

        desk.talk(&mut program);
        surface.destroy();
        buffer.destroy();
        pool.destroy();
        desk.talk(&mut program);
    }
}

#[test]
fn a_program_that_is_busy_is_not_thrown_out_while_the_mouse_moves_over_it() {
    const MOVES: usize = 20_000;

    let mut desk = Desk::new();

    let mut program = desk.enter();

    let (_keyboard, _pointer) = program.seat();
    let _pane = program.opened(&mut desk, 300, 200);

    desk.talk(&mut program);

    let area = desk.areas()[0];

    for at in 0..MOVES {
        desk.point_at(area.origin.x + 10 + at as i32 % 200, area.origin.y + 10);

        let _ = desk.display.flush_clients();
    }

    desk.press(LEFT);

    for _ in 0..MOVES {
        desk.talk(&mut program);

        if matches!(program.heard.pointed.last(), Some(Pointed::Button { .. })) {
            return;
        }
    }

    panic!("the click never came");
}
