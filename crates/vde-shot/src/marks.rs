use std::sync::Arc;

use vde_core::{LetterSpan, Pixels, Point, Rect, Rgb};
use vde_toolkit::{
    config::{Backing, Filling, Stroked},
    render::{Family, Fonts, Voice},
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct At {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stamp {
    pub area: Rect,
    pub covered: Arc<[u8]>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Round {
        from: At,
        to: At,
        radius: f32,
    },
    Triangle([At; 3]),
    Boxed {
        from: At,
        to: At,
        rounding: f32,
        rim: Option<f32>,
    },
    Oval {
        middle: At,
        across: f32,
        down: f32,
    },
    Stamp(Stamp),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub colour: Rgb,
    pub opacity: f32,
    pub shapes: Vec<Shape>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Painted(Vec<Layer>),
    Numbered(Vec<Layer>),
    Pixelated { area: Rect, cell: i32 },
    Blurred { area: Rect, cell: i32 },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    Select,
    Crop,
    Pen,
    Highlighter,
    Line,
    #[default]
    Arrow,
    Box,
    Ellipse,
    Text,
    Number,
    Pixelate,
    Blur,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Brush {
    pub tool: Tool,
    pub colour: Rgb,
    pub thickness: Stroked,
    pub filling: Filling,
    pub is_rounded: bool,
    pub is_dashed: bool,
    pub letters: u32,
    pub is_bold: bool,
    pub backing: Backing,
    pub unit: f32,
}

#[derive(Debug)]
pub struct Written {
    pub mark: Mark,
    pub width: f32,
    pub line: f32,
    pub height: f32,
}

impl At {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn rounded(self) -> Self {
        Self::new(self.x.round(), self.y.round())
    }

    pub fn distance(self, to: Self) -> f32 {
        (to.x - self.x).hypot(to.y - self.y)
    }

    pub fn moved(self, x: f32, y: f32) -> Self {
        Self::new(self.x + x, self.y + y)
    }

    fn distance_to_the_line(self, from: Self, to: Self) -> f32 {
        let (along_x, along_y) = (to.x - from.x, to.y - from.y);

        let length = along_x * along_x + along_y * along_y;

        let share = if length > 0.0 {
            (((self.x - from.x) * along_x + (self.y - from.y) * along_y) / length).clamp(0.0, 1.0)
        } else {
            0.0
        };

        self.distance(from.moved(along_x * share, along_y * share))
    }
}

impl Shape {
    pub fn bounds(&self) -> Rect {
        let around = |points: &[At], reach: f32| {
            let least = |part: fn(&At) -> f32| points.iter().map(part).fold(f32::MAX, f32::min);
            let most = |part: fn(&At) -> f32| points.iter().map(part).fold(f32::MIN, f32::max);
            let left = (least(|at| at.x) - reach - 1.0).floor() as i32;
            let top = (least(|at| at.y) - reach - 1.0).floor() as i32;
            let right = (most(|at| at.x) + reach + 1.0).ceil() as i32;
            let bottom = (most(|at| at.y) + reach + 1.0).ceil() as i32;

            Rect::new(left, top, right - left, bottom - top)
        };

        match self {
            Self::Round { from, to, radius } => around(&[*from, *to], *radius),
            Self::Triangle(corners) => around(corners, 0.0),
            Self::Boxed { from, to, rim, .. } => around(&[*from, *to], rim.unwrap_or_default()),

            Self::Oval {
                middle,
                across,
                down,
            } => around(
                &[middle.moved(-across, -down), middle.moved(*across, *down)],
                0.0,
            ),
            Self::Stamp(stamp) => stamp.area,
        }
    }

    pub fn distance(&self, at: At) -> f32 {
        match self {
            Self::Round { from, to, radius } => at.distance_to_the_line(*from, *to) - radius,

            Self::Triangle([first, second, third]) => {
                let sides = [(first, second), (second, third), (third, first)];
                let turns = sides.map(|(from, to)| {
                    (to.x - from.x) * (at.y - from.y) - (to.y - from.y) * (at.x - from.x)
                });
                let nearest = sides
                    .map(|(from, to)| at.distance_to_the_line(*from, *to))
                    .into_iter()
                    .fold(f32::MAX, f32::min);
                let is_within =
                    turns.iter().all(|turn| *turn >= 0.0) || turns.iter().all(|turn| *turn <= 0.0);

                if is_within { -nearest } else { nearest }
            }

            Self::Boxed {
                from,
                to,
                rounding,
                rim,
            } => {
                let half = At::new((to.x - from.x) / 2.0, (to.y - from.y) / 2.0);
                let rounding = rounding.min(half.x).min(half.y);

                let across = (at.x - from.x - half.x).abs() - half.x + rounding;
                let down = (at.y - from.y - half.y).abs() - half.y + rounding;

                let outside = across.max(0.0).hypot(down.max(0.0));
                let away = outside + across.max(down).min(0.0) - rounding;

                rim.map_or(away, |rim| away.abs() - rim)
            }

            Self::Oval {
                middle,
                across,
                down,
            } => {
                let (across, down) = (across.max(0.5), down.max(0.5));
                let (x, y) = (at.x - middle.x, at.y - middle.y);

                let share = (x / across).hypot(y / down);
                let steep = (x / (across * across)).hypot(y / (down * down));

                if steep > 0.0 {
                    share * (share - 1.0) / steep
                } else {
                    -across.min(down)
                }
            }

            Self::Stamp(_) => f32::MAX,
        }
    }

    pub fn cover(&self, area: Rect, mask: &mut [u8]) {
        let Some(part) = self.bounds().shared_with(&area) else {
            return;
        };
        let across = area.size.width as usize;

        for y in part.origin.y..part.bottom() {
            let row = (y - area.origin.y) as usize * across;

            for x in part.origin.x..part.right() {
                let covered = match self {
                    Self::Stamp(stamp) => {
                        let at = (y - stamp.area.origin.y) * stamp.area.size.width
                            + (x - stamp.area.origin.x);

                        stamp.covered[at as usize]
                    }

                    _ => {
                        let at = At::new(x as f32 + 0.5, y as f32 + 0.5);

                        ((0.5 - self.distance(at)).clamp(0.0, 1.0) * 255.0).round() as u8
                    }
                };
                let held = &mut mask[row + (x - area.origin.x) as usize];

                *held = (*held).max(covered);
            }
        }
    }
}

impl Mark {
    pub fn bounds(&self) -> Rect {
        if let Self::Pixelated { area, .. } | Self::Blurred { area, .. } = self {
            return *area;
        }

        self.layers()
            .iter()
            .flat_map(|layer| &layer.shapes)
            .map(Shape::bounds)
            .reduce(|one, other| joined(&one, &other))
            .unwrap_or_default()
    }

    pub fn layers(&self) -> &[Layer] {
        match self {
            Self::Painted(layers) | Self::Numbered(layers) => layers,
            Self::Pixelated { .. } | Self::Blurred { .. } => &[],
        }
    }

    pub fn looks_like(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Pixelated { cell, .. }, Self::Pixelated { cell: known, .. })
            | (Self::Blurred { cell, .. }, Self::Blurred { cell: known, .. }) => cell == known,

            (Self::Pixelated { .. } | Self::Blurred { .. }, _)
            | (_, Self::Pixelated { .. } | Self::Blurred { .. }) => false,

            _ => {
                let looks = |mark: &Self| {
                    mark.layers()
                        .iter()
                        .map(|layer| (layer.colour, layer.opacity.to_bits()))
                        .collect::<Vec<_>>()
                };

                looks(self) == looks(other)
            }
        }
    }
}

impl Brush {
    pub const fn width(self) -> f32 {
        self.unit
            * match self.thickness {
                Stroked::Thin => 3.0,
                Stroked::Medium => 6.0,
                Stroked::Thick => 12.0,
            }
    }

    pub const fn marker(self) -> f32 {
        self.unit
            * match self.thickness {
                Stroked::Thin => 14.0,
                Stroked::Medium => 24.0,
                Stroked::Thick => 40.0,
            }
    }

    const fn height_of_letters(self) -> f32 {
        self.unit * self.letters as f32
    }

    pub const fn dot(self) -> f32 {
        self.unit
            * match self.thickness {
                Stroked::Thin => 12.0,
                Stroked::Medium => 18.0,
                Stroked::Thick => 26.0,
            }
    }

    pub fn cell(self) -> i32 {
        let cell = match self.thickness {
            Stroked::Thin => 24.0,
            Stroked::Medium => 36.0,
            Stroked::Thick => 56.0,
        };

        (cell * self.unit).round() as i32
    }

    fn body(self, from: At, to: At) -> Shape {
        let area = [
            At::new(from.x.min(to.x), from.y.min(to.y)),
            At::new(from.x.max(to.x), from.y.max(to.y)),
        ];
        let [from, to] = area;

        if self.tool == Tool::Ellipse {
            Shape::Oval {
                middle: At::new((from.x + to.x) / 2.0, (from.y + to.y) / 2.0),
                across: (to.x - from.x) / 2.0,
                down: (to.y - from.y) / 2.0,
            }
        } else {
            Shape::Boxed {
                from,
                to,
                rounding: self.rounding(),
                rim: None,
            }
        }
    }

    fn line_of(self, path: &[At]) -> Vec<Shape> {
        const DASH_BY_WIDTH: f32 = 2.5;

        let radius = self.width() / 2.0;

        if self.is_dashed {
            dashed(path, radius, self.width() * DASH_BY_WIDTH)
        } else {
            stroke(path, radius)
        }
    }

    fn rim(self, from: At, to: At) -> Vec<Shape> {
        let radius = self.width() / 2.0;

        if self.is_dashed {
            return self.line_of(&self.outline(from, to));
        }

        match self.body(from, to) {
            Shape::Boxed {
                from, to, rounding, ..
            } => vec![Shape::Boxed {
                from,
                to,
                rounding,
                rim: Some(radius),
            }],

            _ => stroke(&self.outline(from, to), radius),
        }
    }

    fn outline(self, from: At, to: At) -> Vec<At> {
        const STEPS_OF_A_CORNER: usize = 8;

        let (from, to) = (
            At::new(from.x.min(to.x), from.y.min(to.y)),
            At::new(from.x.max(to.x), from.y.max(to.y)),
        );

        if self.tool == Tool::Ellipse {
            return ellipse(from, to);
        }

        let rounding = self
            .rounding()
            .min((to.x - from.x) / 2.0)
            .min((to.y - from.y) / 2.0);
        let corners = [
            (At::new(to.x - rounding, from.y + rounding), 3),
            (At::new(to.x - rounding, to.y - rounding), 0),
            (At::new(from.x + rounding, to.y - rounding), 1),
            (At::new(from.x + rounding, from.y + rounding), 2),
        ];

        let mut outline: Vec<At> = corners
            .into_iter()
            .flat_map(|(middle, quarter)| {
                (0..=STEPS_OF_A_CORNER).map(move |step| {
                    let turns = quarter as f32 + step as f32 / STEPS_OF_A_CORNER as f32;
                    let angle = turns * std::f32::consts::FRAC_PI_2;

                    middle.moved(rounding * angle.cos(), rounding * angle.sin())
                })
            })
            .collect();

        outline.extend(outline.first().copied());
        outline
    }

    fn rounding(self) -> f32 {
        const ROUND: f32 = 16.0;

        if self.is_rounded {
            ROUND * self.unit
        } else {
            0.0
        }
    }

    fn filled(self, body: Shape, rim: Vec<Shape>) -> Mark {
        const TINT: f32 = 0.25;

        let layer = |opacity, shapes| Layer {
            colour: self.colour,
            opacity,
            shapes,
        };

        Mark::Painted(match self.filling {
            Filling::Outline => vec![layer(1.0, rim)],
            Filling::Filled => vec![layer(1.0, vec![body])],
            Filling::Tinted => vec![layer(TINT, vec![body]), layer(1.0, rim)],
        })
    }

    fn painted(self, opacity: f32, shapes: Vec<Shape>) -> Mark {
        Mark::Painted(vec![Layer {
            colour: self.colour,
            opacity,
            shapes,
        }])
    }

    pub fn along(self, points: &[At]) -> Option<Mark> {
        const SEEN_THROUGH: f32 = 0.4;
        const LEAST: f32 = 3.0;

        let (&from, &to) = (points.first()?, points.last()?);

        let is_dragged = (to.x - from.x).abs() >= LEAST || (to.y - from.y).abs() >= LEAST;
        let dragged = |shapes: Vec<Shape>| is_dragged.then(|| self.painted(1.0, shapes));

        match self.tool {
            Tool::Pen => Some(self.painted(1.0, self.line_of(points))),

            Tool::Highlighter => {
                Some(self.painted(SEEN_THROUGH, stroke(points, self.marker() / 2.0)))
            }

            Tool::Line => dragged(self.line_of(&[from, to])),
            Tool::Arrow => dragged(self.arrow(from, to)),

            Tool::Box | Tool::Ellipse => {
                is_dragged.then(|| self.filled(self.body(from, to), self.rim(from, to)))
            }

            Tool::Pixelate => is_dragged.then(|| Mark::Pixelated {
                area: between(from, to),
                cell: self.cell(),
            }),
            Tool::Blur => is_dragged.then(|| Mark::Blurred {
                area: between(from, to),
                cell: self.cell(),
            }),
            Tool::Select | Tool::Crop | Tool::Text | Tool::Number => None,
        }
    }

    fn arrow(self, from: At, to: At) -> Vec<Shape> {
        const HEAD_BY_WIDTH: f32 = 4.0;
        const LEAST_HEAD: f32 = 16.0;
        const HALF_AS_WIDE: f32 = 0.5;
        const INTO_THE_HEAD: f32 = 0.8;

        let length = from.distance(to).max(f32::EPSILON);
        let head = (self.width() * HEAD_BY_WIDTH)
            .max(LEAST_HEAD * self.unit)
            .min(length);
        let (x, y) = ((to.x - from.x) / length, (to.y - from.y) / length);

        let base = to.moved(-x * head, -y * head);
        let half = head * HALF_AS_WIDE;

        let mut shapes = vec![Shape::Triangle([
            to,
            base.moved(-y * half, x * half),
            base.moved(y * half, -x * half),
        ])];
        let shaft = length - head * INTO_THE_HEAD;

        if shaft > 0.0 {
            shapes.extend(self.line_of(&[from, from.moved(x * shaft, y * shaft)]));
        }

        shapes
    }

    pub fn numbered(self, fonts: &mut Fonts, at: At, number: usize) -> Mark {
        const LETTERS_BY_RADIUS: f32 = 1.15;
        const RING_BY_RADIUS: f32 = 0.12;

        let radius = self.dot();
        let voice = Voice::of(Family::Interface, radius * LETTERS_BY_RADIUS).bold_if(true);
        let text = number.to_string();
        let metrics = fonts.metrics(&voice);

        let width = fonts.line(&text, &voice).width;
        let left = At::new(at.x - width / 2.0, at.y + metrics.capital / 2.0);
        let ink = ink_on(self.colour);
        let disc = |colour, radius| Layer {
            colour,
            opacity: 1.0,
            shapes: vec![Shape::Round {
                from: at,
                to: at,
                radius,
            }],
        };

        Mark::Numbered(vec![
            disc(ink, radius),
            disc(self.colour, radius * (1.0 - RING_BY_RADIUS)),
            Layer {
                colour: ink,
                opacity: 1.0,
                shapes: stamps(fonts, &text, &voice, left),
            },
        ])
    }

    fn voice(self) -> Voice {
        Voice::of(Family::Interface, self.height_of_letters()).bold_if(self.is_bold)
    }

    pub fn written(self, fonts: &mut Fonts, at: At, text: &str) -> Written {
        const ROUND_OF_A_CARD: f32 = 0.25;

        let voice = self.voice();
        let metrics = fonts.metrics(&voice);
        let mut width: f32 = 0.0;
        let mut shapes = Vec::new();
        let mut lines = 0;

        for line in text.split('\n') {
            let baseline = at.moved(0.0, metrics.capital / 2.0 + lines as f32 * metrics.height);

            width = width.max(fonts.line(line, &voice).width);
            shapes.extend(stamps(fonts, line, &voice, baseline));
            lines += 1;
        }

        let height = metrics.height * lines as f32;
        let beside = self.beside_the_words();
        let letters = |shapes| Layer {
            colour: self.colour,
            opacity: 1.0,
            shapes,
        };
        let below = |shapes| Layer {
            colour: ink_on(self.colour),
            opacity: 1.0,
            shapes,
        };

        let layers = match self.backing {
            Backing::None => vec![letters(shapes)],
            Backing::Outline => vec![below(self.around(&shapes)), letters(shapes)],

            Backing::Card => {
                let from = at.moved(-beside, -metrics.height / 2.0);
                let card = Shape::Boxed {
                    from,
                    to: from.moved(width + 2.0 * beside, height),
                    rounding: self.height_of_letters() * ROUND_OF_A_CARD,
                    rim: None,
                };

                vec![below(vec![card]), letters(shapes)]
            }
        };

        Written {
            mark: Mark::Painted(layers),
            width,
            line: metrics.height,
            height,
        }
    }

    pub fn beside_the_words(self) -> f32 {
        const BY_LETTERS: f32 = 0.3;

        match self.backing {
            Backing::Card => (self.height_of_letters() * BY_LETTERS).round(),
            Backing::None | Backing::Outline => 0.0,
        }
    }

    fn around(self, letters: &[Shape]) -> Vec<Shape> {
        const BY_LETTERS: f32 = 0.08;
        const DIRECTIONS: usize = 16;

        let reach = (self.height_of_letters() * BY_LETTERS).max(1.0);

        (0..DIRECTIONS)
            .flat_map(|direction| {
                let angle = direction as f32 / DIRECTIONS as f32 * std::f32::consts::TAU;
                let (across, down) = (
                    (reach * angle.cos()).round() as i32,
                    (reach * angle.sin()).round() as i32,
                );

                letters.iter().filter_map(move |shape| match shape {
                    Shape::Stamp(stamp) => Some(Shape::Stamp(Stamp {
                        area: Rect {
                            origin: Point {
                                x: stamp.area.origin.x + across,
                                y: stamp.area.origin.y + down,
                            },
                            size: stamp.area.size,
                        },
                        covered: Arc::clone(&stamp.covered),
                    })),
                    _ => None,
                })
            })
            .collect()
    }

    pub fn letter_spans(self, fonts: &mut Fonts, line: &str) -> Arc<[LetterSpan]> {
        fonts.line(line, &self.voice()).letter_spans(line)
    }

    pub fn line_height(self, fonts: &mut Fonts) -> f32 {
        fonts.metrics(&self.voice()).height
    }
}

fn ink_on(colour: Rgb) -> Rgb {
    const BRIGHT: u32 = 150_000;

    let Rgb { red, green, blue } = colour;

    let brightness = 299 * u32::from(red) + 587 * u32::from(green) + 114 * u32::from(blue);

    if brightness > BRIGHT {
        Rgb::new(0, 0, 0)
    } else {
        Rgb::new(255, 255, 255)
    }
}

fn joined(one: &Rect, other: &Rect) -> Rect {
    let left = one.origin.x.min(other.origin.x);
    let top = one.origin.y.min(other.origin.y);
    let right = one.right().max(other.right());
    let bottom = one.bottom().max(other.bottom());

    Rect::new(left, top, right - left, bottom - top)
}

pub fn between(from: At, to: At) -> Rect {
    let left = from.x.min(to.x).floor() as i32;
    let top = from.y.min(to.y).floor() as i32;
    let right = from.x.max(to.x).ceil() as i32;
    let bottom = from.y.max(to.y).ceil() as i32;

    Rect::new(left, top, right - left, bottom - top)
}

fn line(from: At, to: At, radius: f32) -> Vec<Shape> {
    const LONGEST_PIECE: f32 = 64.0;

    let length = from.distance(to);
    let pieces = (length / LONGEST_PIECE).ceil().max(1.0) as usize;

    let along = |place: usize| {
        let share = if place == pieces {
            1.0
        } else {
            (place as f32 * LONGEST_PIECE / length).min(1.0)
        };

        from.moved((to.x - from.x) * share, (to.y - from.y) * share)
    };

    (0..pieces)
        .map(|place| Shape::Round {
            from: along(place),
            to: along(place + 1),
            radius,
        })
        .collect()
}

fn stroke(points: &[At], radius: f32) -> Vec<Shape> {
    match points {
        [only] => line(*only, *only, radius),
        _ => points
            .windows(2)
            .flat_map(|pair| line(pair[0], pair[1], radius))
            .collect(),
    }
}

fn ellipse(from: At, to: At) -> Vec<At> {
    const FEWEST: f32 = 24.0;
    const MOST: f32 = 720.0;
    const PER_ROOT_OF_A_RADIUS: f32 = 5.0;

    let middle = At::new((from.x + to.x) / 2.0, (from.y + to.y) / 2.0);
    let (wide, tall) = ((to.x - from.x).abs() / 2.0, (to.y - from.y).abs() / 2.0);

    let sides = (wide.max(tall).sqrt() * PER_ROOT_OF_A_RADIUS)
        .ceil()
        .clamp(FEWEST, MOST) as usize;

    (0..=sides)
        .map(|place| {
            let angle = (place % sides) as f32 / sides as f32 * std::f32::consts::TAU;

            middle.moved(wide * angle.cos(), tall * angle.sin())
        })
        .collect()
}

fn dashed(path: &[At], radius: f32, long: f32) -> Vec<Shape> {
    let mut shapes = Vec::new();
    let mut gone = 0.0;

    for pair in path.windows(2) {
        let (from, to) = (pair[0], pair[1]);

        let length = from.distance(to);
        let on_it = |along: f32| {
            let share = along / length;

            from.moved((to.x - from.x) * share, (to.y - from.y) * share)
        };
        let mut along = 0.0;

        while along < length {
            let in_the_beat: f32 = (gone + along) % (2.0 * long);
            let is_inked = in_the_beat < long;
            let until = if is_inked { long } else { 2.0 * long };

            let next = (along + (until - in_the_beat).max(0.01)).min(length);

            if is_inked {
                shapes.extend(line(on_it(along), on_it(next), radius));
            }

            along = next;
        }

        gone += length;
    }

    if shapes.is_empty() {
        shapes.extend(path.first().map(|at| Shape::Round {
            from: *at,
            to: *at,
            radius,
        }));
    }

    shapes
}

fn stamps(fonts: &mut Fonts, text: &str, voice: &Voice, baseline: At) -> Vec<Shape> {
    let line = fonts.line(text, voice);

    line.glyphs_from(baseline.x.round(), baseline.y.round())
        .filter_map(|glyph| {
            let drawn = fonts.shape(glyph.id)?;
            let origin = Point {
                x: glyph.at.x + drawn.area.origin.x,
                y: glyph.at.y + drawn.area.origin.y,
            };

            Some(Shape::Stamp(Stamp {
                area: Rect {
                    origin,
                    size: drawn.area.size,
                },
                covered: drawn.pixels.iter().skip(3).step_by(4).copied().collect(),
            }))
        })
        .collect()
}

pub fn blend(pixels: &mut Pixels, mask: &[u8], colour: Rgb, opacity: f32) {
    let opacity = (opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
    let ink = [colour.blue, colour.green, colour.red, u8::MAX];

    for (pixel, &covered) in pixels.bytes.as_chunks_mut::<4>().0.iter_mut().zip(mask) {
        let share = (u32::from(covered) * opacity + 127) / 255;

        if share == 0 {
            continue;
        }

        for (held, ink) in pixel.iter_mut().zip(ink) {
            *held = ((u32::from(ink) * share + u32::from(*held) * (255 - share) + 127) / 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use vde_core::{Pixels, Rect, Rgb, Size};
    use vde_toolkit::render::Fonts;

    use super::{At, Backing, Brush, Filling, Mark, Stroked, Tool, blend};

    const RED: Rgb = Rgb::new(255, 0, 0);
    const SIDE: i32 = 200;

    fn brush(tool: Tool) -> Brush {
        Brush {
            tool,
            colour: RED,
            thickness: Stroked::Medium,
            filling: Filling::Outline,
            is_rounded: false,
            is_dashed: false,
            letters: 24,
            is_bold: true,
            backing: Backing::None,
            unit: 1.0,
        }
    }

    fn drawn(mark: &Mark) -> Pixels {
        let size = Size {
            width: SIDE,
            height: SIDE,
        };
        let area = Rect::new(0, 0, SIDE, SIDE);
        let mut pixels = Pixels::clear(size);

        pixels.bytes.fill(255);

        for layer in mark.layers() {
            let mut mask = vec![0; (SIDE * SIDE) as usize];

            for shape in &layer.shapes {
                shape.cover(area, &mut mask);
            }

            blend(&mut pixels, &mask, layer.colour, layer.opacity);
        }

        pixels
    }

    fn dragged(tool: Tool, from: (f32, f32), to: (f32, f32)) -> Pixels {
        let points = [At::new(from.0, from.1), At::new(to.0, to.1)];

        drawn(&brush(tool).along(&points).unwrap())
    }

    fn at(pixels: &Pixels, x: i32, y: i32) -> [u8; 3] {
        let start = ((y * SIDE + x) * 4) as usize;
        let [blue, green, red] = [0, 1, 2].map(|part| pixels.bytes[start + part]);

        [red, green, blue]
    }

    const INK: [u8; 3] = [255, 0, 0];
    const BARE: [u8; 3] = [255, 255, 255];

    #[test]
    fn a_line_is_as_wide_as_it_was_asked_and_smooth_at_its_edges() {
        let level = dragged(Tool::Line, (20.0, 50.25), (180.0, 50.25));

        assert_eq!(at(&level, 100, 50), INK);
        assert_eq!(at(&level, 100, 47), [255, 64, 64]);
        assert_eq!(at(&level, 100, 56), BARE);
        assert_eq!(at(&level, 100, 44), BARE);
        assert_eq!(at(&level, 100, 53), [255, 191, 191]);
        assert_eq!(at(&level, 100, 47), at(&level, 70, 47));

        let slanting = dragged(Tool::Line, (20.0, 20.0), (180.0, 90.0));
        let soft = (0..SIDE)
            .map(|y| at(&slanting, 100, y)[1])
            .filter(|green| !matches!(green, 0 | 255))
            .count();

        assert!(soft >= 1, "{soft}");
    }

    #[test]
    fn a_box_and_an_ellipse_leave_what_is_within_them_alone() {
        let boxed = dragged(Tool::Box, (40.0, 40.0), (160.0, 120.0));
        let ellipse = dragged(Tool::Ellipse, (40.0, 40.0), (160.0, 120.0));

        for (x, y) in [(40, 80), (160, 80), (100, 40), (100, 120), (41, 41)] {
            assert_eq!(at(&boxed, x, y), INK, "{x} {y}");
        }

        for (x, y) in [(40, 80), (159, 80), (100, 40), (100, 119)] {
            assert_eq!(at(&ellipse, x, y), INK, "{x} {y}");
        }

        assert_eq!(at(&boxed, 100, 80), BARE);
        assert_eq!(at(&ellipse, 100, 80), BARE);
        assert_eq!(at(&ellipse, 43, 43), BARE);
    }

    #[test]
    fn a_box_and_an_ellipse_are_filled_or_tinted_and_corners_are_rounded() {
        let made = |tool, filling, is_rounded| {
            let brush = Brush {
                filling,
                is_rounded,
                ..brush(tool)
            };
            let points = [At::new(40.0, 40.0), At::new(160.0, 120.0)];

            drawn(&brush.along(&points).unwrap())
        };
        let tinted = [255, 191, 191];

        assert_eq!(at(&made(Tool::Box, Filling::Filled, false), 41, 41), INK);
        assert_eq!(at(&made(Tool::Box, Filling::Filled, true), 41, 41), BARE);
        assert_eq!(at(&made(Tool::Box, Filling::Filled, true), 100, 80), INK);
        assert_eq!(at(&made(Tool::Box, Filling::Outline, true), 100, 80), BARE);
        assert_eq!(at(&made(Tool::Box, Filling::Outline, true), 100, 40), INK);
        assert_eq!(
            at(&made(Tool::Box, Filling::Tinted, false), 100, 80),
            tinted
        );
        assert_eq!(
            at(&made(Tool::Ellipse, Filling::Filled, false), 100, 80),
            INK
        );
        assert_eq!(
            at(&made(Tool::Ellipse, Filling::Filled, false), 45, 45),
            BARE
        );
        assert_eq!(
            at(&made(Tool::Ellipse, Filling::Filled, false), 100, 119),
            INK
        );
        assert_eq!(
            at(&made(Tool::Ellipse, Filling::Filled, false), 100, 122),
            BARE
        );
        assert_eq!(
            at(&made(Tool::Ellipse, Filling::Tinted, false), 100, 80),
            tinted
        );
    }

    #[test]
    fn an_arrow_is_broad_before_its_tip_and_points_where_it_was_dragged() {
        let arrow = dragged(Tool::Arrow, (20.0, 100.0), (180.0, 100.0));

        assert_eq!(at(&arrow, 100, 100), INK);
        assert_eq!(at(&arrow, 100, 108), BARE);
        assert_eq!(at(&arrow, 158, 108), INK);
        assert_eq!(at(&arrow, 158, 92), INK);
        assert_eq!(at(&arrow, 182, 100), BARE);
        assert_eq!(at(&arrow, 176, 108), BARE);
    }

    #[test]
    fn a_highlighter_lets_through_what_is_below_and_is_no_darker_where_it_crosses_itself() {
        let points = [
            At::new(30.0, 100.0),
            At::new(170.0, 100.0),
            At::new(100.0, 40.0),
            At::new(100.0, 160.0),
        ];
        let marked = drawn(&brush(Tool::Highlighter).along(&points).unwrap());
        let once = at(&marked, 60, 100);

        assert_eq!(once, [255, 153, 153]);
        assert_eq!(at(&marked, 100, 100), once);
        assert_eq!(at(&marked, 100, 150), once);
    }

    #[test]
    fn a_dot_of_the_pen_is_round_and_too_short_a_drag_draws_nothing() {
        let dot = drawn(&brush(Tool::Pen).along(&[At::new(100.0, 100.0)]).unwrap());

        assert_eq!(at(&dot, 100, 100), INK);
        assert_eq!(at(&dot, 103, 103), BARE);

        let points = [At::new(100.0, 100.0), At::new(101.0, 101.0)];

        for tool in [
            Tool::Line,
            Tool::Arrow,
            Tool::Box,
            Tool::Ellipse,
            Tool::Pixelate,
        ] {
            assert_eq!(brush(tool).along(&points), None, "{tool:?}");
        }
    }

    #[test]
    fn a_number_is_written_in_a_dot_of_its_colour() {
        let mut fonts = Fonts::default();

        let mut numbered = |number| {
            drawn(&brush(Tool::Number).numbered(&mut fonts, At::new(100.0, 100.0), number))
        };

        let (one, eight) = (numbered(1), numbered(8));
        let white_within = |pixels: &Pixels| {
            (90..110)
                .flat_map(|y| (92..108).map(move |x| (x, y)))
                .filter(|&(x, y)| at(pixels, x, y) == BARE)
                .count()
        };

        assert_eq!(at(&one, 85, 100), INK);
        assert_eq!(at(&one, 122, 100), BARE);
        assert!(white_within(&one) > 8);
        assert!(white_within(&eight) > white_within(&one));
    }

    #[test]
    fn text_is_drawn_in_its_colour_from_where_it_was_put() {
        let mut fonts = Fonts::default();

        let written = brush(Tool::Text).written(&mut fonts, At::new(20.0, 100.0), "HH");
        let pixels = drawn(&written.mark);
        let inked: Vec<(i32, i32)> = (0..SIDE)
            .flat_map(|y| (0..SIDE).map(move |x| (x, y)))
            .filter(|&(x, y)| at(&pixels, x, y) != BARE)
            .collect();

        assert!(written.width > 20.0 && written.height > 20.0);
        assert!(inked.len() > 60);
        assert!(inked.iter().any(|&(x, y)| at(&pixels, x, y) == INK));
        assert!(inked.iter().all(|&(x, y)| {
            x >= 20
                && x as f32 <= 21.0 + written.width
                && (y as f32 - 100.0).abs() < written.height / 2.0 + 2.0
        }));
    }

    #[test]
    fn a_dashed_line_leaves_gaps_and_a_dashed_box_goes_all_the_way_round() {
        let made = |tool, is_dashed| {
            let brush = Brush {
                is_dashed,
                ..brush(tool)
            };
            let points = [At::new(20.0, 50.0), At::new(180.0, 150.0)];

            drawn(&brush.along(&points).unwrap())
        };
        let inked = |pixels: &Pixels| {
            pixels
                .bytes
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|pixel| pixel[1] < 128)
                .count()
        };

        for tool in [Tool::Line, Tool::Arrow, Tool::Box, Tool::Ellipse, Tool::Pen] {
            let (whole, dashed) = (inked(&made(tool, false)), inked(&made(tool, true)));

            assert!(dashed < whole * 9 / 10, "{tool:?} {dashed} {whole}");
            assert!(dashed > whole / 3, "{tool:?} {dashed} {whole}");
        }

        let boxed = made(Tool::Box, true);

        for (across, down) in [(20..60, 45..56), (175..186, 100..150), (100..180, 145..156)] {
            let is_there = down
                .flat_map(|y| across.clone().map(move |x| (x, y)))
                .any(|(x, y)| at(&boxed, x, y) == INK);

            assert!(is_there);
        }
    }

    #[test]
    fn text_is_as_large_as_asked_and_may_lie_on_a_card_or_have_an_outline() {
        let mut fonts = Fonts::default();

        let mut made = |letters, backing| {
            let brush = Brush {
                letters,
                backing,
                ..brush(Tool::Text)
            };

            brush.written(&mut fonts, At::new(40.0, 100.0), "HH")
        };
        let count = |pixels: &Pixels, colour: [u8; 3]| {
            (0..SIDE)
                .flat_map(|y| (0..SIDE).map(move |x| (x, y)))
                .filter(|&(x, y)| at(pixels, x, y) == colour)
                .count()
        };
        let small = made(16, Backing::None);
        let large = made(48, Backing::None);

        assert!(large.width > 2.0 * small.width && large.line > 2.0 * small.line);

        let outlined = made(48, Backing::Outline);
        let carded = made(48, Backing::Card);

        assert!(outlined.mark.bounds().size.width > large.mark.bounds().size.width);
        assert!(carded.mark.bounds().size.width > outlined.mark.bounds().size.width);
        assert!(count(&drawn(&carded.mark), INK) > 50);
        assert!(carded.mark.layers().len() == 2 && outlined.mark.layers().len() == 2);
    }
}
