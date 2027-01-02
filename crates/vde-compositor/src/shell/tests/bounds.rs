use std::{
    fs,
    io::{IoSlice, pipe},
    mem::MaybeUninit,
    os::{
        fd::{AsFd, BorrowedFd},
        unix::net::{UnixListener, UnixStream},
    },
    sync::Arc,
    time::{Duration, Instant},
};

use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};
use vde_core::{DmaBuf, Rect, Size};
use vde_protocol::session_management::client::xdg_session_manager_v1::{
    Reason, XdgSessionManagerV1,
};
use wayland_client::{
    delegate_noop,
    protocol::{wl_compositor::WlCompositor, wl_output::WlOutput},
};
use wayland_protocols::{
    ext::{
        image_capture_source::v1::client::ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1,
        image_copy_capture::v1::client::ext_image_copy_capture_manager_v1::ExtImageCopyCaptureManagerV1,
    },
    wp::{
        linux_dmabuf::zv1::client::{
            zwp_linux_buffer_params_v1::Flags, zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
        },
        presentation_time::client::wp_presentation::WpPresentation,
        security_context::v1::client::{
            wp_security_context_manager_v1::WpSecurityContextManagerV1,
            wp_security_context_v1::WpSecurityContextV1,
        },
    },
    xdg::{
        shell::client::xdg_wm_base,
        toplevel_icon::v1::client::xdg_toplevel_icon_manager_v1::XdgToplevelIconManagerV1,
    },
};

use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1;

use super::{Desk, Guest, Heard, LEFT, Pointed, Program, parts::panel};
use crate::shell::{
    Haste, Visitor,
    tally::{Counts, Tally},
};

const MOST: u32 = 3;
const NO_MEMORY: u32 = 2;

delegate_noop!(Heard: WpSecurityContextManagerV1);
delegate_noop!(Heard: WpSecurityContextV1);

fn bounded(desk: &mut Desk) -> Program {
    bounded_to(desk, MOST)
}

fn bounded_to(desk: &mut Desk, most: u32) -> Program {
    desk.let_in_as(Visitor {
        tally: Arc::new(Tally::up_to([most; Counts::KINDS])),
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

#[test]
fn who_sends_more_open_files_than_are_asked_for_is_cut_off_alone() {
    const FDS_PER_BATCH: usize = 28;
    const BATCHES: usize = 40;

    let mut desk = Desk::new();

    let mut modest = desk.enter();
    let (client, server) = UnixStream::pair().unwrap();

    client
        .set_read_timeout(Some(Duration::from_millis(200)))
        .unwrap();
    client.set_nonblocking(true).unwrap();
    desk.display
        .handle()
        .insert_client(server, Arc::new(Visitor::from(Guest::Program)))
        .unwrap();

    let (read_end, _write_end) = pipe().unwrap();
    let mut disconnected = false;

    for batch in 0..BATCHES {
        let new_id = 2 + batch as u32;
        let mut msg = [0_u8; 12];

        msg[0..4].copy_from_slice(&1_u32.to_ne_bytes());
        msg[4..8].copy_from_slice(&(12_u32 << 16).to_ne_bytes());
        msg[8..12].copy_from_slice(&new_id.to_ne_bytes());

        let fds: Vec<BorrowedFd<'_>> = (0..FDS_PER_BATCH).map(|_| read_end.as_fd()).collect();
        let iov = [IoSlice::new(&msg)];
        let mut cmsg_space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(FDS_PER_BATCH))];

        let mut cmsg_buffer = SendAncillaryBuffer::new(&mut cmsg_space);

        cmsg_buffer.push(SendAncillaryMessage::ScmRights(&fds));

        if sendmsg(&client, &iov, &mut cmsg_buffer, SendFlags::NOSIGNAL).is_err() {
            disconnected = true;
            break;
        }

        let _ = desk.display.dispatch_clients(&mut desk.shell);
        let _ = desk.display.flush_clients();
    }

    let mut remaining = 0;

    desk.display
        .backend()
        .handle()
        .with_all_clients(|_| remaining += 1);

    assert!(
        disconnected || remaining == 1,
        "the client sending unrequested files stayed connected ({remaining} clients remain)"
    );

    desk.talk(&mut modest);
}

#[test]
fn who_sends_libwayland_ring_of_open_files_ahead_is_kept() {
    const FDS_PER_BATCH: usize = 28;
    const MOST_AHEAD: usize = 1024;

    let mut desk = Desk::new();

    let (client, server) = UnixStream::pair().unwrap();

    client
        .set_read_timeout(Some(Duration::from_millis(200)))
        .unwrap();
    client.set_nonblocking(true).unwrap();
    desk.display
        .handle()
        .insert_client(server, Arc::new(Visitor::from(Guest::Program)))
        .unwrap();

    let (read_end, _write_end) = pipe().unwrap();
    let mut header = [0_u8; 64];

    header[0..4].copy_from_slice(&1_u32.to_ne_bytes());
    header[4..8].copy_from_slice(&(64_u32 << 16).to_ne_bytes());

    let mut sent = 0;
    let mut offset = 0;

    while sent < MOST_AHEAD {
        let count = FDS_PER_BATCH.min(MOST_AHEAD - sent);
        let fds: Vec<BorrowedFd<'_>> = (0..count).map(|_| read_end.as_fd()).collect();
        let iov = [IoSlice::new(&header[offset..offset + 1])];
        let mut cmsg_space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(FDS_PER_BATCH))];

        let mut cmsg_buffer = SendAncillaryBuffer::new(&mut cmsg_space);

        cmsg_buffer.push(SendAncillaryMessage::ScmRights(&fds));
        sendmsg(&client, &iov, &mut cmsg_buffer, SendFlags::NOSIGNAL).unwrap();

        let _ = desk.display.dispatch_clients(&mut desk.shell);

        sent += count;
        offset += 1;
    }

    let mut count = 0;

    desk.display
        .backend()
        .handle()
        .with_all_clients(|_| count += 1);

    assert_eq!(count, 1);
}

#[test]
fn a_popup_chain_deeper_than_thirty_two_is_refused() {
    const DEEPEST: usize = 32;

    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 300, 200);
    let positioner = program.positioner(
        Rect::new(0, 0, 10, 10),
        Size {
            width: 20,
            height: 20,
        },
    );

    let mut chain = vec![program.menu(&pane.shell, &positioner, false)];

    for _ in 1..DEEPEST {
        let parent = chain.last().unwrap();

        chain.push(program.menu(&parent.shell, &positioner, false));
    }

    assert!(desk.is_heard_by(&mut program));

    let too_deep = chain.last().unwrap();
    let _extra = program.menu(&too_deep.shell, &positioner, false);

    assert!(!desk.is_heard_by(&mut program));
    assert_eq!(
        program.fault(),
        Some((
            "xdg_wm_base".to_owned(),
            xdg_wm_base::Error::InvalidPopupParent as u32
        ))
    );
}

#[test]
fn a_popup_chain_of_a_part_cannot_exceed_thirty_two() {
    const DEEPEST: usize = 32;

    let mut desk = Desk::new();

    let mut part = desk.let_in(Guest::Part);

    let surface = part.surface();
    let bar = panel(
        &part.global(),
        &surface,
        &part.global::<WlOutput>(),
        &part.handle,
    );
    let positioner = part.positioner(
        Rect::new(0, 0, 10, 10),
        Size {
            width: 20,
            height: 20,
        },
    );

    let mut chain = vec![part.made_menu(None, &positioner, |popup| bar.get_popup(popup))];

    for _ in 1..DEEPEST {
        let parent = chain.last().unwrap();

        chain.push(part.menu(&parent.shell, &positioner, false));
    }

    assert!(desk.is_heard_by(&mut part));

    let too_deep = chain.last().unwrap();
    let _extra = part.menu(&too_deep.shell, &positioner, false);

    assert!(!desk.is_heard_by(&mut part));
    assert_eq!(
        part.fault(),
        Some((
            "xdg_wm_base".to_owned(),
            xdg_wm_base::Error::InvalidPopupParent as u32
        ))
    );
}

#[test]
fn a_wide_tree_of_popups_dismisses_swiftly() {
    const WIDE: usize = 1500;

    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 300, 200);
    let positioner = program.positioner(
        Rect::new(0, 0, 10, 10),
        Size {
            width: 20,
            height: 20,
        },
    );

    let _popups: Vec<_> = (0..WIDE)
        .map(|_| program.menu(&pane.shell, &positioner, false))
        .collect();

    desk.talk(&mut program);

    let root = desk.shell.placed()[0].surface;
    let started = Instant::now();

    desk.shell.dismiss_those_of(root);
    desk.shell.dismiss_strays();
    desk.talk(&mut program);

    assert!(
        started.elapsed() < Duration::from_secs(1),
        "dismissing {WIDE} popups took {:?}",
        started.elapsed()
    );
    assert_eq!(program.heard.dismissed, WIDE);
}

#[test]
fn who_keeps_more_dmabuf_params_than_a_program_may_is_cut_off_alone() {
    let mut desk = Desk::that_takes_films();

    let mut modest = bounded(&mut desk);
    let mut greedy = bounded(&mut desk);
    let mut reusing = bounded(&mut desk);
    let mut adding = bounded(&mut desk);
    let dmabuf = |program: &Program| program.global::<ZwpLinuxDmabufV1>();

    for _ in 0..2 * MOST {
        let params = dmabuf(&modest).create_params(&modest.handle, ());

        desk.talk(&mut modest);
        params.destroy();
        desk.talk(&mut modest);
    }

    let _params =
        [(); MOST as usize + 1].map(|()| dmabuf(&greedy).create_params(&greedy.handle, ()));

    assert_cut_off(&mut desk, &mut greedy, "zwp_linux_buffer_params_v1");

    let file = Program::memory(4);

    let _used = [(); MOST as usize + 1].map(|()| {
        let params = dmabuf(&reusing).create_params(&reusing.handle, ());

        params.add(file.as_fd(), 0, 0, 4, 0, 0);

        let buffer =
            params.create_immed(1, 1, DmaBuf::XRGB8888, Flags::empty(), &reusing.handle, ());

        buffer.destroy();
        params
    });

    assert_cut_off(&mut desk, &mut reusing, "zwp_linux_buffer_params_v1");

    let params = dmabuf(&adding).create_params(&adding.handle, ());

    for idx in 0..=MOST {
        let p = if idx < 4 {
            params.clone()
        } else {
            dmabuf(&adding).create_params(&adding.handle, ())
        };

        p.add(file.as_fd(), idx % 4, 0, 4, 0, 0);
    }

    assert_cut_off(&mut desk, &mut adding, "zwp_linux_buffer_params_v1");
    desk.talk(&mut modest);
}

#[test]
fn who_keeps_more_pointer_cursor_sessions_than_a_program_may_is_cut_off() {
    let mut desk = Desk::new();

    let mut modest = bounded(&mut desk);
    let mut greedy = bounded(&mut desk);
    let pointer_session = |program: &Program| {
        let source = program
            .global::<ExtOutputImageCaptureSourceManagerV1>()
            .create_source(&program.global::<WlOutput>(), &program.handle, ());
        let (_, pointer) = program.seat();

        program
            .global::<ExtImageCopyCaptureManagerV1>()
            .create_pointer_cursor_session(&source, &pointer, &program.handle, ())
    };

    for _ in 0..2 * MOST {
        pointer_session(&modest).destroy();
    }

    desk.talk(&mut modest);

    let _sessions = [(); MOST as usize + 1].map(|()| pointer_session(&greedy));

    assert_cut_off(
        &mut desk,
        &mut greedy,
        "ext_image_copy_capture_cursor_session_v1",
    );
    desk.talk(&mut modest);
}

#[test]
fn who_keeps_more_presentation_feedbacks_or_frame_callbacks_than_a_program_may_is_cut_off() {
    let mut desk = Desk::new();

    let mut modest = bounded(&mut desk);
    let mut greedy_feedback = bounded(&mut desk);
    let mut greedy_callback = bounded(&mut desk);
    let presentation = |program: &Program| program.global::<WpPresentation>();

    let modest_surface = modest.surface();
    let modest_presentation = presentation(&modest);

    for _ in 0..2 * MOST {
        let _feedback = modest_presentation.feedback(&modest_surface, &modest.handle, ());
        let _callback = modest_surface.frame(&modest.handle, ());

        modest_surface.commit();
        desk.talk(&mut modest);
        desk.shell.due_on("DP-1").was_shown(
            Duration::from_millis(16),
            Duration::from_millis(16),
            Haste::AtTheBeat,
        );
        desk.talk(&mut modest);
    }

    let fb_surface = greedy_feedback.surface();
    let fb_presentation = presentation(&greedy_feedback);

    let _feedbacks = [(); MOST as usize + 1]
        .map(|()| fb_presentation.feedback(&fb_surface, &greedy_feedback.handle, ()));

    assert_cut_off(&mut desk, &mut greedy_feedback, "wp_presentation_feedback");

    let cb_surface = greedy_callback.surface();
    let _callbacks =
        [(); MOST as usize + 1].map(|()| cb_surface.frame(&greedy_callback.handle, ()));

    assert_cut_off(&mut desk, &mut greedy_callback, "wl_callback");
}

#[test]
fn who_draws_on_and_on_where_nobody_looks_is_kept_and_hears_of_its_oldest_frames() {
    const SOME: u32 = 100;

    let mut desk = Desk::new();

    let mut unseen = bounded_to(&mut desk, SOME);

    let surface = unseen.surface();

    for _ in 0..3 * SOME {
        surface.frame(&unseen.handle, ());
        surface.commit();
        desk.talk(&mut unseen);
    }
}

#[test]
fn who_makes_more_virtual_keyboards_than_a_program_may_is_cut_off_alone() {
    let mut desk = Desk::new();

    let mut greedy = bounded(&mut desk);
    let mut modest = bounded(&mut desk);
    let make = |program: &Program| {
        program
            .global::<ZwpVirtualKeyboardManagerV1>()
            .create_virtual_keyboard(&program.global(), &program.handle, ())
    };

    for _ in 0..2 * MOST {
        make(&modest).destroy();
    }

    desk.talk(&mut modest);

    let _keyboards = [(); MOST as usize + 1].map(|()| make(&greedy));

    assert_cut_off(&mut desk, &mut greedy, "zwp_virtual_keyboard_v1");
    desk.talk(&mut modest);
}
