mod cells;
mod model;
mod program;

use vde_core::{Edge, Rgb};
use vde_widgets::{Coming, Entrance, Glider, Icon, Measure, Rect, Size, mixed, named};

pub use self::model::tall_of_a_model;
use self::{
    cells::{
        carried_in, length_of, length_of_a_half, length_of_a_small, length_of_the_desks,
        length_of_the_music, length_of_what_runs, who_of_a_small, who_of_the_music,
        who_of_what_is_carried,
    },
    program::{length_of_a_program, who_of},
};
use super::{Among, Deed, Pen, areas::who_of_an_area, shuffled};
use crate::{
    dock::{Block, CarriedSign, Dock, Docked, Knob, Music, Ordered, Small, THE_ICONS, Tile},
    element::Sign,
};

pub const AROUND: f32 = 4.0;
const BETWEEN: f32 = 2.0;
const AROUND_A_PARTING: f32 = 6.0;
const COUNT: f32 = 18.0;
const HOVER: f32 = 0.07;
const PRESS: f32 = 0.13;
const LIT: f32 = 0.09;
const CHOSEN: f32 = 0.2;
const QUIETER: f32 = 0.82;
const SMALLEST_ICON: f32 = 16.0;
const BESIDE_AN_ICON: f32 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Fit {
    tile: f32,
    icon: f32,
    start: f32,
    sign: f32,
    small: f32,
    round: f32,
    cell: f32,
    between_signs: f32,
    parting: f32,
    map: (f32, f32),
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Space,
    Small,
    Another,
}

enum InTheHand<'a, M> {
    Program(&'a Tile<M>),
    Small(&'a Small<M>),
    Music(&'a Music<M>),
    Told(&'a CarriedSign<M>),
    Block(&'a Block<M>),
}

impl Fit {
    const fn of(thick: f32) -> Self {
        let tile = thick - 2.0 * AROUND;
        let is_large = thick >= 56.0;
        let (sign, between_signs) = if is_large { (20.0, 16.0) } else { (16.0, 14.0) };

        Self {
            tile,
            icon: match tile {
                ..26.0 => 16.0,
                ..34.0 => 20.0,
                ..48.0 => 24.0,
                ..64.0 => 32.0,
                ..80.0 => 40.0,
                _ => 48.0,
            },
            start: if is_large { 24.0 } else { 18.0 },
            sign,
            small: sign + between_signs,
            round: round_of_a_bar(thick) - AROUND,
            cell: if is_large { 11.0 } else { 9.0 },
            between_signs,
            parting: if thick < 40.0 {
                16.0
            } else if is_large {
                24.0
            } else {
                20.0
            },
            map: if is_large { (44.0, 28.0) } else { (36.0, 23.0) },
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

        for (part, segment) in dock.parts.iter().zip(laid) {
            let held = self.held_of(part);

            match (part, &held) {
                (Docked::Block(block), held) => {
                    self.draw_a_block(block, segment, held.is_some(), dock.edge, run, &fit);
                }

                (Docked::Half(half), _) => self.draw_a_half(half, segment, run, &fit),
                (_, Some(_)) => self.draw_the_slot(run.at(segment), &fit),
                (part, None) => self.draw_a_part(part, segment, dock.edge, run, &fit),
            }

            if let Some((held, at)) = held {
                in_the_hand = Some((held, at, segment));
            }
        }

        if let Some((part, at, segment)) = in_the_hand {
            self.draw_in_the_hand(part, at, segment, dock.edge, run, &fit);
        }
    }

    fn held_of<'a>(&self, part: &'a Docked<M>) -> Option<(InTheHand<'a, M>, (f32, f32))> {
        let (held, at) = self.look.shuffled?;

        let in_the_hand = match part {
            Docked::Program(tile) if who_of(tile) == held => InTheHand::Program(tile),

            Docked::Small(small)
                if who_of_a_small(small) == held
                    && matches!(small.order, Some(Ordered::Taken(_) | Ordered::Apart(_))) =>
            {
                InTheHand::Small(small)
            }

            Docked::Block(block) if who_of_an_area(&block.key) == held => InTheHand::Block(block),

            Docked::Music(music) if who_of_the_music(music) == held && music.carried.is_some() => {
                InTheHand::Music(music)
            }

            Docked::Half(half) => InTheHand::Told(
                carried_in(half).find(|carried| who_of_what_is_carried(carried) == held)?,
            ),

            _ => return None,
        };

        Some((in_the_hand, at))
    }

    fn draw_a_part(&mut self, part: &Docked<M>, segment: Segment, edge: Edge, run: Run, fit: &Fit) {
        match part {
            Docked::Knob(knob) => self.draw_a_knob(knob, segment, run, fit),
            Docked::Desks(desks) => self.draw_the_desks(desks, segment, run, fit),
            Docked::Parting => self.draw_a_parting(segment, run, fit),
            Docked::Program(tile) => self.draw_a_program(tile, segment, edge, run, fit),
            Docked::Small(small) => self.draw_a_small(small, segment, run, fit),
            Docked::Music(music) => self.draw_the_music(music, segment, run, fit),
            Docked::Running(running) => self.draw_what_runs(running, segment, run, fit),
            Docked::Half(half) => self.draw_a_half(half, segment, run, fit),
            Docked::Space | Docked::Block(_) => {}
        }
    }

    fn draw_a_block(
        &mut self,
        block: &Block<M>,
        segment: Segment,
        is_held: bool,
        edge: Edge,
        run: Run,
        fit: &Fit,
    ) {
        const AROUND_WHAT_IS_CHOSEN: f32 = 0.12;
        const A_LINE: f32 = 1.5;

        let wear = *self.on.wear;
        let who = who_of_an_area(&block.key);
        let (slot, radius) = (run.at(segment), self.on.of(fit.round));
        let is_pointed = self.is_pointed(slot);

        self.come_along(&block.key, slot, run);

        if is_held || block.is_coming {
            self.draw_the_slot(slot, fit);
        } else {
            let ground = self.behind;
            let chosen = mixed(ground, wear.accent, AROUND_WHAT_IS_CHOSEN);
            let over = mixed(ground, wear.text, HOVER);

            self.on.glow(("block", who), slot, over, radius, is_pointed);

            if block.is_chosen {
                self.on.fill(slot, chosen, radius);
                self.behind = chosen;
            }

            self.draw_what_is_in(block, segment, edge, run, fit);
            self.behind = ground;

            if block.is_chosen {
                let thick = self.on.of(A_LINE).max(1.0);

                self.on.border(slot, wear.accent, radius, thick);
            }
        }

        self.target(who, slot, Deed::Say(block.pressed.clone()), None);
        self.told(&block.name);

        if let Some(target) = self.targets.last_mut() {
            target.shuffled = Some(block.carried.clone());
            target.among = Some(Among {
                group: named(block.group),
                is_upright: run.is_upright,
                is_in_a_grid: false,
                is_brought: false,
                stands_among: block.stands_among.map(named),
                leaves: Some(run.room),
            });
        }

        self.note_the_area(who, &block.key, slot);
        self.ring_in(who, slot, radius);
        self.on.entered();
    }

    fn draw_what_is_in(
        &mut self,
        block: &Block<M>,
        segment: Segment,
        edge: Edge,
        run: Run,
        fit: &Fit,
    ) {
        if block.is_a_space {
            self.draw_a_space(segment, run, fit);
            return;
        }

        let lengths = lengths(&block.inner, fit, run.is_upright, self.on.measure);
        let gaps = gaps(&block.inner, fit, self.on.measure);

        let whole = lengths.iter().chain(&gaps).sum::<f32>();

        let (targets, cards, marks) = (self.targets.len(), self.cards.len(), self.marks.len());
        let areas = self.areas.len();
        let outer = std::mem::replace(&mut self.is_in_a_block, true);
        let beside = ((segment.length - whole) / 2.0).max(0.0);
        let mut start = (segment.start + beside).round();

        for (at, (part, length)) in block.inner.iter().zip(lengths).enumerate() {
            let length = length.min(segment.length);

            self.draw_a_part(part, Segment { start, length }, edge, run, fit);
            start += length + gaps.get(at).copied().unwrap_or(0.0);
        }

        self.is_in_a_block = outer;
        self.targets.truncate(targets);
        self.cards.truncate(cards);
        self.marks.truncate(marks);
        self.areas.truncate(areas);
    }

    fn draw_a_space(&mut self, segment: Segment, run: Run, fit: &Fit) {
        const TINTED: f32 = 0.04;

        let wear = *self.on.wear;
        let slot = run.at(segment);
        let ground = mixed(self.behind, wear.text, TINTED);
        let icon = if run.is_upright {
            Icon::UpAndDown
        } else {
            Icon::Exchange
        };

        self.on.fill(slot, ground, self.on.of(fit.round));
        self.on
            .icon_within(slot, fit.sign, icon, wear.faint, ground);
    }

    fn reach(&self, segment: Segment, run: Run) -> Rect {
        run.within(self.view)
            .at(segment.reaching(run, self.view, self.on.of(BETWEEN) / 2.0))
    }

    const fn is_held_in_place(&self) -> bool {
        self.look.is_adrift || self.is_in_a_block
    }

    fn comes_from(&self, key: &str, slot: Rect, run: Run) -> Coming {
        const FROM_BELOW: f32 = 8.0;

        let from = if run.is_upright {
            0.0
        } else {
            self.on.of(FROM_BELOW)
        };
        let coming = Coming::from(Entrance::Of(named(("docked", key))), (0.0, from));

        Coming {
            is_held: self.is_held_in_place(),
            ..coming.at((slot.x, slot.y - self.lies_from))
        }
    }

    fn come_along(&mut self, key: &str, slot: Rect, run: Run) {
        let coming = self.comes_from(key, slot, run);

        self.on.come(coming);
    }

    fn light_a_cell(&mut self, who: u64, rect: Rect, reach: Rect, is_open: bool, fit: &Fit) -> Rgb {
        let wear = *self.on.wear;
        let radius = self.on.of(fit.round);
        let is_pointed = self.is_pointed(reach) || self.is_marked(who);
        let rest = self.behind;

        let (open, over) = (mixed(rest, wear.text, LIT), mixed(rest, wear.text, HOVER));

        self.on
            .glow(("over a cell", who), rect, over, radius, is_pointed);
        self.on
            .glow(("open cell", who), rect, open, radius, is_open);
        self.press(
            who,
            rect,
            (rest, over),
            radius,
            is_pointed && self.look.held == Some(who),
        );
        self.outline_if_marked(who, rect, radius);

        match (is_open, is_pointed) {
            (true, _) => open,
            (false, true) => over,
            (false, false) => rest,
        }
    }

    fn draw_a_knob(&mut self, knob: &Knob<M>, segment: Segment, run: Run, fit: &Fit) {
        const DIPS_BY: f32 = 2.0;

        let wear = *self.on.wear;
        let who = named(("knob", knob.leaf));
        let (tile, reach) = (run.at(segment), self.reach(segment, run));

        let is_open = self.look.raised == Some(knob.leaf);
        let is_held = self.is_pointed(reach) && self.look.held == Some(who);
        let behind = self.light_a_cell(who, tile, reach, is_open, fit);

        let ink = if is_open { wear.accent_ink } else { wear.text };
        let side = if is_held {
            fit.start - DIPS_BY
        } else {
            fit.start
        };

        self.on.icon_within(tile, side, knob.icon, ink, behind);
        self.target(who, reach, Deed::Raise(knob.leaf), knob.menu.clone());
        self.told(&knob.told);
        self.ring_in(who, tile, self.on.of(fit.round));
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

    fn draw_the_slot(&mut self, slot: Rect, fit: &Fit) {
        const TINTED: f32 = 0.1;
        const OF_THE_EDGE: f32 = 0.6;

        let wear = *self.on.wear;
        let (radius, thin) = (self.on.of(fit.round), self.on.thin());
        let ground = mixed(self.behind, wear.accent, TINTED);

        self.on.fill(slot, ground, radius);
        self.on.border(
            slot,
            mixed(ground, wear.accent_ink, OF_THE_EDGE),
            radius,
            thin,
        );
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
        let (segment, half) = match &part {
            InTheHand::Told(carried) => {
                let length = length_of(&carried.told, run.is_upright, fit, self.on.measure);
                let of_it = Segment { length, ..segment };

                (of_it.wider(self.on.of(fit.between_signs / 2.0)), 0.0)
            }

            InTheHand::Block(_) => (segment, 0.0),
            _ => (segment, self.on.of(BETWEEN) / 2.0),
        };
        let start = if run.is_upright { y } else { x } + half;
        let most = (run.whole().end() - segment.length).max(run.start());

        let held = Segment {
            start: start.clamp(run.start(), most),
            ..segment
        };
        let raised = self.on.wear.raised;
        let behind = std::mem::replace(&mut self.behind, raised);

        self.on.card(run.at(held), raised, self.on.of(fit.round));

        match part {
            InTheHand::Program(tile) => self.draw_what_a_program_is(tile, held, edge, run, fit),
            InTheHand::Small(small) => self.draw_what_a_small_is(small, held, run, fit),
            InTheHand::Music(music) => self.draw_what_the_music_is(music, held, run, fit),

            InTheHand::Told(CarriedSign { told, .. }) => {
                let within = held.wider(-self.on.of(fit.between_signs / 2.0));

                self.draw_what_is_told(told, run.at(within), run, fit);
            }

            InTheHand::Block(block) => self.draw_what_is_in(block, held, edge, run, fit),
        }

        self.behind = behind;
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

    if is_upright {
        length_of_all(dock, measure)
    } else {
        measure.of(fit.tile)
    }
}

fn length_of_all<M>(dock: &Dock<M>, measure: &Measure) -> f32 {
    let fit = Fit::of(dock.thick);
    let is_upright = matches!(dock.edge, Edge::Left | Edge::Right);

    lengths(&dock.parts, &fit, is_upright, measure)
        .iter()
        .sum::<f32>()
        + gaps(&dock.parts, &fit, measure).iter().sum::<f32>()
}

fn laid<M>(dock: &Dock<M>, fit: &Fit, run: Run, measure: &Measure) -> Vec<Segment> {
    let mut lengths = lengths(&dock.parts, fit, run.is_upright, measure);
    let gaps = gaps(&dock.parts, fit, measure);
    let room = run.length() - gaps.iter().sum::<f32>();
    let taken: f32 = lengths.iter().sum();
    let spaces = dock.parts.iter().filter(|part| is_a_space(part)).count();

    if taken > room {
        let programs: Vec<usize> = (0..dock.parts.len())
            .filter(|place| is_a_program(&dock.parts[*place]))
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

fn is_a_program<M>(part: &Docked<M>) -> bool {
    match part {
        Docked::Program(_) => true,
        Docked::Block(block) => matches!(block.inner.as_slice(), [Docked::Program(_)]),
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

fn ends_of<M>(part: &Docked<M>) -> (End, End) {
    match part {
        Docked::Space => (End::Space, End::Space),
        Docked::Small(_) => (End::Small, End::Small),

        Docked::Block(block) => match (block.inner.first(), block.inner.last()) {
            (Some(first), Some(last)) => (ends_of(first).0, ends_of(last).1),
            _ => (End::Space, End::Space),
        },

        _ => (End::Another, End::Another),
    }
}

fn gaps<M>(parts: &[Docked<M>], fit: &Fit, measure: &Measure) -> Vec<f32> {
    let beside_a_small_one = BETWEEN + fit.cell - fit.between_signs / 2.0;

    parts
        .windows(2)
        .map(|pair| {
            let (before, after) = (ends_of(&pair[0]).1, ends_of(&pair[1]).0);

            measure.of(match (before, after) {
                (End::Space, _) | (_, End::Space) | (End::Small, End::Small) => 0.0,

                (End::Small, _) | (_, End::Small) => beside_a_small_one,
                (End::Another, End::Another) => BETWEEN,
            })
        })
        .collect()
}

fn lengths<M>(parts: &[Docked<M>], fit: &Fit, is_upright: bool, measure: &Measure) -> Vec<f32> {
    const LEAST_OF_A_SPACE: f32 = 32.0;

    parts
        .iter()
        .map(|part| match part {
            Docked::Space => 0.0,
            Docked::Knob(_) => measure.of(fit.tile),
            Docked::Desks(desks) => length_of_the_desks(desks, is_upright, fit, measure),
            Docked::Parting => measure.of(1.0).max(1.0) + 2.0 * measure.of(AROUND_A_PARTING),
            Docked::Program(tile) => length_of_a_program(tile, is_upright, fit, measure),
            Docked::Small(small) => length_of_a_small(small, is_upright, fit, measure),
            Docked::Music(music) => length_of_the_music(music, is_upright, fit, measure),
            Docked::Running(running) => length_of_what_runs(running, is_upright, fit, measure),
            Docked::Half(half) => length_of_a_half(half, is_upright, fit, measure),
            Docked::Block(block) if block.is_a_space => measure.of(LEAST_OF_A_SPACE),

            Docked::Block(block) => lengths(&block.inner, fit, is_upright, measure)
                .into_iter()
                .chain(gaps(&block.inner, fit, measure))
                .sum(),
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

fn wide_of_a_count(count: &str, least: f32, measure: &Measure) -> f32 {
    const OF_ITS_HEIGHT: f32 = 0.28;

    let text = measure.width_as(Size::Small, true, count).ceil();

    (text + 2.0 * measure.of((least * OF_ITS_HEIGHT).round())).max(tall_of_a_count(least, measure))
}

fn tall_of_a_count(least: f32, measure: &Measure) -> f32 {
    const AROUND_THE_FIGURES: f32 = 6.0;

    let figures = measure.letters(Size::Small).capital.round();

    measure
        .of(least)
        .max(figures + measure.of(AROUND_THE_FIGURES).round())
}

fn count_within(count: &str, least: f32, room: f32, measure: &Measure) -> (String, f32) {
    const LEAST_BESIDE: f32 = 2.0;

    let wide = wide_of_a_count(count, least, measure).min(room);
    let text = measure.width_as(Size::Small, true, count);

    if text + 2.0 * measure.of(LEAST_BESIDE) <= room {
        return (count.to_owned(), wide);
    }

    (count.trim_end_matches('+').to_owned(), wide)
}

fn is_of_letters<M>(sign: &Sign<M>) -> bool {
    sign.icon == Icon::Blank && sign.picture.is_none() && !sign.text.is_empty()
}

fn among_the_icons(run: Run, is_apart: bool) -> Among {
    Among {
        group: named(THE_ICONS),
        is_upright: run.is_upright,
        is_in_a_grid: false,
        is_brought: is_apart,
        stands_among: None,
        leaves: None,
    }
}

#[cfg(test)]
mod tests {
    use vde_config::Settings;
    use vde_core::Edge;
    use vde_widgets::{Icon, Measure, Moving, Rect, Shape};

    use super::{AROUND, Fit, Run, Segment, laid, parted_to_fit, round_of_a_bar};
    use crate::{
        App, Desk, Element, Offscreen,
        dock::{Dock, Docked, Knob, Tile},
    };

    fn program(name: &str, shows_its_name: bool) -> Docked<()> {
        Docked::Program(Box::new(Tile {
            key: name.to_owned(),
            name: name.to_owned(),
            title: name.to_owned(),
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
            assert!(fit.small <= fit.tile || thick < 40.0);

            for side in [fit.icon, fit.sign, fit.start] {
                assert!((fit.tile - side) % 2.0 == 0.0);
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
                menu: None,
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
                menu: None,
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
        assert_eq!((all[1].start, all[1].length), (46.0, 40.0));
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

        assert!(all(3, 1000.0).iter().all(|one| one.length == 216.0));

        let squeezed = all(10, 1000.0);

        assert!(squeezed.last().unwrap().end() <= 1004.0);
        assert!(squeezed.iter().all(|one| one.length > 90.0));
    }

    struct Bar {
        is_used: bool,
    }

    impl App for Bar {
        type Message = ();

        fn title(&self) -> String {
            "Bar".to_owned()
        }

        fn view(&self) -> Element<()> {
            let mut program = program("Ferry", false);

            if let Docked::Program(tile) = &mut program {
                tile.windows = vec!["one".to_owned()];
                tile.is_chosen = self.is_used;
            }

            Element::from(dock(vec![program]))
        }

        fn update(&mut self, (): (), _: &mut Desk<()>) {}
    }

    #[test]
    fn an_open_app_keeps_its_mark_while_it_is_used() {
        const LOWEST: f32 = 5.0;

        let marks = |is_used| -> Vec<f32> {
            let mut window = Offscreen::of(
                Bar { is_used },
                &Settings::default(),
                Measure::like(1.0, 8.0, 17.0),
            );

            window.is_sized(400, 48);
            window
                .shapes()
                .iter()
                .filter_map(|shape| match shape {
                    Shape::Moving(Moving::Glow { rect, is_on, .. }) if *is_on => Some(*rect),
                    _ => None,
                })
                .filter(|rect| rect.height < LOWEST)
                .map(|rect| rect.width)
                .collect()
        };

        assert_eq!(marks(false), [4.0]);
        assert_eq!(marks(true), [14.0]);
    }
}
