use std::time::Duration;

use vde_color::{Display as Panel, Primaries};
use vde_core::{DmaBuf, Layout, Rect, Size, Turn};
use vde_protocol::client::{
    vde_film_colour_v1::{self, Curve, Primaries as Corners, VdeFilmColourV1},
    vde_film_colours_v1::VdeFilmColoursV1,
    vde_shell_v1::VdeShellV1,
};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop,
    protocol::{
        wl_buffer::WlBuffer,
        wl_output::{Transform, WlOutput},
        wl_shm::Format,
    },
};
use wayland_protocols::ext::{
    foreign_toplevel_list::v1::client::{
        ext_foreign_toplevel_handle_v1::{self, ExtForeignToplevelHandleV1},
        ext_foreign_toplevel_list_v1::{self, ExtForeignToplevelListV1},
    },
    image_capture_source::v1::client::{
        ext_foreign_toplevel_image_capture_source_manager_v1::ExtForeignToplevelImageCaptureSourceManagerV1,
        ext_image_capture_source_v1::ExtImageCaptureSourceV1,
        ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1,
    },
    image_copy_capture::v1::client::{
        ext_image_copy_capture_frame_v1::{self, ExtImageCopyCaptureFrameV1},
        ext_image_copy_capture_manager_v1::{ExtImageCopyCaptureManagerV1, Options},
        ext_image_copy_capture_session_v1::{self, ExtImageCopyCaptureSessionV1},
    },
};
use wayland_protocols_wlr::screencopy::v1::client::{
    zwlr_screencopy_frame_v1::{self, ZwlrScreencopyFrameV1},
    zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1,
};

use super::{Desk, Heard, PLAIN, Program, only_card, screen, watcher::watching};
use crate::shell::{Guest, Shown, Subject};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilmEvent {
    Light {
        is_hdr: bool,
        white_nits: u32,
        least_ten_thousandths: u32,
        brightest_nits: u32,
    },
    Primaries([(i32, i32); 4]),
    Done,
    SessionDone,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Taken {
    Size(u32, u32),
    Drawable(u32, usize),
    AllIsSaid,
    Stopped,
    Ready,
    Failed,
    Offered(u32, u32, u32),
    OfferedDrawn(u32),
    Window(String),
    Closed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Constraint {
    Size(u32, u32),
    InMemory(Format),
    Device(u64),
    Drawable(u32, Vec<u64>),
    Done,
}

impl Constraint {
    fn of(event: &ext_image_copy_capture_session_v1::Event) -> Option<Self> {
        use ext_image_copy_capture_session_v1::Event;

        Some(match event {
            Event::BufferSize { width, height } => Self::Size(*width, *height),

            Event::ShmFormat {
                format: WEnum::Value(format),
            } => Self::InMemory(*format),

            Event::DmabufDevice { device } => Self::Device(number_of(device)),

            Event::DmabufFormat { format, modifiers } => Self::Drawable(
                *format,
                modifiers
                    .as_chunks()
                    .0
                    .iter()
                    .map(|one| u64::from_ne_bytes(*one))
                    .collect(),
            ),

            Event::Done => Self::Done,
            _ => return None,
        })
    }
}

pub fn number_of(bytes: &[u8]) -> u64 {
    u64::from_ne_bytes(bytes.try_into().unwrap())
}

impl Dispatch<ExtImageCopyCaptureSessionV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ExtImageCopyCaptureSessionV1,
        event: ext_image_copy_capture_session_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_image_copy_capture_session_v1::Event;

        heard.constraints.extend(Constraint::of(&event));
        heard.taken.extend(match event {
            Event::BufferSize { width, height } => Some(Taken::Size(width, height)),

            Event::ShmFormat {
                format: WEnum::Value(format),
            } => {
                heard.capture_shm.push(format);
                None
            }

            Event::DmabufFormat { format, modifiers } => {
                Some(Taken::Drawable(format, modifiers.len() / 8))
            }

            Event::Done => {
                heard.film_events.push(FilmEvent::SessionDone);
                Some(Taken::AllIsSaid)
            }

            Event::Stopped => Some(Taken::Stopped),
            _ => None,
        });
    }
}

impl Dispatch<VdeFilmColourV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &VdeFilmColourV1,
        event: vde_film_colour_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use vde_film_colour_v1::Event;

        heard.film_events.extend(match event {
            Event::Light {
                is_hdr,
                white_nits,
                least_ten_thousandths,
                brightest_nits,
            } => Some(FilmEvent::Light {
                is_hdr: is_hdr != 0,
                white_nits,
                least_ten_thousandths,
                brightest_nits,
            }),

            Event::Primaries {
                r_x,
                r_y,
                g_x,
                g_y,
                b_x,
                b_y,
                w_x,
                w_y,
            } => Some(FilmEvent::Primaries([
                (r_x, r_y),
                (g_x, g_y),
                (b_x, b_y),
                (w_x, w_y),
            ])),

            Event::Done => Some(FilmEvent::Done),
            _ => None,
        });
    }
}

impl Dispatch<ExtImageCopyCaptureFrameV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ExtImageCopyCaptureFrameV1,
        event: ext_image_copy_capture_frame_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        heard.taken.extend(match event {
            ext_image_copy_capture_frame_v1::Event::Transform { transform } => {
                heard.capture_turns.push(transform);
                None
            }

            ext_image_copy_capture_frame_v1::Event::Damage {
                x,
                y,
                width,
                height,
            } => {
                heard.capture_damage.push(Rect::new(x, y, width, height));
                None
            }

            ext_image_copy_capture_frame_v1::Event::Ready => Some(Taken::Ready),

            ext_image_copy_capture_frame_v1::Event::Failed { reason } => {
                heard.refusals.extend(reason.into_result());
                Some(Taken::Failed)
            }

            _ => None,
        });
    }
}

impl Dispatch<ZwlrScreencopyFrameV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwlrScreencopyFrameV1,
        event: zwlr_screencopy_frame_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwlr_screencopy_frame_v1::Event;

        heard.taken.extend(match event {
            Event::Buffer {
                width,
                height,
                stride,
                ..
            } => Some(Taken::Offered(width, height, stride)),

            Event::LinuxDmabuf { format, .. } => Some(Taken::OfferedDrawn(format)),

            Event::Damage {
                x,
                y,
                width,
                height,
            } => {
                let [x, y, width, height] = [x, y, width, height].map(u32::cast_signed);

                heard.capture_damage.push(Rect::new(x, y, width, height));
                None
            }

            Event::Ready { .. } => Some(Taken::Ready),
            Event::Failed => Some(Taken::Failed),
            _ => None,
        });
    }
}

impl Dispatch<ExtForeignToplevelListV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ExtForeignToplevelListV1,
        event: ext_foreign_toplevel_list_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_foreign_toplevel_list_v1::Event::Toplevel { toplevel } => {
                heard.listed.push(toplevel);
            }

            ext_foreign_toplevel_list_v1::Event::Finished => heard.over.push("windows"),
            _ => {}
        }
    }

    wayland_client::event_created_child!(Self, ExtForeignToplevelListV1, [
        ext_foreign_toplevel_list_v1::EVT_TOPLEVEL_OPCODE => (ExtForeignToplevelHandleV1, ()),
    ]);
}

impl Dispatch<ExtForeignToplevelHandleV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ExtForeignToplevelHandleV1,
        event: ext_foreign_toplevel_handle_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_foreign_toplevel_handle_v1::Event::Title { title } => {
                heard.taken.push(Taken::Window(title));
            }

            ext_foreign_toplevel_handle_v1::Event::Closed => heard.taken.push(Taken::Closed),
            _ => {}
        }
    }
}

delegate_noop!(Heard: ExtImageCopyCaptureManagerV1);
delegate_noop!(Heard: ExtImageCaptureSourceV1);
delegate_noop!(Heard: ExtOutputImageCaptureSourceManagerV1);
delegate_noop!(Heard: ExtForeignToplevelImageCaptureSourceManagerV1);
delegate_noop!(Heard: ZwlrScreencopyManagerV1);
delegate_noop!(Heard: VdeFilmColoursV1);

impl Program {
    pub fn session(&self, source: &ExtImageCaptureSourceV1) -> ExtImageCopyCaptureSessionV1 {
        self.global::<ExtImageCopyCaptureManagerV1>()
            .create_session(source, Options::empty(), &self.handle, ())
    }

    pub fn session_of_the_screen(&self) -> ExtImageCopyCaptureSessionV1 {
        let source = self
            .global::<ExtOutputImageCaptureSourceManagerV1>()
            .create_source(&self.global::<WlOutput>(), &self.handle, ());

        self.session(&source)
    }

    pub fn capture(
        &self,
        session: &ExtImageCopyCaptureSessionV1,
        (width, height): (i32, i32),
    ) -> ExtImageCopyCaptureFrameV1 {
        self.capture_into(session, &self.buffer(width, height))
    }

    pub fn capture_into(
        &self,
        session: &ExtImageCopyCaptureSessionV1,
        buffer: &WlBuffer,
    ) -> ExtImageCopyCaptureFrameV1 {
        let frame = session.create_frame(&self.handle, ());

        frame.attach_buffer(buffer);
        frame.capture();
        frame
    }

    pub fn film_colour(&self, session: &ExtImageCopyCaptureSessionV1) -> VdeFilmColourV1 {
        self.global::<VdeFilmColoursV1>()
            .get_colours(session, &self.handle, ())
    }
}

pub fn take_what_is_due(desk: &mut Desk) -> usize {
    let due = desk.captures_due("DP-1");
    let count = due.len();

    for capture in due {
        capture.was_taken(Duration::from_secs(1), None);
    }

    count
}

#[test]
fn a_screen_is_captured_at_once_and_then_only_when_it_changed() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    desk.shell
        .knows_the_cards(vec![only_card(7, vec![PLAIN; 2])]);

    let session = program.session_of_the_screen();

    desk.talk(&mut program);

    assert_eq!(
        program.heard.taken,
        [
            Taken::Size(1000, 800),
            Taken::Drawable(PLAIN.format, 2),
            Taken::AllIsSaid
        ]
    );

    desk.shell.was_stale(Duration::ZERO);

    let frame = program.capture(&session, (1000, 800));

    desk.talk(&mut program);

    assert_eq!(take_what_is_due(&mut desk), 1);

    desk.talk(&mut program);

    assert_eq!(program.heard.taken.last(), Some(&Taken::Ready));

    frame.destroy();

    let _next = program.capture(&session, (1000, 800));

    desk.talk(&mut program);
    desk.shell.was_stale(Duration::ZERO);

    assert_eq!(take_what_is_due(&mut desk), 0);

    let _pane = program.opened(&mut desk, 100, 100);

    desk.shell.was_stale(Duration::ZERO);

    assert_eq!(take_what_is_due(&mut desk), 1);
}

fn filming_once() -> (Desk, Program, ExtImageCopyCaptureSessionV1) {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let session = program.session_of_the_screen();

    desk.talk(&mut program);
    desk.shell.was_stale(Duration::ZERO);

    let first = program.capture(&session, (1000, 800));

    desk.talk(&mut program);

    assert_eq!(take_what_is_due(&mut desk), 1);

    desk.talk(&mut program);
    first.destroy();

    (desk, program, session)
}

fn the_screen_changes(desk: &mut Desk) {
    desk.shell.has_another_picture_to_capture();
}

fn is_handed_over_on_asking_anew(
    desk: &mut Desk,
    program: &mut Program,
    session: &ExtImageCopyCaptureSessionV1,
) -> bool {
    let frame = program.capture(session, (1000, 800));

    desk.talk(program);

    let count = take_what_is_due(desk);

    desk.talk(program);
    frame.destroy();
    count == 1
}

#[test]
fn a_picture_that_failed_is_still_due() {
    let (mut desk, mut program, session) = filming_once();

    the_screen_changes(&mut desk);

    let frame = program.capture(&session, (1000, 800));

    desk.talk(&mut program);

    for capture in desk.captures_due("DP-1") {
        capture.has_failed();
    }

    desk.talk(&mut program);

    assert_eq!(program.heard.taken.last(), Some(&Taken::Failed));

    frame.destroy();

    assert!(is_handed_over_on_asking_anew(
        &mut desk,
        &mut program,
        &session
    ));
    assert!(!is_handed_over_on_asking_anew(
        &mut desk,
        &mut program,
        &session
    ));
}

#[test]
fn a_picture_that_was_dropped_or_whose_frame_was_given_up_is_still_due() {
    let (mut desk, mut program, session) = filming_once();

    the_screen_changes(&mut desk);

    let frame = program.capture(&session, (1000, 800));

    desk.talk(&mut program);

    assert_eq!(desk.captures_due("DP-1").len(), 1);

    frame.destroy();

    let second = program.capture(&session, (1000, 800));

    desk.talk(&mut program);

    let due = desk.captures_due("DP-1");

    assert_eq!(due.len(), 1);

    second.destroy();
    desk.talk(&mut program);

    for capture in due {
        capture.was_taken(Duration::from_secs(2), None);
    }

    assert!(is_handed_over_on_asking_anew(
        &mut desk,
        &mut program,
        &session
    ));
    assert!(!is_handed_over_on_asking_anew(
        &mut desk,
        &mut program,
        &session
    ));
}

#[test]
fn a_picture_that_is_still_being_drawn_is_not_taken_a_second_time() {
    let (mut desk, mut program, session) = filming_once();

    the_screen_changes(&mut desk);

    let frame = program.capture(&session, (1000, 800));

    desk.talk(&mut program);

    let under_way = desk.captures_due("DP-1");

    frame.destroy();

    let _next = program.capture(&session, (1000, 800));

    desk.talk(&mut program);

    assert_eq!(desk.captures_due("DP-1").len(), 0);

    drop(under_way);

    assert_eq!(desk.captures_due("DP-1").len(), 1);
}

#[test]
fn a_picture_that_is_put_off_is_still_due_and_a_change_meanwhile_is_not_lost() {
    let (mut desk, mut program, session) = filming_once();

    the_screen_changes(&mut desk);

    let frame = program.capture(&session, (1000, 800));

    desk.talk(&mut program);

    for capture in desk.captures_due("DP-1") {
        desk.shell.goes_on_waiting(capture);
    }

    frame.destroy();
    desk.talk(&mut program);

    assert!(is_handed_over_on_asking_anew(
        &mut desk,
        &mut program,
        &session
    ));

    the_screen_changes(&mut desk);

    let _frame = program.capture(&session, (1000, 800));

    desk.talk(&mut program);

    let mut due = desk.captures_due("DP-1");

    assert_eq!(due.len(), 1);

    the_screen_changes(&mut desk);
    desk.shell.goes_on_waiting(due.remove(0));

    assert_eq!(take_what_is_due(&mut desk), 1);
}

#[test]
fn a_picture_of_an_older_program_that_failed_is_still_due() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let manager: ZwlrScreencopyManagerV1 = program.global();
    let output = program.global::<WlOutput>();
    let buffer = program.buffer(1000, 800);

    let copies = |desk: &mut Desk, program: &mut Program| {
        let frame = manager.capture_output(0, &output, &program.handle, ());

        desk.talk(program);
        frame.copy_with_damage(&buffer);
        desk.talk(program);
        frame
    };

    desk.shell.was_stale(Duration::ZERO);

    let first = copies(&mut desk, &mut program);

    assert_eq!(take_what_is_due(&mut desk), 1);

    first.destroy();
    the_screen_changes(&mut desk);

    let second = copies(&mut desk, &mut program);

    for capture in desk.captures_due("DP-1") {
        capture.has_failed();
    }

    second.destroy();

    let third = copies(&mut desk, &mut program);

    assert_eq!(take_what_is_due(&mut desk), 1);

    third.destroy();

    let _fourth = copies(&mut desk, &mut program);

    assert_eq!(take_what_is_due(&mut desk), 0);
}

#[test]
fn a_buffer_of_another_size_is_refused_and_a_session_ends_with_its_screen() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let session = program.session_of_the_screen();
    let _frame = program.capture(&session, (10, 10));

    desk.talk(&mut program);

    assert_eq!(take_what_is_due(&mut desk), 0);

    desk.talk(&mut program);

    assert_eq!(program.heard.taken.last(), Some(&Taken::Failed));

    desk.shell.show_on(vec![screen("OTHER", 1.0)]);
    desk.shell.was_stale(Duration::ZERO);
    desk.talk(&mut program);

    assert_eq!(program.heard.taken.last(), Some(&Taken::Stopped));
}

#[test]
fn the_first_picture_shows_what_is_there_at_rest_and_a_film_goes_on_as_it_moves() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    program.opened(&mut desk, 400, 300);

    let mut filming = desk.enter();

    let session = filming.session_of_the_screen();

    desk.talk(&mut filming);

    for subject in [Subject::AllAtRest, Subject::AllAsItMoves] {
        let frame = filming.capture(&session, (1000, 800));

        desk.talk(&mut filming);
        program.opened(&mut desk, 200, 200);
        desk.shell.was_stale(Duration::ZERO);

        let due = desk.captures_due("DP-1");

        assert_eq!(due.len(), 1);
        assert_eq!(due[0].view.subject, subject);

        for capture in due {
            capture.was_taken(Duration::from_secs(1), None);
        }

        frame.destroy();
        desk.talk(&mut filming);
    }
}

#[test]
fn a_window_is_listed_and_captured_alone_wherever_it_lies() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut other = desk.enter();
    let pane = program.opened(&mut desk, 300, 200);

    pane.toplevel.set_title("Notes".to_owned());
    desk.talk(&mut program);

    let _list: ExtForeignToplevelListV1 = other.global();

    desk.talk(&mut other);

    assert_eq!(other.heard.taken, [Taken::Window("Notes".to_owned())]);

    let source = other
        .global::<ExtForeignToplevelImageCaptureSourceManagerV1>()
        .create_source(&other.heard.listed[0], &other.handle, ());
    let session = other.session(&source);
    let _frame = other.capture(&session, (300, 200));

    desk.talk(&mut other);

    assert!(other.heard.taken.contains(&Taken::Size(300, 200)));

    let due = desk.captures_due("DP-1");

    assert_eq!(due.len(), 1);
    assert_eq!(desk.shell.placed_of(due[0].view.subject).len(), 1);
}

#[test]
fn a_window_is_captured_with_its_dialog_and_without_what_else_lies_over_it() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 300, 200);
    let dialog = program.pane();

    dialog.toplevel.set_parent(Some(&pane.toplevel));
    desk.talk(&mut program);
    program.show(&dialog, 100, 80);
    desk.talk(&mut program);

    let _over = program.opened(&mut desk, 300, 200);

    let windows: Vec<_> = desk
        .shell
        .desktop
        .lowest_first()
        .map(|window| window.id)
        .collect();
    let [below, asking, _] = windows[..] else {
        panic!("{windows:?}");
    };
    let sizes = |window| -> Vec<(i32, i32)> {
        desk.shell
            .placed_of(Subject::Window(window))
            .iter()
            .map(|placed| (placed.area.size.width, placed.area.size.height))
            .collect()
    };

    assert_eq!(sizes(below), [(300, 200), (100, 80)]);
    assert_eq!(sizes(asking), [(100, 80)]);
}

#[test]
fn an_older_program_captures_a_part_of_the_screen() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let manager: ZwlrScreencopyManagerV1 = program.global();
    let frame = manager.capture_output_region(
        0,
        &program.global::<WlOutput>(),
        900,
        700,
        300,
        50,
        &program.handle,
        (),
    );

    desk.talk(&mut program);

    assert_eq!(program.heard.taken, [Taken::Offered(100, 50, 400)]);

    frame.copy(&program.buffer(100, 50));
    desk.talk(&mut program);

    assert_eq!(take_what_is_due(&mut desk), 1);

    desk.talk(&mut program);

    assert_eq!(program.heard.taken.last(), Some(&Taken::Ready));

    let again = manager.capture_output(0, &program.global::<WlOutput>(), &program.handle, ());

    again.copy_with_damage(&program.buffer(1000, 800));
    desk.talk(&mut program);

    assert_eq!(take_what_is_due(&mut desk), 0);
}

fn turned_screen(turned: Turn) -> Shown {
    Shown {
        turned,
        ..screen("DP-1", 1.0)
    }
}

#[test]
fn an_older_program_is_given_a_turned_screen_the_way_the_screen_itself_lies() {
    for (turn, whole, part) in [
        (Turn::Upright, (1000_i32, 800_i32), (300_i32, 200_i32)),
        (Turn::Quarter, (800, 1000), (200, 300)),
        (Turn::Half, (1000, 800), (300, 200)),
        (Turn::ThreeQuarters, (800, 1000), (200, 300)),
    ] {
        let mut desk = Desk::new();

        desk.shell.show_on(vec![turned_screen(turn)]);

        let mut program = desk.enter();

        let manager: ZwlrScreencopyManagerV1 = program.global();
        let output: WlOutput = program.global();

        for (region, (width, height)) in [(None, whole), (Some([100, 50, 300, 200]), part)] {
            program.heard.taken.clear();
            program.heard.capture_damage.clear();

            let frame = match region {
                Some([x, y, width, height]) => manager.capture_output_region(
                    0,
                    &output,
                    x,
                    y,
                    width,
                    height,
                    &program.handle,
                    (),
                ),
                None => manager.capture_output(0, &output, &program.handle, ()),
            };

            desk.talk(&mut program);

            assert_eq!(
                program.heard.taken,
                [Taken::Offered(
                    width.cast_unsigned(),
                    height.cast_unsigned(),
                    width.cast_unsigned() * 4
                )],
                "{turn:?}"
            );

            frame.copy_with_damage(&program.buffer(width, height));
            desk.talk(&mut program);

            let due = desk.captures_due("DP-1");

            assert_eq!(due.len(), 1, "{turn:?}");
            assert_eq!(due[0].size(), Size { width, height }, "{turn:?}");
            assert_eq!(
                due[0].view.area,
                region.map_or(Rect::new(0, 0, 1000, 800), |[x, y, width, height]| {
                    Rect::new(x, y, width, height)
                }),
                "{turn:?}"
            );

            for capture in due {
                capture.was_taken(Duration::from_secs(1), None);
            }

            desk.talk(&mut program);

            assert_eq!(program.heard.taken.last(), Some(&Taken::Ready), "{turn:?}");
            assert_eq!(
                program.heard.capture_damage,
                [Rect::new(0, 0, width, height)],
                "{turn:?}"
            );

            program.heard.taken.clear();
            desk.shell.is_stale = true;
            desk.shell.was_stale(Duration::ZERO);
        }
    }
}

#[test]
fn a_buffer_that_is_upright_is_refused_for_a_screen_on_its_side() {
    let mut desk = Desk::new();

    desk.shell.show_on(vec![turned_screen(Turn::Quarter)]);

    let mut program = desk.enter();

    let manager: ZwlrScreencopyManagerV1 = program.global();
    let frame = manager.capture_output(0, &program.global::<WlOutput>(), &program.handle, ());

    desk.talk(&mut program);
    frame.copy(&program.buffer(1000, 800));

    assert!(!desk.is_heard_by(&mut program));
    assert_eq!(
        program.fault(),
        Some((ZwlrScreencopyFrameV1::interface().name.to_owned(), 1))
    );
}

#[test]
fn a_picture_of_a_screen_that_is_turned_before_it_is_taken_fails() {
    let mut desk = Desk::new();

    desk.shell.show_on(vec![turned_screen(Turn::Quarter)]);

    let mut program = desk.enter();

    let manager: ZwlrScreencopyManagerV1 = program.global();
    let frame = manager.capture_output(0, &program.global::<WlOutput>(), &program.handle, ());

    desk.talk(&mut program);
    frame.copy(&program.buffer(800, 1000));
    desk.talk(&mut program);
    desk.shell.show_on(vec![turned_screen(Turn::Upright)]);

    assert_eq!(take_what_is_due(&mut desk), 0);

    desk.talk(&mut program);

    assert_eq!(program.heard.taken.last(), Some(&Taken::Failed));
}

#[test]
fn a_session_is_given_a_turned_screen_upright() {
    let mut desk = Desk::new();

    desk.shell.show_on(vec![turned_screen(Turn::Quarter)]);

    let mut program = desk.enter();

    let session = program.session_of_the_screen();

    desk.talk(&mut program);

    assert_eq!(program.heard.taken.first(), Some(&Taken::Size(1000, 800)));

    let _frame = program.capture(&session, (1000, 800));

    desk.talk(&mut program);

    assert_eq!(take_what_is_due(&mut desk), 1);

    desk.talk(&mut program);

    assert_eq!(program.heard.taken.last(), Some(&Taken::Ready));
    assert_eq!(
        program.heard.capture_turns,
        [WEnum::Value(Transform::Normal)]
    );
    assert_eq!(program.heard.capture_damage, [Rect::new(0, 0, 1000, 800)]);
}

#[test]
fn a_film_is_told_of_once_it_is_more_than_a_picture_and_ends_when_it_is_stopped() {
    let mut desk = Desk::new();

    let mut program = desk.enter();
    let mut panel = watching(&mut desk);
    let session = program.session_of_the_screen();
    let mut pictures = 0;

    desk.talk(&mut program);

    while desk.shell.captures.films == 0 && pictures < 10 {
        let _pane = program.opened(&mut desk, 100, 100);
        let frame = program.capture(&session, (1000, 800));

        desk.talk(&mut program);
        desk.shell.was_stale(Duration::ZERO);
        pictures += take_what_is_due(&mut desk);
        desk.shell.time_is(Duration::from_secs(1));
        desk.talk(&mut program);
        frame.destroy();
    }

    assert_eq!((desk.shell.captures.films, pictures), (1, 2));

    panel.global::<VdeShellV1>().stop_films();
    desk.talk(&mut panel);
    desk.talk(&mut program);

    assert_eq!(desk.shell.captures.films, 0);
    assert_eq!(program.heard.taken.last(), Some(&Taken::Stopped));
}

#[test]
fn formats_offered_include_ten_bit_and_offer_half_floats_only_with_film_colours() {
    let mut desk = Desk::new();

    let layouts = [
        DmaBuf::XRGB8888,
        DmaBuf::ARGB8888,
        DmaBuf::XRGB2101010,
        DmaBuf::ARGB2101010,
        DmaBuf::XBGR16161616F,
    ]
    .map(|format| Layout { format, ..PLAIN })
    .to_vec();

    desk.shell.knows_the_cards(vec![only_card(7, layouts)]);

    let mut plain = desk.enter();

    let plain_session = plain.session_of_the_screen();

    desk.talk(&mut plain);

    assert_eq!(
        plain.heard.capture_shm,
        [
            Format::Xrgb8888,
            Format::Argb8888,
            Format::Xrgb2101010,
            Format::Argb2101010,
        ]
    );
    assert_eq!(
        plain.heard.taken,
        [
            Taken::Size(1000, 800),
            Taken::Drawable(DmaBuf::XRGB8888, 1),
            Taken::Drawable(DmaBuf::ARGB8888, 1),
            Taken::Drawable(DmaBuf::XRGB2101010, 1),
            Taken::Drawable(DmaBuf::ARGB2101010, 1),
            Taken::AllIsSaid,
        ]
    );

    let (_ten_pool, ten_buffer, _) =
        plain.pool_and_buffer_in(1000, 800, 1000 * 4, Format::Xrgb2101010);
    let ten_frame = plain.capture_into(&plain_session, &ten_buffer);

    desk.talk(&mut plain);

    let due = desk.captures_due("DP-1");

    assert_eq!(due.len(), 1);
    assert_eq!(due[0].colours, Panel::SRGB);

    for capture in due {
        capture.was_taken(Duration::from_secs(1), None);
    }

    desk.talk(&mut plain);
    ten_frame.destroy();

    let (_half_pool, half_buffer, _) =
        plain.pool_and_buffer_in(1000, 800, 1000 * 8, Format::Xbgr16161616f);
    let _rejected = plain.capture_into(&plain_session, &half_buffer);

    desk.talk(&mut plain);
    desk.shell.was_stale(Duration::ZERO);

    assert_eq!(take_what_is_due(&mut desk), 0);

    desk.talk(&mut plain);

    assert_eq!(plain.heard.taken.last(), Some(&Taken::Failed));

    let mut helper = desk.let_in(Guest::Helper);

    let helper_session = helper.session_of_the_screen();

    desk.talk(&mut helper);

    assert!(!helper.heard.capture_shm.contains(&Format::Xbgr16161616f));

    helper.heard.capture_shm.clear();
    helper.heard.taken.clear();
    helper.heard.film_events.clear();

    let _colour = helper.film_colour(&helper_session);

    desk.talk(&mut helper);

    assert_eq!(
        helper.heard.capture_shm,
        [
            Format::Xrgb8888,
            Format::Argb8888,
            Format::Xrgb2101010,
            Format::Argb2101010,
            Format::Xbgr16161616f,
        ]
    );
    assert!(
        helper
            .heard
            .taken
            .contains(&Taken::Drawable(DmaBuf::XBGR16161616F, 1))
    );
    assert!(matches!(
        helper.heard.film_events.as_slice(),
        [
            FilmEvent::Light { is_hdr: false, .. },
            FilmEvent::Primaries(_),
            FilmEvent::Done,
            FilmEvent::SessionDone,
        ]
    ));

    let (_helper_pool, helper_half, _) =
        helper.pool_and_buffer_in(1000, 800, 1000 * 8, Format::Xbgr16161616f);
    let _ok = helper.capture_into(&helper_session, &helper_half);

    desk.talk(&mut helper);

    assert_eq!(take_what_is_due(&mut desk), 1);
}

#[test]
fn capture_only_shm_formats_are_checked_and_never_used_for_windows_or_screencopy() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _shm: wayland_client::protocol::wl_shm::WlShm = program.global();

    desk.talk(&mut program);

    assert_eq!(
        program.heard.shm_offered,
        [Format::Argb8888, Format::Xrgb8888]
    );

    let (_ten_pool, ten_buffer, _) = program.pool_and_buffer_in(10, 10, 40, Format::Xrgb2101010);
    let (_half_pool, half_buffer, _) =
        program.pool_and_buffer_in(10, 10, 80, Format::Xbgr16161616f);

    let pane = program.pane();

    desk.talk(&mut program);
    pane.shell.ack_configure(program.heard.serial.unwrap());
    pane.surface.attach(Some(&ten_buffer), 0, 0);
    pane.surface.commit();
    desk.talk(&mut program);

    assert!(desk.shell.placed().is_empty());

    pane.surface.attach(Some(&half_buffer), 0, 0);
    pane.surface.commit();
    desk.talk(&mut program);

    assert!(desk.shell.placed().is_empty());

    let mut wrong_stride = desk.enter();

    let _ = wrong_stride.pool_and_buffer_in(10, 10, 40, Format::Xbgr16161616f);

    assert!(!desk.is_heard_by(&mut wrong_stride));
    assert_eq!(wrong_stride.fault(), Some(("wl_shm_pool".to_owned(), 1)));

    let mut screencopy = desk.enter();

    let frame = screencopy
        .global::<ZwlrScreencopyManagerV1>()
        .capture_output(0, &screencopy.global::<WlOutput>(), &screencopy.handle, ());

    desk.talk(&mut screencopy);

    let (_pool, ten, _) = screencopy.pool_and_buffer_in(1000, 800, 1000 * 4, Format::Xrgb2101010);

    frame.copy(&ten);

    assert!(!desk.is_heard_by(&mut screencopy));
    assert_eq!(
        screencopy.fault(),
        Some(("zwlr_screencopy_frame_v1".to_owned(), 1))
    );
}

#[test]
fn the_light_of_what_is_filmed_is_told_at_first_on_hdr_change_and_when_a_window_moves_screens() {
    let mut desk = Desk::new();

    desk.shell
        .show_on(vec![screen("DP-1", 1.0), screen("DP-2", 1.0)]);

    let hdr_two = Panel::hdr(Primaries::DISPLAY_P3, 250.0, 0.05, 600.0).described();

    desk.shell.shows_colours("DP-2", hdr_two);
    desk.shell.was_stale(Duration::ZERO);

    let mut helper = desk.let_in(Guest::Helper);

    let session = helper.session_of_the_screen();
    let _colour = helper.film_colour(&session);

    desk.talk(&mut helper);

    assert_eq!(
        helper.heard.film_events,
        [
            FilmEvent::SessionDone,
            FilmEvent::Light {
                is_hdr: false,
                white_nits: 80,
                least_ten_thousandths: 2000,
                brightest_nits: 80,
            },
            FilmEvent::Primaries([
                (640_000, 330_000),
                (300_000, 600_000),
                (150_000, 60_000),
                (312_700, 329_000),
            ]),
            FilmEvent::Done,
            FilmEvent::SessionDone,
        ]
    );

    helper.heard.film_events.clear();

    let hdr_one = Panel::hdr(Primaries::DISPLAY_P3, 300.0, 0.01, 1000.0).described();

    desk.shell.shows_colours("DP-1", hdr_one);
    desk.talk(&mut helper);

    assert_eq!(
        helper.heard.film_events,
        [
            FilmEvent::Light {
                is_hdr: true,
                white_nits: 300,
                least_ten_thousandths: 100,
                brightest_nits: 1000,
            },
            FilmEvent::Primaries([
                (680_000, 320_000),
                (265_000, 690_000),
                (150_000, 60_000),
                (312_700, 329_000),
            ]),
            FilmEvent::Done,
        ]
    );

    helper.heard.film_events.clear();
    desk.shell.shows_colours("DP-1", Panel::SRGB.described());
    desk.talk(&mut helper);

    assert!(matches!(
        helper.heard.film_events.as_slice(),
        [
            FilmEvent::Light { is_hdr: false, .. },
            FilmEvent::Primaries(_),
            FilmEvent::Done,
        ]
    ));

    let mut program = desk.enter();

    let _pane = program.opened(&mut desk, 300, 200);
    let mut panel = watching(&mut desk);
    let mut window_helper = desk.let_in(Guest::Helper);

    let _list: ExtForeignToplevelListV1 = window_helper.global();

    desk.talk(&mut window_helper);

    let source = window_helper
        .global::<ExtForeignToplevelImageCaptureSourceManagerV1>()
        .create_source(&window_helper.heard.listed[0], &window_helper.handle, ());
    let window_session = window_helper.session(&source);
    let _window_colour = window_helper.film_colour(&window_session);

    desk.talk(&mut window_helper);

    assert!(matches!(
        window_helper.heard.film_events.as_slice(),
        [
            FilmEvent::SessionDone,
            FilmEvent::Light { is_hdr: false, .. },
            FilmEvent::Primaries(_),
            FilmEvent::Done,
            FilmEvent::SessionDone,
        ]
    ));

    window_helper.heard.film_events.clear();

    panel.heard.windows[0].raw().move_to("DP-2".to_owned());
    desk.talk(&mut panel);
    desk.shell.was_stale(Duration::ZERO);
    desk.talk(&mut window_helper);

    assert_eq!(
        window_helper.heard.film_events,
        [
            FilmEvent::Light {
                is_hdr: true,
                white_nits: 250,
                least_ten_thousandths: 500,
                brightest_nits: 600,
            },
            FilmEvent::Primaries([
                (680_000, 320_000),
                (265_000, 690_000),
                (150_000, 60_000),
                (312_700, 329_000),
            ]),
            FilmEvent::Done,
        ]
    );
}

#[test]
fn colours_asked_for_reach_the_capture_for_frames_captured_after_set() {
    let mut desk = Desk::new();

    let mut helper = desk.let_in(Guest::Helper);

    let session = helper.session_of_the_screen();
    let colour = helper.film_colour(&session);

    desk.talk(&mut helper);

    let first = helper.capture(&session, (1000, 800));

    colour.set(Curve::Pq, Corners::Bt2020, 203, 1000);
    desk.talk(&mut helper);

    let due = desk.captures_due("DP-1");

    assert_eq!(due.len(), 1);
    assert_eq!(due[0].colours, Panel::SRGB);

    for capture in due {
        capture.was_taken(Duration::from_secs(1), None);
    }

    desk.talk(&mut helper);
    first.destroy();

    let (_ten_pool, ten_buffer, _) =
        helper.pool_and_buffer_in(1000, 800, 1000 * 4, Format::Xrgb2101010);
    let second = helper.capture_into(&session, &ten_buffer);

    desk.talk(&mut helper);

    let due = desk.captures_due("DP-1");

    assert_eq!(due.len(), 1);
    assert_eq!(due[0].colours, Panel::pq(Primaries::BT2020, 203.0, 1000.0));

    for capture in due {
        capture.was_taken(Duration::from_secs(2), None);
    }

    desk.talk(&mut helper);
    second.destroy();

    colour.set(Curve::Srgb, Corners::DisplayP3, 0, 0);

    let third = helper.capture_into(&session, &ten_buffer);

    desk.talk(&mut helper);

    let due = desk.captures_due("DP-1");

    assert_eq!(due.len(), 1);
    assert_eq!(due[0].colours, Panel::srgb(Primaries::DISPLAY_P3));

    for capture in due {
        capture.was_taken(Duration::from_secs(3), None);
    }

    desk.talk(&mut helper);
    third.destroy();

    colour.set(Curve::Linear, Corners::Bt2020, 0, 0);

    let (_half_pool, half_buffer, _) =
        helper.pool_and_buffer_in(1000, 800, 1000 * 8, Format::Xbgr16161616f);
    let _fourth = helper.capture_into(&session, &half_buffer);

    desk.talk(&mut helper);

    let due = desk.captures_due("DP-1");

    assert_eq!(due.len(), 1);
    assert_eq!(due[0].colours, Panel::linear(Primaries::BT2020));
}

#[test]
fn invalid_film_colour_requests_are_protocol_errors() {
    let mut desk = Desk::new();

    let mut duplicate = desk.let_in(Guest::Helper);

    let session = duplicate.session_of_the_screen();
    let _first = duplicate.film_colour(&session);
    let _second = duplicate.film_colour(&session);

    assert!(!desk.is_heard_by(&mut duplicate));
    assert_eq!(
        duplicate.fault(),
        Some((VdeFilmColoursV1::interface().name.to_owned(), 0))
    );

    type Says = fn(&VdeFilmColourV1);

    let faults: [(u32, Says); 10] = [
        (0, |colour| {
            colour
                .send_request(vde_film_colour_v1::Request::Set {
                    curve: WEnum::Unknown(99),
                    primaries: WEnum::Value(Corners::Bt709),
                    white_nits: 0,
                    brightest_nits: 0,
                })
                .unwrap();
        }),
        (1, |colour| {
            colour
                .send_request(vde_film_colour_v1::Request::Set {
                    curve: WEnum::Value(Curve::Srgb),
                    primaries: WEnum::Unknown(99),
                    white_nits: 0,
                    brightest_nits: 0,
                })
                .unwrap();
        }),
        (2, |colour| colour.set(Curve::Srgb, Corners::Bt709, 203, 0)),
        (2, |colour| {
            colour.set(Curve::Linear, Corners::Bt2020, 0, 1000);
        }),
        (2, |colour| {
            colour.set(Curve::Pq, Corners::Bt709, 203, 1000);
        }),
        (2, |colour| {
            colour.set(Curve::Pq, Corners::DisplayP3, 203, 1000);
        }),
        (3, |colour| colour.set(Curve::Pq, Corners::Bt2020, 0, 1000)),
        (3, |colour| {
            colour.set(Curve::Pq, Corners::Bt2020, 10_001, 10_001);
        }),
        (3, |colour| {
            colour.set(Curve::Pq, Corners::Bt2020, 203, 100);
        }),
        (3, |colour| {
            colour.set(Curve::Pq, Corners::Bt2020, 203, 10_001);
        }),
    ];

    for (code, says) in faults {
        let mut desk = Desk::new();

        let mut helper = desk.let_in(Guest::Helper);

        let session = helper.session_of_the_screen();
        let colour = helper.film_colour(&session);

        says(&colour);

        assert!(!desk.is_heard_by(&mut helper));
        assert_eq!(
            helper.fault(),
            Some((VdeFilmColourV1::interface().name.to_owned(), code))
        );
    }
}

#[test]
fn film_colours_is_offered_only_to_vdes_parts_and_helpers() {
    let mut desk = Desk::new();

    for (guest, offered) in [
        (Guest::Part, true),
        (Guest::Helper, true),
        (Guest::Program, false),
        (Guest::X11, false),
        (Guest::Sandboxed, false),
    ] {
        let program = desk.let_in(guest);
        let has = program
            .heard
            .globals
            .iter()
            .any(|(_, name, _)| name == VdeFilmColoursV1::interface().name);

        assert_eq!(has, offered, "{guest:?}");
    }
}

mod drawn {
    use std::{fs::File, os::unix::fs::FileExt, time::Duration};

    use vde_color::{
        Chroma, Coefficients, Described, Display, Primaries, Range, Signal, Stored, Transfer, Yuv,
    };
    use vde_core::{DmaBuf, Rect, Rgba, Seen, Size, Turn};
    use vde_protocol::client::vde_film_colour_v1::{Curve, Primaries as Corners};
    use vde_render::{Depth, Framed, Glass, Image, Onto, Quad, Renderer, Rimmed, Scene};
    use wayland_client::protocol::{wl_output::WlOutput, wl_shm::Format};
    use wayland_protocols_wlr::screencopy::v1::client::zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1;

    use super::{Desk, screen, turned_screen};
    use crate::{
        captures::Captures,
        shell::{Guest, Shown},
    };

    const SIZE: Size = Size {
        width: 32,
        height: 16,
    };

    fn scene(renderer: &Renderer, moved: i32) -> Scene {
        let mut scene = Scene::default();
        let pq = renderer
            .picture_in(
                Size {
                    width: 1,
                    height: 1,
                },
                Depth::Ten,
                false,
            )
            .unwrap();
        let encoded = Transfer::Pq { white_nits: 203.0 }.encoded(1000.0 / 203.0);
        let level = (encoded * 1023.0).round() as u32;
        let word = (3 << 30) | (level << 20) | (level << 10) | level;

        pq.fill(4, |bytes| {
            bytes.copy_from_slice(&word.to_le_bytes());
            Ok(())
        })
        .unwrap();

        scene.quad(Quad {
            area: Rect::new(0, 0, SIZE.width, SIZE.height),
            colour: Rgba::opaque(255, 255, 255),
            corner: 0,
        });
        scene.image(Image {
            area: Rect::new(0, 0, 8, 8),
            seen: Seen::WHOLE,
            picture: pq,
            opacity: 1.0,
            colours: Described {
                primaries: Primaries::BT2020,
                signal: Signal::Pq,
                nits: Signal::Pq.usual_nits(),
                brightest: None,
                target: None,
            },
            stored: Stored::default(),
            is_opaque: false,
        });
        scene.quad(Quad {
            area: Rect::new(moved, 8, 6, 6),
            colour: Rgba::opaque(40, 120, 220),
            corner: 0,
        });
        scene
    }

    fn read_file(file: &File, length: usize) -> Vec<u8> {
        let mut bytes = vec![0; length];

        file.read_exact_at(&mut bytes, 0).unwrap();
        bytes
    }

    fn run_alone(
        renderer: &Renderer,
        scenes: &[Scene],
        (format, stride): (Format, i32),
        set: impl Fn(&vde_protocol::client::vde_film_colour_v1::VdeFilmColourV1),
    ) -> Vec<(Vec<u8>, Vec<Rect>)> {
        let mut desk = Desk::new();

        desk.shell.show_on(vec![crate::shell::Shown {
            size: SIZE,
            ..screen("DP-1", 1.0)
        }]);
        desk.shell.was_stale(Duration::ZERO);

        let mut captures = Captures::default();
        let mut helper = desk.let_in(Guest::Helper);

        let session = helper.session_of_the_screen();
        let colour = helper.film_colour(&session);

        set(&colour);
        desk.talk(&mut helper);

        let (_pool, buffer, file) =
            helper.pool_and_buffer_in(SIZE.width, SIZE.height, stride, format);
        let length = (stride * SIZE.height) as usize;
        let mut results = Vec::new();

        for (step, scene) in scenes.iter().enumerate() {
            helper.heard.capture_damage.clear();

            let frame = helper.capture_into(&session, &buffer);

            desk.talk(&mut helper);
            desk.shell.is_stale = true;
            desk.shell.was_stale(Duration::ZERO);

            let due = desk.captures_due("DP-1");

            assert_eq!(due.len(), 1);

            for capture in due {
                captures.take(
                    capture,
                    scene,
                    Duration::from_secs(step as u64 + 1),
                    renderer,
                );
            }

            while captures.drawing().next().is_some() {
                captures.hand_over();
            }

            captures.hand_over();
            desk.talk(&mut helper);
            results.push((
                read_file(&file, length),
                helper.heard.capture_damage.clone(),
            ));
            frame.destroy();
            desk.talk(&mut helper);
        }

        results
    }

    #[test]
    #[ignore = "needs a Vulkan driver"]
    fn a_film_in_yuv_is_captured_in_the_colours_it_was_said_to_be_written_in() {
        const LUMA: u8 = 100;
        const COLOUR: [u8; 2] = [110, 170];

        let renderer = Renderer::open_to_draw().unwrap();
        let pixels = (SIZE.width * SIZE.height) as usize;

        let film = renderer
            .picture_in_yuv(
                SIZE,
                DmaBuf::NV12,
                [&vec![LUMA; pixels], &COLOUR.repeat(pixels / 4)],
            )
            .unwrap();
        let ways = [
            Coefficients::Bt601,
            Coefficients::Bt709,
            Coefficients::Bt2020,
        ]
        .map(|coefficients| Yuv {
            coefficients,
            chroma: Chroma::Left,
        });

        let scenes = ways.map(|yuv| {
            let mut scene = Scene::default();

            scene.image(Image {
                area: Rect::new(0, 0, SIZE.width, SIZE.height),
                seen: Seen::WHOLE,
                picture: film.clone(),
                opacity: 1.0,
                colours: Described::SRGB,
                stored: Stored {
                    range: Range::Limited,
                    yuv: Some(yuv),
                    ..Stored::AS_USUAL
                },
                is_opaque: false,
            });
            scene
        });
        let wanted = ways.map(|yuv| {
            let codes = [LUMA, COLOUR[0], COLOUR[1]].map(|code| f64::from(code) / 255.0);

            yuv.into_rgb(Range::Limited, 8)
                .applied_to(codes)
                .map(|channel| channel * 255.0)
        });

        let captured = run_alone(
            &renderer,
            &scenes,
            (Format::Xrgb8888, SIZE.width * 4),
            |colour| colour.set(Curve::Srgb, Corners::Bt709, 0, 0),
        );

        for ((bytes, _), wanted) in captured.iter().zip(wanted) {
            for pixel in bytes.as_chunks::<4>().0 {
                let found = [pixel[2], pixel[1], pixel[0]].map(f64::from);
                let is_as_wanted = found
                    .iter()
                    .zip(wanted)
                    .all(|(found, wanted)| (found - wanted).abs() <= 1.0);

                assert!(is_as_wanted, "{found:?} is not {wanted:?}");
            }
        }
    }

    #[test]
    #[ignore = "needs a Vulkan driver"]
    fn a_capture_taken_while_a_lens_turns_light_to_dark_has_the_usual_size_place_and_colours() {
        let renderer = Renderer::open_to_draw().unwrap();
        let scenes = [scene(&renderer, 8)];
        let stride = SIZE.width * 4;
        let usual = |colour: &vde_protocol::client::vde_film_colour_v1::VdeFilmColourV1| {
            colour.set(Curve::Srgb, Corners::Bt709, 0, 0);
        };

        let [(alone, _)] = run_alone(&renderer, &scenes, (Format::Xrgb8888, stride), usual)
            .try_into()
            .unwrap();

        let mut screen = renderer
            .canvas_to_read(Onto::plain(SIZE), &Display::SRGB)
            .unwrap();

        screen.is_seen_through(Some(Glass {
            enlarges: 2.0,
            from: [12.0, 6.0],
            within: Some(Rimmed {
                area: [4.0, 2.0, 24.0, 12.0],
                corner: 2.0,
                line: 1.0,
                colour: [1.0, 0.0, 1.0],
            }),
            turns_light_to_dark: true,
        }));
        screen.draw_to_read(&scenes[0]).unwrap();

        let shown = screen.read().unwrap().unwrap().to_vec();

        let [(taken, _)] = run_alone(&renderer, &scenes, (Format::Xrgb8888, stride), usual)
            .try_into()
            .unwrap();

        let colour_at = |bytes: &[u8], x: i32, y: i32| {
            let at = ((y * SIZE.width + x) * 4) as usize;

            [bytes[at + 2], bytes[at + 1], bytes[at]]
        };

        assert_eq!(taken, alone);
        assert_eq!(colour_at(&taken, 20, 4), [255; 3]);
        assert_eq!(colour_at(&taken, 4, 8), [255; 3]);
        assert_eq!(colour_at(&shown, 20, 4), [0; 3]);
        assert_ne!(colour_at(&shown, 4, 8), colour_at(&taken, 4, 8));
    }

    #[test]
    #[ignore = "needs a Vulkan driver"]
    fn two_captures_of_one_screen_in_different_colours_match_being_alone_to_the_bit() {
        let renderer = Renderer::open_to_draw().unwrap();
        let scenes = [
            scene(&renderer, 8),
            scene(&renderer, 16),
            scene(&renderer, 22),
        ];
        let pq_stride = (SIZE.width + 4) * 4;
        let srgb_stride = (SIZE.width + 2) * 4;
        let half_stride = (SIZE.width + 2) * 8;

        let alone_pq = run_alone(
            &renderer,
            &scenes,
            (Format::Xrgb2101010, pq_stride),
            |colour| {
                colour.set(Curve::Pq, Corners::Bt2020, 203, 10_000);
            },
        );
        let alone_srgb = run_alone(
            &renderer,
            &scenes,
            (Format::Xrgb8888, srgb_stride),
            |colour| {
                colour.set(Curve::Srgb, Corners::Bt709, 0, 0);
            },
        );
        let alone_half = run_alone(
            &renderer,
            &scenes,
            (Format::Xbgr16161616f, half_stride),
            |colour| {
                colour.set(Curve::Linear, Corners::Bt2020, 0, 0);
            },
        );

        let mut desk = Desk::new();

        desk.shell.show_on(vec![crate::shell::Shown {
            size: SIZE,
            ..screen("DP-1", 1.0)
        }]);
        desk.shell.was_stale(Duration::ZERO);

        let mut captures = Captures::default();

        let make =
            |desk: &mut Desk,
             format: Format,
             stride: i32,
             set: fn(&vde_protocol::client::vde_film_colour_v1::VdeFilmColourV1)| {
                let mut helper = desk.let_in(Guest::Helper);

                let session = helper.session_of_the_screen();
                let colour = helper.film_colour(&session);

                set(&colour);
                desk.talk(&mut helper);

                let (pool, buffer, file) =
                    helper.pool_and_buffer_in(SIZE.width, SIZE.height, stride, format);

                (helper, session, colour, pool, buffer, file, stride)
            };

        let (mut pq_client, pq_session, _pq_c, _pq_p, pq_buf, pq_file, _) =
            make(&mut desk, Format::Xrgb2101010, pq_stride, |colour| {
                colour.set(Curve::Pq, Corners::Bt2020, 203, 10_000);
            });
        let (mut srgb_client, srgb_session, _srgb_c, _srgb_p, srgb_buf, srgb_file, _) =
            make(&mut desk, Format::Xrgb8888, srgb_stride, |colour| {
                colour.set(Curve::Srgb, Corners::Bt709, 0, 0);
            });
        let (mut half_client, half_session, _half_c, _half_p, half_buf, half_file, _) =
            make(&mut desk, Format::Xbgr16161616f, half_stride, |colour| {
                colour.set(Curve::Linear, Corners::Bt2020, 0, 0);
            });

        for (step, scene) in scenes.iter().enumerate() {
            for client in [&mut pq_client, &mut srgb_client, &mut half_client] {
                client.heard.capture_damage.clear();
            }

            let pq_frame = pq_client.capture_into(&pq_session, &pq_buf);
            let srgb_frame = srgb_client.capture_into(&srgb_session, &srgb_buf);
            let half_frame = half_client.capture_into(&half_session, &half_buf);

            for client in [&mut pq_client, &mut srgb_client, &mut half_client] {
                desk.talk(client);
            }

            desk.shell.is_stale = true;
            desk.shell.was_stale(Duration::ZERO);

            let due = desk.captures_due("DP-1");

            assert_eq!(due.len(), 3);

            for capture in due {
                captures.take(
                    capture,
                    scene,
                    Duration::from_secs(step as u64 + 1),
                    &renderer,
                );
            }

            while captures.drawing().next().is_some() {
                captures.hand_over();
            }

            captures.hand_over();

            for client in [&mut pq_client, &mut srgb_client, &mut half_client] {
                desk.talk(client);
            }

            let pq_bytes = read_file(&pq_file, (pq_stride * SIZE.height) as usize);
            let srgb_bytes = read_file(&srgb_file, (srgb_stride * SIZE.height) as usize);
            let half_bytes = read_file(&half_file, (half_stride * SIZE.height) as usize);

            assert_eq!(pq_bytes, alone_pq[step].0, "PQ bytes at step {step}");
            assert_eq!(
                pq_client.heard.capture_damage, alone_pq[step].1,
                "PQ damage at step {step}"
            );
            assert_eq!(srgb_bytes, alone_srgb[step].0, "sRGB bytes at step {step}");
            assert_eq!(
                srgb_client.heard.capture_damage, alone_srgb[step].1,
                "sRGB damage at step {step}"
            );
            assert_eq!(half_bytes, alone_half[step].0, "half bytes at step {step}");
            assert_eq!(
                half_client.heard.capture_damage, alone_half[step].1,
                "half damage at step {step}"
            );

            if step > 0 {
                let whole = vec![Rect::new(0, 0, SIZE.width, SIZE.height)];

                assert_ne!(pq_client.heard.capture_damage, whole);
                assert_ne!(srgb_client.heard.capture_damage, whole);
                assert_ne!(half_client.heard.capture_damage, whole);
            }

            pq_frame.destroy();
            srgb_frame.destroy();
            half_frame.destroy();

            for client in [&mut pq_client, &mut srgb_client, &mut half_client] {
                desk.talk(client);
            }
        }
    }

    #[test]
    #[ignore = "needs a Vulkan driver"]
    fn a_screen_filmed_in_half_floats_has_an_alpha_of_one_everywhere() {
        const ONE_AS_A_HALF: [u8; 2] = 0x3c00_u16.to_le_bytes();

        let renderer = Renderer::open_to_draw().unwrap();
        let mut see_through = Scene::default();

        see_through.quad(Quad {
            area: Rect::new(0, 0, 8, 8),
            colour: Rgba {
                alpha: 100,
                ..Rgba::opaque(255, 255, 255)
            },
            corner: 0,
        });

        let pictures = run_alone(
            &renderer,
            &[scene(&renderer, 8), see_through, Scene::default()],
            (Format::Xbgr16161616f, SIZE.width * 8),
            |colour| colour.set(Curve::Linear, Corners::Bt2020, 0, 0),
        );

        for (picture, _) in pictures {
            assert!(
                picture
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .all(|pixel| pixel[6..] == ONE_AS_A_HALF)
            );
        }
    }

    #[test]
    #[ignore = "needs a Vulkan driver"]
    fn a_picture_one_can_see_through_is_written_with_its_alpha_multiplied_into_its_colours() {
        const CLEAR: [u8; 4] = [0, 0, 0, 0];
        const HALF: [u8; 4] = [0, 50, 100, 128];
        const WHOLE: [u8; 4] = [0, 100, 200, 255];

        let renderer = Renderer::open_to_draw().unwrap();
        let mut scene = Scene::default();

        scene.framed = Some(Framed::see_through(SIZE));

        let orange = Rgba::opaque(200, 100, 0);

        scene.quad(Quad {
            area: Rect::new(0, 0, 8, 8),
            colour: Rgba {
                alpha: 128,
                ..orange
            },
            corner: 0,
        });
        scene.quad(Quad {
            area: Rect::new(8, 0, 8, 8),
            colour: orange,
            corner: 0,
        });

        for format in [Format::Argb8888, Format::Xrgb8888] {
            let [(picture, _)] = run_alone(
                &renderer,
                std::slice::from_ref(&scene),
                (format, SIZE.width * 4),
                |colour| colour.set(Curve::Srgb, Corners::Bt709, 0, 0),
            )
            .try_into()
            .unwrap();
            let at = |x: i32, y: i32| {
                let at = ((y * SIZE.width + x) * 4) as usize;

                <[u8; 4]>::try_from(&picture[at..at + 4]).unwrap()
            };

            for (place, expected) in [((2, 2), HALF), ((10, 2), WHOLE), ((20, 12), CLEAR)] {
                let found = at(place.0, place.1);

                assert!(
                    found
                        .iter()
                        .zip(expected)
                        .all(|(found, expected)| found.abs_diff(expected) <= 1),
                    "{format:?} {place:?}: {found:?} for {expected:?}"
                );
            }
        }
    }

    pub(super) const RED: [u8; 3] = [255, 0, 0];
    pub(super) const GREEN: [u8; 3] = [0, 255, 0];
    pub(super) const BLUE: [u8; 3] = [0, 0, 255];
    pub(super) const WHITE: [u8; 3] = [255, 255, 255];

    pub(super) const TURNS: [(Turn, [[u8; 3]; 4]); 4] = [
        (Turn::Upright, [RED, GREEN, BLUE, WHITE]),
        (Turn::Quarter, [GREEN, WHITE, RED, BLUE]),
        (Turn::Half, [WHITE, BLUE, GREEN, RED]),
        (Turn::ThreeQuarters, [BLUE, RED, WHITE, GREEN]),
    ];

    pub(super) fn turned_desk(turn: Turn) -> (Desk, Size) {
        let upright = turn.size(SIZE);
        let mut desk = Desk::new();

        desk.shell.show_on(vec![Shown {
            size: upright,
            ..turned_screen(turn)
        }]);
        desk.shell.was_stale(Duration::ZERO);
        (desk, upright)
    }

    pub(super) fn marked_in_the_corners(upright: Size, area: Rect) -> Scene {
        const SIDE: i32 = 4;

        let (right, bottom) = (upright.width - SIDE, upright.height - SIDE);
        let mut scene = Scene::default();

        for ([x, y], [red, green, blue]) in [
            ([0, 0], RED),
            ([right, 0], GREEN),
            ([0, bottom], BLUE),
            ([right, bottom], WHITE),
        ] {
            scene.quad(Quad {
                area: Rect::new(x - area.origin.x, y - area.origin.y, SIDE, SIDE),
                colour: Rgba::opaque(red, green, blue),
                corner: 0,
            });
        }

        scene
    }

    pub(super) fn colour_at(bytes: &[u8], width: i32, (x, y): (i32, i32)) -> [u8; 3] {
        let at = ((y * width + x) * 4) as usize;

        [bytes[at + 2], bytes[at + 1], bytes[at]]
    }

    pub(super) fn corners_of(bytes: &[u8], Size { width, height }: Size) -> [[u8; 3]; 4] {
        [
            (0, 0),
            (width - 1, 0),
            (0, height - 1),
            (width - 1, height - 1),
        ]
        .map(|place| colour_at(bytes, width, place))
    }

    pub(super) fn take_what_is_marked(
        desk: &mut Desk,
        captures: &mut Captures,
        renderer: &Renderer,
        upright: Size,
    ) {
        let due = desk.captures_due("DP-1");

        assert_eq!(due.len(), 1);

        for capture in due {
            let scene = marked_in_the_corners(upright, capture.view.area);

            captures.take(capture, &scene, Duration::from_secs(1), renderer);
        }

        while captures.drawing().next().is_some() {
            captures.hand_over();
        }

        captures.hand_over();
    }

    fn older_picture(
        captures: &mut Captures,
        renderer: &Renderer,
        turn: Turn,
        region: Option<Rect>,
    ) -> (Vec<u8>, Size) {
        let (mut desk, upright) = turned_desk(turn);
        let mut program = desk.enter();

        let manager: ZwlrScreencopyManagerV1 = program.global();
        let output: WlOutput = program.global();

        let frame = match region {
            Some(Rect { origin, size }) => manager.capture_output_region(
                0,
                &output,
                origin.x,
                origin.y,
                size.width,
                size.height,
                &program.handle,
                (),
            ),
            None => manager.capture_output(0, &output, &program.handle, ()),
        };

        let size = turn.size(region.map_or(upright, |region| region.size));
        let (_pool, buffer, file) =
            program.pool_and_buffer_in(size.width, size.height, size.width * 4, Format::Xrgb8888);

        desk.talk(&mut program);
        frame.copy_with_damage(&buffer);
        desk.talk(&mut program);
        take_what_is_marked(&mut desk, captures, renderer, upright);
        desk.talk(&mut program);

        assert_eq!(
            program.heard.capture_damage,
            [Rect::new(0, 0, size.width, size.height)],
            "{turn:?}"
        );

        (
            read_file(&file, (size.width * size.height * 4) as usize),
            size,
        )
    }

    fn session_picture(
        captures: &mut Captures,
        renderer: &Renderer,
        turn: Turn,
    ) -> (Vec<u8>, Size) {
        let (mut desk, upright) = turned_desk(turn);
        let mut program = desk.enter();

        let session = program.session_of_the_screen();
        let (_pool, buffer, file) = program.pool_and_buffer_in(
            upright.width,
            upright.height,
            upright.width * 4,
            Format::Xrgb8888,
        );

        desk.talk(&mut program);

        let _frame = program.capture_into(&session, &buffer);

        desk.talk(&mut program);
        take_what_is_marked(&mut desk, captures, renderer, upright);

        (
            read_file(&file, (upright.width * upright.height * 4) as usize),
            upright,
        )
    }

    #[test]
    #[ignore = "needs a Vulkan driver"]
    fn a_turned_screen_is_captured_as_it_lies_for_older_programs_and_upright_for_a_session() {
        let renderer = Renderer::open_to_draw().unwrap();
        let mut captures = Captures::default();

        for (turn, corners) in TURNS {
            let (whole, size) = older_picture(&mut captures, &renderer, turn, None);

            assert_eq!(size, SIZE, "{turn:?}");
            assert_eq!(corners_of(&whole, size), corners, "{turn:?}");

            let upright = turn.size(SIZE);
            let region = Rect::new(upright.width - 8, 2, 8, 6);
            let (part, part_size) = older_picture(&mut captures, &renderer, turn, Some(region));

            let lies = turn.area(region, upright);

            assert_eq!(part_size, lies.size, "{turn:?}");

            for y in 0..part_size.height {
                for x in 0..part_size.width {
                    assert_eq!(
                        colour_at(&part, part_size.width, (x, y)),
                        colour_at(&whole, size.width, (lies.origin.x + x, lies.origin.y + y)),
                        "{turn:?} {x} {y}"
                    );
                }
            }

            assert!(
                part.as_chunks::<4>()
                    .0
                    .iter()
                    .any(|&[blue, green, red, _]| [red, green, blue] == GREEN),
                "{turn:?}"
            );

            let (seen, upright) = session_picture(&mut captures, &renderer, turn);

            assert_eq!(corners_of(&seen, upright), TURNS[0].1, "{turn:?}");
        }
    }
}

mod lent {
    use std::os::fd::AsFd;

    use vde_color::Display as Panel;
    use vde_core::{DeviceNumber, DmaBuf};
    use vde_render::{Half, Renderer, Scene};
    use wayland_client::protocol::wl_output::WlOutput;
    use wayland_protocols::wp::linux_dmabuf::zv1::client::{
        zwp_linux_buffer_params_v1::Flags, zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
    };
    use wayland_protocols_wlr::screencopy::v1::client::zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1;

    use super::{
        Taken,
        drawn::{TURNS, corners_of, take_what_is_marked, turned_desk},
    };
    use crate::{
        captures::Captures,
        shell::{Gpu, tests::only_card},
    };

    #[test]
    #[ignore = "needs a GPU"]
    fn memory_lent_by_an_older_program_gets_a_turned_screen_as_it_lies() {
        let renderer = Renderer::open(None).unwrap();
        let layouts = renderer.layouts_to_draw_on();
        let node = renderer.adapter().render.unwrap();

        for (turn, corners) in TURNS {
            let mut captures = Captures::default();
            let (mut desk, upright) = turned_desk(turn);
            let size = turn.size(upright);
            let device = DeviceNumber {
                major: node.major,
                minor: node.minor,
            };
            let mut holder = renderer
                .canvas(size, &[DmaBuf::LINEAR], &Panel::SRGB)
                .unwrap();

            holder.draw(&Scene::default(), Half::First).unwrap();
            holder.pixels().unwrap();

            let memory = holder.exported(Half::First).unwrap();

            desk.shell
                .draws_with(Gpu::new(device, layouts.clone()).unwrap(), None);
            desk.shell.knows_the_cards(vec![only_card(
                rustix::fs::makedev(node.major, node.minor),
                layouts.clone(),
            )]);

            let mut program = desk.enter();

            let manager: ZwlrScreencopyManagerV1 = program.global();
            let frame =
                manager.capture_output(0, &program.global::<WlOutput>(), &program.handle, ());
            let params = program
                .global::<ZwpLinuxDmabufV1>()
                .create_params(&program.handle, ());

            params.add(
                memory.memory.as_fd(),
                0,
                memory.planes[0].offset,
                memory.planes[0].stride,
                (memory.modifier >> 32) as u32,
                memory.modifier as u32,
            );

            let buffer = params.create_immed(
                size.width,
                size.height,
                DmaBuf::XRGB8888,
                Flags::empty(),
                &program.handle,
                (),
            );

            desk.talk(&mut program);
            frame.copy(&buffer);
            desk.talk(&mut program);
            take_what_is_marked(&mut desk, &mut captures, &renderer, upright);
            desk.talk(&mut program);

            assert_eq!(program.heard.taken.last(), Some(&Taken::Ready), "{turn:?}");

            let pixels = holder.pixels().unwrap().unwrap();

            assert_eq!(corners_of(&pixels, size), corners, "{turn:?}");
        }
    }
}
