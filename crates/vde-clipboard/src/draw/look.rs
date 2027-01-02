use std::sync::Arc;

use vde_toolkit::{
    syntax::Language,
    widgets::{Along, Coming, Entrance, Glider, Ink, Moving, Rect, Size, Sketch, Tint, named},
};
use vde_words::common;

use super::{Colours, coloured, draw_the_pieces, pieces_of};
use crate::{
    history::{History, Part},
    kept::Kept,
    kind::{Sort, What, Written},
    layout::{AROUND_A_LOOK, Body, LINE_OF_A_LOOK, Preview},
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

        self.draw_what_is_looked_at(preview, kept, colours, on);
        on.entered();

        let program = self.signs.program(kept);
        let left = preview.foot.x + on.of(AROUND_A_LOOK);
        let first = preview.plain.unwrap_or(preview.paste);

        let mut from = Rect {
            x: left,
            width: (first.x - on.of(8.0) - left).max(0.0),
            ..preview.foot
        };

        on.fill(
            Rect {
                height: thin,
                ..preview.foot
            },
            colours.edge,
            0.0,
        );

        if let Some(icon) = program.and_then(|program| program.icon.as_ref()) {
            let side = on.of(16.0);

            on.picture_amid(
                Rect {
                    width: side,
                    ..from
                },
                side,
                icon,
            );
            from.x += side + on.of(8.0);
            from.width = (from.width - side - on.of(8.0)).max(0.0);
        }

        if let Some(program) = program {
            on.left(from, &program.name, Ink::of(colours.mute, ground).small());
        }

        let (accent, on_accent) = (on.wear.accent, on.wear.on_accent);

        if let Some(plain) = preview.plain {
            self.draw_a_button(
                (plain, words::plain_text(), Part::PreviewPlain),
                (colours.lifted, Ink::of(colours.ink, colours.lifted)),
                on,
            );
        }

        self.draw_a_button(
            (preview.paste, common::paste(), Part::PreviewPaste),
            (accent, Ink::of(on_accent, accent).bold()),
            on,
        );
    }

    fn draw_what_is_looked_at(
        &self,
        preview: &Preview,
        kept: &Kept,
        colours: Colours,
        on: &mut Sketch<'_>,
    ) {
        let ground = colours.card;
        let around = on.of(AROUND_A_LOOK);
        let line = on.of(LINE_OF_A_LOOK);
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
                    on.left(row, &lines[place], Ink::of(colours.ink, ground));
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
                    let pieces = pieces_of(&shown, &coloured(language, &shown, on), &[]);

                    draw_the_pieces(&shown, &pieces, row, ink, on);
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
                        Ink::of(colours.ink, ground).sized(Size::Code),
                    );
                }
            }
        }

        on.clip_to(outer);
    }
}
