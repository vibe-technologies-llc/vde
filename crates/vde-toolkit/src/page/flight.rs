use std::sync::Arc;

use vde_core::{Picture, Size};
use vde_widgets::{Rect, Shape, named};

use super::Pen;
use crate::element::{Canvas, Flies};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flying<'a> {
    pub key: &'a str,
    pub from: Rect,
    pub share: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hero {
    pub key: String,
    pub at: Rect,
    pub is_a_tile: bool,
}

#[derive(Clone, Debug)]
pub struct Landing {
    at: Rect,
    share: f32,
    halvings: Arc<[Picture]>,
}

impl Flying<'_> {
    pub fn on_the_way_to(&self, to: Rect) -> Rect {
        const HARDLY_WIDER: f32 = 1.0;

        let from = self.from;
        let grows = to.width - from.width;

        let along = if grows.abs() < HARDLY_WIDER {
            self.share
        } else {
            let wide = from.width.max(1.0)
                * (to.width / from.width.max(1.0))
                    .max(f32::EPSILON)
                    .powf(self.share);

            ((wide - from.width) / grows).clamp(0.0, 1.0)
        };
        let between = |one: f32, other: f32| one + (other - one) * along;

        Rect::new(
            between(from.x, to.x),
            between(from.y, to.y),
            between(from.width, to.width),
            between(from.height, to.height),
        )
    }
}

pub fn covering(rect: Rect, size: Size) -> Rect {
    let (wide, tall) = (size.width.max(1) as f32, size.height.max(1) as f32);

    let scale = (rect.width / wide).max(rect.height / tall);

    rect.centered(wide * scale, tall * scale)
}

pub fn halved_to(halvings: &[Picture], placed: Rect) -> Option<&Picture> {
    let is_enough = |halving: &&Picture| {
        halving.size.width as f32 >= placed.width && halving.size.height as f32 >= placed.height
    };

    halvings
        .iter()
        .rfind(is_enough)
        .or_else(|| halvings.first())
}

impl<'a, M: Clone + 'static> Pen<'a, '_, M> {
    pub(super) fn flight_of(&self, key: &str) -> Option<Flying<'a>> {
        self.look.flight.filter(|flying| flying.key == key)
    }

    pub(super) fn draw_what_it_flies_out_of(
        &mut self,
        canvas: &Canvas<M>,
        share: f32,
        rect: Rect,
        who: u64,
    ) {
        let Some(lies_in) = &canvas.lies_in else {
            return;
        };
        let (targets, zooms) = (self.targets.len(), self.zooms.len());
        let view = std::mem::replace(&mut self.view, rect);
        let hearing = self.hearing.take();

        self.is_below_a_flight = true;
        self.draw(&lies_in.seen, rect, named((who, "what it lies in")));
        self.is_below_a_flight = false;
        self.hearing = hearing;
        self.view = view;
        self.targets.truncate(targets);
        self.zooms.truncate(zooms);
        self.on.faded(rect, self.behind, share, 0.0);
    }

    pub(super) fn lands_as_a_tile(&mut self, flies: &Flies, rect: Rect) -> bool {
        if self.is_below_a_flight {
            return self.flight_of(&flies.key).is_some();
        }

        let flying = self
            .flight_of(&flies.key)
            .map(|flying| (flying.on_the_way_to(rect), flying.share));
        let at = flying.map_or(rect, |(at, _)| at);

        self.heroes.push(Hero {
            key: flies.key.clone(),
            at,
            is_a_tile: true,
        });

        let Some((at, share)) = flying else {
            return false;
        };

        self.landing = Some(Landing {
            at,
            share,
            halvings: Arc::clone(&flies.halvings),
        });
        true
    }

    pub(super) fn draw_what_lands(&mut self) {
        let Some(Landing {
            at,
            share,
            halvings,
        }) = self.landing.take()
        else {
            return;
        };
        let view = self.view;
        let outer = self.on.clip_within(view);

        self.on.faded(view, self.behind, 1.0 - share, 0.0);

        self.on.clip_within(at);

        if let Some(halving) = halved_to(&halvings, at) {
            self.on.shapes.push(Shape::Picture {
                rect: covering(at, halving.size),
                picture: halving.clone(),
                opacity: 1.0,
            });
        }

        self.on.clip_to(outer);
    }
}

#[cfg(test)]
mod tests {
    use vde_widgets::Rect;

    use super::{Flying, covering};

    #[test]
    fn what_flies_begins_where_it_was_ends_where_it_goes_and_only_ever_grows() {
        let from = Rect::new(300.0, 200.0, 180.0, 120.0);
        let to = Rect::new(0.0, 34.0, 960.0, 640.0);

        let at = |share| {
            Flying {
                key: "",
                from,
                share,
            }
            .on_the_way_to(to)
        };
        let near = |one: Rect, other: Rect| {
            (one.x - other.x).abs() + (one.width - other.width).abs() < 0.1
        };

        assert!(near(at(0.0), from));
        assert!(near(at(1.0), to));

        let widths: Vec<f32> = (0..=20).map(|step| at(step as f32 / 20.0).width).collect();

        assert!(widths.is_sorted());
        assert!(at(0.5).width < (from.width + to.width) / 2.0);
    }

    #[test]
    fn what_flies_keeps_its_shape_and_leaves_no_edge_bare() {
        let wide = covering(
            Rect::new(0.0, 0.0, 100.0, 100.0),
            vde_core::Size {
                width: 400,
                height: 200,
            },
        );

        assert_eq!((wide.x, wide.width, wide.height), (-50.0, 200.0, 100.0));
    }

    #[test]
    fn what_keeps_its_size_still_moves() {
        let flying = Flying {
            key: "",
            from: Rect::new(0.0, 0.0, 100.0, 50.0),
            share: 0.5,
        };
        let half = flying.on_the_way_to(Rect::new(40.0, 20.0, 100.0, 50.0));

        assert_eq!((half.x, half.y), (20.0, 10.0));
    }
}
