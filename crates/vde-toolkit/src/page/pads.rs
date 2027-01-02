use vde_widgets::{Glider, Rect};

use super::{Deed, PadAt, Pen};
use crate::{element::Pad, heard::Label};

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_a_pad(&mut self, pad: &Pad<M>, rect: Rect, who: u64) {
        let island = self.on.island_within(rect);

        (pad.draw)(rect, self.on);
        self.on.island_to(island);

        if self.look.is_led_by_keys && self.look.focused == Some(who) {
            let radius = self.on.of(pad.radius);

            self.on.ring(Glider::Ring, rect, radius);
        }

        self.call(who, || {
            Label::named(pad.name.as_str()).about(pad.told.as_str())
        });
        self.target(
            who,
            rect,
            Deed::Stroke {
                area: rect,
                said: pad.said.clone(),
                pad: Some(PadAt {
                    at: pad.at,
                    is_a_line: pad.is_a_line,
                    told: pad.told.clone(),
                }),
            },
            None,
        );
    }
}
