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
    history::{Answer, Deed, History, Part, Quick},
    kept::Kept,
    kind::{Sort, What, Written},
    layout::{Asked, BESIDE_THE_TEXT, Layout, List, PINNED_HEAD, Row},
    words,
};

const ONCE_THE_OTHER_IS_FAINT: f32 = 0.05;
const ONCE_THE_LISTS_MADE_ROOM: f32 = 0.12;

#[derive(Clone, Copy, Debug)]
pub struct Colours {
    pub card: Rgb,
    pub raised: Rgb,
    pub field: Rgb,
    pub press: Rgb,
    pub chosen: Rgb,
    pub lifted: Rgb,
    pub block: Rgb,
    pub well: Rgb,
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
            well: if is_dark { wear.floor } else { WHITE },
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
        let colours = Colours::of(on.wear);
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
            self.draw_the_lists(&laid, colours, on);

            if let Some(asked) = laid.asked {
                self.draw_the_question(asked, colours, on);
            }

            if let Some((strip, button)) = laid.undo {
                on.come(
                    Coming::from(Entrance::Of(named("the undo")), (0.0, 0.0))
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
        } else if self.edit.is_none() {
            self.draw_the_hint(&laid, whole, colours, on);
        }
    }

    fn draw_the_head(&self, laid: &Layout, colours: Colours, on: &mut Sketch<'_>) {
        let accent = on.wear.accent;

        if let Some((field, filter)) = laid.field.zip(laid.filter) {
            let radius = on.of(8.0);
            let thin = on.thin();

            on.fill(field, colours.field, radius);
            on.border(field, accent, radius, thin);

            let sign = Rect::new(field.x + on.of(9.0), field.y, on.of(15.0), field.height);
            let typed = Rect {
                x: field.x + on.of(34.0),
                width: filter.x - field.x - on.of(34.0 + 6.0),
                ..field
            };

            on.icon_within(sign, 15.0, Icon::Search, colours.mute, colours.field);
            draw_field(
                &self.field,
                typed,
                words::type_to_search(),
                true,
                colours.field,
                on,
            );
            self.draw_the_filter(filter, colours, on);
        }

        if let Some(sweep) = laid.sweep {
            let is_pointed = self.pointed == Some(Part::Sweep);
            let ground = if is_pointed || self.asking.is_some() {
                mixed(colours.lifted, colours.ink, 0.08)
            } else {
                colours.lifted
            };
            let ink = if is_pointed {
                colours.ink
            } else {
                colours.soft
            };
            let radius = on.of(8.0);
            let sign = Rect::new(sweep.x + on.of(10.0), sweep.y, on.of(13.0), sweep.height);
            let name = Rect {
                x: sign.right() + on.of(6.0),
                width: sweep.right() - sign.right() - on.of(6.0),
                ..sweep
            };

            on.fill(sweep, ground, radius);
            on.icon_within(sign, 13.0, Icon::Broom, ink, ground);
            on.left(name, words::clear_all(), Ink::of(ink, ground).small());
        }
    }

    fn draw_the_filter(&self, filter: Rect, colours: Colours, on: &mut Sketch<'_>) {
        let is_pointed = self.pointed == Some(Part::Filter);
        let (rest, ink) = if self.kind.is_some() {
            (
                mixed(colours.field, on.wear.accent, 0.2),
                on.wear.accent_ink,
            )
        } else {
            (colours.lifted, colours.soft)
        };

        let ground = if is_pointed {
            mixed(rest, colours.ink, 0.08)
        } else {
            rest
        };

        let radius = on.of(6.0);
        let name = Rect {
            x: filter.x + on.of(9.0),
            width: filter.width - on.of(9.0),
            ..filter
        };
        let sign = Rect {
            x: filter.right() - on.of(7.0 + 11.0),
            width: on.of(11.0),
            ..filter
        };

        on.fill(filter, ground, radius);
        on.left(name, self.name_of_the_kind(), Ink::of(ink, ground).small());
        on.icon_within(sign, 11.0, Icon::Down, ink, ground);
    }

    fn draw_the_question(&self, asked: Asked, colours: Colours, on: &mut Sketch<'_>) {
        let ground = colours.block;
        let (radius, thin) = (on.of(10.0), on.thin());
        let edge = mixed(ground, on.wear.warning, 0.4);

        on.come(Coming::from(
            Entrance::Of(named("the question")),
            (0.0, -on.of(6.0)),
        ));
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
            &words::clear_count(self.unpinned().count()),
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
    }

    fn draw_the_lists(&self, laid: &Layout, colours: Colours, on: &mut Sketch<'_>) {
        if let Some(nothing) = laid.nothing {
            self.draw_nothing_found(nothing, colours, on);
        }

        if let Some(found) = laid.found {
            let place = Rect {
                x: found.x + on.of(8.0),
                ..found
            };

            on.left(
                place,
                &words::found_count(self.count()),
                Ink::of(colours.mute, colours.card).small(),
            );
        }

        for (list, is_pinned) in [(laid.recent, false), (laid.pinned, true)] {
            if let Some(list) = list {
                self.draw_a_list(&list, is_pinned, laid, colours, on);
            }
        }
    }

    fn draw_a_list(
        &self,
        list: &List,
        is_pinned: bool,
        laid: &Layout,
        colours: Colours,
        on: &mut Sketch<'_>,
    ) {
        let name = if is_pinned { "pinned" } else { "copied" };
        let radius = on.of(10.0);
        let scrolled = on.of(list.scrolled).round();
        let view = Glider::Of(named((name, "view")));

        on.come(Coming {
            is_there_with_what_holds_it: true,
            ..Coming::from(Entrance::Of(named((name, "list"))), (0.0, 0.0))
        });

        for (who, rect, radius) in [
            (Glider::Of(named((name, "card"))), list.card, radius),
            (view, list.view, 0.0),
        ] {
            on.moving(Moving::Gliding {
                who,
                along: Along::Down,
                rect,
                tint: Tint::solid(colours.block),
                radius,
                is_held: false,
            });
        }

        if is_pinned {
            on.come(Coming {
                is_there_with_what_holds_it: true,
                ..Coming::from(Entrance::Of(named((name, "head"))), (0.0, 0.0))
                    .at((list.card.x, list.card.y))
            });
            self.draw_the_head_of_the_pinned(list, colours, on);
            on.entered();
        }

        on.come(Coming {
            is_there: true,
            is_held: self.is_scrolled_by_hand,
            fades: false,
            ..Coming::from(Entrance::Of(named((name, "rows"))), (0.0, 0.0))
                .at((0.0, list.view.y - scrolled))
        });
        on.moving(Moving::ClipTo(view));

        let is_here = |row: &&Row| (row.row >= self.recent.len()) == is_pinned;

        let chosen = laid
            .rows
            .iter()
            .filter(is_here)
            .find(|row| row.row == self.chosen);

        if let Some(chosen) = chosen {
            self.draw_the_ground(name, chosen, colours, on);
        }

        for row in laid.rows.iter().filter(is_here) {
            let at = row.rect.y - list.view.y + scrolled;

            self.draw_a_row(row, at, (laid, name), colours, on);
        }

        if let Some(chosen) = chosen {
            self.draw_the_edge(name, chosen, colours, on);
        }

        on.entered();

        if list.scrolled < list.most {
            fade_the_end_of(list.view, colours.block, on);
        }

        let at = (scrolled, on.of(list.most));
        let beside = Rect {
            width: list.view.width + on.of(7.0),
            ..list.view
        };

        on.scrolled(name, beside, at, self.is_scrolled_by_hand);
        on.entered();
    }

    fn draw_the_head_of_the_pinned(&self, list: &List, colours: Colours, on: &mut Sketch<'_>) {
        let head = Rect {
            x: list.card.x + on.of(24.0 + 4.0),
            width: list.card.width - on.of(24.0 + 4.0 + 8.0),
            height: on.of(PINNED_HEAD).round(),
            ..list.card
        };
        let count = self.pinned.len().min(9);
        let keys = if count == 1 {
            "Alt 1".to_owned()
        } else {
            format!("Alt 1–{count}")
        };

        on.left(
            head,
            words::pinned(),
            Ink::of(colours.mute, colours.block).small().bold(),
        );
        draw_a_key(
            &keys,
            (head.right() - key_wide(&keys, on), head),
            colours,
            on,
        );
    }

    fn draw_nothing_found(&self, place: Rect, colours: Colours, on: &mut Sketch<'_>) {
        let (sign, line) = (on.of(22.0).round(), on.of(20.0).round());
        let is_sought = self.is_searching() || self.kind.is_some();
        let (icon, words) = if is_sought {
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

        on.icon_within(sign, 22.0, icon, colours.mute, colours.card);
        on.middle(name, words, Ink::of(colours.mute, colours.card));
    }

    fn draw_a_row(
        &self,
        row: &Row,
        at: f32,
        (laid, list): (&Layout, &str),
        colours: Colours,
        on: &mut Sketch<'_>,
    ) {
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
            self.draw_what_is_open((open, list), kept, colours, on);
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
        let radius = on.of(6.0);

        let chosen = mixed(colours.block, on.wear.accent, 0.18);
        let pointed = mixed(colours.block, colours.ink, 0.06);
        let pressed = mixed(colours.block, colours.ink, 0.13);

        let behind = if is_pressed {
            pressed
        } else if is_pointed {
            pointed
        } else if is_chosen {
            chosen
        } else {
            colours.block
        };

        on.glow(("pointed", which), rect, pointed, radius, is_pointed);
        on.glow(("pressed", which), rect, pressed, radius, is_pressed);

        on.come(
            Coming {
                is_there_with_what_holds_it: true,
                ..Coming::from(Entrance::Of(named(("shut", which))), (0.0, 0.0))
            }
            .after(ONCE_THE_OTHER_IS_FAINT),
        );

        let left = self.draw_the_start((row, rect), kept, (colours.mute, behind), on);
        let end = rect.right() - on.of(8.0);

        let right = if is_pointed {
            self.draw_what_is_quick((row, quick), kept, (colours, behind), on);
            quick[0].1.x - on.of(4.0)
        } else {
            self.draw_whose_it_is(kept, end, rect, behind, on)
        };
        let text = Rect::new(left, rect.y, (right - left).max(0.0), rect.height);

        self.draw_the_line(kept, text, behind, colours, on);
        on.entered();
    }

    fn draw_the_start(
        &self,
        (row, rect): (usize, Rect),
        kept: &Kept,
        (ink, behind): (Rgb, Rgb),
        on: &mut Sketch<'_>,
    ) -> f32 {
        const NUMBERED: usize = 9;

        let number = Rect::new(rect.x + on.of(4.0), rect.y, on.of(12.0), rect.height);
        let place = row.checked_sub(self.recent.len()).unwrap_or(row);

        if place < NUMBERED {
            on.middle(
                number,
                &(place + 1).to_string(),
                Ink::of(ink, behind).sized(Size::Code),
            );
        }

        let sign = Rect::new(
            number.right() + on.of(8.0),
            rect.y,
            on.of(18.0),
            rect.height,
        );

        if let Some(seen) = kept.what.seen().filter(|_| !self.is_open(row)) {
            let (wide, tall) = (on.of(84.0).round(), on.of(42.0).round());

            let thumbnail = Rect {
                width: wide,
                ..sign
            }
            .centered(wide, tall);

            on.picture(thumbnail, &seen.small);
            return thumbnail.right() + on.of(8.0);
        }

        self.draw_the_sign(kept, sign, ink, behind, on);
        rect.x + on.of(BESIDE_THE_TEXT)
    }

    fn draw_whose_it_is(
        &self,
        kept: &Kept,
        end: f32,
        line: Rect,
        behind: Rgb,
        on: &mut Sketch<'_>,
    ) -> f32 {
        let side = on.of(14.0).round();
        let place = Rect::new(end - side, line.y, side, line.height).centered(side, side);

        if kept.is_pinned() && self.is_searching() {
            let ink = on.wear.accent_ink;

            on.icon_within(place, 13.0, Icon::Pin, ink, behind);
        } else if let Some(icon) = self
            .signs
            .program(kept)
            .and_then(|program| program.icon.as_ref())
        {
            on.picture(place, icon);
        } else {
            return end;
        }

        place.x - on.of(8.0)
    }

    fn draw_what_is_quick(
        &self,
        (row, quick): (usize, &[(Quick, Rect); 3]),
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
                Quick::Open => (Icon::Down, colours.soft),
            };

            if is_pointed {
                on.fill(*rect, behind, radius);
            }

            on.icon_within(*rect, 14.0, icon, ink, behind);
        }
    }

    fn draw_the_hint(&self, laid: &Layout, whole: Rect, colours: Colours, on: &mut Sketch<'_>) {
        let of_a_button = |place: usize| {
            let open = laid.open.as_ref()?;
            let (deed, rect) = open.buttons.get(place)?;

            Some((*deed, open.row, *rect))
        };
        let of_a_quick_one = |row: usize, quick: Quick| {
            let shown = laid.rows.iter().find(|shown| shown.row == row)?;
            let (_, rect) = shown.quick.iter().find(|(which, _)| *which == quick)?;
            let deed = match quick {
                Quick::Pin => Deed::Pin,
                Quick::Remove => Deed::Remove,
                Quick::Open => Deed::Look,
            };

            Some((deed, row, *rect))
        };

        let pointed = match self.pointed {
            Some(Part::Button(place)) => of_a_button(place),
            Some(Part::Quick(row, quick)) => of_a_quick_one(row, quick),
            _ => None,
        };

        let Some((deed, row, button)) = pointed.or_else(|| self.ringed.and_then(of_a_button))
        else {
            return;
        };

        let is_pinned = self.at(row).is_some_and(Kept::is_pinned);
        let name = deed.name(is_pinned);
        let chord = deed.chord().replace('+', " ");
        let name_wide = on.measure.width_in(Size::Small, name).ceil();

        let ground = colours.raised;
        let wide = on.of(9.0 + 8.0 + 5.0) + name_wide + key_wide(&chord, on);
        let tall = on.of(28.0).round();
        let below = button.bottom() + on.of(4.0);

        let y = if below + tall <= whole.bottom() {
            below
        } else {
            button.y - on.of(4.0) - tall
        };
        let x = (button.x + button.width / 2.0 - wide / 2.0)
            .max(whole.x + on.of(8.0))
            .min(whole.right() - wide - on.of(8.0))
            .round();

        let tip = Rect::new(x, y, wide, tall);
        let rounding = on.of(7.0);
        let start = tip.x + on.of(9.0);

        raise(tip, ground, colours.edge, rounding, on);
        on.left(
            Rect {
                x: start,
                width: name_wide,
                ..tip
            },
            name,
            Ink::of(colours.ink, ground).small(),
        );
        draw_a_key(&chord, (start + name_wide + on.of(8.0), tip), colours, on);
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

fn raise(rect: Rect, ground: Rgb, edge: Rgb, radius: f32, on: &mut Sketch<'_>) {
    let reach = on.of(24.0);
    let thin = on.thin();

    on.shade(rect, reach, 0.45);
    on.fill(rect, ground, radius);
    on.border(rect, edge, radius, thin);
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
