use vde_widgets::{Rect, mixed, named};

use super::{Pen, tall};
use crate::element::{Element, Parted};

const BESIDE: f32 = 228.0;
const OF_ALL: f32 = 0.435;
const FOOT: f32 = 42.0;
const RADIUS_OF_THE_CARD: f32 = 12.0;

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

        let Some(beside_it) = &parted.beside else {
            self.draw_above_the_foot(parted, below, who);
            return;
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

        self.draw(&parted.body, body, named((who, "body")));
        self.draw_what_is_beside((beside_it, &parted.foot), (beside, foot), who);
    }

    fn draw_above_the_foot(&mut self, parted: &Parted<M>, below: Rect, who: u64) {
        let (thin, high) = (self.on.thin(), self.on.of(FOOT).round());
        let foot = Rect {
            y: below.bottom() - high,
            height: high,
            ..below
        };
        let body = Rect {
            height: (below.height - high).max(1.0),
            ..below
        };
        let line = self.on.wear.line;

        self.draw(&parted.body, body, named((who, "body")));
        self.on.fill(
            Rect {
                height: thin,
                ..foot
            },
            line,
            0.0,
        );
        self.draw(&parted.foot, foot, named((who, "foot")));
    }

    fn draw_what_is_beside(
        &mut self,
        (beside_it, its_foot): (&Element<M>, &Element<M>),
        (beside, foot): (Rect, Rect),
        who: u64,
    ) {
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

        self.draw(beside_it, inner, named((who, "beside")));
        self.draw(its_foot, foot, named((who, "foot")));
        self.behind = behind;
    }
}
