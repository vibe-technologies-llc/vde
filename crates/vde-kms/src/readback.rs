use std::{
    os::fd::AsFd,
    rc::Rc,
    thread,
    time::{Duration, Instant},
};

use drm::{
    ClientCapability, Device as _,
    buffer::{Buffer, DrmFourcc},
    control::{AtomicCommitFlags, Device as _, atomic::AtomicModeReq, connector::Interface},
};
use drm_ffi::mode::add_fb2;
use vde_color::{Conversion, Described, Display, Primaries, Signal, Transfer, half_a_step_of};
use vde_core::{DmaBuf, PlaneLayout, Rect, Size};

use crate::{
    Card, Error, Laid, Layers, Level, Output, Picture, Pipeline, Raised,
    card::tests::{waits_for_the_flip, with_a_plane_above},
    node::{NOTHING, Properties},
    pipeline::PIPELINE,
};

const DEEP: u32 = u32::from_le_bytes(*b"XR48");
const PLACE: Rect = Rect::new(100, 60, 640, 512);
const BLACK: [f64; 3] = [0.0; 3];

struct Sheet(Picture);

struct Seen {
    size: Size,
    pixels: Vec<[f64; 3]>,
}

impl Sheet {
    fn new(card: &Card, size: Size, paint: &dyn Fn(&mut [u8], usize)) -> Self {
        const READ_AND_WRITE: u32 = 0o2_000_002;

        let whole = (size.width.unsigned_abs(), size.height.unsigned_abs());
        let mut memory = card
            .node
            .create_dumb_buffer(whole, DrmFourcc::Xrgb8888, 32)
            .unwrap();

        let stride = memory.pitch();

        paint(
            card.node.map_dumb_buffer(&mut memory).unwrap().as_mut(),
            stride as usize,
        );

        let shared = DmaBuf {
            memory: card
                .node
                .buffer_to_prime_fd(memory.handle(), READ_AND_WRITE)
                .unwrap(),
            memory_of_colour: None,
            size,
            format: DmaBuf::XRGB8888,
            modifier: DmaBuf::LINEAR,
            planes: vec![PlaneLayout { offset: 0, stride }],
        };

        Self(Picture::of(&card.node, &shared, false).unwrap())
    }

    fn of_colours(card: &Card, size: Size) -> Self {
        Self::new(card, size, &|bytes, stride| {
            for (y, row) in bytes.chunks_exact_mut(stride).enumerate() {
                for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let [red, green, blue] = colour_at(x, y);

                    pixel.copy_from_slice(&[blue, green, red, 0]);
                }
            }
        })
    }
}

impl Seen {
    fn through(card: &Card, output: &Output) -> Self {
        const UNTOUCHED: u8 = 0xa5;
        const PATIENCE: Duration = Duration::from_secs(2);

        let size = output.size();
        let (across, down) = (size.width.unsigned_abs(), size.height.unsigned_abs());

        let mut memory = card
            .node
            .create_dumb_buffer((across, down), DrmFourcc::Xrgb16161616f, 64)
            .unwrap();

        let pitch = memory.pitch();
        let [stride, width, height] = [pitch, across, down].map(|length| length as usize);

        card.node
            .map_dumb_buffer(&mut memory)
            .unwrap()
            .fill(UNTOUCHED);

        let onto = add_fb2(
            card.as_fd(),
            across,
            down,
            DEEP,
            &[u32::from(memory.handle()), 0, 0, 0],
            &[pitch, 0, 0, 0],
            &[0; 4],
            &[0; 4],
            0,
        )
        .unwrap();

        hands_over(card, output, onto.fb_id);

        let until = Instant::now() + PATIENCE;
        let last = (height - 1) * stride + width * 8 - 8;

        loop {
            let mapped = card.node.map_dumb_buffer(&mut memory).unwrap();

            if mapped[last..last + 6] != [UNTOUCHED; 6] {
                break;
            }

            assert!(Instant::now() < until, "nothing was written back");

            thread::sleep(Duration::from_millis(5));
        }

        let mapped = card.node.map_dumb_buffer(&mut memory).unwrap();
        let pixels = mapped
            .chunks_exact(stride)
            .take(height)
            .flat_map(|row| row[..width * 8].as_chunks::<8>().0)
            .map(|pixel| {
                [4, 2, 0].map(|at| {
                    f64::from(u16::from_le_bytes([pixel[at], pixel[at + 1]])) / f64::from(u16::MAX)
                })
            })
            .collect();

        Self { size, pixels }
    }

    fn furthest_from(&self, area: Rect, told: impl Fn([f64; 3]) -> [f64; 3]) -> f64 {
        let across = self.size.width.unsigned_abs() as usize;
        let [left, top, width, height] = [
            area.origin.x,
            area.origin.y,
            area.size.width,
            area.size.height,
        ]
        .map(|length| length.unsigned_abs() as usize);

        (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .flat_map(|(x, y)| {
                let shown = self.pixels[(top + y) * across + left + x];
                let written = colour_at(x, y).map(|one| f64::from(one) / 255.0);

                shown
                    .into_iter()
                    .zip(told(written))
                    .map(|(shown, told)| (shown - told).abs())
            })
            .fold(0.0, f64::max)
    }
}

fn colour_at(x: usize, y: usize) -> [u8; 3] {
    const STEPS: usize = 32;
    const APART: usize = 8;

    let level = |step: usize| (step % STEPS * APART + step % STEPS / 4) as u8;

    if y % 8 == 0 {
        [(x % 256) as u8; 3]
    } else {
        [level(x), level(y), level(x / STEPS + y / STEPS * 7)]
    }
}

fn hands_over(card: &Card, output: &Output, onto: u32) {
    card.node
        .set_client_capability(ClientCapability::WritebackConnectors, true)
        .unwrap();

    let handles = card.node.resource_handles().unwrap();
    let reader = handles
        .connectors()
        .iter()
        .find(|handle| {
            card.node
                .get_connector(**handle, false)
                .is_ok_and(|info| info.interface() == Interface::Writeback)
        })
        .expect("the card writes nothing back");
    let told = Properties::of(&card.node, *reader).unwrap();
    let mut request = AtomicModeReq::new();

    told.set(
        &mut request,
        &[
            ("CRTC_ID", u32::from(output.crtc()).into()),
            ("WRITEBACK_FB_ID", onto.into()),
        ],
    )
    .unwrap();
    card.node
        .commit(AtomicCommitFlags::ALLOW_MODESET, request)
        .unwrap();
}

fn laid<'a>(sheet: &'a Sheet, pipeline: Option<&'a Rc<Pipeline>>) -> Laid<'a> {
    Laid {
        picture: &sheet.0,
        pipeline,
        ready: None,
        changed: &[],
    }
}

fn recoloured_on(card: &Card, output: &Output) -> [bool; 2] {
    [output.route.plane, output.above.as_ref().unwrap().plane]
        .map(|plane| Properties::of(&card.node, plane).unwrap().value(PIPELINE) != NOTHING)
}

#[test]
#[ignore = "needs a card with colour pipelines on its planes and writeback that nobody uses, such as vkms"]
fn a_picture_in_other_colours_is_shown_by_a_plane_as_the_shader_would_draw_it() {
    let (card, mut output) = with_a_plane_above();

    let written = Described {
        signal: Signal::Srgb,
        ..Described::SRGB
    };
    let screen = Display {
        transfer: Transfer::Srgb,
        ..Display::srgb(Primaries::DISPLAY_P3)
    };
    let within = half_a_step_of(8);

    let conversion = Conversion::between(&written, &screen).unwrap();
    let of_a_reference_display = Conversion::between(&Described::SRGB, &screen).unwrap();

    let whole = Rect {
        size: output.size(),
        ..Rect::default()
    };
    let colours = Sheet::of_colours(&card, output.size());
    let smaller = Sheet::of_colours(&card, PLACE.size);
    let black = Sheet::new(&card, output.size(), &|bytes, _| {
        bytes.fill(0);
    });

    let [on_the_screen, above] = [Level::Screen, Level::Above]
        .map(|level| Rc::new(output.pipeline(level, &conversion, within).unwrap()));
    let refused = output.pipeline(Level::Screen, &of_a_reference_display, within);

    assert!(matches!(refused.err(), Some(Error::Plan(_))));

    let mut shows = |layers: Layers<'_>| {
        output.show(layers).unwrap();
        waits_for_the_flip(&card, &output);

        let planes = recoloured_on(&card, &output);

        (Seen::through(&card, &output), planes)
    };
    let as_written = |colour| colour;
    let as_the_shader = |colour| conversion.shown(colour);

    let (seen, planes) = shows(Layers {
        whole: Some(laid(&colours, None)),
        ..Layers::default()
    });

    assert_eq!(planes, [false, false]);
    assert!(seen.furthest_from(whole, as_written) < 1e-4);
    assert!(seen.furthest_from(whole, as_the_shader) > 10.0 * within);

    let (seen, planes) = shows(Layers {
        whole: Some(laid(&colours, Some(&on_the_screen))),
        ..Layers::default()
    });
    let off_by = seen.furthest_from(whole, as_the_shader);

    println!("the plane of the screen is off by {off_by}, and {within} is allowed");

    assert_eq!(planes, [true, false]);
    assert!(off_by <= within, "{off_by}");

    let (seen, planes) = shows(Layers {
        whole: Some(laid(&colours, None)),
        ..Layers::default()
    });

    assert_eq!(planes, [false, false]);
    assert!(seen.furthest_from(whole, as_written) < 1e-4);

    let (seen, planes) = shows(Layers {
        whole: Some(laid(&black, None)),
        raised: Raised::At {
            laid: laid(&smaller, Some(&above)),
            area: PLACE,
        },
        ..Layers::default()
    });
    let off_by = seen.furthest_from(PLACE, as_the_shader);

    println!("the plane above is off by {off_by}, and {within} is allowed");

    assert_eq!(planes, [false, true]);
    assert!(off_by <= within, "{off_by}");
    assert_eq!(seen.pixels[0], BLACK);

    let (seen, planes) = shows(Layers {
        whole: Some(laid(&colours, None)),
        raised: Raised::Nowhere,
        ..Layers::default()
    });

    assert_eq!(planes, [false, false]);
    assert!(seen.furthest_from(whole, as_written) < 1e-4);

    let both_recoloured = Layers {
        whole: Some(laid(&colours, Some(&on_the_screen))),
        raised: Raised::At {
            laid: laid(&smaller, Some(&above)),
            area: PLACE,
        },
        ..Layers::default()
    };
    let goes_dark: [&dyn Fn(&mut Output); 3] = [
        &|output| output.darken().unwrap(),
        &|output| output.leaves_no_colours().unwrap(),
        &|output| {
            card.clear_for(&[]).unwrap();
            output.was_taken_away();
        },
    ];

    for goes_dark in goes_dark {
        output.show(both_recoloured).unwrap();
        waits_for_the_flip(&card, &output);

        assert_eq!(recoloured_on(&card, &output), [true, true]);

        goes_dark(&mut output);

        assert_eq!(recoloured_on(&card, &output), [false, false]);
    }
}
