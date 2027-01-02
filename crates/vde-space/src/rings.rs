use std::{
    cell::RefCell,
    collections::HashMap,
    f32::consts::{PI, TAU},
    ffi::OsString,
    rc::Rc,
};

use vde_core::Rgb;
use vde_toolkit::{
    theme::{Wear, blended},
    widgets::{
        Along, Coming, Entrance, Glider, Icon, Ink, Measure, Moving, Rect, Size, Sketch, Tint,
        mixed, named,
    },
};
use vde_words::{common, sized};

use crate::{
    count::{Node, Snapshot},
    when::changed_ago,
    words,
};

pub const DEEP: usize = 5;
pub const BETWEEN_NAMES: &str = " › ";
const GAP: f32 = 2.0;
const THINNEST: f32 = 1.5;
const MOST_ROWS: usize = 15;
const LEAST_ROWS: usize = 6;
const LEAST_SHARE_OF_A_ROW: f64 = 0.002;

pub type Trail = Vec<OsString>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order {
    #[default]
    Size,
    Name,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: Option<OsString>,
    pub shown: String,
    pub bytes: u64,
    pub is_folder: bool,
    pub is_scanning: bool,
    pub tone: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eye {
    from: f64,
    to: f64,
    depth: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Arc {
    start: f32,
    sweep: f32,
    inner: f32,
    outer: f32,
}

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
struct Dye {
    now: Option<(usize, usize)>,
    before: Option<(usize, usize)>,
    is_a_file: bool,
    is_scanning: bool,
}

#[derive(Clone, Debug)]
struct Part {
    parent: Option<usize>,
    child: Option<usize>,
    level: usize,
    arc: Arc,
    dye: Dye,
    bytes: u64,
    count: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    outward: f32,
    aside: f32,
    is_in_two_lines: bool,
}

#[derive(Clone, Debug)]
struct Label {
    part: usize,
    name: String,
    bytes: u64,
    is_bold: bool,
    spot: Spot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Middle,
    Part(usize),
}

#[derive(Clone, Debug, Default)]
pub struct Rings {
    pub lies: Rect,
    pub lit: Option<Hit>,
    center: (f32, f32),
    radius: f32,
    middle: f32,
    parts: Vec<Part>,
    labels: Vec<Label>,
    missing: Option<(f32, f32)>,
}

#[derive(Clone, Debug)]
pub struct Before {
    pub trail: Trail,
    pub eye: Eye,
    pub gone: f32,
}

pub struct View<'a> {
    pub root: &'a Node,
    pub trail: &'a [OsString],
    pub before: Option<&'a Before>,
    pub is_counting: bool,
}

pub struct Scene {
    pub snapshot: Rc<Snapshot>,
    pub trail: Trail,
    pub name: String,
    pub before: Option<Before>,
    pub chosen: Vec<Trail>,
    pub row: Option<Trail>,
    pub pointer: Option<(f32, f32)>,
    pub is_held: bool,
    pub is_detailed: bool,
    pub is_counting: bool,
    pub rings: Rc<RefCell<Rings>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Follows {
    Toward(usize),
    Within { tone: usize, level: usize },
    Nowhere,
}

struct Laying<'a> {
    rings: Rings,
    measure: &'a Measure,
    now: Vec<usize>,
    before: Option<Vec<usize>>,
    eye: Eye,
    rests: Eye,
    whole: f32,
    thinnest: f32,
}

struct Held<'a> {
    node: &'a Node,
    from: f64,
    to: f64,
    level: usize,
    parent: Option<usize>,
    now: Follows,
    before: Follows,
}

impl Eye {
    const WHOLE: Self = Self {
        from: 0.0,
        to: 1.0,
        depth: 0.0,
    };

    pub fn on(root: &Node, trail: &[OsString]) -> Self {
        let mut eye = Self::WHOLE;
        let mut node = root;

        for name in trail {
            let whole = bytes_within(node) as f64;
            let mut before = 0_u64;

            let found = node.children.iter().find(|child| {
                let is_it = child.is_folder && &child.name == name;

                if !is_it {
                    before += child.bytes;
                }

                is_it
            });
            let Some(child) = found.filter(|child| child.bytes > 0 && whole > 0.0) else {
                return eye;
            };
            let wide = eye.to - eye.from;

            eye.from += wide * before as f64 / whole;
            eye.to = eye.from + wide * child.bytes as f64 / whole;
            eye.depth += 1.0;
            node = child;
        }

        eye
    }

    pub fn on_the_way_to(self, other: Self, gone: f32) -> Self {
        let gone = f64::from(gone);
        let (narrow, wide) = (self.to - self.from, other.to - other.from);

        let width = narrow.powf(1.0 - gone) * wide.powf(gone);
        let share = if (wide - narrow).abs() > wide.max(narrow) * 1e-6 {
            (width - narrow) / (wide - narrow)
        } else {
            gone
        };
        let from = self.from + (other.from - self.from) * share;

        Self {
            from,
            to: from + width,
            depth: self.depth + (other.depth - self.depth) * gone,
        }
    }

    fn share_of(&self, place: f64) -> f64 {
        (place - self.from) / (self.to - self.from)
    }
}

impl Arc {
    fn middle(&self) -> f32 {
        self.start + self.sweep / 2.0
    }

    fn holds(&self, radius: f32, angle: f32) -> bool {
        (self.inner..=self.outer).contains(&radius)
            && (angle - self.start).rem_euclid(TAU) <= self.sweep
    }

    fn at(&self, spot: Spot) -> (f32, f32) {
        let radius = self.inner + (self.outer - self.inner) * spot.outward;
        let angle = self.middle() + self.sweep * spot.aside;

        (radius * angle.sin(), -radius * angle.cos())
    }

    fn holds_words(&self, (x, y): (f32, f32), (width, height): (f32, f32)) -> bool {
        const BESIDE: f32 = 2.0;
        const ASIDE: f32 = 0.01;
        const CORNERS: [(f32, f32); 6] = [
            (-0.5, -0.5),
            (0.5, -0.5),
            (-0.5, 0.5),
            (0.5, 0.5),
            (0.0, -0.5),
            (0.0, 0.5),
        ];

        CORNERS.into_iter().all(|(across, down)| {
            let (x, y) = (x + across * width, y + down * height);

            let radius = x.hypot(y);
            let aside = (x.atan2(-y) - self.start).rem_euclid(TAU);

            radius > self.inner + BESIDE
                && radius < self.outer - BESIDE
                && aside > ASIDE
                && aside < self.sweep - ASIDE
        })
    }

    fn spot_for(&self, two_lines: Option<(f32, f32)>, one: (f32, f32)) -> Option<Spot> {
        const OUTWARD: [f32; 3] = [0.5, 0.42, 0.58];
        const ASIDE: [f32; 5] = [0.0, -0.12, 0.12, -0.25, 0.25];

        let sizes = [(two_lines, true), (Some(one), false)];

        OUTWARD.into_iter().find_map(|outward| {
            sizes.into_iter().find_map(|(size, is_in_two_lines)| {
                let size = size?;

                ASIDE
                    .into_iter()
                    .map(|aside| Spot {
                        outward,
                        aside,
                        is_in_two_lines,
                    })
                    .find(|spot| self.holds_words(self.at(*spot), size))
            })
        })
    }
}

impl Follows {
    fn into_child(self, trail: &[usize], level: usize, (child, rank): (usize, usize)) -> Self {
        match self {
            Self::Toward(known) if known == trail.len() => Self::Within {
                tone: rank.min(Wear::TONES_OF_RINGS),
                level,
            },
            Self::Toward(known) if trail[known] == child => Self::Toward(known + 1),
            Self::Toward(_) | Self::Nowhere => Self::Nowhere,
            within @ Self::Within { .. } => within,
        }
    }

    fn dyed_at(self, level: usize) -> Option<(usize, usize)> {
        match self {
            Self::Within { tone, level: from } => Some((tone, level - from)),
            Self::Toward(_) | Self::Nowhere => None,
        }
    }
}

impl Dye {
    fn colour(&self, wear: &Wear, gone: f32) -> Rgb {
        const WHILE_SCANNED: f32 = 0.12;

        let of =
            |(tone, outward): (usize, usize)| wear.in_a_ring(tone, outward as f32, self.is_a_file);

        if self.is_scanning {
            return mixed(wear.ground, wear.text, WHILE_SCANNED);
        }

        match (self.before, self.now) {
            (Some(before), Some(now)) if before != now && gone < 1.0 => {
                blended(of(before), of(now), gone)
            }

            (_, Some(now)) => of(now),
            (Some(before), None) => of(before),
            (None, None) => of((Wear::TONES_OF_RINGS, 0)),
        }
    }
}

impl Laying<'_> {
    fn bands(&self, ring: f64) -> Option<(f32, f32)> {
        const WIDTHS: [f32; DEEP] = [0.27, 0.235, 0.195, 0.165, 0.135];

        let Rings { radius, middle, .. } = self.rings;

        let whole = radius - middle;
        let gap = self.measure.of(GAP);
        let first = middle + self.measure.of(3.0);

        let of = |ring: i32| match usize::try_from(ring) {
            Err(_) => (middle, middle),
            Ok(ring) if ring >= DEEP => (radius, radius),

            Ok(ring) => {
                let inner = first + whole * WIDTHS[..ring].iter().sum::<f32>();

                (inner, inner + whole * WIDTHS[ring] - gap)
            }
        };

        if ring <= -1.0 || ring >= DEEP as f64 {
            return None;
        }

        let inward = ring.floor();
        let share = (ring - inward) as f32;
        let (one, next) = (of(inward as i32), of(inward as i32 + 1));
        let between = |one: f32, next: f32| one + (next - one) * share;

        Some((between(one.0, next.0), between(one.1, next.1)))
    }

    fn arc(&self, eye: Eye, level: usize, (from, to): (f64, f64)) -> Option<Arc> {
        let (inner, outer) = self.bands(level as f64 - eye.depth)?;
        let (from, to) = (
            eye.share_of(from).clamp(0.0, 1.0) as f32,
            eye.share_of(to).clamp(0.0, 1.0) as f32,
        );

        (to > from).then_some(Arc {
            start: from * self.whole,
            sweep: (to - from) * self.whole,
            inner,
            outer,
        })
    }

    fn is_thin(&self, level: usize, wide: f64) -> bool {
        let Some((inner, _)) = self.bands(level as f64 - self.eye.depth) else {
            return false;
        };
        let sweep = (wide / (self.eye.to - self.eye.from)) as f32 * self.whole;

        sweep * inner < self.thinnest
    }

    fn walk(&mut self, held: &Held<'_>) {
        let Held {
            node, from, level, ..
        } = *held;
        let whole = bytes_within(node) as f64;

        if whole <= 0.0 || level as f64 - self.eye.depth >= DEEP as f64 {
            return;
        }

        let per_byte = (held.to - from) / whole;
        let is_the_page = held.now == Follows::Toward(self.now.len());
        let most = if is_the_page {
            shown_in(node)
        } else {
            node.children.len()
        };

        let mut begins = from;
        let mut joined = None;

        for (place, child) in node.children.iter().enumerate() {
            let wide = child.bytes as f64 * per_byte;
            let ends = begins + wide;

            if place >= most || self.is_thin(level, wide) {
                joined = Some(place);
                break;
            }

            if ends > self.eye.from && begins < self.eye.to {
                let steps_to = (place, child.rank);
                let now = held.now.into_child(&self.now, level, steps_to);
                let before = self.before.as_ref().map_or(Follows::Nowhere, |trail| {
                    held.before.into_child(trail, level, steps_to)
                });

                let part = self.lay(
                    Part {
                        parent: held.parent,
                        child: Some(place),
                        level,
                        arc: Arc::default(),
                        dye: Dye {
                            now: now.dyed_at(level),
                            before: before.dyed_at(level),
                            is_a_file: !child.is_folder,
                            is_scanning: child.is_scanning,
                        },
                        bytes: child.bytes,
                        count: child.items,
                    },
                    (begins, ends),
                    &child.shown,
                );

                self.walk(&Held {
                    node: child,
                    from: begins,
                    to: ends,
                    level: level + 1,
                    parent: Some(part),
                    now,
                    before,
                });
            }

            begins = ends;
        }

        let rest = &node.children[joined.unwrap_or(node.children.len())..];
        let bytes = rest.iter().map(|child| child.bytes).sum::<u64>() + node.folded.bytes;
        let count = rest.len() as u64 + node.folded.count;
        let wide = bytes as f64 * per_byte;

        if count == 0 || self.is_thin(level, wide) {
            return;
        }

        let of_the_rest = |follows: Follows, trail: Option<&Vec<usize>>| match follows {
            Follows::Toward(known) if trail.is_some_and(|trail| trail.len() == known) => {
                Some((Wear::TONES_OF_RINGS, 0))
            }

            follows => follows.dyed_at(level),
        };
        let dye = Dye {
            now: of_the_rest(held.now, Some(&self.now)),
            before: of_the_rest(held.before, self.before.as_ref()),
            is_a_file: true,
            is_scanning: false,
        };
        let told = words::smaller_items(count);

        self.lay(
            Part {
                parent: held.parent,
                child: None,
                level,
                arc: Arc::default(),
                dye,
                bytes,
                count,
            },
            (begins, begins + wide),
            &told,
        );
    }

    fn lay(&mut self, part: Part, lies: (f64, f64), name: &str) -> usize {
        let level = part.level;
        let arc = self.arc(self.eye, level, lies).unwrap_or_default();
        let place = self.rings.parts.len();

        let outward = level as f64 - self.rests.depth;

        if outward >= 0.0
            && let Some(rests) = self.arc(self.rests, level, lies)
        {
            self.name(place, rests, (name, part.bytes), outward as usize);
        }

        self.rings.parts.push(Part { arc, ..part });
        place
    }

    fn name(&mut self, part: usize, arc: Arc, (name, bytes): (&str, u64), outward: usize) {
        const TWO_LINES_WITHIN: usize = 2;
        const BESIDE: f32 = 4.0;
        const SHORTEST: f32 = 20.0;

        let measure = self.measure;
        let line = measure.small.height;
        let is_bold = outward == 0;
        let (across, along) = (arc.outer - arc.inner, arc.sweep.min(PI) * arc.outer);

        let least = line - measure.of(2.0);

        if across.max(along) < measure.of(SHORTEST) || across.min(along) < least {
            return;
        }

        let beside = measure.of(BESIDE);
        let alone = measure.width_as(Size::Small, is_bold, name) + beside;

        if alone > across.max(along) * 2.0 {
            return;
        }

        let two_lines = (outward < TWO_LINES_WITHIN).then(|| {
            let size = measure.width_as(Size::Small, false, &sized(bytes)) + beside;

            (alone.max(size), 2.0 * line - measure.of(2.0))
        });

        if let Some(spot) = arc.spot_for(two_lines, (alone, least)) {
            self.rings.labels.push(Label {
                part,
                name: name.to_owned(),
                bytes,
                is_bold,
                spot,
            });
        }
    }
}

impl Rings {
    pub fn laid(lies: Rect, measure: &Measure, view: &View<'_>) -> Self {
        const SHARE_OF_THE_MIDDLE: f32 = 0.235;
        const ABOVE: f32 = 21.0;
        const BESIDE: f32 = 22.0;
        const LEAST: f32 = 60.0;
        const RISES: f32 = 0.7;
        const RISES_BY: f32 = 34.0;

        let above = measure.of(ABOVE);

        let tallest = (lies.height - above) / 2.0;
        let radius = (lies.width / 2.0 - measure.of(BESIDE))
            .min(tallest)
            .max(measure.of(LEAST));

        let spare = (tallest - radius).max(0.0);
        let rises = (spare * RISES).min(measure.of(RISES_BY));
        let center = (lies.x + lies.width / 2.0, lies.y + above + tallest - rises);

        let rests = Eye::on(view.root, view.trail);
        let eye = view
            .before
            .map_or(rests, |before| before.eye.on_the_way_to(rests, before.gone));
        let page = node_at(view.root, view.trail);
        let counted = if view.is_counting {
            page.map_or(0.0, share_counted)
        } else {
            1.0
        };

        let mut laying = Laying {
            rings: Self {
                lies,
                center,
                radius,
                middle: radius * SHARE_OF_THE_MIDDLE,
                missing: view
                    .is_counting
                    .then_some((TAU * counted, TAU * (1.0 - counted))),
                ..Self::default()
            },
            measure,
            now: places_of(view.root, view.trail),
            before: view
                .before
                .map(|before| places_of(view.root, &before.trail)),
            eye,
            rests,
            whole: TAU * counted,
            thinnest: measure.of(THINNEST).max(THINNEST) + measure.of(GAP),
        };

        laying.walk(&Held {
            node: view.root,
            from: 0.0,
            to: 1.0,
            level: 0,
            parent: None,
            now: Follows::Toward(0),
            before: Follows::Toward(0),
        });
        laying.rings
    }

    pub fn hit(&self, (x, y): (f32, f32)) -> Option<Hit> {
        let (across, down) = (x - self.center.0, y - self.center.1);

        let radius = across.hypot(down);

        if radius > self.radius {
            return None;
        }

        if radius <= self.middle {
            return Some(Hit::Middle);
        }

        let angle = across.atan2(-down).rem_euclid(TAU);

        self.parts
            .iter()
            .position(|part| part.arc.holds(radius, angle))
            .map(Hit::Part)
    }

    pub fn trail_of(&self, root: &Node, part: usize) -> Option<Trail> {
        let mut names = Vec::new();
        let mut node = root;

        for place in self.places_to(part)? {
            node = node.children.get(place)?;
            names.push(node.name.clone());
        }

        Some(names)
    }

    fn places_to(&self, part: usize) -> Option<Vec<usize>> {
        let mut places = Vec::new();
        let mut at = Some(part);

        while let Some(part) = at {
            let part = self.parts.get(part)?;

            places.push(part.child?);
            at = part.parent;
        }

        places.reverse();
        Some(places)
    }

    fn part_at(&self, places: &[usize]) -> Option<usize> {
        let mut found = None;

        for (level, place) in places.iter().enumerate() {
            let next = self.parts.iter().position(|part| {
                part.level == level && part.parent == found && part.child == Some(*place)
            })?;

            found = Some(next);
        }

        found
    }

    #[cfg(test)]
    pub fn middle_of(&self, root: &Node, trail: &[OsString]) -> Option<(f32, f32)> {
        let Arc {
            start,
            sweep,
            inner,
            outer,
        } = self.parts[self.part_at(&places_of(root, trail))?].arc;

        let (radius, angle) = ((inner + outer) / 2.0, start + sweep / 2.0);

        Some((
            self.center.0 + radius * angle.sin(),
            self.center.1 - radius * angle.cos(),
        ))
    }

    #[cfg(test)]
    pub const fn middle(&self) -> (f32, f32) {
        self.center
    }
}

impl Scene {
    pub fn draw(&self, rect: Rect, on: &mut Sketch<'_>) {
        let mut rings = Rings::laid(
            rect,
            on.measure,
            &View {
                root: &self.snapshot.root,
                trail: &self.trail,
                before: self.before.as_ref(),
                is_counting: self.is_counting,
            },
        );

        rings.lit = self
            .pointer
            .filter(|_| self.before.is_none())
            .and_then(|at| rings.hit(at));

        self.draw_the_parts(&rings, on);
        self.draw_what_is_missing(&rings, on);
        self.draw_the_middle(&rings, on);

        if self.is_detailed
            && let Some(Hit::Part(part)) = rings.lit
        {
            self.draw_the_details(&rings, part, on);
        }

        self.rings.replace(rings);
    }

    fn draw_the_parts(&self, rings: &Rings, on: &mut Sketch<'_>) {
        const CORNER: f32 = 3.0;
        const MOST_OF_A_CORNER: f32 = 0.25;
        const MOST_OF_A_GAP: f32 = 0.3;
        const LIT: f32 = 0.22;
        const HELD: f32 = 0.14;
        const CHOSEN: f32 = 0.12;
        const CHOSEN_IN_LIGHT: f32 = 0.22;
        const MARK: f32 = 3.5;
        const WORDS_COME_AFTER: f32 = 0.5;

        let wear = *on.wear;
        let root = &self.snapshot.root;
        let gone = self.before.as_ref().map_or(1.0, |before| before.gone);
        let is_dark = vde_toolkit::widgets::contrast(wear.text, Rgb::new(0, 0, 0))
            > vde_toolkit::widgets::contrast(wear.text, Rgb::new(255, 255, 255));
        let (corner, half_a_gap, mark) = (on.of(CORNER), on.of(GAP) / 2.0, on.of(MARK));

        let find = |trail: &Trail| {
            let places = places_of(root, trail);

            (places.len() == trail.len())
                .then(|| rings.part_at(&places))
                .flatten()
        };
        let chosen: Vec<usize> = self.chosen.iter().filter_map(find).collect();
        let lit = match rings.lit {
            Some(Hit::Part(part)) => Some(part),
            Some(Hit::Middle) => None,
            None => self.row.as_ref().and_then(find),
        };

        let mut dyed: HashMap<Dye, Rgb> = HashMap::new();
        let mut fills = Vec::with_capacity(rings.parts.len());

        let is_high = vde_toolkit::widgets::contrast(wear.text, wear.lifted) >= 11.0;

        for (place, part) in rings.parts.iter().enumerate() {
            let Arc {
                start,
                sweep,
                inner,
                outer,
            } = part.arc;
            let rests = *dyed
                .entry(part.dye)
                .or_insert_with(|| part.dye.colour(&wear, gone));
            let is_chosen = chosen.contains(&place);

            let worn = if !is_chosen {
                rests
            } else if is_dark {
                mixed(rests, wear.text, CHOSEN)
            } else {
                mixed(rests, wear.accent, CHOSEN_IN_LIGHT)
            };
            let fill = if lit != Some(place) {
                worn
            } else if self.is_held {
                mixed(blended(worn, wear.text, LIT), wear.text, HELD)
            } else {
                blended(worn, wear.text, LIT)
            };
            let fill = if is_high {
                legible_high_contrast_fill(fill, &wear)
            } else {
                fill
            };

            fills.push(fill);

            if outer - inner < 0.5 {
                continue;
            }

            let wide = sweep * inner;
            let aside = half_a_gap.min(wide * MOST_OF_A_GAP);
            let round = corner
                .min(wide * MOST_OF_A_CORNER)
                .min((outer - inner) * MOST_OF_A_CORNER);

            on.part_of_a_ring(
                rings.center,
                (inner, outer),
                (start, sweep),
                (round, aside),
                fill,
            );

            if is_chosen {
                let reaches = (inner + mark).min(outer);

                on.part_of_a_ring(
                    rings.center,
                    (inner, reaches),
                    (start, sweep),
                    (round.min((reaches - inner) * MOST_OF_A_CORNER), aside),
                    wear.accent,
                );
            }
        }

        let seen = ((gone - WORDS_COME_AFTER) / (1.0 - WORDS_COME_AFTER)).clamp(0.0, 1.0);

        if seen <= 0.0 {
            return;
        }

        for label in &rings.labels {
            let fill = fills[label.part];
            let (x, y) = rings.parts[label.part].arc.at(label.spot);

            draw_the_words(
                label,
                (rings.center.0 + x, rings.center.1 + y),
                (fill, seen),
                on,
            );
        }
    }

    fn draw_what_is_missing(&self, rings: &Rings, on: &mut Sketch<'_>) {
        const GROUND: f32 = 0.05;
        const LEAST: f32 = 0.02;
        const DASH: f32 = 4.0;

        let Some((start, sweep)) = rings.missing.filter(|(_, sweep)| *sweep > LEAST) else {
            return;
        };
        let wear = *on.wear;
        let inner = rings.middle + on.of(3.0);
        let outer = inner + (rings.radius - rings.middle) * 0.27 - on.of(GAP);
        let (beside, corner) = (on.of(GAP) / 2.0, on.of(3.0));

        let aside = beside / inner.max(1.0);

        on.part_of_a_ring(
            rings.center,
            (inner, outer),
            (start, sweep),
            (corner, beside),
            mixed(wear.ground, wear.text, GROUND),
        );
        on.wedge_styled(
            rings.center,
            (inner, outer),
            (start + aside, (sweep - 2.0 * aside).max(0.0)),
            (on.thin(), on.of(DASH)),
            Tint::solid(wear.line),
        );
    }

    fn draw_the_middle(&self, rings: &Rings, on: &mut Sketch<'_>) {
        const SIGN: f32 = 16.0;
        const BESIDE: f32 = 6.0;
        const BETWEEN: f32 = 2.0;

        let wear = *on.wear;
        let can_go_up = !self.trail.is_empty();
        let radius = rings.middle - on.of(3.0);

        let ground = match (can_go_up && rings.lit == Some(Hit::Middle), self.is_held) {
            (false, _) => wear.raised,
            (true, false) => wear.lifted,
            (true, true) => mixed(wear.lifted, wear.text, 0.14),
        };
        let bytes = node_at(&self.snapshot.root, &self.trail).map_or(0, |node| node.bytes);

        on.wedge(rings.center, (0.0, radius), (0.0, TAU), ground);

        let (line, sign, between) = (on.measure.plain.height, on.of(SIGN), on.of(BETWEEN));

        let has_a_sign = can_go_up && radius > line + sign + between;
        let tall = 2.0 * line + between;
        let (x, y) = rings.center;

        let top = if has_a_sign {
            y - tall / 2.0 + sign / 2.0 - between
        } else {
            y - tall / 2.0
        };
        let within = |top: f32| {
            let farthest = (top - y).abs().max((top + line - y).abs());
            let half = (radius * radius - farthest * farthest).max(0.0).sqrt() - on.of(BESIDE);

            Rect::new(x - half.max(0.0), top, 2.0 * half.max(0.0), line)
        };

        let (name, size) = (within(top), within(top + line + between));

        if has_a_sign {
            let above = Rect::new(x - sign / 2.0, top - sign - between, sign, sign);

            on.icon_within(above, SIGN, Icon::Above, wear.faint, ground);
        }

        on.middle(name, &self.name, Ink::of(wear.text, ground).bold());

        let bytes = sized(bytes);
        let quiet = Ink::of(wear.faint, ground);
        let fits = on.measure.width_as(Size::Plain, false, &bytes) <= size.width;

        on.middle(size, &bytes, if fits { quiet } else { quiet.small() });
    }

    fn draw_the_details(&self, rings: &Rings, part: usize, on: &mut Sketch<'_>) {
        const WIDE: f32 = 226.0;
        const AWAY: (f32, f32) = (16.0, 14.0);
        const AROUND: (f32, f32) = (12.0, 9.0);
        const BEFORE_THE_LAST: f32 = 5.0;
        const BETWEEN: f32 = 12.0;
        const CORNER: f32 = 8.0;
        const REACH: f32 = 22.0;
        const EDGE: f32 = 6.0;
        const LETTERS_AT_ONE: f32 = 17.0;
        const LEAST_LINE: (f32, f32) = (18.0, 16.0);

        let Part {
            arc,
            bytes,
            count,
            parent,
            child,
            ..
        } = &rings.parts[part];
        let wear = *on.wear;
        let root = &self.snapshot.root;
        let trail = rings.trail_of(root, part);
        let node = trail.as_ref().and_then(|trail| node_or_file(root, trail));

        let name = match (&node, child) {
            (Some(node), Some(_)) => node.shown.clone(),
            _ => words::smaller_items(*count),
        };
        let above = parent.and_then(|parent| rings.trail_of(root, parent));
        let lies_in = match above {
            Some(above) if above.len() > self.trail.len() => above[self.trail.len()..]
                .iter()
                .map(|name| name.to_string_lossy())
                .collect::<Vec<_>>()
                .join(BETWEEN_NAMES),
            _ => self.name.clone(),
        };
        let items = node
            .filter(|node| node.is_folder)
            .map(|node| common::items(node.items))
            .unwrap_or_default();
        let changed = node
            .map(|node| changed_ago(node.changed))
            .unwrap_or_default();

        let (line, small) = (
            on.measure.plain.height.max(on.of(LEAST_LINE.0)),
            on.measure.small.height.max(on.of(LEAST_LINE.1)),
        );
        let has_a_last_line = !items.is_empty() || !changed.is_empty();

        let last = if has_a_last_line {
            on.of(BEFORE_THE_LAST) + small
        } else {
            0.0
        };
        let grows = (on.measure.plain.height / on.of(LETTERS_AT_ONE)).clamp(1.0, 1.6);
        let (around, above) = (on.of(AROUND.0), on.of(AROUND.1));

        let (wide, tall) = (
            (on.of(WIDE) * grows).round(),
            (2.0 * above + line + small + last).round(),
        );

        let (radius, angle) = ((arc.inner + arc.outer) / 2.0, arc.middle());

        let at = (
            rings.center.0 + radius * angle.sin(),
            rings.center.1 - radius * angle.cos(),
        );
        let edge = on.of(EDGE);
        let after = at.0 + on.of(AWAY.0);

        let left = if after + wide + edge > rings.lies.right() {
            at.0 - on.of(AWAY.0) - wide
        } else {
            after
        };
        let card = Rect::new(
            left.max(rings.lies.x + edge).round(),
            (at.1 + on.of(AWAY.1))
                .min(rings.lies.bottom() - tall - edge)
                .max(rings.lies.y + edge)
                .round(),
            wide,
            tall,
        );

        let who = Glider::Of(named("details of a part"));

        on.come(Coming::from(
            Entrance::Of(named("details of the rings")),
            (0.0, 0.0),
        ));
        on.moving(Moving::Card {
            who,
            along: Along::Both,
            rect: card,
            tint: Tint::solid(wear.raised),
            edge: wear.line,
            radius: on.of(CORNER),
            width: on.thin(),
            reach: on.of(REACH),
        });
        on.moving(Moving::ClipTo(who));

        let row =
            |top: f32, height: f32| Rect::new(card.x + around, top, wide - 2.0 * around, height);
        let first = row(card.y + above, line);

        let second = row(first.bottom(), small);
        let third = row(second.bottom() + on.of(BEFORE_THE_LAST), small);
        let (bold, faint) = (
            Ink::of(wear.text, wear.raised).bold(),
            Ink::of(wear.faint, wear.raised).small(),
        );

        let taken = on.right(first, &sized(*bytes), bold);
        let before = |rect: Rect, taken: f32| Rect {
            width: (rect.width - taken - on.of(BETWEEN)).max(0.0),
            ..rect
        };

        let named = before(first, taken);

        on.left(named, &name, bold);
        on.left(second, &lies_in, faint);

        if has_a_last_line {
            let taken = on.right(third, &changed, faint);

            on.left(
                Rect {
                    width: (third.width - taken).max(0.0),
                    ..third
                },
                &items,
                faint,
            );
        }

        on.entered();
    }
}

pub fn rows_of(node: &Node, order: Order) -> Vec<Row> {
    let shown = shown_in(node);
    let mut rows: Vec<Row> = node.children[..shown]
        .iter()
        .map(|child| Row {
            name: Some(child.name.clone()),
            shown: child.shown.clone(),
            bytes: child.bytes,
            is_folder: child.is_folder,
            is_scanning: child.is_scanning,
            tone: child.rank,
        })
        .collect();

    if order == Order::Name {
        rows.sort_by_cached_key(|row| row.shown.to_lowercase());
    }

    let rest = &node.children[shown..];
    let count = rest.len() as u64 + node.folded.count;

    if count > 0 {
        rows.push(Row {
            name: None,
            shown: words::smaller_items(count),
            bytes: rest.iter().map(|child| child.bytes).sum::<u64>() + node.folded.bytes,
            is_folder: false,
            is_scanning: false,
            tone: Wear::TONES_OF_RINGS,
        });
    }

    rows
}

pub fn node_or_file<'a>(root: &'a Node, trail: &[OsString]) -> Option<&'a Node> {
    trail.iter().try_fold(root, |node, name| {
        node.children.iter().find(|child| &child.name == name)
    })
}

fn node_at<'a>(root: &'a Node, trail: &[OsString]) -> Option<&'a Node> {
    root.at(trail)
}

fn shown_in(node: &Node) -> usize {
    let children = &node.children;
    let least = node.bytes as f64 * LEAST_SHARE_OF_A_ROW;

    let shown = children
        .iter()
        .enumerate()
        .take(MOST_ROWS)
        .take_while(|(place, child)| {
            *place < LEAST_ROWS || child.is_scanning || child.bytes as f64 >= least
        })
        .count();
    let is_one_left = shown + 1 == children.len() && node.folded.is_empty();

    if is_one_left { children.len() } else { shown }
}

fn bytes_within(node: &Node) -> u64 {
    let counted = node.children.iter().map(|child| child.bytes).sum::<u64>() + node.folded.bytes;

    node.bytes.max(counted)
}

fn places_of(root: &Node, trail: &[OsString]) -> Vec<usize> {
    let mut node = root;
    let mut places = Vec::with_capacity(trail.len());

    for name in trail {
        let Some(place) = node.children.iter().position(|child| &child.name == name) else {
            break;
        };

        places.push(place);
        node = &node.children[place];
    }

    places
}

fn share_counted(node: &Node) -> f32 {
    const AT_FIRST: f32 = 0.35;
    const AT_LAST: f32 = 0.83;

    if node.children.is_empty() {
        return 0.0;
    }

    let done = node
        .children
        .iter()
        .filter(|child| !child.is_scanning)
        .count();

    AT_FIRST + (AT_LAST - AT_FIRST) * done as f32 / node.children.len() as f32
}

fn legible_high_contrast_fill(fill: Rgb, wear: &vde_toolkit::theme::Wear) -> Rgb {
    let fits = |colour: Rgb| {
        vde_toolkit::widgets::contrast(wear.words_on_a_ring(colour), colour) >= 9.1
            && vde_toolkit::widgets::contrast(wear.quiet_words_on_a_ring(colour), colour) >= 9.1
    };

    if fits(fill) {
        return fill;
    }

    let toward = if vde_toolkit::widgets::contrast(Rgb::new(255, 255, 255), fill)
        >= vde_toolkit::widgets::contrast(Rgb::new(0, 0, 0), fill)
    {
        Rgb::new(0, 0, 0)
    } else {
        Rgb::new(255, 255, 255)
    };

    for step in 1..=20 {
        let candidate = mixed(fill, toward, step as f32 * 0.05);

        if fits(candidate) {
            return candidate;
        }
    }

    toward
}

fn draw_the_words(
    label: &Label,
    (x, y): (f32, f32),
    (fill, seen): (Rgb, f32),
    on: &mut Sketch<'_>,
) {
    let line = on.measure.small.height;
    let name = Ink::of(on.wear.words_on_a_ring(fill), fill)
        .small()
        .bold_if(label.is_bold);
    let size = Ink::of(on.wear.quiet_words_on_a_ring(fill), fill).small();
    let (drawn, nearer) = (on.shapes.len(), on.of(1.0));

    let mut write = |text: &str, top: f32, ink: Ink| {
        let width = on.measure.width_as(ink.size, ink.is_bold, text);

        on.middle(Rect::new(x - width / 2.0, top, width, line), text, ink);
    };

    if label.spot.is_in_two_lines {
        write(&label.name, y - line + nearer, name);
        write(&sized(label.bytes), y, size);
    } else {
        write(&label.name, y - line / 2.0, name);
    }

    if seen < 1.0 {
        for shape in &mut on.shapes[drawn..] {
            shape.fade(seen);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use vde_toolkit::widgets::{Measure, Rect};

    use super::{Arc, Before, Eye, Hit, Order, Rings, View, places_of, rows_of};
    use crate::{
        count::Node,
        imagined::{GB, a_large_tree, file, folder, half_counted_home, home, many_parts},
    };

    const LIES: Rect = Rect::new(0.0, 0.0, 731.0, 581.0);

    fn trail(names: &[&str]) -> Vec<OsString> {
        names.iter().map(OsString::from).collect()
    }

    fn laid(root: &Node, trail: &[OsString], before: Option<&Before>) -> Rings {
        Rings::laid(
            LIES,
            &Measure::like(1.0, 6.0, 17.0),
            &View {
                root,
                trail,
                before,
                is_counting: root.is_scanning,
            },
        )
    }

    fn arc_of(rings: &Rings, root: &Node, names: &[&str]) -> Arc {
        rings.parts[rings.part_at(&places_of(root, &trail(names))).unwrap()].arc
    }

    fn are_alike(one: Arc, other: Arc) -> bool {
        let near = |one: f32, other: f32| (one - other).abs() < 0.01;

        near(one.start, other.start)
            && near(one.sweep, other.sweep)
            && near(one.inner, other.inner)
            && near(one.outer, other.outer)
    }

    #[test]
    fn a_part_is_hit_in_its_middle_in_each_of_the_five_rings() {
        let root = home().root;
        let rings = laid(&root, &[], None);
        let deepest = ["Videos", "Harbour film", "Exports", "harbour-film-4k.mov"];

        for deep in 1..=deepest.len() {
            let names = trail(&deepest[..deep]);
            let Some(Hit::Part(part)) = rings.hit(rings.middle_of(&root, &names).unwrap()) else {
                panic!("nothing is hit in ring {deep}");
            };

            assert_eq!(rings.trail_of(&root, part), Some(names));
        }

        assert!(rings.parts.iter().any(|part| part.level == 4));
        assert_eq!(rings.hit(rings.middle()), Some(Hit::Middle));
        assert_eq!(rings.hit((2.0, 2.0)), None);
    }

    #[test]
    fn what_is_thinner_than_a_pixel_and_a_half_is_joined_into_one_part() {
        let many: Vec<Node> = (0..5000).map(|one| file(&one.to_string(), 0.001)).collect();
        let root = folder(
            "Root",
            100.0,
            vec![folder("Large", 95.0, Vec::new()), folder("Many", 5.0, many)],
        );
        let rings = laid(&root, &[], None);
        let within: Vec<_> = rings.parts.iter().filter(|part| part.level == 1).collect();

        assert_eq!(within.len(), 1);
        assert_eq!((within[0].child, within[0].count), (None, 5000));

        let whole = arc_of(&rings, &root, &["Many"]);

        assert!((within[0].arc.sweep - whole.sweep).abs() < 0.01);
    }

    #[test]
    fn a_large_tree_is_never_more_parts_than_can_be_seen() {
        let root = a_large_tree().root;
        let many = many_parts().root;

        for (root, least) in [(&root, 80), (&many, 300)] {
            let rings = laid(root, &[], None);

            assert!(
                (least..5000).contains(&rings.parts.len()),
                "{}",
                rings.parts.len()
            );

            for part in &rings.parts {
                let wide = part.arc.sweep * part.arc.inner;

                assert!(wide >= 3.49, "{wide}");
            }
        }
    }

    #[test]
    fn a_folder_that_is_opened_turns_from_where_it_was_to_where_it_rests() {
        let root = home().root;
        let (whole, inside) = (Vec::new(), trail(&["Projects"]));

        let before = |gone| Before {
            trail: whole.clone(),
            eye: Eye::on(&root, &whole),
            gone,
        };
        let film = ["Projects", "harbour-site"];

        let at = |gone| arc_of(&laid(&root, &inside, Some(&before(gone))), &root, &film);
        let (from, to) = (
            arc_of(&laid(&root, &whole, None), &root, &film),
            arc_of(&laid(&root, &inside, None), &root, &film),
        );

        assert!(are_alike(at(0.0), from));
        assert!(are_alike(at(1.0), to));

        let mut last = from.sweep;

        for step in 1..=20 {
            let arc = at(step as f32 / 20.0);

            assert!(arc.sweep > last && arc.sweep - last < 0.6);

            last = arc.sweep;
        }
    }

    #[test]
    fn a_folder_that_is_left_narrows_to_its_place_in_what_holds_it() {
        let root = home().root;
        let inside = trail(&["Projects"]);

        let before = Before {
            eye: Eye::on(&root, &inside),
            trail: inside.clone(),
            gone: 0.0,
        };
        let site = ["Projects", "harbour-site"];
        let turned = laid(&root, &[], Some(&before));

        assert!(are_alike(
            arc_of(&turned, &root, &site),
            arc_of(&laid(&root, &inside, None), &root, &site)
        ));
    }

    #[test]
    fn what_lies_in_an_opened_folder_is_known_by_its_whole_trail() {
        let root = home().root;
        let (inside, site) = (trail(&["Projects"]), trail(&["Projects", "harbour-site"]));

        let rings = laid(&root, &inside, None);
        let Some(Hit::Part(part)) = rings.hit(rings.middle_of(&root, &site).unwrap()) else {
            panic!("nothing is hit");
        };

        assert_eq!(rings.trail_of(&root, part), Some(site));
    }

    #[test]
    fn words_stand_within_their_part() {
        let root = home().root;
        let rings = laid(&root, &[], None);

        assert!(rings.labels.len() >= 8, "{}", rings.labels.len());

        for label in &rings.labels {
            let arc = rings.parts[label.part].arc;
            let (x, y) = arc.at(label.spot);

            assert!(arc.holds_words((x, y), (20.0, 14.0)), "{}", label.name);
        }
    }

    #[test]
    fn what_is_not_counted_yet_is_an_empty_part_of_the_first_ring() {
        let root = half_counted_home().root;
        let rings = laid(&root, &[], None);
        let (start, sweep) = rings.missing.unwrap();

        let middle = start + sweep / 2.0;
        let radius = rings.radius * 0.35;

        let at = (
            rings.center.0 + radius * middle.sin(),
            rings.center.1 - radius * middle.cos(),
        );

        assert!(sweep > 0.5);
        assert_eq!(rings.hit(at), None);
        assert!(rings.parts.iter().all(|part| part.arc.start < start));
    }

    #[test]
    fn small_items_are_one_quiet_row_and_one_that_is_left_over_keeps_its_own() {
        let many = |small: usize| {
            let large = (0..6).map(|one| folder(&format!("Large {one}"), 16.0, Vec::new()));
            let small = (0..small).map(|one| file(&format!("Small {one}"), 0.02));

            folder("Root", 97.0, large.chain(small).collect())
        };
        let rows = rows_of(&many(8), Order::Size);
        let last = rows.last().unwrap();

        assert_eq!((rows.len(), last.bytes), (7, 8 * GB / 50));
        assert_eq!(last.name, None);
        assert!(
            rows_of(&many(1), Order::Size)
                .iter()
                .all(|row| row.name.is_some())
        );
    }
}
