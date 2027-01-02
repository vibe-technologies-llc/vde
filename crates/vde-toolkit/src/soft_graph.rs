use std::{cell::RefCell, rc::Rc};

use vde_core::{Picture, Pixels, Rgb, Size};
use vde_theme::luminance;
use vde_widgets::{Rect, Sketch};

use crate::{
    element::{Drawn, Element, Tone},
    in_a_card::ink_of,
};

pub const ROUND: f32 = 6.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Curve {
    points: Vec<(f32, f32)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SoftGraph {
    pub curve: Curve,
    pub under: Option<Curve>,
    pub most: f32,
    pub tone: Tone,
    pub is_dashed_below: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct Look {
    graph: SoftGraph,
    size: Size,
    scale: f32,
    thick: f32,
    ink: Rgb,
    quiet: Rgb,
    ground: Rgb,
}

#[derive(Clone, Debug)]
struct Line {
    covered: Vec<f32>,
    heights: Vec<(f32, f32)>,
}

#[derive(Clone, Debug, Default)]
pub struct Kept(Rc<RefCell<Option<(Look, Picture)>>>);

impl Default for SoftGraph {
    fn default() -> Self {
        Self {
            curve: Curve::default(),
            under: None,
            most: 1.0,
            tone: Tone::Accent,
            is_dashed_below: false,
        }
    }
}

impl Curve {
    pub fn through(points: impl IntoIterator<Item = (f32, f32)>) -> Self {
        Self {
            points: points
                .into_iter()
                .filter(|(_, value)| !value.is_nan())
                .collect(),
        }
    }

    pub fn points(&self) -> &[(f32, f32)] {
        &self.points
    }

    pub fn highest(&self) -> f32 {
        self.points
            .iter()
            .map(|(_, value)| *value)
            .fold(0.0, f32::max)
    }

    fn slope_at(&self, at: usize) -> f32 {
        let between = |one: usize, other: usize| {
            let ((from, low), (to, high)) = (self.points[one], self.points[other]);

            (high - low) / (to - from).max(f32::EPSILON)
        };

        if at == 0 || at + 1 >= self.points.len() {
            return 0.0;
        }

        let (before, after) = (between(at - 1, at), between(at, at + 1));

        if before * after <= 0.0 {
            0.0
        } else {
            2.0 * before * after / (before + after)
        }
    }

    pub fn at(&self, across: f32) -> Option<f32> {
        let next = self.points.partition_point(|(at, _)| *at < across);
        let after = self.points.get(next);
        let before = next.checked_sub(1).and_then(|at| self.points.get(at));

        match (before, after) {
            (Some((from, low)), Some((to, high))) => {
                let wide = (to - from).max(f32::EPSILON);
                let share = ((across - from) / wide).clamp(0.0, 1.0);
                let (leaves, arrives) = (self.slope_at(next - 1), self.slope_at(next));
                let rest = 1.0 - share;

                Some(
                    low * (1.0 + 2.0 * share) * rest * rest
                        + leaves * wide * share * rest * rest
                        + high * share * share * (3.0 - 2.0 * share)
                        - arrives * wide * share * share * rest,
                )
            }

            (None, Some((to, first))) if across >= *to => Some(*first),
            _ => None,
        }
    }
}

impl Line {
    fn of(curve: &Curve, look: &Look, is_dashed: bool) -> Self {
        const INSIDE: f32 = 3.0;
        const FADES_OVER: f32 = 5.0;
        const STEPS_IN_A_PIXEL: usize = 2;
        const DASH: (f32, f32) = (4.0, 3.5);

        let (wide, tall) = (look.size.width as usize, look.size.height as usize);
        let inside = INSIDE * look.scale;
        let half = look.thick * look.scale / 2.0;

        let room = (wide as f32 - 2.0 * inside).max(1.0);
        let (top, foot) = (inside.min(tall as f32 / 2.0), tall as f32 - inside);

        let height_at = |x: f32| {
            let share = curve.at((x - inside) / room)? / look.graph.most.max(f32::EPSILON);

            Some(foot - (foot - top) * share.clamp(0.0, 1.0))
        };
        let first = curve.points.first().map_or(1.0, |(at, _)| at.max(0.0));
        let last = curve.points.last().map_or(0.0, |(at, _)| at.min(1.0));

        let (from, to) = (inside + first * room, inside + last * room);

        let places = ((to - from).max(0.0) * STEPS_IN_A_PIXEL as f32).ceil() as usize;
        let points: Vec<(f32, f32)> = (0..=places)
            .filter_map(|at| {
                let x = from + (to - from) * at as f32 / places.max(1) as f32;

                Some((x, height_at(x)?))
            })
            .collect();

        let heights = (0..wide)
            .map(|x| {
                let x = x as f32 + 0.5;

                height_at(x).map_or((foot, 0.0), |height| {
                    let edge = (x - from).min(to - x) / (FADES_OVER * look.scale);

                    (height, edge.clamp(0.0, 1.0))
                })
            })
            .collect();

        let mut covered = vec![0.0_f32; wide * tall];

        let mut along = 0.0;

        for pair in points.windows(2) {
            let is_a_gap = is_dashed && along % (DASH.0 + DASH.1) >= DASH.0;

            along += (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1) / look.scale;

            if is_a_gap {
                continue;
            }

            covers(&mut covered, (wide, tall), (pair[0], pair[1]), half);
        }

        Self { covered, heights }
    }

    fn highest(&self) -> f32 {
        self.heights
            .iter()
            .map(|(height, _)| *height)
            .fold(f32::MAX, f32::min)
    }

    fn covers_below(&self, x: usize, y: usize) -> f32 {
        let (height, strength) = self.heights[x];

        (y as f32 + 1.0 - height).clamp(0.0, 1.0) * strength
    }
}

impl Kept {
    fn drawn(&self, look: Look) -> Picture {
        let mut kept = self.0.borrow_mut();

        if let Some((known, picture)) = &*kept
            && *known == look
        {
            return picture.clone();
        }

        let pixels = painted(&look);
        let picture = match &*kept {
            Some((known, picture))
                if known.size == look.size && *picture.bytes == pixels.bytes[..] =>
            {
                picture.clone()
            }

            _ => Picture::from(pixels),
        };

        *kept = Some((look, picture.clone()));
        picture
    }
}

pub fn small<M>(graph: SoftGraph, (wide, tall): (Option<f32>, f32), kept: Kept) -> Element<M> {
    const GROUND: f32 = 0.45;

    Element::Drawn(Drawn {
        wide,
        tall,
        draw: Rc::new(move |rect, on| {
            let (line, round) = (on.wear.line, on.of(ROUND));

            on.faded(rect, line, GROUND, round);
            draw(&graph, rect, &kept, on);
        }),
    })
}

pub fn draw_in_a_grid(graph: &SoftGraph, rect: Rect, kept: &Kept, on: &mut Sketch<'_>) {
    const ROWS: u8 = 4;
    const COLUMNS: u8 = 6;
    const SEEN: f32 = 0.05;

    let (line, thin) = (on.wear.line, on.thin());
    let (text, seen) = (on.wear.text, looks_like(SEEN, on.wear.text, on.wear.ground));

    for at in 1..ROWS {
        let y = rect.y + rect.height * f32::from(at) / f32::from(ROWS);

        on.faded(
            Rect::new(rect.x, y.round(), rect.width, thin),
            text,
            seen,
            0.0,
        );
    }

    for at in 1..COLUMNS {
        let x = rect.x + rect.width * f32::from(at) / f32::from(COLUMNS);

        on.faded(
            Rect::new(x.round(), rect.y, thin, rect.height),
            text,
            seen,
            0.0,
        );
    }

    draw(graph, rect, kept, on);
    on.border(rect, line, on.of(ROUND), thin);
}

pub fn draw(graph: &SoftGraph, rect: Rect, kept: &Kept, on: &mut Sketch<'_>) {
    const THICK: f32 = 1.25;
    const LARGE: f32 = 150.0;
    const THICK_WHEN_LARGE: f32 = 1.75;

    let thick = if rect.height >= on.of(LARGE) {
        THICK_WHEN_LARGE
    } else {
        THICK
    };
    let (left, top) = (rect.x.round(), rect.y.round());

    let (wide, tall) = (rect.right().round() - left, rect.bottom().round() - top);

    if wide < 1.0 || tall < 1.0 || graph.curve.points.len() < 2 {
        return;
    }

    let look = Look {
        graph: graph.clone(),
        size: Size {
            width: wide as i32,
            height: tall as i32,
        },
        scale: on.measure.scale,
        thick,
        ink: if graph.tone == Tone::Accent {
            on.wear.accent
        } else {
            ink_of(graph.tone, on.wear)
        },
        quiet: on.wear.faint,
        ground: on.wear.ground,
    };

    on.picture(Rect::new(left, top, wide, tall), &kept.drawn(look));
}

fn painted(look: &Look) -> Pixels {
    const BELOW: f32 = 0.22;

    let (wide, tall) = (look.size.width as usize, look.size.height as usize);
    let line = Line::of(&look.graph.curve, look, false);
    let under = look
        .graph
        .under
        .as_ref()
        .map(|under| Line::of(under, look, look.graph.is_dashed_below));
    let highest = line.highest();
    let foot = tall as f32;

    let fades: Vec<f32> = (0..tall)
        .map(|y| {
            let share = (foot - y as f32 - 0.5) / (foot - highest).max(1.0);

            looks_like(BELOW * share.clamp(0.0, 1.0), look.ink, look.ground)
        })
        .collect();

    let mut pixels = Pixels::clear(look.size);

    for (at, pixel) in pixels.bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (at % wide, at / wide);

        let area = line.covers_below(x, y) * fades[y];
        let whole = rounded((x, y), (wide, tall), ROUND * look.scale);

        let mut shown = [0.0; 4];

        for (covered, colour) in [
            (area, look.ink),
            (
                under.as_ref().map_or(0.0, |under| under.covered[at]),
                look.quiet,
            ),
            (line.covered[at], look.ink),
        ] {
            let Rgb { red, green, blue } = colour;

            for (part, colour) in shown.iter_mut().zip([blue, green, red, u8::MAX]) {
                *part = *part * (1.0 - covered) + f32::from(colour) * covered;
            }
        }

        let between = between_two_steps(x, y);

        *pixel = shown.map(|part| (part * whole + between) as u8);
    }

    pixels
}

fn between_two_steps(x: usize, y: usize) -> f32 {
    let along = (x as f32).mul_add(0.067_110_56, y as f32 * 0.005_837_15);

    (52.982_918 * along.fract()).fract()
}

pub fn looks_like(share: f32, ink: Rgb, ground: Rgb) -> f32 {
    const ALIKE: f32 = 0.02;
    const SEEN_AS: f32 = 2.2;

    let (behind, before) = (luminance(ground), luminance(ink));

    let (dark, bright) = (behind.powf(1.0 / SEEN_AS), before.powf(1.0 / SEEN_AS));

    let wanted = (bright - dark).mul_add(share, dark).powf(SEEN_AS);

    if (before - behind).abs() < ALIKE {
        share
    } else {
        ((wanted - behind) / (before - behind)).clamp(0.0, 1.0)
    }
}

fn covers(
    covered: &mut [f32],
    (wide, tall): (usize, usize),
    ((ax, ay), (bx, by)): ((f32, f32), (f32, f32)),
    half: f32,
) {
    let reach = half + 1.0;
    let within = |low: f32, high: f32, side: usize| {
        let from = (low - reach).floor().max(0.0) as usize;
        let to = (high + reach).ceil().max(0.0) as usize;

        from.min(side)..to.min(side)
    };
    let (along, up) = (bx - ax, by - ay);

    let long = (along * along + up * up).max(f32::EPSILON);

    for y in within(ay.min(by), ay.max(by), tall) {
        for x in within(ax.min(bx), ax.max(bx), wide) {
            let (dx, dy) = (x as f32 + 0.5 - ax, y as f32 + 0.5 - ay);

            let share = ((dx * along + dy * up) / long).clamp(0.0, 1.0);
            let away = (dx - along * share).hypot(dy - up * share);

            let here = &mut covered[y * wide + x];

            *here = here.max((half + 0.5 - away).clamp(0.0, 1.0));
        }
    }
}

fn rounded((x, y): (usize, usize), (wide, tall): (usize, usize), radius: f32) -> f32 {
    let beyond = |at: usize, side: usize| {
        let (at, side) = (at as f32 + 0.5, side as f32);

        (radius - at).max(at - (side - radius)).max(0.0)
    };

    (radius + 0.5 - beyond(x, wide).hypot(beyond(y, tall))).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use vde_core::{Rgb, Size};

    use super::{Curve, Kept, Look, SoftGraph, looks_like, painted};

    const fn grey(of: u8) -> Rgb {
        Rgb {
            red: of,
            green: of,
            blue: of,
        }
    }

    fn waves() -> Curve {
        Curve::through((0..=20).map(|at| (at as f32 / 20.0, (at as f32 * 0.7).sin().abs())))
    }

    fn look(curve: Curve) -> Look {
        Look {
            graph: SoftGraph {
                curve,
                ..SoftGraph::default()
            },
            size: Size {
                width: 46,
                height: 26,
            },
            scale: 1.0,
            thick: 1.25,
            ink: grey(200),
            quiet: grey(128),
            ground: grey(20),
        }
    }

    #[test]
    fn a_curve_bends_from_point_to_point_and_never_beyond_them() {
        let curve = Curve::through([(0.0, 1.0), (0.25, 1.0), (0.5, 9.0), (0.75, 9.0), (1.0, 4.0)]);
        let all: Vec<f32> = (1..=100)
            .map(|at| curve.at(at as f32 / 100.0).unwrap())
            .collect();

        assert!(all.iter().all(|value| (0.999..=9.001).contains(value)));
        assert!(all[24..50].is_sorted());
        assert!((all[49] - 9.0).abs() < 0.001);
    }

    #[test]
    fn a_curve_knows_nothing_of_before_it_began_and_of_after_it_ends() {
        let curve = Curve::through([(0.25, 2.0), (0.4, f32::NAN), (0.75, 2.0)]);

        assert_eq!(curve.at(0.2), None);
        assert_eq!(curve.at(0.5), Some(2.0));
        assert_eq!(curve.at(0.8), None);
        assert_eq!(curve.points().len(), 2);
    }

    #[test]
    fn a_curve_leaves_the_edges_of_its_frame_free() {
        let pixels = painted(&look(waves()));
        let alpha = |x: usize, y: usize| pixels.bytes[(y * 46 + x) * 4 + 3];

        assert!((0..26).all(|y| alpha(0, y) == 0 && alpha(45, y) == 0));
        assert!((0..46).all(|x| alpha(x, 0) == 0 && alpha(x, 25) < 4));
        assert!((0..46).any(|x| (0..26).any(|y| alpha(x, y) > 200)));
    }

    #[test]
    fn what_lies_below_a_curve_looks_as_faint_on_a_dark_ground_as_on_a_light_one() {
        let (dark, light) = (
            looks_like(0.22, grey(200), grey(20)),
            looks_like(0.22, grey(110), grey(250)),
        );

        assert!(dark < 0.12, "{dark}");
        assert!(light > 0.25, "{light}");
        assert_eq!(looks_like(0.22, grey(20), grey(20)), 0.22);
    }

    #[test]
    fn what_lies_below_a_curve_fades_without_stripes() {
        let level = Curve::through([(0.0, 1.0), (1.0, 1.0)]);
        let pixels = painted(&Look {
            size: Size {
                width: 200,
                height: 200,
            },
            ..look(level)
        });
        let mean = |y: usize| {
            let row = (20..180).map(|x| f32::from(pixels.bytes[(y * 200 + x) * 4 + 3]));

            row.sum::<f32>() / 160.0
        };
        let steps: Vec<f32> = (20..180).map(|y| mean(y) - mean(y + 1)).collect();

        assert!(steps.iter().all(|step| step.abs() < 0.5), "{steps:?}");
    }

    #[test]
    fn what_lies_under_a_curve_is_dashed_where_that_is_asked_for() {
        let level = || Curve::through([(0.0, 0.5), (1.0, 0.5)]);
        let inked = |is_dashed_below| {
            let under = look(Curve::through([(0.0, 0.0), (1.0, 0.0)]));
            let pixels = painted(&Look {
                graph: SoftGraph {
                    under: Some(level()),
                    is_dashed_below,
                    ..under.graph.clone()
                },
                ..under
            });

            (4..42)
                .filter(|x| (8..18).any(|y| pixels.bytes[(y * 46 + x) * 4 + 3] > 100))
                .count()
        };

        assert_eq!(inked(false), 38);
        assert!((15..32).contains(&inked(true)));
    }

    #[test]
    fn a_graph_that_looks_as_before_is_not_drawn_anew() {
        let level = |at: f32| Curve::through([(at - 1.0, 0.4), (at, 0.4), (at + 1.0, 0.4)]);
        let kept = Kept::default();

        let first = kept.drawn(look(level(0.5)));

        assert_eq!(kept.drawn(look(level(0.5))), first);
        assert_eq!(kept.drawn(look(level(0.25))), first);
        assert_ne!(kept.drawn(look(waves())), first);
    }
}
