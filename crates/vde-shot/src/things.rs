use std::sync::Arc;

use vde_core::{Rect, frame::Sides};
use vde_toolkit::render::Fonts;

use crate::{
    marks::{At, Brush, Mark, Tool},
    straight::{as_wide_for_its_height, straight},
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub from: At,
    pub to: At,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Along(Vec<At>),
    Dot { at: At, number: usize },
    Words { at: At, text: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    End(usize),
    Sides(Sides),
}

#[derive(Debug)]
pub struct Thing {
    pub brush: Brush,
    pub what: What,
    pub mark: Mark,
    pub bounds: Rect,
    pub area: Area,
}

impl Area {
    pub fn around(rect: Rect) -> Self {
        Self {
            from: At::new(rect.origin.x as f32, rect.origin.y as f32),
            to: At::new(rect.right() as f32, rect.bottom() as f32),
        }
    }

    pub fn holds(&self, at: At, reach: f32) -> bool {
        (self.from.x - reach..=self.to.x + reach).contains(&at.x)
            && (self.from.y - reach..=self.to.y + reach).contains(&at.y)
    }

    #[must_use]
    pub fn grown(self, by: f32) -> Self {
        Self {
            from: self.from.moved(-by, -by),
            to: self.to.moved(by, by),
        }
    }
}

impl Thing {
    pub fn of(brush: Brush, what: What, fonts: &mut Fonts) -> Option<Arc<Self>> {
        let (mark, area) = match &what {
            What::Along(points) => {
                let mark = brush.along(points)?;
                let area = Area::around(mark.bounds());

                (mark, area)
            }

            What::Dot { at, number } => {
                let mark = brush.numbered(fonts, *at, *number);
                let area = Area::around(mark.bounds());

                (mark, area)
            }

            What::Words { at, text } => {
                let written = brush.written(fonts, *at, text);
                let beside = brush.beside_the_words();

                let from = at.moved(-beside, -written.line / 2.0);

                (
                    written.mark,
                    Area {
                        from,
                        to: from.moved(written.width + 2.0 * beside, written.height),
                    },
                )
            }
        };

        Some(Arc::new(Self {
            brush,
            what,
            bounds: mark.bounds(),
            mark,
            area,
        }))
    }

    pub fn moved(&self, (x, y): (f32, f32), fonts: &mut Fonts) -> Option<Arc<Self>> {
        let what = match &self.what {
            What::Along(points) => What::Along(points.iter().map(|at| at.moved(x, y)).collect()),
            What::Dot { at, number } => What::Dot {
                at: at.moved(x, y),
                number: *number,
            },
            What::Words { at, text } => What::Words {
                at: at.moved(x, y),
                text: text.clone(),
            },
        };

        Self::of(self.brush, what, fonts)
    }

    pub fn drawn_by(&self, brush: Brush, fonts: &mut Fonts) -> Option<Arc<Self>> {
        let brush = Brush {
            tool: self.brush.tool,
            ..brush
        };

        Self::of(brush, self.what.clone(), fonts)
    }

    pub fn pulled(
        &self,
        grip: Grip,
        (x, y): (f32, f32),
        is_held_straight: bool,
        fonts: &mut Fonts,
    ) -> Option<Arc<Self>> {
        let What::Along(points) = &self.what else {
            return None;
        };
        let mut points = points.clone();

        match grip {
            Grip::End(end) => {
                let other = *points.get(1_usize.checked_sub(end)?)?;
                let at = points.get_mut(end)?;

                *at = at.moved(x, y);

                if is_held_straight {
                    *at = straight(other, *at);
                }
            }

            Grip::Sides(sides) => {
                let (from, to) = self.corners()?;

                points = if is_held_straight && is_a_corner(sides) {
                    sized_in_its_shape((from, to), sides, (x, y)).into()
                } else {
                    sized_freely((from, to), sides, (x, y)).into()
                };
            }
        }

        Self::of(self.brush, What::Along(points), fonts)
    }

    pub fn far_grip(&self) -> Option<Grip> {
        match self.brush.tool {
            Tool::Line | Tool::Arrow => Some(Grip::End(1)),

            Tool::Box | Tool::Ellipse | Tool::Pixelate | Tool::Blur => Some(Grip::Sides(Sides {
                left: false,
                top: false,
                right: true,
                bottom: true,
            })),

            _ => None,
        }
    }

    fn corners(&self) -> Option<(At, At)> {
        let What::Along(points) = &self.what else {
            return None;
        };
        let (first, last) = (points.first()?, points.last()?);

        Some((
            At::new(first.x.min(last.x), first.y.min(last.y)),
            At::new(first.x.max(last.x), first.y.max(last.y)),
        ))
    }

    pub fn grips(&self) -> Vec<(Grip, At)> {
        let What::Along(points) = &self.what else {
            return Vec::new();
        };

        match self.brush.tool {
            Tool::Line | Tool::Arrow => points
                .iter()
                .enumerate()
                .map(|(end, at)| (Grip::End(end), *at))
                .collect(),

            Tool::Box | Tool::Ellipse | Tool::Pixelate | Tool::Blur => {
                const LEAST_FOR_THE_MIDDLE: f32 = 40.0;

                let Some((from, to)) = self.corners() else {
                    return Vec::new();
                };

                let corner = |left: bool, top: bool| {
                    let sides = Sides {
                        left,
                        top,
                        right: !left,
                        bottom: !top,
                    };
                    let x = if left { from.x } else { to.x };
                    let y = if top { from.y } else { to.y };

                    (Grip::Sides(sides), At::new(x, y))
                };

                let mut grips = vec![
                    corner(true, true),
                    corner(false, true),
                    corner(true, false),
                    corner(false, false),
                ];
                let middle = At::new((from.x + to.x) / 2.0, (from.y + to.y) / 2.0);
                let side = |left, top, right, bottom, at| {
                    let sides = Sides {
                        left,
                        top,
                        right,
                        bottom,
                    };

                    (Grip::Sides(sides), at)
                };
                let least = LEAST_FOR_THE_MIDDLE * self.brush.unit;

                if to.x - from.x >= least {
                    grips.extend([
                        side(false, true, false, false, At::new(middle.x, from.y)),
                        side(false, false, false, true, At::new(middle.x, to.y)),
                    ]);
                }

                if to.y - from.y >= least {
                    grips.extend([
                        side(true, false, false, false, At::new(from.x, middle.y)),
                        side(false, false, true, false, At::new(to.x, middle.y)),
                    ]);
                }

                grips
            }

            _ => Vec::new(),
        }
    }

    pub fn is_words(&self) -> bool {
        matches!(self.what, What::Words { .. })
    }

    pub fn is_at(&self, at: At, reach: f32) -> bool {
        match (&self.mark, &self.what) {
            (Mark::Pixelated { area, .. } | Mark::Blurred { area, .. }, _) => {
                Area::around(*area).holds(at, 0.0)
            }

            (_, What::Words { .. }) => self.area.holds(at, reach),

            (mark, _) => {
                self.area.holds(at, reach)
                    && mark
                        .layers()
                        .iter()
                        .flat_map(|layer| &layer.shapes)
                        .any(|shape| shape.distance(at) <= reach)
            }
        }
    }
}

const fn is_a_corner(sides: Sides) -> bool {
    (sides.left || sides.right) && (sides.top || sides.bottom)
}

fn sized_in_its_shape((from, to): (At, At), sides: Sides, (across, down): (f32, f32)) -> [At; 2] {
    let (left, right) = if sides.left {
        (to.x, from.x)
    } else {
        (from.x, to.x)
    };
    let (top, bottom) = if sides.top {
        (to.y, from.y)
    } else {
        (from.y, to.y)
    };

    let still = At::new(left, top);
    let corner = At::new(right, bottom);

    [
        still,
        as_wide_for_its_height(still, corner, corner.moved(across, down)),
    ]
}

fn sized_freely((from, to): (At, At), sides: Sides, (across, down): (f32, f32)) -> [At; 2] {
    let by = |is_held: bool, by: f32| if is_held { by } else { 0.0 };

    [
        from.moved(by(sides.left, across), by(sides.top, down)),
        to.moved(by(sides.right, across), by(sides.bottom, down)),
    ]
}
