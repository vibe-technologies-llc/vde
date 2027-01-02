use std::collections::HashMap;

use vde_core::{Rgb, Size};
use vde_widgets::{Rect, Shape};

use super::{
    Deed, Pen,
    closeness::{FITTED, PIXEL_BY_PIXEL},
    flight::{Hero, covering, halved_to},
};
use crate::{
    element::{Canvas, Hand, Nearness},
    heard::Label,
    words,
};

const LARGEST_SCALE: f32 = 8.0;

pub type Canvases = HashMap<String, Seeing>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seeing {
    pub size: Size,
    pub zoom: f32,
    pub middle: (f32, f32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Easel {
    pub key: String,
    pub view: Rect,
    pub picture: Rect,
    pub seeing: Seeing,
}

impl Seeing {
    pub const fn fitted(size: Size) -> Self {
        Self {
            size,
            zoom: 1.0,
            middle: (0.5, 0.5),
        }
    }

    pub fn nearer_to(&self, goal: &Self, share: f32) -> Self {
        const HARDLY_LARGER: f32 = 0.001;
        const HARDLY_ASIDE: f32 = 0.0002;

        let between = |from: f32, to: f32| from + (to - from) * share;

        let seen = Self {
            size: goal.size,
            zoom: between(self.zoom.recip(), goal.zoom.recip()).recip(),
            middle: (
                between(self.middle.0, goal.middle.0),
                between(self.middle.1, goal.middle.1),
            ),
        };

        let is_there = (seen.zoom / goal.zoom - 1.0).abs() < HARDLY_LARGER
            && (seen.middle.0 - goal.middle.0).abs() < HARDLY_ASIDE
            && (seen.middle.1 - goal.middle.1).abs() < HARDLY_ASIDE;

        if is_there { *goal } else { seen }
    }
}

impl Easel {
    pub fn laid(key: &str, view: Rect, seeing: Seeing) -> Self {
        let scale = fitted(view, seeing.size) * seeing.zoom;
        let (width, height) = (
            (seeing.size.width as f32 * scale).round(),
            (seeing.size.height as f32 * scale).round(),
        );

        let picture = Rect::new(
            along(view.x, view.width, width, seeing.middle.0),
            along(view.y, view.height, height, seeing.middle.1),
            width,
            height,
        );

        Self {
            key: key.to_owned(),
            view,
            picture,
            seeing,
        }
    }

    pub fn zoomed(&self, (x, y): (f32, f32), notches: f32) -> Seeing {
        const A_NOTCH: f32 = 1.25;

        self.zoomed_to((x, y), self.seeing.zoom * A_NOTCH.powf(notches))
    }

    pub fn at_scale(&self, at: (f32, f32), scale: f32) -> Seeing {
        self.zoomed_to(at, scale / fitted(self.view, self.seeing.size))
    }

    pub fn between_fitted_and_whole(&self, at: (f32, f32)) -> Seeing {
        if self.seeing.zoom > 1.0 {
            Seeing::fitted(self.seeing.size)
        } else {
            self.at_scale(at, 1.0)
        }
    }

    pub fn is_larger_than_its_view(&self) -> bool {
        self.picture.width > self.view.width || self.picture.height > self.view.height
    }

    pub fn is_fitted(&self) -> bool {
        self.seeing.zoom <= 1.0
    }

    pub fn is_smaller_when_fitted(&self) -> bool {
        fitted(self.view, self.seeing.size) < 1.0
    }

    pub fn nearness(&self) -> Nearness {
        if self.is_fitted() {
            Nearness::Fitted
        } else {
            Nearness::Percent((self.scale() * 100.0).round().max(0.0) as u32)
        }
    }

    pub fn stop_of_the_pixels(&self) -> f32 {
        if self.is_smaller_when_fitted() {
            PIXEL_BY_PIXEL
        } else {
            FITTED
        }
    }

    pub fn along(&self) -> f32 {
        let fitted = fitted(self.view, self.seeing.size);
        let scale = fitted * self.seeing.zoom;
        let pixels = self.stop_of_the_pixels();

        let along = if scale <= 1.0 && fitted < 1.0 {
            (pixels - FITTED).mul_add((scale / fitted).ln() / fitted.recip().ln(), FITTED)
        } else {
            (1.0 - pixels).mul_add(scale.ln() / LARGEST_SCALE.ln(), pixels)
        };

        along.clamp(FITTED, 1.0)
    }

    pub fn seen_along(&self, along: f32) -> Seeing {
        const DRAWN_TO_THE_PIXELS: f32 = 0.02;

        let fitted = fitted(self.view, self.seeing.size);
        let pixels = self.stop_of_the_pixels();
        let middle = (
            self.view.x + self.view.width / 2.0,
            self.view.y + self.view.height / 2.0,
        );

        let scale = if (along - pixels).abs() < DRAWN_TO_THE_PIXELS {
            1.0
        } else if along < pixels {
            let share = ((along - FITTED) / (pixels - FITTED)).max(0.0);

            fitted.powf(1.0 - share)
        } else {
            LARGEST_SCALE.powf((along - pixels) / (1.0 - pixels))
        };

        self.at_scale(middle, scale)
    }

    fn zoomed_to(&self, (x, y): (f32, f32), zoom: f32) -> Seeing {
        let fitted = fitted(self.view, self.seeing.size);
        let most = (LARGEST_SCALE / fitted).max(1.0);
        let zoom = zoom.clamp(1.0, most);

        let kept = |at: f32, from: f32, length: f32, view: (f32, f32), size: i32| {
            let share = ((at - from) / length.max(1.0)).clamp(0.0, 1.0);
            let longer = size as f32 * fitted * zoom;

            let middle = (view.0 + view.1 / 2.0 - (at - share * longer)) / longer.max(1.0);

            within(middle, view.1, longer)
        };
        let Size { width, height } = self.seeing.size;

        Seeing {
            zoom,
            middle: (
                kept(
                    x,
                    self.picture.x,
                    self.picture.width,
                    (self.view.x, self.view.width),
                    width,
                ),
                kept(
                    y,
                    self.picture.y,
                    self.picture.height,
                    (self.view.y, self.view.height),
                    height,
                ),
            ),
            ..self.seeing
        }
    }

    pub fn panned(&self, (across, down): (f32, f32)) -> Seeing {
        let (x, y) = self.seeing.middle;
        let moved = |middle: f32, by: f32, view: f32, length: f32| {
            within(
                within(middle, view, length) + by / length.max(1.0),
                view,
                length,
            )
        };

        Seeing {
            middle: (
                moved(x, across, self.view.width, self.picture.width),
                moved(y, down, self.view.height, self.picture.height),
            ),
            ..self.seeing
        }
    }

    pub fn scale(&self) -> f32 {
        self.picture.width / self.seeing.size.width.max(1) as f32
    }

    pub fn placed(&self, piece: vde_core::Rect) -> Rect {
        let Size { width, height } = self.seeing.size;
        let across = |at: i32| {
            (self.picture.x + at as f32 * self.picture.width / width.max(1) as f32).round()
        };
        let down = |at: i32| {
            (self.picture.y + at as f32 * self.picture.height / height.max(1) as f32).round()
        };

        let (left, top) = (across(piece.origin.x), down(piece.origin.y));

        Rect::new(
            left,
            top,
            across(piece.right()) - left,
            down(piece.bottom()) - top,
        )
    }
}

fn fitted(view: Rect, size: Size) -> f32 {
    (view.width / size.width.max(1) as f32)
        .min(view.height / size.height.max(1) as f32)
        .clamp(f32::EPSILON, 1.0)
}

fn within(middle: f32, view: f32, length: f32) -> f32 {
    if length <= view {
        0.5
    } else {
        let half = view / 2.0 / length;

        middle.clamp(half, 1.0 - half)
    }
}

fn along(from: f32, view: f32, length: f32, middle: f32) -> f32 {
    (from + view / 2.0 - within(middle, view, length) * length).round()
}

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_a_canvas(&mut self, canvas: &Canvas<M>, rect: Rect, who: u64) {
        let seeing = self
            .look
            .canvases
            .get(&canvas.key)
            .copied()
            .filter(|seeing| seeing.size == canvas.size)
            .unwrap_or(Seeing::fitted(canvas.size));
        let easel = Easel::laid(&canvas.key, rect, seeing);
        let flying = canvas
            .lies_in
            .as_ref()
            .and_then(|lies_in| self.flight_of(&lies_in.key));

        if let Some(flying) = flying {
            self.draw_what_it_flies_out_of(canvas, flying.share, rect, who);
        }

        let flown_to = flying.map(|flying| flying.on_the_way_to(easel.picture));
        let drawn = Easel {
            picture: flown_to.map_or(easel.picture, |at| covering(at, canvas.size)),
            ..easel.clone()
        };
        let picture = flown_to.unwrap_or(easel.picture);
        let shown = picture.shared_with(&rect);
        let outer = self.on.clip_within(rect);
        let island = self.on.island_within(rect);
        let (thin, line) = (self.on.thin(), self.on.wear.line);

        if matches!(canvas.hand, Hand::Draws(_)) {
            self.on.border(picture.inset(-thin), line, 0.0, thin);
        }

        let within = self.on.clip_within(picture);

        if let Some(under) = &canvas.under {
            under(drawn.picture, self.on);
        }

        let pieces = canvas
            .closer
            .as_ref()
            .filter(|closer| drawn.scale() > closer.than)
            .map_or(&canvas.pieces, |closer| &closer.pieces);

        for piece in pieces.iter() {
            let placed = drawn.placed(piece.at);
            let part = placed.shared_with(&shown);

            if part.width <= 0.0 || part.height <= 0.0 {
                continue;
            }

            if let Some(halving) = halved_to(&piece.halvings, placed) {
                self.on.shapes.push(Shape::Picture {
                    rect: placed,
                    picture: halving.clone(),
                    opacity: 1.0,
                });
            }
        }

        self.on.clip_to(within);

        if let Some(over) = &canvas.over {
            over(drawn.picture, self.on);
        }

        self.on.clip_to(outer);

        if matches!(canvas.hand, Hand::Looks(_))
            && flying.is_none()
            && easel.is_larger_than_its_view()
        {
            self.draw_where_it_is_looked_at(canvas, &easel);
        }

        self.on.island_to(island);

        if let Some(lies_in) = &canvas.lies_in {
            self.leaves
                .push((canvas.key.clone(), lies_in.leaves.clone()));
            self.heroes.push(Hero {
                key: lies_in.key.clone(),
                at: picture,
                is_a_tile: false,
            });
        }

        self.easels.push((who, easel));

        match &canvas.hand {
            Hand::Draws(stroked) if shown.width > 0.0 && shown.height > 0.0 => {
                let deed = Deed::Stroke {
                    pad: None,
                    area: picture,
                    said: stroked.clone(),
                };

                self.call(who, || Label::named(words::picture()));
                self.target(who, shown, deed, None);
            }

            Hand::Looks(turned) => {
                self.call(who, || Label::named(words::picture()));
                self.target(who, rect, Deed::Look(canvas.gives.clone()), None);

                if let Some(target) = self.targets.last_mut() {
                    target.wheeled = Some(turned.clone());
                    target.is_passed_by_keys = true;
                }
            }

            Hand::Draws(_) => {}
        }
    }

    fn draw_where_it_is_looked_at(&mut self, canvas: &Canvas<M>, easel: &Easel) {
        const WIDEST: f32 = 150.0;
        const TALLEST: f32 = 100.0;
        const FROM_THE_EDGES: f32 = 14.0;
        const LEAST_ROOM: f32 = 3.0;
        const ROUND: f32 = 6.0;
        const SHADE: f32 = 14.0;
        const BLACK: Rgb = Rgb::new(0, 0, 0);
        const WHITE: Rgb = Rgb::new(255, 255, 255);
        const LEFT_OUT: f32 = 0.45;

        let view = easel.view;
        let size = canvas.size;
        let scale = (self.on.of(WIDEST) / size.width.max(1) as f32)
            .min(self.on.of(TALLEST) / size.height.max(1) as f32);

        let (width, height) = (
            (size.width as f32 * scale).round().max(1.0),
            (size.height as f32 * scale).round().max(1.0),
        );

        if view.width < LEAST_ROOM * width || view.height < LEAST_ROOM * height {
            return;
        }

        let from = self.on.of(FROM_THE_EDGES);
        let map = Rect::new(
            (view.right() - from - width).round(),
            (view.bottom() - from - height).round(),
            width,
            height,
        );
        let small = Easel {
            picture: map,
            ..easel.clone()
        };
        let (thin, wear) = (self.on.thin(), *self.on.wear);

        self.on.shade(map, self.on.of(SHADE), 0.5);
        self.on.fill(map.inset(-thin), wear.line, self.on.of(ROUND));
        self.on.fill(map, wear.ground, 0.0);

        for piece in canvas.pieces.iter() {
            let placed = small.placed(piece.at);

            if let Some(halving) = halved_to(&piece.halvings, placed) {
                self.on.shapes.push(Shape::Picture {
                    rect: placed,
                    picture: halving.clone(),
                    opacity: 1.0,
                });
            }
        }

        let along = |at: f32, from: f32, length: f32, to: f32, map: f32| {
            (to + ((at - from) / length.max(1.0)).clamp(0.0, 1.0) * map).round()
        };
        let picture = easel.picture;

        let across = |at: f32| along(at, picture.x, picture.width, map.x, map.width);
        let down = |at: f32| along(at, picture.y, picture.height, map.y, map.height);

        let (left, top) = (across(view.x), down(view.y));

        let part = Rect::new(
            left,
            top,
            across(view.right()) - left,
            down(view.bottom()) - top,
        );

        for left_out in [
            Rect::new(map.x, map.y, map.width, part.y - map.y),
            Rect::new(
                map.x,
                part.bottom(),
                map.width,
                map.bottom() - part.bottom(),
            ),
            Rect::new(map.x, part.y, part.x - map.x, part.height),
            Rect::new(
                part.right(),
                part.y,
                map.right() - part.right(),
                part.height,
            ),
        ] {
            if left_out.width > 0.0 && left_out.height > 0.0 {
                self.on.faded(left_out, BLACK, LEFT_OUT, 0.0);
            }
        }

        self.on.border(part, WHITE, 0.0, self.on.of(1.5).max(1.0));
    }
}

#[cfg(test)]
mod tests {
    use vde_core::{Picture, Pixels, Size};
    use vde_widgets::Rect;

    use super::{Easel, Seeing, halved_to};
    use crate::element::Piece;

    const VIEW: Rect = Rect::new(100.0, 50.0, 400.0, 300.0);

    fn size(width: i32, height: i32) -> Size {
        Size { width, height }
    }

    #[test]
    fn a_large_picture_is_fitted_and_a_small_one_is_not_blown_up() {
        let large = Easel::laid("a", VIEW, Seeing::fitted(size(1600, 800)));
        let small = Easel::laid("a", VIEW, Seeing::fitted(size(40, 20)));

        assert_eq!(large.picture, Rect::new(100.0, 100.0, 400.0, 200.0));
        assert_eq!(large.scale(), 0.25);
        assert_eq!(small.picture, Rect::new(280.0, 190.0, 40.0, 20.0));
        assert_eq!(
            large.placed(vde_core::Rect::new(800, 400, 256, 256)),
            Rect::new(300.0, 200.0, 64.0, 64.0)
        );
    }

    #[test]
    fn zooming_keeps_what_is_under_the_pointer_where_it_is() {
        let fitted = Easel::laid("a", VIEW, Seeing::fitted(size(1600, 1200)));
        let at = (200.0, 125.0);
        let under = |easel: &Easel| {
            (
                (at.0 - easel.picture.x) / easel.scale(),
                (at.1 - easel.picture.y) / easel.scale(),
            )
        };

        let closer = Easel::laid("a", VIEW, fitted.zoomed(at, 4.0));
        let back = Easel::laid("a", VIEW, closer.zoomed(at, -40.0));
        let closest = Easel::laid("a", VIEW, fitted.zoomed(at, 100.0));

        assert!((under(&closer).0 - under(&fitted).0).abs() < 4.0);
        assert!((under(&closer).1 - under(&fitted).1).abs() < 4.0);
        assert!(closer.picture.width > 2.0 * VIEW.width);
        assert!(closer.is_larger_than_its_view());
        assert!(!fitted.is_larger_than_its_view());
        assert_eq!(back.picture, fitted.picture);
        assert_eq!(closest.scale(), 8.0);
    }

    #[test]
    fn two_clicks_go_between_the_whole_picture_and_one_pixel_on_one_pixel() {
        let at = (200.0, 125.0);
        let laid = |seeing| Easel::laid("a", VIEW, seeing);

        let fitted = laid(Seeing::fitted(size(1600, 1200)));
        let whole = laid(fitted.between_fitted_and_whole(at));
        let back = laid(whole.between_fitted_and_whole(at));
        let small = laid(Seeing::fitted(size(40, 20)));

        assert_eq!((whole.scale(), whole.picture.width), (1.0, 1600.0));
        assert_eq!(back.picture, fitted.picture);
        assert_eq!(
            laid(small.between_fitted_and_whole(at)).picture,
            small.picture
        );
    }

    #[test]
    fn a_picture_is_drawn_from_the_smallest_halving_that_is_large_enough() {
        let piece = Piece {
            at: vde_core::Rect::new(0, 0, 80, 40),
            halvings: [(80, 40), (40, 20), (20, 10)]
                .map(|(width, height)| Picture::from(Pixels::clear(size(width, height))))
                .into(),
        };
        let drawn = |width: f32, height: f32| {
            halved_to(&piece.halvings, Rect::new(0.0, 0.0, width, height))
                .unwrap()
                .size
                .width
        };

        assert_eq!(drawn(160.0, 80.0), 80);
        assert_eq!(drawn(41.0, 20.5), 80);
        assert_eq!(drawn(40.0, 20.0), 40);
        assert_eq!(drawn(8.0, 4.0), 20);
    }

    #[test]
    fn a_picture_is_panned_no_further_than_its_edges() {
        let fitted = Easel::laid("a", VIEW, Seeing::fitted(size(1600, 1200)));
        let closer = Easel::laid("a", VIEW, fitted.zoomed((300.0, 200.0), 8.0));

        let right = Easel::laid("a", VIEW, closer.panned((1e6, 1e6)));
        let left = Easel::laid("a", VIEW, right.panned((-10.0, 0.0)));

        assert_eq!(fitted.panned((50.0, 50.0)), fitted.seeing);
        assert_eq!(right.picture.right(), VIEW.right());
        assert_eq!(right.picture.bottom(), VIEW.bottom());
        assert_eq!(left.picture.x, right.picture.x + 10.0);
    }
}
