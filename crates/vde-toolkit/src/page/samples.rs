use vde_widgets::{Ink, Measure, Rect};

use super::{Deed, Pen, RADIUS};
use crate::{element::Sample, heard::Label};

const AROUND: f32 = 5.0;
const LESS_BELOW: f32 = 3.0;

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_a_sample(&mut self, sample: &Sample<M>, rect: Rect, who: u64) {
        const ROUND_OF_THE_PICTURE: f32 = 6.0;
        const SIGN: f32 = 14.0;
        const AFTER_THE_SIGN: f32 = 6.0;
        const THICK: f32 = 2.0;

        let deed = self.deed_of(sample.means.as_ref(), None);

        if self.is_seen(rect) {
            let wear = *self.on.wear;
            let ground = self.behind;
            let radius = self.on.of(RADIUS + 3.0);
            let around = self.on.of(AROUND);
            let can_be_pressed = !matches!(deed, Deed::Nothing);

            let behind = self.light(who, rect, (ground, ground), radius, can_be_pressed);
            let picture = Rect::new(
                rect.x + around,
                rect.y + around,
                rect.width - 2.0 * around,
                self.on.of(sample.tall),
            );
            let corner = self.on.of(ROUND_OF_THE_PICTURE);
            let outer = self.on.clip_within(picture);

            (sample.draw)(picture, self.on);
            self.on
                .border(picture.inset(-corner), behind, 2.0 * corner, corner);
            self.on.clip_to(outer);

            if sample.is_chosen {
                let thick = self.on.of(THICK);

                self.on.border(rect, wear.accent, radius, thick);
            } else {
                let thin = self.on.thin();

                self.on.border(rect, wear.raised, radius, thin);
            }

            let ink = if sample.is_chosen {
                wear.accent_ink
            } else {
                wear.text
            };
            let below = Rect::new(
                picture.x,
                picture.bottom(),
                picture.width,
                self.on.of(sample.caption),
            );

            match sample.sign {
                Some(sign) => {
                    let side = self.on.of(SIGN);
                    let after = self.on.of(AFTER_THE_SIGN);

                    let written = self.on.measure.width_of(&sample.name).min(below.width);
                    let left = below.x + (below.width - side - after - written).max(0.0) / 2.0;
                    let at = Rect {
                        x: left,
                        width: side,
                        ..below
                    };
                    let words = Rect {
                        x: at.right() + after,
                        width: below.right() - at.right() - after,
                        ..below
                    };

                    self.on.icon_within(at, SIGN, sign, ink, behind);
                    self.on.left(words, &sample.name, Ink::of(ink, behind));
                    self.tells_if_cut(
                        vde_widgets::named((who, "sample")),
                        words,
                        vde_widgets::Size::Plain,
                        false,
                        &sample.name,
                    );
                }

                None => {
                    self.on.middle(below, &sample.name, Ink::of(ink, behind));
                    self.tells_if_cut(
                        vde_widgets::named((who, "sample")),
                        below,
                        vde_widgets::Size::Plain,
                        false,
                        &sample.name,
                    );
                }
            }

            self.ring(who, rect);
        }

        self.call(who, || {
            Label::named(sample.name.as_str()).chosen(sample.is_chosen)
        });
        self.target(who, rect, deed, None);
    }
}

pub fn tall_of_a_sample<M>(sample: &Sample<M>, measure: &Measure) -> f32 {
    measure.of(2.0 * AROUND + sample.tall + sample.caption + sample.below - LESS_BELOW)
}
