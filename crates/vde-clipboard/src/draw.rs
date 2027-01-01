mod look;
mod open;

use std::{ops::Range, sync::Arc, time::SystemTime};

use vde_core::Rgb;
use vde_toolkit::{
    syntax::{Kind, Language, State, scan},
    theme::{CodeColours, Wear, contrast, mixed},
    widgets::{
        Along, Coming, Entrance, Glider, Icon, Ink, Moving, Rect, Size, Sketch, Tint, draw_field,
        named,
    },
};
use vde_words::{common, spoken};

use crate::{
    history::{Answer, History, Part, Quick},
    kept::Kept,
    kind::{Sort, What, Written},
    layout::{AROUND_THE_ROWS, Asked, BESIDE_THE_TEXT, HEAD, Layout, List, Row},
    words,
};

const COMES_FROM: f32 = 8.0;
const ONCE_THE_LISTS_MADE_ROOM: f32 = 0.08;

#[derive(Clone, Copy, Debug)]
pub struct Colours {
    pub card: Rgb,
    pub raised: Rgb,
    pub field: Rgb,
    pub press: Rgb,
    pub chosen: Rgb,
    pub lifted: Rgb,
    pub block: Rgb,
    pub edge: Rgb,
    pub ink: Rgb,
    pub soft: Rgb,
    pub mute: Rgb,
    pub mark: Rgb,
}

impl Colours {
    pub fn of(wear: &Wear) -> Self {
        const WHITE: Rgb = Rgb::new(255, 255, 255);

        let is_dark = contrast(WHITE, wear.ground) > contrast(Rgb::new(0, 0, 0), wear.ground);
        let card = if is_dark { wear.bar } else { wear.ground };

        Self {
            card,
            raised: if is_dark { wear.raised } else { WHITE },
            field: if is_dark { wear.ground } else { WHITE },
            press: mixed(card, wear.text, 0.12),
            chosen: mixed(card, wear.accent, if is_dark { 0.18 } else { 0.14 }),
            lifted: wear.lifted,
            block: wear.raised,
            edge: wear.line,
            ink: wear.text,
            soft: mixed(wear.faint, wear.text, 0.6),
            mute: wear.faint,
            mark: mixed(card, wear.accent, if is_dark { 0.4 } else { 0.28 }),
        }
    }
}

impl History {
    pub fn draw(&self, whole: Rect, on: &mut Sketch<'_>) {
        let laid = self.laid(whole, on.measure);
        let colours = Colours {
            card: on.wear.ground,
            ..Colours::of(on.wear)
        };
        let radius = on.of(12.0);
        let thin = on.thin();
        let reach = on.of(30.0);

        on.come(Coming {
            is_there: true,
            ..Coming::from(Entrance::Palette, (0.0, 0.0))
        });
        on.moving(Moving::Card {
            who: Glider::Palette,
            along: Along::Down,
            rect: laid.card,
            tint: Tint::solid(colours.card),
            edge: colours.edge,
            radius,
            width: thin,
            reach,
        });
        on.moving(Moving::ClipTo(Glider::Palette));

        if self.is_empty_handed() {
            draw_nothing_copied(laid.card, colours, on);
        } else {
            self.draw_the_head(&laid, colours, on);

            if let Some(question) = laid.question {
                self.draw_the_question(question, &laid, colours, on);
            }

            self.draw_the_lists(&laid, colours, on);

            if let Some((strip, button)) = laid.undo {
                on.come(
                    Coming::from(Entrance::Of(named("the undo")), (0.0, on.of(COMES_FROM)))
                        .at((strip.x, strip.y))
                        .after(ONCE_THE_LISTS_MADE_ROOM),
                );
                self.draw_the_undo(strip, button, colours, on);
                on.entered();
            }

            if let Some((note, place)) = self.note.zip(laid.note) {
                on.middle(place, note, Ink::of(colours.soft, colours.card).small());
            }
        }

        on.entered();

        if let Some(preview) = &laid.preview {
            self.draw_what_lies_beside(preview, colours, on);
        }
    }

    fn draw_the_head(&self, laid: &Layout, colours: Colours, on: &mut Sketch<'_>) {
        const SIGN: f32 = 15.0;

        if let Some(field) = laid.field {
            let sign = Rect {
                width: on.of(SIGN),
                ..field
            };
            let typed = Rect {
                x: sign.right() + on.of(9.0),
                width: field.width - sign.width - on.of(9.0),
                ..field
            };
            let below = Rect {
                y: field.bottom() - on.thin(),
                height: on.thin(),
                ..laid.card
            };

            on.icon_within(sign, SIGN, Icon::Search, colours.mute, colours.card);
            draw_field(
                &self.field,
                typed,
                words::type_to_search(),
                true,
                colours.card,
                on,
            );
            on.fill(below, colours.edge, 0.0);
        }

        if let Some(sweep) = laid.sweep {
            let is_pointed = self.pointed == Some(Part::Sweep) || self.asking.is_some();
            let ground = if is_pointed {
                mixed(colours.card, colours.ink, 0.09)
            } else {
                colours.card
            };
            let radius = on.of(6.0);

            on.glow("the sweep", sweep, ground, radius, is_pointed);
            on.icon_within(sweep, SIGN, Icon::Broom, colours.soft, ground);
        }
    }

    fn draw_the_question(
        &self,
        asked: Asked,
        laid: &Layout,
        colours: Colours,
        on: &mut Sketch<'_>,
    ) {
        let ground = colours.block;
        let (radius, thin) = (on.of(10.0), on.thin());
        let edge = mixed(ground, on.wear.warning, 0.4);

        let head = on.of(HEAD).round();

        on.clip_to(Some(Rect {
            y: laid.card.y + head,
            height: laid.card.height - head,
            ..laid.card
        }));
        on.come(Coming {
            is_there: true,
            fades: false,
            ..Coming::from(Entrance::Of(named("the question")), (0.0, 0.0))
                .at((asked.rect.x, asked.rect.y))
        });
        on.fill(asked.rect, ground, radius);
        on.border(asked.rect, edge, radius, thin);

        let line = on.of(17.0).round();
        let words = Rect::new(
            asked.rect.x + on.of(12.0),
            (asked.rect.y + asked.rect.height / 2.0 - line).round(),
            asked.keep.x - asked.rect.x - on.of(20.0),
            line,
        );
        let below = Rect {
            y: words.bottom(),
            ..words
        };

        on.left(
            words,
            &words::clear_count(self.asked_about),
            Ink::of(colours.ink, ground).bold(),
        );
        on.left(
            below,
            words::pinned_stay(),
            Ink::of(colours.mute, ground).small(),
        );

        for (rect, part, answer) in [
            (asked.keep, Part::Keep, Answer::Keep),
            (asked.clear, Part::ClearNow, Answer::Clear),
        ] {
            let is_pointed = self.pointed == Some(part);
            let behind = if is_pointed {
                mixed(colours.lifted, colours.ink, 0.08)
            } else {
                colours.lifted
            };
            let rounding = on.of(7.0);

            on.fill(rect, behind, rounding);

            if answer == Answer::Keep {
                on.middle(
                    rect,
                    words::keep_them(),
                    Ink::of(colours.ink, behind).small(),
                );
            } else {
                let danger = on.wear.danger;
                let sign = Rect {
                    x: rect.x + on.of(10.0),
                    width: on.of(13.0),
                    ..rect
                };
                let name = Rect {
                    x: sign.right() + on.of(6.0),
                    width: rect.right() - sign.right() - on.of(6.0),
                    ..rect
                };

                on.icon_within(sign, 13.0, Icon::Broom, danger, behind);
                on.left(name, words::clear_all(), Ink::of(danger, behind).small());
            }

            if self.asking == Some(answer) {
                let (ink, wide) = (on.wear.accent_ink, on.of(2.0));

                on.border(rect, ink, rounding, wide);
            }
        }

        on.entered();
        on.clip_to(None);
    }

    fn draw_the_lists(&self, laid: &Layout, colours: Colours, on: &mut Sketch<'_>) {
        if let Some(nothing) = laid.nothing {
            self.draw_nothing_found(nothing, colours, on);
        }

        if let Some(list) = laid.list {
            self.draw_the_list(&list, laid, colours, on);
        }
    }

    fn draw_the_list(&self, list: &List, laid: &Layout, colours: Colours, on: &mut Sketch<'_>) {
        let scrolled = on.of(list.scrolled).round();
        let view = Glider::Of(named("the view"));
        let above_the_round_corners = on.of(2.0).round();
        let seen = Rect {
            x: list.view.x + on.of(AROUND_THE_ROWS).round(),
            width: list.view.width - 2.0 * on.of(AROUND_THE_ROWS).round(),
            height: list.view.height - above_the_round_corners,
            ..list.view
        };

        on.moving(Moving::Gliding {
            who: view,
            along: Along::Down,
            rect: seen,
            tint: Tint::solid(colours.card).faded(0.0),
            radius: 0.0,
            is_held: false,
        });
        on.come(Coming {
            is_there: self.is_searching(),
            is_there_with_what_holds_it: true,
            is_held: self.is_scrolled_by_hand,
            ..Coming::from(Entrance::Of(named("the rows")), (0.0, -on.of(COMES_FROM)))
                .at((0.0, list.view.y - scrolled))
        });
        on.moving(Moving::ClipTo(view));

        let chosen = laid.rows.iter().find(|row| row.row == self.chosen);

        if let Some(chosen) = chosen {
            self.draw_the_ground(chosen, colours, on);
        }

        for row in &laid.rows {
            let at = row.rect.y - list.view.y + scrolled;

            self.draw_a_row(row, at, laid, colours, on);
        }

        if let Some(chosen) = chosen {
            self.draw_the_edge(chosen, colours, on);
        }

        on.entered();

        if list.scrolled < list.most {
            fade_the_end_of(seen, colours.card, on);
        }

        self.draw_the_bar(list, colours, on);
    }

    fn draw_the_bar(&self, list: &List, colours: Colours, on: &mut Sketch<'_>) {
        const FROM_THE_EDGE: f32 = 1.0;

        let Some(bar) = list.bar(on.measure) else {
            return;
        };

        let is_held = self.bar_held_at.is_some();
        let is_used = is_held || self.pointed == Some(Part::Bar);
        let (wide, share) = if is_used { (4.0, 0.5) } else { (3.0, 0.3) };
        let wide = on.of(wide).round();

        on.moving(Moving::Gliding {
            who: Glider::Of(named("the bar")),
            along: Along::Both,
            rect: Rect::new(
                bar.right() - on.of(FROM_THE_EDGE).round() - wide,
                bar.y.round(),
                wide,
                bar.height.round(),
            ),
            tint: Tint::solid(mixed(colours.card, colours.ink, share)),
            radius: wide / 2.0,
            is_held: self.is_scrolled_by_hand,
        });
    }

    fn draw_nothing_found(&self, place: Rect, colours: Colours, on: &mut Sketch<'_>) {
        let (sign, line) = (on.of(22.0).round(), on.of(20.0).round());
        let (icon, words) = if self.is_searching() {
            (Icon::Search, words::nothing_found())
        } else {
            (Icon::Paste, words::nothing_copied())
        };

        let sign = Rect {
            y: place.y + ((place.height - sign - on.of(8.0) - line) / 2.0).round(),
            height: sign,
            ..place
        };
        let name = Rect {
            y: sign.bottom() + on.of(8.0),
            height: line,
            ..place
        };

        on.come(
            Coming {
                is_there_with_what_holds_it: true,
                ..Coming::from(Entrance::Of(named("nothing")), (0.0, 0.0))
            }
            .after(ONCE_THE_LISTS_MADE_ROOM),
        );
        on.icon_within(sign, 22.0, icon, colours.mute, colours.card);
        on.middle(name, words, Ink::of(colours.mute, colours.card));
        on.entered();
    }

    fn draw_a_row(&self, row: &Row, at: f32, laid: &Layout, colours: Colours, on: &mut Sketch<'_>) {
        let Some(kept) = self.at(row.row) else {
            return;
        };
        let which = Arc::as_ptr(&kept.copied).addr();

        on.come(Coming {
            is_there_with_what_holds_it: true,
            is_there: self.is_scrolled_by_hand,
            ..Coming::from(Entrance::Of(named(("a row", which))), (0.0, 0.0)).at((0.0, at))
        });

        if let Some(open) = laid.open.as_ref().filter(|open| open.row == row.row) {
            self.draw_what_is_edited(open, kept, colours, on);
        } else {
            self.draw_what_is_shut(row, kept, colours, on);
        }

        on.entered();
    }

    fn draw_what_is_shut(
        &self,
        Row { row, rect, quick }: &Row,
        kept: &Kept,
        colours: Colours,
        on: &mut Sketch<'_>,
    ) {
        let (row, rect) = (*row, *rect);
        let which = Arc::as_ptr(&kept.copied).addr();
        let is_chosen = row == self.chosen;
        let is_pointed =
            self.edit.is_none() && self.pointed.and_then(|part| self.row_under(part)) == Some(row);
        let is_pressed = self.pressed == Some(Part::Row(row));
        let radius = on.of(7.0);

        let chosen = mixed(colours.card, on.wear.accent, 0.18);
        let pointed = mixed(colours.card, colours.ink, 0.065);
        let pressed = mixed(colours.card, colours.ink, 0.13);

        let behind = if is_pressed {
            pressed
        } else if is_pointed {
            pointed
        } else if is_chosen {
            chosen
        } else {
            colours.card
        };

        on.glow(("pointed", which), rect, pointed, radius, is_pointed);
        on.glow(("pressed", which), rect, pressed, radius, is_pressed);
        self.draw_the_start(rect, kept, (colours.mute, behind), on);

        let end = if is_pointed {
            self.draw_what_is_quick((row, quick), kept, (colours, behind), on);
            quick[0].1.x
        } else {
            self.draw_its_age(kept, rect, (colours.mute, behind), on)
        };
        let left = rect.x + on.of(BESIDE_THE_TEXT);

        let text = Rect::new(
            left,
            rect.y,
            (end - on.of(8.0) - left).max(0.0),
            rect.height,
        );

        self.draw_the_line(kept, text, behind, colours, on);
    }

    fn draw_the_start(
        &self,
        rect: Rect,
        kept: &Kept,
        (ink, behind): (Rgb, Rgb),
        on: &mut Sketch<'_>,
    ) {
        let sign = Rect {
            x: rect.x + on.of(6.0),
            width: on.of(32.0),
            ..rect
        };

        let Some(seen) = kept.what.seen() else {
            self.draw_the_sign(kept, sign, ink, behind, on);
            return;
        };

        let small = &seen.small;
        let (width, height) = (
            small.size.width.max(1) as f32,
            small.size.height.max(1) as f32,
        );

        let fits = (sign.width / width).min(on.of(24.0) / height);

        on.picture(
            sign.centered((width * fits).round(), (height * fits).round()),
            small,
        );
    }

    fn draw_its_age(
        &self,
        kept: &Kept,
        rect: Rect,
        (ink, behind): (Rgb, Rgb),
        on: &mut Sketch<'_>,
    ) -> f32 {
        let mut end = rect.right() - on.of(8.0);

        if let Some(age) = kept.copied_at.map(age_of) {
            let wide = on.measure.width_in(Size::Small, &age).ceil();
            let place = Rect {
                x: end - wide,
                width: wide,
                ..rect
            };

            on.left(place, &age, Ink::of(ink, behind).small());
            end = place.x;
        }

        if kept.is_pinned() {
            let side = on.of(12.0).round();
            let pin = Rect {
                x: end - on.of(5.0) - side,
                width: side,
                ..rect
            };

            on.icon_within(pin, 12.0, Icon::Pin, on.wear.accent_ink, behind);
            end = pin.x;
        }

        end
    }

    fn draw_what_is_quick(
        &self,
        (row, quick): (usize, &[(Quick, Rect); 2]),
        kept: &Kept,
        (colours, ground): (Colours, Rgb),
        on: &mut Sketch<'_>,
    ) {
        let radius = on.of(6.0);

        for (which, rect) in quick {
            let is_pointed = self.pointed == Some(Part::Quick(row, *which));
            let behind = if is_pointed {
                mixed(ground, colours.ink, 0.09)
            } else {
                ground
            };
            let (icon, ink) = match which {
                Quick::Pin if kept.is_pinned() => (Icon::Pin, on.wear.accent_ink),
                Quick::Pin => (Icon::Pin, colours.soft),
                Quick::Remove => (Icon::Trash, colours.soft),
            };

            if is_pointed {
                on.fill(*rect, behind, radius);
            }

            on.icon_within(*rect, 14.0, icon, ink, behind);
        }
    }

    fn about(&self, kept: &Kept) -> Vec<String> {
        let amount = match &*kept.what {
            What::Text(written) if written.lines > 1 => Some(words::lines(written.lines)),
            What::Files { count, .. } if *count > 1 => Some(words::files_counted(*count)),
            What::Picture { size, .. } => Some(format!("{} × {}", size.width, size.height)),
            _ => None,
        };

        [
            amount,
            self.signs.program(kept).map(|program| program.name.clone()),
            kept.copied_at.map(age_of),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    fn draw_the_sign(
        &self,
        kept: &Kept,
        place: Rect,
        colour: Rgb,
        behind: Rgb,
        on: &mut Sketch<'_>,
    ) {
        if let What::Text(Written {
            sort: Sort::Colour(shown),
            ..
        }) = *kept.what
        {
            let side = on.of(16.0).round();
            let swatch = place.centered(side, side);
            let radius = on.of(6.0);
            let (thin, edge) = (on.thin(), mixed(shown, on.wear.faint, 0.35));

            on.fill(swatch, shown, radius);
            on.border(swatch, edge, radius, thin);
            return;
        }

        if let Some(file) = self.signs.file(&kept.what) {
            let side = on.of(17.0).round();

            on.picture_amid(place, side, file);
            return;
        }

        let icon = match &*kept.what {
            What::Text(written) => match written.sort {
                Sort::Short | Sort::Colour(_) => Icon::Letters,
                Sort::Long => Icon::Paragraph,
                Sort::Link => Icon::Link,
                Sort::Code(_) => Icon::Code,
            },
            What::Files { .. } | What::Other { .. } => Icon::File,
            What::Picture { .. } => Icon::Image,
        };

        on.icon_within(place, 15.0, icon, colour, behind);
    }

    fn draw_the_line(
        &self,
        kept: &Kept,
        place: Rect,
        behind: Rgb,
        colours: Colours,
        on: &mut Sketch<'_>,
    ) {
        let is_found_by_its_kind = kept.what.is_called(&self.query().trim().to_lowercase());
        let words = if is_found_by_its_kind {
            Vec::new()
        } else {
            self.words()
        };

        let (size, language) = match &*kept.what {
            What::Text(written) => match written.sort {
                Sort::Code(language) => (Size::Code, Some(language)),
                Sort::Colour(_) => (Size::Code, None),
                Sort::Short | Sort::Long | Sort::Link => (Size::Plain, None),
            },
            _ => (Size::Plain, None),
        };
        let line = match &*kept.what {
            What::Text(written) => line_with(written, &words),
            what => what.name(),
        };

        let shown = on.measure.fitted_in(size, &line, place.width);
        let top = on.measure.letters(size).top_within(place.y, place.height);

        let island = (size == Size::Code).then(|| on.island_within(place));

        draw_the_found(&shown, &words, place, size, colours, on);

        let ink = Ink::of(colours.ink, behind).sized(size);

        match language {
            Some(language) => draw_code(language, &shown, (place.x, top), ink, on),
            None => on.write(place.x, top, &shown, ink),
        }

        if let Some(island) = island {
            on.island_to(island);
        }
    }

    fn draw_the_undo(&self, strip: Rect, button: Rect, colours: Colours, on: &mut Sketch<'_>) {
        let Some(undo) = &self.cleared else {
            return;
        };

        let radius = on.of(9.0);
        let thin = on.thin();
        let accent = on.wear.accent;
        let ground = colours.block;

        on.fill(strip, ground, radius);
        on.border(strip, colours.edge, radius, thin);

        let sign = Rect::new(strip.x + on.of(12.0), strip.y, on.of(15.0), strip.height);
        let told = Rect {
            x: sign.right() + on.of(10.0),
            width: (button.x - sign.right() - on.of(18.0)).max(0.0),
            ..strip
        };

        on.icon_within(sign, 15.0, Icon::Broom, colours.soft, ground);
        on.left(
            told,
            &words::cleared(undo.cleared.count()),
            Ink::of(colours.ink, ground),
        );

        let is_pointed = self.pointed == Some(Part::Undo);
        let behind = if is_pointed {
            colours.press
        } else {
            colours.lifted
        };
        let small = Ink::of(colours.soft, behind).small();
        let rounding = on.of(6.0);
        let arrow = Rect::new(button.x + on.of(9.0), button.y, on.of(13.0), button.height);

        on.fill(button, behind, rounding);
        on.icon_within(arrow, 13.0, Icon::Undo, colours.soft, behind);

        let name = Rect {
            x: arrow.right() + on.of(6.0),
            width: button.right() - arrow.right(),
            ..button
        };
        let wide = on.left(name, common::undo(), small);

        let key = Rect {
            x: name.x + wide + on.of(6.0),
            width: button.right() - name.x - wide - on.of(6.0),
            ..button
        };

        on.left(
            key,
            "Ctrl+Z",
            Ink::of(colours.mute, behind).sized(Size::Code),
        );
        on.moving(Moving::Drain {
            rect: Rect::new(
                strip.x + radius / 2.0,
                strip.bottom() - on.of(2.0),
                strip.width - radius,
                on.of(2.0).max(1.0),
            ),
            tint: Tint::solid(accent),
            from: undo.from,
            until: undo.until,
        });
    }
}

fn draw_the_found(
    shown: &str,
    words: &[String],
    place: Rect,
    size: Size,
    colours: Colours,
    on: &mut Sketch<'_>,
) {
    let top = on.measure.letters(size).top_within(place.y, place.height);
    let is_against_the_page =
        size != Size::Code && spoken().is_leftward() && !shown.chars().any(is_leftward);

    for found in found_in(shown, words) {
        let from = if is_against_the_page {
            &shown[found.end..]
        } else {
            &shown[..found.start]
        };
        let before = on.measure.width_in(size, from);
        let wide = on.measure.width_in(size, &shown[found]);
        let tall = on.measure.letters(size).height;
        let radius = on.of(3.0);
        let aside = on.of(1.0);

        on.fill(
            Rect::new(
                (place.x + before - aside).round(),
                top,
                (wide + 2.0 * aside).round(),
                tall,
            ),
            colours.mark,
            radius,
        );
    }
}

const fn is_leftward(letter: char) -> bool {
    matches!(letter, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}')
}

fn fade_the_end_of(view: Rect, colour: Rgb, on: &mut Sketch<'_>) {
    const TALL: f32 = 30.0;

    let tall = on.of(TALL).round();
    let steps = tall as i32;

    for step in 0..steps {
        let share = (step as f32 + 1.0) / tall;
        let strip = Rect::new(view.x, view.bottom() - tall + step as f32, view.width, 1.0);

        on.faded(strip, colour, share, 0.0);
    }
}

fn draw_nothing_copied(card: Rect, colours: Colours, on: &mut Sketch<'_>) {
    let ground = colours.card;
    let mute = Ink::of(colours.mute, ground).small();
    let line = on.of(17.0).round();
    let top = card.y + (card.height - on.of(26.0 + 8.0 + 20.0 + 8.0) - 2.0 * line) / 2.0;

    let sign = Rect::new(card.x, top.round(), card.width, on.of(26.0).round());
    let title = Rect {
        y: sign.bottom() + on.of(8.0),
        height: on.of(20.0).round(),
        ..sign
    };

    let first = Rect {
        y: title.bottom() + on.of(8.0),
        height: line,
        ..sign
    };
    let second = Rect {
        y: first.bottom(),
        ..first
    };

    on.icon_within(sign, 26.0, Icon::Paste, colours.mute, ground);
    on.middle(
        title,
        words::nothing_copied(),
        Ink::of(colours.ink, ground).bold(),
    );
    on.middle(first, words::what_you_copy(), mute);
    on.middle(second, words::passwords_never_kept(), mute);
}

pub fn key_wide(key: &str, on: &Sketch<'_>) -> f32 {
    (on.measure.width_in(Size::Code, key).ceil() + on.of(8.0)).max(on.of(18.0).round())
}

pub fn draw_a_key(
    key: &str,
    (x, within): (f32, Rect),
    colours: Colours,
    on: &mut Sketch<'_>,
) -> f32 {
    let wide = key_wide(key, on);
    let tall = on.of(18.0).round();

    let cap = Rect::new(
        x.round(),
        (within.y + (within.height - tall) / 2.0).round(),
        wide,
        tall,
    );
    let radius = on.of(5.0);

    on.fill(cap, colours.lifted, radius);
    on.middle(
        cap,
        key,
        Ink::of(colours.mute, colours.lifted).sized(Size::Code),
    );
    cap.right()
}

fn draw_code(language: Language, line: &str, (x, y): (f32, f32), ink: Ink, on: &mut Sketch<'_>) {
    let colours = CodeColours::of(on.wear);
    let mut spans = Vec::new();

    scan(language, &mut State::default(), line, Some(&mut spans));

    let colour_of = |kind: Kind| match kind {
        Kind::Comment => colours.comment,
        Kind::String => colours.string,
        Kind::Escape => colours.escape,
        Kind::Number => colours.number,
        Kind::Keyword => colours.keyword,
        Kind::Type => colours.kind,
        Kind::Constant => colours.constant,
        Kind::Function => colours.function,
        Kind::Attribute => colours.attribute,
        Kind::Key => colours.key,
        Kind::Operator => colours.operator,
        Kind::Heading => colours.heading,
        Kind::Emphasis => colours.emphasis,
        Kind::Link => colours.link,
        Kind::Added => colours.added,
        Kind::Removed => colours.removed,
    };
    let written = |part: Range<usize>, colour: Rgb, on: &mut Sketch<'_>| {
        if let Some(text) = line.get(part.clone()).filter(|text| !text.is_empty()) {
            let before = on.measure.width_in(ink.size, &line[..part.start]);

            on.write(x + before, y, text, Ink { colour, ..ink });
        }
    };
    let mut done = 0;

    for span in spans {
        if span.start < done || span.end > line.len() {
            continue;
        }

        written(done..span.start, ink.colour, on);
        written(span.start..span.end, colour_of(span.kind), on);
        done = span.end;
    }

    written(done..line.len(), ink.colour, on);
}

fn line_with(written: &Written, words: &[String]) -> String {
    let holds = |line: &str| {
        let line = line.to_lowercase();

        words.iter().any(|word| line.contains(word))
    };

    if words.is_empty() || holds(&written.line) {
        return written.line.clone();
    }

    written.whole.lines().find(|line| holds(line)).map_or_else(
        || written.line.clone(),
        |line| around_the_found(line, words),
    )
}

fn around_the_found(line: &str, words: &[String]) -> String {
    const BEFORE: usize = 20;
    const LONGEST: usize = 200;

    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    let found = found_in(&line, words)
        .first()
        .map_or(0, |found| line[..found.start].chars().count());
    let skipped = if found > 2 * BEFORE {
        found - BEFORE
    } else {
        0
    };

    let shown: String = line.chars().skip(skipped).take(LONGEST).collect();

    if skipped > 0 {
        format!("…{shown}")
    } else {
        shown
    }
}

fn found_in(shown: &str, words: &[String]) -> Vec<Range<usize>> {
    let end_of = |start: usize, word: &str| {
        let mut wanted = word.chars().peekable();

        for (at, letter) in shown[start..].char_indices() {
            for lowered in letter.to_lowercase() {
                if wanted.next() != Some(lowered) {
                    return None;
                }
            }

            if wanted.peek().is_none() {
                return Some(start + at + letter.len_utf8());
            }
        }

        None
    };
    let mut found: Vec<Range<usize>> = Vec::new();

    for (start, _) in shown.char_indices() {
        let Some(end) = words.iter().filter_map(|word| end_of(start, word)).max() else {
            continue;
        };

        match found.last_mut() {
            Some(before) if before.end >= start => before.end = before.end.max(end),
            _ => found.push(start..end),
        }
    }

    found
}

pub fn age_of(since: SystemTime) -> String {
    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;

    let gone = since.elapsed().unwrap_or_default().as_secs();

    match gone {
        0..MINUTE => words::age_now().to_owned(),
        MINUTE..HOUR => words::age_minutes(gone / MINUTE),
        HOUR..DAY => words::age_hours(gone / HOUR),
        _ => words::age_days(gone / DAY),
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::{age_of, around_the_found, found_in};

    #[test]
    fn what_was_sought_is_found_wherever_it_stands_and_whatever_its_case() {
        let words = ["ferry".to_owned(), "éte".to_owned()];

        assert_eq!(found_in("Ferry to the ferry", &words), [0..5, 13..18]);
        assert_eq!(found_in("ÉTE", &words).first(), Some(&(0..4)));
        assert!(found_in("boat", &words).is_empty());
    }

    #[test]
    fn what_is_found_far_into_a_line_is_brought_into_sight() {
        let line = format!("{} ferry {}", "a".repeat(400), "b".repeat(400));

        let shown = around_the_found(&line, &["ferry".to_owned()]);

        assert!(shown.starts_with('…'));
        assert!(shown.chars().position(|letter| letter == 'f').unwrap() <= 21);
        assert_eq!(shown.chars().count(), 201);
    }

    #[test]
    fn how_long_ago_is_said_in_few_letters() {
        let ago = |seconds| age_of(SystemTime::now() - Duration::from_secs(seconds));

        assert_eq!(
            [ago(5), ago(130), ago(3700), ago(200_000)],
            ["now", "2 min", "1 h", "2 d"]
        );
    }
}
