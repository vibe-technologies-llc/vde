use vde_aloud::Role;
use vde_widgets::{Rect, named};

use super::{Bar, BarOf, Deed, LANE, Pen, Region};
use crate::{
    heard::Label,
    plane::{LaidPlane, Plane, PlaneSpan},
};

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_a_plane(&mut self, plane: &Plane<M>, rect: Rect) {
        let who = named(("grid", &plane.key));
        let outer = self.on.clip_within(rect);
        let island = self.on.island_within(rect);

        (plane.draw)(rect, self.on);
        self.on.island_to(island);
        self.on.clip_to(outer);

        let is_both = plane.across.most > 0.0 && plane.down.most > 0.0;
        let across = self.draw_a_bar_of_a_plane((&plane.key, true), &plane.across, rect, is_both);
        let down = self.draw_a_bar_of_a_plane((&plane.key, false), &plane.down, rect, is_both);

        self.planes.push(LaidPlane {
            who,
            area: rect,
            scale: self.on.measure.scale,
            across,
            down,
        });
        self.call(who, || Label {
            role: Some(Role::Canvas),
            ..Label::named(plane.name.clone())
        });
        self.target(who, rect, Deed::Cells, plane.menu.clone());
        self.ring(who, rect);
    }

    fn draw_a_bar_of_a_plane(
        &mut self,
        (key, is_across): (&str, bool),
        span: &PlaneSpan,
        rect: Rect,
        is_beside_another: bool,
    ) -> Option<usize> {
        if span.most <= 0.0 {
            return None;
        }

        let place = self.regions.len();
        let wide = self.on.of(LANE);
        let corner = if is_beside_another { wide } else { 0.0 };
        let (scrolled, most) = (span.at as f32, span.most as f32);

        let bar = if is_across {
            let lane = Rect::new(rect.x, rect.bottom() - wide, rect.width - corner, wide);

            Bar::drawn_across(
                BarOf::Region(place),
                rect,
                lane,
                (scrolled, most),
                self.look,
                self.on,
            )
        } else {
            let lane = Rect::new(rect.right() - wide, rect.y, wide, rect.height - corner);

            Bar::drawn(
                BarOf::Region(place),
                rect,
                lane,
                (scrolled, most),
                self.look,
                self.on,
            )
        };

        self.regions.push(Region {
            key: format!("plane {key} {is_across}"),
            view: rect,
            scrolled,
            most,
            bar,
            is_beside_the_page: true,
            is_sideways: is_across,
            within: self.region,
        });
        Some(place)
    }
}
