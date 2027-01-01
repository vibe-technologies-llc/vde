use vde_widgets::{Rect, mixed, named};

use super::{Deed, Pen, tall};
use crate::element::Parted;

const BESIDE: f32 = 228.0;
const OF_ALL: f32 = 0.435;
const FOOT: f32 = 42.0;
const RISING: f32 = 176.0;
const AROUND_THE_RISING: f32 = 5.0;
const BESIDE_THE_RISING: f32 = 8.0;
const RADIUS_OF_THE_CARD: f32 = 12.0;
const RADIUS_OF_THE_RISING: f32 = 9.0;

impl<M: Clone> Pen<'_, '_, M> {
    pub(super) fn draw_the_parted(&mut self, parted: &Parted<M>, rect: Rect, who: u64) {
        let thin = self.on.thin();
        let high = tall(&parted.head, rect.width, self.on.measure).round();

        let head = Rect {
            height: high,
            ..rect
        };
        let below = Rect {
            y: head.bottom() + thin,
            height: (rect.height - high - thin).max(1.0),
            ..rect
        };
        let wide = (rect.width * OF_ALL).max(self.on.of(BESIDE)).round();
        let wide = wide.min(rect.width / 2.0);

        let body = Rect {
            width: below.width - wide,
            ..below
        };
        let beside = Rect {
            x: body.right(),
            width: wide,
            ..below
        };
        let foot = Rect {
            y: beside.bottom() - self.on.of(FOOT).round(),
            height: self.on.of(FOOT).round(),
            ..beside
        };
        let line = self.on.wear.line;

        self.on.fill(
            Rect {
                y: head.bottom(),
                height: thin,
                ..rect
            },
            line,
            0.0,
        );
        self.draw(&parted.head, head, named((who, "head")));
        self.draw(&parted.body, body, named((who, "body")));
        self.draw_what_is_beside(parted, beside, foot, who);

        if let Some(rising) = &parted.rising {
            self.draw_what_rises(rising, foot, who);
        }
    }

    fn draw_what_is_beside(&mut self, parted: &Parted<M>, beside: Rect, foot: Rect, who: u64) {
        const LIGHTER: f32 = 0.035;

        let wear = *self.on.wear;
        let ground = mixed(wear.ground, wear.text, LIGHTER);
        let thin = self.on.thin();
        let radius = self.on.of(RADIUS_OF_THE_CARD);
        let within = Rect {
            width: (beside.width - thin).max(1.0),
            height: (beside.height - thin).max(1.0),
            ..beside
        };

        let squared = [
            Rect {
                width: (within.width - radius).max(0.0),
                ..within
            },
            Rect {
                height: (within.height - radius).max(0.0),
                ..within
            },
        ];
        let inner = Rect {
            height: foot.y - beside.y,
            ..beside
        };
        let behind = std::mem::replace(&mut self.behind, ground);

        self.on.fill(within, ground, radius);

        for rect in squared {
            self.on.fill(rect, ground, 0.0);
        }

        for rect in [
            Rect {
                width: thin,
                ..within
            },
            Rect {
                height: thin,
                y: foot.y,
                ..within
            },
        ] {
            self.on.fill(rect, wear.line, 0.0);
        }

        self.draw(&parted.beside, inner, named((who, "beside")));
        self.draw(&parted.foot, foot, named((who, "foot")));
        self.behind = behind;
    }

    fn draw_what_rises(&mut self, rising: &crate::Element<M>, foot: Rect, who: u64) {
        let around = self.on.of(AROUND_THE_RISING);
        let within = self.on.of(RISING);
        let high = tall(rising, within, self.on.measure);

        let card = Rect::new(
            foot.x + self.on.of(BESIDE_THE_RISING),
            (foot.y - self.on.of(4.0) - high - 2.0 * around).round(),
            within + 2.0 * around,
            high + 2.0 * around,
        );
        let raised = self.on.wear.raised;
        let radius = self.on.of(RADIUS_OF_THE_RISING);
        let behind = std::mem::replace(&mut self.behind, raised);

        self.on.card(card, raised, radius);
        self.target(named((who, "rising ground")), card, Deed::Nothing, None);
        self.draw(rising, card.inset(around), named((who, "rising")));
        self.behind = behind;
    }
}
