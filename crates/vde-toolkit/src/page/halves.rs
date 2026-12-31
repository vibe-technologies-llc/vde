use vde_widgets::{Coming, Entrance, Rect, mixed, named};

use super::{Deed, Pen, Widened, Widening, table::GRIP};
use crate::element::{Element, Halves};

impl<M: Clone> Pen<'_, '_, M> {
    pub(super) fn draw_two_halves(&mut self, halves: &Halves<M>, rect: Rect, who: u64) {
        const COMES_FROM: f32 = 28.0;

        let thin = self.on.thin();
        let (wide, least, most) = self.width_of_the_first(halves.share, rect.width);
        let first = Rect {
            width: wide,
            ..rect
        };

        let second = Rect {
            x: first.right() + thin,
            width: (rect.width - wide - thin).max(1.0),
            ..rect
        };

        self.draw_one_of_two(&halves.first, first, named((who, "first")));
        self.on.come(Coming {
            is_there_with_what_holds_it: true,
            takes_the_place_of_another: true,
            ..Coming::from(
                Entrance::Of(named((who, "second"))),
                (self.on.of(COMES_FROM), 0.0),
            )
        });
        self.draw_one_of_two(&halves.second, second, named((who, "second")));
        self.on.entered();

        self.draw_the_line_between(
            Rect {
                x: first.right(),
                width: thin,
                ..rect
            },
            Widening {
                of: Widened::Half,
                from: first.x,
                faces: 1.0,
                wide,
                least,
                most,
                whole: Some(rect.width),
                resized: halves.shared.clone(),
            },
            named((who, "between")),
        );
    }

    fn draw_one_of_two(&mut self, half: &Element<M>, rect: Rect, who: u64) {
        let outer = self.on.clip_within(rect);

        self.draw(half, rect, who);
        self.on.clip_to(outer);
    }

    fn width_of_the_first(&self, share: Option<f32>, width: f32) -> (f32, f32, f32) {
        const NARROWEST: f32 = 180.0;
        const NARROWEST_SHARE: f32 = 0.35;

        let least = self.on.of(NARROWEST).min(width * NARROWEST_SHARE).round();
        let most = (width - least).round();
        let wanted = match self.look.widened {
            Some((Widened::Half, pixels)) => pixels,
            _ => width * share.unwrap_or(0.5),
        };

        (wanted.clamp(least, most).round(), least, most)
    }

    fn draw_the_line_between(&mut self, line: Rect, widening: Widening<M>, who: u64) {
        const LIT: f32 = 2.0;

        let wear = *self.on.wear;
        let grip = self.on.of(GRIP);
        let around = Rect {
            x: line.x - (grip / 2.0).round(),
            width: grip,
            ..line
        };
        let is_held = matches!(self.look.widened, Some((Widened::Half, _)));

        let is_lit = is_held || self.look.widened.is_none() && self.is_pointed(around);
        let lit = self.on.of(LIT).max(line.width);

        self.on.fill(line, wear.line, 0.0);
        self.on.glow(
            ("grip", who),
            Rect { width: lit, ..line },
            mixed(wear.line, wear.accent, 0.55),
            0.0,
            is_lit,
        );
        self.target(who, around, Deed::Widen(widening), None);
    }
}
