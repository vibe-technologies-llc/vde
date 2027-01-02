use std::rc::Rc;

use vde_toolkit::{
    Pen,
    soft_graph::{self, Curve, SoftGraph},
    widgets::Rect,
};

use crate::model::Month;

pub fn curve_of(month: &Month, kept: soft_graph::Kept) -> Pen {
    const ROOM_ABOVE: f32 = 1.3;
    const INSIDE_THE_GRAPH: f32 = 3.0;
    const DOT: f32 = 8.0;
    const RING: f32 = 2.0;

    let reads = month.softened();
    let last = (reads.len() - 1).max(1) as f32;
    let most = reads.iter().copied().fold(1.0, f32::max) * ROOM_ABOVE;

    let graph = SoftGraph {
        curve: Curve::through(
            reads
                .iter()
                .enumerate()
                .map(|(at, reads)| (at as f32 / last, *reads)),
        ),
        most,
        ..SoftGraph::default()
    };
    let refused: Vec<(f32, f32)> = month
        .refusals
        .iter()
        .zip(&reads)
        .enumerate()
        .filter(|(_, (refusals, _))| **refusals > 0)
        .map(|(at, (_, reads))| (at as f32 / last, reads / most))
        .collect();

    Rc::new(move |rect, on| {
        soft_graph::draw(&graph, rect, &kept, on);

        let inside = on.of(INSIDE_THE_GRAPH);
        let (dot, ring) = (on.of(DOT), on.of(RING));
        let (behind, warning) = (on.wear.bar, on.wear.warning);

        for (across, share) in &refused {
            let across = inside + (rect.width - 2.0 * inside) * across;
            let down = rect.height - inside - (rect.height - 2.0 * inside) * share;
            let x = (rect.x + across - dot / 2.0)
                .min(rect.right() - dot)
                .max(rect.x);
            let y = (rect.y + down - dot / 2.0)
                .min(rect.bottom() - dot)
                .max(rect.y);

            let at = Rect::new(x, y, dot, dot);

            on.fill(at, behind, dot / 2.0);
            on.border(at, warning, dot / 2.0, ring);
        }
    })
}
