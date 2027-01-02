use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Arc};

use unicode_segmentation::UnicodeSegmentation;
use vde_color::Matrix;
use vde_core::{Point, Rgb, Rgba, Seen, columns};
use vde_text::{Family, Fonts, Line, Voice};
use vde_vk::{Colours, Paint, Pane, Quad, Round, Stroke, Worn};
use vde_widgets::{
    Depth, Finish, Icon, Lettered, Rect, SetLine, Shape, Size, Tint, Word, falling_on,
};

use crate::{
    canvas::{light_of, plain_light_of},
    cells::{
        KeptCells, PlacedCells, RowAt,
        set::{SetInk, SetRow},
    },
    letters::{Mark, Marks, pixels_of, voice_of, voice_of_a_row},
    lines::{Asked, Dyes, KeptLines, Moves, Way},
    picture::Picture,
    pictures::Sent,
    scene::Sketched,
};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Stretch {
    from: (f32, f32),
    by: (f32, f32),
}

pub(crate) enum Step<'a> {
    Stroke(Stroke<'a>),
    Row(RowAt),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Ink {
    pub colour: [f32; 4],
    pub behind: f32,
}

pub(crate) struct Drawing<'s, 'a> {
    pub steps: &'s mut Vec<Step<'a>>,
    pub fonts: &'s mut Fonts,
    pub into_light: &'s Matrix,
    pub pictures: &'a HashMap<Sent, Picture>,
    pub coloured: &'a HashMap<usize, Colours>,
    pub cells: &'a RefCell<HashMap<usize, KeptCells>>,
    pub lines: &'s RefCell<KeptLines>,
    pub marks: &'s mut Marks,
    pub placed: &'a HashMap<usize, PlacedCells>,
    pub is_cut_round: bool,
}

impl Ink {
    pub fn of(into_light: &Matrix, tint: Tint, behind: Rgb) -> Self {
        const BRIGHTNESS_OF_PLAIN_LIGHT: [f64; 3] = [0.2126, 0.7152, 0.0722];

        let light = plain_light_of(Rgba::from(behind));

        Self {
            colour: light_of_a_tint(into_light, tint),
            behind: light
                .iter()
                .zip(BRIGHTNESS_OF_PLAIN_LIGHT)
                .map(|(part, share)| part * share)
                .sum::<f64>() as f32,
        }
    }
}

impl Dyes<'_> {
    fn ink_at(&self, from: usize) -> Ink {
        let Self {
            line,
            behind,
            into_light,
        } = self;
        let after = line.inks.partition_point(|(part, _)| part.end <= from);

        let colour = line
            .inks
            .get(after)
            .filter(|(part, _)| part.contains(&from))
            .map_or(line.colour, |(_, colour)| *colour);

        Ink::of(into_light, Tint::solid(colour), *behind)
    }
}

impl Stretch {
    pub fn is_none(self) -> bool {
        self.by == Self::NONE.by
    }

    pub const NONE: Self = Self {
        from: (0.0, 0.0),
        by: (1.0, 1.0),
    };

    pub fn applied_to(self, [x, y, width, height]: [f32; 4]) -> [f32; 4] {
        if self.by == Self::NONE.by {
            return [x, y, width, height];
        }

        [
            self.from.0 + (x - self.from.0) * self.by.0,
            self.from.1 + (y - self.from.1) * self.by.1,
            width * self.by.0,
            height * self.by.1,
        ]
    }

    fn stretches(self, step: &mut Step<'_>) {
        match step {
            Step::Row(row) => row.stretch = self,

            Step::Stroke(Stroke::Quad(quad)) => {
                let scale = self.by.0.min(self.by.1);

                quad.area = match quad.paint {
                    Paint::Deep { scale, .. } => {
                        let [x, y, width, height] = quad.area;
                        let around = Paint::around_what_is_deep(scale);

                        let within = Rect::new(x, y, width, height).inset(around);

                        let to = self.applied_to([within.x, within.y, within.width, within.height]);
                        let [x, y, width, height] = to;

                        let whole = Rect::new(x, y, width, height).inset(-around);

                        [whole.x, whole.y, whole.width, whole.height]
                    }

                    _ => self.applied_to(quad.area),
                };
                quad.corner *= scale;

                if let Paint::Satin { from, reach, .. } | Paint::LitEdge { from, reach, .. } =
                    &mut quad.paint
                {
                    *from *= self.by.1;
                    *reach *= self.by.1;
                }

                if let Paint::Wedge {
                    inner,
                    outer,
                    edge,
                    dash,
                    ..
                } = &mut quad.paint
                {
                    *inner *= scale;
                    *outer *= scale;
                    *edge *= scale;
                    *dash *= scale;
                }
            }

            Step::Stroke(
                Stroke::Picture { area, .. }
                | Stroke::Yuv { area, .. }
                | Stroke::Letter { area, .. }
                | Stroke::Blurred(Pane { area, .. }),
            ) => {
                *area = self.applied_to(*area);
            }

            Step::Stroke(Stroke::Within(Some(within))) => {
                *within = self
                    .applied_to(within.map(|side| side as f32))
                    .map(|side| side.round() as i32);
            }

            Step::Stroke(Stroke::Within(None) | Stroke::Round(_) | Stroke::Text { .. }) => {}
        }
    }
}

impl<'a> Drawing<'_, 'a> {
    pub fn draw(&mut self, sketched: &Sketched) {
        let first = self.steps.len();
        let stretch = Stretch {
            from: sketched.from,
            by: sketched.stretched,
        };

        self.draw_as_it_is(sketched);

        if stretch.by != Stretch::NONE.by {
            for step in &mut self.steps[first..] {
                stretch.stretches(step);
            }
        }
    }

    fn draw_as_it_is(&mut self, sketched: &Sketched) {
        let Sketched {
            shapes,
            from,
            scale,
            stretched,
        } = sketched;
        let placed = |rect: &Rect| rect.moved(from.0, from.1);

        for (at, shape) in shapes.iter().enumerate() {
            match shape {
                Shape::Moving(_) | Shape::Island(_) | Shape::Mainland(_) => {}

                Shape::Picture {
                    rect,
                    picture,
                    opacity,
                } if let Some(cells) = self.placed.get(&picture.number()) => {
                    self.draw_cells(cells, placed(rect), *opacity, *scale);
                }

                Shape::Picture {
                    rect,
                    picture,
                    opacity,
                } => {
                    let sent = Sent::of(picture, rect);
                    let colours = self.coloured.get(&picture.number());
                    let rect = placed(rect);

                    if let Some(picture) = self.pictures.get(&sent) {
                        self.steps.push(Step::Stroke(Stroke::Picture {
                            area: [rect.x, rect.y, rect.width, rect.height],
                            seen: Seen::WHOLE,
                            opacity: *opacity,
                            stored: vde_vk::Stored::AS_USUAL,
                            colours,
                            texture: &picture.texture,
                            content: None,
                        }));
                    }
                }

                Shape::ClipTo(within) => {
                    self.steps
                        .push(Step::Stroke(Stroke::Within(within.as_ref().map(
                            |within| {
                                let within = placed(within);

                                [
                                    within.x.round(),
                                    within.y.round(),
                                    within.width.round(),
                                    within.height.round(),
                                ]
                                .map(|side| side as i32)
                            },
                        ))));
                }

                Shape::Fill { rect, tint, radius } => match tint.finish {
                    Finish::Flat => self.quad(placed(rect), *tint, *radius, Paint::Flat),

                    Finish::Surface => {
                        let falling = falling_on(tint.colour);
                        let [red, green, blue, _] = self.light(Tint::solid(falling.top));

                        let paint = Paint::Satin {
                            top: [red, green, blue],
                            from: below_the_top(rect, *scale),
                            reach: falling.reach * *scale,
                        };

                        self.quad(placed(rect), *tint, *radius, paint);
                    }

                    Finish::Deep(depth) => {
                        self.stands_out(placed(rect), (*tint, depth), *radius, *scale);
                    }
                },

                Shape::Border {
                    rect,
                    tint,
                    radius,
                    width,
                } => {
                    let paint = if tint.finish == Finish::Surface {
                        let falling = falling_on(tint.colour);

                        Paint::LitEdge {
                            width: *width,
                            brighter: self.brighter_by(tint.colour, falling.top),
                            from: rect.y.max(0.0),
                            reach: falling.reach * *scale,
                        }
                    } else {
                        Paint::Edge { width: *width }
                    };

                    self.quad(placed(rect), *tint, *radius, paint);
                }

                Shape::Wedge {
                    rect,
                    inner,
                    outer,
                    start,
                    sweep,
                    edge,
                    dash,
                    tint,
                } => {
                    if *sweep > 0.0 && *outer > *inner {
                        self.quad(
                            placed(rect),
                            *tint,
                            0.0,
                            Paint::Wedge {
                                inner: *inner,
                                outer: *outer,
                                start: *start,
                                sweep: *sweep,
                                edge: *edge,
                                dash: *dash,
                            },
                        );
                    }
                }

                Shape::Light {
                    rect,
                    tint,
                    radius,
                    middle,
                    reach,
                    gaps,
                } => self.quad(
                    placed(rect),
                    *tint,
                    *radius,
                    Paint::Light {
                        middle: *middle,
                        reach: *reach,
                        shown: gaps.map_or(0.0, |gaps| gaps.shown),
                        step: gaps.map_or(0.0, |gaps| gaps.step),
                    },
                ),

                Shape::Shadow { rect, reach, tint } => {
                    let card = seen_through_above(rect, shapes.get(at + 1))
                        .filter(|_| !self.is_cut_round && *stretched == Stretch::NONE.by);

                    if let Some((card, corner)) = card {
                        let Rect {
                            x,
                            y,
                            width,
                            height,
                        } = placed(&card);

                        self.rounds(Some(Round {
                            window: [x, y, width, height],
                            corner,
                            opacity: 1.0,
                        }));
                    }

                    self.quad(
                        placed(rect).inset(-reach),
                        *tint,
                        0.0,
                        Paint::Shade {
                            reach: *reach,
                            corner: reach / 2.0,
                            is_of_the_window: card.is_some(),
                        },
                    );

                    if card.is_some() {
                        self.rounds(None);
                    }
                }

                Shape::Text {
                    x,
                    y,
                    text,
                    size,
                    tint,
                    behind,
                    is_bold,
                } => {
                    let ink = self.ink(*tint, *behind);
                    let voice = voice_of(*size, *is_bold, *scale);
                    let at = (from.0 + x, from.1 + y);

                    if size.is_fixed() {
                        let width = self.fonts.metrics(&voice).width;

                        self.write_in_cells(text, at, &voice, width, ink);
                    } else {
                        self.write(text, at, &voice, ink);
                    }
                }

                Shape::Named {
                    rect,
                    family,
                    tint,
                    behind,
                } => {
                    let ink = self.ink(*tint, *behind);
                    let plain = voice_of(Size::Plain, false, *scale);
                    let voice = if self.fonts.is_installed(family) {
                        Voice {
                            family: Family::Named(family.clone()),
                            ..plain
                        }
                    } else {
                        plain
                    };
                    let rect = placed(rect);
                    let metrics = self.fonts.metrics(&voice);

                    let top = rect.y.round() + ((rect.height + metrics.capital) / 2.0).round()
                        - metrics.baseline;

                    self.write(family, (rect.x, top), &voice, ink);
                }

                Shape::Sample(sample) => {
                    let is_ours = sample.family.is_empty();

                    if !is_ours && !self.fonts.is_installed(&sample.family) && sample.file.is_none()
                    {
                        continue;
                    }

                    let ink = self.ink(sample.tint, sample.behind);
                    let voice = Voice {
                        weight: sample.weight,
                        ..Voice::of(
                            if is_ours {
                                Family::Interface
                            } else {
                                Family::Named(Arc::clone(&sample.family))
                            },
                            sample.pixels * *scale,
                        )
                        .slanted_if(sample.is_slanted)
                        .with_axes(Arc::clone(&sample.axes))
                        .with_features(Arc::clone(&sample.features))
                        .from_file(sample.file.clone())
                    };
                    let rect = placed(&sample.rect);
                    let metrics = self.fonts.metrics(&voice);

                    let top = rect.y.round() + ((rect.height + metrics.capital) / 2.0).round()
                        - metrics.baseline;
                    let x = if sample.centred {
                        let line = self.fonts.line(&sample.text, &voice);

                        rect.x + ((rect.width - line.width) / 2.0).round()
                    } else {
                        rect.x
                    };

                    self.write(&sample.text, (x, top), &voice, ink);
                }

                Shape::Specimen {
                    rect,
                    words,
                    lettered,
                    behind,
                    opacity,
                } => self.write_a_specimen(
                    placed(rect),
                    words,
                    lettered,
                    (*behind, *opacity, *scale),
                ),

                Shape::Line {
                    rect,
                    line,
                    behind,
                    opacity,
                } => self.write_a_line(placed(rect), line, (*behind, *opacity, *scale)),

                Shape::Icon {
                    rect,
                    icon,
                    tint,
                    behind,
                } => {
                    let ink = self.ink(*tint, *behind);

                    self.draw_an_icon(placed(rect), *icon, ink);
                }
            }
        }

        self.steps.push(Step::Stroke(Stroke::Within(None)));
    }

    fn rounds(&mut self, round: Option<Round>) {
        self.steps.push(Step::Stroke(Stroke::Round(round)));
    }

    pub(crate) fn quad(&mut self, rect: Rect, tint: Tint, radius: f32, paint: Paint) {
        if rect.width <= 0.0 || rect.height <= 0.0 || tint.opacity <= 0.0 {
            return;
        }

        self.steps.push(Step::Stroke(Stroke::Quad(Quad {
            area: [rect.x, rect.y, rect.width, rect.height],
            colour: self.light(tint),
            corner: radius.min(rect.width / 2.0).min(rect.height / 2.0),
            paint,
        })));
    }

    fn stands_out(&mut self, rect: Rect, (tint, depth): (Tint, Depth), radius: f32, scale: f32) {
        const TOO_LOW_FOR_A_RIM: f32 = 9.0;

        let relief = depth.as_tall_as(rect.height / scale).relief_of(tint.colour);
        let low = Tint {
            colour: relief.low,
            ..tint
        };
        let [red, green, blue, _] = self.light(Tint::solid(relief.top));

        let is_sunk = relief.within > 0.0;
        let is_low = rect.width.min(rect.height) < TOO_LOW_FOR_A_RIM * scale;

        let has_no_edge = is_low && !is_sunk;
        let paint = Paint::Deep {
            top: [red, green, blue],
            rim: if is_low { [0.0; 2] } else { relief.rim },
            within: relief.within,
            below: if has_no_edge { 0.0 } else { relief.below },
            scale,
        };

        if rect.width <= 0.0 || rect.height <= 0.0 {
            return;
        }

        self.steps.push(Step::Stroke(Stroke::Quad(Quad {
            area: {
                let around = rect.inset(-Paint::around_what_is_deep(scale));

                [around.x, around.y, around.width, around.height]
            },
            colour: self.light(low),
            corner: radius.min(rect.width / 2.0).min(rect.height / 2.0),
            paint,
        })));
    }

    fn brighter_by(&self, colour: Rgb, lit: Rgb) -> f32 {
        let green = |colour: Rgb| self.light(Tint::solid(colour))[1];
        let (rests, lit) = (green(colour), green(lit));

        (lit - rests) / (1.0 - rests).max(0.01)
    }

    pub(crate) fn light(&self, tint: Tint) -> [f32; 4] {
        light_of_a_tint(self.into_light, tint)
    }

    pub(crate) fn ink(&self, tint: Tint, behind: Rgb) -> Ink {
        Ink::of(self.into_light, tint, behind)
    }

    fn write(&mut self, text: &str, at: (f32, f32), voice: &Voice, ink: Ink) {
        self.write_by(Way::Whole, text, at, voice, ink);
    }

    fn write_in_cells(&mut self, text: &str, at: (f32, f32), voice: &Voice, width: f32, ink: Ink) {
        self.write_by(Way::InCells { width }, text, at, voice, ink);
    }

    fn write_by(&mut self, way: Way, text: &str, (x, y): (f32, f32), voice: &Voice, ink: Ink) {
        let asked = Asked {
            text,
            voice,
            way,
            left: x.round(),
            top: y.round(),
            dyes: None,
        };
        let worn = Worn::Anew {
            colour: ink.colour,
            behind: ink.behind,
        };

        self.lay_a_line(&asked, worn);
    }

    fn lay_a_line(&mut self, asked: &Asked<'_>, worn: Worn) {
        let row = self.line(asked);
        let at = Point {
            x: asked.left as i32,
            y: asked.top as i32,
        };

        self.lay_a_row(row, at, worn);
    }

    fn lay_a_row(&mut self, row: Rc<SetRow>, at: Point, worn: Worn) {
        if !row.inks.is_empty() {
            self.steps.push(Step::Row(RowAt {
                row,
                at,
                worn,
                under_the_cursor: None,
                stretch: Stretch::NONE,
            }));
        }
    }

    fn line(&mut self, asked: &Asked<'_>) -> Rc<SetRow> {
        let mut lines = self.lines.borrow_mut();

        if let Some(known) = lines.line(asked) {
            return known;
        }

        let (left, top) = (asked.left as i32, asked.top as i32);
        let baseline = asked.top + self.fonts.metrics(asked.voice).baseline;
        let (mut inks, farthest) = self.inks_of(asked, baseline);

        let moves = Moves {
            across_as_far_as: farthest.filter(|farthest| asked.left.abs() <= *farthest),
            down: inks.iter().all(|ink| ink.at.y == baseline as i32),
        };

        for ink in &mut inks {
            ink.at.x = ink.at.x.saturating_sub(left);
            ink.at.y = ink.at.y.saturating_sub(top);
        }

        let row = Rc::new(SetRow::of(inks));

        lines.keep(asked, &row, moves);
        row
    }

    fn inks_of(&mut self, asked: &Asked<'_>, baseline: f32) -> (Vec<SetInk>, Option<f32>) {
        let &Asked {
            text, voice, left, ..
        } = asked;
        let marks = &mut *self.marks;
        let mut set = |line: &Line, left: f32| -> Vec<SetInk> {
            line.glyphs_from(left, baseline)
                .map(|glyph| SetInk {
                    mark: marks.id_of(Mark::Glyph(glyph.id)),
                    at: glyph.at,
                    column: 0,
                    ink: asked
                        .dyes
                        .map_or_else(Ink::default, |dyes| dyes.ink_at(glyph.from)),
                })
                .collect()
        };

        let (line, cells) = match asked.way {
            Way::Whole => (self.fonts.line(text, voice), None),
            Way::InColumns(columns) => (self.fonts.line_in_columns(text, voice, columns), None),
            Way::InCells { width } => (Arc::default(), Some(width)),
        };

        let Some(width) = cells else {
            return (
                set(&line, left),
                line.farthest_where_its_glyphs_stay_the_same(),
            );
        };
        let mut inks = Vec::new();
        let (mut begins, mut taken) = (left, 0.0);
        let mut farthest = (width.fract() == 0.0).then_some(f32::MAX);

        for cell in text.graphemes(true) {
            let line = self.fonts.line(cell, voice);
            let wide = cell.chars().map(columns).sum::<usize>() as f32 * width;

            inks.extend(set(&line, begins));
            farthest = farthest
                .zip(line.farthest_where_its_glyphs_stay_the_same())
                .map(|(farthest, of_the_cell)| farthest.min(of_the_cell - taken));
            begins += wide;
            taken += wide;
        }

        (inks, farthest)
    }

    fn write_a_specimen(
        &mut self,
        rect: Rect,
        words: &[Word],
        lettered: &Lettered,
        (behind, opacity, scale): (Rgb, f32, f32),
    ) {
        let family = |name: &Arc<str>| {
            if name.is_empty() {
                Family::Fixed
            } else {
                Family::Named(name.clone())
            }
        };
        let voice = Voice {
            weight: lettered.weight,
            features: lettered.features.clone(),
            ..Voice::of(family(&lettered.family), pixels_of(lettered.points, scale))
        };

        let bold = Voice {
            family: family(lettered.bold.as_ref().unwrap_or(&lettered.family)),
            weight: lettered.bold_weight,
            ..voice.clone()
        };
        let metrics = self.fonts.metrics(&voice);
        let width = (metrics.width + lettered.letter_spacing).max(1.0);
        let height = (metrics.height + lettered.line_spacing).max(1.0);
        let rows = words.iter().map(|word| word.row + 1).max().unwrap_or(0);

        let spare = rect.height - height * rows as f32;
        let top = (rect.y + (spare / 2.0).max(0.0)).round();

        for word in words {
            let ink = self.ink(Tint::solid(word.colour).faded(opacity), behind);
            let at = (
                rect.x + width * word.column as f32,
                top + height * word.row as f32,
            );
            let voice = if word.is_bold { &bold } else { &voice };

            self.write_in_cells(&word.text, at, voice, width, ink);
        }
    }

    fn write_a_line(
        &mut self,
        rect: Rect,
        line: &SetLine,
        (behind, opacity, scale): (Rgb, f32, f32),
    ) {
        let voice = voice_of_a_row(line.font, scale).bold_if(line.is_bold);
        let asked = Asked {
            text: &line.text,
            voice: &voice,
            way: Way::InColumns(line.columns),
            left: rect.x.round(),
            top: rect.y.round(),
            dyes: Some(Dyes {
                line,
                behind,
                into_light: self.into_light,
            }),
        };
        let worn = Worn::AsWritten {
            opacity: opacity.clamp(0.0, 1.0),
        };

        self.lay_a_line(&asked, worn);
    }

    fn draw_an_icon(&mut self, rect: Rect, icon: Icon, ink: Ink) {
        let side = rect.width.abs().min(rect.height).round().max(0.0) as u32;
        let mark = self.marks.id_of(if rect.width < 0.0 {
            Mark::IconTurnedRound(icon, side)
        } else {
            Mark::Icon(icon, side)
        });
        let row = self.lines.borrow_mut().icon(mark);
        let at = Point {
            x: rect.x.min(rect.right()).round() as i32,
            y: rect.y.round() as i32,
        };
        let worn = Worn::Anew {
            colour: ink.colour,
            behind: ink.behind,
        };

        self.lay_a_row(row, at, worn);
    }
}

fn below_the_top(rect: &Rect, scale: f32) -> f32 {
    const PATCH: f32 = 24.0;
    const BELOW_A_BAR: f32 = 60.0;

    let begins_by_itself = rect.width.min(rect.height) >= PATCH * scale
        && (rect.y > BELOW_A_BAR * scale || rect.x.min(rect.y) > 0.0);

    if begins_by_itself {
        0.0
    } else {
        rect.y.max(0.0)
    }
}

fn light_of_a_tint(into_light: &Matrix, tint: Tint) -> [f32; 4] {
    let [red, green, blue] = light_of(into_light, Rgba::from(tint.colour));

    [red, green, blue, tint.opacity.clamp(0.0, 1.0)]
}

fn seen_through_above(shadow: &Rect, next: Option<&Shape>) -> Option<(Rect, f32)> {
    const SOLID: f32 = 0.999;
    const HARDLY_ROUND: f32 = 0.01;

    match next {
        Some(Shape::Fill { rect, tint, radius }) if tint.opacity < SOLID => {
            let (across, down) = (
                shadow.x + shadow.width / 2.0,
                shadow.y + shadow.height / 2.0,
            );

            rect.holds(across, down)
                .then_some((*rect, radius.max(HARDLY_ROUND)))
        }

        _ => None,
    }
}
