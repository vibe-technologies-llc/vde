use vde_core::{Edge, Key, KeyEvent, Keypad};
use vde_wayland::{Along, Margins, PointerShape, Sides, States};
use vde_widgets::{Coming, Icon, Measure, Moving, Rect, Shape};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Ground {
    Mainland(Rect),
    Island { whole: Rect, shown: Rect },
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Held {
    #[default]
    Nothing,
    Mainland,
    Island(Rect),
}

#[derive(Clone, Debug, Default)]
pub struct Mirror {
    pub is_leftward: bool,
    pub origin: f32,
    pub width: f32,
    grounds: Vec<Ground>,
    held: Held,
}

impl Mirror {
    pub fn for_window(is_leftward: bool, width: f32) -> Self {
        Self {
            is_leftward,
            width,
            ..Self::default()
        }
    }

    pub fn set(&mut self, is_leftward: bool, origin: f32, width: f32) {
        if self.is_leftward != is_leftward || self.origin != origin || self.width != width {
            *self = Self {
                origin,
                ..Self::for_window(is_leftward, width)
            };
        }
    }

    pub fn axis(&self) -> f32 {
        2.0 * self.origin + self.width
    }

    pub fn rect(&self, rect: Rect) -> Rect {
        mirror_rect(rect, self.axis())
    }

    fn shift_of(&self, island: Rect) -> f32 {
        self.axis() - 2.0 * island.x - island.width
    }

    fn island_seen_at(&self, x: f32, y: f32) -> Option<Rect> {
        self.grounds
            .iter()
            .rev()
            .find_map(|ground| match *ground {
                Ground::Mainland(rect) => self.rect(rect).holds(x, y).then_some(None),

                Ground::Island { whole, shown } => shown
                    .moved(self.shift_of(whole), 0.0)
                    .holds(x, y)
                    .then_some(Some(whole)),
            })
            .flatten()
    }

    fn island_of(&self, rect: Rect) -> Option<Rect> {
        let (x, y) = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);

        self.grounds
            .iter()
            .rev()
            .find_map(|ground| match *ground {
                Ground::Mainland(rect) => rect.holds(x, y).then_some(None),
                Ground::Island { whole, .. } => whole.holds(x, y).then_some(Some(whole)),
            })
            .flatten()
    }

    pub fn shapes(&mut self, shapes: &[Shape], measure: &Measure) -> Vec<Shape> {
        let axis = self.axis();

        let mut clip: Option<Rect> = None;
        let mut clip_of_the_mainland: Option<Rect> = None;
        let mut island: Option<Rect> = None;
        let mut turned = Vec::with_capacity(shapes.len());

        self.grounds.clear();

        for shape in shapes {
            let shown = |rect: Rect| clip.map_or(rect, |clip| rect.shared_with(&clip));

            match shape {
                Shape::Island(next) => {
                    island = *next;
                    self.grounds.extend(next.map(|whole| Ground::Island {
                        whole,
                        shown: shown(whole),
                    }));
                    turned.push(Shape::Island(next.map(|rect| mirror_rect(rect, axis))));
                    continue;
                }

                Shape::Mainland(rect) => self.grounds.push(Ground::Mainland(shown(*rect))),

                Shape::ClipTo(next) => {
                    clip = *next;

                    if island.is_none() {
                        clip_of_the_mainland = *next;
                    }
                }

                _ => {}
            }

            let is_clip_given_back =
                matches!(shape, Shape::ClipTo(next) if *next == clip_of_the_mainland);
            let shift = island
                .filter(|_| !is_clip_given_back)
                .map(|island| self.shift_of(island));

            turned.push(turn_shape(shape, axis, shift, measure));
        }

        turned
    }

    pub fn seen(&self, rect: Rect) -> Rect {
        if !self.is_leftward {
            return rect;
        }

        match self.island_of(rect) {
            Some(island) => rect.moved(self.shift_of(island), 0.0),
            None => self.rect(rect),
        }
    }

    pub fn is_on_an_island(&self, pointed: Option<(f32, f32)>) -> bool {
        match self.held {
            Held::Nothing => {
                pointed.is_some_and(|(x, y)| self.island_of(Rect::new(x, y, 0.0, 0.0)).is_some())
            }

            Held::Mainland => false,
            Held::Island(_) => true,
        }
    }

    pub fn press_at(&mut self, x: f32, y: f32) {
        self.held = self
            .island_seen_at(x, y)
            .map_or(Held::Mainland, Held::Island);
    }

    pub fn release(&mut self) {
        self.held = Held::Nothing;
    }

    pub fn x_in(&self, wx: f64, wy: f64, window_width: f64, factor: f32) -> f64 {
        if !self.is_leftward {
            return wx;
        }

        let factor = f64::from(factor.max(f32::EPSILON));
        let x = (wx * factor) as f32 + self.origin;
        let y = (wy * factor) as f32;

        let island = match self.held {
            Held::Nothing => self.island_seen_at(x, y),
            Held::Mainland => None,
            Held::Island(island) => Some(island),
        };

        island.map_or(window_width - wx, |island| {
            wx - f64::from(self.shift_of(island)) / factor
        })
    }

    pub fn surface_rect(
        &self,
        rect: vde_core::Rect,
        face_left: u32,
        real_left: u32,
        width: u32,
    ) -> vde_core::Rect {
        if !self.is_leftward {
            return rect;
        }

        let wx = rect.origin.x - face_left as i32;
        let mirrored = width as i32 - wx - rect.size.width;

        vde_core::Rect::new(
            real_left as i32 + mirrored,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        )
    }
}

pub fn is_leftward_now() -> bool {
    vde_words::spoken().is_leftward()
}

pub fn mirror_rect(rect: Rect, axis: f32) -> Rect {
    Rect {
        x: axis - rect.x - rect.width,
        ..rect
    }
}

pub fn sides(sides: Sides) -> Sides {
    Sides {
        left: sides.right,
        right: sides.left,
        ..sides
    }
}

pub fn states(states: States) -> States {
    States {
        tiled: sides(states.tiled),
        ..states
    }
}

pub fn margins(margins: Margins) -> Margins {
    Margins {
        left: margins.right,
        right: margins.left,
        ..margins
    }
}

pub fn edge(edge: Edge) -> Edge {
    match edge {
        Edge::Left => Edge::Right,
        Edge::Right => Edge::Left,
        other => other,
    }
}

pub fn along(along: Along) -> Along {
    match along {
        Along::Start => Along::End,
        Along::End => Along::Start,
        Along::Middle => Along::Middle,
    }
}

pub fn pointer_shape(shape: PointerShape) -> PointerShape {
    match shape {
        PointerShape::Resize(resized) => PointerShape::Resize(sides(resized)),
        other => other,
    }
}

pub fn icon(icon: Icon) -> Icon {
    match icon {
        Icon::Left => Icon::Right,
        Icon::Right => Icon::Left,
        Icon::Back => Icon::Arrow,
        Icon::Arrow => Icon::Back,
        Icon::Forward => Icon::Backward,
        Icon::Backward => Icon::Forward,
        Icon::Undo => Icon::Redo,
        Icon::Redo => Icon::Undo,
        other => other,
    }
}

const fn is_turned_round(icon: Icon) -> bool {
    matches!(icon, Icon::Send)
}

pub fn key_event(event: KeyEvent, turns_its_arrows: bool) -> KeyEvent {
    if !turns_its_arrows {
        return event;
    }

    KeyEvent {
        key: match event.key {
            Key::Left => Key::Right,
            Key::Right => Key::Left,
            Key::Keypad(Keypad::Left) => Key::Keypad(Keypad::Right),
            Key::Keypad(Keypad::Right) => Key::Keypad(Keypad::Left),
            other => other,
        },
        ..event
    }
}

fn turn_rect(rect: Rect, axis: f32, shift: Option<f32>) -> Rect {
    match shift {
        Some(shift) => rect.moved(shift, 0.0),
        None => mirror_rect(rect, axis),
    }
}

fn turn_shape(shape: &Shape, axis: f32, shift: Option<f32>, measure: &Measure) -> Shape {
    let rect = |r: Rect| turn_rect(r, axis, shift);

    match shape {
        Shape::Picture {
            rect: r,
            picture,
            opacity,
        } => Shape::Picture {
            rect: rect(*r),
            picture: picture.clone(),
            opacity: *opacity,
        },

        Shape::Fill {
            rect: r,
            tint,
            radius,
        } => Shape::Fill {
            rect: rect(*r),
            tint: *tint,
            radius: *radius,
        },

        Shape::Light {
            rect: r,
            tint,
            radius,
            middle,
            reach,
            gaps,
        } => Shape::Light {
            rect: rect(*r),
            tint: *tint,
            radius: *radius,
            middle: *middle,
            reach: *reach,
            gaps: *gaps,
        },

        Shape::Border {
            rect: r,
            tint,
            radius,
            width,
        } => Shape::Border {
            rect: rect(*r),
            tint: *tint,
            radius: *radius,
            width: *width,
        },

        Shape::Wedge {
            rect: r,
            inner,
            outer,
            start,
            sweep,
            edge,
            dash,
            tint,
        } => {
            let start = if shift.is_some() {
                *start
            } else {
                (std::f32::consts::TAU - (*start + *sweep)).rem_euclid(std::f32::consts::TAU)
            };

            Shape::Wedge {
                rect: rect(*r),
                inner: *inner,
                outer: *outer,
                start,
                sweep: *sweep,
                edge: *edge,
                dash: *dash,
                tint: *tint,
            }
        }

        Shape::Shadow {
            rect: r,
            reach,
            tint,
        } => Shape::Shadow {
            rect: rect(*r),
            reach: *reach,
            tint: *tint,
        },

        Shape::Text {
            x,
            y,
            text,
            size,
            tint,
            behind,
            is_bold,
        } => {
            let new_x = match shift {
                Some(shift) => *x + shift,
                None => axis - *x - measure.width_as(*size, *is_bold, text),
            };

            Shape::Text {
                x: new_x,
                y: *y,
                text: text.clone(),
                size: *size,
                tint: *tint,
                behind: *behind,
                is_bold: *is_bold,
            }
        }

        Shape::Icon {
            rect: r,
            icon: glyph,
            tint,
            behind,
        } => Shape::Icon {
            rect: if shift.is_none() && is_turned_round(*glyph) {
                rect(*r).turned_round()
            } else {
                rect(*r)
            },
            icon: if shift.is_some() {
                *glyph
            } else {
                icon(*glyph)
            },
            tint: *tint,
            behind: *behind,
        },

        Shape::Named {
            rect: r,
            family,
            tint,
            behind,
        } => Shape::Named {
            rect: rect(*r),
            family: family.clone(),
            tint: *tint,
            behind: *behind,
        },

        Shape::Sample(sample) => {
            let mut mirrored = sample.clone();

            mirrored.rect = rect(sample.rect);
            Shape::Sample(mirrored)
        }

        Shape::Specimen {
            rect: r,
            words,
            lettered,
            behind,
            opacity,
        } => Shape::Specimen {
            rect: rect(*r),
            words: words.clone(),
            lettered: lettered.clone(),
            behind: *behind,
            opacity: *opacity,
        },

        Shape::Line {
            rect: r,
            line,
            behind,
            opacity,
        } => Shape::Line {
            rect: rect(*r),
            line: line.clone(),
            behind: *behind,
            opacity: *opacity,
        },

        Shape::ClipTo(within) => Shape::ClipTo(within.map(rect)),
        Shape::Island(within) => Shape::Island(within.map(rect)),
        Shape::Mainland(within) => Shape::Mainland(rect(*within)),
        Shape::Moving(moving) => Shape::Moving(turn_moving(moving, axis, shift)),
    }
}

fn turn_moving(moving: &Moving, axis: f32, shift: Option<f32>) -> Moving {
    let rect = |r: Rect| turn_rect(r, axis, shift);

    match moving {
        Moving::Gliding {
            who,
            along,
            rect: r,
            tint,
            radius,
            is_held,
        } => Moving::Gliding {
            who: *who,
            along: *along,
            rect: rect(*r),
            tint: *tint,
            radius: *radius,
            is_held: *is_held,
        },

        Moving::Growing {
            who,
            rect: r,
            tint,
            line,
            radius,
            thin,
        } => Moving::Growing {
            who: *who,
            rect: rect(*r),
            tint: *tint,
            line: *line,
            radius: *radius,
            thin: *thin,
        },

        Moving::Joined {
            who,
            joint,
            rect: r,
            tint,
            behind,
            radius,
            is_held,
        } => Moving::Joined {
            who: *who,
            joint: *joint,
            rect: rect(*r),
            tint: *tint,
            behind: *behind,
            radius: *radius,
            is_held: *is_held,
        },

        Moving::OpenTab {
            who,
            rect: r,
            ground,
            behind,
            line,
            corner,
            foot,
            thin,
            corner_of_the_page,
            is_held,
        } => Moving::OpenTab {
            who: *who,
            rect: rect(*r),
            ground: *ground,
            behind: *behind,
            line: *line,
            corner: *corner,
            foot: *foot,
            thin: *thin,
            corner_of_the_page: rect(*corner_of_the_page),
            is_held: *is_held,
        },

        Moving::Swelling {
            who,
            rests,
            swells,
            tint,
            lit,
            radius,
            is_on,
        } => Moving::Swelling {
            who: *who,
            rests: rect(*rests),
            swells: rect(*swells),
            tint: *tint,
            lit: *lit,
            radius: *radius,
            is_on: *is_on,
        },

        Moving::Ring {
            who,
            rect: r,
            tint,
            radius,
            width,
        } => Moving::Ring {
            who: *who,
            rect: rect(*r),
            tint: *tint,
            radius: *radius,
            width: *width,
        },

        Moving::Glow {
            who,
            rect: r,
            tint,
            radius,
            is_on,
        } => Moving::Glow {
            who: *who,
            rect: rect(*r),
            tint: *tint,
            radius: *radius,
            is_on: *is_on,
        },

        Moving::Unfolding {
            who,
            rect: r,
            tint,
            radius,
            is_on,
        } => Moving::Unfolding {
            who: *who,
            rect: rect(*r),
            tint: *tint,
            radius: *radius,
            is_on: *is_on,
        },

        Moving::Orbit { rect: r, tint } => Moving::Orbit {
            rect: rect(*r),
            tint: *tint,
        },

        Moving::Card {
            who,
            along,
            rect: r,
            tint,
            edge,
            radius,
            width,
            reach,
        } => Moving::Card {
            who: *who,
            along: *along,
            rect: rect(*r),
            tint: *tint,
            edge: *edge,
            radius: *radius,
            width: *width,
            reach: *reach,
        },

        Moving::ClipTo(who) => Moving::ClipTo(*who),
        Moving::CutWhileItGrows(who) => Moving::CutWhileItGrows(*who),
        Moving::ShownOn(who) => Moving::ShownOn(*who),

        Moving::Drain {
            rect: r,
            tint,
            from,
            until,
        } => Moving::Drain {
            rect: rect(*r),
            tint: *tint,
            from: *from,
            until: *until,
        },

        Moving::Hop {
            stops,
            tint,
            motion,
            speed,
        } => Moving::Hop {
            stops: stops.iter().copied().map(rect).collect(),
            tint: *tint,
            motion: *motion,
            speed: *speed,
        },

        Moving::Enter(coming) => Moving::Enter(Coming {
            from: if shift.is_some() {
                coming.from
            } else {
                (-coming.from.0, coming.from.1)
            },
            at: match (shift, coming.width) {
                (Some(_), _) => coming.at,
                (None, Some(width)) => (axis - coming.at.0 - width, coming.at.1),
                (None, None) => (-coming.at.0, coming.at.1),
            },
            hangs_from_its_end: shift.is_none() && coming.width.is_some(),
            ..*coming
        }),

        Moving::Entered => Moving::Entered,
    }
}

#[cfg(test)]
mod tests;
