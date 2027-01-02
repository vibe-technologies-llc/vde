use vde_core::{Edge, Rgb};
use vde_widgets::{Icon, Ink, Measure, Moving, Rect, Shape, Size, Tint, mixed, named};

use super::{
    AROUND, Fit, HOVER, LIT, PRESS, Run, Segment, count_within, shuffled, tall_of_a_count,
};
use crate::{
    dock::Tile,
    heard::Label,
    page::{Deed, Pen},
};

const WITH_ITS_NAME: f32 = 216.0;
const BESIDE_AN_ICON_WITH_A_NAME: f32 = 9.0;
const AFTER_A_NAME: f32 = 10.0;
const FOR_A_NUMBER: f32 = 14.0;
const BELOW_FOR_A_NUMBER: f32 = 12.0;
const BEFORE_A_NUMBER: f32 = 6.0;
const COUNT_ON_AN_ICON: f32 = 15.0;

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_a_program(
        &mut self,
        tile: &Tile<M>,
        segment: Segment,
        edge: Edge,
        run: Run,
        fit: &Fit,
    ) {
        let slot = run.at(segment);
        let coming = self.comes_from(&tile.key, slot, run);

        self.on.come(if run.is_upright {
            coming
        } else {
            coming.unfolding(slot.width)
        });
        self.draw_what_a_program_is(tile, segment, edge, run, fit);
        self.on.entered();
        self.marks.push((
            tile.windows.join("\n"),
            self.around_the_icon(slot, run, fit),
        ));
    }

    fn around_the_icon(&self, slot: Rect, run: Run, fit: &Fit) -> Rect {
        let tile = self.on.of(fit.tile);

        if run.is_upright {
            Rect {
                height: slot.height.min(tile),
                ..slot
            }
        } else {
            Rect {
                width: slot.width.min(tile),
                ..slot
            }
        }
    }

    fn glow_as_it_unfolds(
        &mut self,
        who: (&str, u64),
        rect: Rect,
        colour: Rgb,
        is_on: bool,
        fit: &Fit,
    ) {
        let radius = self.on.of(fit.round);

        self.on.moving(Moving::Unfolding {
            who: Some(named(who)),
            rect,
            tint: Tint::solid(colour),
            radius,
            is_on,
        });
    }

    pub(super) fn draw_what_a_program_is(
        &mut self,
        tile: &Tile<M>,
        segment: Segment,
        edge: Edge,
        run: Run,
        fit: &Fit,
    ) {
        let wear = *self.on.wear;
        let who = who_of(tile);
        let (slot, radius) = (run.at(segment), self.on.of(fit.round));
        let reach = self.reach(segment, run);
        let deed = match (&tile.peek, &tile.means) {
            (Some(_), None) => Deed::Peek,
            _ => self.deed_of(tile.means.as_ref(), tile.menu.as_ref()),
        };

        let is_pointed = !matches!(deed, Deed::Nothing)
            && (self.is_pointed(reach) || self.is_marked(who) || self.look.peeked == Some(who));
        let is_held = is_pointed && self.look.held == Some(who);

        let lit = mixed(self.behind, wear.text, LIT);
        let rest = if tile.is_chosen { lit } else { self.behind };
        let over = mixed(rest, wear.text, if is_held { PRESS } else { HOVER });

        self.glow_as_it_unfolds(("lit tile", who), slot, lit, tile.is_chosen, fit);
        self.glow_as_it_unfolds(("tile", who), slot, over, is_pointed, fit);
        self.outline_if_marked(who, slot, radius);

        let behind = if is_pointed { over } else { rest };
        let around = self.around_the_icon(slot, run, fit);
        let side = fit.icon_in(around.width.min(around.height) / self.on.measure.scale);

        self.draw_the_icon(tile, around, side, behind, is_held);

        let has_a_number = if has_its_name(tile, segment.length, run, fit, self.on.measure) {
            self.write_the_name(tile, slot, (around, side), behind);
            true
        } else {
            self.write_the_number(tile, slot, (around, side), behind, run)
        };

        match tile.percent {
            Some(percent) => self.draw_how_far_it_is(percent, around),
            None => self.draw_the_dot(tile, has_a_number, slot, edge, run),
        }

        if tile.asks_to_be_seen || tile.count.is_some() {
            self.draw_how_much_waits(tile, around, behind);
        } else if tile.is_hung {
            self.draw_that_it_hangs(around, behind);
        }

        self.call(who, || {
            let waits = tile
                .count
                .map(|count| count.to_string())
                .unwrap_or_default();

            Label::named(tile.name.as_str())
                .about(waits)
                .chosen(tile.is_chosen)
        });
        self.target(who, reach, deed, tile.menu.clone());
        self.told(&tile.name);

        if let Some(target) = self.targets.last_mut() {
            target.another.clone_from(&tile.another);
            target.shuffled.clone_from(&tile.shuffled);
            target.peek.clone_from(&tile.peek);
        }

        self.ring_in(who, slot, radius);
    }

    fn draw_the_icon(
        &mut self,
        tile: &Tile<M>,
        around: Rect,
        side: f32,
        behind: Rgb,
        is_held: bool,
    ) {
        const DIPS_BY: f32 = 2.0;
        const OF_A_LINE: f32 = 0.75;
        const WHEN_PUT_AWAY: f32 = 0.5;

        let wear = *self.on.wear;
        let side = if is_held { side - DIPS_BY } else { side };
        let is_put_away = tile.is_put_away && !tile.windows.is_empty();

        if let Some(drawn) = &tile.picture {
            let side = self.on.of(side);

            self.on.picture_amid(around, side, drawn);

            if let Some(Shape::Picture { opacity, .. }) = self.on.shapes.last_mut()
                && is_put_away
            {
                *opacity = WHEN_PUT_AWAY;
            }
        } else {
            let ink = if is_put_away { wear.faint } else { wear.text };

            self.on
                .icon_within(around, side * OF_A_LINE, tile.icon, ink, behind);
        }
    }

    fn write_the_name(
        &mut self,
        tile: &Tile<M>,
        slot: Rect,
        (around, side): (Rect, f32),
        behind: Rgb,
    ) {
        const FADES_OVER: f32 = 18.0;

        let wear = *self.on.wear;
        let count = tile.windows.len();
        let mut right = slot.right() - self.on.of(AFTER_A_NAME);

        if count > 1 {
            let count = count.to_string();
            let wide = self.on.measure.width_in(Size::Small, &count).ceil();
            let at = Rect {
                x: right - wide,
                width: wide,
                ..slot
            };

            self.on
                .left(at, &count, Ink::of(wear.faint, behind).small());
            right = at.x - self.on.of(BEFORE_A_NUMBER);
        }

        let left = around.x
            + ((around.width + self.on.of(side)) / 2.0).round()
            + self.on.of(BESIDE_AN_ICON_WITH_A_NAME);
        let ink = if tile.is_put_away {
            wear.faint
        } else {
            wear.text
        };
        let within = Rect {
            x: left,
            width: (right - left).max(0.0),
            ..slot
        };
        let wide = self.on.measure.width_of(&tile.title);

        if wide <= within.width {
            self.on.left(within, &tile.title, Ink::of(ink, behind));
            return;
        }

        let outer = self.on.clip_within(within);

        self.on.left(
            Rect {
                width: wide.ceil(),
                ..within
            },
            &tile.title,
            Ink::of(ink, behind),
        );
        self.on.clip_to(outer);

        let over = self.on.of(FADES_OVER).min(within.width);

        self.on.fade(
            Rect {
                x: within.right() - over,
                width: over,
                ..within.inset(self.on.of(AROUND))
            },
            behind,
            false,
        );
    }

    fn write_the_number(
        &mut self,
        tile: &Tile<M>,
        slot: Rect,
        (around, side): (Rect, f32),
        behind: Rgb,
        run: Run,
    ) -> bool {
        let count = tile.windows.len();
        let wear = *self.on.wear;
        let text = count.to_string();

        let beside = if run.is_upright {
            Rect {
                y: around.y + (around.height + self.on.of(side)) / 2.0,
                height: self.on.of(BELOW_FOR_A_NUMBER) + self.on.of(BEFORE_A_NUMBER) / 2.0,
                ..around
            }
        } else {
            let left =
                around.x + (around.width + self.on.of(side)) / 2.0 + self.on.of(BEFORE_A_NUMBER);

            Rect {
                x: left,
                width: slot.right() - left,
                ..slot
            }
        };
        let wide = self.on.measure.width_in(Size::Small, &text);

        let has_room = if run.is_upright {
            slot.height > around.height
        } else {
            beside.width >= wide.ceil()
        };

        if count < 2 || !has_room {
            return false;
        }

        let tone = if tile.is_chosen {
            wear.text
        } else {
            wear.faint
        };
        let ink = Ink::of(tone, behind).small();

        if run.is_upright {
            self.on.middle(beside, &text, ink);
        } else {
            self.on.left(beside, &text, ink);
        }

        true
    }

    fn draw_the_dot(
        &mut self,
        tile: &Tile<M>,
        has_a_number: bool,
        slot: Rect,
        edge: Edge,
        run: Run,
    ) {
        const DOT: f32 = 4.0;
        const LONG: f32 = 14.0;
        const THICK: f32 = 3.0;
        const AWAY: f32 = 1.0;
        const OF_THE_TEXT: f32 = 0.55;
        const HALFWAY: f32 = 0.5;

        let wear = *self.on.wear;
        let who = who_of(tile);
        let is_open = !tile.windows.is_empty() && !tile.is_chosen && !has_a_number;
        let (dot, long, away) = (self.on.of(DOT), self.on.of(LONG), self.on.of(AWAY));

        let at = match (run.is_upright, edge) {
            (true, Edge::Right) => Rect {
                x: slot.right() - away - dot,
                width: dot,
                ..slot
            },
            (true, _) => Rect {
                x: slot.x + away,
                width: dot,
                ..slot
            },
            (false, _) => Rect {
                y: slot.bottom() - away - dot,
                height: dot,
                ..slot
            },
        };
        let colour = if tile.is_beginning {
            mixed(self.behind, wear.accent, HALFWAY)
        } else {
            mixed(self.behind, wear.text, OF_THE_TEXT)
        };

        self.on.glow(
            ("dot", who),
            at.centered(dot, dot),
            colour,
            dot / 2.0,
            is_open || tile.is_beginning,
        );

        let thick = self.on.of(THICK);
        let in_use = if run.is_upright {
            at.centered(thick, long)
        } else {
            at.centered(long, thick)
        };

        self.on.glow(
            ("in use", who),
            in_use,
            wear.accent,
            thick / 2.0,
            tile.is_chosen && !tile.windows.is_empty(),
        );
    }

    fn draw_how_far_it_is(&mut self, percent: u8, slot: Rect) {
        const ASIDE: f32 = 6.0;
        const THICK: f32 = 2.0;
        const UNDER: f32 = 2.0;

        let wear = *self.on.wear;
        let (aside, thick) = (self.on.of(ASIDE), self.on.of(THICK).max(1.0));

        let track = Rect::new(
            slot.x + aside,
            slot.bottom() - self.on.of(UNDER) - thick,
            slot.width - 2.0 * aside,
            thick,
        );
        let done = Rect {
            width: (track.width * f32::from(percent) / 100.0).max(thick),
            ..track
        };
        let round = (thick / 2.0).max(1.0);

        self.on.rail(track, wear.lifted);
        self.on.fill(done, wear.accent, round);
    }

    fn draw_that_it_hangs(&mut self, slot: Rect, behind: Rgb) {
        const AWAY: f32 = 2.0;
        const DISC: f32 = 16.0;
        const SIGN: f32 = 12.0;
        const EDGE: f32 = 1.5;
        const MOST_OF_A_TILE: f32 = 0.55;

        let wear = *self.on.wear;
        let (away, edge) = (self.on.of(AWAY), self.on.of(EDGE));
        let side = self
            .on
            .of(DISC)
            .min(slot.width.min(slot.height) * MOST_OF_A_TILE)
            .round();

        let disc = Rect::new(slot.right() - away - side, slot.y + away, side, side);

        self.on.fill(disc.inset(-edge), behind, side / 2.0 + edge);
        self.on.fill(disc, wear.lifted, side / 2.0);
        self.on.icon_within(
            disc,
            SIGN * side / self.on.of(DISC),
            Icon::Hourglass,
            wear.text,
            wear.lifted,
        );
    }

    fn draw_how_much_waits(&mut self, tile: &Tile<M>, slot: Rect, behind: Rgb) {
        const MOST: u32 = 99;
        const AWAY: f32 = 2.0;
        const DOWN: f32 = 3.0;
        const EDGE: f32 = 2.0;
        const DOT: f32 = 8.0;
        const LEAST_FOR_A_COUNT: f32 = 24.0;
        const MOST_OF_A_TILE: f32 = 0.6;

        let wear = *self.on.wear;
        let (ground, ink) = if tile.asks_to_be_seen {
            (wear.warning, wear.ground)
        } else {
            (wear.accent, wear.on_accent)
        };
        let (away, down, edge) = (self.on.of(AWAY), self.on.of(DOWN), self.on.of(EDGE));
        let tall = tall_of_a_count(COUNT_ON_AN_ICON, self.on.measure);
        let side = slot.width.min(slot.height);

        let has_room = side >= self.on.of(LEAST_FOR_A_COUNT) && tall <= side * MOST_OF_A_TILE;

        let Some(count) = tile.count.filter(|_| has_room) else {
            let side = self.on.of(DOT);
            let dot = Rect::new(slot.right() - away - side, slot.y + down, side, side);

            self.on.fill(dot.inset(-edge), behind, side / 2.0 + edge);
            self.on.fill(dot, ground, side / 2.0);
            return;
        };

        let text = if count > MOST {
            format!("{MOST}+")
        } else {
            count.to_string()
        };
        let (text, wide) = count_within(
            &text,
            COUNT_ON_AN_ICON,
            slot.width - 2.0 * away,
            self.on.measure,
        );
        let pill = Rect::new(slot.right() - away - wide, slot.y + down, wide, tall);

        self.on.fill(pill.inset(-edge), behind, tall / 2.0 + edge);
        self.on.fill(pill, ground, tall / 2.0);
        self.on
            .middle(pill, &text, Ink::of(ink, ground).small().bold());
    }
}

pub(super) fn length_of_a_program<M>(
    tile: &Tile<M>,
    is_upright: bool,
    fit: &Fit,
    measure: &Measure,
) -> f32 {
    let has_a_number = tile.windows.len() > 1;

    match (is_upright, tile.shows_its_name) {
        (true, _) if has_a_number => measure.of(fit.tile + BELOW_FOR_A_NUMBER),
        (false, true) => measure.of(WITH_ITS_NAME),
        (false, false) if has_a_number => measure.of(fit.tile + FOR_A_NUMBER),
        _ => measure.of(fit.tile),
    }
}

fn has_its_name<M>(tile: &Tile<M>, length: f32, run: Run, fit: &Fit, measure: &Measure) -> bool {
    const ROOM_FOR_LETTERS: f32 = 24.0;
    const LETTERS: f32 = 3.0;

    let letters = measure
        .of(ROOM_FOR_LETTERS)
        .max(measure.plain.width * LETTERS);

    !run.is_upright && tile.shows_its_name && length >= measure.of(fit.tile) + letters
}

pub(super) fn who_of<M>(tile: &Tile<M>) -> u64 {
    shuffled(&tile.key)
}
