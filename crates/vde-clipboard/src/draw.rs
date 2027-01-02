mod look;
mod open;

use std::{ops::Range, sync::Arc};

use vde_core::Rgb;
use vde_toolkit::{
    syntax::{Kind, Language, State, scan},
    theme::{CodeColours, Wear, contrast, mixed},
    widgets::{
        Along, Coming, Entrance, Glider, Icon, Ink, Measure, Moving, Rect, Size, Sketch, TextField,
        Tint, draw_field, named,
    },
};
use vde_words::common;

use crate::{
    history::{Answer, History, Part, Quick},
    kept::Kept,
    kind::{Sort, What, Written},
    layout::{
        AROUND, BESIDE_THE_TEXT, INSIDE_A_ROW, Layout, List, Open, PICTURE, Row, SIGN, larger,
    },
    words,
};

const ROUND: f32 = 7.0;
const POINTED: f32 = 0.07;
const HELD: f32 = 0.14;
const COMES_FROM: f32 = 8.0;
const ONCE_THE_LISTS_MADE_ROOM: f32 = 0.08;

#[derive(Clone, Copy, Debug)]
pub struct Colours {
    pub card: Rgb,
    pub raised: Rgb,
    pub chosen: Rgb,
    pub lifted: Rgb,
    pub edge: Rgb,
    pub ink: Rgb,
    pub mute: Rgb,
}

#[derive(Clone, Debug, PartialEq)]
struct Piece {
    at: Range<usize>,
    colour: Option<Rgb>,
    is_found: bool,
}

impl Colours {
    pub fn of(wear: &Wear) -> Self {
        const CHOSEN: f32 = 0.19;

        let card = wear.bar;

        Self {
            card,
            raised: wear.raised,
            chosen: mixed(card, wear.accent, CHOSEN),
            lifted: wear.lifted,
            edge: wear.line,
            ink: wear.text,
            mute: wear.faint,
        }
    }

    pub fn lit(&self, ground: Rgb, is_pointed: bool, is_held: bool) -> Rgb {
        if is_held {
            mixed(ground, self.ink, HELD)
        } else if is_pointed {
            mixed(ground, self.ink, POINTED)
        } else {
            ground
        }
    }
}

impl History {
    pub fn draw(&self, whole: Rect, on: &mut Sketch<'_>) {
        let measure = larger(on.measure, self.grows);

        measured_by(&measure, on, |on| self.draw_it_all(whole, on));
    }

    fn draw_it_all(&self, whole: Rect, on: &mut Sketch<'_>) {
        let laid = self.laid(whole, on.measure);
        let colours = Colours::of(on.wear);

        draw_the_card(laid.card, colours, on);
        self.draw_the_field(&laid, colours, on);
        self.draw_the_question(&laid, colours, on);

        if let Some(nothing) = laid.nothing {
            self.draw_that_there_is_nothing(nothing, colours, on);
        }

        if let Some(list) = laid.list {
            self.draw_the_list(&list, &laid, colours, on);
        }

        if let Some(told) = laid.told {
            on.come(
                Coming::from(
                    Entrance::Of(named("what is told")),
                    (0.0, on.of(COMES_FROM)),
                )
                .at((told.x, told.y))
                .after(ONCE_THE_LISTS_MADE_ROOM),
            );
            self.draw_what_is_told(told, laid.undo, colours, on);
            on.entered();
        }

        on.entered();

        if let Some(preview) = &laid.preview {
            self.draw_what_lies_beside(preview, colours, on);
        }
    }

    fn draw_the_field(&self, laid: &Layout, colours: Colours, on: &mut Sketch<'_>) {
        const HALF: f32 = 0.5;

        draw_the_search(&self.field, laid.field, laid.end_of_the_field, colours, on);

        let is_empty = self.field.text.is_empty();
        let does_something = !is_empty || self.can_be_swept();
        let part = Part::EndOfTheField;

        let ground = colours.lit(
            colours.raised,
            does_something && (self.pointed == Some(part) || self.asking.is_some()),
            does_something && self.pressed == Some(part),
        );

        let (icon, side) = if is_empty {
            (Icon::Broom, 17.0)
        } else {
            (Icon::Close, 14.0)
        };
        let ink = if does_something {
            colours.mute
        } else {
            mixed(colours.raised, colours.mute, HALF)
        };
        let radius = on.of(6.0);

        on.glow(
            "the end of the field",
            laid.end_of_the_field,
            ground,
            radius,
            ground != colours.raised,
        );
        on.icon_within(laid.end_of_the_field, side, icon, ink, ground);
    }

    fn draw_the_question(&self, laid: &Layout, colours: Colours, on: &mut Sketch<'_>) {
        const INSIDE: f32 = 12.0;
        const ROUND_THE_QUESTION: f32 = 9.0;

        let asked = laid.question;
        let ground = colours.raised;
        let radius = on.of(ROUND_THE_QUESTION);

        on.clip_to(Some(Rect {
            y: laid.field.bottom() + on.of(4.0),
            height: laid.card.bottom() - laid.field.bottom() - on.of(4.0),
            ..laid.card
        }));
        on.come(Coming {
            is_there: true,
            fades: false,
            ..Coming::from(Entrance::Of(named("the question")), (0.0, 0.0))
                .at((asked.rect.x, asked.rect.y))
        });

        if self.asking.is_none() {
            on.entered();
            on.clip_to(None);
            return;
        }

        on.fill(asked.rect, ground, radius);

        let inside = on.of(INSIDE);
        let first = Rect::new(
            asked.rect.x + inside,
            asked.rect.y + inside,
            asked.rect.width - 2.0 * inside,
            on.of(18.0),
        );
        let second = first.moved(0.0, first.height);

        on.left(
            first,
            &words::clear_count(self.asked_about),
            Ink::of(colours.ink, ground).bold(),
        );
        on.left(second, words::pinned_stay(), Ink::of(colours.mute, ground));

        let danger = mixed(on.wear.ground, on.wear.danger, 0.15);

        self.draw_a_button(
            (asked.keep, common::cancel(), Part::Keep),
            (colours.lifted, Ink::of(colours.ink, colours.lifted)),
            on,
        );
        self.draw_a_button(
            (asked.clear, words::clear_all(), Part::ClearNow),
            (danger, Ink::of(on.wear.danger, danger)),
            on,
        );

        let chosen = match self.asking {
            Some(Answer::Clear) => asked.clear,
            _ => asked.keep,
        };
        let rounding = on.of(ROUND);

        on.ring(Glider::Ring, chosen, rounding);
        on.entered();
        on.clip_to(None);
    }

    pub(super) fn draw_a_button(
        &self,
        (rect, name, part): (Rect, &str, Part),
        (ground, ink): (Rgb, Ink),
        on: &mut Sketch<'_>,
    ) {
        let lit = |share| mixed(ground, ink.colour, share);
        let behind = if self.pressed == Some(part) && self.pointed == Some(part) {
            lit(HELD)
        } else if self.pointed == Some(part) {
            lit(POINTED)
        } else {
            ground
        };
        let radius = on.of(ROUND);

        on.fill(rect, ground, radius);
        on.glow(("a button", name), rect, behind, radius, behind != ground);
        on.middle(rect, name, Ink { behind, ..ink });
    }

    fn draw_the_list(&self, list: &List, laid: &Layout, colours: Colours, on: &mut Sketch<'_>) {
        let scrolled = on.of(list.scrolled);
        let view = Glider::Of(named("the view"));

        on.moving(Moving::Gliding {
            who: view,
            along: Along::Down,
            rect: Rect {
                height: list.view.height - on.thin(),
                ..list.view
            },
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

        for (group, rect) in &laid.headings {
            let at = rect.y - list.view.y + scrolled;
            let words = name_of_a_group_in(*rect, on);

            on.come(Coming {
                is_there_with_what_holds_it: true,
                is_there: self.is_scrolled_by_hand,
                ..Coming::from(Entrance::Of(named(("a day", group.name()))), (0.0, 0.0))
                    .at((0.0, at))
            });
            on.left(
                words,
                group.name(),
                Ink::of(colours.mute, colours.card).small().bold(),
            );
            on.entered();
        }

        let chosen = laid
            .rows
            .iter()
            .find(|row| row.row == self.chosen && self.asking.is_none());

        if let Some(chosen) = chosen {
            self.draw_the_ground(chosen, laid.open.as_ref(), colours, on);
        }

        for row in &laid.rows {
            let at = row.rect.y - list.view.y + scrolled;

            self.draw_a_row(row, at, laid, colours, on);
        }

        on.entered();

        if list.scrolled < list.most {
            let clear_of_the_corners = on.of(AROUND);
            let above_the_edge = on.thin();

            fade_the_end_of(
                Rect {
                    x: list.view.x + clear_of_the_corners,
                    width: list.view.width - 2.0 * clear_of_the_corners,
                    height: list.view.height - above_the_edge,
                    ..list.view
                },
                colours.card,
                on,
            );
        }

        self.draw_the_bar(list, colours, on);
    }

    fn draw_the_ground(
        &self,
        chosen: &Row,
        open: Option<&Open>,
        colours: Colours,
        on: &mut Sketch<'_>,
    ) {
        let (rect, ground, radius) = match open {
            Some(open) => (open.rect, colours.raised, on.of(9.0)),
            None => (chosen.rect, colours.chosen, on.of(ROUND)),
        };

        on.moving(Moving::Gliding {
            who: Glider::Of(named("the chosen")),
            along: Along::Both,
            rect,
            tint: Tint::solid(ground),
            radius,
            is_held: self.is_scrolled_by_hand,
        });
    }

    fn draw_the_bar(&self, list: &List, colours: Colours, on: &mut Sketch<'_>) {
        const FROM_THE_EDGE: f32 = 3.0;
        const SHARE: f32 = 0.26;
        const SHARE_WHEN_USED: f32 = 0.45;

        let Some(bar) = list.bar(on.measure) else {
            return;
        };

        let is_held = self.bar_held_at.is_some();
        let is_used = is_held || self.pointed == Some(Part::Bar);

        if !(is_used || self.is_scrolled_by_hand || self.edit.is_some()) {
            return;
        }

        let (wide, share) = if is_used {
            (on.of(7.0), SHARE_WHEN_USED)
        } else {
            (on.of(4.0), SHARE)
        };

        on.enter(Entrance::Of(named("the bar comes")), (0.0, 0.0));
        on.moving(Moving::Gliding {
            who: Glider::Of(named("the bar")),
            along: Along::Both,
            rect: Rect::new(
                bar.right() - on.of(FROM_THE_EDGE) - wide,
                bar.y.round(),
                wide,
                bar.height.round(),
            ),
            tint: Tint::solid(mixed(colours.card, colours.ink, share)),
            radius: wide / 2.0,
            is_held: self.is_scrolled_by_hand,
        });
        on.entered();
    }

    fn draw_that_there_is_nothing(&self, place: Rect, colours: Colours, on: &mut Sketch<'_>) {
        on.come(
            Coming {
                is_there_with_what_holds_it: true,
                is_there: self.is_searching(),
                ..Coming::from(Entrance::Of(named("nothing")), (0.0, 0.0))
            }
            .after(ONCE_THE_LISTS_MADE_ROOM),
        );

        if self.is_searching() {
            draw_a_hollow(
                place,
                Icon::Search,
                words::nothing_found(),
                &[words::try_another()],
                colours,
                on,
            );
        } else {
            draw_a_hollow(
                place,
                Icon::Paste,
                words::nothing_copied(),
                &[words::what_you_copy(), words::passwords_never_kept()],
                colours,
                on,
            );
        }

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
        let is_chosen = row == self.chosen && self.edit.is_none() && self.asking.is_none();
        let is_pointed = self.edit.is_none() && self.lit_row() == Some(row);
        let is_pressed = self.pressed == Some(Part::Row(row));

        let ground = if is_chosen {
            colours.chosen
        } else {
            colours.card
        };
        let behind = colours.lit(ground, is_pointed, is_pressed);
        let radius = on.of(ROUND);

        on.glow(
            ("pointed", which),
            rect,
            colours.lit(ground, true, false),
            radius,
            is_pointed,
        );
        on.glow(
            ("pressed", which),
            rect,
            colours.lit(ground, true, true),
            radius,
            is_pressed,
        );
        self.draw_the_sign(kept, sign_in(rect, on), (colours.mute, behind), on);

        let end = if is_pointed {
            self.draw_what_is_quick((row, quick), kept, (colours, behind), on);
            quick[0].1.x - on.of(2.0)
        } else {
            rect.right() - on.of(INSIDE_A_ROW)
        };
        let mut left = rect.x + on.of(BESIDE_THE_TEXT);

        if let Some(seen) = kept.what.seen() {
            let (wide, tall) = (on.of(PICTURE.0), on.of(PICTURE.1));
            let top = rect.y + ((rect.height - tall) / 2.0).round();

            on.picture(Rect::new(left, top, wide, tall), &seen.small);
            left += wide + on.of(12.0);
        }

        if matches!(*kept.what, What::Picture { seen: Some(_), .. }) {
            return;
        }

        let text = Rect::new(left, rect.y, (end - left).max(0.0), rect.height);
        let ink = if is_chosen {
            on.wear.accent_ink
        } else {
            colours.ink
        };

        self.draw_the_line(kept, text, Ink::of(ink, behind), on);
    }

    fn draw_what_is_quick(
        &self,
        (row, quick): (usize, &[(Quick, Rect); 2]),
        kept: &Kept,
        (colours, ground): (Colours, Rgb),
        on: &mut Sketch<'_>,
    ) {
        const SIDE: f32 = 16.0;

        let radius = on.of(6.0);

        for (which, rect) in quick {
            let part = Some(Part::Quick(row, *which));
            let behind = colours.lit(ground, self.pointed == part, self.pressed == part);
            let (icon, ink) = match which {
                Quick::Pin if kept.is_pinned() => (Icon::Pin, on.wear.accent_ink),
                Quick::Pin => (Icon::Pin, colours.mute),
                Quick::Remove => (Icon::Trash, colours.mute),
            };

            if behind != ground {
                on.fill(*rect, behind, radius);
            }

            on.icon_within(*rect, SIDE, icon, ink, behind);
        }
    }

    pub(super) fn draw_the_sign(
        &self,
        kept: &Kept,
        place: Rect,
        (ink, behind): (Rgb, Rgb),
        on: &mut Sketch<'_>,
    ) {
        const HARDLY_SEEN: f32 = 1.25;

        if let What::Text(Written {
            sort: Sort::Colour(shown),
            ..
        }) = *kept.what
        {
            let swatch = place.centered(place.width, place.width);
            let radius = on.of(5.0);

            on.fill(swatch, shown, radius);

            if contrast(shown, behind) < HARDLY_SEEN {
                let (edge, thin) = (on.wear.line, on.thin());

                on.border(swatch, edge, radius, thin);
            }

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

        on.icon_within(place, SIGN, icon, ink, behind);
    }

    fn draw_the_line(&self, kept: &Kept, place: Rect, ink: Ink, on: &mut Sketch<'_>) {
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
        let ink = ink.sized(size);

        let found = if line.chars().any(is_leftward) {
            Vec::new()
        } else {
            found_in(&line, &words)
        };
        let wider: f32 = found
            .iter()
            .map(|found| {
                let part = &line[found.clone()];

                on.measure.width_as(size, true, part) - on.measure.width_in(size, part)
            })
            .sum();

        let shown = on
            .measure
            .fitted_in(size, &line, (place.width - wider.max(0.0)).max(0.0));
        let coloured = language.map_or_else(Vec::new, |language| coloured(language, &shown, on));
        let island = (size == Size::Code).then(|| on.island_within(place));

        draw_the_pieces(
            &shown,
            &pieces_of(&shown, &coloured, &found),
            place,
            ink,
            on,
        );

        if let Some(island) = island {
            on.island_to(island);
        }
    }

    fn draw_what_is_told(
        &self,
        strip: Rect,
        undo: Option<Rect>,
        colours: Colours,
        on: &mut Sketch<'_>,
    ) {
        const INSIDE: f32 = 12.0;

        let ground = colours.raised;
        let radius = on.of(9.0);
        let left = strip.x + on.of(INSIDE);
        let end = undo.map_or(strip.right() - on.of(INSIDE), |undo| undo.x - on.of(8.0));

        let words = Rect {
            x: left,
            width: (end - left).max(0.0),
            ..strip
        };
        let ink = Ink::of(colours.ink, ground);

        on.fill(strip, ground, radius);

        match (undo, &self.cleared, self.note) {
            (Some(button), Some(undo), _) => {
                on.left(words, &words::cleared(undo.cleared.count()), ink);
                self.draw_a_button(
                    (button, common::undo(), Part::Undo),
                    (colours.lifted, Ink::of(colours.ink, colours.lifted)),
                    on,
                );
            }

            (_, _, Some(note)) => {
                on.left(words, note, ink);
            }

            _ => {}
        }
    }
}

pub fn measured_by(measure: &Measure, on: &mut Sketch<'_>, draw: impl FnOnce(&mut Sketch<'_>)) {
    let mut by_it = Sketch {
        wear: on.wear,
        measure,
        shapes: std::mem::take(&mut on.shapes),
        clip: on.clip,
        island: on.island,
        composing: on.composing,
        typed_at: on.typed_at,
        has_heavy_ring: on.has_heavy_ring,
        cut: std::mem::take(&mut on.cut),
    };

    draw(&mut by_it);

    let Sketch {
        shapes,
        typed_at,
        cut,
        ..
    } = by_it;

    on.shapes = shapes;
    on.typed_at = typed_at;
    on.cut = cut;
}

pub fn draw_the_card(card: Rect, colours: Colours, on: &mut Sketch<'_>) {
    let (radius, width, reach) = (on.of(12.0), on.thin(), on.of(30.0));

    on.come(Coming {
        is_there: true,
        ..Coming::from(Entrance::Palette, (0.0, 0.0))
    });
    on.moving(Moving::Card {
        who: Glider::Palette,
        along: Along::Down,
        rect: card,
        tint: Tint::solid(colours.card),
        edge: colours.edge,
        radius,
        width,
        reach,
    });
    on.moving(Moving::ClipTo(Glider::Palette));
}

pub fn draw_the_search(
    typed: &TextField,
    field: Rect,
    end: Rect,
    colours: Colours,
    on: &mut Sketch<'_>,
) {
    const SIDE: f32 = 16.0;
    const INSIDE: f32 = 10.0;
    const BEFORE_THE_WORDS: f32 = 8.0;
    const EDGE: f32 = 1.5;

    let (radius, accent, width) = (on.of(ROUND), on.wear.accent_ink, on.measure.scale * EDGE);
    let sign = Rect {
        x: field.x + on.of(INSIDE),
        width: on.of(SIDE),
        ..field
    };
    let left = sign.right() + on.of(BEFORE_THE_WORDS);
    let written = Rect {
        x: left,
        width: (end.x - on.of(4.0) - left).max(0.0),
        ..field
    };

    on.fill(field, colours.raised, radius);
    on.border(field, accent, radius, width);
    on.icon_within(sign, SIDE, Icon::Search, colours.mute, colours.raised);
    draw_field(typed, written, common::search(), true, colours.raised, on);
}

pub fn draw_a_hollow(
    place: Rect,
    icon: Icon,
    title: &str,
    below: &[&str],
    colours: Colours,
    on: &mut Sketch<'_>,
) {
    const SIGN: f32 = 32.0;
    const LINE: f32 = 18.0;
    const BELOW_THE_SIGN: f32 = 12.0;
    const BELOW_THE_TITLE: f32 = 4.0;
    const HIGHER_BY: f32 = 30.0;
    const ASIDE: f32 = 24.0;
    const MOST_LINES: usize = 3;

    let across = place.width - 2.0 * on.of(ASIDE);
    let lines: Vec<String> = below
        .iter()
        .flat_map(|said| {
            on.measure
                .wrapped(Size::Plain, said, across, MOST_LINES)
                .to_vec()
        })
        .collect();
    let line = on.of(LINE).max(on.measure.plain.height);

    let tall = on.of(SIGN + BELOW_THE_SIGN + BELOW_THE_TITLE) + line * (1 + lines.len()) as f32;
    let top = place.y + (place.height - tall) / 2.0 - on.of(HIGHER_BY);

    let sign = Rect {
        y: top.max(place.y).round(),
        height: on.of(SIGN),
        ..place
    };
    let named = Rect {
        y: sign.bottom() + on.of(BELOW_THE_SIGN),
        height: line,
        ..place
    };

    on.icon_within(sign, SIGN, icon, colours.mute, colours.card);
    on.middle(named, title, Ink::of(colours.ink, colours.card).bold());

    for (place, said) in lines.iter().enumerate() {
        on.middle(
            Rect {
                y: named.bottom() + on.of(BELOW_THE_TITLE) + line * place as f32,
                ..named
            },
            said,
            Ink::of(colours.mute, colours.card),
        );
    }
}

pub fn name_of_a_group_in(rect: Rect, on: &Sketch<'_>) -> Rect {
    const LINE: f32 = 28.0;

    let inside = on.of(INSIDE_A_ROW);
    let line = on.of(LINE).min(rect.height);

    Rect::new(
        rect.x + inside,
        rect.bottom() - line,
        rect.width - 2.0 * inside,
        line,
    )
}

fn sign_in(row: Rect, on: &Sketch<'_>) -> Rect {
    Rect {
        x: row.x + on.of(INSIDE_A_ROW),
        width: on.of(SIGN),
        ..row
    }
}

const fn is_leftward(letter: char) -> bool {
    matches!(letter, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}')
}

fn fade_the_end_of(view: Rect, colour: Rgb, on: &mut Sketch<'_>) {
    const TALL: f32 = 34.0;

    let tall = on.of(TALL);

    for step in 0..tall as i32 {
        let share = (step as f32 + 1.0) / tall;
        let strip = Rect::new(view.x, view.bottom() - tall + step as f32, view.width, 1.0);

        on.faded(strip, colour, share, 0.0);
    }
}

fn coloured(language: Language, line: &str, on: &Sketch<'_>) -> Vec<(Range<usize>, Rgb)> {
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

    spans
        .into_iter()
        .map(|span| (span.start..span.end, colour_of(span.kind)))
        .collect()
}

fn pieces_of(line: &str, coloured: &[(Range<usize>, Rgb)], found: &[Range<usize>]) -> Vec<Piece> {
    let mut cuts: Vec<usize> = coloured
        .iter()
        .map(|(at, _)| at)
        .chain(found)
        .flat_map(|at| [at.start, at.end])
        .chain([0, line.len()])
        .filter(|cut| *cut <= line.len() && line.is_char_boundary(*cut))
        .collect();

    cuts.sort_unstable();
    cuts.dedup();

    cuts.windows(2)
        .map(|cut| Piece {
            at: cut[0]..cut[1],
            colour: coloured
                .iter()
                .find(|(at, _)| at.contains(&cut[0]))
                .map(|(_, colour)| *colour),
            is_found: found.iter().any(|found| found.contains(&cut[0])),
        })
        .collect()
}

fn draw_the_pieces(line: &str, pieces: &[Piece], place: Rect, ink: Ink, on: &mut Sketch<'_>) {
    let top = on
        .measure
        .letters(ink.size)
        .top_within(place.y, place.height);
    let mut before = 0.0;

    for (nth, piece) in pieces.iter().enumerate() {
        let ink = Ink {
            colour: piece.colour.unwrap_or(ink.colour),
            ..ink
        }
        .bold_if(piece.is_found);
        let is_as_before = nth
            .checked_sub(1)
            .is_some_and(|last| pieces[last].is_found == piece.is_found);

        if !is_as_before {
            before += run_before(line, pieces, nth, ink.size, on.measure);
        }

        let run = start_of_the_run(pieces, nth);
        let within = on
            .measure
            .width_as(ink.size, ink.is_bold, &line[run..piece.at.start]);

        on.write(place.x + before + within, top, &line[piece.at.clone()], ink);
    }
}

fn start_of_the_run(pieces: &[Piece], nth: usize) -> usize {
    pieces[..=nth]
        .iter()
        .rev()
        .take_while(|piece| piece.is_found == pieces[nth].is_found)
        .last()
        .map_or(0, |piece| piece.at.start)
}

fn run_before(line: &str, pieces: &[Piece], nth: usize, size: Size, measure: &Measure) -> f32 {
    nth.checked_sub(1).map_or(0.0, |last| {
        let run = start_of_the_run(pieces, last)..pieces[last].at.end;

        measure.width_as(size, pieces[last].is_found, &line[run])
    })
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

#[cfg(test)]
mod tests {
    use vde_core::Rgb;

    use super::{Piece, around_the_found, found_in, pieces_of};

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
    fn a_line_is_cut_where_its_colours_change_and_where_what_was_sought_begins_and_ends() {
        const BLUE: Rgb = Rgb::new(0, 0, 255);

        let piece = |at, colour, is_found| Piece {
            at,
            colour,
            is_found,
        };

        assert_eq!(
            pieces_of(
                "let sun = 1;",
                &[(0..3, BLUE)],
                std::slice::from_ref(&(2..7))
            ),
            [
                piece(0..2, Some(BLUE), false),
                piece(2..3, Some(BLUE), true),
                piece(3..7, None, true),
                piece(7..12, None, false),
            ]
        );
        assert!(pieces_of("", &[], &[]).is_empty());
    }
}
