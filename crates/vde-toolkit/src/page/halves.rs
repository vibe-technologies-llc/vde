use vde_widgets::{Coming, Entrance, Glider, Rect, mixed, named};

use super::{Deed, Pen, Widened, Widening, table::GRIP};
use crate::{
    element::{Element, Halves},
    heard::Label,
    words,
};

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_two_halves(&mut self, halves: &Halves<M>, rect: Rect, who: u64) {
        const COMES_FROM: f32 = 28.0;

        let thin = self.on.thin();
        let between = named((who, "between"));
        let room = if halves.is_stacked {
            rect.height
        } else {
            rect.width
        };

        let (long, least, most) = self.length_of_the_first(halves, between, room);

        let [first, line, second] = parts_of_two(rect, long, thin, halves.is_stacked);
        let from = self.on.of(COMES_FROM);

        self.draw_one_of_two(&halves.first, first, named((who, "first")));
        self.on.come(Coming {
            is_there_with_what_holds_it: true,
            takes_the_place_of_another: true,
            ..Coming::from(
                Entrance::Of(named((who, "second"))),
                if halves.is_stacked {
                    (0.0, from)
                } else {
                    (from, 0.0)
                },
            )
        });
        self.draw_one_of_two(&halves.second, second, named((who, "second")));
        self.on.entered();

        self.draw_the_line_between(
            line,
            Widening {
                of: Widened::Half(between),
                from: if halves.is_stacked { first.y } else { first.x },
                faces: 1.0,
                wide: long,
                least,
                most,
                whole: Some(room),
                is_stacked: halves.is_stacked,
                resized: halves.shared.clone(),
            },
            between,
        );
    }

    fn draw_one_of_two(&mut self, half: &Element<M>, rect: Rect, who: u64) {
        let outer = self.on.clip_within(rect);

        self.draw(half, rect, who);
        self.on.clip_to(outer);
    }

    fn length_of_the_first(&self, halves: &Halves<M>, between: u64, room: f32) -> (f32, f32, f32) {
        const NARROWEST: f32 = 180.0;
        const LOWEST: f32 = 96.0;
        const LEAST_SHARE: f32 = 0.35;

        let smallest = if halves.is_stacked { LOWEST } else { NARROWEST };
        let least = self.on.of(smallest).min(room * LEAST_SHARE).round();
        let most = (room - least).round();
        let wanted = match self.look.widened {
            Some((Widened::Half(held), pixels)) if held == between => pixels,
            _ => room * halves.share.unwrap_or(0.5),
        };

        (wanted.clamp(least, most).round(), least, most)
    }

    fn draw_the_line_between(&mut self, line: Rect, widening: Widening<M>, who: u64) {
        const LIT: f32 = 2.0;

        let wear = *self.on.wear;
        let grip = self.on.of(GRIP);
        let lit = self.on.of(LIT);
        let is_stacked = widening.is_stacked;

        let (around, bright) = if is_stacked {
            (
                Rect {
                    y: line.y - (grip / 2.0).round(),
                    height: grip,
                    ..line
                },
                Rect {
                    height: lit.max(line.height),
                    ..line
                },
            )
        } else {
            (
                Rect {
                    x: line.x - (grip / 2.0).round(),
                    width: grip,
                    ..line
                },
                Rect {
                    width: lit.max(line.width),
                    ..line
                },
            )
        };
        let is_held = matches!(self.look.widened, Some((Widened::Half(held), _)) if held == who);

        let is_lit = is_held || self.look.widened.is_none() && self.is_pointed(around);

        self.on.fill(line, wear.line, 0.0);
        self.on.glow(
            ("grip", who),
            bright,
            mixed(wear.line, wear.accent, 0.55),
            0.0,
            is_lit,
        );
        self.grip_an_edge(bright, who);

        self.call(who, || Label::named(words::line_between()));
        self.target(who, around, Deed::Widen(widening), None);
    }

    pub(super) fn grip_an_edge(&mut self, edge: Rect, who: u64) {
        const THICK: f32 = 6.0;
        const LONG: f32 = 36.0;

        if !self.look.is_led_by_keys || self.look.focused != Some(who) {
            return;
        }

        let (thick, long) = (self.on.of(THICK), self.on.of(LONG));

        let (wide, tall) = if edge.width < edge.height {
            (thick, long)
        } else {
            (long, thick)
        };

        let grip = edge.centered(wide, tall);
        let colour = self.on.wear.accent_ink;

        self.on.fill(grip, colour, thick / 2.0);
        self.on.ring(Glider::Ring, grip, thick / 2.0);
    }
}

fn parts_of_two(rect: Rect, long: f32, thin: f32, is_stacked: bool) -> [Rect; 3] {
    if is_stacked {
        let first = Rect {
            height: long,
            ..rect
        };
        let line = Rect {
            y: first.bottom(),
            height: thin,
            ..rect
        };
        let second = Rect {
            y: line.bottom(),
            height: (rect.height - long - thin).max(1.0),
            ..rect
        };

        return [first, line, second];
    }

    let first = Rect {
        width: long,
        ..rect
    };
    let line = Rect {
        x: first.right(),
        width: thin,
        ..rect
    };
    let second = Rect {
        x: line.right(),
        width: (rect.width - long - thin).max(1.0),
        ..rect
    };

    [first, line, second]
}
