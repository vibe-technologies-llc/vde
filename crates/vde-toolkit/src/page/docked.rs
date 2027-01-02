use vde_core::{Edge, Rgb};
use vde_widgets::{
    Along, Coming, Entrance, Glider, Icon, Ink, Measure, Moving, Rect, Size, Tint, Touch, mixed,
    named,
};

use super::{Among, Deed, Pen, areas::who_of_an_area, shuffled};
use crate::{
    dock::{
        Block, CarriedSign, DeskTile, Dock, Docked, Half, Knob, Music, Ordered, Small, THE_ICONS,
        THE_PARTS, Tile, Told,
    },
    element::{Sign, Tone, Turned},
    heard::{Label, said_and_chord},
};

pub const AROUND: f32 = 4.0;
const BETWEEN: f32 = 4.0;
const BEFORE_THE_HALVES: f32 = 8.0;
const AROUND_A_PARTING: f32 = 4.0;
const ICON_BESIDE_A_NAME: f32 = 20.0;
const BEFORE_AN_ICON: f32 = 8.0;
const BESIDE_A_NAME: f32 = 8.0;
const AFTER_A_NAME: f32 = 12.0;
const CHIP: f32 = 18.0;
const BESIDE_A_CHIP: f32 = 6.0;
const COUNT: f32 = 16.0;
const BESIDE_A_COUNT: f32 = 5.0;
const BEFORE_A_SHARE: f32 = 4.0;
const AROUND_THE_MUSIC: f32 = 6.0;
const AROUND_WHAT_IS_TOLD: f32 = 8.0;
const COVER: f32 = 20.0;
const BUTTON: f32 = 24.0;
const TALL_DESK: f32 = 20.0;
const AFTER_A_SMALL_TEXT: f32 = 6.0;
const HOVER: f32 = 0.07;
const PRESS: f32 = 0.13;
const CHOSEN: f32 = 0.2;
const HEEDED: f32 = 0.13;
const OVER_THE_MUSIC: f32 = 0.09;
const AROUND_A_BLOCK: f32 = 8.0;
const BESIDE_AN_ICON: f32 = 1.0;
const SMALLEST_ICON: f32 = 16.0;
const BETWEEN_LINES_IN_A_ROW: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Fit {
    tile: f32,
    icon: f32,
    line: f32,
    small: f32,
    round: f32,
    beside_a_half: f32,
    between_signs: f32,
    parting: f32,
    parting_of_the_halves: f32,
    under_a_mark: f32,
    desk: f32,
}

#[derive(Clone, Copy, Debug)]
struct Run {
    is_upright: bool,
    room: Rect,
}

#[derive(Clone, Copy, Debug)]
struct Segment {
    start: f32,
    length: f32,
}

enum InTheHand<'a, M> {
    Program(&'a Tile<M>),
    Small(&'a Small<M>),
    Music(&'a Music<M>),
    Told(&'a CarriedSign<M>),
    Block(usize, &'a Block<M>),
}

impl Fit {
    const fn of(thick: f32) -> Self {
        let tile = thick - 2.0 * AROUND;
        let is_small = thick < 40.0;
        let is_large = thick >= 56.0;

        Self {
            tile,
            icon: match tile {
                ..28.0 => 16.0,
                ..32.0 => 20.0,
                ..48.0 => 24.0,
                ..64.0 => 32.0,
                ..80.0 => 40.0,
                _ => 48.0,
            },
            line: if is_large { 20.0 } else { 16.0 },
            small: if is_small {
                tile
            } else if is_large {
                40.0
            } else {
                32.0
            },
            round: round_of_a_bar(thick) - AROUND,
            beside_a_half: if is_small { 8.0 } else { 12.0 },
            between_signs: if is_small { 6.0 } else { 8.0 },
            parting: if is_small {
                16.0
            } else if is_large {
                24.0
            } else {
                20.0
            },
            parting_of_the_halves: if is_small {
                14.0
            } else if is_large {
                24.0
            } else {
                20.0
            },
            under_a_mark: if is_small {
                1.0
            } else if is_large {
                4.0
            } else {
                2.0
            },
            desk: if is_large { 28.0 } else { 24.0 },
        }
    }

    fn icon_in(&self, length: f32) -> f32 {
        const SIDES: [f32; 5] = [40.0, 32.0, 24.0, 20.0, SMALLEST_ICON];

        if length >= self.icon + 2.0 * BESIDE_AN_ICON {
            return self.icon;
        }

        SIDES
            .into_iter()
            .find(|side| side + 2.0 * BESIDE_AN_ICON <= length)
            .unwrap_or(SMALLEST_ICON)
            .min(self.icon)
    }
}

impl Run {
    const fn start(&self) -> f32 {
        if self.is_upright {
            self.room.y
        } else {
            self.room.x
        }
    }

    const fn length(&self) -> f32 {
        if self.is_upright {
            self.room.height
        } else {
            self.room.width
        }
    }

    const fn at(&self, segment: Segment) -> Rect {
        if self.is_upright {
            Rect::new(self.room.x, segment.start, self.room.width, segment.length)
        } else {
            Rect::new(segment.start, self.room.y, segment.length, self.room.height)
        }
    }

    const fn whole(&self) -> Segment {
        Segment {
            start: self.start(),
            length: self.length(),
        }
    }

    fn centered(&self, segment: Segment, across: f32) -> Rect {
        let slot = self.at(segment);

        if self.is_upright {
            slot.centered(across, slot.height)
        } else {
            slot.centered(slot.width, across)
        }
    }

    const fn within(&self, room: Rect) -> Self {
        Self { room, ..*self }
    }
}

impl Segment {
    const fn end(&self) -> f32 {
        self.start + self.length
    }

    fn wider(&self, by: f32) -> Self {
        Self {
            start: self.start - by,
            length: self.length + 2.0 * by,
        }
    }

    fn reaching(&self, run: Run, view: Rect, half: f32) -> Self {
        let (bar, all) = (run.whole(), run.within(view).whole());
        let wider = self.wider(half);

        let start = if self.start <= bar.start {
            wider.start.min(all.start)
        } else {
            wider.start
        };

        let end = if self.end() >= bar.end() {
            wider.end().max(all.end())
        } else {
            wider.end()
        };

        Self {
            start,
            length: end - start,
        }
    }
}

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_a_dock(&mut self, dock: &Dock<M>, rect: Rect) {
        let fit = Fit::of(dock.thick);
        let run = Run {
            is_upright: matches!(dock.edge, Edge::Left | Edge::Right),
            room: rect,
        };

        let laid = laid(dock, &fit, run, self.on.measure);
        let mut in_the_hand = None;
        let mut halves_seen: Vec<(&'static str, usize)> = Vec::new();
        let mut groups_seen: Vec<(Option<&'static str>, usize)> = Vec::new();

        for (place, (part, segment)) in dock.parts.iter().zip(laid).enumerate() {
            match part {
                Docked::Program(tile) => {
                    let who = who_of(tile);
                    let held = self.look.shuffled.filter(|(held, _)| *held == who);

                    if let Some((_, at)) = held {
                        self.draw_the_slot(run.at(segment), &fit);
                        in_the_hand = Some((InTheHand::Program(tile), at, segment));
                    } else {
                        self.draw_a_program(tile, segment, dock.edge, run, &fit);
                    }
                }

                Docked::Small(small) => {
                    let held = self.look.shuffled.filter(|(held, _)| {
                        *held == who_of_a_small(small)
                            && matches!(small.order, Some(Ordered::Taken(_) | Ordered::Apart(_)))
                    });

                    if let Some((_, at)) = held {
                        let slot = run.centered(segment, self.on.of(fit.small));

                        self.draw_the_slot(slot, &fit);
                        in_the_hand = Some((InTheHand::Small(small), at, segment));
                    } else {
                        self.draw_a_small(small, segment, run, &fit);
                    }
                }

                Docked::Block(block) => {
                    let who = who_of_an_area(&block.key);
                    let held = self.look.shuffled.filter(|(held, _)| *held == who);
                    let is_held = held.is_some();

                    self.draw_a_block(block, (place, segment), is_held, dock, run, &fit);

                    if let Some((_, at)) = held {
                        in_the_hand = Some((InTheHand::Block(place, block), at, segment));
                    }
                }

                Docked::Music(music) => {
                    let held = self.look.shuffled.filter(|(held, _)| {
                        *held == who_of_the_music(music) && music.carried.is_some()
                    });

                    if let Some((_, at)) = held {
                        let slot = run.centered(segment, self.on.of(fit.small));

                        self.draw_the_slot(slot, &fit);
                        in_the_hand = Some((InTheHand::Music(music), at, segment));
                    } else {
                        self.draw_the_music(music, segment, run, &fit);
                    }
                }

                Docked::Halves(halves) => {
                    let held = self.look.shuffled.and_then(|(held, at)| {
                        let carried = carried_in(halves)
                            .find(|carried| who_of_what_is_carried(carried) == held)?;

                        Some((carried, at))
                    });

                    let group_key = next_seen(&mut groups_seen, halves.first().map(|h| h.leaf));

                    self.draw_the_halves(halves, (group_key, &mut halves_seen), segment, run, &fit);

                    if let Some((carried, at)) = held {
                        let length =
                            length_of(&carried.told, run.is_upright, &fit, self.on.measure);
                        let segment = Segment {
                            start: segment.start,
                            length,
                        }
                        .wider(self.on.of(AROUND_WHAT_IS_TOLD));

                        in_the_hand = Some((InTheHand::Told(carried), at, segment));
                    }
                }

                part => self.draw_a_part(part, (0, &mut halves_seen), segment, run, &fit),
            }
        }

        if let Some((part, at, segment)) = in_the_hand {
            self.draw_in_the_hand(part, at, segment, dock.edge, run, &fit);
        }
    }

    fn draw_a_part(
        &mut self,
        part: &Docked<M>,
        halves_key: (u64, &mut Vec<(&'static str, usize)>),
        segment: Segment,
        run: Run,
        fit: &Fit,
    ) {
        match part {
            Docked::Knob(knob) => self.draw_a_knob(knob, segment, run, fit),
            Docked::Desks(all) => self.draw_the_desks(all, segment, run, fit),
            Docked::Parting => self.draw_a_parting(segment, run, fit),
            Docked::Small(small) => self.draw_a_small(small, segment, run, fit),
            Docked::Music(music) => self.draw_the_music(music, segment, run, fit),
            Docked::Halves(halves) => self.draw_the_halves(halves, halves_key, segment, run, fit),
            Docked::Space | Docked::Program(_) | Docked::Block(_) => {}
        }
    }

    fn draw_a_block(
        &mut self,
        block: &Block<M>,
        (place, segment): (usize, Segment),
        is_held: bool,
        dock: &Dock<M>,
        run: Run,
        fit: &Fit,
    ) {
        const TINTED: f32 = 0.05;

        let wear = *self.on.wear;
        let who = who_of_an_area(&block.key);
        let (slot, radius) = (run.at(segment), self.on.of(fit.round));
        let is_pointed = self.is_pointed(slot);

        self.come_along(&block.key, slot, run);

        if is_held || block.is_coming {
            self.draw_the_slot(slot, fit);
        } else {
            let ground = mixed(self.behind, wear.text, TINTED);
            let over = mixed(self.behind, wear.text, PRESS);
            let thin = self.on.thin();

            self.on.fill(slot, ground, radius);
            self.on.glow(("block", who), slot, over, radius, is_pointed);
            self.on.border(slot, wear.line, radius, thin);
            self.draw_what_is_in(block, (place, segment), dock.edge, run, fit);
        }

        self.target(who, slot, Deed::Say(block.pressed.clone()), None);
        self.told(&block.name);

        if let Some(target) = self.targets.last_mut() {
            target.shuffled = Some(block.carried.clone());
            target.among = Some(Among {
                group: named(THE_PARTS),
                is_upright: run.is_upright,
                is_brought: false,
            });
        }

        self.note_the_area(who, &block.key, slot);
        self.cards.push((who, slot, Some(block.looked_at.clone())));
        self.ring_in(who, slot, radius);

        if !is_held && !block.is_coming {
            self.draw_a_cross(block, slot);
        }

        self.on.entered();
    }

    fn draw_what_is_in(
        &mut self,
        block: &Block<M>,
        (place, segment): (usize, Segment),
        edge: Edge,
        run: Run,
        fit: &Fit,
    ) {
        const PARTS_IN_A_PART: usize = 100;

        let lengths = lengths(&block.inner, fit, run.is_upright, self.on.measure);
        let gaps = gaps(&block.inner, self.on.measure);

        let whole = lengths.iter().chain(&gaps).sum::<f32>();

        if block.inner.is_empty() {
            let slot = run.at(segment);
            let ink = Ink::of(self.on.wear.faint, self.behind).small();
            let fits = self.on.measure.width_in(Size::Small, &block.name) <= slot.width;

            if fits && !run.is_upright {
                self.on.middle(slot, &block.name, ink);
            }

            return;
        }

        let (targets, cards, marks) = (self.targets.len(), self.cards.len(), self.marks.len());
        let areas = self.areas.len();
        let outer = std::mem::replace(&mut self.is_in_a_block, true);
        let mut start = (segment.start + (segment.length - whole) / 2.0).round();

        let mut halves_seen = Vec::new();

        for (at, (part, length)) in block.inner.iter().zip(lengths).enumerate() {
            let inner = Segment { start, length };

            match part {
                Docked::Program(tile) => {
                    self.draw_a_program(tile, inner, edge, run, fit);
                }

                part => {
                    let key = named(("block", &block.key, place * PARTS_IN_A_PART + at));

                    self.draw_a_part(part, (key, &mut halves_seen), inner, run, fit);
                }
            }

            start += length + gaps.get(at).copied().unwrap_or(0.0);
        }

        self.is_in_a_block = outer;
        self.targets.truncate(targets);
        self.cards.truncate(cards);
        self.marks.truncate(marks);
        self.areas.truncate(areas);
    }

    fn draw_a_cross(&mut self, block: &Block<M>, slot: Rect) {
        const SIDE: f32 = 14.0;
        const MARK: f32 = 10.0;
        const AWAY: f32 = 1.0;
        const REACHES: f32 = 3.0;

        let wear = *self.on.wear;
        let who = named(("cross", &block.key));
        let (side, away) = (self.on.of(SIDE), self.on.of(AWAY));
        let thin = self.on.thin();

        let circle = Rect::new(slot.right() - away - side, slot.y + away, side, side);
        let reach = circle.inset(-self.on.of(REACHES));

        let is_pointed = self.is_pointed(reach);
        let over = mixed(wear.lifted, wear.danger, 0.5);

        let behind = if is_pointed { over } else { wear.lifted };

        self.on.fill(circle, wear.lifted, side / 2.0);
        self.on
            .glow(("cross", who), circle, over, side / 2.0, is_pointed);
        self.on.border(circle, wear.line, side / 2.0, thin);
        self.on
            .icon_within(circle, MARK, Icon::Close, wear.text, behind);

        let (taken_off, told) = &block.cross;

        self.target(who, reach, Deed::Say(taken_off.clone()), None);
        self.told(told);

        if let Some(target) = self.targets.last_mut() {
            target.is_passed_by_keys = true;
        }
    }

    fn reach(&self, segment: Segment, run: Run) -> Rect {
        run.within(self.view)
            .at(segment.reaching(run, self.view, self.on.of(BETWEEN) / 2.0))
    }

    const fn is_held_in_place(&self) -> bool {
        self.look.is_adrift || self.is_in_a_block
    }

    fn come_along(&mut self, key: &str, slot: Rect, run: Run) {
        const FROM_BELOW: f32 = 8.0;

        let from = if run.is_upright {
            0.0
        } else {
            self.on.of(FROM_BELOW)
        };
        let coming = Coming::from(Entrance::Of(named(("docked", key))), (0.0, from));

        self.on.come(Coming {
            is_held: self.is_held_in_place(),
            ..coming.at((slot.x, slot.y))
        });
    }

    fn draw_a_knob(&mut self, knob: &Knob, segment: Segment, run: Run, fit: &Fit) {
        let wear = *self.on.wear;
        let who = named(("knob", knob.leaf));
        let (tile, radius) = (run.at(segment), self.on.of(fit.round));
        let reach = self.reach(segment, run);

        let is_open = self.look.raised == Some(knob.leaf);
        let is_pointed = self.is_pointed(reach);
        let is_held = is_pointed && self.look.held == Some(who);
        let chosen = mixed(wear.raised, wear.accent, CHOSEN);

        if !self.is_in_a_block {
            self.on.fill(tile, wear.raised, radius);
        }

        self.on
            .glow(("knob", who), tile, wear.lifted, radius, is_pointed);
        self.on
            .glow(("open knob", who), tile, chosen, radius, is_open);
        self.press(who, tile, wear.lifted, radius, is_held);

        let behind = match (is_open, is_pointed) {
            (true, _) => chosen,
            (false, true) => wear.lifted,
            (false, false) => wear.raised,
        };
        let side = if is_held { fit.line - 2.0 } else { fit.line };

        self.on
            .icon_within(tile, side, knob.icon, wear.text, behind);
        self.target(who, reach, Deed::Raise(knob.leaf), None);
        self.told(&knob.told);
        self.ring_in(who, tile, radius);
    }

    fn draw_a_parting(&mut self, segment: Segment, run: Run, fit: &Fit) {
        let (thin, long) = (self.on.thin(), self.on.of(fit.parting));
        let line = self.on.wear.line;
        let slot = run.at(segment);

        let parting = if run.is_upright {
            slot.centered(long, thin)
        } else {
            slot.centered(thin, long)
        };

        self.on.fill(parting, line, 0.0);
    }

    fn draw_the_desks(&mut self, all: &[DeskTile<M>], segment: Segment, run: Run, fit: &Fit) {
        const ROUND: f32 = 6.0;

        let wear = *self.on.wear;
        let pill = run.at(segment);
        let radius = self.on.of(ROUND);
        let chosen = mixed(wear.raised, wear.accent, CHOSEN);
        let warned = mixed(wear.raised, wear.warning, HEEDED);

        if !self.is_in_a_block {
            self.on.fill(pill, wear.raised, self.on.of(fit.round));
        }

        for (place, (desk, cell)) in all
            .iter()
            .zip(desks_in(pill, all.len(), run, fit, self.on.measure))
            .enumerate()
        {
            let who = named(("desk", place));
            let reach = if run.is_upright {
                cell
            } else {
                self.reach(
                    Segment {
                        start: cell.x,
                        length: cell.width,
                    },
                    run,
                )
            };

            let touch = self.touch_of(who, reach);

            let (rest, ink) = match (desk.is_shown, desk.asks_to_be_seen) {
                (true, _) => (chosen, wear.accent_ink),
                (false, true) => (warned, wear.warning),
                (false, false) => (wear.raised, wear.faint),
            };

            if desk.asks_to_be_seen && !desk.is_shown {
                self.on.fill(cell, warned, radius);
            }

            if desk.is_shown {
                self.on.moving(Moving::Gliding {
                    who: Glider::Of(named("the shown desk")),
                    along: Along::Both,
                    rect: cell,
                    tint: Tint::solid(chosen),
                    radius,
                    is_held: self.is_held_in_place(),
                });
            }

            let over = if desk.is_shown { rest } else { wear.lifted };
            let behind = self.light_a_part((who, place), cell, (rest, over), radius, touch);

            self.on.middle(
                cell,
                &desk.name,
                Ink::of(ink, behind).small().bold_if(desk.is_shown),
            );
            self.call(who, || {
                Label::named(desk.name.as_str()).chosen(desk.is_shown)
            });
            self.target(who, reach, Deed::Say(desk.means.clone()), None);
            self.ring_in(who, cell, radius);
        }
    }

    fn draw_the_slot(&mut self, slot: Rect, fit: &Fit) {
        const TINTED: f32 = 0.1;

        let wear = *self.on.wear;
        let (radius, thin) = (self.on.of(fit.round), self.on.thin());
        let ground = mixed(self.behind, wear.accent, TINTED);

        self.on.fill(slot, ground, radius);
        self.on
            .border(slot, mixed(ground, wear.accent_ink, 0.6), radius, thin);
    }

    fn draw_in_the_hand(
        &mut self,
        part: InTheHand<'_, M>,
        (x, y): (f32, f32),
        segment: Segment,
        edge: Edge,
        run: Run,
        fit: &Fit,
    ) {
        let half = match part {
            InTheHand::Block(..) => 0.0,
            InTheHand::Program(_)
            | InTheHand::Small(_)
            | InTheHand::Music(_)
            | InTheHand::Told(_) => self.on.of(BETWEEN) / 2.0,
        };
        let start = if run.is_upright { y } else { x } + half;
        let most = (run.whole().end() - segment.length).max(run.start());

        let held = Segment {
            start: start.clamp(run.start(), most),
            ..segment
        };
        let slot = match part {
            InTheHand::Program(_) | InTheHand::Block(..) => run.at(held),

            InTheHand::Small(_) | InTheHand::Music(_) | InTheHand::Told(_) => {
                run.centered(held, self.on.of(fit.small))
            }
        };
        let radius = self.on.of(fit.round);
        let raised = self.on.wear.raised;
        let behind = std::mem::replace(&mut self.behind, raised);

        self.on.card(slot, raised, radius);

        match part {
            InTheHand::Program(tile) => self.draw_what_a_program_is(tile, held, edge, run, fit),

            InTheHand::Small(small) => self.draw_what_a_small_is(small, held, run, fit),
            InTheHand::Music(music) => self.draw_what_the_music_is(music, held, run, fit),

            InTheHand::Told(CarriedSign { told, .. }) => {
                let within = held.wider(-self.on.of(AROUND_WHAT_IS_TOLD));

                self.draw_what_is_told(told, run.at(within), run, fit);
            }

            InTheHand::Block(place, block) => {
                self.draw_what_is_in(block, (place, held), edge, run, fit);
            }
        }

        self.behind = behind;
    }

    fn draw_a_program(
        &mut self,
        tile: &Tile<M>,
        segment: Segment,
        edge: Edge,
        run: Run,
        fit: &Fit,
    ) {
        let slot = run.at(segment);

        self.come_along(&tile.key, slot, run);

        self.draw_what_a_program_is(tile, segment, edge, run, fit);
        self.on.entered();
        self.marks.push((
            tile.windows.join("\n"),
            self.around_the_icon(tile, segment, run, fit),
        ));
    }

    fn around_the_icon(&self, tile: &Tile<M>, segment: Segment, run: Run, fit: &Fit) -> Rect {
        let slot = run.at(segment);

        if has_its_name(tile, segment.length, run, fit, self.on.measure) {
            Rect {
                width: self.on.of(2.0 * BEFORE_AN_ICON + ICON_BESIDE_A_NAME),
                ..slot
            }
        } else {
            slot
        }
    }

    fn draw_what_a_program_is(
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
        let is_lit = tile.is_chosen && !tile.asks_to_be_seen;

        let chosen = mixed(self.behind, wear.accent, CHOSEN);
        let warned = mixed(self.behind, wear.warning, HEEDED);

        let rest = match (tile.asks_to_be_seen, is_lit) {
            (true, _) => warned,
            (false, true) => chosen,
            (false, false) => self.behind,
        };
        let over = mixed(rest, wear.text, if is_held { PRESS } else { HOVER });

        self.on
            .glow(("lit tile", who), slot, chosen, radius, is_lit);
        self.on.glow(
            ("warned tile", who),
            slot,
            warned,
            radius,
            tile.asks_to_be_seen,
        );
        self.on.glow(("tile", who), slot, over, radius, is_pointed);
        self.outline_if_marked(who, slot, radius);

        let behind = if is_pointed { over } else { rest };
        let has_its_name = has_its_name(tile, segment.length, run, fit, self.on.measure);

        if has_its_name {
            self.write_the_name(tile, slot, behind, is_held);
        } else {
            let side = fit.icon_in(segment.length / self.on.measure.scale);

            self.draw_the_icon(tile, slot, side, behind, is_held);
        }

        match tile.percent {
            Some(percent) => self.draw_how_far_it_is(percent, slot, fit),
            None => self.draw_the_marks(tile, slot, edge, fit),
        }

        if let Some(count) = tile.count {
            let around = self.around_the_icon(tile, segment, run, fit);

            self.draw_how_much_waits(count, around, behind);
        } else if tile.is_hung {
            let around = self.around_the_icon(tile, segment, run, fit);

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

        let ink = self.on.wear.text;
        let side = if is_held { side - DIPS_BY } else { side };

        if let Some(drawn) = &tile.picture {
            let side = self.on.of(side);

            self.on.picture_amid(around, side, drawn);
        } else {
            self.on
                .icon_within(around, side * OF_A_LINE, tile.icon, ink, behind);
        }
    }

    fn write_the_name(&mut self, tile: &Tile<M>, slot: Rect, behind: Rgb, is_held: bool) {
        let wear = *self.on.wear;
        let icon = Rect {
            x: slot.x + self.on.of(BEFORE_AN_ICON),
            width: self.on.of(ICON_BESIDE_A_NAME),
            ..slot
        };
        let count = tile.windows.len();
        let mut right = slot.right() - self.on.of(AFTER_A_NAME);

        self.draw_the_icon(tile, icon, ICON_BESIDE_A_NAME, behind, is_held);

        if count > 1 {
            let count = count.to_string();
            let wide = wide_of_a_chip(&count, self.on.measure);
            let chip = Rect {
                x: right - wide,
                width: wide,
                ..slot
            }
            .centered(wide, self.on.of(CHIP));
            let ground = mixed(behind, wear.text, 0.1);

            self.on.fill(chip, ground, self.on.of(5.0));
            self.on
                .middle(chip, &count, Ink::of(wear.faint, ground).small());
            right = chip.x - self.on.of(BESIDE_A_NAME);
        }

        let left = icon.right() + self.on.of(BESIDE_A_NAME);
        let ink = if tile.asks_to_be_seen {
            wear.warning
        } else if tile.is_put_away {
            wear.faint
        } else {
            wear.text
        };

        self.on.left(
            Rect {
                x: left,
                width: (right - left).max(0.0),
                ..slot
            },
            &tile.name,
            Ink::of(ink, behind),
        );
    }

    fn draw_how_far_it_is(&mut self, percent: u8, slot: Rect, fit: &Fit) {
        const ASIDE: f32 = 6.0;
        const THICK: f32 = 2.0;

        let wear = *self.on.wear;
        let (aside, thick) = (self.on.of(ASIDE), self.on.of(THICK).max(1.0));

        let track = Rect::new(
            slot.x + aside,
            slot.bottom() - self.on.of(fit.under_a_mark) - thick,
            slot.width - 2.0 * aside,
            thick,
        );
        let done = Rect {
            width: (track.width * f32::from(percent) / 100.0).max(thick),
            ..track
        };
        let round = (thick / 2.0).max(1.0);

        self.on.fill(track, wear.lifted, round);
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

    fn draw_how_much_waits(&mut self, count: u32, slot: Rect, behind: Rgb) {
        const MOST: u32 = 99;
        const AWAY: f32 = 1.0;
        const EDGE: f32 = 2.0;
        const DOT: f32 = 8.0;
        const LEAST_FOR_A_COUNT: f32 = 24.0;
        const MOST_OF_A_TILE: f32 = 0.6;

        let wear = *self.on.wear;
        let text = if count > MOST {
            format!("{MOST}+")
        } else {
            count.to_string()
        };
        let (away, edge) = (self.on.of(AWAY), self.on.of(EDGE));

        let (text, wide) = count_within(&text, slot.width - 2.0 * away, self.on.measure);
        let tall = tall_of_a_count(self.on.measure);

        let side = slot.width.min(slot.height);

        if side < self.on.of(LEAST_FOR_A_COUNT) || tall > side * MOST_OF_A_TILE {
            let side = self.on.of(DOT);
            let dot = Rect::new(slot.right() - away - side, slot.y + away, side, side);

            self.on.fill(dot.inset(-edge), behind, side / 2.0 + edge);
            self.on.fill(dot, wear.accent, side / 2.0);
            return;
        }

        let pill = Rect::new(slot.right() - away - wide, slot.y + away, wide, tall);

        self.on.fill(pill.inset(-edge), behind, tall / 2.0 + edge);
        self.on.fill(pill, wear.accent, tall / 2.0);
        self.on.middle(
            pill,
            &text,
            Ink::of(wear.on_accent, wear.accent).small().bold(),
        );
    }

    fn draw_the_marks(&mut self, tile: &Tile<M>, slot: Rect, edge: Edge, fit: &Fit) {
        const SHORT: f32 = 6.0;
        const LONG: f32 = 16.0;
        const THICK: f32 = 2.0;
        const APART: f32 = 2.0;
        const MOST: usize = 2;
        const DOT: f32 = 4.0;
        const HALFWAY: f32 = 0.5;

        let wear = *self.on.wear;
        let who = who_of(tile);
        let is_lit = tile.is_chosen || tile.asks_to_be_seen || tile.is_beginning;
        let count = tile
            .windows
            .len()
            .max(usize::from(tile.is_beginning))
            .min(MOST);

        let lengths = [LONG, SHORT].map(|long| (self.on.of(long), self.on.of(SHORT)));
        let (thick, apart) = (self.on.of(THICK).max(1.0), self.on.of(APART).max(1.0));
        let under = self.on.of(fit.under_a_mark);
        let round = (thick / 2.0).max(1.0);

        let lit = if tile.asks_to_be_seen {
            Tint::solid(wear.warning)
        } else if tile.is_chosen || !tile.is_beginning {
            Tint::solid(wear.accent)
        } else {
            Tint::solid(wear.accent).faded(HALFWAY)
        };
        let [swells, rests] = lengths.map(|(first, other)| {
            marks_in(slot, edge, [first, other], count, (thick, apart, under))
        });

        for (place, (rests, swells)) in rests.into_iter().zip(swells).take(count).enumerate() {
            self.on.moving(Moving::Swelling {
                who: Glider::Of(named((who, "mark", place))),
                rests,
                swells,
                tint: Tint::solid(wear.faint),
                lit: if place == 0 { lit } else { lit.faded(0.0) },
                radius: round,
                is_on: is_lit,
            });
        }

        if tile.asks_to_be_seen {
            let dot = self.on.of(DOT);

            self.on.fill(
                Rect::new(slot.right() - 2.0 * dot, slot.y + dot, dot, dot),
                wear.warning,
                dot / 2.0,
            );
        }
    }

    fn draw_a_small(&mut self, small: &Small<M>, segment: Segment, run: Run, fit: &Fit) {
        let tile = run.centered(segment, self.on.of(fit.small));

        self.come_along(&small.key, tile, run);
        self.draw_what_a_small_is(small, segment, run, fit);
        self.on.entered();
    }

    fn draw_what_a_small_is(&mut self, small: &Small<M>, segment: Segment, run: Run, fit: &Fit) {
        let wear = *self.on.wear;
        let sign = &small.sign;
        let who = who_of_a_small(small);
        let side = self.on.of(fit.small);
        let (tile, radius) = (run.centered(segment, side), self.on.of(fit.round.min(8.0)));
        let reach = self.reach(segment, run);
        let deed = match small.leaf {
            Some(leaf) => Deed::Raise(leaf),
            None => self.deed_of(sign.means.as_ref(), sign.menu.as_ref()),
        };

        let is_an_alert = matches!(sign.tone, Tone::Danger | Tone::Warning);
        let is_open = !is_an_alert && small.leaf.is_some() && self.look.raised == small.leaf;
        let is_pointed =
            !matches!(deed, Deed::Nothing) && (self.is_pointed(reach) || self.is_marked(who));
        let is_held = is_pointed && self.look.held == Some(who);

        let rest = match (is_open, sign.tone) {
            (true, _) => mixed(self.behind, wear.accent, CHOSEN),
            (false, Tone::Danger) => mixed(self.behind, wear.danger, HEEDED),
            (false, Tone::Warning) => mixed(self.behind, wear.warning, HEEDED),
            _ => self.behind,
        };
        let over = mixed(rest, wear.text, if is_held { PRESS } else { HOVER });

        let behind = if is_pointed { over } else { rest };
        let ink = if is_pointed && sign.tone == Tone::Faint {
            wear.text
        } else {
            self.colour_of(sign.tone)
        };

        if rest != self.behind {
            self.on.fill(tile, rest, radius);
        }

        self.on.glow(("small", who), tile, over, radius, is_pointed);
        self.outline_if_marked(who, tile, radius);

        if let Some(drawn) = &sign.picture {
            let side = self.on.of(fit.line);

            self.on.picture_amid(tile, side, drawn);
        } else if is_of_letters(sign) {
            let ink = Ink::of(ink, behind).small().bold_if(true);
            let room = if run.is_upright {
                run.at(segment)
            } else {
                tile
            };

            self.on.middle(room, &sign.text, ink);
        } else {
            let beside = Rect {
                width: side.min(tile.width),
                ..tile
            };

            self.on
                .icon_within(beside, fit.line, sign.icon, ink, behind);

            if tile.width > beside.width {
                let text = Rect {
                    x: beside.right(),
                    width: tile.right() - beside.right(),
                    ..tile
                };

                self.on.left(text, &sign.text, Ink::of(ink, behind).small());
            }
        }

        self.target(who, reach, deed, sign.menu.clone());
        self.told(&small.told);

        if let Some(target) = self.targets.last_mut() {
            target.wheeled.clone_from(&sign.wheeled);

            if let Some(order) = &small.order {
                target.among = Some(among_the_icons(run, matches!(order, Ordered::Apart(_))));
                target.shuffled = match order {
                    Ordered::Taken(said) | Ordered::Apart(said) => Some(said.clone()),
                    Ordered::Passed => None,
                };
            }
        }

        self.ring_in(who, tile, radius);
    }

    fn draw_the_music(&mut self, music: &Music<M>, segment: Segment, run: Run, fit: &Fit) {
        let pill = run.centered(segment, self.on.of(fit.small));

        self.come_along("music", pill, run);
        self.draw_what_the_music_is(music, segment, run, fit);
        self.on.entered();
    }

    fn draw_what_the_music_is(&mut self, music: &Music<M>, segment: Segment, run: Run, fit: &Fit) {
        const ICON: f32 = 16.0;
        const ROUND_OF_A_COVER: f32 = 5.0;

        let wear = *self.on.wear;
        let who = who_of_the_music(music);
        let pill = run.centered(segment, self.on.of(fit.small));
        let radius = self.on.of(8.0);
        let reach = self.reach(segment, run);
        let is_pointed = self.is_pointed(reach);

        self.on.fill(pill, wear.raised, radius);

        let under = self.light_within_a_reach(who, pill, reach, radius);

        self.target(who, reach, Deed::Raise(music.leaf), None);
        self.told(&music.told);

        if let Some(target) = self.targets.last_mut()
            && let Some(said) = &music.carried
        {
            target.among = Some(among_the_icons(run, true));
            target.shuffled = Some(said.clone());
        }

        let (around, side) = (self.on.of(AROUND_THE_MUSIC), self.on.of(COVER));

        let cover = Rect {
            x: pill.x + around,
            width: side,
            ..pill
        };

        if let Some(drawn) = &music.cover {
            let (round, past) = (self.on.of(ROUND_OF_A_COVER), self.on.of(3.0));
            let cover = cover.centered(side, side);

            self.on.picture(cover, drawn);
            self.on
                .border(cover.inset(-past), under, round + past, past);
        } else {
            let ink = if is_pointed { wear.text } else { wear.faint };

            self.on.icon_within(cover, ICON, Icon::Music, ink, under);
        }

        let button = self.on.of(BUTTON);
        let mut left = cover.right() + self.on.of(BETWEEN);

        for (place, square) in music.buttons.iter().enumerate() {
            let who = named(("music", place));
            let at = Rect {
                x: left,
                width: button,
                ..pill
            }
            .centered(button, button);
            let within = run.within(self.view).at(Segment {
                start: left,
                length: button,
            });

            let touch = if square.means.is_some() {
                self.touch_of(who, within)
            } else {
                Touch::Rest
            };
            let ink = if square.means.is_some() {
                wear.text
            } else {
                wear.dim
            };

            let over = mixed(under, wear.text, OVER_THE_MUSIC);
            let round = self.on.of(6.0);

            let behind = self.light_a_part((who, place), at, (under, over), round, touch);

            self.on.icon_within(at, 14.0, square.icon, ink, behind);

            if let Some(means) = &square.means {
                self.target(who, within, Deed::Say(means.clone()), None);
                self.told(&square.told);
                self.ring_in(who, at, self.on.of(6.0));
            }

            left += button;
        }

        self.ring_in(who, pill, radius);
    }

    fn light_within_a_reach(&mut self, who: u64, shown: Rect, reach: Rect, radius: f32) -> Rgb {
        let wear = *self.on.wear;
        let touch = self.touch_of(who, reach);

        self.light_a_part((who, 0), shown, (wear.raised, wear.raised), radius, touch)
    }

    fn draw_the_halves(
        &mut self,
        halves: &[Half<M>],
        (group_key, halves_seen): (u64, &mut Vec<(&'static str, usize)>),
        segment: Segment,
        run: Run,
        fit: &Fit,
    ) {
        let wear = *self.on.wear;
        let is_adrift = self.is_held_in_place();
        let whole = run.at(segment);
        let radius = self.on.of(fit.round);

        if !self.is_in_a_block {
            self.on.moving(Moving::Gliding {
                who: Glider::Of(named(("halves", group_key))),
                along: Along::Both,
                rect: whole,
                tint: Tint::solid(wear.raised),
                radius,
                is_held: is_adrift,
            });
        }

        let mut start = segment.start;

        for (at, half) in halves.iter().enumerate() {
            let of_it = Segment {
                start,
                length: length_of_a_half(half, run.is_upright, fit, self.on.measure),
            };
            let who = if self.is_in_a_block {
                named(("half", group_key, at))
            } else {
                next_seen(halves_seen, half.leaf)
            };

            self.draw_a_half(half, who, of_it, whole, run, fit);
            start = of_it.end();

            if at + 1 < halves.len() {
                let thin = self.on.thin();
                let long = self.on.of(fit.parting_of_the_halves);
                let slot = run.within(whole).at(Segment {
                    start,
                    length: thin,
                });

                let parting = if run.is_upright {
                    slot.centered(long, thin)
                } else {
                    slot.centered(thin, long)
                };

                self.on.moving(Moving::Gliding {
                    who: Glider::Of(named(("parting", group_key, at))),
                    along: Along::Both,
                    rect: parting,
                    tint: Tint::solid(wear.line),
                    radius: 0.0,
                    is_held: is_adrift,
                });
                start += thin;
            }
        }
    }

    fn draw_a_half(
        &mut self,
        half: &Half<M>,
        who: u64,
        segment: Segment,
        whole: Rect,
        run: Run,
        fit: &Fit,
    ) {
        let wear = *self.on.wear;
        let around = run.within(whole);
        let slot = around.at(segment);
        let reach = run.within(self.view).at(segment);
        let radius = self.on.of(fit.round);

        let is_offered = self.look.takes_a_card == Some(half.leaf);
        let is_open = self.look.raised == Some(half.leaf) || is_offered;
        let is_pointed = !is_open && self.is_pointed(reach);
        let chosen = mixed(wear.raised, wear.accent, CHOSEN);

        let behind = match (is_open, is_pointed) {
            (true, _) => chosen,
            (false, true) => wear.lifted,
            (false, false) => wear.raised,
        };

        let outer = self.on.clip_within(slot);
        let lit = if is_offered { slot } else { whole };

        self.on
            .glow(("half", who), whole, wear.lifted, radius, is_pointed);
        self.on
            .glow(("open half", who), lit, chosen, radius, is_open);
        self.press(
            who,
            whole,
            wear.lifted,
            radius,
            is_pointed && self.look.held == Some(who),
        );
        self.on.clip_to(outer);

        self.call(who, || {
            let hints: Vec<&str> = half
                .parts
                .iter()
                .filter_map(hint_of)
                .map(|(hint, _)| said_and_chord(hint).0)
                .collect();

            Label::named(hints.join(", "))
        });
        self.target(who, reach, Deed::Raise(half.leaf), None);
        self.on.come(Coming {
            is_held: self.is_held_in_place(),
            ..Coming::from(Entrance::Of(who), (0.0, 0.0)).at((slot.x, slot.y))
        });

        let before = std::mem::replace(&mut self.behind, behind);
        let mut start = segment.start + self.on.of(fit.beside_a_half);
        let mut reached = segment.start;

        for (place, told) in half.parts.iter().enumerate() {
            let length = length_of(told, run.is_upright, fit, self.on.measure);
            let at = Segment { start, length };
            let carried = match told {
                Told::Carried(carried) => Some(&**carried),
                _ => None,
            };
            let is_in_the_hand = carried.is_some_and(|carried| {
                let who = who_of_what_is_carried(carried);

                self.look.shuffled.is_some_and(|(held, _)| held == who)
            });

            if is_in_the_hand {
                let wider = at.wider(self.on.of(fit.between_signs / 2.0));
                let slot = around.centered(wider, self.on.of(fit.line + fit.between_signs));

                self.draw_the_slot(slot, fit);
            } else {
                self.draw_what_is_told(told, around.at(at), run, fit);
            }

            start = at.end();

            let after = match half.parts.get(place + 1) {
                Some(next) => self.on.of(before_a(next, fit)),
                None => segment.end() - start,
            };
            let until = (start + after / 2.0).round();
            let is_last = place + 1 == half.parts.len();

            let sensed = Segment {
                start: reached,
                length: if is_last { segment.end() } else { until } - reached,
            };

            if let Some((text, wheeled)) = hint_of(told) {
                self.target(
                    carried.map_or_else(|| named((who, place)), who_of_what_is_carried),
                    run.within(self.view).at(sensed),
                    Deed::Raise(half.leaf),
                    None,
                );
                self.told(text);

                if let Some(target) = self.targets.last_mut() {
                    target.wheeled = wheeled;

                    if let Some(carried) = carried {
                        target.among = Some(among_the_icons(run, true));
                        target.shuffled = Some(carried.said.clone());
                    }
                }

                reached = sensed.end();
            }

            start += after;
        }

        if is_offered {
            let thin = self.on.of(2.0);

            self.on.border(slot, wear.accent_ink, radius, thin);
        }

        self.behind = before;
        self.on.entered();
        self.ring_in(who, slot, radius);
    }

    fn draw_what_is_told(&mut self, told: &Told<M>, slot: Rect, run: Run, fit: &Fit) {
        let wear = *self.on.wear;
        let behind = self.behind;

        match told {
            Told::Carried(carried) => self.draw_what_is_told(&carried.told, slot, run, fit),

            Told::Sign(sign, _) => {
                let ink = self.colour_of(sign.tone);
                let side = self.on.of(fit.line);
                let icon = if run.is_upright {
                    slot
                } else {
                    Rect {
                        width: side,
                        ..slot
                    }
                };

                self.on
                    .icon_within(icon.centered(side, side), fit.line, sign.icon, ink, behind);

                if !run.is_upright && !sign.text.is_empty() {
                    let left = icon.right() + self.on.of(BEFORE_A_SHARE);

                    self.on.left(
                        Rect {
                            x: left,
                            width: (slot.right() - left).max(0.0),
                            ..slot
                        },
                        &sign.text,
                        Ink::of(ink, behind),
                    );
                }
            }

            Told::Count { text, is_quiet } => {
                let tall = tall_of_a_count(self.on.measure);
                let (text, wide) = count_within(text, slot.width, self.on.measure);

                let pill = slot.centered(wide, tall);
                let (ground, ink) = if *is_quiet {
                    (wear.lifted, wear.faint)
                } else {
                    (mixed(wear.ground, wear.accent, CHOSEN), wear.accent_ink)
                };

                self.on.fill(pill, ground, tall / 2.0);
                self.on
                    .middle(pill, &text, Ink::of(ink, ground).small().bold());
            }

            Told::Lines(lines, _)
                if stand_in_a_row(lines, run.is_upright, fit, self.on.measure) =>
            {
                let mut right = slot.right();

                for ((line, tone), size) in lines.iter().zip(sizes_of(lines)) {
                    let is_bold = *tone == Tone::Plain;
                    let wide = steady_width(line, size, is_bold, self.on.measure);
                    let at = Rect {
                        x: right - wide,
                        width: wide,
                        ..slot
                    };
                    let ink = Ink {
                        size,
                        ..Ink::of(self.colour_of(*tone), behind)
                    };

                    self.on.right(at, line, ink.bold_if(is_bold));
                    right = at.x - self.on.of(BETWEEN_LINES_IN_A_ROW);
                }
            }

            Told::Lines(lines, _) => {
                let lines = lines_within(lines, run.is_upright, fit, self.on.measure);
                let sizes = sizes_of(&lines);
                let whole: f32 = sizes
                    .iter()
                    .map(|size| tall_of_a_line(*size, self.on.measure))
                    .sum();
                let mut top = (slot.y + (slot.height - whole) / 2.0).round();

                for ((line, tone), size) in lines.iter().zip(sizes) {
                    let height = tall_of_a_line(size, self.on.measure);
                    let row = Rect {
                        y: top,
                        height,
                        ..slot
                    };
                    let ink = Ink {
                        size,
                        ..Ink::of(self.colour_of(*tone), behind)
                    }
                    .bold_if(*tone == Tone::Plain);

                    if run.is_upright {
                        self.on.middle(row, line, ink);
                    } else {
                        self.on.right(row, line, ink);
                    }

                    top += height;
                }
            }
        }
    }

    pub(super) fn told(&mut self, text: &str) {
        if let Some(target) = self.targets.last_mut() {
            target.told = Some(text.to_owned());
        }
    }

    pub(super) fn ring_in(&mut self, who: u64, rect: Rect, radius: f32) {
        if self.look.is_led_by_keys && self.look.focused == Some(who) {
            self.on
                .ring(Glider::Ring, rect.inset(self.on.of(3.0)), radius);
        }
    }
}

pub const fn round_of_a_bar(thick: f32) -> f32 {
    match thick {
        ..40.0 => 10.0,
        ..56.0 => 12.0,
        _ => 14.0,
    }
}

pub fn tall_of<M>(dock: &Dock<M>, measure: &Measure) -> f32 {
    let fit = Fit::of(dock.thick);
    let is_upright = matches!(dock.edge, Edge::Left | Edge::Right);

    if !is_upright {
        return measure.of(fit.tile);
    }

    lengths(&dock.parts, &fit, is_upright, measure)
        .iter()
        .sum::<f32>()
        + gaps(&dock.parts, measure).iter().sum::<f32>()
}

fn laid<M>(dock: &Dock<M>, fit: &Fit, run: Run, measure: &Measure) -> Vec<Segment> {
    let mut lengths = lengths(&dock.parts, fit, run.is_upright, measure);
    let gaps = gaps(&dock.parts, measure);
    let room = run.length() - gaps.iter().sum::<f32>();
    let taken: f32 = lengths.iter().sum();
    let spaces = dock.parts.iter().filter(|part| is_a_space(part)).count();

    if taken > room {
        let programs: Vec<usize> = (0..dock.parts.len())
            .filter(|place| matches!(dock.parts[*place], Docked::Program(_)))
            .collect();
        let of_programs: f32 = programs.iter().map(|place| lengths[*place]).sum();
        let least = measure.of(SMALLEST_ICON.min(fit.icon) + 2.0 * BESIDE_AN_ICON);

        let most = longest_that_fits(
            programs.iter().map(|place| lengths[*place]).collect(),
            room - (taken - of_programs),
        )
        .max(least);

        for place in programs {
            lengths[place] = lengths[place].min(most);
        }
    } else if spaces > 0 {
        let each = (room - taken) / spaces as f32;

        for (length, part) in lengths.iter_mut().zip(&dock.parts) {
            if is_a_space(part) {
                *length += each;
            }
        }
    }

    let mut start = run.start();

    lengths
        .into_iter()
        .zip(gaps.into_iter().chain([0.0]))
        .map(|(length, gap)| {
            let from = start.round();

            start += length;

            let segment = Segment {
                start: from,
                length: start.round() - from,
            };

            start += gap;
            segment
        })
        .collect()
}

const fn is_a_space<M>(part: &Docked<M>) -> bool {
    match part {
        Docked::Space => true,
        Docked::Block(block) => block.is_a_space,
        _ => false,
    }
}

fn longest_that_fits(mut lengths: Vec<f32>, room: f32) -> f32 {
    lengths.sort_by(f32::total_cmp);

    let mut left = room;
    let count = lengths.len();

    for (place, length) in lengths.iter().enumerate() {
        let each = left / (count - place) as f32;

        if *length > each {
            return each.floor();
        }

        left -= length;
    }

    f32::MAX
}

fn gaps<M>(parts: &[Docked<M>], measure: &Measure) -> Vec<f32> {
    parts
        .windows(2)
        .map(|pair| {
            measure.of(match pair {
                [Docked::Space, _] | [_, Docked::Space] => 0.0,
                [_, Docked::Halves(_)] | [Docked::Halves(_), _] => BEFORE_THE_HALVES,
                _ => BETWEEN,
            })
        })
        .collect()
}

fn lengths<M>(parts: &[Docked<M>], fit: &Fit, is_upright: bool, measure: &Measure) -> Vec<f32> {
    parts
        .iter()
        .map(|part| match part {
            Docked::Space => 0.0,
            Docked::Knob(_) => measure.of(fit.tile),
            Docked::Desks(all) => length_of_the_desks(all.len(), is_upright, fit, measure),
            Docked::Parting => measure.of(1.0).max(1.0) + 2.0 * measure.of(AROUND_A_PARTING),
            Docked::Program(tile) => length_of_a_program(tile, is_upright, fit, measure),
            Docked::Small(small) => length_of_a_small(small, is_upright, fit, measure),

            Docked::Music(music) => {
                measure.of(AROUND_THE_MUSIC + COVER + 2.0 * BETWEEN)
                    + measure.of(BUTTON) * music.buttons.len() as f32
            }

            Docked::Block(block) => {
                let inner: f32 = lengths(&block.inner, fit, is_upright, measure)
                    .into_iter()
                    .chain(gaps(&block.inner, measure))
                    .sum();

                (inner + 2.0 * measure.of(AROUND_A_BLOCK))
                    .round()
                    .max(measure.of(fit.tile))
            }

            Docked::Halves(halves) => {
                let thin = measure.of(1.0).max(1.0);
                let of_halves: f32 = halves
                    .iter()
                    .map(|half| length_of_a_half(half, is_upright, fit, measure))
                    .sum();

                of_halves + thin * halves.len().saturating_sub(1) as f32
            }
        })
        .collect()
}

fn length_of_a_small<M>(small: &Small<M>, is_upright: bool, fit: &Fit, measure: &Measure) -> f32 {
    let text = &small.sign.text;

    if is_upright || text.is_empty() || is_of_letters(&small.sign) {
        return measure.of(fit.small);
    }

    measure.of(fit.small + AFTER_A_SMALL_TEXT) + steady_width(text, Size::Small, false, measure)
}

fn is_of_letters<M>(sign: &Sign<M>) -> bool {
    sign.icon == Icon::Blank && sign.picture.is_none() && !sign.text.is_empty()
}

fn length_of_a_program<M>(tile: &Tile<M>, is_upright: bool, fit: &Fit, measure: &Measure) -> f32 {
    const NARROWEST: f32 = 128.0;
    const WIDEST: f32 = 200.0;

    if is_upright || !tile.shows_its_name {
        return measure.of(fit.tile);
    }

    let count = tile.windows.len();
    let chip = if count > 1 {
        wide_of_a_chip(&count.to_string(), measure) + measure.of(BESIDE_A_NAME)
    } else {
        0.0
    };
    let around = measure.of(BEFORE_AN_ICON + ICON_BESIDE_A_NAME + BESIDE_A_NAME + AFTER_A_NAME);

    (around + measure.width_of(&tile.name).ceil() + chip)
        .clamp(measure.of(NARROWEST), measure.of(WIDEST))
}

fn has_its_name<M>(tile: &Tile<M>, length: f32, run: Run, fit: &Fit, measure: &Measure) -> bool {
    const ROOM_FOR_LETTERS: f32 = 24.0;
    const LETTERS: f32 = 3.0;

    let letters = measure
        .of(ROOM_FOR_LETTERS)
        .max(measure.plain.width * LETTERS);

    !run.is_upright && tile.shows_its_name && length >= measure.of(fit.tile) + letters
}

fn length_of_the_desks(count: usize, is_upright: bool, fit: &Fit, measure: &Measure) -> f32 {
    let (around, between) = around_the_desks(is_upright, fit);
    let (along, beside_one_another) = if is_upright {
        (TALL_DESK, desks_beside_one_another(fit, measure))
    } else {
        (fit.desk, 1)
    };
    let rows = count.div_ceil(beside_one_another);

    measure.of(along) * rows as f32
        + measure.of(between) * rows.saturating_sub(1) as f32
        + 2.0 * measure.of(around)
}

fn desks_beside_one_another(fit: &Fit, measure: &Measure) -> usize {
    const MOST: usize = 2;

    let (around, between) = around_the_desks(true, fit);

    let cell = measure
        .of((fit.tile - 2.0 * around - between) / 2.0)
        .floor();

    if measure.width_as(Size::Small, true, "0") < cell {
        MOST
    } else {
        1
    }
}

const fn around_the_desks(is_upright: bool, fit: &Fit) -> (f32, f32) {
    if is_upright || fit.tile < 32.0 {
        (2.0, 2.0)
    } else {
        (4.0, 4.0)
    }
}

fn desks_in(pill: Rect, count: usize, run: Run, fit: &Fit, measure: &Measure) -> Vec<Rect> {
    let (around, between) = around_the_desks(run.is_upright, fit);

    let (around, between) = (measure.of(around), measure.of(between));

    if !run.is_upright {
        let side = measure.of(fit.desk);

        return (0..count)
            .map(|place| {
                let left = pill.x + around + (side + between) * place as f32;

                Rect::new(left, pill.y, side, pill.height).centered(side, side)
            })
            .collect();
    }

    let beside_one_another = desks_beside_one_another(fit, measure);
    let taken = 2.0 * around + between * (beside_one_another - 1) as f32;

    let wide = ((pill.width - taken) / beside_one_another as f32).floor();
    let tall = measure.of(TALL_DESK);

    (0..count)
        .map(|place| {
            let (row, column) = (place / beside_one_another, place % beside_one_another);

            Rect::new(
                pill.x + around + (wide + between) * column as f32,
                pill.y + around + (tall + between) * row as f32,
                wide,
                tall,
            )
        })
        .collect()
}

fn length_of_a_half<M>(half: &Half<M>, is_upright: bool, fit: &Fit, measure: &Measure) -> f32 {
    let between: f32 = half
        .parts
        .iter()
        .skip(1)
        .map(|told| measure.of(before_a(told, fit)))
        .sum();
    let of_parts: f32 = half
        .parts
        .iter()
        .map(|told| length_of(told, is_upright, fit, measure))
        .sum();

    of_parts + between + 2.0 * measure.of(fit.beside_a_half)
}

fn marks_in(
    slot: Rect,
    edge: Edge,
    lengths: [f32; 2],
    count: usize,
    (thick, apart, under): (f32, f32, f32),
) -> [Rect; 2] {
    let [first, other] = lengths;

    let whole = if count > 1 {
        first + apart + other
    } else {
        first
    };

    let is_upright = matches!(edge, Edge::Left | Edge::Right);
    let start = if is_upright {
        (slot.y + (slot.height - whole) / 2.0).round()
    } else {
        (slot.x + (slot.width - whole) / 2.0).round()
    };

    [(start, first), (start + first + apart, other)].map(|(start, length)| match edge {
        Edge::Left => Rect::new(slot.x + under, start, thick, length),
        Edge::Right => Rect::new(slot.right() - under - thick, start, thick, length),
        Edge::Top | Edge::Bottom => Rect::new(start, slot.bottom() - under - thick, length, thick),
    })
}

const fn before_a<M>(told: &Told<M>, fit: &Fit) -> f32 {
    match told {
        Told::Carried(_) => fit.between_signs,
        Told::Count { .. } => BETWEEN,
        Told::Sign(..) | Told::Lines(..) => fit.between_signs,
    }
}

fn length_of<M>(told: &Told<M>, is_upright: bool, fit: &Fit, measure: &Measure) -> f32 {
    match told {
        Told::Carried(carried) => length_of(&carried.told, is_upright, fit, measure),
        Told::Sign(sign, _) if is_upright || sign.text.is_empty() => measure.of(fit.line),

        Told::Sign(sign, _) => {
            measure.of(fit.line)
                + measure.of(BEFORE_A_SHARE)
                + steady_width(&sign.text, Size::Plain, false, measure)
        }

        Told::Count { .. } if is_upright => tall_of_a_count(measure),
        Told::Count { text, .. } => wide_of_a_count(text, measure),

        Told::Lines(lines, _) if is_upright => {
            sizes_of(&lines_within(lines, is_upright, fit, measure))
                .into_iter()
                .map(|size| tall_of_a_line(size, measure))
                .sum()
        }

        Told::Lines(lines, _) => {
            let widths = lines
                .iter()
                .zip(sizes_of(lines))
                .map(|((line, tone), size)| {
                    steady_width(line, size, *tone == Tone::Plain, measure)
                });

            if stand_in_a_row(lines, is_upright, fit, measure) {
                let between = measure.of(BETWEEN_LINES_IN_A_ROW);

                widths.sum::<f32>() + between * lines.len().saturating_sub(1) as f32
            } else {
                widths.fold(0.0, f32::max)
            }
        }
    }
}

fn hint_of<M>(told: &Told<M>) -> Option<(&str, Option<Turned<M, i32>>)> {
    match told {
        Told::Carried(carried) => hint_of(&carried.told),
        Told::Sign(sign, hint) => Some((hint, sign.wheeled.clone())),
        Told::Lines(_, hint) => Some((hint, None)),
        Told::Count { .. } => None,
    }
}

fn stand_in_a_row(
    lines: &[(String, Tone)],
    is_upright: bool,
    fit: &Fit,
    measure: &Measure,
) -> bool {
    let tall: f32 = sizes_of(lines)
        .into_iter()
        .map(|size| tall_of_a_line(size, measure))
        .sum();

    !is_upright && lines.len() > 1 && tall > measure.of(fit.tile + 2.0 * AROUND)
}

fn lines_within(
    lines: &[(String, Tone)],
    is_upright: bool,
    fit: &Fit,
    measure: &Measure,
) -> Vec<(String, Tone)> {
    if !is_upright {
        return lines.to_vec();
    }

    lines
        .iter()
        .zip(sizes_of(lines))
        .enumerate()
        .flat_map(|(place, ((line, tone), size))| {
            let fits = |line: &str| {
                steady_width(line, size, *tone == Tone::Plain, measure) <= measure.of(fit.tile)
            };

            let parted = parted_to_fit(line, fits);
            let is_shown = place == 0 || parted.iter().all(|line| fits(line));

            parted
                .into_iter()
                .filter(move |_| is_shown)
                .map(|line| (line, *tone))
        })
        .collect()
}

fn parted_to_fit(line: &str, fits: impl Fn(&str) -> bool) -> Vec<String> {
    const PARTS_AT: [char; 2] = [':', ' '];

    let mut parted: Vec<String> = Vec::new();
    let mut row = String::new();

    for part in line.split_inclusive(PARTS_AT) {
        let longer = format!("{row}{part}");

        if row.is_empty() || fits(longer.trim_end_matches(PARTS_AT)) {
            row = longer;
        } else {
            parted.push(row.trim_end_matches(PARTS_AT).to_owned());
            row = part.to_owned();
        }
    }

    parted.push(row.trim_end_matches(PARTS_AT).to_owned());
    parted
}

fn sizes_of(lines: &[(String, Tone)]) -> Vec<Size> {
    lines
        .iter()
        .map(|(_, tone)| match tone {
            Tone::Plain => Size::Plain,
            _ => Size::Small,
        })
        .collect()
}

fn tall_of_a_line(size: Size, measure: &Measure) -> f32 {
    measure.letters(size).height.ceil()
}

fn steady_width(text: &str, size: Size, is_bold: bool, measure: &Measure) -> f32 {
    let steady: String = text
        .chars()
        .map(|letter| if letter.is_ascii_digit() { '0' } else { letter })
        .collect();

    measure
        .width_as(size, is_bold, &steady)
        .max(measure.width_as(size, is_bold, text))
        .ceil()
}

fn wide_of_a_chip(count: &str, measure: &Measure) -> f32 {
    measure.width_in(Size::Small, count).ceil() + 2.0 * measure.of(BESIDE_A_CHIP)
}

fn wide_of_a_count(count: &str, measure: &Measure) -> f32 {
    let text = measure.width_as(Size::Small, true, count).ceil();

    (text + 2.0 * measure.of(BESIDE_A_COUNT)).max(tall_of_a_count(measure))
}

fn tall_of_a_count(measure: &Measure) -> f32 {
    const AROUND_THE_FIGURES: f32 = 7.0;

    let figures = measure.letters(Size::Small).capital.round();

    measure
        .of(COUNT)
        .max(figures + measure.of(AROUND_THE_FIGURES).round())
}

fn count_within(count: &str, room: f32, measure: &Measure) -> (String, f32) {
    const LEAST_BESIDE: f32 = 2.0;

    let wide = wide_of_a_count(count, measure).min(room);
    let text = measure.width_as(Size::Small, true, count);

    if text + 2.0 * measure.of(LEAST_BESIDE) <= room {
        return (count.to_owned(), wide);
    }

    (count.trim_end_matches('+').to_owned(), wide)
}

fn who_of<M>(tile: &Tile<M>) -> u64 {
    shuffled(&tile.key)
}

fn who_of_a_small<M>(small: &Small<M>) -> u64 {
    named(("small", &small.key))
}

fn who_of_the_music<M>(music: &Music<M>) -> u64 {
    named(("music", music.leaf))
}

fn who_of_what_is_carried<M>(carried: &CarriedSign<M>) -> u64 {
    named(("carried", &carried.key))
}

fn next_seen<K: Eq + Copy + std::hash::Hash>(seen: &mut Vec<(K, usize)>, key: K) -> u64 {
    let ordinal = match seen.iter_mut().find(|(known, _)| *known == key) {
        Some((_, count)) => {
            let ordinal = *count;

            *count += 1;
            ordinal
        }

        None => {
            seen.push((key, 1));
            0
        }
    };

    named(("half", key, ordinal))
}

fn carried_in<M>(halves: &[Half<M>]) -> impl Iterator<Item = &CarriedSign<M>> {
    halves
        .iter()
        .flat_map(|half| &half.parts)
        .filter_map(|told| match told {
            Told::Carried(carried) => Some(&**carried),
            _ => None,
        })
}

fn among_the_icons(run: Run, is_apart: bool) -> Among {
    Among {
        group: named(THE_ICONS),
        is_upright: run.is_upright,
        is_brought: is_apart,
    }
}

#[cfg(test)]
mod tests {
    use vde_core::Edge;
    use vde_widgets::{Icon, Measure, Rect};

    use super::{AROUND, Fit, Run, Segment, laid, parted_to_fit, round_of_a_bar};
    use crate::dock::{Dock, Docked, Knob, Tile};

    fn program(name: &str, shows_its_name: bool) -> Docked<()> {
        Docked::Program(Box::new(Tile {
            key: name.to_owned(),
            name: name.to_owned(),
            shows_its_name,
            icon: Icon::Window,
            picture: None,
            windows: Vec::new(),
            is_chosen: false,
            is_put_away: false,
            is_beginning: false,
            asks_to_be_seen: false,
            is_hung: false,
            count: None,
            percent: None,
            means: None,
            another: None,
            menu: None,
            shuffled: None,
            peek: None,
        }))
    }

    fn dock(parts: Vec<Docked<()>>) -> Dock<()> {
        Dock {
            thick: 48.0,
            edge: Edge::Bottom,
            parts,
        }
    }

    fn laid_in(dock: &Dock<()>, width: f32) -> Vec<Segment> {
        let run = Run {
            is_upright: false,
            room: Rect::new(4.0, 4.0, width, 40.0),
        };

        laid(
            dock,
            &Fit::of(dock.thick),
            run,
            &Measure::like(1.0, 8.0, 17.0),
        )
    }

    #[test]
    fn an_icon_has_as_much_room_on_every_side_and_corners_follow_one_another() {
        for thick in (32..=96_u8).step_by(4).map(f32::from) {
            let fit = Fit::of(thick);

            assert!(fit.icon < fit.tile);
            assert!(fit.small <= fit.tile);

            for side in [fit.icon, fit.line] {
                assert!((fit.tile - side) % 2.0 == 0.0);
                assert!((fit.small - fit.line) % 2.0 == 0.0);
            }

            assert!((fit.round + AROUND - round_of_a_bar(thick)).abs() < f32::EPSILON);
        }
    }

    #[test]
    fn a_clock_too_wide_for_an_upright_bar_goes_on_in_the_next_line() {
        let within = |most: usize| move |line: &str| line.len() <= most;

        assert_eq!(parted_to_fit("10:42", within(5)), ["10:42"]);
        assert_eq!(parted_to_fit("10:42", within(4)), ["10", "42"]);
        assert_eq!(parted_to_fit("10:42 PM", within(5)), ["10:42", "PM"]);
        assert_eq!(parted_to_fit("Wed 14 Mar", within(6)), ["Wed 14", "Mar"]);
        assert_eq!(parted_to_fit("September", within(4)), ["September"]);
    }

    #[test]
    fn very_many_programs_get_smaller_so_that_the_clock_stays_on_the_bar() {
        let knob = || {
            Docked::Knob(Knob {
                icon: Icon::Start,
                told: String::new(),
                leaf: "one",
            })
        };
        let parts = (0..22)
            .map(|place| program(&place.to_string(), false))
            .chain([Docked::Space, knob()])
            .collect();
        let all = laid_in(&dock(parts), 560.0);
        let fit = Fit::of(48.0);

        assert!(all.last().unwrap().end() <= 564.0);
        assert!(
            all[..22]
                .iter()
                .all(|segment| fit.icon_in(segment.length) < segment.length)
        );
        assert_eq!(fit.icon_in(fit.tile), fit.icon);
        assert_eq!(fit.icon_in(23.0), 20.0);
        assert_eq!(fit.icon_in(18.0), 16.0);
    }

    #[test]
    fn what_comes_after_the_space_ends_where_the_bar_does() {
        let knob = |leaf| {
            Docked::Knob(Knob {
                icon: Icon::Start,
                told: String::new(),
                leaf,
            })
        };
        let all = laid_in(
            &dock(vec![
                knob("one"),
                program("a", false),
                Docked::Space,
                knob("two"),
            ]),
            1000.0,
        );

        assert_eq!((all[0].start, all[0].length), (4.0, 40.0));
        assert_eq!((all[1].start, all[1].length), (48.0, 40.0));
        assert_eq!((all[3].start, all[3].end()), (964.0, 1004.0));
    }

    #[test]
    fn what_stands_at_an_end_of_the_bar_is_pressed_in_the_very_corner() {
        let run = Run {
            is_upright: false,
            room: Rect::new(4.0, 4.0, 992.0, 40.0),
        };
        let view = Rect::new(0.0, 0.0, 1000.0, 48.0);

        let reach = |start, length| {
            let all = Segment { start, length }.reaching(run, view, 2.0);

            (all.start, all.end())
        };

        assert_eq!(reach(4.0, 40.0), (0.0, 46.0));
        assert_eq!(reach(48.0, 40.0), (46.0, 90.0));
        assert_eq!(reach(956.0, 40.0), (954.0, 1000.0));
    }

    #[test]
    fn names_make_room_for_one_another_before_anything_leaves_the_bar() {
        let all = |count: usize, width| {
            let long = "a very long name of a window that goes on and on";
            let parts = (0..count).map(|_| program(long, true)).collect();

            laid_in(&dock(parts), width)
        };

        assert!(all(3, 1000.0).iter().all(|one| one.length == 200.0));

        let squeezed = all(10, 1000.0);

        assert!(squeezed.last().unwrap().end() <= 1004.0);
        assert!(squeezed.iter().all(|one| one.length > 90.0));
    }
}
