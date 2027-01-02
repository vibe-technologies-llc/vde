use vde_core::Picture;
use vde_toolkit::widgets::{Measure, Rect, Size};
use vde_words::common;

use super::{BETWEEN, Row};
use crate::{
    history::{Deed, History},
    kind::{Sort, What},
    words,
};

pub const WIDE: f32 = 372.0;
pub const HEAD: f32 = 34.0;
pub const FOOT: f32 = 46.0;
pub const LINE: f32 = 21.0;
pub const AROUND: f32 = 12.0;
const MOST_LINES: usize = 200;
const LONGEST_LINE: usize = 200;
const EDGE: f32 = 16.0;

#[derive(Debug)]
pub enum Body {
    Words(Vec<String>),
    Code(Vec<String>),
    Names(Vec<String>),
    Picture(Picture),
    Colour,
}

#[derive(Debug)]
pub struct Preview {
    pub row: usize,
    pub card: Rect,
    pub head: Rect,
    pub body: Rect,
    pub foot: Rect,
    pub content: Body,
    pub scrolled: f32,
    pub most: f32,
    pub paste: Rect,
    pub plain: Option<Rect>,
    pub close: Rect,
}

impl History {
    pub(super) fn looked_at_beside(
        &self,
        card: Rect,
        rows: &[Row],
        whole: Rect,
        measure: &Measure,
    ) -> Option<Preview> {
        const TALLEST_BODY: f32 = 248.0;
        const SHORTEST_BODY: f32 = 60.0;
        const COLOUR: f32 = 110.0;

        let of = |length: f32| measure.of(length).round();

        let look = self.look.as_ref()?;
        let row = self.row_of(&look.copied)?;
        let kept = self.at(row)?;
        let across = of(WIDE * self.grows - 2.0 * AROUND);
        let lines_tall = |count: usize| count as f32 * LINE * self.grows + 2.0 * AROUND;
        let pictured = |picture: &Picture| {
            let (width, height) = (
                picture.size.width.max(1) as f32,
                picture.size.height.max(1) as f32,
            );

            let scale = (across / width)
                .min(of(TALLEST_BODY - 2.0 * AROUND) / height)
                .min(measure.scale);

            height * scale / measure.scale + 2.0 * AROUND
        };

        let (content, wanted) = if let Some(seen) = kept.what.seen() {
            let picture = look.large.as_ref().unwrap_or(&seen.large);

            (Body::Picture(picture.clone()), pictured(picture))
        } else {
            match &*kept.what {
                What::Text(written) => match written.sort {
                    Sort::Code(_) => {
                        let lines: Vec<String> = written
                            .whole
                            .lines()
                            .take(MOST_LINES)
                            .map(|line| line.chars().take(LONGEST_LINE).collect())
                            .collect();
                        let tall = lines_tall(lines.len());

                        (Body::Code(lines), tall)
                    }

                    Sort::Colour(_) => (Body::Colour, COLOUR),

                    Sort::Short | Sort::Long | Sort::Link => {
                        let lines = wrapped_lines(&written.whole, across, measure);
                        let tall = lines_tall(lines.len());

                        (Body::Words(lines), tall)
                    }
                },

                What::Files { names, .. } => (Body::Names(names.clone()), lines_tall(names.len())),

                What::Picture { .. } | What::Other { .. } => {
                    let lines = vec![kept.what.name()];

                    (Body::Words(lines), lines_tall(1))
                }
            }
        };
        let shown = wanted.clamp(SHORTEST_BODY, TALLEST_BODY);
        let middle = rows
            .iter()
            .find(|shown| shown.row == row)
            .map_or(card.y + card.height / 2.0, |row| {
                row.rect.y + row.rect.height / 2.0
            });

        let panel = beside_the_card(
            card,
            middle,
            (WIDE * self.grows, preview_tall(shown)),
            whole,
            measure,
        );
        let head = Rect::new(panel.x, panel.y, panel.width, of(HEAD));

        let body = Rect::new(panel.x, head.bottom() + of(1.0), panel.width, of(shown));
        let foot = Rect::new(panel.x, body.bottom() + of(1.0), panel.width, of(FOOT));

        let button = |name: &str, x: f32| {
            let wide = measure.width_as(Size::Plain, true, name).ceil() + of(26.0);

            Rect::new(x, foot.y + of(8.0), wide, of(30.0))
        };

        let paste = button(common::paste(), foot.x + of(8.0));
        let plain = Deed::PastePlain
            .can_be_done_with(kept)
            .then(|| button(words::plain_text(), paste.right() + of(8.0)));
        let wide = measure.width_in(Size::Small, words::left_closes()).ceil() + of(8.0);
        let close = Rect::new(
            foot.right() - of(4.0) - wide,
            foot.y + of(8.0),
            wide,
            of(30.0),
        );
        let most = (wanted - shown).max(0.0);

        Some(Preview {
            row,
            card: panel,
            head,
            body,
            foot,
            content,
            scrolled: look.scrolled.clamp(0.0, most),
            most,
            paste,
            plain,
            close,
        })
    }
}

fn preview_tall(body: f32) -> f32 {
    HEAD + body + FOOT + 2.0
}

fn beside_the_card(
    card: Rect,
    middle: f32,
    (wide, tall): (f32, f32),
    whole: Rect,
    measure: &Measure,
) -> Rect {
    let of = |length: f32| measure.of(length).round();

    let edge = of(EDGE);
    let wide = of(wide).min(whole.width - 2.0 * edge);
    let tall = of(tall);

    let x = if card.right() + of(BETWEEN) + wide <= whole.right() - edge {
        card.right() + of(BETWEEN)
    } else {
        card.x - of(BETWEEN) - wide
    };

    Rect::new(
        x.max(whole.x + edge),
        (middle - tall / 2.0)
            .round()
            .min(whole.bottom() - edge - tall)
            .max(whole.y + edge),
        wide,
        tall,
    )
}

fn wrapped_lines(text: &str, across: f32, measure: &Measure) -> Vec<String> {
    const MOST_LOOKED_AT: usize = 3000;

    let end = text
        .char_indices()
        .nth(MOST_LOOKED_AT)
        .map_or(text.len(), |(end, _)| end);
    let mut lines = Vec::new();

    for line in text[..end].lines() {
        if lines.len() >= MOST_LINES {
            break;
        }

        let left = MOST_LINES - lines.len();
        let wrapped = measure.wrapped(Size::Plain, line, across, left);

        if wrapped.is_empty() {
            lines.push(String::new());
        } else {
            lines.extend_from_slice(&wrapped);
        }
    }

    lines
}
