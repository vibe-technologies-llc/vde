use vde_core::Rgb;
use vde_widgets::{Coming, Entrance, Rect, named};

use super::{Pen, Side, Turn};
use crate::element::{Element, Paged, PagesLie};

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn side_it_comes_from(&mut self, who: u64, (place, page): (usize, u64)) -> Side {
        let turned = match self.look.turned.get(&who) {
            Some(before) if before.page == page => Turn { place, ..*before },

            Some(before) => Turn {
                page,
                place,
                side: if place < before.place {
                    Side::Before
                } else if place > before.place {
                    Side::After
                } else {
                    Side::There
                },
            },

            None => Turn {
                page,
                place,
                side: Side::There,
            },
        };

        self.turned.insert(who, turned);
        turned.side
    }

    pub(super) fn draw_a_page_of_a_strip(&mut self, paged: &Paged<M>, rect: Rect, who: u64) {
        const A_SHORT_WAY: f32 = 24.0;

        let strip = self.alone(named(("strip", &paged.strip)));
        let page = named((strip, &paged.page));

        let side = self.side_it_comes_from(strip, (paged.place, page)).share();
        let shown = self.where_a_strip_is_seen(rect, super::stretches(&paged.inner));

        let (from, takes_the_place_of_another) = match paged.lie {
            PagesLie::BesideOneAnother => ((side * shown.width, 0.0), false),
            PagesLie::BelowOneAnother => ((0.0, side * self.on.of(A_SHORT_WAY)), true),
        };

        let outer = self.on.clip_within(shown);

        self.on.come(Coming {
            is_there: true,
            fades: false,
            is_held: true,
            ..Coming::from(Entrance::Of(strip), (0.0, 0.0)).at((rect.x, rect.y - self.lies_from))
        });
        self.on.come(Coming {
            takes_the_place_of_another,
            ..Coming::from(Entrance::Page(page), from)
        });
        self.draw(&paged.inner, rect, named((who, &paged.page)));
        self.on.entered();
        self.on.entered();
        self.on.clip_to(outer);
    }

    fn where_a_strip_is_seen(&self, rect: Rect, is_cut_by_itself: bool) -> Rect {
        const NEAR_THE_EDGE: f32 = 40.0;
        const AROUND_A_RING: f32 = 5.0;

        let near = self.on.of(NEAR_THE_EDGE);
        let around = if is_cut_by_itself {
            0.0
        } else {
            self.on.of(AROUND_A_RING)
        };
        let view = self.card.unwrap_or(self.view);
        let is_scrolled = self.region.is_some() && self.card.is_none();

        let reaches = |gap: f32| -> bool { is_scrolled || (0.0..=near).contains(&gap) };

        let (left, right) = if reaches(rect.x - view.x) && reaches(view.right() - rect.right()) {
            (view.x, view.right())
        } else {
            (rect.x - around, rect.right() + around)
        };
        let top = rect.y - around;
        let bottom = if reaches(view.bottom() - rect.bottom()) {
            view.bottom().max(rect.bottom())
        } else {
            rect.bottom() + around
        };

        Rect::new(left, top, right - left, bottom - top)
    }

    pub(super) fn draw_with_one_mark(
        &mut self,
        list: &str,
        inner: &Element<M>,
        rect: Rect,
        who: u64,
    ) {
        let list = self.alone(named(("mark", list)));
        let outer = self.mark.replace(list);

        self.draw(inner, rect, who);
        self.mark = outer;
    }

    pub(super) const fn has_one_mark(&self) -> bool {
        self.mark.is_some()
    }

    pub(super) fn mark_if_chosen(
        &mut self,
        entry: u64,
        (rect, colour, radius): (Rect, Rgb, f32),
        is_chosen: bool,
    ) {
        if let Some(list) = self.mark {
            self.on.glow((list, entry), rect, colour, radius, is_chosen);
        }
    }
}
