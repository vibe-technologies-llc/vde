use std::f64::consts::{PI, TAU};

use vde_core::{Point, Rect, Scale, Size};

use crate::arrow;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pixels {
    pub size: Size,
    pub tip: Point,
    pub bytes: Vec<u8>,
}

impl Pixels {
    pub fn of_our_arrow(scale: Scale) -> Self {
        let size = scale
            .area(Rect {
                size: arrow::SIZE,
                ..Rect::default()
            })
            .size;
        let mut bytes = vec![0; size.width as usize * size.height as usize * 4];

        arrow::drawn(&mut bytes, scale);
        Self {
            size,
            tip: Point {
                x: scale.to_physical(arrow::TIP.x),
                y: scale.to_physical(arrow::TIP.y),
            },
            bytes,
        }
    }

    fn at(&self, x: i32, y: i32) -> [u8; 4] {
        let is_within = (0..self.size.width).contains(&x) && (0..self.size.height).contains(&y);

        if !is_within {
            return [0; 4];
        }

        let at = (y * self.size.width + x) as usize * 4;

        self.bytes
            .get(at..at + 4)
            .and_then(|pixel| pixel.try_into().ok())
            .unwrap_or_default()
    }
}

pub fn ringed(pointer: &Pixels, share: f32, scale: f64) -> Pixels {
    const RADIUS: f64 = 15.0;
    const THICK: f64 = 3.5;
    const EDGE: f64 = 1.25;

    let (radius, thick, edge) = (RADIUS * scale, THICK * scale, EDGE * scale);

    let reach = (radius + thick / 2.0 + edge).ceil() as i32 + 1;
    let tip = Point {
        x: pointer.tip.x.max(reach),
        y: pointer.tip.y.max(reach),
    };

    let size = Size {
        width: tip.x + (pointer.size.width - pointer.tip.x).max(reach),
        height: tip.y + (pointer.size.height - pointer.tip.y).max(reach),
    };
    let mut bytes = Vec::with_capacity(size.width as usize * size.height as usize * 4);

    for y in 0..size.height {
        for x in 0..size.width {
            let (across, down) = (f64::from(x - tip.x) + 0.5, f64::from(y - tip.y) + 0.5);

            let off = (across.hypot(down) - radius).abs();
            let covered = |half: f64| (half + 0.5 - off).clamp(0.0, 1.0);
            let turned = (across.atan2(-down) + TAU) % TAU;
            let is_filled = turned <= f64::from(share) * 2.0 * PI;

            let (rim, line) = (covered(thick / 2.0 + edge), covered(thick / 2.0));

            let below = ring_at(rim, line, is_filled);
            let above = pointer.at(x - tip.x + pointer.tip.x, y - tip.y + pointer.tip.y);

            bytes.extend(over(above, below));
        }
    }

    Pixels { size, tip, bytes }
}

fn ring_at(rim: f64, line: f64, is_filled: bool) -> [u8; 4] {
    const DARK: f64 = 26.0;
    const LIGHT: f64 = 250.0;
    const SEEN_WHILE_EMPTY: f64 = 0.45;
    const SEEN_BELOW: f64 = 0.6;

    let (colour, opacity) = if is_filled {
        (DARK + (LIGHT - DARK) * line, rim)
    } else {
        (
            DARK,
            rim * (SEEN_WHILE_EMPTY + line * (SEEN_BELOW - SEEN_WHILE_EMPTY)),
        )
    };

    let grey = (colour * opacity).round() as u8;

    [grey, grey, grey, (opacity * 255.0).round() as u8]
}

fn over(above: [u8; 4], below: [u8; 4]) -> [u8; 4] {
    let left = 255 - u32::from(above[3]);
    let mixed = |at: usize| {
        let below = (u32::from(below[at]) * left + 127) / 255;

        (u32::from(above[at]) + below).min(255) as u8
    };

    [mixed(0), mixed(1), mixed(2), mixed(3)]
}

#[cfg(test)]
mod tests {
    use vde_core::Scale;

    use super::{Pixels, ringed};

    #[test]
    fn the_ring_fills_around_the_tip_from_the_top_and_leaves_the_pointer_as_it_is() {
        let scale = Scale::nearest(1.0).unwrap();
        let pointer = Pixels::of_our_arrow(scale);
        let half = ringed(&pointer, 0.5, 1.0);
        let (x, y) = (half.tip.x, half.tip.y);

        assert!(half.at(x + 15, y)[0] > 200);
        assert!(half.at(x - 15, y)[0] < 60);
        assert!(half.at(x - 15, y)[3] > 60);
        assert_eq!(half.at(x - 8, y - 8), [0; 4]);
        assert_eq!(
            half.at(x + 2, y + 8),
            pointer.at(pointer.tip.x + 2, pointer.tip.y + 8)
        );
    }

    #[test]
    fn the_ring_has_room_at_every_size() {
        for factor in [1.0, 1.25, 2.0, 3.0] {
            let scale = Scale::nearest(factor).unwrap();
            let ringed = ringed(&Pixels::of_our_arrow(scale), 1.0, factor);

            assert_eq!(
                ringed.bytes.len(),
                (ringed.size.width * ringed.size.height * 4) as usize
            );
            assert_eq!(ringed.at(0, ringed.tip.y), [0; 4]);
            assert_eq!(ringed.at(ringed.tip.x, 0), [0; 4]);
        }
    }
}
