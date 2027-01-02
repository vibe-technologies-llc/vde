use vde_core::Rgb;
use vde_widgets::{Coming, Entrance, Glider, Measure, Moving, Rect, Tint, Wear, mixed};

use super::{
    Deed, LiesOn, Pen, RADIUS,
    framed::{SidePane, Stands},
    named, tall, wide,
};
use crate::element::{Area, Element, Ground, Ruled, Way, Wide};

pub const CARD: f32 = 10.0;
const BUTTON: f32 = 7.0;
const WELL: f32 = 8.0;
const INSIDE_A_ROW: f32 = 3.0;
const TOWARDS_THE_TEXT: f32 = 0.06;
const EDGE_OF_WHAT_IS_WRITTEN: f32 = 3.0;
const FARTHEST_FROM_THE_EDGE: f32 = 16.0;

pub fn ground_of_what_is_opened(wear: &Wear) -> Rgb {
    mixed(wear.raised, wear.text, TOWARDS_THE_TEXT)
}

pub fn ground_of_a_button_on_what_is_opened(wear: &Wear) -> Rgb {
    mixed(wear.ground, wear.text, 0.24)
}

fn ground_of(ground: Ground, wear: &Wear, behind: Rgb) -> Rgb {
    match ground {
        Ground::Clear | Ground::Backdrop | Ground::Folded => behind,

        Ground::Button => {
            if behind == ground_of_what_is_opened(wear) {
                ground_of_a_button_on_what_is_opened(wear)
            } else {
                wear.lifted
            }
        }

        Ground::Bar | Ground::Stage | Ground::Foot | Ground::Band => wear.bar,
        Ground::WarningBand => mixed(wear.bar, wear.warning, 0.11),
        Ground::Card | Ground::Strip => wear.raised,
        Ground::Opened | Ground::Unfolded => ground_of_what_is_opened(wear),
        Ground::Well => wear.ground,
        Ground::Warning => mixed(wear.ground, wear.warning, 0.13),
        Ground::Ruled(Ruled::Page) => wear.ground,
        Ground::Ruled(Ruled::Rail) => wear.bar,
        Ground::Ruled(Ruled::Written) => wear.raised,

        Ground::Ruled(Ruled::Wrong | Ruled::BesideTheWrong) => {
            mixed(wear.ground, wear.danger, 0.12)
        }
    }
}

impl<M: Clone + 'static> Pen<'_, '_, M> {
    pub(super) fn draw_an_area(&mut self, area: &Area<M>, rect: Rect) {
        const BELOW: f32 = 16.0;

        if matches!(area.ground, Ground::Folded | Ground::Unfolded) {
            self.draw_what_folds(area, rect);
            return;
        }

        if area.ground != Ground::Strip {
            self.draw_an_area_where_it_lies(area, rect);
            return;
        }

        let rises_by = rect.height + self.on.of(BELOW);

        self.on.come(Coming::from(
            Entrance::Of(named(("area", &area.key))),
            (0.0, rises_by),
        ));
        self.draw_an_area_where_it_lies(area, rect);
        self.on.entered();
    }

    fn draw_what_folds(&mut self, area: &Area<M>, rect: Rect) {
        let who = who_of_an_area(&area.key);
        let ground = named((who, "what folds"));
        let shows = if area.ground == Ground::Unfolded {
            1.0
        } else {
            0.0
        };

        self.glides(named((who, "folds")), rect);
        let tint = Tint::solid(ground_of_what_is_opened(self.on.wear)).faded(shows);

        self.on.moving(Moving::Growing {
            who: Glider::Of(ground),
            rect,
            tint,
            line: tint,
            radius: self.on.of(WELL),
            thin: 0.0,
        });
        self.cut_while_it_grows(ground);

        let lies_from = std::mem::replace(&mut self.lies_from, rect.y);

        self.draw_an_area_where_it_lies(area, rect);
        self.lies_from = lies_from;
        self.on.entered();
        self.on.entered();
    }

    fn stands_as_a_side(&self, rect: Rect) -> Option<Stands> {
        const WIDEST_SHARE: f32 = 0.6;
        const LOWEST_SHARE: f32 = 0.5;
        const TALLEST_FOOT: f32 = 96.0;

        let view = self.view;
        let meets = |one: f32, other: f32| (one - other).abs() < 1.0;
        let is_narrow = rect.width < view.width * WIDEST_SHARE;

        let reaches_the_foot = meets(rect.bottom(), view.bottom());
        let ends_above_a_foot = view.bottom() - rect.bottom() <= self.on.of(TALLEST_FOOT);

        if !is_narrow || !ends_above_a_foot {
            None
        } else if reaches_the_foot && meets(rect.x, view.x) && meets(rect.y, view.y) {
            Some(Stands::Left)
        } else if meets(rect.right(), view.right()) && rect.height > view.height * LOWEST_SHARE {
            Some(Stands::Right)
        } else {
            None
        }
    }

    fn draw_an_area_where_it_lies(&mut self, area: &Area<M>, rect: Rect) {
        let wear = *self.on.wear;
        let who = who_of_an_area(&area.key);
        let opens_a_list = self.raises.is_some() && area.ground == Ground::Button;
        let can_be_pressed = (area.means.is_some() || area.menu.is_some() || opens_a_list)
            && area.ground != Ground::Backdrop;
        let radius = self.on.of(match area.ground {
            Ground::Clear | Ground::Backdrop => RADIUS + 1.0,

            Ground::Bar | Ground::Foot | Ground::Band | Ground::WarningBand | Ground::Ruled(_) => {
                0.0
            }

            Ground::Card | Ground::Stage | Ground::Strip => CARD,

            Ground::Opened | Ground::Folded | Ground::Unfolded | Ground::Well | Ground::Warning => {
                WELL
            }

            Ground::Button => BUTTON,
        });

        let rest = if area.is_chosen {
            mixed(wear.ground, wear.accent, 0.2)
        } else {
            ground_of(area.ground, &wear, self.behind)
        };
        let over = mixed(rest, wear.text, 0.07);

        let filled = if matches!(
            area.ground,
            Ground::Ruled(Ruled::Rail | Ruled::BesideTheWrong)
        ) {
            let thin = self.on.thin();

            Rect {
                x: rect.x + thin,
                width: rect.width - thin,
                ..rect
            }
        } else {
            rect
        };

        let marked = mixed(wear.ground, wear.accent, 0.2);

        let behind = if area.is_chosen && self.has_one_mark() {
            self.mark_if_chosen(who, (filled, marked, radius), true);
            self.outline_if_marked(who, filled, radius);
            rest
        } else {
            let is_filled = area.ground != Ground::Unfolded
                && (rest != self.behind || area.ground == Ground::Ruled(Ruled::Page));

            if is_filled {
                self.on.fill(filled, rest, radius);
            }

            let behind = if can_be_pressed {
                self.light(who, filled, (rest, over), radius, true)
            } else {
                rest
            };

            self.mark_if_chosen(who, (filled, marked, radius), area.is_chosen);
            behind
        };

        let edge_of_the_line = match area.ground {
            Ground::Ruled(Ruled::Written) => Some(wear.accent),
            Ground::Ruled(Ruled::Wrong) => Some(wear.danger),
            _ => None,
        };

        if let Some(colour) = edge_of_the_line {
            let wide = self.on.of(EDGE_OF_WHAT_IS_WRITTEN).round();

            self.on.fill(
                Rect {
                    width: wide,
                    ..rect
                },
                colour,
                0.0,
            );
        }

        if area.ground == Ground::Strip {
            self.on.border(rect, wear.line, radius, self.on.thin());
        }

        let stands = self
            .stands_as_a_side(rect)
            .filter(|_| area.ground == Ground::Bar);

        if let Some(stands) = stands {
            self.sides.keeps(SidePane { lies: rect, stands });
        } else if area.ground == Ground::Bar && rect.width < self.view.width {
            let (thin, line) = (self.on.thin(), wear.line);
            let edge = Rect {
                x: rect.right() - thin,
                width: thin,
                ..rect
            };

            self.on.fill(edge, line, 0.0);
        }

        if area.ground == Ground::Foot {
            let edge = Rect {
                height: self.on.thin(),
                ..rect
            };

            self.on.fill(edge, wear.line, 0.0);
        }

        if matches!(area.ground, Ground::Band | Ground::WarningBand) {
            let thin = self.on.thin();
            let edge = Rect {
                y: rect.bottom() - thin,
                height: thin,
                ..rect
            };

            self.on.fill(edge, wear.line, 0.0);
            self.target(named((who, "ground")), rect, Deed::Nothing, None);
        }

        self.note_the_area(who, &area.key, rect);

        if can_be_pressed || area.is_chosen {
            let deed = self.deed_of(area.means.as_ref(), area.menu.as_ref());

            self.target(who, rect, deed, area.menu.clone());

            if let (Some(told), Some(target)) = (&area.told, self.targets.last_mut()) {
                target.told = Some(told.clone());
            }
        } else if let Some(told) = &area.told {
            self.tell_at(who, rect, told.clone());
        }

        let (across, down) = (self.on.of(area.around.0), self.on.of(area.around.1));
        let width = (rect.width - 2.0 * across).max(1.0);
        let height = (rect.height - 2.0 * down).max(0.0);
        let tallest = if area.is_from_the_top {
            height
        } else {
            rect.height
        };

        let inner = if super::stretches(&area.inner) {
            height
        } else {
            tall(&area.inner, width, self.on.measure).min(tallest)
        };
        let above = if area.is_from_the_top {
            down
        } else {
            (rect.height - inner) / 2.0
        };

        let is_on_a_ground = is_a_ground_to_lie_on(area.ground);
        let reaches_the_edge = is_on_a_ground || self.ground_ends_at == Some(rect.right());

        let lies_at_the_edge = (is_on_a_ground && ends_with_a_button(&area.inner))
            || (reaches_the_edge && ends_with_a_named_button(&area.inner));
        let beside = beside_a_last_button(&area.inner, (width, inner), self.on.measure)
            .map(|beside| above + beside)
            .filter(|beside| lies_at_the_edge && *beside <= self.on.of(FARTHEST_FROM_THE_EDGE))
            .filter(|beside| {
                let narrower = width + across - beside;

                *beside <= across || tall(&area.inner, narrower, self.on.measure) <= inner
            });

        let top = rect.y + above;
        let within = Rect::new(
            rect.x + across,
            if rounds_what_it_holds(&area.inner) {
                top
            } else {
                top.round()
            },
            width + beside.map_or(0.0, |beside| across - beside),
            inner,
        );
        let outer = std::mem::replace(&mut self.behind, behind);
        let lay_on = self.lies_on;
        let ground_ends_at = if is_on_a_ground {
            Some(rect.right())
        } else if matches!(area.ground, Ground::Clear | Ground::Backdrop) {
            self.ground_ends_at
        } else {
            None
        };
        let outer_end = std::mem::replace(&mut self.ground_ends_at, ground_ends_at);

        self.lies_on = match area.ground {
            Ground::Clear | Ground::Backdrop | Ground::Folded => lay_on,
            Ground::Card => LiesOn::Card,
            Ground::Opened | Ground::Unfolded => LiesOn::WhatIsOpened,
            Ground::Band => LiesOn::Band,
            Ground::WarningBand => LiesOn::WarningBand,
            _ => LiesOn::Anything,
        };

        if area.ground == Ground::Bar {
            self.free_beside = across;
        }

        self.draw(&area.inner, within, named((who, "within")));

        if area.ground == Ground::Bar {
            self.free_beside = 0.0;
        }

        self.lies_on = lay_on;
        self.ground_ends_at = outer_end;
        self.behind = outer;

        if can_be_pressed {
            let ring = self.on.of(INSIDE_A_ROW);

            self.ring(who, rect.inset(ring));
        }
    }
}

const fn is_a_ground_to_lie_on(ground: Ground) -> bool {
    matches!(
        ground,
        Ground::Card | Ground::Strip | Ground::Well | Ground::Warning
    )
}

fn rounds_what_it_holds<M>(element: &Element<M>) -> bool {
    matches!(
        element.bare(),
        Element::Several(Way::Across | Way::Fitted | Way::Apart(_), _)
    )
}

fn beside_a_last_button<M>(
    element: &Element<M>,
    (width, height): (f32, f32),
    measure: &Measure,
) -> Option<f32> {
    let of_the_last = |all: &[Element<M>], is_in_the_middle: bool| {
        all.last().and_then(|last| {
            let own = tall(last, width, measure);
            let around = if is_in_the_middle {
                ((height - own) / 2.0).max(0.0)
            } else {
                0.0
            };

            beside_a_last_button(last, (width, own), measure).map(|beside| around + beside)
        })
    };

    match element.bare() {
        Element::Button(_) => Some(0.0),
        Element::Area(area) => (area.ground == Ground::Button).then_some(0.0),
        Element::Several(Way::Across | Way::Apart(_), all) => of_the_last(all, true),
        Element::Several(Way::Down | Way::Beside, all) => of_the_last(all, false),

        Element::Around(room, inner) if room.after == 0.0 => {
            let (above, below) = (measure.of(room.above), measure.of(room.below));

            beside_a_last_button(inner, (width, height - above - below), measure)
                .map(|beside| below + beside)
        }

        _ => None,
    }
}

fn ends_with_a_named_button<M>(element: &Element<M>) -> bool {
    match element.bare() {
        Element::Button(button) => !button.text.is_empty(),
        Element::Area(area) => area.ground == Ground::Button,

        Element::Several(Way::Down | Way::Across | Way::Beside, all) => {
            all.last().is_some_and(ends_with_a_named_button)
        }

        _ => false,
    }
}

pub(super) fn ends_with_a_button<M>(element: &Element<M>) -> bool {
    match element {
        Element::Button(_) => true,
        Element::Around(room, inner) => room.after == 0.0 && ends_with_a_button(inner),
        Element::Several(Way::Down, all) => all.last().is_some_and(ends_with_a_button),
        Element::Area(area) => area.ground == Ground::Button,

        Element::Several(Way::Across | Way::Beside, all) => {
            all.last().is_some_and(ends_with_a_button)
        }

        _ => false,
    }
}

pub(super) fn begins_with_a_field_or_button<M>(element: &Element<M>) -> bool {
    match element.bare() {
        Element::Button(button) => !button.text.is_empty(),
        Element::Typing(_) | Element::TypedLine(_) => true,
        Element::Several(Way::Down, all) => all.iter().any(begins_with_a_field_or_button),

        Element::Several(Way::Across | Way::Beside, all) => {
            all.first().is_some_and(begins_with_a_field_or_button)
        }

        _ => false,
    }
}

pub fn who_of_an_area(key: &str) -> u64 {
    named(("area", key))
}

pub fn wide_of_an_area<M>(area: &Area<M>, measure: &Measure) -> f32 {
    match area.wide {
        Wide::Stretched => f32::MAX,
        Wide::Fixed(wide_as) => measure.of(wide_as),

        Wide::Snug => {
            let inner = wide(&area.inner, measure);

            if inner < f32::MAX {
                inner + 2.0 * measure.of(area.around.0)
            } else {
                inner
            }
        }
    }
}

pub fn tall_of_an_area<M>(area: &Area<M>, width: f32, measure: &Measure) -> f32 {
    let within = (width - 2.0 * measure.of(area.around.0)).max(1.0);

    let inner = tall(&area.inner, within, measure);
    let least = measure.of(area.least);

    let fits_a_button = area.ground == Ground::Button && inner <= least;

    if fits_a_button {
        least
    } else {
        (inner + 2.0 * measure.of(area.around.1)).max(least)
    }
}

#[cfg(test)]
mod tests {
    use vde_widgets::Measure;

    use super::{
        begins_with_a_field_or_button, beside_a_last_button, ends_with_a_button, tall_of_an_area,
    };
    use crate::element::{Area, Element, Ground};

    #[test]
    fn a_foot_begins_with_what_can_be_pressed_or_typed_into_but_not_with_words() {
        let answers = || vec![Element::Spread, Element::button("Open", 1)];
        let sorts = || Element::button("All files", 0).raises("sorts");
        let begun = |first| [vec![first], answers()].concat();

        assert!(begins_with_a_field_or_button(&Element::row(begun(sorts()))));
        assert!(begins_with_a_field_or_button(&Element::column(vec![
            Element::text("2 items"),
            Element::row(begun(sorts())),
        ])));
        assert!(!begins_with_a_field_or_button(&Element::row(begun(
            Element::text("2 items")
        ))));
    }

    #[test]
    fn a_foot_ends_with_a_button_when_its_last_row_does_and_leaves_no_room_after_it() {
        let told = || Element::text("130 GB free");
        let button = || Element::button("Empty trash", 0);

        let row = || Element::row(vec![told(), Element::Spread, button()]);

        assert!(ends_with_a_button(&Element::column(vec![told(), row()])));
        assert!(!ends_with_a_button(&Element::column(vec![row(), told()])));
        assert!(!ends_with_a_button(&Element::column(vec![
            Element::around(7.0, 0.0, row(),)
        ])));
    }

    #[test]
    fn a_last_button_is_as_far_from_the_side_as_it_is_from_the_top_of_what_holds_it() {
        let measure = Measure::like(1.0, 8.0, 17.0);
        let told = || Element::text("Window");
        let button = || Element::button("Show", 0);
        let beside = |element| beside_a_last_button(&element, (300.0, 40.0), &measure);

        assert_eq!(beside(button()), Some(0.0));
        assert_eq!(beside(Element::row(vec![told(), button()])), Some(6.0));
        assert_eq!(beside(Element::column(vec![told(), button()])), Some(0.0));
        assert_eq!(beside(Element::row(vec![button(), told()])), None);
    }

    #[test]
    fn a_button_of_an_area_is_as_tall_as_any_other_button_in_every_font() {
        let drawn = Area {
            ground: Ground::Button,
            around: (12.0, 4.0),
            least: 28.0,
            ..Area::of("remove", Element::<u8>::text("Delete"))
        };
        let lines = Area {
            ground: Ground::Button,
            around: (12.0, 4.0),
            least: 28.0,
            ..Area::of(
                "two lines",
                Element::column(vec![Element::<u8>::text("Delete"), Element::text("All")]),
            )
        };

        for height in [17.0, 19.0, 21.0, 22.0] {
            let measure = Measure::like(1.0, 8.0, height);

            assert_eq!(tall_of_an_area(&drawn, 200.0, &measure), 28.0);
            assert!(tall_of_an_area(&lines, 200.0, &measure) >= 2.0 * height + 8.0);
        }
    }
}
