use std::sync::Arc;

use vde_toolkit::{
    syntax::Language,
    theme::mixed,
    widgets::{Along, Coming, Entrance, Glider, Ink, Moving, Rect, Size, Sketch, Tint, named},
};
use vde_words::common;

use super::{Colours, draw_code};
use crate::{
    history::{History, Part},
    kept::Kept,
    kind::{Sort, What, Written},
    layout::{AROUND, Body, LINE_OF_A_LOOK, Preview},
    words,
};

impl History {
    pub(super) fn draw_what_lies_beside(
        &self,
        preview: &Preview,
        colours: Colours,
        on: &mut Sketch<'_>,
    ) {
        let who = named("what lies beside");
        let (radius, width, reach) = (on.of(12.0), on.thin(), on.of(24.0));

        on.come(Coming::from(Entrance::Of(who), (0.0, 0.0)).at((preview.card.x, preview.card.y)));
        on.moving(Moving::Card {
            who: Glider::Of(who),
            along: Along::Both,
            rect: preview.card,
            tint: Tint::solid(colours.card),
            edge: colours.edge,
            radius,
            width,
            reach,
        });
        on.moving(Moving::ClipTo(Glider::Of(who)));
        self.draw_the_look(preview, colours, on);
        on.entered();
    }

    fn draw_the_look(&self, preview: &Preview, colours: Colours, on: &mut Sketch<'_>) {
        let Some(kept) = self.at(preview.row) else {
            return;
        };

        let ground = colours.card;
        let thin = on.thin();

        on.enter(
            Entrance::Of(named(("looked at", Arc::as_ptr(&kept.copied).addr()))),
            (0.0, 0.0),
        );

        let head = Rect {
            x: preview.head.x + on.of(12.0),
            width: preview.head.width - on.of(24.0),
            ..preview.head
        };
        let about = self.about(kept).join(" · ");

        let kind_wide = on.left(
            head,
            kept.what.kind_in_words(),
            Ink::of(colours.mute, ground).small().bold(),
        );
        let rest = Rect {
            x: head.x + kind_wide + on.of(12.0),
            width: (head.width - kind_wide - on.of(12.0)).max(0.0),
            ..head
        };

        on.right(rest, &about, Ink::of(colours.mute, ground).small());

        let rule = |y: f32| Rect::new(preview.card.x, y, preview.card.width, thin);

        self.draw_what_is_looked_at(preview, kept, colours, on);
        on.entered();
        on.fill(rule(preview.head.bottom()), colours.edge, 0.0);
        on.come(Coming {
            is_there_with_what_holds_it: true,
            ..Coming::from(Entrance::Of(named("the foot of a preview")), (0.0, 0.0))
                .at((0.0, preview.foot.y - preview.card.y))
        });
        on.fill(rule(preview.body.bottom()), colours.edge, 0.0);

        let accent = on.wear.accent;
        let on_accent = on.wear.on_accent;
        let rounding = on.of(8.0);
        let is_on_the_first = matches!(self.pointed, Some(Part::PreviewPaste));

        let main = if is_on_the_first {
            mixed(accent, colours.ink, 0.15)
        } else {
            accent
        };

        on.fill(preview.paste, main, rounding);
        on.middle(
            preview.paste,
            common::paste(),
            Ink::of(on_accent, main).bold(),
        );

        if let Some(plain) = preview.plain {
            let is_pointed = matches!(self.pointed, Some(Part::PreviewPlain));
            let behind = if is_pointed {
                colours.press
            } else {
                colours.lifted
            };

            on.fill(plain, behind, rounding);
            on.middle(plain, words::plain_text(), Ink::of(colours.ink, behind));
        }

        let hint = Ink::of(colours.mute, ground).small();

        on.middle(preview.close, words::left_closes(), hint);
        on.entered();
    }

    fn draw_what_is_looked_at(
        &self,
        preview: &Preview,
        kept: &Kept,
        colours: Colours,
        on: &mut Sketch<'_>,
    ) {
        let ground = colours.card;
        let around = on.of(AROUND);
        let line = on.of(LINE_OF_A_LOOK * self.grows);
        let within = Rect {
            x: preview.body.x + around,
            width: preview.body.width - 2.0 * around,
            ..preview.body
        };
        let top = preview.body.y + around - on.of(preview.scrolled);
        let outer = on.clip_within(preview.body);

        let rows = |count: usize| {
            (0..count)
                .map(move |place| {
                    let row = Rect {
                        y: top + line * place as f32,
                        height: line,
                        ..within
                    };

                    (place, row)
                })
                .filter(|(_, row)| row.bottom() > preview.body.y && row.y < preview.body.bottom())
        };

        match &preview.content {
            Body::Words(lines) | Body::Names(lines) => {
                for (place, row) in rows(lines.len()) {
                    on.left(row, &lines[place], Ink::of(colours.soft, ground));
                }
            }

            Body::Code(lines) => {
                let island = on.island_within(preview.body);
                let language = match &*kept.what {
                    What::Text(Written {
                        sort: Sort::Code(language),
                        ..
                    }) => *language,
                    _ => Language::Plain,
                };
                let ink = Ink::of(colours.ink, ground).sized(Size::Code);

                for (place, row) in rows(lines.len()) {
                    let shown = on.measure.fitted_in(
                        Size::Code,
                        &lines[place].replace('\t', "    "),
                        row.width,
                    );
                    let y = on.measure.letters(Size::Code).top_within(row.y, row.height);

                    draw_code(language, &shown, (row.x, y), ink, on);
                }

                on.island_to(island);
            }

            Body::Picture(picture) => {
                let inside = preview.body.inset(around);

                on.picture(inside, picture);
            }

            Body::Colour => {
                if let What::Text(written) = &*kept.what
                    && let Sort::Colour(shown) = written.sort
                {
                    let radius = on.of(8.0);
                    let swatch = Rect {
                        y: preview.body.y + around,
                        height: preview.body.height - 2.0 * around - line,
                        ..within
                    };
                    let name = Rect {
                        y: swatch.bottom(),
                        height: line,
                        ..within
                    };

                    on.fill(swatch, shown, radius);
                    on.middle(
                        name,
                        &written.line,
                        Ink::of(colours.soft, ground).sized(Size::Code),
                    );
                }
            }
        }

        on.clip_to(outer);
    }
}
