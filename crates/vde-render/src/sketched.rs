use std::{cell::RefCell, collections::HashMap, sync::Arc};

use unicode_segmentation::UnicodeSegmentation;
use vde_color::Matrix;
use vde_core::{Point, Rgb, Rgba, Seen, columns};
use vde_text::{Family, Fonts, Line, Voice};
use vde_vk::{Colours, Paint, Pane, Quad, Round, Stroke};
use vde_widgets::{Icon, Lettered, Rect, SetLine, Shape, Size, Tint, Word};

use crate::{
    canvas::{light_of, plain_light_of},
    cells::{KeptCells, PlacedCells, RowAt},
    letters::{Mark, pixels_of, voice_of, voice_of_a_row},
    picture::Picture,
    pictures::Sent,
    scene::Sketched,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Stretch {
    from: (f32, f32),
    by: (f32, f32),
}

pub(crate) struct Inked {
    pub mark: Mark,
    pub at: Point,
    pub colour: [f32; 4],
    pub behind: f32,
    pub stretch: Stretch,
}

pub(crate) enum Step<'a> {
    Stroke(Stroke<'a>),
    Ink(Inked),
    Row(RowAt),
}

#[derive(Clone, Copy, Debug, PartialEq)]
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
    pub placed: &'a HashMap<usize, PlacedCells>,
    pub is_cut_round: bool,
}

impl Stretch {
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
            Step::Ink(inked) => inked.stretch = self,
            Step::Row(row) => row.lies.stretch = self,

            Step::Stroke(Stroke::Quad(quad)) => {
                let scale = self.by.0.min(self.by.1);

                quad.area = self.applied_to(quad.area);
                quad.corner *= scale;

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

            Step::Stroke(Stroke::Within(None) | Stroke::Round(_) | Stroke::Letters { .. }) => {}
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

                Shape::Fill { rect, tint, radius } => {
                    self.quad(placed(rect), *tint, *radius, Paint::Flat);
                }

                Shape::Border {
                    rect,
                    tint,
                    radius,
                    width,
                } => self.quad(placed(rect), *tint, *radius, Paint::Edge { width: *width }),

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

    pub(crate) fn light(&self, tint: Tint) -> [f32; 4] {
        let [red, green, blue] = light_of(self.into_light, Rgba::from(tint.colour));

        [red, green, blue, tint.opacity.clamp(0.0, 1.0)]
    }

    pub(crate) fn ink(&self, tint: Tint, behind: Rgb) -> Ink {
        const BRIGHTNESS_OF_PLAIN_LIGHT: [f64; 3] = [0.2126, 0.7152, 0.0722];

        let light = plain_light_of(Rgba::from(behind));

        Ink {
            colour: self.light(tint),
            behind: light
                .iter()
                .zip(BRIGHTNESS_OF_PLAIN_LIGHT)
                .map(|(part, share)| part * share)
                .sum::<f64>() as f32,
        }
    }

    fn write(&mut self, text: &str, (x, y): (f32, f32), voice: &Voice, ink: Ink) {
        let baseline = self.fonts.metrics(voice).baseline;
        let line = self.fonts.line(text, voice);

        self.set(&line, (x.round(), y.round() + baseline), ink);
    }

    fn write_in_cells(
        &mut self,
        text: &str,
        (x, y): (f32, f32),
        voice: &Voice,
        width: f32,
        ink: Ink,
    ) {
        let baseline = y.round() + self.fonts.metrics(voice).baseline;
        let mut left = x.round();

        for cell in text.graphemes(true) {
            let line = self.fonts.line(cell, voice);

            self.set(&line, (left, baseline), ink);
            left += cell.chars().map(columns).sum::<usize>() as f32 * width;
        }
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
            family: family(&lettered.family),
            pixels: pixels_of(lettered.points, scale),
            weight: lettered.weight,
            is_slanted: false,
            features: lettered.features.clone(),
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
        let baseline = rect.y.round() + self.fonts.metrics(&voice).baseline;
        let set = self.fonts.line_in_columns(&line.text, &voice, line.columns);

        for glyph in set.glyphs_from(rect.x.round(), baseline) {
            let after = line
                .inks
                .partition_point(|(part, _)| part.end <= glyph.from);
            let colour = line
                .inks
                .get(after)
                .filter(|(part, _)| part.contains(&glyph.from))
                .map_or(line.colour, |(_, colour)| *colour);
            let ink = self.ink(Tint::solid(colour).faded(opacity), behind);

            self.steps.push(Step::Ink(Inked {
                mark: Mark::Glyph(glyph.id),
                at: glyph.at,
                colour: ink.colour,
                behind: ink.behind,
                stretch: Stretch::NONE,
            }));
        }
    }

    fn set(&mut self, line: &Line, (x, baseline): (f32, f32), ink: Ink) {
        let marks = line.glyphs_from(x, baseline).map(|glyph| {
            Step::Ink(Inked {
                mark: Mark::Glyph(glyph.id),
                at: glyph.at,
                colour: ink.colour,
                behind: ink.behind,
                stretch: Stretch::NONE,
            })
        });

        self.steps.extend(marks);
    }

    fn draw_an_icon(&mut self, rect: Rect, icon: Icon, ink: Ink) {
        let side = rect.width.abs().min(rect.height).round().max(0.0) as u32;
        let is_turned_round = rect.width < 0.0;

        self.steps.push(Step::Ink(Inked {
            mark: if is_turned_round {
                Mark::IconTurnedRound(icon, side)
            } else {
                Mark::Icon(icon, side)
            },
            at: Point {
                x: rect.x.min(rect.right()).round() as i32,
                y: rect.y.round() as i32,
            },
            colour: ink.colour,
            behind: ink.behind,
            stretch: Stretch::NONE,
        }));
    }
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
