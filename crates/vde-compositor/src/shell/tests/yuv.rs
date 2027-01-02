use std::{
    fs::File,
    io::{Write, pipe},
    os::fd::{AsFd, OwnedFd},
    sync::Arc,
};

use vde_color::{Alpha, Chroma, Coefficients, Range, Stored, Yuv};
use vde_core::{DeviceNumber, DmaBuf, Layout};
use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_protocols::wp::{
    color_representation::v1::client::wp_color_representation_surface_v1::{
        AlphaMode, ChromaLocation, Coefficients as Named, Range as Ranged,
        WpColorRepresentationSurfaceV1,
    },
    linux_dmabuf::zv1::client::{
        zwp_linux_buffer_params_v1::{Flags, ZwpLinuxBufferParamsV1},
        zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
    },
};

use super::{Desk, Gpu, Guest, PLAIN, Pane, Program};
use crate::shell::{
    Buffer, Piece, Visitor,
    buffer::Fence,
    surface::Queued,
    tally::{Counts, Tally},
};

const TILED: u64 = 1234;
const IN_YUV: [Layout; 4] = [
    of_two_planes(DmaBuf::NV12, DmaBuf::LINEAR),
    of_two_planes(DmaBuf::NV12, TILED),
    of_two_planes(DmaBuf::P010, DmaBuf::LINEAR),
    of_two_planes(DmaBuf::P010, TILED),
];
const STRIDE: u32 = 64;
const INCOMPLETE: u32 = 3;
const NOT_A_FORMAT: u32 = 4;
const NOT_A_SIZE: u32 = 5;
const OUT_OF_BOUNDS: u32 = 6;
const NOT_A_BUFFER: u32 = 7;
const NO_MEMORY: u32 = 2;

#[derive(Clone, Copy, Debug)]
struct Plane {
    file: usize,
    offset: u32,
    stride: u32,
    modifier: u64,
}

#[derive(Clone, Debug)]
struct Written {
    format: u32,
    size: (i32, i32),
    files: Vec<usize>,
    planes: Vec<Plane>,
}

const fn of_two_planes(format: u32, modifier: u64) -> Layout {
    Layout {
        format,
        modifier,
        planes: 2,
    }
}

impl Written {
    fn honest(format: u32, (width, height): (i32, i32)) -> Self {
        let bytes = STRIDE * height.unsigned_abs();
        let plane = |offset| Plane {
            file: 0,
            offset,
            stride: STRIDE,
            modifier: DmaBuf::LINEAR,
        };

        Self {
            format,
            size: (width, height),
            files: vec![(bytes + bytes / 2) as usize],
            planes: vec![plane(0), plane(bytes)],
        }
    }

    fn apart(format: u32, (width, height): (i32, i32)) -> Self {
        let whole = Self::honest(format, (width, height));
        let bytes = STRIDE as usize * height as usize;
        let [luma, colour] = whole.planes[..] else {
            unreachable!()
        };

        Self {
            files: vec![bytes, bytes / 2],
            planes: vec![
                luma,
                Plane {
                    file: 1,
                    offset: 0,
                    ..colour
                },
            ],
            ..whole
        }
    }

    fn with(mut self, changes: impl FnOnce(&mut Self)) -> Self {
        changes(&mut self);
        self
    }

    fn params(&self, program: &Program) -> ZwpLinuxBufferParamsV1 {
        let params = program
            .global::<ZwpLinuxDmabufV1>()
            .create_params(&program.handle, ());
        let files: Vec<OwnedFd> = self
            .files
            .iter()
            .map(|length| Program::memory(*length))
            .collect();

        for (place, plane) in (0..).zip(&self.planes) {
            params.add(
                files[plane.file].as_fd(),
                place,
                plane.offset,
                plane.stride,
                (plane.modifier >> 32) as u32,
                plane.modifier as u32,
            );
        }

        params
    }

    fn is_asked_for(&self, program: &Program) {
        let (width, height) = self.size;

        self.params(program)
            .create(width, height, self.format, Flags::empty());
    }

    fn at_once(&self, program: &Program) -> WlBuffer {
        let (width, height) = self.size;
        let params = self.params(program);

        let buffer = params.create_immed(
            width,
            height,
            self.format,
            Flags::empty(),
            &program.handle,
            (),
        );

        params.destroy();
        buffer
    }
}

impl Desk {
    pub fn that_takes_films() -> Self {
        let mut desk = Self::new();
        let device = DeviceNumber {
            major: 226,
            minor: 128,
        };
        let layouts = [PLAIN].into_iter().chain(IN_YUV).collect();

        desk.shell
            .draws_with(Gpu::new(device, layouts).unwrap(), None);
        desk
    }

    fn stored(&self) -> Stored {
        self.shell
            .placed()
            .iter()
            .find(|placed| placed.piece == Piece::Picture)
            .unwrap()
            .stored
    }
}

impl Program {
    pub fn film(&self, format: u32, size: (i32, i32)) -> WlBuffer {
        Written::honest(format, size).at_once(self)
    }

    pub fn shows_a_film(&self, pane: &Pane, format: u32, size: (i32, i32)) {
        pane.surface.attach(Some(&self.film(format, size)), 0, 0);
        pane.surface.commit();
    }
}

const fn stored(range: Range, coefficients: Coefficients, chroma: Chroma) -> Stored {
    Stored {
        alpha: Alpha::Electrical,
        range,
        yuv: Some(Yuv {
            coefficients,
            chroma,
        }),
    }
}

#[test]
fn a_program_is_offered_both_ways_to_write_yuv_but_never_to_show_them_as_they_are() {
    let mut desk = Desk::that_takes_films();

    let mut program = desk.enter();

    let as_they_are: Vec<_> = IN_YUV
        .iter()
        .map(|layout| (layout.format, layout.modifier))
        .collect();
    let gpu: ZwpLinuxDmabufV1 = program.global();
    let _feedback = gpu.get_default_feedback(&program.handle, ());

    desk.talk(&mut program);

    let mut told = vec![(PLAIN.format, PLAIN.modifier)];

    told.extend(&as_they_are);

    assert_eq!(program.heard.told, told);

    desk.shell
        .shows_as_they_are("DP-1", as_they_are.into_iter());

    let pane = program.opened(&mut desk, 10, 10);

    pane.toplevel.set_fullscreen(None);
    desk.talk(&mut program);
    program.accept(&pane);
    pane.surface.attach(Some(&program.drawn(1000, 800)), 0, 0);
    pane.surface.commit();
    desk.talk(&mut program);
    desk.shell.was_stale(std::time::Duration::ZERO);
    program.heard.is_direct.clear();

    let _of_the_surface = gpu.get_surface_feedback(&pane.surface, &program.handle, ());

    desk.talk(&mut program);

    assert!(desk.shell.what_fills("DP-1").is_some());
    assert_eq!(program.heard.is_direct, [false]);
}

#[test]
fn a_film_nothing_is_said_of_is_read_by_the_lines_it_has() {
    let mut desk = Desk::that_takes_films();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 32, 16);

    for (format, lines, coefficients) in [
        (DmaBuf::NV12, 480, Coefficients::Bt601),
        (DmaBuf::NV12, 718, Coefficients::Bt601),
        (DmaBuf::NV12, 720, Coefficients::Bt709),
        (DmaBuf::P010, 2160, Coefficients::Bt709),
    ] {
        program.shows_a_film(&pane, format, (32, lines));
        desk.talk(&mut program);

        assert_eq!(
            desk.stored(),
            stored(Range::Limited, coefficients, Chroma::Left)
        );
    }

    program.show(&pane, 32, 16);
    desk.talk(&mut program);

    assert_eq!(desk.stored(), Stored::AS_USUAL);
}

#[test]
fn all_that_is_said_of_a_film_is_kept_until_it_is_taken_back() {
    let mut desk = Desk::that_takes_films();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 32, 16);

    program.shows_a_film(&pane, DmaBuf::NV12, (32, 16));
    desk.talk(&mut program);

    let said = program.represented(&pane);
    let usual = stored(Range::Limited, Coefficients::Bt601, Chroma::Left);

    for (named, coefficients) in [
        (Named::Bt601, Coefficients::Bt601),
        (Named::Bt709, Coefficients::Bt709),
        (Named::Bt2020, Coefficients::Bt2020),
    ] {
        for (ranged, range) in [
            (Ranged::Full, Range::Full),
            (Ranged::Limited, Range::Limited),
        ] {
            said.set_coefficients_and_range(named, ranged);
            pane.surface.commit();
            desk.talk(&mut program);

            assert_eq!(desk.stored(), stored(range, coefficients, Chroma::Left));
        }
    }

    for (location, chroma) in [
        (ChromaLocation::Type0, Chroma::Left),
        (ChromaLocation::Type1, Chroma::Middle),
        (ChromaLocation::Type2, Chroma::TopLeft),
        (ChromaLocation::Type3, Chroma::Top),
        (ChromaLocation::Type4, Chroma::BottomLeft),
        (ChromaLocation::Type5, Chroma::Bottom),
    ] {
        let before = desk.stored();

        said.set_chroma_location(location);
        desk.talk(&mut program);

        assert_eq!(desk.stored(), before);

        pane.surface.commit();
        desk.talk(&mut program);

        assert_eq!(
            desk.stored(),
            stored(Range::Limited, Coefficients::Bt2020, chroma)
        );
    }

    said.destroy();
    pane.surface.commit();
    desk.talk(&mut program);

    assert_eq!(desk.stored(), usual);
}

#[test]
fn what_is_said_of_yuv_and_of_rgb_is_not_taken_for_the_other() {
    type Says = fn(&WpColorRepresentationSurfaceV1);

    const WRONG_FOR_THE_PICTURE: u32 = 3;
    const NEVER_OFFERED: u32 = 2;

    let cases: [(bool, Says, Option<u32>); 9] = [
        (
            true,
            |said| said.set_coefficients_and_range(Named::Identity, Ranged::Full),
            Some(WRONG_FOR_THE_PICTURE),
        ),
        (
            true,
            |said| said.set_coefficients_and_range(Named::Identity, Ranged::Limited),
            Some(WRONG_FOR_THE_PICTURE),
        ),
        (
            false,
            |said| said.set_coefficients_and_range(Named::Bt601, Ranged::Limited),
            Some(WRONG_FOR_THE_PICTURE),
        ),
        (
            false,
            |said| said.set_coefficients_and_range(Named::Bt2020, Ranged::Full),
            Some(WRONG_FOR_THE_PICTURE),
        ),
        (
            false,
            |said| said.set_chroma_location(ChromaLocation::Type1),
            Some(WRONG_FOR_THE_PICTURE),
        ),
        (
            true,
            |said| said.set_coefficients_and_range(Named::Bt2020Cl, Ranged::Limited),
            Some(NEVER_OFFERED),
        ),
        (
            true,
            |said| said.set_coefficients_and_range(Named::Ictcp, Ranged::Full),
            Some(NEVER_OFFERED),
        ),
        (
            true,
            |said| {
                said.set_coefficients_and_range(Named::Bt709, Ranged::Full);
                said.set_chroma_location(ChromaLocation::Type2);
                said.set_alpha_mode(AlphaMode::Straight);
            },
            None,
        ),
        (
            false,
            |said| said.set_coefficients_and_range(Named::Identity, Ranged::Limited),
            None,
        ),
    ];

    for (place, (is_a_film, says, code)) in cases.into_iter().enumerate() {
        for is_said_first in [false, true] {
            let mut desk = Desk::that_takes_films();

            let mut program = desk.enter();

            let pane = program.pane();

            desk.talk(&mut program);
            program.accept(&pane);

            let said = program.represented(&pane);
            let picture = if is_a_film {
                program.film(DmaBuf::NV12, (32, 16))
            } else {
                program.drawn(16, 16)
            };

            if is_said_first {
                says(&said);
                pane.surface.commit();
            }

            pane.surface.attach(Some(&picture), 0, 0);
            pane.surface.commit();

            if !is_said_first {
                assert!(desk.is_heard_by(&mut program));

                says(&said);
                pane.surface.commit();
            }

            assert_eq!(desk.is_heard_by(&mut program), code.is_none(), "{place}");
            assert_eq!(
                program.fault(),
                code.map(|code| ("wp_color_representation_surface_v1".to_owned(), code)),
                "{place}"
            );
        }
    }
}

#[test]
fn a_surface_that_turns_from_a_film_to_a_picture_in_rgb_must_take_back_what_it_said() {
    let mut desk = Desk::that_takes_films();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 32, 16);
    let said = program.represented(&pane);

    said.set_coefficients_and_range(Named::Bt709, Ranged::Limited);
    program.shows_a_film(&pane, DmaBuf::P010, (32, 16));
    desk.talk(&mut program);

    assert_eq!(
        desk.stored(),
        stored(Range::Limited, Coefficients::Bt709, Chroma::Left)
    );

    said.destroy();
    program.show(&pane, 32, 16);
    desk.talk(&mut program);

    assert_eq!(desk.stored(), Stored::AS_USUAL);

    let said = program.represented(&pane);

    said.set_coefficients_and_range(Named::Bt709, Ranged::Limited);
    program.shows_a_film(&pane, DmaBuf::P010, (32, 16));
    desk.talk(&mut program);
    program.show(&pane, 32, 16);

    assert!(!desk.is_heard_by(&mut program));
}

#[test]
fn a_film_is_taken_with_its_planes_in_one_file_or_in_two() {
    let mut desk = Desk::that_takes_films();

    let mut program = desk.enter();

    let pane = program.opened(&mut desk, 32, 16);

    let tiled = |written: Written| {
        written.with(|written| {
            for plane in &mut written.planes {
                plane.modifier = TILED;
            }
        })
    };
    let turned_round = Written::honest(DmaBuf::NV12, (32, 16)).with(|written| {
        written.planes[0].offset = STRIDE * 8;
        written.planes[1].offset = 0;
    });

    let honest = [
        (Written::honest(DmaBuf::NV12, (64, 16)), 1),
        (Written::honest(DmaBuf::P010, (32, 16)), 1),
        (tiled(Written::honest(DmaBuf::NV12, (32, 16))), 1),
        (turned_round, 1),
        (Written::apart(DmaBuf::NV12, (32, 16)), 2),
        (tiled(Written::apart(DmaBuf::P010, (32, 16))), 2),
    ];

    for (written, files) in honest {
        pane.surface.attach(Some(&written.at_once(&program)), 0, 0);
        pane.surface.commit();
        desk.talk(&mut program);

        let unread = desk.shell.unread();
        let attached = &unread[0].1.attached;
        let Buffer::Drawn(drawn) = &attached.buffer else {
            panic!("{written:?} is taken for one in shared memory");
        };
        let laid_out: Vec<_> = drawn
            .memory
            .planes
            .iter()
            .map(|plane| (plane.offset, plane.stride))
            .collect();
        let wanted: Vec<_> = written
            .planes
            .iter()
            .map(|plane| (plane.offset, plane.stride))
            .collect();

        assert_eq!(laid_out, wanted);
        assert_eq!(drawn.memory.memory_of_colour.is_some(), files == 2);
        assert_eq!(attached.fences().len(), files);
    }
}

#[test]
fn planes_that_lie_are_refused_and_their_program_goes_on_or_is_cut_off_alone() {
    let film = || Written::honest(DmaBuf::NV12, (32, 16));
    let deep = || Written::honest(DmaBuf::P010, (32, 16));
    let apart = || Written::apart(DmaBuf::NV12, (32, 16));

    let lies: [(&str, Written, u32, bool); 24] = [
        (
            "one plane",
            film().with(|written| written.planes.truncate(1)),
            NOT_A_FORMAT,
            true,
        ),
        (
            "three planes",
            film().with(|written| written.planes.push(written.planes[1])),
            NOT_A_FORMAT,
            true,
        ),
        (
            "no plane",
            film().with(|written| written.planes.clear()),
            INCOMPLETE,
            false,
        ),
        (
            "an odd width",
            film().with(|written| written.size = (31, 16)),
            NOT_A_BUFFER,
            true,
        ),
        (
            "an odd height",
            film().with(|written| written.size = (32, 15)),
            NOT_A_BUFFER,
            true,
        ),
        (
            "no height",
            film().with(|written| written.size = (32, 0)),
            NOT_A_SIZE,
            false,
        ),
        (
            "a size below nothing",
            film().with(|written| written.size = (-32, -16)),
            NOT_A_SIZE,
            false,
        ),
        (
            "more lines than there are",
            film().with(|written| written.size = (32, i32::MAX - 1)),
            OUT_OF_BOUNDS,
            false,
        ),
        (
            "a colour past the end",
            film().with(|written| written.planes[1].offset += 2),
            OUT_OF_BOUNDS,
            false,
        ),
        (
            "a colour at the end of all numbers",
            film().with(|written| written.planes[1].offset = u32::MAX - 1),
            OUT_OF_BOUNDS,
            false,
        ),
        (
            "a luma past the end",
            film().with(|written| written.planes[0].offset = STRIDE * 9),
            OUT_OF_BOUNDS,
            false,
        ),
        (
            "endless rows of colour",
            film().with(|written| written.planes[1].stride = u32::MAX - 1),
            OUT_OF_BOUNDS,
            false,
        ),
        (
            "endless rows of luma",
            film().with(|written| written.planes[0].stride = u32::MAX),
            OUT_OF_BOUNDS,
            false,
        ),
        (
            "rows of luma that are too short",
            film().with(|written| written.planes[0].stride = 31),
            NOT_A_BUFFER,
            true,
        ),
        (
            "rows of colour that are too short",
            film().with(|written| written.planes[1].stride = 30),
            NOT_A_BUFFER,
            true,
        ),
        (
            "rows of no length",
            film().with(|written| written.planes[1].stride = 0),
            NOT_A_BUFFER,
            true,
        ),
        (
            "rows that hold eight bits of ten",
            deep().with(|written| written.planes[0].stride = 32),
            NOT_A_BUFFER,
            true,
        ),
        (
            "a colour between two bytes of a sample",
            deep().with(|written| written.planes[1].offset -= 2),
            NOT_A_BUFFER,
            true,
        ),
        (
            "both planes at one place",
            film().with(|written| written.planes[1].offset = 0),
            NOT_A_BUFFER,
            true,
        ),
        (
            "a colour over the last row of luma",
            film().with(|written| written.planes[1].offset -= STRIDE),
            NOT_A_BUFFER,
            true,
        ),
        (
            "planes in two layouts",
            film().with(|written| written.planes[1].modifier = TILED),
            NOT_A_BUFFER,
            true,
        ),
        (
            "a file of colour that is too short",
            apart().with(|written| written.files[1] -= 4),
            OUT_OF_BOUNDS,
            false,
        ),
        (
            "a file of luma that is too short",
            apart().with(|written| written.files[0] -= 4),
            OUT_OF_BOUNDS,
            false,
        ),
        (
            "rgb with its planes apart",
            apart().with(|written| written.format = DmaBuf::XRGB8888),
            NOT_A_FORMAT,
            true,
        ),
    ];

    let mut desk = Desk::that_takes_films();

    let mut beside = desk.enter();

    for (what, written, code, may_go_on) in lies {
        let fault = Some(("zwp_linux_buffer_params_v1".to_owned(), code));
        let mut asking = desk.enter();
        let mut hasty = desk.enter();

        written.is_asked_for(&asking);

        assert_eq!(desk.is_heard_by(&mut asking), may_go_on, "{what}");
        assert!(asking.heard.made.is_empty(), "{what}");

        if may_go_on {
            assert_eq!(asking.heard.failed, 1, "{what}");
        } else {
            assert_eq!(asking.fault(), fault, "{what}");
        }

        written.at_once(&hasty);

        assert!(!desk.is_heard_by(&mut hasty), "{what}");
        assert_eq!(hasty.fault(), fault, "{what}");

        desk.talk(&mut beside);
    }
}

#[test]
fn a_file_of_colour_counts_for_its_program_as_long_as_the_film_is_there() {
    const MOST: u32 = 3;

    let mut desk = Desk::that_takes_films();

    let bounded = |desk: &mut Desk| {
        desk.let_in_as(Visitor {
            tally: Arc::new(Tally::up_to([MOST; Counts::KINDS])),
            ..Guest::Program.into()
        })
    };
    let mut modest = bounded(&mut desk);
    let mut greedy = bounded(&mut desk);

    for _ in 0..2 * MOST {
        let film = Written::apart(DmaBuf::NV12, (32, 16)).at_once(&modest);

        desk.talk(&mut modest);
        film.destroy();
        desk.talk(&mut modest);
    }

    let _films = [(); 2].map(|()| Written::apart(DmaBuf::NV12, (32, 16)).at_once(&greedy));

    assert!(!desk.is_heard_by(&mut greedy));
    assert_eq!(
        greedy.fault(),
        Some(("zwp_linux_buffer_params_v1".to_owned(), NO_MEMORY))
    );
}

#[test]
fn a_picture_waits_until_both_its_files_are_drawn() {
    let mut desk = Desk::that_takes_films();

    let mut program = desk.enter();

    let _pane = program.opened(&mut desk, 32, 16);
    let id = desk.shell.placed()[0].surface;
    let ((luma, luma_is_drawn), (colour, colour_is_drawn)) = (pipe().unwrap(), pipe().unwrap());

    desk.shell
        .surfaces
        .get_mut(&id)
        .unwrap()
        .queued
        .push_back(Queued {
            number: 0,
            change: Default::default(),
            fences: vec![Fence(luma.into()), Fence(colour.into())],
            crossing: Default::default(),
        });

    let mut waits_once = |drawn: Option<OwnedFd>| {
        if let Some(drawn) = drawn {
            File::from(drawn).write_all(&[1]).unwrap();
        }

        desk.shell.let_through_what_is_drawn();
        (
            desk.shell.fences().count(),
            desk.shell.surfaces[&id].queued.len(),
        )
    };

    assert_eq!(waits_once(None), (2, 1));
    assert_eq!(waits_once(Some(colour_is_drawn.into())), (1, 1));
    assert_eq!(waits_once(Some(luma_is_drawn.into())), (0, 0));
}
