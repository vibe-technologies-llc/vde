use vde_widgets::{Icon, Ink, Measure, Rect, Size, mixed};

use super::{Pen, in_two_lines, line_height};
use crate::{element::Sight, heard::Label};

const AROUND: f32 = 6.0;
const BELOW_ALL: f32 = 7.0;
const BELOW_THE_PICTURE: f32 = 7.0;
const BESIDE_THE_WORDS: f32 = 2.0;
const AFTER_THE_SIGN: f32 = 8.0;
const SIGN: f32 = 20.0;
const TALL_TO_WIDE: f32 = 0.625;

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
        const ROUND_THE_PICTURE: f32 = 6.0;
        const CHECK: f32 = 20.0;
        const WITHIN_THE_CHECK: f32 = 12.0;
        const FROM_THE_CORNER: f32 = 5.0;
        const CHOSEN: f32 = 0.2;
        const POINTED: f32 = 0.07;
        const QUIETER: f32 = 0.15;

        let wear = *self.on.wear;
        let radius = self.on.of(ROUND);
        let around = self.on.of(AROUND);
        let rest = if sight.is_chosen {
            mixed(self.behind, wear.accent, CHOSEN)
        } else {
            self.behind
        };

        let over = mixed(rest, wear.text, POINTED);

        if sight.is_chosen {
            self.on.fill(rect, rest, radius);
        }

        let behind = self.light(who, rect, (rest, over), radius, sight.means.is_some());

        let picture = Rect::new(
            rect.x + around,
            rect.y + around,
            (rect.width - 2.0 * around).max(1.0),
            tall_of_the_picture(rect.width, self.on.measure),
        );

        self.on
            .fill(picture, wear.raised, self.on.of(ROUND_THE_PICTURE));

        if let Some(seen) = &sight.picture {
            self.on.picture(picture, seen);
        } else {
            self.on
                .icon_within(picture, 22.0, sight.icon, wear.faint, wear.raised);
        }

        if sight.is_chosen {
            let side = self.on.of(CHECK);
            let corner = self.on.of(FROM_THE_CORNER);

            let check = Rect::new(
                picture.right() - side - corner,
                picture.y + corner,
                side,
                side,
            );

            self.on.fill(check, wear.accent, side / 2.0);
            self.on.icon_within(
                check,
                WITHIN_THE_CHECK,
                Icon::Check,
                wear.on_accent,
                wear.accent,
            );
        }

        let beside = self.on.of(BESIDE_THE_WORDS);
        let below = Rect::new(
            picture.x + beside,
            picture.bottom() + self.on.of(BELOW_THE_PICTURE),
            picture.width - 2.0 * beside,
            tall_of_what_is_said(self.on.measure),
        );
        let side = self.on.of(SIGN);

        let sign = Rect {
            width: side,
            ..below
        };
        let (ink, quiet) = if sight.is_chosen {
            (wear.accent_ink, mixed(wear.accent_ink, behind, QUIETER))
        } else {
            (wear.text, wear.faint)
        };

        match &sight.sign {
            Some(sign_of_it) => self.on.picture_amid(sign, side, sign_of_it),

            None => {
                let ink = if sight.is_chosen { ink } else { quiet };

                self.on.icon_within(sign, 18.0, sight.icon, ink, behind);
            }
        }

        let left = sign.right() + self.on.of(AFTER_THE_SIGN);
        let first = line_height(Size::Plain, self.on.measure);
        let row = Rect {
            x: left,
            width: (below.right() - left).max(0.0),
            ..below
        };
        let (name, more) = if sight.about.is_empty() {
            in_two_lines(&sight.name, row.width, self.on.measure)
        } else {
            (sight.name.as_str(), "")
        };

        if sight.about.is_empty() && more.is_empty() {
            self.on.left(row, name, Ink::of(ink, behind));
            return;
        }

        let second = Rect {
            y: row.y + first,
            height: row.height - first,
            ..row
        };
        let of_the_first = if more.is_empty() {
            Ink::of(ink, behind)
        } else {
            Ink::of(ink, behind).small()
        };

        self.on.left(
            Rect {
                height: first,
                ..row
            },
            name,
            of_the_first,
        );

        if more.is_empty() {
            self.on
                .left(second, &sight.about, Ink::of(quiet, behind).small());
        } else {
            self.on.left(second, more, of_the_first);
        }
    }
}

pub fn tall_of_a_sight(width: f32, measure: &Measure) -> f32 {
    tall_of_the_picture(width, measure)
        + measure.of(AROUND + BELOW_THE_PICTURE + BELOW_ALL)
        + tall_of_what_is_said(measure)
}

fn tall_of_the_picture(width: f32, measure: &Measure) -> f32 {
    ((width - 2.0 * measure.of(AROUND)).max(1.0) * TALL_TO_WIDE).round()
}

fn tall_of_what_is_said(measure: &Measure) -> f32 {
    let both = line_height(Size::Plain, measure) + line_height(Size::Small, measure);

    both.max(measure.of(SIGN))
}
