use std::{collections::HashSet, time::Duration};

use vde_core::{Point, Rect, Size};
use vde_protocol::client::{vde_pass_v1::VdePassV1, vde_regions_v1::VdeRegionsV1};
use wayland_client::{Proxy, delegate_noop};
use wayland_protocols::ext::{
    image_capture_source::v1::client::ext_image_capture_source_v1::ExtImageCaptureSourceV1,
    image_copy_capture::v1::client::{
        ext_image_copy_capture_manager_v1::ExtImageCopyCaptureManagerV1,
        ext_image_copy_capture_session_v1::ExtImageCopyCaptureSessionV1,
    },
};

use super::{
    Desk, Guest, Heard, PLAIN, Program,
    capture::{Taken, take_what_is_due},
    only_card,
    passes::{asking, enters, pass_by, sees_the_screen},
    screen,
};
use crate::shell::{PointerLook, Shown, Subject};

const SCREEN: Size = Size {
    width: 1000,
    height: 800,
};
const PART: Rect = Rect::new(600, 100, 300, 200);

delegate_noop!(Heard: VdeRegionsV1);

impl Program {
    fn region(&self, of: Size, part: Rect) -> ExtImageCaptureSourceV1 {
        self.region_on("DP-1", of, part)
    }

    fn region_on(&self, screen: &str, of: Size, part: Rect) -> ExtImageCaptureSourceV1 {
        self.global::<VdeRegionsV1>().create_source(
            screen.to_owned(),
            of.width,
            of.height,
            part.origin.x,
            part.origin.y,
            part.size.width,
            part.size.height,
            &self.handle,
            (),
        )
    }

    pub fn session_of(&self, of: Size, part: Rect) -> ExtImageCopyCaptureSessionV1 {
        self.session(&self.region(of, part))
    }
}

fn allow(pass: &VdePassV1, of: Size, part: Rect) {
    pass.allow_region(
        "DP-1".to_owned(),
        of.width,
        of.height,
        part.origin.x,
        part.origin.y,
        part.size.width,
        part.size.height,
    );
}

fn sees(desk: &mut Desk, helper: &mut Program, source: &ExtImageCaptureSourceV1) -> bool {
    helper.heard.taken.clear();

    let session = helper.session(source);

    desk.talk(helper);

    let is_let_in = !helper.heard.taken.contains(&Taken::Stopped);

    session.destroy();
    desk.talk(helper);
    is_let_in
}

#[test]
fn a_region_is_told_of_its_own_size_alone_and_only_that_part_is_drawn() {
    let mut desk = Desk::new();

    let mut helper = desk.let_in(Guest::Helper);

    desk.shell
        .knows_the_cards(vec![only_card(7, vec![PLAIN; 2])]);

    let session = helper.session_of(SCREEN, PART);

    desk.talk(&mut helper);

    let sizes: Vec<&Taken> = helper
        .heard
        .taken
        .iter()
        .filter(|taken| matches!(taken, Taken::Size(..)))
        .collect();

    assert_eq!(sizes, [&Taken::Size(300, 200)]);

    let first = helper.capture(&session, (300, 200));

    desk.talk(&mut helper);

    let due = desk.shell.captures_due("DP-1", &HashSet::new());

    assert_eq!(due.len(), 1);
    assert_eq!(due[0].view.area, PART);
    assert_eq!(due[0].size(), PART.size);
    assert!(!due[0].may_wait_for_a_change());

    for capture in due {
        capture.was_taken(Duration::from_secs(1), None);
    }

    first.destroy();

    let _second = helper.capture(&session, (300, 200));

    desk.talk(&mut helper);
    desk.shell.is_stale = true;
    desk.shell.was_stale(Duration::ZERO);

    let due = desk.shell.captures_due("DP-1", &HashSet::new());

    assert_eq!(due.len(), 1);
    assert_eq!(due[0].view.area, PART);
    assert_eq!(due[0].view.subject, Subject::AllAsItMoves);
    assert!(due[0].may_wait_for_a_change());
}

#[test]
fn a_buffer_as_large_as_the_screen_is_refused_for_a_region() {
    let mut desk = Desk::new();

    let mut helper = desk.let_in(Guest::Helper);

    let session = helper.session_of(SCREEN, PART);
    let _frame = helper.capture(&session, (1000, 800));

    desk.talk(&mut helper);

    assert_eq!(take_what_is_due(&mut desk), 0);

    desk.talk(&mut helper);

    assert_eq!(helper.heard.taken.last(), Some(&Taken::Failed));
}

#[test]
fn a_region_that_does_not_lie_on_the_screen_it_was_chosen_on_is_not_there() {
    let mut desk = Desk::new();

    let mut helper = desk.let_in(Guest::Helper);

    let of_before = Size {
        width: 2000,
        height: 800,
    };
    let regions = [
        (SCREEN, Rect::new(800, 100, 300, 200)),
        (SCREEN, Rect::new(-1, 0, 300, 200)),
        (SCREEN, Rect::new(0, 0, 0, 200)),
        (SCREEN, Rect::new(0, 0, -5, 200)),
        (SCREEN, Rect::new(i32::MAX, 0, i32::MAX, 200)),
        (of_before, PART),
    ];

    assert!({
        let source = helper.region(SCREEN, PART);
        sees(&mut desk, &mut helper, &source)
    });

    for (of, part) in regions {
        let source = helper.region(of, part);

        assert!(!sees(&mut desk, &mut helper, &source), "{of:?} {part:?}");
    }

    let elsewhere = helper.region_on("DP-9", SCREEN, PART);

    assert!(!sees(&mut desk, &mut helper, &elsewhere));
}

#[test]
fn a_region_ends_once_its_screen_gets_another_size_or_goes() {
    let larger = Shown {
        size: Size {
            width: 1200,
            height: 900,
        },
        ..screen("DP-1", 1.0)
    };

    for shown in [larger, screen("DP-2", 1.0)] {
        let mut desk = Desk::new();

        let mut helper = desk.let_in(Guest::Helper);

        let _session = helper.session_of(SCREEN, PART);

        desk.talk(&mut helper);

        assert!(!helper.heard.taken.contains(&Taken::Stopped));

        desk.shell.show_on(vec![shown]);
        desk.shell.was_stale(Duration::ZERO);
        desk.talk(&mut helper);

        assert_eq!(helper.heard.taken.last(), Some(&Taken::Stopped));
    }
}

#[test]
fn a_region_in_which_nothing_changed_goes_on_waiting_and_hears_nothing() {
    let mut desk = Desk::new();

    let mut helper = desk.let_in(Guest::Helper);

    let session = helper.session_of(SCREEN, PART);
    let first = helper.capture(&session, (300, 200));

    desk.talk(&mut helper);

    assert_eq!(take_what_is_due(&mut desk), 1);

    desk.talk(&mut helper);
    first.destroy();

    let _second = helper.capture(&session, (300, 200));

    desk.talk(&mut helper);
    helper.heard.taken.clear();
    helper.heard.capture_damage.clear();

    for _ in 0..20 {
        desk.shell.is_stale = true;
        desk.shell.was_stale(Duration::ZERO);

        let mut due = desk.shell.captures_due("DP-1", &HashSet::new());

        assert_eq!(due.len(), 1);

        desk.shell.goes_on_waiting(due.remove(0));

        assert!(desk.shell.captures_due("DP-1", &HashSet::new()).is_empty());

        desk.talk(&mut helper);
    }

    assert_eq!(helper.heard.taken, []);
    assert_eq!(helper.heard.capture_damage, []);

    desk.shell.is_stale = true;
    desk.shell.was_stale(Duration::ZERO);

    assert_eq!(take_what_is_due(&mut desk), 1);

    desk.talk(&mut helper);

    assert_eq!(helper.heard.taken, [Taken::Ready]);
}

#[test]
fn where_the_pointer_is_cannot_be_asked_of_a_region() {
    let mut desk = Desk::new();

    let mut helper = desk.let_in(Guest::Helper);

    let source = helper.region(SCREEN, PART);
    let (_, pointer) = helper.seat();

    let _pointing = helper
        .global::<ExtImageCopyCaptureManagerV1>()
        .create_pointer_cursor_session(&source, &pointer, &helper.handle, ());

    desk.talk(&mut helper);

    for x in [10, 700] {
        desk.shell.the_pointer_looks(
            "DP-1",
            Some(PointerLook {
                number: 1,
                area: Rect::new(x, 150, 24, 24),
                tip: Point { x: 2, y: 3 },
            }),
        );
        desk.talk(&mut helper);
    }

    assert_eq!(helper.heard.pointed_in, []);
}

#[test]
fn regions_are_offered_only_to_vdes_parts_and_helpers() {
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
            .any(|(_, name, _)| name == VdeRegionsV1::interface().name);

        assert_eq!(has, offered, "{guest:?}");
    }
}

#[test]
fn a_pass_for_a_region_shows_nothing_beside_it() {
    let (mut desk, mut part) = asking();
    let mut cast = desk.let_in(Guest::Helper);

    let (_pass, key) = pass_by(&mut desk, &mut part, |pass| allow(pass, SCREEN, PART));
    let without = cast.region(SCREEN, PART);

    assert!(!sees(&mut desk, &mut cast, &without));

    enters(&mut desk, &mut cast, &key);

    for (region, is_shown) in [
        (PART, true),
        (Rect::new(650, 150, 100, 100), true),
        (Rect::new(599, 100, 300, 200), false),
        (Rect::new(600, 100, 301, 200), false),
        (Rect::new(0, 0, 300, 200), false),
        (Rect::new(0, 0, 1000, 800), false),
    ] {
        let source = cast.region(SCREEN, region);

        assert_eq!(sees(&mut desk, &mut cast, &source), is_shown, "{region:?}");
    }

    assert!(!sees_the_screen(&mut desk, &mut cast));
}

#[test]
fn a_pass_for_a_region_hands_on_neither_its_screen_nor_a_larger_region() {
    let (mut desk, mut part) = asking();
    let mut first = desk.let_in(Guest::Helper);

    let (_pass, key) = pass_by(&mut desk, &mut part, |pass| allow(pass, SCREEN, PART));

    enters(&mut desk, &mut first, &key);

    let larger = Rect::new(500, 100, 400, 200);
    let (_wide, key_to_more) = pass_by(&mut desk, &mut first, |pass| {
        allow(pass, SCREEN, larger);
        pass.allow_screen("DP-1".to_owned());
    });
    let mut second = desk.let_in(Guest::Helper);

    enters(&mut desk, &mut second, &key_to_more);

    let source = second.region(SCREEN, larger);

    assert!(!sees(&mut desk, &mut second, &source));
    assert!(!sees_the_screen(&mut desk, &mut second));
}

#[test]
fn a_pass_for_a_screen_shows_its_regions_and_those_of_no_other() {
    let (mut desk, mut part) = asking();

    for (screen, is_shown) in [("DP-1", true), ("DP-9", false)] {
        let mut helper = desk.let_in(Guest::Helper);
        let (_pass, key) = pass_by(&mut desk, &mut part, |pass| {
            pass.allow_screen(screen.to_owned());
        });

        enters(&mut desk, &mut helper, &key);

        let source = helper.region(SCREEN, PART);

        assert_eq!(sees(&mut desk, &mut helper, &source), is_shown, "{screen}");
    }
}

mod drawn {
    use std::{collections::HashSet, fs::File, os::unix::fs::FileExt, time::Duration};

    use vde_core::{Rect, Rgba, Size};
    use vde_render::{Quad, Renderer, Scene};
    use wayland_client::protocol::{wl_buffer::WlBuffer, wl_shm::Format};
    use wayland_protocols::ext::image_copy_capture::v1::client::{
        ext_image_copy_capture_frame_v1::ExtImageCopyCaptureFrameV1,
        ext_image_copy_capture_session_v1::ExtImageCopyCaptureSessionV1,
    };

    use super::{
        super::{capture::Taken, screen},
        Desk, Guest, Program,
    };
    use crate::{captures::Captures, shell::Shown};

    const SCREEN: Size = Size {
        width: 64,
        height: 48,
    };
    const PART: Rect = Rect::new(16, 8, 32, 24);
    const OPEN: Rgba = Rgba::opaque(0, 200, 0);
    const SECRET: Rgba = Rgba::opaque(200, 0, 0);
    const MARK: Rgba = Rgba::opaque(0, 0, 200);

    struct Stand {
        desk: Desk,
        helper: Program,
        captures: Captures,
        renderer: Renderer,
        session: ExtImageCopyCaptureSessionV1,
        buffer: WlBuffer,
        file: File,
        frame: Option<ExtImageCopyCaptureFrameV1>,
        taken: u64,
    }

    impl Stand {
        fn new() -> Self {
            let mut desk = Desk::new();

            desk.shell.show_on(vec![Shown {
                size: SCREEN,
                ..screen("DP-1", 1.0)
            }]);
            desk.shell.was_stale(Duration::ZERO);

            let mut helper = desk.let_in(Guest::Helper);
            let Size { width, height } = PART.size;
            let session = helper.session_of(SCREEN, PART);

            let (_, buffer, file) =
                helper.pool_and_buffer_in(width, height, width * 4, Format::Xrgb8888);

            desk.talk(&mut helper);

            Self {
                desk,
                helper,
                captures: Captures::default(),
                renderer: Renderer::open_to_draw().unwrap(),
                session,
                buffer,
                file,
                frame: None,
                taken: 0,
            }
        }

        fn asks(&mut self) {
            self.helper.heard.taken.clear();
            self.helper.heard.capture_damage.clear();

            if let Some(before) = self.frame.take() {
                before.destroy();
            }

            self.frame = Some(self.helper.capture_into(&self.session, &self.buffer));
            self.desk.talk(&mut self.helper);
        }

        fn shows(&mut self, marks: &[Rect]) -> bool {
            self.desk.shell.is_stale = true;
            self.desk.shell.was_stale(Duration::ZERO);

            let mut due = self.desk.shell.captures_due("DP-1", &HashSet::new());

            assert_eq!(due.len(), 1);

            let capture = due.remove(0);
            let scene = all_of_the_screen_from(capture.view.area, marks);

            self.taken += 1;

            let unchanged = self.captures.take(
                capture,
                &scene,
                Duration::from_secs(self.taken),
                &self.renderer,
            );
            let is_taken = unchanged.is_none();

            if let Some(capture) = unchanged {
                self.desk.shell.goes_on_waiting(capture);
            }

            while self.captures.drawing().next().is_some() {
                self.captures.hand_over();
            }

            self.captures.hand_over();
            self.desk.talk(&mut self.helper);

            assert_eq!(self.helper.heard.taken.contains(&Taken::Ready), is_taken);
            is_taken
        }

        fn pixels(&self) -> Vec<[u8; 3]> {
            let Size { width, height } = PART.size;

            let mut bytes = vec![0; (width * height * 4) as usize];

            self.file.read_exact_at(&mut bytes, 0).unwrap();
            bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|&[blue, green, red, _]| [red, green, blue])
                .collect()
        }
    }

    fn all_of_the_screen_from(view: Rect, marks: &[Rect]) -> Scene {
        let whole = Rect {
            size: SCREEN,
            ..Rect::default()
        };
        let mut scene = Scene::default();

        let mut quad = |area: Rect, colour| {
            scene.quad(Quad {
                area: Rect::new(
                    area.origin.x - view.origin.x,
                    area.origin.y - view.origin.y,
                    area.size.width,
                    area.size.height,
                ),
                colour,
                corner: 0,
            });
        };

        quad(whole, SECRET);
        quad(PART, OPEN);

        for mark in marks {
            quad(*mark, MARK);
        }

        scene
    }

    #[test]
    #[ignore = "needs a Vulkan driver"]
    fn no_pixel_beside_a_region_is_ever_in_its_picture() {
        let mut stand = Stand::new();

        stand.asks();

        assert!(stand.shows(&[]));
        assert!(stand.pixels().iter().all(|pixel| *pixel == [0, 200, 0]));

        stand.asks();

        assert!(stand.shows(&[Rect::new(10, 0, 12, 12)]));

        let marked = stand
            .pixels()
            .iter()
            .filter(|pixel| **pixel == [0, 0, 200])
            .count();

        assert_eq!(marked, 6 * 4);
        assert!(
            stand
                .pixels()
                .iter()
                .all(|pixel| [[0, 200, 0], [0, 0, 200]].contains(pixel))
        );
    }

    #[test]
    #[ignore = "needs a Vulkan driver"]
    fn what_moves_beside_a_region_is_neither_drawn_nor_told_of_however_long_it_moves() {
        const INSIDE: Rect = Rect::new(20, 12, 4, 4);

        let mut stand = Stand::new();

        stand.asks();

        assert!(stand.shows(&[]));

        stand.asks();

        for step in 0..30 {
            assert!(!stand.shows(&[Rect::new(step % 8, step, 8, 6)]), "{step}");
            assert_eq!(stand.helper.heard.taken, []);
            assert_eq!(stand.helper.heard.capture_damage, []);
        }

        assert!(!stand.shows(&[]));
        assert!(stand.shows(&[Rect::new(0, 0, 8, 6), INSIDE]));
        assert_eq!(stand.helper.heard.capture_damage.len(), 1);

        let told = stand.helper.heard.capture_damage[0];
        let marked = Rect::new(4, 4, 4, 4);

        assert!(told.contains(&marked), "{told:?}");
        assert!(told.size.width <= 8 && told.size.height <= 8, "{told:?}");
    }
}
