use vde_widgets::{Ink, Measure, Rect, Size, mixed};

use super::{Pen, line_height};
use crate::{element::Sight, heard::Label};

const AROUND: f32 = 6.0;
const BELOW_THE_PICTURE: f32 = 9.0;
const AFTER_THE_SIGN: f32 = 8.0;
const SIGN: f32 = 18.0;
const TALL_TO_WIDE: f32 = 0.5625;

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_a_sight(&mut self, sight: &Sight<M>, rect: Rect, who: u64) {
        let deed = self.deed_of(sight.means.as_ref(), None);

        if self.is_seen(rect) {
            self.draw_what_is_seen(sight, rect, who);
            self.ring(who, rect);
        }

        self.call(who, || {
            Label::named(sight.name.as_str())
                .about(sight.about.as_str())
                .chosen(sight.is_chosen)
        });
        self.target(who, rect, deed, None);
    }

    fn draw_what_is_seen(&mut self, sight: &Sight<M>, rect: Rect, who: u64) {
        const ROUND: f32 = 9.0;
        const ROUND_THE_PICTURE: f32 = 7.0;
        const BESIDE_THE_PICTURE: f32 = 4.0;
        const EDGE: f32 = 2.0;
        const POINTED: f32 = 0.07;
        const BEFORE_THE_ABOUT: f32 = 10.0;

        let wear = *self.on.wear;
        let radius = self.on.of(ROUND);
        let around = self.on.of(AROUND);
        let over = mixed(self.behind, wear.text, POINTED);

        let behind = self.light(
            who,
            rect,
            (self.behind, over),
            radius,
            sight.means.is_some(),
        );

        let picture = Rect::new(
            rect.x + around,
            rect.y + around,
            (rect.width - 2.0 * around).max(1.0),
            tall_of_the_picture(rect.width, self.on.measure),
        );
        let round = self.on.of(ROUND_THE_PICTURE);

        self.on.fill(picture, wear.raised, round);

        let beside = self.on.of(BESIDE_THE_PICTURE);
        let outside = picture.inset(-beside);

        if let Some(seen) = &sight.picture {
            self.on.picture(picture, seen);
            self.on.border(outside, behind, round + beside, beside);
        } else {
            self.on
                .icon_within(picture, 22.0, sight.icon, wear.faint, wear.raised);
        }

        if sight.is_chosen {
            let edge = self.on.of(EDGE).max(1.0);

            self.on
                .border(outside, wear.accent_ink, round + beside, edge);
        }

        let ink = if sight.is_chosen {
            wear.accent_ink
        } else {
            wear.text
        };

        let below = Rect {
            y: picture.bottom() + self.on.of(BELOW_THE_PICTURE),
            height: tall_of_what_is_said(self.on.measure),
            ..picture
        };
        let mut left = below.x;

        if let Some(sign) = &sight.sign {
            let side = self.on.of(SIGN);

            self.on.picture_amid(
                Rect {
                    width: side,
                    ..below
                },
                side,
                sign,
            );
            left += side + self.on.of(AFTER_THE_SIGN);
        }

        let about = self.on.measure.width_in(Size::Small, &sight.about).ceil();
        let after = if sight.about.is_empty() {
            0.0
        } else {
            about + self.on.of(BEFORE_THE_ABOUT)
        };

        self.on.left(
            Rect {
                x: left,
                width: (below.right() - left - after).max(0.0),
                ..below
            },
            &sight.name,
            Ink::of(ink, behind),
        );
        self.on
            .right(below, &sight.about, Ink::of(wear.faint, behind).small());
    }
}

pub fn tall_of_a_sight(width: f32, measure: &Measure) -> f32 {
    tall_of_the_picture(width, measure)
        + measure.of(2.0 * AROUND + BELOW_THE_PICTURE)
        + tall_of_what_is_said(measure)
}

fn tall_of_the_picture(width: f32, measure: &Measure) -> f32 {
    ((width - 2.0 * measure.of(AROUND)).max(1.0) * TALL_TO_WIDE).round()
}

fn tall_of_what_is_said(measure: &Measure) -> f32 {
    line_height(Size::Plain, measure).max(measure.of(SIGN))
}
