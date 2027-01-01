use vde_core::Rgb;
use vde_toolkit::{
    theme::mixed,
    widgets::{Along, Glider, Ink, Moving, Rect, Size, Sketch, Tint, named},
};
use vde_words::common;

use super::Colours;
use crate::{
    history::{History, Part},
    kept::Kept,
    layout::{BESIDE_THE_TEXT, Open, Row},
    words,
};

const ROUND: f32 = 7.0;

impl History {
    pub(super) fn draw_the_ground(&self, chosen: &Row, colours: Colours, on: &mut Sketch<'_>) {
        let ground = self.ground_of_the_chosen(chosen.row, colours, on);
        let radius = on.of(ROUND);

        on.moving(Moving::Gliding {
            who: Glider::Of(named("the chosen")),
            along: Along::Both,
            rect: chosen.rect,
            tint: Tint::solid(ground),
            radius,
            is_held: false,
        });
    }

    pub(super) fn draw_the_edge(&self, chosen: &Row, colours: Colours, on: &mut Sketch<'_>) {
        let is_open = self.is_open(chosen.row);

        let line = if self.is_ringed && !is_open {
            on.wear.accent_ink
        } else if is_open {
            mixed(colours.card, on.wear.accent, 0.42)
        } else {
            self.ground_of_the_chosen(chosen.row, colours, on)
        };
        let (radius, width) = (on.of(ROUND), on.thin());

        on.moving(Moving::Ring {
            who: Glider::Of(named("the edge of the chosen")),
            rect: chosen.rect,
            tint: Tint::solid(line),
            radius,
            width,
        });
    }

    fn ground_of_the_chosen(&self, row: usize, colours: Colours, on: &Sketch<'_>) -> Rgb {
        let share = if self.is_open(row) { 0.06 } else { 0.18 };

        mixed(colours.card, on.wear.accent, share)
    }

    pub(super) fn draw_what_is_edited(
        &self,
        open: &Open,
        kept: &Kept,
        colours: Colours,
        on: &mut Sketch<'_>,
    ) {
        let behind = self.ground_of_the_chosen(open.row, colours, on);
        let ink = on.wear.accent_ink;
        let name = Rect {
            x: open.top.x + on.of(BESIDE_THE_TEXT),
            ..open.top
        };
        let hint = Rect {
            x: open.rect.x + on.of(12.0),
            width: open.cancel.x - open.rect.x - on.of(12.0),
            ..open.cancel
        };

        self.draw_the_start(open.top, kept, (ink, behind), on);
        on.left(name, words::edit(), Ink::of(colours.ink, behind).bold());

        if on.measure.width_in(Size::Small, words::enter_saves()) <= hint.width {
            on.left(
                hint,
                words::enter_saves(),
                Ink::of(colours.mute, behind).small(),
            );
        }

        self.draw_a_quiet_button(open.cancel, common::cancel(), colours, on);
        self.draw_the_main_button(open.save, common::save(), Part::Save, on);
    }

    fn draw_a_quiet_button(&self, rect: Rect, name: &str, colours: Colours, on: &mut Sketch<'_>) {
        let ground = if self.pointed == Some(Part::Cancel) {
            mixed(colours.lifted, colours.ink, 0.08)
        } else {
            colours.lifted
        };
        let radius = on.of(7.0);

        on.fill(rect, ground, radius);
        on.middle(rect, name, Ink::of(colours.ink, ground));
    }

    fn draw_the_main_button(&self, rect: Rect, name: &str, part: Part, on: &mut Sketch<'_>) {
        let (accent, ink) = (on.wear.accent, on.wear.on_accent);
        let share = if self.pressed == Some(part) {
            0.2
        } else if self.pointed == Some(part) {
            0.1
        } else {
            0.0
        };

        let ground = mixed(accent, ink, share);
        let radius = on.of(7.0);

        on.fill(rect, ground, radius);
        on.middle(rect, name, Ink::of(ink, ground).bold());
    }
}
