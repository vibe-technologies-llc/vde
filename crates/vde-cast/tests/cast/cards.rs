use std::{
    env,
    path::PathBuf,
    process::{Command, Stdio},
};

use vde_color::{Coefficients, Range, Transfer, Yuv};
use vde_core::{DeviceNumber, DmaBuf, PlaneLayout};
use vde_render::{Depth, Lender, Renderer};
use vde_stream::{
    Colours, Curve, Pixel,
    stand_ins::{Consumer, Daemon, Wanted},
};

use crate::{
    Film, What,
    compositor::{COLUMNS, Card, Compositor, Patch, SIDE, SIZE},
    joins,
    patches::{Arrived, BGRA, LINEAR, Look, PQ, Truth, truths, waits_for_a_picture},
    until,
};

const LAYER: &str = "VK_LAYER_KHRONOS_validation";
const ASKED: &str = "VDE_CAST_CASE";
const LAYOUT: &str = "VDE_CAST_LAYOUT";
const NODE: &str = "VDE_CAST_NODE";
const PIPEWIRE: &str = "VDE_CAST_PIPEWIRE";

const P010: Look = Look {
    pixel: Pixel::P010,
    colours: Colours::FILM_IN_PQ,
    pipewire_numbers: [62, 7, 14, 6, 2],
};
const NV12: Look = Look {
    pixel: Pixel::Nv12,
    colours: Colours::FILM,
    pipewire_numbers: [23, 1, 5, 3, 2],
};

struct Case {
    what: What,
    look: &'static Look,
    is_hdr: bool,
}

const CASES: [Case; 6] = [
    Case {
        what: What::Screen,
        look: &PQ,
        is_hdr: true,
    },
    Case {
        what: What::Screen,
        look: &LINEAR,
        is_hdr: true,
    },
    Case {
        what: What::Window,
        look: &BGRA,
        is_hdr: true,
    },
    Case {
        what: What::Window,
        look: &LINEAR,
        is_hdr: true,
    },
    Case {
        what: What::Screen,
        look: &P010,
        is_hdr: true,
    },
    Case {
        what: What::Screen,
        look: &NV12,
        is_hdr: false,
    },
];

fn card() -> Option<DeviceNumber> {
    Renderer::open(None).ok()?.adapter().render
}

fn code_of(pixel: Pixel) -> u32 {
    match pixel {
        Pixel::Bgrx => DmaBuf::XRGB8888,
        Pixel::Bgra => DmaBuf::ARGB8888,
        Pixel::Xrgb210 => DmaBuf::XRGB2101010,
        Pixel::RgbaF16 => DmaBuf::XBGR16161616F,
        Pixel::Nv12 => DmaBuf::NV12,
        Pixel::P010 => DmaBuf::P010,
    }
}

fn layouts_of(lender: &Lender, pixel: Pixel) -> Vec<u64> {
    let mut layouts = match pixel {
        Pixel::Nv12 | Pixel::P010 => lender.modifiers_in_yuv(SIZE, code_of(pixel)),

        Pixel::Bgrx | Pixel::Bgra => lender.modifiers_of_one_plane_in(SIZE, Depth::Eight),
        Pixel::Xrgb210 => lender.modifiers_of_one_plane_in(SIZE, Depth::Ten),
        Pixel::RgbaF16 => lender.modifiers_of_one_plane_in(SIZE, Depth::Half),
    }
    .unwrap();

    layouts.sort_unstable();
    layouts.dedup();
    layouts
}

fn is_installed(program: &str) -> bool {
    Command::new(program)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn beside(test: &str) -> String {
    let (_, inside) = module_path!().split_once("::").unwrap();

    format!("{inside}::{test}")
}

fn read_by_another_program(at: usize, layout: u64, node: u32, daemon: &Daemon) -> String {
    let run = Command::new(env::current_exe().unwrap())
        .args(["--ignored", "--exact", "--nocapture"])
        .arg(beside("a_program_of_its_own_reads_what_it_is_handed"))
        .env(ASKED, at.to_string())
        .env(LAYOUT, layout.to_string())
        .env(NODE, node.to_string())
        .env(PIPEWIRE, daemon.folder())
        .output()
        .unwrap();
    let said = [run.stdout, run.stderr]
        .map(|said| String::from_utf8_lossy(&said).into_owned())
        .concat();

    assert!(run.status.success() && said.contains("1 passed"), "{said}");
    said
}

#[test]
#[ignore = "needs a PipeWire daemon and a GPU with dma-bufs"]
fn what_is_filmed_into_dma_bufs_is_read_by_another_program_as_the_light_it_was() {
    if !is_installed("pipewire") {
        eprintln!("pipewire is not installed");
        return;
    }

    let Some(render) = card() else {
        eprintln!("there is no card that shares pictures");
        return;
    };
    let lender = Lender::open(Some(render)).unwrap();

    for (at, case) in CASES.iter().enumerate() {
        let &Case { what, look, is_hdr } = case;

        let layouts = layouts_of(&lender, look.pixel);

        if !layouts.contains(&DmaBuf::LINEAR) {
            eprintln!("{:?}: the card offers no linear layout", look.pixel);
        }

        if layouts.iter().all(|layout| *layout == DmaBuf::LINEAR) {
            eprintln!("{:?}: the card offers no tiled layout", look.pixel);
        }

        for layout in layouts {
            let daemon = Daemon::started();
            let compositor = Compositor::lending(daemon.folder(), Card { render, is_hdr });

            let film = Film::of(&daemon, &compositor, what);
            let said = read_by_another_program(at, layout, film.node, &daemon);

            let is_faulted = said.contains("VUID-");

            said.lines()
                .filter(|line| is_faulted || line.starts_with("read "))
                .for_each(|line| eprintln!("{line}"));
        }
    }
}

#[test]
#[ignore = "needs a PipeWire daemon and a GPU with dma-bufs"]
fn a_film_goes_on_once_another_card_draws_what_is_filmed() {
    if !is_installed("pipewire") {
        eprintln!("pipewire is not installed");
        return;
    }

    let Some(render) = card() else {
        eprintln!("there is no card that shares pictures");
        return;
    };
    let lender = Lender::open(Some(render)).unwrap();

    for (pixel, colours) in [(Pixel::Nv12, Colours::FILM), (Pixel::Bgrx, Colours::SRGB)] {
        let mut layouts = layouts_of(&lender, pixel);

        if !layouts.contains(&DmaBuf::LINEAR) {
            eprintln!("{pixel:?}: the card offers no linear layout");
            continue;
        }

        layouts.sort_by_key(|layout| *layout == DmaBuf::LINEAR);

        let daemon = Daemon::started();
        let card = Card {
            render,
            is_hdr: false,
        };

        let compositor = Compositor::beside_another_card(daemon.folder(), card);
        let film = Film::of(&daemon, &compositor, What::Screen);
        let wanted = Wanted {
            pixel,
            colours: Some(colours),
            takes_it_from_the_gpu: true,
        };
        let mut viewer = Consumer::taking_from_the_gpu(daemon.folder(), wanted, &layouts);

        joins(&mut viewer, film.node);
        sees_more(&mut viewer);

        let before = viewer.told().unwrap().modifier;

        compositor.leaves_it_to_the_other_card();
        until(&mut viewer, "the other card to draw", |viewer| {
            viewer.handed();
            compositor.has_the_other_card_drawn() && viewer.told().is_some()
        });

        for _ in 0..3 {
            sees_more(&mut viewer);
        }

        let after = viewer.told().unwrap();

        assert_eq!(after.pixel, pixel);

        if pixel == Pixel::Bgrx {
            assert_eq!(after.modifier, Some(DmaBuf::LINEAR));
        } else {
            assert_eq!(after.modifier, before);
        }
    }
}

fn sees_more(viewer: &mut Consumer) {
    let before = viewer.handed_over();

    until(viewer, "another picture", |viewer| {
        viewer.handed();
        viewer.handed_over() > before + 2
    });
}

#[test]
#[ignore = "needs a PipeWire daemon, a GPU with dma-bufs and the validation layers"]
fn the_validation_layers_find_nothing_wrong_with_what_is_filmed_and_read() {
    let run = Command::new(env::current_exe().unwrap())
        .args(["--ignored", "--exact", "--nocapture"])
        .arg(beside(
            "what_is_filmed_into_dma_bufs_is_read_by_another_program_as_the_light_it_was",
        ))
        .env("VK_INSTANCE_LAYERS", LAYER)
        .env("VK_LOADER_DEBUG", "layer")
        .output()
        .unwrap();
    let said = [run.stdout, run.stderr]
        .map(|said| String::from_utf8_lossy(&said).into_owned())
        .concat();

    assert!(run.status.success() && said.contains("1 passed"), "{said}");

    if !said.contains("read ") {
        eprintln!("nothing was filmed");
    } else if !said.contains(&format!("Insert instance layer \"{LAYER}\"")) {
        eprintln!("{LAYER} is not installed");
    } else {
        assert!(!said.contains("VUID-"), "{said}");
    }
}

#[test]
#[ignore = "the reader that the test beside it starts"]
fn a_program_of_its_own_reads_what_it_is_handed() {
    let Ok(at) = env::var(ASKED) else {
        return;
    };
    let asked = |name| env::var(name).unwrap();

    let case = &CASES[at.parse::<usize>().unwrap()];
    let layout: u64 = asked(LAYOUT).parse().unwrap();
    let node: u32 = asked(NODE).parse().unwrap();
    let folder = PathBuf::from(asked(PIPEWIRE));

    let &Case { what, look, .. } = case;
    let wanted = Wanted {
        pixel: look.pixel,
        colours: Some(look.colours),
        takes_it_from_the_gpu: true,
    };

    let mut viewer = Consumer::taking_from_the_gpu(&folder, wanted, &[layout]);

    joins(&mut viewer, node);

    let (shown, white) = waits_for_a_picture(&mut viewer, look);
    let told = viewer.told().unwrap();
    let planes = viewer.planes_of(shown);
    let mut files = viewer.dma_bufs_of(shown).into_iter();

    assert_eq!(told.size, SIZE);
    assert_eq!(told.modifier, Some(layout));
    assert_eq!(planes.len(), usize::from(told.pixel.planes()));

    let lent = DmaBuf {
        memory: files.next().unwrap(),
        memory_of_colour: files.next(),
        size: told.size,
        format: code_of(told.pixel),
        modifier: layout,
        planes: planes
            .iter()
            .map(|&[offset, _, stride]| PlaneLayout { offset, stride })
            .collect(),
    };
    let read = Lender::open(card()).unwrap().takes_back(&lent).unwrap();
    let arrived = Arrived {
        stride: read[0].len() / SIZE.height as usize,
        bytes: read[0].clone(),
        told,
        white,
    };

    assert_eq!(
        (arrived.told.pixel, arrived.told.colours),
        (look.pixel, look.colours)
    );

    let misses: Vec<String> = truths(what)
        .iter()
        .enumerate()
        .filter_map(|(at, (name, truth))| {
            let miss = if look.pixel.is_in_yuv() {
                film_misses(&arrived, &read[1], at, truth)
            } else {
                arrived.misses(at, truth)
            };

            miss.map(|miss| format!("{name}: {miss}"))
        })
        .collect();

    assert!(
        misses.is_empty(),
        "{what:?} {:?} in {layout:#x}:\n{}",
        look.pixel,
        misses.join("\n")
    );

    println!("read {what:?} {:?} in {layout:#x}", look.pixel);
}

fn film_misses(arrived: &Arrived, colour: &[u8], at: usize, truth: &Truth) -> Option<String> {
    const A_STEP: f64 = 1.0;

    let (bits, coefficients) = match arrived.told.pixel {
        Pixel::P010 => (10, Coefficients::Bt2020),
        _ => (8, Coefficients::Bt709),
    };
    let sample = |plane: &[u8], at: usize| {
        if bits == 8 {
            f64::from(plane[at])
        } else {
            let word = u16::from_le_bytes([plane[2 * at], plane[2 * at + 1]]);

            assert_eq!(word % 64, 0, "bits below the ten are not empty");
            f64::from(word / 64)
        }
    };
    let signal = arrived
        .expected(truth)
        .map(|light| match arrived.told.colours.curve {
            Curve::Pq => Transfer::Pq { white_nits: 1.0 }.encoded(light),
            _ => Transfer::REFERENCE.encoded(light / arrived.white),
        });
    let whole = if bits == 8 { 255.0 } else { 65535.0 / 64.0 };
    let written = Yuv {
        coefficients,
        ..Yuv::default()
    };

    let wanted = written
        .from_rgb(Range::Limited, bits)
        .applied_to(signal)
        .map(|code| code * whole);

    let area = Patch::area(at);
    let [x, y] = [area.origin.x + SIDE / 2, area.origin.y + SIDE / 2].map(|at| at as usize);
    let width = (COLUMNS * SIDE) as usize;

    let beside = y / 2 * (width / 2) + x / 2;

    let found = [
        sample(&arrived.bytes, y * width + x),
        sample(colour, 2 * beside),
        sample(colour, 2 * beside + 1),
    ];

    found
        .iter()
        .zip(&wanted)
        .any(|(found, wanted)| (found - wanted).abs() > A_STEP)
        .then(|| format!("{found:?} is not {wanted:.2?}"))
}
