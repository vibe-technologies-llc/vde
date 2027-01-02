use std::hash::{DefaultHasher, Hash, Hasher};

use vde_core::{Picture, Rgb};

use crate::{
    Along, Coming, Entrance, Glider, Icon, Measure, Moving, Piece, Rect, Shape, Size, Tint, Wear,
    mixed,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ink {
    pub colour: Rgb,
    pub behind: Rgb,
    pub size: Size,
    pub is_bold: bool,
}

#[derive(Debug)]
pub struct Sketch<'a> {
    pub wear: &'a Wear,
    pub measure: &'a Measure,
    pub shapes: Vec<Shape>,
    pub clip: Option<Rect>,
    pub island: Option<Rect>,
    pub composing: &'a str,
    pub typed_at: Option<Rect>,
    pub has_heavy_ring: bool,
    pub cut: Vec<(Rect, String)>,
}

impl Ink {
    pub const fn of(colour: Rgb, behind: Rgb) -> Self {
        Self {
            colour,
            behind,
            size: Size::Plain,
            is_bold: false,
        }
    }

    pub const fn small(self) -> Self {
        self.sized(Size::Small)
    }

    pub const fn sized(self, size: Size) -> Self {
        Self { size, ..self }
    }

    pub const fn bold(self) -> Self {
        self.bold_if(true)
    }

    pub const fn bold_if(self, is_bold: bool) -> Self {
        Self { is_bold, ..self }
    }
}

impl<'a> Sketch<'a> {
    pub fn new(wear: &'a Wear, measure: &'a Measure) -> Self {
        Self {
            wear,
            measure,
            shapes: Vec::new(),
            clip: None,
            island: None,
            composing: "",
            typed_at: None,
            has_heavy_ring: false,
            cut: Vec::new(),
        }
    }

    pub fn of(&self, length: f32) -> f32 {
        self.measure.of(length)
    }

    pub fn thin(&self) -> f32 {
        self.of(1.0).max(1.0)
    }

    pub fn fill(&mut self, rect: Rect, colour: Rgb, radius: f32) {
        self.faded(rect, colour, 1.0, radius);
    }

    pub fn faded(&mut self, rect: Rect, colour: Rgb, opacity: f32, radius: f32) {
        self.shapes.push(Shape::Fill {
            rect,
            tint: Tint::solid(colour).faded(opacity),
            radius,
        });
    }

    pub fn sunk(&mut self, rect: Rect, colour: Rgb, radius: f32) {
        let colour = if self.wear.is_satin {
            self.wear.ground
        } else {
            colour
        };

        self.piece(rect, Piece::Sunk, colour, radius);
    }

    pub fn piece(&mut self, rect: Rect, piece: Piece, colour: Rgb, radius: f32) {
        let tint = self.tint_as(piece, colour);

        self.shapes.push(Shape::Fill { rect, tint, radius });
    }

    pub fn rail(&mut self, rect: Rect, colour: Rgb) {
        let rect = if self.wear.is_satin {
            rect.inset(-self.of(1.0))
        } else {
            rect
        };

        self.sunk(rect, colour, rect.height / 2.0);
    }

    pub fn tint_as(&self, piece: Piece, colour: Rgb) -> Tint {
        Tint::solid(colour).finished(self.wear.finish_as(piece))
    }

    pub fn tint_held(&self, rest: Rgb, pushed: Rgb) -> Tint {
        if self.wear.finish_of(rest).is_raised() {
            self.tint_as(Piece::Held, rest)
        } else {
            Tint::solid(pushed)
        }
    }

    pub fn finished(mut self) -> Vec<Shape> {
        if self.wear.is_satin {
            for shape in &mut self.shapes {
                shape.is_finished_as(self.wear);
            }
        }

        self.shapes
    }

    pub fn fade(&mut self, over: Rect, behind: Rgb, is_thick_first: bool) {
        const STEPS: usize = 12;

        let left = |step: usize| (over.x + over.width * step as f32 / STEPS as f32).round();

        for step in 0..STEPS {
            let share = (step as f32 + 1.0) / STEPS as f32;
            let opacity = if is_thick_first {
                1.0 - share + 1.0 / STEPS as f32
            } else {
                share
            };

            self.faded(
                Rect {
                    x: left(step),
                    width: left(step + 1) - left(step),
                    ..over
                },
                behind,
                opacity,
                0.0,
            );
        }
    }

    pub fn border(&mut self, rect: Rect, colour: Rgb, radius: f32, width: f32) {
        self.shapes.push(Shape::Border {
            rect,
            tint: Tint::solid(colour),
            radius,
            width,
        });
    }

    pub fn wedge(
        &mut self,
        center: (f32, f32),
        radii: (f32, f32),
        angles: (f32, f32),
        colour: Rgb,
    ) {
        self.wedge_styled(center, radii, angles, (0.0, 0.0), Tint::solid(colour));
    }

    pub fn part_of_a_ring(
        &mut self,
        center: (f32, f32),
        radii: (f32, f32),
        angles: (f32, f32),
        (corner, aside): (f32, f32),
        colour: Rgb,
    ) {
        self.wedge_styled(center, radii, angles, (-aside, corner), Tint::solid(colour));
    }

    pub fn wedge_styled(
        &mut self,
        (cx, cy): (f32, f32),
        (inner, outer): (f32, f32),
        (start, sweep): (f32, f32),
        (edge, dash): (f32, f32),
        tint: Tint,
    ) {
        let reach = outer + 1.0;

        self.shapes.push(Shape::Wedge {
            rect: Rect::new(cx - reach, cy - reach, reach * 2.0, reach * 2.0),
            inner,
            outer,
            start,
            sweep,
            edge,
            dash,
            tint,
        });
    }

    pub fn ring_width(&self) -> f32 {
        let usual = self.of(2.0).max(1.0);

        if self.has_heavy_ring {
            2.0 * usual
        } else {
            usual
        }
    }

    pub fn ring_rect(&self, rect: Rect) -> Rect {
        let around = rect.inset(-self.of(3.0));

        self.clip
            .map_or(around, |clip| seen_whole(around, rect, clip))
    }

    pub fn ring(&mut self, who: Glider, rect: Rect, radius: f32) {
        let away = self.of(3.0);

        self.moving(Moving::Ring {
            who,
            rect: self.ring_rect(rect),
            tint: Tint::solid(self.wear.accent_ink),
            radius: if radius > 0.0 { radius + away } else { 0.0 },
            width: self.ring_width(),
        });
    }

    pub fn glow(&mut self, who: impl Hash, rect: Rect, colour: Rgb, radius: f32, is_on: bool) {
        self.moving(Moving::Glow {
            who: named(who),
            rect,
            tint: Tint::solid(colour),
            radius,
            is_on,
        });
    }

    pub fn shade(&mut self, rect: Rect, reach: f32, opacity: f32) {
        self.shapes.push(Shape::Shadow {
            rect,
            reach,
            tint: Tint::solid(Rgb::new(0, 0, 0)).faded(opacity),
        });
    }

    pub fn card(&mut self, rect: Rect, colour: Rgb, radius: f32) {
        self.shade(rect, self.of(22.0), 0.26);
        self.fill(rect, colour, radius);
        self.border(rect, self.wear.line, radius, self.thin());
    }

    fn width_of(&self, text: &str, ink: Ink) -> f32 {
        self.measure.width_as(ink.size, ink.is_bold, text)
    }

    pub fn tell_if_cut(&mut self, rect: Rect, text: &str, ink: Ink) {
        if self.measure.is_cut(ink.size, ink.is_bold, text, rect.width) {
            self.cut.push((rect, text.to_owned()));
        }
    }

    pub fn left(&mut self, rect: Rect, text: &str, ink: Ink) -> f32 {
        let (fitted, width) =
            self.measure
                .fitted_with_its_width(ink.size, ink.is_bold, text, rect.width);
        let y = self
            .measure
            .letters(ink.size)
            .top_within(rect.y, rect.height);

        self.write(rect.x, y, &fitted, ink);
        width
    }

    pub fn middle(&mut self, rect: Rect, text: &str, ink: Ink) {
        let width = self.width_of(text, ink).min(rect.width);
        let left = (rect.x + (rect.width - width) / 2.0).round();

        self.left(
            Rect {
                x: left,
                width: width.ceil(),
                ..rect
            },
            text,
            ink,
        );
    }

    pub fn right(&mut self, rect: Rect, text: &str, ink: Ink) -> f32 {
        let width = self.width_of(text, ink).min(rect.width);

        self.left(
            Rect {
                x: rect.right() - width,
                width: width.ceil(),
                ..rect
            },
            text,
            ink,
        )
    }

    pub fn icon(&mut self, rect: Rect, icon: Icon, colour: Rgb, behind: Rgb) {
        self.shapes.push(Shape::Icon {
            rect,
            icon,
            tint: Tint::solid(colour),
            behind,
        });
    }

    pub fn icon_within(&mut self, rect: Rect, side: f32, icon: Icon, colour: Rgb, behind: Rgb) {
        let side = with_as_much_on_both_sides(rect.height, self.of(side));

        self.icon(rect.centered(side, side), icon, colour, behind);
    }

    pub fn icon_turned_round_within(
        &mut self,
        rect: Rect,
        side: f32,
        icon: Icon,
        colour: Rgb,
        behind: Rgb,
    ) {
        let side = with_as_much_on_both_sides(rect.height, self.of(side));

        self.icon(
            rect.centered(side, side).turned_round(),
            icon,
            colour,
            behind,
        );
    }

    pub fn picture_amid(&mut self, around: Rect, side: f32, picture: &Picture) {
        let near = picture.fitted_side_near(side.round());
        let side = with_as_much_on_both_sides(around.height, near);

        self.picture(around.centered(side, side), picture);
    }

    pub fn picture(&mut self, within: Rect, picture: &Picture) {
        let (width, height) = (
            picture.size.width.max(1) as f32,
            picture.size.height.max(1) as f32,
        );

        let scale = (within.width / width).min(within.height / height);
        let fitted = |side: f32, room: f32| {
            let side = (side * scale).round();
            let near = picture.fitted_side_near(side);

            if (room.round() - near) % 2.0 == 0.0 {
                near
            } else {
                side
            }
        };

        self.shapes.push(Shape::Picture {
            rect: within.centered(fitted(width, within.width), fitted(height, within.height)),
            picture: picture.clone(),
            opacity: 1.0,
        });
    }

    pub fn dot(&mut self, within: Rect, side: f32, colour: Rgb) {
        let side = self.of(side);

        self.fill(within.centered(side, side), colour, side / 2.0);
    }

    pub fn clip_within(&mut self, rect: Rect) -> Option<Rect> {
        let outer = self.clip;

        self.clip_to(Some(outer.map_or(rect, |outer| rect.shared_with(&outer))));
        outer
    }

    pub fn clip_to(&mut self, rect: Option<Rect>) {
        self.clip = rect;
        self.shapes.push(Shape::ClipTo(rect));
    }

    pub fn island_within(&mut self, rect: Rect) -> Option<Rect> {
        let outer = self.island;

        self.island_to(outer.or(Some(rect)));
        outer
    }

    pub fn island_to(&mut self, rect: Option<Rect>) {
        self.island = rect;
        self.shapes.push(Shape::Island(rect));
    }

    pub fn mainland(&mut self, rect: Rect) {
        self.shapes.push(Shape::Mainland(rect));
    }

    pub fn moving(&mut self, moving: Moving) {
        self.shapes.push(Shape::Moving(moving));
    }

    pub fn gliding(&mut self, who: Glider, along: Along, rect: Rect, colour: Rgb, radius: f32) {
        self.moving(Moving::Gliding {
            who,
            along,
            rect,
            tint: Tint::solid(colour),
            radius,
            is_held: false,
        });
    }

    pub fn on_what_glides(&mut self, who: Glider, draw: impl FnOnce(&mut Self)) {
        self.moving(Moving::ShownOn(Some(who)));
        draw(self);
        self.moving(Moving::ShownOn(None));
    }

    pub fn scrolled(&mut self, who: &str, view: Rect, (scrolled, most): (f32, f32), is_held: bool) {
        if most <= 0.0 {
            return;
        }

        let width = self.of(4.0);
        let height = (view.height * view.height / (view.height + most)).max(self.of(24.0));
        let top = view.y + (view.height - height) * scrolled / most;

        self.moving(Moving::Gliding {
            who: Glider::Of(named(("scrolled", who))),
            along: Along::Down,
            rect: Rect::new(
                view.right() - width - self.of(2.0),
                top.round(),
                width,
                height.round(),
            ),
            tint: Tint::solid(mixed(self.wear.ground, self.wear.text, 0.3)),
            radius: width / 2.0,
            is_held,
        });
    }

    pub fn enter(&mut self, who: Entrance, from: (f32, f32)) {
        let from = (self.of(from.0), self.of(from.1));

        self.come(Coming::from(who, from));
    }

    pub fn come(&mut self, coming: Coming) {
        self.moving(Moving::Enter(coming));
    }

    pub fn entered(&mut self) {
        self.moving(Moving::Entered);
    }

    pub fn write(&mut self, x: f32, y: f32, text: &str, ink: Ink) {
        if text.is_empty() {
            return;
        }

        self.shapes.push(Shape::Text {
            x: x.round(),
            y: y.round(),
            text: text.into(),
            size: ink.size,
            tint: Tint::solid(ink.colour),
            behind: ink.behind,
            is_bold: ink.is_bold,
        });
    }
}

pub fn named(who: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();

    who.hash(&mut hasher);
    hasher.finish()
}

fn with_as_much_on_both_sides(room: f32, side: f32) -> f32 {
    let side = side.round();

    if (room.round() - side) % 2.0 == 0.0 {
        side
    } else if side > 1.0 {
        side - 1.0
    } else {
        side
    }
}

fn seen_whole(around: Rect, rect: Rect, clip: Rect) -> Rect {
    let begins = |around: f32, rect: f32, clip: f32| {
        if rect >= clip {
            around.max(clip)
        } else {
            around
        }
    };
    let ends = |around: f32, rect: f32, clip: f32| {
        if rect <= clip {
            around.min(clip)
        } else {
            around
        }
    };
    let (left, top) = (
        begins(around.x, rect.x, clip.x),
        begins(around.y, rect.y, clip.y),
    );
    let (right, bottom) = (
        ends(around.right(), rect.right(), clip.right()),
        ends(around.bottom(), rect.bottom(), clip.bottom()),
    );

    Rect::new(left, top, right - left, bottom - top)
}

#[cfg(test)]
mod tests {
    use vde_core::{Drawing, Picture, Pixels, Size};
    use vde_theme::{Appearance, Theme, contrast};

    use super::Sketch;
    use crate::{Glider, Icon, Measure, Moving, Rect, Shape, Wear};

    #[test]
    fn a_heavier_ring_is_twice_as_thick_stays_within_the_clip_and_keeps_contrast() {
        let clip = Rect::new(10.0, 10.0, 100.0, 100.0);
        let rect = Rect::new(10.0, 40.0, 100.0, 20.0);
        let measure = Measure::like(1.0, 8.0, 16.0);
        let wear = Wear::of(Theme::of(Appearance::Dark));

        let ring_of = |heavy: bool| {
            let mut on = Sketch::new(&wear, &measure);

            on.clip = Some(clip);
            on.has_heavy_ring = heavy;
            on.ring(Glider::Ring, rect, 7.0);

            match on.shapes.pop().unwrap() {
                Shape::Moving(Moving::Ring { rect, width, .. }) => (rect, width),
                other => panic!("expected ring, got {other:?}"),
            }
        };

        let (usual_rect, usual_width) = ring_of(false);
        let (heavy_rect, heavy_width) = ring_of(true);

        assert_eq!(heavy_width, 2.0 * usual_width);
        assert_eq!(heavy_rect, usual_rect);
        assert!(heavy_rect.x >= clip.x && heavy_rect.right() <= clip.right());
        assert!(heavy_rect.y >= clip.y && heavy_rect.bottom() <= clip.bottom());

        for appearance in [Appearance::Dark, Appearance::Light] {
            for theme in [
                Theme::of(appearance),
                Theme::of(appearance).in_high_contrast(),
            ] {
                let wear = Wear::of(theme);

                for surface in [wear.ground, wear.bar, wear.raised, wear.lifted] {
                    assert!(
                        contrast(wear.accent_ink, surface) >= 3.0,
                        "{appearance:?} {surface:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_ring_stays_whole_where_there_is_no_room_around_what_it_marks() {
        let clip = Rect::new(10.0, 10.0, 100.0, 100.0);
        let ring = |rect: Rect| super::seen_whole(rect.inset(-3.0), rect, clip);

        assert_eq!(
            ring(Rect::new(10.0, 40.0, 100.0, 20.0)),
            Rect::new(10.0, 37.0, 100.0, 26.0)
        );
        assert_eq!(
            ring(Rect::new(12.0, 10.0, 50.0, 20.0)),
            Rect::new(10.0, 10.0, 55.0, 23.0)
        );
        assert_eq!(
            ring(Rect::new(20.0, 0.0, 50.0, 20.0)),
            Rect::new(17.0, -3.0, 56.0, 26.0)
        );
    }

    fn margins_in(tile: f32, draw: impl FnOnce(&mut Sketch<'_>, Rect)) -> [f32; 4] {
        let (wear, measure) = (
            Wear::of(Theme::of(Appearance::Dark)),
            Measure::like(1.0, 8.0, 16.0),
        );

        let mut on = Sketch::new(&wear, &measure);
        let around = Rect::new(7.0, 3.0, tile, tile);

        draw(&mut on, around);

        let [Shape::Picture { rect, .. } | Shape::Icon { rect, .. }] = on.shapes.as_slice() else {
            panic!("one thing is drawn");
        };

        [
            rect.x - around.x,
            around.right() - rect.right(),
            rect.y - around.y,
            around.bottom() - rect.bottom(),
        ]
    }

    #[test]
    fn a_picture_has_as_much_room_on_every_side_of_its_tile() {
        let square = |side| {
            Pixels::clear(Size {
                width: side,
                height: side,
            })
        };
        let drawn = Picture::of_a_drawing(
            64,
            Drawing {
                fitted: &[16, 20, 24, 32],
                draw: Box::new(move |side| Some(square(side))),
            },
        )
        .unwrap();
        let plain = Picture::from(square(48));

        for tile in 28..=72 {
            let tile = tile as f32;

            for picture in [&drawn, &plain] {
                let margins = margins_in(tile, |on, around| {
                    on.picture_amid(around, tile * 0.62, picture);
                });

                assert_eq!(margins, [margins[0]; 4], "in a tile of {tile}");
            }

            let margins = margins_in(tile, |on, around| {
                on.icon_within(around, 17.0, Icon::Bell, on.wear.text, on.wear.bar);
            });

            assert_eq!(margins, [margins[0]; 4], "in a tile of {tile}");
        }

        assert_eq!(
            margins_in(40.0, |on, around| on.picture_amid(around, 25.0, &drawn)),
            [8.0; 4]
        );
    }
}
