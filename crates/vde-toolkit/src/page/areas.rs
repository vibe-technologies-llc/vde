use vde_core::Rgb;
use vde_widgets::{Coming, Entrance, Measure, Rect, Wear, mixed};

use super::{LiesOn, Pen, RADIUS, named, tall, wide};
use crate::element::{Area, Element, Ground, Ruled, Way, Wide};

const CARD: f32 = 10.0;
const BUTTON: f32 = 7.0;
const WELL: f32 = 8.0;
const INSIDE_A_ROW: f32 = 3.0;
const TOWARDS_THE_TEXT: f32 = 0.06;
const EDGE_OF_WHAT_IS_WRITTEN: f32 = 3.0;

pub fn ground_of_what_is_opened(wear: &Wear) -> Rgb {
    mixed(wear.raised, wear.text, TOWARDS_THE_TEXT)
}

pub fn ground_of_a_button_on_what_is_opened(wear: &Wear) -> Rgb {
    mixed(wear.ground, wear.text, 0.24)
}

fn ground_of(ground: Ground, wear: &Wear, behind: Rgb) -> Rgb {
    match ground {
        Ground::Clear => behind,

        Ground::Button => {
            if behind == wear.raised {
                wear.lifted
            } else if behind == ground_of_what_is_opened(wear) {
                ground_of_a_button_on_what_is_opened(wear)
            } else {
                wear.raised
            }
        }

        Ground::Bar | Ground::Foot => wear.bar,
        Ground::Card | Ground::Strip => wear.raised,
        Ground::Opened => ground_of_what_is_opened(wear),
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

impl<M: Clone> Pen<'_, '_, M> {
    pub(super) fn draw_an_area(&mut self, area: &Area<M>, rect: Rect) {
        const BELOW: f32 = 16.0;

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

    fn draw_an_area_where_it_lies(&mut self, area: &Area<M>, rect: Rect) {
        let wear = *self.on.wear;
        let who = who_of_an_area(&area.key);
        let can_be_pressed = area.means.is_some() || area.menu.is_some();
        let radius = self.on.of(match area.ground {
            Ground::Clear => RADIUS + 1.0,
            Ground::Bar | Ground::Foot | Ground::Ruled(_) => 0.0,
            Ground::Card | Ground::Strip => CARD,
            Ground::Opened | Ground::Well | Ground::Warning => WELL,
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

        if rest != self.behind || area.ground == Ground::Ruled(Ruled::Page) {
            self.on.fill(filled, rest, radius);
        }

        let behind = if can_be_pressed {
            self.light(who, filled, (rest, over), radius, true)
        } else {
            rest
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

        if area.ground == Ground::Bar {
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

        self.note_the_area(who, &area.key, rect);

        if can_be_pressed || area.is_chosen {
            let deed = self.deed_of(area.means.as_ref(), area.menu.as_ref());

            self.target(who, rect, deed, area.menu.clone());

            if let (Some(told), Some(target)) = (&area.told, self.targets.last_mut()) {
                target.told = Some(told.clone());
            }
        }

        let (across, down) = (self.on.of(area.around.0), self.on.of(area.around.1));
        let width = (rect.width - 2.0 * across).max(1.0);
        let height = (rect.height - 2.0 * down).max(0.0);

        let inner = if super::stretches(&area.inner) {
            height
        } else {
            tall(&area.inner, width, self.on.measure).min(height)
        };
        let above = if area.is_from_the_top {
            down
        } else {
            (rect.height - inner) / 2.0
        };

        let closer_to_the_edge = if ends_with_a_button_on_a_ground(area) {
            (across - above).max(0.0)
        } else {
            0.0
        };

        let within = Rect::new(
            rect.x + across,
            (rect.y + above).round(),
            width + closer_to_the_edge,
            inner,
        );
        let outer = std::mem::replace(&mut self.behind, behind);
        let lay_on = self.lies_on;

        self.lies_on = match area.ground {
            Ground::Clear => lay_on,
            Ground::Card => LiesOn::Card,
            Ground::Opened => LiesOn::WhatIsOpened,
            _ => LiesOn::Anything,
        };
        self.draw(&area.inner, within, named((who, "within")));
        self.lies_on = lay_on;
        self.behind = outer;

        if can_be_pressed {
            let ring = self.on.of(INSIDE_A_ROW);

            self.ring(who, rect.inset(ring));
        }
    }
}

fn ends_with_a_button_on_a_ground<M>(area: &Area<M>) -> bool {
    let is_on_a_ground = matches!(
        area.ground,
        Ground::Card | Ground::Strip | Ground::Well | Ground::Warning
    );

    is_on_a_ground && ends_with_a_button(&area.inner)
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

    (tall(&area.inner, within, measure) + 2.0 * measure.of(area.around.1))
        .max(measure.of(area.least))
}

#[cfg(test)]
mod tests {
    use super::{ends_with_a_button, ends_with_a_button_on_a_ground};
    use crate::element::{Area, Element, Ground};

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
    fn a_button_at_the_end_of_a_card_lies_as_far_from_its_side_as_from_its_top() {
        let button = || Element::button("Show", 0);
        let card = |inner| Area {
            ground: Ground::Card,
            ..Area::of("card", inner)
        };

        assert!(ends_with_a_button_on_a_ground(&card(Element::row(vec![
            Element::text("Window"),
            button(),
        ]))));
        assert!(!ends_with_a_button_on_a_ground(&card(Element::row(vec![
            button(),
            Element::text("Window"),
        ]))));
        assert!(!ends_with_a_button_on_a_ground(&Area {
            ground: Ground::Clear,
            ..card(button())
        }));
    }
}
