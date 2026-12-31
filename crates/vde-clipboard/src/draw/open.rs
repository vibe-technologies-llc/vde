use std::sync::Arc;

use vde_core::Rgb;
use vde_toolkit::{
    syntax::Language,
    theme::mixed,
    widgets::{
        Along, Coming, Entrance, Glider, Icon, Ink, Moving, Rect, Size, Sketch, Tint, named,
    },
};
use vde_words::common;

use super::{Colours, ONCE_THE_OTHER_IS_FAINT, draw_code, draw_the_found};
use crate::{
    history::{Deed, History, Part},
    kept::Kept,
    layout::{
        NAME, NAME_AFTER_ITS_ICON, Open, Row, SWATCH, Shows, WELL, WELL_BESIDE, line_tall,
        tall_of_a_name,
    },
    words,
};

const ROUND: f32 = 6.0;

impl History {
    pub(super) fn draw_the_ground(
        &self,
        list: &str,
        chosen: &Row,
        colours: Colours,
        on: &mut Sketch<'_>,
    ) {
        let ground = ground_of_the_chosen(self.is_open(chosen.row), colours, on);
        let radius = on.of(ROUND);

        on.moving(Moving::Gliding {
            who: ground_in(list),
            along: Along::Both,
            rect: chosen.rect,
            tint: Tint::solid(ground),
            radius,
            is_held: false,
        });
    }

    pub(super) fn draw_the_edge(
        &self,
        list: &str,
        chosen: &Row,
        colours: Colours,
        on: &mut Sketch<'_>,
    ) {
        let is_open = self.is_open(chosen.row);
        let is_ringed = self.is_ringed && self.ringed.is_none() && self.edit.is_none();

        let line = match (is_ringed, is_open) {
            (true, _) => on.wear.accent_ink,
            (false, true) => mixed(colours.block, on.wear.accent, 0.42),
            (false, false) => ground_of_the_chosen(is_open, colours, on),
        };
        let radius = on.of(ROUND);
        let width = if is_ringed { on.of(2.0) } else { on.thin() };

        on.moving(Moving::Ring {
            who: Glider::Of(named((list, "the edge"))),
            rect: chosen.rect,
            tint: Tint::solid(line),
            radius,
            width,
        });
    }

    pub(super) fn draw_what_is_open(
        &self,
        (open, list): (&Open, &str),
        kept: &Kept,
        colours: Colours,
        on: &mut Sketch<'_>,
    ) {
        let behind = ground_of_the_chosen(true, colours, on);

        on.come(
            Coming {
                is_there_with_what_holds_it: true,
                ..Coming::from(
                    Entrance::Of(named(("open", Arc::as_ptr(&kept.copied).addr()))),
                    (0.0, 0.0),
                )
            }
            .after(ONCE_THE_OTHER_IS_FAINT),
        );
        on.moving(Moving::ClipTo(ground_in(list)));
        self.draw_the_top(open, kept, behind, colours, on);
        self.draw_the_contents(open, kept, behind, colours, on);
        self.draw_the_buttons(open, kept, behind, colours, on);
        on.entered();
    }

    fn draw_the_top(
        &self,
        open: &Open,
        kept: &Kept,
        behind: Rgb,
        colours: Colours,
        on: &mut Sketch<'_>,
    ) {
        const BETWEEN_WORDS: f32 = 4.0;

        let ink = on.wear.accent_ink;
        let left = self.draw_the_start((open.row, open.top), kept, (ink, behind), on);
        let end = open.top.right() - on.of(8.0);
        let right = self.draw_whose_it_is(kept, end, open.top, behind, on);

        let line = Rect {
            x: left,
            width: (right - left).max(0.0),
            ..open.top
        };
        let kind = if self.edit.is_some() {
            words::edit()
        } else {
            kept.what.kind_in_words()
        };

        let mut left = on.left(line, kind, Ink::of(colours.ink, behind).bold());

        let mut about = self.about(kept);

        if matches!(open.contents.shows, Shows::Picture(..)) {
            about.remove(0);
        }

        for said in about.iter().flat_map(|said| ["·", said]) {
            left += on.of(BETWEEN_WORDS);
            left += on.left(
                Rect {
                    x: line.x + left,
                    width: (line.width - left).max(0.0),
                    ..line
                },
                said,
                Ink::of(colours.mute, behind).small(),
            );
        }
    }

    fn draw_the_contents(
        &self,
        open: &Open,
        kept: &Kept,
        behind: Rgb,
        colours: Colours,
        on: &mut Sketch<'_>,
    ) {
        let body = open.body;
        let tall = on.of(line_tall(on.measure)).round();
        let lines_from = |top: f32, x: f32, width: f32| {
            move |place: usize| Rect::new(x, top + tall * place as f32, width, tall)
        };

        let line_at = lines_from(body.y, body.x, body.width);

        match &open.contents.shows {
            Shows::Words(lines) => {
                for (place, line) in lines.iter().enumerate() {
                    self.draw_a_line(line, line_at(place), (colours.ink, behind), colours, on);
                }
            }

            Shows::Link(lines) => {
                let ink = on.wear.accent_ink;

                for (place, line) in lines.iter().enumerate() {
                    self.draw_a_line(line, line_at(place), (ink, behind), colours, on);
                }
            }

            Shows::Code(language, lines) => self.draw_the_code(*language, lines, body, colours, on),

            Shows::Files { names, more } => {
                self.draw_the_names((names, *more), body, kept, (behind, colours), on);
            }

            Shows::Picture(picture, size) => {
                let radius = on.of(7.0);

                on.fill(body, colours.well, radius);
                on.picture(body, picture);

                let told = format!("{} × {}", size.width, size.height);
                let wide = on.measure.width_in(Size::Small, &told).ceil() + on.of(10.0);
                let chip = Rect::new(
                    body.right() - on.of(5.0) - wide,
                    body.bottom() - on.of(5.0 + 17.0),
                    wide,
                    on.of(17.0),
                );
                let rounding = on.of(5.0);

                on.faded(chip, colours.card, 0.84, rounding);
                on.middle(chip, &told, Ink::of(colours.ink, colours.card).small());
            }

            Shows::Colour(colour) => {
                let swatch = Rect {
                    height: on.of(SWATCH).round(),
                    ..body
                };
                let name = Rect {
                    y: swatch.bottom() + on.of(4.0),
                    height: tall,
                    ..body
                };
                let (radius, thin) = (on.of(7.0), on.thin());
                let edge = mixed(*colour, on.wear.faint, 0.35);

                on.fill(swatch, *colour, radius);
                on.border(swatch, edge, radius, thin);
                on.left(
                    name,
                    &format!(
                        "{} · rgb({}, {}, {})",
                        kept.what.name(),
                        colour.red,
                        colour.green,
                        colour.blue
                    ),
                    Ink::of(colours.soft, behind).sized(Size::Code),
                );
            }

            Shows::Editor => {}
        }
    }

    fn draw_a_line(
        &self,
        line: &str,
        place: Rect,
        (ink, behind): (Rgb, Rgb),
        colours: Colours,
        on: &mut Sketch<'_>,
    ) {
        draw_the_found(line, &self.words(), place, Size::Plain, colours, on);
        on.left(place, line, Ink::of(ink, behind));
    }

    fn draw_the_code(
        &self,
        language: Language,
        lines: &[String],
        body: Rect,
        colours: Colours,
        on: &mut Sketch<'_>,
    ) {
        let radius = on.of(7.0);
        let tall = on.of(line_tall(on.measure)).round();
        let ink = Ink::of(colours.ink, colours.well).sized(Size::Code);

        on.fill(body, colours.well, radius);

        let island = on.island_within(body);

        for (place, line) in lines.iter().enumerate() {
            let row = Rect::new(
                body.x + on.of(WELL_BESIDE).round(),
                body.y + on.of(WELL).round() + tall * place as f32,
                body.width - 2.0 * on.of(WELL_BESIDE).round(),
                tall,
            );
            let top = on.measure.letters(Size::Code).top_within(row.y, row.height);

            draw_the_found(line, &self.words(), row, Size::Code, colours, on);
            draw_code(language, line, (row.x, top), ink, on);
        }

        on.island_to(island);
    }

    fn draw_the_names(
        &self,
        (names, more): (&[Vec<String>], usize),
        body: Rect,
        kept: &Kept,
        (behind, colours): (Rgb, Colours),
        on: &mut Sketch<'_>,
    ) {
        let tall = on.of(line_tall(on.measure)).round();
        let first = on.of(NAME).round();
        let beside = on.of(NAME_AFTER_ITS_ICON).round();
        let mut top = body.y;

        for (place, lines) in names.iter().enumerate() {
            let sign = Rect::new(body.x, top, on.of(16.0).round(), first);

            match self.signs.file(&kept.what).filter(|_| place == 0) {
                Some(icon) => on.picture_amid(sign, sign.width, icon),
                None => on.icon_within(sign, 15.0, Icon::File, colours.mute, behind),
            }

            for (number, line) in lines.iter().enumerate() {
                let row = Rect::new(
                    body.x + beside,
                    top + ((first - tall) / 2.0).round() + tall * number as f32,
                    body.width - beside,
                    tall,
                );

                self.draw_a_line(line, row, (colours.ink, behind), colours, on);
            }

            top += on.of(tall_of_a_name(lines, on.measure)).round();
        }

        if more > 0 {
            let row = Rect::new(body.x + beside, top, body.width - beside, tall);

            on.left(
                row,
                &words::more_files(more),
                Ink::of(colours.mute, behind).small(),
            );
        }
    }

    fn draw_the_buttons(
        &self,
        open: &Open,
        kept: &Kept,
        behind: Rgb,
        colours: Colours,
        on: &mut Sketch<'_>,
    ) {
        if let Some((cancel, save)) = open.answers {
            let hint = Rect {
                x: open.rect.x + on.of(12.0),
                width: cancel.x - open.rect.x - on.of(12.0),
                ..cancel
            };

            if on.measure.width_in(Size::Small, words::enter_saves()) <= hint.width {
                on.left(
                    hint,
                    words::enter_saves(),
                    Ink::of(colours.mute, behind).small(),
                );
            }

            self.draw_a_quiet_button(cancel, common::cancel(), colours, on);
            self.draw_the_main_button(save, common::save(), Part::Save, on);
            return;
        }

        let radius = on.of(7.0);

        for (place, (deed, button)) in open.buttons.iter().enumerate() {
            let is_ringed = self.ringed == Some(place);

            if *deed == Deed::Paste {
                self.draw_the_main_button(*button, common::paste(), Part::Button(place), on);
            } else {
                let is_pointed = self.pointed == Some(Part::Button(place));
                let is_held = self.pressed == Some(Part::Button(place));

                let share = if is_held {
                    0.16
                } else if is_pointed || is_ringed {
                    0.09
                } else {
                    0.0
                };
                let ground = mixed(behind, colours.ink, share);
                let ink = match deed {
                    Deed::Pin if kept.is_pinned() => on.wear.accent_ink,
                    _ => colours.soft,
                };

                if share > 0.0 {
                    on.fill(*button, ground, radius);
                }

                on.icon_within(*button, 15.0, deed.icon(), ink, ground);
            }

            if is_ringed {
                let (ink, wide) = (on.wear.accent_ink, on.of(2.0));

                on.border(*button, ink, radius, wide);
            }
        }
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

fn ground_in(list: &str) -> Glider {
    Glider::Of(named((list, "the chosen")))
}

fn ground_of_the_chosen(is_open: bool, colours: Colours, on: &Sketch<'_>) -> Rgb {
    mixed(
        colours.block,
        on.wear.accent,
        if is_open { 0.09 } else { 0.18 },
    )
}
