use vde_core::{Point, Rect};
use wayland_client::{Connection, Dispatch, QueueHandle, protocol::wl_output::WlOutput};
use wayland_protocols::ext::{
    image_capture_source::v1::client::ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1,
    image_copy_capture::v1::client::{
        ext_image_copy_capture_cursor_session_v1::{self, ExtImageCopyCaptureCursorSessionV1},
        ext_image_copy_capture_manager_v1::ExtImageCopyCaptureManagerV1,
    },
};

use super::{
    Desk, Guest, Heard, Program,
    capture::{Taken, take_what_is_due},
};
use crate::shell::{PointerLook, Subject};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointedIn {
    Enter,
    Leave,
    At(i32, i32),
    Tip(i32, i32),
}

impl Dispatch<ExtImageCopyCaptureCursorSessionV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ExtImageCopyCaptureCursorSessionV1,
        event: ext_image_copy_capture_cursor_session_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_image_copy_capture_cursor_session_v1::Event;

        heard.pointed_in.extend(match event {
            Event::Enter => Some(PointedIn::Enter),
            Event::Leave => Some(PointedIn::Leave),
            Event::Position { x, y } => Some(PointedIn::At(x, y)),
            Event::Hotspot { x, y } => Some(PointedIn::Tip(x, y)),
            _ => None,
        });
    }
}

impl Program {
    fn pointer_on_the_screen(&self) -> ExtImageCopyCaptureCursorSessionV1 {
        let source = self
            .global::<ExtOutputImageCaptureSourceManagerV1>()
            .create_source(&self.global::<WlOutput>(), &self.handle, ());
        let (_, pointer) = self.seat();

        self.global::<ExtImageCopyCaptureManagerV1>()
            .create_pointer_cursor_session(&source, &pointer, &self.handle, ())
    }
}

const fn look(number: u64, left: i32, top: i32, side: i32) -> PointerLook {
    PointerLook {
        number,
        area: Rect::new(left, top, side, side),
        tip: Point { x: 2, y: 3 },
    }
}

fn heard(desk: &mut Desk, program: &mut Program) -> Vec<PointedIn> {
    desk.talk(program);
    std::mem::take(&mut program.heard.pointed_in)
}

#[test]
fn the_pointer_is_told_as_it_comes_moves_and_goes() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let _pointing = program.pointer_on_the_screen();

    assert_eq!(heard(&mut desk, &mut program), []);

    desk.shell
        .the_pointer_looks("DP-1", Some(look(1, 100, 50, 24)));

    assert_eq!(
        heard(&mut desk, &mut program),
        [
            PointedIn::Enter,
            PointedIn::At(102, 53),
            PointedIn::Tip(2, 3)
        ]
    );

    desk.shell
        .the_pointer_looks("DP-1", Some(look(1, 110, 50, 24)));
    desk.shell
        .the_pointer_looks("DP-1", Some(look(1, 110, 50, 24)));

    assert_eq!(heard(&mut desk, &mut program), [PointedIn::At(112, 53)]);

    desk.shell.the_pointer_looks("DP-1", None);

    assert_eq!(heard(&mut desk, &mut program), [PointedIn::Leave]);
}

#[test]
fn a_picture_of_the_pointer_waits_for_it_and_for_another_look() {
    let mut desk = Desk::new();

    let mut program = desk.enter();

    let pointing = program.pointer_on_the_screen();
    let session = pointing.get_capture_session(&program.handle, ());

    desk.talk(&mut program);

    assert!(program.heard.taken.contains(&Taken::Size(24, 24)));

    desk.shell
        .the_pointer_looks("DP-1", Some(look(1, 100, 50, 32)));
    desk.talk(&mut program);

    assert!(program.heard.taken.contains(&Taken::Size(32, 32)));

    let first = program.capture(&session, (32, 32));

    desk.talk(&mut program);

    let due = desk.shell.captures_due("DP-1");

    assert_eq!(due.len(), 1);
    assert_eq!(due[0].view.subject, Subject::Pointer);
    assert_eq!(due[0].view.area, Rect::new(100, 50, 32, 32));

    for capture in due {
        capture.was_taken(std::time::Duration::from_secs(1), None);
    }

    first.destroy();

    let second = program.capture(&session, (32, 32));

    desk.talk(&mut program);
    desk.shell
        .the_pointer_looks("DP-1", Some(look(1, 300, 50, 32)));

    assert_eq!(take_what_is_due(&mut desk), 0);

    desk.shell
        .the_pointer_looks("DP-1", Some(look(2, 300, 50, 32)));

    assert_eq!(take_what_is_due(&mut desk), 1);

    desk.talk(&mut program);
    second.destroy();
    program.capture(&session, (32, 32));
    desk.talk(&mut program);
    desk.shell.the_pointer_looks("DP-1", None);
    desk.shell
        .the_pointer_looks("DP-2", Some(look(3, 0, 0, 32)));

    assert_eq!(take_what_is_due(&mut desk), 0);
}

#[test]
fn the_pointer_is_told_to_nobody_who_may_not_see_the_screen() {
    let mut desk = Desk::new();

    desk.shell.asks_before_a_capture(true);

    let mut helper = desk.let_in(Guest::Helper);
    let mut program = desk.enter();

    let pointings = [&helper, &program].map(Program::pointer_on_the_screen);
    let _session = pointings[0].get_capture_session(&helper.handle, ());

    desk.talk(&mut helper);
    desk.talk(&mut program);
    desk.shell
        .the_pointer_looks("DP-1", Some(look(1, 100, 50, 24)));

    assert_eq!(heard(&mut desk, &mut helper), []);
    assert_eq!(heard(&mut desk, &mut program), []);
    assert_eq!(helper.heard.taken, [Taken::Stopped]);
}
