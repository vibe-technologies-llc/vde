use std::collections::BTreeSet;

use vde_color::{Described, Display, Stored};
use vde_core::{Rect, Seen, Size};
use vde_vk::{Depth, Onto};

use super::{pack_ten, unpack_eight, unpack_ten};
use crate::{Image, Renderer, Scene};

const BLUE: usize = 2;
const RAMP: Size = Size {
    width: 2048,
    height: 64,
};

struct Bands {
    levels: usize,
    widest: usize,
    furthest_off: f64,
}

fn ramp_in(renderer: &Renderer, depth: Depth) -> Vec<Vec<f64>> {
    let picture = renderer.picture_in(RAMP, Depth::Ten, false).unwrap();
    let row: Vec<u8> = (0..RAMP.width)
        .flat_map(|x| pack_ten([f64::from(x) / f64::from(RAMP.width - 1); 3]))
        .collect();

    picture
        .fill(
            RAMP.width as u32 * Depth::Ten.bytes_of_a_pixel() as u32,
            |into| {
                into.copy_from_slice(&row.repeat(RAMP.height as usize));
                Ok(())
            },
        )
        .unwrap();

    let mut scene = Scene::default();

    scene.image(Image {
        area: Rect::new(0, 0, RAMP.width, RAMP.height),
        seen: Seen::WHOLE,
        picture,
        opacity: 1.0,
        colours: Described::SRGB,
        stored: Stored::AS_USUAL,
        is_opaque: true,
    });

    let onto = Onto {
        depth,
        ..Onto::plain(RAMP)
    };
    let mut canvas = renderer.canvas_to_read(onto, &Display::SRGB).unwrap();

    canvas.draw_to_read(&scene).unwrap();

    let pixels = canvas.read().unwrap().unwrap();
    let (width, height) = (RAMP.width as usize, RAMP.height as usize);

    (0..height)
        .map(|y| {
            (0..width)
                .map(|x| match depth {
                    Depth::Ten => f64::from(unpack_ten(pixels, width, x, y)[BLUE]) / 1023.0,
                    _ => f64::from(unpack_eight(pixels, width, x, y)[BLUE]) / 255.0,
                })
                .collect()
        })
        .collect()
}

fn through(table: &[[u16; 3]], signal: f64) -> f64 {
    let at = signal * (table.len() - 1) as f64;
    let below = at.floor() as usize;
    let above = (below + 1).min(table.len() - 1);

    let [below_it, above_it] = [below, above].map(|at| f64::from(table[at][BLUE]) / 65_535.0);

    below_it + (above_it - below_it) * at.fract()
}

fn bands(rows: &[Vec<f64>], table: &[[u16; 3]], most: f64) -> Bands {
    let sent: Vec<Vec<u32>> = rows
        .iter()
        .map(|row| {
            row.iter()
                .map(|signal| (through(table, *signal) * most).round() as u32)
                .collect()
        })
        .collect();

    let levels: BTreeSet<u32> = sent.iter().flatten().copied().collect();
    let columns: Vec<Vec<u32>> = (0..rows[0].len())
        .map(|x| sent.iter().map(|row| row[x]).collect())
        .collect();
    let is_flat = |column: &Vec<u32>| column.iter().all(|level| *level == column[0]);

    let widest = columns
        .chunk_by(|one, other| is_flat(one) && is_flat(other) && one[0] == other[0])
        .map(<[_]>::len)
        .max()
        .unwrap();
    let furthest_off = columns
        .iter()
        .enumerate()
        .map(|(x, column)| {
            let seen = column.iter().copied().map(f64::from).sum::<f64>() / column.len() as f64;
            let wanted = through(table, x as f64 / (columns.len() - 1) as f64);

            (seen / most - wanted).abs()
        })
        .fold(0.0, f64::max);

    Bands {
        levels: levels.len(),
        widest,
        furthest_off,
    }
}

#[test]
#[ignore = "needs a Vulkan driver"]
fn a_grey_ramp_in_warm_light_keeps_more_levels_in_ten_bits_and_no_band_is_wider() {
    const EVENING: f64 = 3400.0;
    const LENGTH: usize = 4096;

    let renderer = Renderer::open_to_draw().unwrap();
    let table = Display::SRGB.table(Some(EVENING), None, LENGTH).unwrap();

    let drawn_in_eight = ramp_in(&renderer, Depth::Eight);
    let drawn_in_ten = ramp_in(&renderer, Depth::Ten);

    let eight = bands(&drawn_in_eight, &table, 255.0);
    let only_sent_in_ten = bands(&drawn_in_eight, &table, 1023.0);
    let ten = bands(&drawn_in_ten, &table, 1023.0);
    let cut_off_by_the_card = bands(&drawn_in_ten, &table, 255.0);

    for (name, found) in [
        ("eight", &eight),
        ("only sent in ten", &only_sent_in_ten),
        ("ten", &ten),
        ("cut off by the card", &cut_off_by_the_card),
    ] {
        println!(
            "{name}: {} levels, widest band {}, {:.6} off",
            found.levels, found.widest, found.furthest_off
        );
    }

    assert!(ten.levels > 3 * eight.levels);
    assert!(ten.widest <= eight.widest);
    assert!(ten.furthest_off < eight.furthest_off / 2.0);

    assert!(only_sent_in_ten.widest <= eight.widest);
    assert!(only_sent_in_ten.furthest_off < eight.furthest_off);

    assert!(cut_off_by_the_card.widest > eight.widest);
}
