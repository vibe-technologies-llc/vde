use vde_core::Rgb;
use vde_widgets::{Glider, Measure, Moving, Rect, Tint, mixed, named};

use super::{Pen, tall};
use crate::element::Gathered;

const APART: f32 = 8.0;
const ROUND: f32 = 10.0;

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_the_gathering(&mut self, all: &[Gathered<M>], rect: Rect, who: u64) {
        let measure = self.on.measure;
        let apart = self.on.of(APART);
        let ground = self.on.wear.raised;
        let behind = std::mem::replace(&mut self.behind, ground);
        let lies_from = std::mem::replace(&mut self.lies_from, rect.y);
        let ground_ends_at = self.ground_ends_at.take();
        let mut top = rect.y;

        for section in all.chunk_by(|one, next| one.below.is_none() && next.below.is_none()) {
            let tall_of_each: Vec<f32> = section
                .iter()
                .map(|one| tall_of_one(one, rect.width, measure))
                .collect();

            let is_a_card = section[0].below.is_none();

            if is_a_card {
                let bounds = Rect {
                    y: top,
                    height: tall_of_each.iter().sum(),
                    ..rect
                };
                let card = self.alone(named((who, "gathered card", &section[0].key)));

                self.glides(card, bounds);
                self.draw_a_growing_ground(card, bounds, (ground, ground), 1.0);
                self.on.entered();
                self.cut_while_it_grows(card);
            }

            for (place, (one, height)) in section.iter().zip(tall_of_each).enumerate() {
                let at = Rect {
                    y: top,
                    height,
                    ..rect
                };

                self.draw_one_gathered(one, at, place > 0, who);
                top += height;
            }

            if is_a_card {
                self.on.entered();
            }

            top += apart;
        }

        self.ground_ends_at = ground_ends_at;
        self.lies_from = lies_from;
        self.behind = behind;
    }

    fn draw_one_gathered(&mut self, one: &Gathered<M>, at: Rect, is_ruled_off: bool, who: u64) {
        const TOWARDS_THE_ACCENT: f32 = 0.45;

        let wear = *self.on.wear;
        let row = self.alone(named((who, "gathered", &one.key)));
        let edge = mixed(wear.line, wear.accent, TOWARDS_THE_ACCENT);
        let shows = if one.below.is_some() { 1.0 } else { 0.0 };
        let head = Rect {
            height: tall(&one.head, at.width, self.on.measure),
            ..at
        };

        self.glides(row, at);
        self.draw_a_growing_ground(named((row, "ground")), at, (wear.raised, edge), shows);

        if is_ruled_off {
            self.rule_off(at);
        }

        self.draw(&one.head, head, named((row, "head")));
        self.on.entered();

        let mut top = head.bottom();

        for (key, part) in one.below.iter().flatten() {
            let own = self.alone(named((row, "below", key)));
            let below = Rect {
                y: top,
                height: tall(part, at.width, self.on.measure),
                ..at
            };

            self.glides(own, below);
            self.rule_off(below);
            self.draw(part, below, own);
            self.on.entered();
            top = below.bottom();
        }
    }

    fn draw_a_growing_ground(
        &mut self,
        who: u64,
        rect: Rect,
        (ground, edge): (Rgb, Rgb),
        shows: f32,
    ) {
        self.on.moving(Moving::Growing {
            who: Glider::Of(who),
            tint: Tint::solid(ground).faded(shows),
            line: Tint::solid(edge).faded(shows),
            radius: self.on.of(ROUND),
            thin: self.on.thin(),
            rect,
        });
    }
}

pub fn tall_of_the_gathering<M>(all: &[Gathered<M>], width: f32, measure: &Measure) -> f32 {
    let sections = all
        .chunk_by(|one, next| one.below.is_none() && next.below.is_none())
        .count();
    let rows: f32 = all.iter().map(|one| tall_of_one(one, width, measure)).sum();

    rows + measure.of(APART) * sections.saturating_sub(1) as f32
}

fn tall_of_one<M>(one: &Gathered<M>, width: f32, measure: &Measure) -> f32 {
    let below: f32 = one
        .below
        .iter()
        .flatten()
        .map(|(_, part)| tall(part, width, measure))
        .sum();

    tall(&one.head, width, measure) + below
}
