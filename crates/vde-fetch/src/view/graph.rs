use std::rc::Rc;

use vde_core::Rgb;
use vde_toolkit::{
    Drawn, Element,
    widgets::{Rect, Sketch, mixed},
};

use super::parts::View;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Column {
    top: f32,
    bottom: f32,
}

pub fn of(speeds: Vec<u64>, tall: f32) -> View {
    const BELOW: f32 = 0.13;

    Element::Drawn(Drawn {
        wide: None,
        tall,
        draw: Rc::new(move |rect, on| {
            let below = mixed(on.wear.ground, on.wear.accent, BELOW);

            draw(&speeds, rect, below, on);
        }),
    })
}

fn draw(speeds: &[u64], rect: Rect, below: Rgb, on: &mut Sketch<'_>) {
    const THICK: f32 = 1.5;
    const ROOM_ABOVE: f32 = 1.12;

    let most = speeds.iter().copied().max().unwrap_or_default() as f32 * ROOM_ABOVE;

    if speeds.len() < 2 || most <= 0.0 {
        return;
    }

    let thick = on.of(THICK).max(1.0);
    let columns = rect.width.floor() as usize;

    let height_at = |at: usize| {
        let share = value_at(speeds, at as f32 / columns.max(1) as f32) / most;

        rect.bottom() - thick / 2.0 - (rect.height - thick) * share
    };
    let column_at = |at: usize| {
        let (before, after) = (height_at(at), height_at(at + 1));

        Column {
            top: in_quarters(before.min(after) - thick / 2.0),
            bottom: in_quarters(before.max(after) + thick / 2.0),
        }
    };
    let mut from = 0;

    while from < columns {
        let column = column_at(from);
        let until = (from + 1..columns)
            .find(|at| column_at(*at) != column)
            .unwrap_or(columns);
        let stripe = Rect {
            x: rect.x.round() + from as f32,
            width: (until - from) as f32,
            ..rect
        };

        on.fill(
            Rect {
                y: column.bottom.floor(),
                height: (rect.bottom() - column.bottom.floor()).max(0.0),
                ..stripe
            },
            below,
            0.0,
        );
        draw_a_stripe(column, stripe, on);
        from = until;
    }
}

fn draw_a_stripe(Column { top, bottom }: Column, stripe: Rect, on: &mut Sketch<'_>) {
    let accent = on.wear.accent;
    let (first, last) = (top.ceil(), bottom.floor());

    let pieces = [
        (top.floor(), 1.0, first - top),
        (first, last - first, 1.0),
        (last, 1.0, bottom - last),
    ];

    for (y, height, covered) in pieces {
        if height > 0.0 && covered > 0.0 {
            on.faded(
                Rect {
                    y,
                    height,
                    ..stripe
                },
                accent,
                covered,
                0.0,
            );
        }
    }
}

fn in_quarters(at: f32) -> f32 {
    const PARTS: f32 = 4.0;

    (at * PARTS).round() / PARTS
}

fn value_at(speeds: &[u64], share: f32) -> f32 {
    let at = share.clamp(0.0, 1.0) * (speeds.len() - 1) as f32;
    let before = (at as usize).min(speeds.len() - 2);

    let (one, other) = (speeds[before] as f32, speeds[before + 1] as f32);
    let rest = at - before as f32;

    one + (other - one) * rest * rest * (3.0 - 2.0 * rest)
}

#[cfg(test)]
mod tests {
    use super::value_at;

    #[test]
    fn a_curve_passes_through_every_speed_and_never_over_or_under_two_neighbours() {
        let speeds = [0, 100, 40];

        assert_eq!(value_at(&speeds, 0.0), 0.0);
        assert_eq!(value_at(&speeds, 0.5), 100.0);
        assert_eq!(value_at(&speeds, 1.0), 40.0);

        for step in 0..=100 {
            let value = value_at(&speeds, 0.5 + step as f32 / 200.0);

            assert!((40.0..=100.0).contains(&value));
        }
    }
}
