use vde_core::Size;

use crate::planes::coded_side;

#[derive(Clone, Debug)]
pub struct Picture {
    pub luma: Vec<u8>,
    pub chroma: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    Still,
    Typing,
    Scrolling,
    Video,
    Movement,
}

type Colour = [u8; 3];

impl Scene {
    pub const ALL: [Self; 5] = [
        Self::Still,
        Self::Typing,
        Self::Scrolling,
        Self::Video,
        Self::Movement,
    ];
}

pub fn page(width: usize, height: usize, [across, down]: [i32; 2]) -> Picture {
    painted(width, height, |x, y| {
        let [x, y] = [x as i32 + across, y as i32 + down];

        written(x, y, i32::MAX)
    })
}

pub fn desktop(size: Size, scene: Scene, at: u32) -> Picture {
    let [width, height] = [size.width, size.height].map(|side| side.max(1) as usize);
    let coded = [size.width, size.height].map(|side| coded_side(side) as usize);
    let at = at as i32;

    painted(coded[0], coded[1], |x, y| {
        let [x, y] = [x.min(width - 1), y.min(height - 1)];

        if scene == Scene::Movement {
            return moving_world(x as f32 + at as f32 * 7.5, y as f32 + at as f32 * 3.0, at);
        }

        let [x, y] = [x as i32, y as i32];
        let [wide, high] = [width as i32, height as i32];

        if y >= high - 40 {
            let is_a_button = (x % 56 > 8) && (y - (high - 32)).unsigned_abs() < 14 && x < wide / 3;

            return if is_a_button {
                [(70 + x % 56 * 2) as u8, 150, 110]
            } else {
                [44, 128, 128]
            };
        }

        let window = [wide / 8, high / 12, wide * 3 / 4, high * 3 / 4];
        let [left, top, inner_wide, inner_high] = window;

        if x < left || y < top || x >= left + inner_wide || y >= top + inner_high {
            return [(60 + (x * 60 / wide) + (y * 80 / high)) as u8, 150, 115];
        }

        let [x, y] = [x - left, y - top];

        if y < 36 {
            return written(x - 12, y - 10, 30);
        }

        let y = y - 36;

        match scene {
            Scene::Scrolling => written(x, y + at * 23, i32::MAX),

            Scene::Typing => {
                let typed = 12 * 20 + at / 4;

                written(x, y, typed)
            }

            Scene::Video if x >= 40 && x < 40 + wide / 3 && y >= 40 && y < 40 + wide * 3 / 16 => {
                moving_world(x as f32 + at as f32 * 2.5, y as f32 + at as f32, at)
            }

            Scene::Still | Scene::Video | Scene::Movement => written(x, y, i32::MAX),
        }
    })
}

pub fn pixels(size: Size, scene: Scene, at: u32) -> Vec<u8> {
    let picture = desktop(size, scene, at);
    let across = coded_side(size.width) as usize;
    let [width, height] = [size.width, size.height].map(|side| side.max(1) as usize);

    (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            let luma = (f32::from(picture.luma[y * across + x]) - 16.0) * 255.0 / 219.0;
            let pair = y / 2 * across + x / 2 * 2;
            let [u, v] =
                [0, 1].map(|at| (f32::from(picture.chroma[pair + at]) - 128.0) * 255.0 / 224.0);
            let part = |value: f32| value.round().clamp(0.0, 255.0) as u8;

            [
                part(luma + 1.8556 * u),
                part(luma - 0.1873 * u - 0.4681 * v),
                part(luma + 1.5748 * v),
                u8::MAX,
            ]
        })
        .collect()
}

fn written(x: i32, y: i32, typed: i32) -> Colour {
    const CELL_WIDE: i32 = 9;
    const CELL_TALL: i32 = 20;
    const IN_A_LINE: i32 = 64;
    const PAPER: Colour = [240, 128, 128];
    const INK: Colour = [32, 128, 128];
    const LINK: Colour = [90, 190, 100];

    let [column, line] = [x.div_euclid(CELL_WIDE), y.div_euclid(CELL_TALL)];
    let [within, down] = [x.rem_euclid(CELL_WIDE), y.rem_euclid(CELL_TALL)];

    if line * IN_A_LINE + column > typed.saturating_add(column.max(0) / IN_A_LINE * IN_A_LINE)
        || !(1..8).contains(&within)
        || !(4..16).contains(&down)
    {
        return PAPER;
    }

    let letter = scattered(column, line);

    if letter % 6 == 0 || column < 1 || column > 20 + (scattered(line, 7) % 60) as i32 {
        return PAPER;
    }

    let stroke = scattered((letter % 61) as i32, (within - 1) / 2 + (down - 4) / 2 * 4);

    if stroke % 5 < 2 {
        if line % 9 == 4 { LINK } else { INK }
    } else {
        PAPER
    }
}

fn moving_world(x: f32, y: f32, at: i32) -> Colour {
    let waves = (x * 0.021).sin() + (y * 0.033).sin() + ((x + y) * 0.011).sin();
    let fine = (x * 0.31).sin() * (y * 0.27).sin();
    let grain = (scattered(x as i32 + at * 977, y as i32) % 9) as f32 - 4.0;

    let luma = (128.0 + waves * 30.0 + fine * 18.0 + grain).clamp(16.0, 235.0);

    [
        luma as u8,
        (128.0 + (x * 0.007).sin() * 40.0) as u8,
        (128.0 + (y * 0.009).cos() * 40.0) as u8,
    ]
}

fn scattered(one: i32, other: i32) -> u32 {
    let mixed = (u64::from(one as u32) << 32 | u64::from(other as u32))
        .wrapping_add(0x1234_5678)
        .wrapping_mul(0x9e37_79b9_7f4a_7c15);

    ((mixed ^ mixed >> 29).wrapping_mul(0xbf58_476d_1ce4_e5b9) >> 32) as u32
}

fn painted(width: usize, height: usize, colour: impl Fn(usize, usize) -> Colour) -> Picture {
    let mut picture = Picture {
        luma: vec![0; width * height],
        chroma: vec![0; width * height / 2],
    };

    for (y, row) in picture.luma.chunks_exact_mut(width).enumerate() {
        for (x, pixel) in row.iter_mut().enumerate() {
            *pixel = colour(x, y)[0];
        }
    }

    for (y, row) in picture.chroma.chunks_exact_mut(width).enumerate() {
        for (x, pair) in row.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let [_, u, v] = colour(2 * x, 2 * y);

            *pair = [u, v];
        }
    }

    picture
}
