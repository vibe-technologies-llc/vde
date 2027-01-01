use vde_widgets::{Icon, Ink, Measure, Rect, Size, mixed};

use super::{ASIDE, Pen, RADIUS, line_height};
use crate::{element::Sight, heard::Label};

const AROUND: f32 = 8.0;
const BELOW_THE_PICTURE: f32 = 9.0;
const SIGN: f32 = 20.0;

impl<M: Clone> Pen<'_, '_, M> {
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
        const CHECK: f32 = 22.0;
        const WITHIN_THE_CHECK: f32 = 13.0;

        let wear = *self.on.wear;
        let radius = self.on.of(RADIUS + 3.0);
        let around = self.on.of(AROUND);
        let edge = if sight.is_chosen {
            wear.accent
        } else {
            wear.line
        };
        let rest = if sight.is_chosen {
            mixed(self.behind, wear.accent, 0.2)
        } else {
            mixed(self.behind, wear.raised, 0.8)
        };
        let thick = if sight.is_chosen {
            self.on.of(2.0)
        } else {
            self.on.thin()
        };
        let picture = Rect::new(
            rect.x + around,
            rect.y + around,
            (rect.width - 2.0 * around).max(1.0),
            self.on.of(sight.tall),
        );

        self.on.fill(rect, rest, radius);

        let behind = self.light(who, rect, (rest, rest), radius, sight.means.is_some());

        self.on.border(rect, edge, radius, thick);
        self.on.fill(picture, wear.floor, self.on.of(RADIUS));

        if let Some(seen) = &sight.picture {
            self.on.picture(picture.inset(self.on.of(2.0)), seen);
        } else {
            self.on
                .icon_within(picture, 2.0 * SIGN, sight.icon, wear.faint, wear.floor);
        }

        if sight.is_chosen {
            let side = self.on.of(CHECK);
            let check = Rect::new(
                picture.right() - side - around,
                picture.y + around,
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

        let below = Rect::new(
            picture.x + self.on.of(3.0),
            picture.bottom() + self.on.of(BELOW_THE_PICTURE),
            picture.width - self.on.of(6.0),
            tall_of_what_is_said(sight, self.on.measure),
        );
        let side = self.on.of(SIGN);

        let sign = Rect {
            width: side,
            ..below
        };

        match &sight.sign {
            Some(sign_of_it) => self.on.picture_amid(sign, side, sign_of_it),
            None => self.on.icon_within(
                sign,
                SIGN,
                sight.icon,
                mixed(wear.text, wear.faint, 0.3),
                behind,
            ),
        }

        let left = sign.right() + self.on.of(ASIDE);
        let first = line_height(Size::Plain, self.on.measure);
        let row = Rect {
            x: left,
            width: (below.right() - left).max(0.0),
            ..below
        };

        if sight.about.is_empty() {
            self.on.left(row, &sight.name, Ink::of(wear.text, behind));
            return;
        }

        self.on.left(
            Rect {
                height: first,
                ..row
            },
            &sight.name,
            Ink::of(wear.text, behind),
        );
        self.on.left(
            Rect {
                y: row.y + first,
                height: row.height - first,
                ..row
            },
            &sight.about,
            Ink::of(wear.faint, behind).small(),
        );
    }
}

pub fn tall_of_a_sight<M>(sight: &Sight<M>, measure: &Measure) -> f32 {
    measure.of(sight.tall + 2.0 * AROUND + BELOW_THE_PICTURE) + tall_of_what_is_said(sight, measure)
}

fn tall_of_what_is_said<M>(sight: &Sight<M>, measure: &Measure) -> f32 {
    let about = if sight.about.is_empty() {
        0.0
    } else {
        line_height(Size::Small, measure)
    };

    (line_height(Size::Plain, measure) + about).max(measure.of(SIGN))
}
