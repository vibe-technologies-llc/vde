use std::rc::Rc;

use vde_toolkit::{
    Drawn, Element,
    soft_graph::{Curve, Kept, SoftGraph, draw},
    widgets::{Ink, Rect},
};

use super::parts::View;
use crate::{fetches::Pace, words};

pub fn of(
    paces: &[Pace],
    (tall, rows, grown): (f32, u8, f32),
    (ago, kept): (&'static str, Kept),
) -> View {
    const SEEN: f32 = 0.35;
    const BELOW: f32 = 18.0;

    let last = paces.len().saturating_sub(1).max(1) as f32;
    let curve_of = |of: fn(&Pace) -> u64| {
        Curve::through(
            paces
                .iter()
                .enumerate()
                .map(|(at, pace)| (at as f32 / last, of(pace) as f32)),
        )
    };

    let curve = curve_of(|pace| pace.down);
    let under = curve_of(|pace| pace.up);

    let graph = SoftGraph {
        most: scale_for(curve.highest().max(under.highest())),
        under: (under.highest() > 0.0).then_some(under),
        curve,
        ..SoftGraph::default()
    };

    let drawn = Element::Drawn(Drawn {
        wide: None,
        tall,
        draw: Rc::new(move |rect, on| {
            let (line, thin) = (on.wear.line, on.thin());

            for at in 1..rows {
                let y = rect.y + rect.height * f32::from(at) / f32::from(rows);

                on.faded(
                    Rect::new(rect.x, y.round(), rect.width, thin),
                    line,
                    SEEN,
                    0.0,
                );
            }

            draw(&graph, rect, &kept, on);
        }),
    });
    let times = Element::Drawn(Drawn {
        wide: None,
        tall: BELOW * grown,
        draw: Rc::new(move |rect, on| {
            let ink = Ink::of(on.wear.faint, on.wear.ground).small();

            on.left(rect, ago, ink);
            on.right(rect, words::now(), ink);
        }),
    });

    Element::stacked(vec![drawn, Element::gap(5.0), times])
}

pub fn scale_for(highest: f32) -> f32 {
    const STEPS: [f32; 8] = [1.0, 1.5, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0];
    const ROOM_ABOVE: f32 = 1.25;

    let wanted = (highest * ROOM_ABOVE).max(1.0);
    let ten = 10_f32.powf(wanted.log10().floor());

    STEPS
        .into_iter()
        .map(|step| step * ten)
        .find(|step| *step >= wanted)
        .unwrap_or(ten * 10.0)
}

#[cfg(test)]
mod tests {
    use super::scale_for;

    #[test]
    fn a_scale_has_some_room_above_and_stays_while_the_speed_hardly_changes() {
        assert_eq!(scale_for(0.0), 1.0);
        assert_eq!(scale_for(262e6), 400e6);
        assert_eq!(scale_for(310e6), 400e6);
        assert_eq!(scale_for(330e6), 500e6);
        assert_eq!(scale_for(990.0), 1500.0);
    }
}
