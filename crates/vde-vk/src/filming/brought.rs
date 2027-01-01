use vde_core::{DmaBuf, Rect, Size};

use crate::{
    Correction, Curve, Cut, Depth, Device, Fetcher, Half, Instance, LightKept, Onto, Painter,
    Pipelines, Priority, Quad, Sheet, Stroke, Together,
};

const LARGEST: Size = Size {
    width: 4096,
    height: 2304,
};

struct Seen {
    lent: DmaBuf,
    bytes: Vec<u8>,
    _painter: Painter,
}

fn device() -> Option<Device> {
    let instance = Instance::open().unwrap();
    let adapters = instance.adapters().unwrap();

    let of_the_desktop = adapters
        .iter()
        .find(|adapter| adapter.can_draw_the_desktop());

    if let Some(adapter) = of_the_desktop {
        return instance.device(adapter, Priority::Ordinary).ok();
    }

    let adapter = adapters.iter().find(|adapter| adapter.can_draw())?;

    instance.device_without_a_node(adapter).ok()
}

const fn whole(size: Size) -> Rect {
    Rect::new(0, 0, size.width, size.height)
}

fn painted(device: &Device, size: Size) -> Seen {
    const AS_IT_IS: Correction = Correction {
        light: LightKept::InTheWorkingSpace,
        rows: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        curve: Curve::Srgb,
        glass: None,
    };
    const WHOLE: Cut = Cut {
        window: [0.0; 4],
        corner: 0.0,
        is_see_through: false,
    };
    const ACROSS: usize = 23;
    const DOWN: usize = 17;

    let pipelines = Pipelines::new(device).unwrap();
    let modifiers = device.modifiers(size, Depth::Eight).unwrap();

    let mut painter = Painter::new(&pipelines, Onto::plain(size), &modifiers).unwrap();

    let [width, height] = [size.width as f32, size.height as f32];

    let strokes: Vec<Stroke<'_>> = (0..ACROSS * DOWN)
        .map(|at| {
            let [column, row] = [at % ACROSS, at / ACROSS];
            let part = |steps: usize| (at * steps % 101) as f32 / 100.0;

            Stroke::Quad(Quad {
                area: [
                    (width * column as f32 / ACROSS as f32).floor(),
                    (height * row as f32 / DOWN as f32).floor(),
                    width,
                    height,
                ],
                colour: [part(7), part(31), part(53), 1.0],
                ..Quad::default()
            })
        })
        .collect();

    painter
        .paint(&strokes, &AS_IT_IS, &WHOLE, Half::First)
        .unwrap();

    let bytes = painter.pixels().unwrap().unwrap();

    Seen {
        lent: painter.exported(Half::First).unwrap(),
        bytes,
        _painter: painter,
    }
}

fn without_its_alpha(bytes: &[u8]) -> Vec<u8> {
    const MEANS_NOTHING: u8 = 7;

    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[blue, green, red, _]| [blue, green, red, MEANS_NOTHING])
        .collect()
}

fn filled(device: &Device, size: Size, bytes: &[u8]) -> Sheet {
    let bytes = without_its_alpha(bytes);
    let mut sheet = Sheet::to_fill(device, size).unwrap();

    sheet
        .fill(|into| {
            into.copy_from_slice(&bytes);
            Ok(())
        })
        .unwrap();
    sheet
}

fn fetched(fetcher: &mut Fetcher, sheet: &Sheet) -> [Vec<u8>; 2] {
    let (luma, chroma) = fetcher.fetch(sheet).unwrap();

    [luma.to_vec(), chroma.to_vec()]
}

#[test]
#[ignore = "needs a GPU"]
fn what_comes_through_shared_memory_is_filmed_in_the_very_numbers_of_memory_of_the_card() {
    const SIZES: [(i32, i32); 4] = [(128, 64), (331, 217), (1366, 767), (1, 3)];

    let Some(device) = device() else {
        return;
    };

    for (width, height) in SIZES {
        let size = Size { width, height };
        let seen = painted(&device, size);

        let in_memory = filled(&device, size, &seen.bytes);

        for part in [
            whole(size),
            Rect::new(width / 3, height / 5, width / 2 + 1, height / 2 + 1),
        ] {
            if part.size.width < 2 || part.size.height < 2 {
                continue;
            }

            let mut fetcher = Fetcher::new(&device, size, part, 30, LARGEST).unwrap();

            let on_the_card = fetcher.sheet(&seen.lent).unwrap();

            let straight = fetched(&mut fetcher, &on_the_card);

            assert!(straight == fetched(&mut fetcher, &in_memory), "{part:?}");
            assert!(straight == fetched(&mut fetcher, &in_memory), "{part:?}");

            let pixels = without_its_alpha(&seen.bytes);
            let (luma, chroma) = fetcher.fetch_pixels(&pixels).unwrap();

            assert!(straight == [luma, chroma], "{part:?}");
        }
    }
}

#[test]
#[ignore = "needs a GPU"]
fn a_sheet_shows_what_it_was_filled_with_last_and_one_that_was_lent_is_not_filled() {
    let Some(device) = device() else {
        return;
    };
    let size = Size {
        width: 67,
        height: 35,
    };

    let mut fetcher = Fetcher::new(&device, size, whole(size), 30, LARGEST).unwrap();
    let mut sheet = filled(&device, size, &vec![0; 67 * 35 * 4]);

    let [dark, _] = fetched(&mut fetcher, &sheet);

    sheet
        .fill(|into| {
            into.fill(u8::MAX);
            Ok(())
        })
        .unwrap();

    let [light, _] = fetched(&mut fetcher, &sheet);

    assert_eq!((dark[0], light[0]), (16, 235));

    let seen = painted(&device, size);
    let mut lent = fetcher.sheet(&seen.lent).unwrap();

    assert!(lent.fill(|_| Ok(())).is_err());
}

#[test]
#[ignore = "needs a GPU"]
fn a_part_across_screens_is_the_same_whichever_of_them_comes_through_shared_memory() {
    const MADE: Size = Size {
        width: 400,
        height: 180,
    };

    let Some(device) = device() else {
        return;
    };
    let [near, far] = [(233, 151), (317, 209)].map(|(width, height)| Size { width, height });

    let places = [
        (near, Rect::new(33, 11, 200, 140), Rect::new(0, 5, 200, 140)),
        (
            far,
            Rect::new(0, 3, 100, 90),
            Rect::new(200, 0, 200, MADE.height),
        ),
    ];
    let screens = places.map(|(size, ..)| painted(&device, size));

    let mut fetcher = Fetcher::new(&device, MADE, whole(MADE), 30, LARGEST).unwrap();

    let mut made = |comes_through_memory: [bool; 2]| {
        let mut together = Together::new(&device, MADE).unwrap();

        for ((seen, (size, from, to)), in_memory) in
            screens.iter().zip(places).zip(comes_through_memory)
        {
            let piece = if in_memory {
                filled(&device, size, &seen.bytes)
            } else {
                together.piece(&seen.lent).unwrap()
            };

            together.lay(&piece, from, to).unwrap();
        }

        fetched(&mut fetcher, together.made())
    };

    let by_the_card = made([false, false]);

    for way in [[true, false], [false, true], [true, true]] {
        assert!(by_the_card == made(way), "{way:?}");
    }
}
