use std::rc::Rc;

use vde_core::{DmaBuf, Layout, Size, Turn};
use vde_vk::{
    Curve, Depth, Device, Instance, Kind, Onto, Original, Painter, Parcel, Pipelines, Reader,
    Texture,
};

use super::{Card, SIZE, cut, kept_by, samples_of, whole_of};

struct Another {
    device: Device,
    pipelines: Rc<Pipelines>,
}

impl Another {
    fn found() -> Option<Self> {
        let instance = Instance::open().unwrap();
        let adapter = instance
            .adapters()
            .unwrap()
            .into_iter()
            .find(|adapter| adapter.kind == Kind::Software)?;

        let device = instance.device_without_a_node(&adapter).unwrap();

        Some(Self {
            pipelines: Pipelines::new(&device).unwrap(),
            device,
        })
    }

    fn shows(&self, texture: &Rc<Texture>) -> Vec<u8> {
        let onto = Onto {
            size: SIZE,
            depth: Depth::Half,
            turn: Turn::Upright,
        };
        let mut painter = Painter::to_read(&self.pipelines, onto).unwrap();
        let stroke = if texture.is_in_yuv() {
            samples_of(texture, SIZE)
        } else {
            whole_of(texture)
        };

        painter
            .paint_to_read(&[stroke], &kept_by(Curve::Gamma(1.0)), &cut(true))
            .unwrap();
        painter.read().unwrap().unwrap().to_vec()
    }
}

fn bytes_of(format: u32, from: u32) -> Vec<Vec<u8>> {
    let pixels = (SIZE.width * SIZE.height).unsigned_abs();
    let noise = |at: u32| (at + from).wrapping_mul(2_654_435_761) >> 13;
    let many = |bytes: u32| (0..bytes).map(|at| noise(at) as u8).collect::<Vec<u8>>();
    let in_ten_bits = |samples: u32| {
        (0..samples)
            .flat_map(|at| ((noise(at) as u16) << 6).to_le_bytes())
            .collect::<Vec<u8>>()
    };
    let below_one = |samples: u32| {
        (0..samples)
            .flat_map(|at| (noise(at) as u16 % 0x3c00).to_le_bytes())
            .collect::<Vec<u8>>()
    };

    match format {
        DmaBuf::NV12 => vec![many(pixels), many(pixels / 2)],
        DmaBuf::P010 => vec![in_ten_bits(pixels), in_ten_bits(pixels / 2)],
        DmaBuf::ABGR16161616F | DmaBuf::XBGR16161616F => vec![below_one(pixels * 4)],
        _ => vec![many(pixels * 4)],
    }
}

fn named(format: u32) -> String {
    String::from_utf8_lossy(&format.to_le_bytes()).into_owned()
}

fn taken(
    device: &Device,
    (size, format): (Size, u32),
    reader: Reader,
    original: &Rc<Original>,
) -> Parcel {
    let parcel = Parcel::new(device, size, format, reader).unwrap();
    let _ = parcel.takes(original, 0..u32::MAX).unwrap();

    parcel.wait().unwrap();
    parcel
}

#[test]
#[ignore = "needs a GPU and lavapipe"]
fn a_picture_in_any_layout_one_gpu_drew_is_the_same_to_the_bit_on_another() {
    let (Some(card), Some(another)) = (Card::found(), Another::found()) else {
        return;
    };
    let device = &card.lender.device;
    let layouts = device.layouts();
    let taken_by_the_other = another.device.layouts();

    for layout in &layouts {
        let Layout {
            format, modifier, ..
        } = *layout;
        let what = format!("{} {modifier:#x}", named(format));
        let bytes = bytes_of(format, 1);

        let drawn = device.draws_as_a_program(SIZE, *layout, &bytes).unwrap();
        let original = Original::over(device, &drawn).unwrap();

        let by_hand = taken(device, (SIZE, format), Reader::TheProcessor, &original);
        let filled = Rc::new(Texture::to_fill_in(&another.pipelines, SIZE, format).unwrap());

        filled.fill_from(&by_hand, format, &(0..u32::MAX)).unwrap();

        let is_taken_in_rows = taken_by_the_other
            .iter()
            .any(|known| (known.format, known.modifier) == (format, DmaBuf::LINEAR));

        assert!(is_taken_in_rows, "{what}");

        let parcel = taken(device, (SIZE, format), Reader::AnotherGpu, &original);
        let lent = parcel.lent(SIZE, format).unwrap();
        let imported = Rc::new(Texture::over(&another.pipelines, &lent).unwrap());

        assert!(
            another.device.takes_back(&lent).unwrap() == bytes,
            "{what} came over otherwise"
        );
        assert!(
            another.shows(&imported) == another.shows(&filled),
            "{what} is shown otherwise"
        );
    }

    eprintln!("{} layouts came over", layouts.len());
}

#[test]
#[ignore = "needs a GPU and lavapipe"]
fn only_the_rows_that_are_asked_for_are_written_over() {
    const ROWS: std::ops::Range<u32> = 40..61;

    let (Some(card), Some(another)) = (Card::found(), Another::found()) else {
        return;
    };
    let device = &card.lender.device;
    let layouts = device.layouts();

    for format in [DmaBuf::XRGB8888, DmaBuf::ABGR16161616F, DmaBuf::NV12] {
        let layout = *layouts
            .iter()
            .rfind(|layout| layout.format == format)
            .unwrap();
        let [before, after] = [1, 77].map(|from| bytes_of(format, from));

        let [old, new] = [&before, &after].map(|bytes| {
            let drawn = device.draws_as_a_program(SIZE, layout, bytes).unwrap();

            Original::over(device, &drawn).unwrap()
        });

        let wanted: Vec<Vec<u8>> = before
            .iter()
            .zip(&after)
            .enumerate()
            .map(|(plane, (before, after))| {
                let rows = SIZE.height as usize >> plane;
                let bytes_of_a_row = before.len() / rows;
                let changed = if plane == 0 { 40..61 } else { 20..31 };

                (0..rows)
                    .flat_map(|row| {
                        let from = if changed.contains(&row) {
                            after
                        } else {
                            before
                        };

                        from[row * bytes_of_a_row..][..bytes_of_a_row].to_vec()
                    })
                    .collect()
            })
            .collect();

        let parcel = taken(device, (SIZE, format), Reader::AnotherGpu, &old);
        let lent = parcel.lent(SIZE, format).unwrap();
        let _ = parcel.takes(&new, ROWS).unwrap();

        parcel.wait().unwrap();

        assert!(
            another.device.takes_back(&lent).unwrap() == wanted,
            "{}",
            named(format)
        );

        let by_hand = taken(device, (SIZE, format), Reader::TheProcessor, &old);
        let filled = Rc::new(Texture::to_fill_in(&another.pipelines, SIZE, format).unwrap());

        filled.fill_from(&by_hand, format, &(0..u32::MAX)).unwrap();

        let _ = by_hand.takes(&new, ROWS).unwrap();

        filled.fill_from(&by_hand, format, &ROWS).unwrap();

        let imported = Rc::new(Texture::over(&another.pipelines, &lent).unwrap());

        assert!(
            another.shows(&imported) == another.shows(&filled),
            "{} filled by hand",
            named(format)
        );
    }
}
